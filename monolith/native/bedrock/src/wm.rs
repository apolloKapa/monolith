//! Bedrock's window management on top of the layout's arithmetic (layout.rs): windows added and
//! taken away, placed on the screen (gliding there), focus, workspaces, the keys' actions, and the
//! picture of it all the IPC socket gives out (ipc.rs).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithay::{
    desktop::{layer_map_for_output, space::SpaceElement},
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{IsAlive, Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use crate::{
    config::{self, Combo, Config},
    layout::{self, Dir, Look, Mode, Place, Screen, Win},
    shell::{ssd::Fx, FullscreenSurface, WindowElement},
    state::{AnvilState, Backend},
};

/// a window's number, kept in its own data
#[derive(Debug, Clone, Copy)]
struct WinId(u64);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// a bind that works even while a fullscreen app holds every key (keyboard-shortcuts-inhibit):
/// taking a screenshot, nothing else
pub fn always_bound(action: &str) -> bool {
    action.trim().strip_prefix("spawn").is_some_and(|c| {
        let w: Vec<&str> = c.split_whitespace().collect();
        w.windows(2).any(|p| p[0].rsplit('/').next() == Some("monolith") && p[1] == "screenshot")
            || w.first().is_some_and(|x| matches!(x.rsplit('/').next(), Some("grim" | "flameshot" | "spectacle")))
    })
}

/// how many whole notches the wheel has turned for this shortcut. As the wheel's own: a pause, another
/// way, other keys held or another screen start the count again (what was left of Ctrl's turn went to
/// Alt's (#1239), and one screen's to the next's (#1260)). `combo`: with the screen it's turned over
fn wheel_steps(kept: &mut (f64, Option<Instant>, Option<(Combo, usize)>), combo: (Combo, usize), d: f64) -> usize {
    let (n, t, was) = *kept;
    let n = if was == Some(combo) && t.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) { n } else { 0.0 } + d;
    let steps = (n / 15.0).floor();
    *kept = (n - steps * 15.0, Some(Instant::now()), Some(combo));
    steps.min(10.0) as usize
}

/// the round corners (before it's scaled by `grown`) of a window on its way to fill `full`: its own
/// size of them, less over the last stretch, none once it's there
fn growing_radius(corner: f64, full: Size<i32, Logical>, size: Size<i32, Logical>, grown: Option<(f64, f64)>, cut: Option<Size<f64, Logical>>) -> f64 {
    let Some((sx, sy)) = grown.filter(|(x, y)| *x > 0.01 && *y > 0.01) else { return 0.0 };
    let size = cut.unwrap_or(size.to_f64());
    let gap = (full.w as f64 - size.w * sx).max(full.h as f64 - size.h * sy) / 2.0;
    corner.min(gap.max(0.0)) / sx.max(sy)
}

#[cfg(test)]
mod start_tests {
    use super::*;
    /// what stands still sets off gently, whichever curve; and it gets there, when it should
    #[test]
    fn no_curve_begins_with_a_jump() {
        for c in crate::curves::CURVES {
            let e = Ease::parse(c.id);
            for ms in [200.0, 420.0, 900.0] {
                let at = |t: f64| motion(t / 1000.0, ms, 0.0, e).0;
                assert!(at(0.0).abs() < 1e-6 && (at(ms * 6.0) - 1.0).abs() < 1e-6, "{} {ms}", c.id);
                assert!(at(16.7).abs() < if ms < 300.0 { 0.29 } else { 0.085 }, "{} {ms}: {} in its first frame", c.id, at(16.7));
                // (and nowhere on its way: a joint in it would show as one. Those that only speed up
                // end at their fastest)
                let steps: Vec<f64> = (0..ms as usize - 4).map(|t| (at(t as f64 + 1.0) - at(t as f64)).abs() * ms).collect();
                assert!(steps.windows(2).all(|w| (w[1] - w[0]).abs() < 2.5), "{} {ms}", c.id);
            }
        }
    }

    /// sent on half way, it keeps the speed it had and doesn't pass its place
    #[test]
    fn a_curve_sent_on_keeps_its_speed() {
        for e in [Ease::Bezier(0.05, 0.7, 0.1, 1.0), Ease::Bezier(0.65, 0.05, 0.36, 1.0), Ease::OutCubic] {
            let (x, v) = motion(0.001, 400.0, 5.0, e);
            assert!((x - 0.005).abs() < 0.002 && (v - 5.0).abs() < 0.6, "{e:?} {x} {v}");
            assert!((0..400).all(|t| motion(t as f64 / 1000.0, 400.0, 5.0, e).0 <= 1.0 + 1e-9), "{e:?}");
        }
    }

    /// smaller: cut off at its frame, its text as it is; larger than it has a picture for: made so
    #[test]
    fn a_resized_window_isnt_stretched() {
        let f = size_fx((900.0, 500.0).into(), (600, 500).into(), Some((1200, 500).into()), false, 1.0);
        assert_eq!((f.sx, f.sy, f.cut), (1.0, 1.0, Some(Rectangle::from_size((900.0, 500.0).into()))));
        let f = size_fx((900.0, 500.0).into(), (600, 500).into(), None, false, 1.0);
        assert!(f.sx == 1.5 && f.cut.unwrap().size.w == 600.0);
        assert_eq!(size_fx((300.0, 250.0).into(), (600, 500).into(), None, true, 1.0).cut, None);
    }
}

#[cfg(test)]
mod growing_tests {
    use super::*;
    #[test]
    fn a_growing_window_loses_its_corners_at_the_end() {
        let full: Size<i32, Logical> = (2560, 1440).into();
        assert_eq!(growing_radius(12.0, full, full, None, None), 0.0);
        assert_eq!(growing_radius(12.0, full, full, Some((1.0, 1.0)), None), 0.0);
        // (its new picture shown smaller: the corners on the screen are 12 px)
        let r = growing_radius(12.0, full, full, Some((0.95, 0.95)), None);
        assert!((r * 0.95 - 12.0).abs() < 1e-6);
        assert!(growing_radius(12.0, full, full, Some((0.998, 0.998)), None) < 3.0);
        // (still its old picture)
        assert!((growing_radius(12.0, full, (2500, 1380).into(), Some((1.0, 1.0)), None) - 12.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::*;

    /// a turn begun with other keys held, or the other way, doesn't count for this shortcut (#1239)
    #[test]
    fn a_turn_counts_for_its_own_keys_only() {
        let c = |s: &str| (Combo::parse(s).unwrap(), 0);
        let (ctrl, alt, up) = (c("Ctrl+WheelDown"), c("Alt+WheelDown"), c("Ctrl+WheelUp"));
        let mut k = (0.0, None, None);
        assert_eq!(wheel_steps(&mut k, ctrl, 10.0), 0);
        assert_eq!(wheel_steps(&mut k, alt, 5.0), 0, "Alt's turn has only begun");
        assert_eq!(wheel_steps(&mut k, alt, 10.0), 1);
        assert_eq!(wheel_steps(&mut k, ctrl, 10.0), 0);
        assert_eq!(wheel_steps(&mut k, up, 5.0), 0, "the other way");
        assert_eq!(wheel_steps(&mut k, up, 40.0), 3);
        assert_eq!(wheel_steps(&mut k, up, 1000.0), 10, "never more than ten at once");
        let mut k = (0.0, None, None);
        assert_eq!(wheel_steps(&mut k, up, 10.0), 0);
        assert_eq!(wheel_steps(&mut k, (up.0, 1), 5.0), 0, "over another screen (#1260)");
        assert_eq!(wheel_steps(&mut k, (up.0, 1), 10.0), 1);
    }
}

#[cfg(test)]
mod always_bound_tests {
    #[test]
    fn only_screenshots_get_through() {
        assert!(super::always_bound("spawn monolith screenshot"));
        assert!(super::always_bound("spawn /home/x/.local/bin/monolith screenshot --full --edit"));
        assert!(super::always_bound("spawn grim -o DP-1 shot.png"));
        assert!(!super::always_bound("spawn monolith launcher"));
        assert!(!super::always_bound("close"));
        assert!(!super::always_bound("spawn kitty"));
    }
}

pub fn win_id(w: &WindowElement) -> u64 {
    w.user_data().insert_if_missing(|| WinId(NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    w.user_data().get::<WinId>().unwrap().0
}

/// a window gliding to its new place
#[derive(Debug, Clone, Copy)]
pub struct Anim {
    from: Point<f64, Logical>,
    to: Point<i32, Logical>,
    start: Instant,
    /// the speed it set off with (a glide sent somewhere else on its way keeps going: no jerk),
    /// in parts of the whole way a second
    v0: f64,
    /// how long it takes (ms): a glide's, or a workspace switch's
    ms: f64,
    /// how it moves (Settings → Animations: its Bounce or Curve)
    ease: Ease,
}

/// The workspaces of a screen as they slide by, one column of them: each its own row, a screen
/// high, and the view going from one row to another. Every window is placed by it, so a switch in
/// the middle of another just sends the view on to its row. (Each went one screen on from where it
/// was just then: one passed by quickly stopped half way over the next workspace, and was gone at
/// once a moment later)
#[derive(Debug, Clone)]
pub struct Column {
    /// each workspace on its way and its row
    rows: Vec<(usize, i32)>,
    from: f64,
    to: i32,
    start: Instant,
    v0: f64,
    ms: f64,
    ease: Ease,
}

impl Column {
    fn new(ws: usize) -> Column {
        Column { rows: vec![(ws, 0)], from: 0.0, to: 0, start: Instant::now(), v0: 0.0, ms: 0.0, ease: Ease::default() }
    }
    fn row(&self, ws: usize) -> Option<i32> {
        self.rows.iter().find(|r| r.0 == ws).map(|r| r.1)
    }
    fn over(&self, t: f64) -> bool {
        self.ms <= 0.0 || t >= self.ease.settle_s(self.ms)
    }
    /// where the view is after `t` seconds (in rows), and how fast it goes (rows a second)
    fn view(&self, t: f64) -> (f64, f64) {
        if self.over(t) {
            return (self.to as f64, 0.0);
        }
        let (x, v) = motion(t, self.ms, self.v0, self.ease);
        let way = self.to as f64 - self.from;
        (self.from + way * x, way * v)
    }
    /// The view sent on to a workspace, `t` seconds into the last switch: to its row if it's still
    /// going by, else to a new one past all the others (`down`: a later workspace)
    fn go(&mut self, ws: usize, down: bool, t: f64, ms: f64, ease: Ease) {
        let (at, v) = self.view(t);
        let row = self.row(ws).unwrap_or_else(|| {
            let all = self.rows.iter().map(|r| r.1);
            let r = if down { all.max().unwrap_or(0) + 1 } else { all.min().unwrap_or(0) - 1 };
            self.rows.push((ws, r));
            r
        });
        let way = row as f64 - at;
        // (its speed kept, not faster than the spring's own pace: it'd overshoot. Back the way it
        // came, it sets off from rest)
        let most = 0.9 * 10.0 / (ms / 1000.0).max(0.001);
        let v0 = if way.abs() > 0.001 { (v / way).clamp(0.0, most) } else { 0.0 };
        *self = Column { rows: std::mem::take(&mut self.rows), from: at, to: row, start: Instant::now(), v0, ms, ease };
    }
}

/// how an animation moves, as Settings → Animations set it: a spring (its damping ratio: 1
/// settles without going past, less bounces) or a timed curve (niri's). Only the time reached
/// Bedrock: Bounce and Curve changed on screen and nothing here (#297, #298)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ease {
    Spring(f64),
    Linear,
    OutQuad,
    OutCubic,
    OutExpo,
    Bezier(f64, f64, f64, f64),
}

impl Default for Ease {
    fn default() -> Self {
        Ease::Spring(1.0)
    }
}

impl Ease {
    /// animations.toml's words: "spring 0.6", "linear", "ease-out-quad", "ease-out-cubic",
    /// "ease-out-expo", "bezier x1 y1 x2 y2"; anything else, the plain spring
    pub fn parse(s: &str) -> Ease {
        let w: Vec<&str> = s.split_whitespace().collect();
        let n = |i: usize| w.get(i).and_then(|x| x.parse::<f64>().ok());
        match w.first().copied() {
            Some("spring") => Ease::Spring(n(1).unwrap_or(1.0).clamp(0.2, 1.0)),
            Some("linear") => Ease::Linear,
            Some("ease-out-quad") => Ease::OutQuad,
            Some("ease-out-cubic") => Ease::OutCubic,
            Some("ease-out-expo") => Ease::OutExpo,
            Some("bezier") => match (n(1), n(2), n(3), n(4)) {
                (Some(a), Some(b), Some(c), Some(d)) => Ease::Bezier(a.clamp(0.0, 1.0), b, c.clamp(0.0, 1.0), d),
                _ => Ease::OutCubic,
            },
            // (a curve by its name: curves.rs)
            Some(name) => match crate::curves::find(name).map(|c| c.shape) {
                Some(crate::curves::Shape::Bezier(a, b, c, d)) => Ease::Bezier(a, b, c, d),
                Some(crate::curves::Shape::Spring(z)) => Ease::Spring(z),
                None => Ease::default(),
            },
            None => Ease::default(),
        }
    }

    /// the same in ms
    pub fn settle_ms(self, ms: u64) -> f64 {
        self.settle_s(ms as f64) * 1000.0
    }

    /// how long it runs, given its time: a bouncy spring settles later than a still one
    fn settle_s(self, ms: f64) -> f64 {
        let t = (ms / 1000.0).max(0.001);
        match self {
            Ease::Spring(z) if z < 0.999 => t / z.max(0.2),
            _ => t,
        }
    }
}

/// a curve's place and slope (per whole time) at `u` (0..1 of its time)
fn curve(e: Ease, u: f64) -> (f64, f64) {
    let u = u.clamp(0.0, 1.0);
    match e {
        Ease::Linear => (u, 1.0),
        Ease::OutQuad => (1.0 - (1.0 - u).powi(2), 2.0 * (1.0 - u)),
        Ease::OutCubic => (1.0 - (1.0 - u).powi(3), 3.0 * (1.0 - u).powi(2)),
        Ease::OutExpo => {
            if u >= 1.0 {
                (1.0, 0.0)
            } else {
                (1.0 - 2f64.powf(-10.0 * u), 10.0 * std::f64::consts::LN_2 * 2f64.powf(-10.0 * u))
            }
        }
        Ease::Bezier(x1, y1, x2, y2) => {
            // (x(s) = u found by halving, then y(s) and dy/dx there)
            let b = |s: f64, p1: f64, p2: f64| 3.0 * (1.0 - s).powi(2) * s * p1 + 3.0 * (1.0 - s) * s * s * p2 + s * s * s;
            let db = |s: f64, p1: f64, p2: f64| 3.0 * (1.0 - s).powi(2) * p1 + 6.0 * (1.0 - s) * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2);
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..30 {
                let mid = (lo + hi) / 2.0;
                if b(mid, x1, x2) < u { lo = mid } else { hi = mid }
            }
            let s = (lo + hi) / 2.0;
            let dx = db(s, x1, x2);
            (b(s, y1, y2), if dx.abs() < 1e-6 { 0.0 } else { db(s, y1, y2) / dx })
        }
        Ease::Spring(_) => (u, 1.0),
    }
}

/// a curve as a window goes along it: what stands still gathers speed first, over the first third of
/// its time (130 ms at most), then goes on as the curve says. The ones that only slow down begin at
/// their fastest: a window was a third of the way there in its first frame, and seemed to jump. One
/// that begins slowly by itself is left as it is
fn from_rest(e: Ease, u: f64, total: f64) -> (f64, f64) {
    if matches!(e, Ease::Spring(_)) || u >= 1.0 {
        return curve(e, u);
    }
    let steep = curve(e, 0.02).0 / 0.02;
    let quick = ((steep - 0.5) / 2.0).clamp(0.0, 1.0);
    let over = (0.13 / total.max(0.001)).min(0.33) * quick;
    if over < 1e-3 {
        return curve(e, u);
    }
    // (the steeper, the gentler)
    let n = 2.0 + ((steep - 6.0) / 6.0).clamp(0.0, 1.0);
    let all = 1.0 - over * (1.0 - 1.0 / n);
    let (w, wd) = if u < over { (over * (u / over).powf(n) / n, (u / over).powf(n - 1.0)) } else { (u - over * (1.0 - 1.0 / n), 1.0) };
    let (x, d) = curve(e, w / all);
    (x, d * wd / all)
}

/// a curve's place at `u` (0..1 of its time, `ms` long), for a closing one
pub fn curve_at(e: Ease, u: f64, ms: f64) -> f64 {
    from_rest(e, u, ms / 1000.0).0
}

/// how far one of `ms` begun at `start` is (0 to 1; a bouncy one past it and back)
pub fn reached(start: Instant, ms: u64, e: Ease) -> f64 {
    motion(start.elapsed().as_secs_f64(), ms as f64, 0.0, e).0
}

/// where an animation is `t` s in (0 → 1, a bouncy spring past 1 and back) and its speed (parts a
/// second); exactly (1, 0) once it has settled
fn motion(t: f64, ms: f64, v0: f64, e: Ease) -> (f64, f64) {
    match e {
        Ease::Spring(z) if z >= 0.999 => spring(t, ms, v0),
        Ease::Spring(z) => {
            // (an underdamped spring: as stiff as the still one of this time, less damped)
            let w0 = 10.0 / (ms / 1000.0).max(0.001);
            let a = z * w0;
            if a * t >= 10.0 {
                return (1.0, 0.0);
            }
            let wd = w0 * (1.0 - z * z).sqrt();
            let b = (v0 - a) / wd;
            let (e, c, s) = ((-a * t).exp(), (wd * t).cos(), (wd * t).sin());
            (1.0 + e * (-c + b * s), e * (v0 * c + (wd - a * b) * s))
        }
        _ => {
            let total = (ms / 1000.0).max(0.001);
            if t >= total {
                return (1.0, 0.0);
            }
            let (x, d) = from_rest(e, t / total, total);
            // (sent on while it still went: it keeps that speed, and slows into the new way)
            let keep = (-v0 * t).exp();
            (1.0 - (1.0 - x) * keep, d / total * keep + (1.0 - x) * v0 * keep)
        }
    }
}

/// a critically damped spring (as niri's): from 0 to 1, setting off at speed v0 (parts a second),
/// slowing all the way to rest, never past it. Settled (1.0) after `ms`
fn spring(t: f64, ms: f64, v0: f64) -> (f64, f64) {
    let w = 10.0 / (ms / 1000.0).max(0.001);
    if t * w >= 10.0 {
        return (1.0, 0.0);
    }
    let e = (-w * t).exp();
    let x = 1.0 - (1.0 + w * t) * e + v0 * t * e;
    let v = w * w * t * e + v0 * e * (1.0 - w * t);
    (x, v)
}

/// a window's size changing: its frame drawn from the old size to the new one, what's in it at its
/// own size (size_fx)
#[derive(Debug, Clone, Copy)]
pub struct SizeAnim {
    from: Size<f64, Logical>,
    to: Size<i32, Logical>,
    start: Instant,
    /// started before the window had its new size (fullscreen, maximise): its old picture shown
    /// on the way meanwhile, so the key shows at once, not when the app gets there
    ahead: bool,
    /// all of it made larger or smaller (let go of while it was drawn smaller, by the same both ways)
    whole: bool,
    /// the speed it set off with, as Anim's
    v0: f64,
    /// when its new picture came: it comes up over the old one from then (None: not yet)
    drawn: Option<Instant>,
}

/// how long the others wait for a new window's first picture before they make room for it
const ROOM_WAIT: Duration = Duration::from_millis(300);

/// BEDROCK_MOVE_LOG=1: where each window is drawn, every step (ms, id, x, y, w, h, how solid, the
/// size its picture has), to see whether the windows move evenly and together
fn move_log(id: u64, at: Option<Point<i32, Logical>>, size: Size<i32, Logical>, fx: Option<Fx>) {
    static ON: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    let Some(t0) = *ON.get_or_init(|| std::env::var_os("BEDROCK_MOVE_LOG").map(|_| Instant::now())) else { return };
    let Some(at) = at else { return };
    let (sx, sy, by, alpha) = fx.map_or((1.0, 1.0, (0.0, 0.0), 1.0), |f| (f.sx, f.sy, f.by, f.alpha));
    let cut = fx.and_then(|f| f.cut).unwrap_or(Rectangle::from_size(size.to_f64()));
    eprintln!("move {:.1} {id} {:.0} {:.0} {:.0} {:.0} {alpha:.2} {}x{} {sx:.3}", t0.elapsed().as_secs_f64() * 1000.0, at.x as f64 + by.0 + cut.loc.x * sx, at.y as f64 + by.1 + cut.loc.y * sy, cut.size.w * sx, cut.size.h * sy, size.w, size.h);
}

/// a window `size` large drawn as `now` large on its way: cut off where its frame ends. Its text
/// was stretched to fit before, pulled thin or wide till it got there. `old`: how large its
/// picture from before is, seen where the new one ends; where neither reaches (the app hasn't
/// drawn its larger size yet, or a bouncy spring goes past it) it's made as much larger as it takes
fn size_fx(now: Size<f64, Logical>, size: Size<i32, Logical>, old: Option<Size<i32, Logical>>, whole: bool, mix: f32) -> Fx {
    let have = old.map_or(size, |o| (size.w.max(o.w), size.h.max(o.h)).into());
    let fit = |now: f64, have: i32| { let k = now / have.max(1) as f64; if k > 1.0 + 1e-3 { k } else { 1.0 } };
    let (sx, sy) = if whole { (now.w / size.w.max(1) as f64, now.h / size.h.max(1) as f64) } else { (fit(now.w, have.w), fit(now.h, have.h)) };
    let cut = (!whole).then(|| Rectangle::from_size((now.w / sx, now.h / sy).into()));
    Fx { sx, sy, alpha: 1.0, anchor: (0.0, 0.0).into(), by: (0.0, 0.0), cut, mix }
}

/// a window pulled out of fullscreen by Super+drag
#[derive(Debug, Clone, Copy)]
pub struct Pull {
    id: u64,
    /// where it's held, as a share of its size
    frac: (f64, f64),
    from: Size<f64, Logical>,
    /// its size out of fullscreen
    to: Size<i32, Logical>,
    /// how small it's drawn while held (a tile is nearly the screen: drawn smaller, so it can be
    /// seen going somewhere)
    k: f64,
    start: Instant,
}

impl Pull {
    /// how a picture `size` big is drawn `t` of the way: its scale, and the point it's scaled
    /// about (from its corner, which is at the pointer less `frac` of `to`), so that the place
    /// it's held by stays under the pointer
    fn drawn(&self, size: Size<i32, Logical>, t: f64) -> (f64, Point<f64, Logical>) {
        let want = (self.from.w + (self.to.w as f64 * self.k - self.from.w) * t, self.from.h + (self.to.h as f64 * self.k - self.from.h) * t);
        let (sw, sh) = (size.w.max(1) as f64, size.h.max(1) as f64);
        let mut r = (want.0 / sw).min(want.1 / sh).max(0.01);
        // (about a point: a scale of exactly one moves nothing)
        if (r - 1.0).abs() < 5e-4 { r = 1.0 - 5e-4; }
        let at = |f: f64, to: i32, s: f64| f * (to as f64 - r * s) / (1.0 - r);
        (r, (at(self.frac.0, self.to.w, sw), at(self.frac.1, self.to.h, sh)).into())
    }
}

/// what each family of the IPC's picture was when it was last sent
#[derive(Debug, Default)]
pub struct Sent {
    pub families: HashMap<&'static str, String>,
}

#[derive(Debug)]
pub struct Wm {
    /// how windows are arranged, on every workspace without a layout of its own
    pub mode: Mode,
    /// each workspace's own layout, by its number (Settings → Workspaces); None: `mode`
    pub own: [Option<Mode>; layout::WORKSPACES],
    pub screens: Vec<Screen>,
    pub windows: HashMap<u64, WindowElement>,
    /// the order windows were raised in (last: in front), for Drift and floating ones
    pub stack: Vec<u64>,
    pub anims: HashMap<u64, Anim>,
    /// windows opening: since when (None: not drawn yet, it starts with its first picture)
    pub opening: HashMap<u64, Option<Instant>>,
    /// X11 windows just mapped, and when: one whose hints say "dialog" only after it showed
    /// (GTK sets its fixed size then) still floats if they come within a moment
    pub x11_new: HashMap<u64, Instant>,
    /// the little windows a game keeps round its own by itself, and the window each is kept round
    /// (sats.rs): not the layout's
    pub sats: Vec<(WindowElement, u64)>,
    /// when a dragged X11 window was last told its place
    pub x11_told: Instant,
    /// where an X11 window last asked to be (the layout places it; used if it turns out to be one
    /// of those)
    pub asked_at: HashMap<u64, Point<i32, Logical>>,
    /// the screen an X11 window asked to fill (wm_x11_full_on)
    pub full_on: HashMap<u64, String>,
    /// the hidden windows' slow clock goes (hidden_tick)
    pub hidden_tick: bool,
    /// windows changing size: from what to what
    pub sizing: HashMap<u64, SizeAnim>,
    /// each window's size when last seen (a change starts `sizing`)
    pub sizes: HashMap<u64, Size<i32, Logical>>,
    /// windows of the workspace left, sliding away: unmapped when they're there
    pub leaving: std::collections::HashSet<u64>,
    /// a tile dragged with Super and the left button (Tiling): it follows the pointer, at this
    /// offset from it, until let go over another
    pub dragging: Option<(u64, Point<f64, Logical>)>,
    /// a window pulled out of fullscreen by a drag: it shrinks round the pointer (wm_pull_full)
    pub pulled: Option<Pull>,
    /// new windows not shown yet, and whether they took the keys: with their first picture a
    /// fullscreen window of their workspace makes way for them. Last: which window had the keys
    /// before, and the screen they acted on
    pub newcomers: Vec<(u64, bool, (Option<u64>, usize))>,
    /// since when the others wait to make room for a new window that hasn't drawn yet
    room_for: Option<Instant>,
    /// the size each window was last told
    asked: HashMap<u64, Size<i32, Logical>>,
    /// windows placed at that moment wait to set off till those that grow have drawn (a few
    /// frames): all of them go at once
    together: Option<Instant>,
    /// X's focus put back on the window with the keys: since when, how often (shell/x11.rs)
    pub x_back: Option<(Instant, u8)>,
    /// where the strip was when a new window came onto it (it may turn out to be a dialog)
    pub strip_was: Option<(u64, f64)>,
    /// the workspace a screen turned to when another went (screen, before, after)
    pub turned_to: Option<(String, usize, usize)>,
    /// the window the keys go to once everything's placed (the screen it was on went)
    pub keys_to: Option<u64>,
    /// the windows whose app's rule was looked at (apps.toml)
    pub ruled: Vec<u64>,
    /// a tile being made wider or narrower by hand (Super+right drag): everything follows the
    /// pointer at once, no glides or stretching, till it's let go
    pub growing: bool,
    /// the active window changes and a panel keeps the keys (wm_remove)
    pub keys_stay: bool,
    /// the Canvas view's last step (cam_tick)
    pub cam_at: Instant,
    /// windows sent to another workspace (Super+Shift+number), sliding off its way and fading
    pub sending: std::collections::HashSet<u64>,
    /// fullscreen windows moved to another screen: hidden (no glide across, no old picture
    /// stretched) till the app has drawn at the new screen's size, then grown in as when opened:
    /// its size before, and since when (not waited for past 700 ms)
    pub arriving: HashMap<u64, (Size<i32, Logical>, Instant)>,
    /// Fade switching: windows fading in (true) or out where they are, since when
    pub fading: HashMap<u64, (Instant, bool)>,
    /// the window the pointer was last over: hover focus follows only into another one
    pub hovered: Option<u64>,
    /// the screen the pointer was last seen on: going over to another one makes that the screen
    /// the keys act on
    pub pointer_on: Option<String>,
    /// when you last started something yourself: a key that runs a command, a click or a key
    /// on the shell (the launcher, the taskbar, a desktop icon). Desktop mode: a window that
    /// comes soon after is yours, and gets the keys
    pub user_launch: Option<Instant>,
    /// the last click or Enter anywhere: what comes forward right after it is what it opened
    pub last_press: Option<Instant>,
    /// surfaces an app asked to bring forward with a token it was given for it (xdg-activation),
    /// not shown yet: they get the keys when they are (Desktop mode)
    pub activated: Vec<(smithay::reexports::wayland_server::backend::ObjectId, Instant)>,
    /// programs that connected a moment ago (an app that runs only once, started again)
    pub started: crate::started::Started,
    /// windows that opened without the keys (Desktop mode) and haven't had them since: the
    /// taskbar shows them as asking for you ("urgent")
    pub attention: Vec<u64>,
    /// Alt+Tab going on (Alt still held): the windows most recent first, the one on now, and the
    /// raise order from before it started
    pub cycle: Option<(Vec<u64>, usize, Vec<u64>)>,
    /// the modifiers held as the cycle began (ctrl, alt, logo): it ends when they're let go, so a
    /// Ctrl+Tab bound to it goes on past two windows (#729: it ended unless Alt or Super was held)
    pub cycle_mods: (bool, bool, bool),
    /// windows just switched to: a soft breath in and out, since when
    pub pulse: HashMap<u64, Instant>,
    /// the apps told of the screens (outman.rs)
    pub outman: crate::outman::OutMan,
    /// a Canvas pan's last moments: when and how far
    pub pan_track: std::collections::VecDeque<(Instant, Point<f64, Logical>)>,
    /// the screen and workspace a Super-drag pan took hold of, till it's let go (#277)
    pub pan_ws: Option<(String, usize)>,
    /// closed by a key (Super+Q): fading out first, then asked to close (and when it was asked)
    pub closing: HashMap<u64, (Instant, Option<Instant>)>,
    /// minimise animations: the windows seen minimised, the point each went into (the bar),
    /// and the ones being brought back from it (when, that point, how far out they were)
    pub min_seen: std::collections::HashSet<u64>,
    pub min_to: HashMap<u64, Point<f64, Logical>>,
    pub restoring: HashMap<u64, (Instant, Point<f64, Logical>, f64)>,
    /// windows gone still fading (ghost.rs) till then
    pub ghosts_until: Option<Instant>,
    /// Super and the wheel: how far it's turned since the last step, and when, and over which
    /// screen
    pub wheel: (f64, f64, Option<Instant>),
    pub wheel_on: usize,
    /// the same for a shortcut on the wheel, which way it's turned and over which screen
    pub wheel_key: (f64, Option<Instant>, Option<(Combo, usize)>),
    pub places: HashMap<String, Vec<Place>>,
    pub focused: Option<u64>,
    /// the screen the keys work on (the focused window's, else the pointer's)
    pub screen: usize,
    pub config: Config,
    /// the screens' settings as the files had them when last read or written
    pub outputs_read: std::collections::BTreeMap<String, config::OutputConf>,
    /// the screens in the order they were first seen
    pub screen_order: Vec<String>,
    /// the screens that went, as they were (their windows go back when they're on again)
    pub away: Vec<layout::Away>,
    /// each screen's usable size, as last laid out
    pub rooms: std::collections::HashMap<String, Size<i32, Logical>>,
    pub binds: Vec<(Combo, String)>,
    /// Ctrl+Alt+BackSpace bound (or taken away) in the settings: the built-in quit leaves it be
    pub quit_key_taken: bool,
    /// the keyboard layout last seen in use (a change by the keys themselves is told the bar)
    pub kb_layout: u32,
    /// the screens turned off (dpms-off): nothing drawn till a key or the mouse turns them on
    pub screens_off: bool,
    /// each window's title and app name as last looked at (wm_title_seen)
    pub titles_seen: HashMap<u64, (String, String)>,
    /// where every window was when they were last looked at (a hash: boxes_moved)
    pub boxes_seen: u64,
    pub look: Look,
    pub active_color: [f32; 4],
    pub inactive_color: [f32; 4],
    pub anim_ms: u64,
    /// each kind's own time (ms; 0: that one off): a window opening, closing (its picture
    /// fading), and the windows sliding at a workspace switch. Gliding and resizing: anim_ms
    pub open_ms: u64,
    pub close_ms: u64,
    pub ws_ms: u64,
    /// each kind's feel (Settings → Animations' Bounce or Curve)
    pub move_ease: Ease,
    pub open_ease: Ease,
    pub close_ease: Ease,
    pub ws_ease: Ease,
    /// how windows come and go (moves.rs)
    pub open_style: crate::moves::Style,
    pub close_style: crate::moves::Style,
    /// a border changing colour: how long and how
    pub border_ms: u64,
    pub border_ease: Ease,
    /// workspaces switched with a crossfade where the windows are (Settings → Fade)
    pub ws_fade: bool,
    pub ipc: crate::ipc::Ipc,
    pub ipc_dirty: bool,
    pub ipc_at: Instant,
    /// the last mode said on screen, and when (a notification each switch)
    pub autostarted: bool,
    /// the session's names told to the bus and systemd (and, on systemd, the portals left from
    /// before stopped): set by share_env's thread. What starts with Bedrock waits for it
    pub env_told: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// when Bedrock started (what starts with it waits for XWayland, at most a few seconds)
    pub born: Instant,
    /// the screens as they were last placed for (names, sizes, usable parts)
    pub screens_sig: u64,
    /// windows' corners now (px): the config's, or Monolith's Roundness (looked at each second)
    pub corner: f64,
    pub corner_at: Instant,
    /// Monolith's Desktop mode (desk.rs)
    pub desk: crate::desk::Desk,
    /// what a tap of Super does (Monolith's: its launcher), as Umbriel and KDE
    pub super_tap: Option<String>,
}

impl Wm {
    pub fn new() -> Wm {
        let config = config::load();
        let mut wm = Wm {
            mode: Mode::Tiling,
            own: Default::default(),
            screens: Vec::new(),
            windows: HashMap::new(),
            stack: Vec::new(),
            anims: HashMap::new(),
            opening: HashMap::new(),
            x11_new: HashMap::new(),
            sats: Vec::new(),
            x11_told: Instant::now(),
            asked_at: HashMap::new(),
            full_on: HashMap::new(),
            hidden_tick: false,
            sizing: HashMap::new(),
            sizes: HashMap::new(),
            leaving: Default::default(),
            dragging: None,
            pulled: None,
            newcomers: Vec::new(),
            room_for: None,
            asked: HashMap::new(),
            together: None,
            x_back: None,
            strip_was: None,
            keys_to: None,
            turned_to: None,
            ruled: Vec::new(),
            growing: false,
            keys_stay: false,
            cam_at: Instant::now(),
            sending: Default::default(),
            arriving: HashMap::new(),
            fading: HashMap::new(),
            hovered: None,
            pointer_on: None,
            user_launch: None,
            last_press: None,
            activated: Vec::new(),
            started: Default::default(),
            attention: Vec::new(),
            cycle: None,
            cycle_mods: (false, true, false),
            pulse: HashMap::new(),
            outman: Default::default(),
            pan_track: Default::default(),
            pan_ws: None,
            closing: HashMap::new(),
            min_seen: Default::default(),
            min_to: HashMap::new(),
            restoring: HashMap::new(),
            ghosts_until: None,
            wheel: (0.0, 0.0, None),
            wheel_on: 0,
            wheel_key: (0.0, None, None),
            places: HashMap::new(),
            focused: None,
            screen: 0,
            config: Config::default(),
            outputs_read: Default::default(),
            screen_order: Vec::new(),
            away: Vec::new(),
            rooms: Default::default(),
            binds: Vec::new(),
            quit_key_taken: false,
            kb_layout: 0,
            screens_off: false,
            titles_seen: HashMap::new(),
            boxes_seen: 0,
            look: Look { gap_in: 6, gap_out: 10, border: 2 },
            active_color: [0.54, 0.71, 0.98, 1.0],
            inactive_color: [0.27, 0.28, 0.35, 1.0],
            anim_ms: 400,
            open_ms: 400,
            close_ms: 240,
            move_ease: Ease::default(),
            open_ease: Ease::default(),
            close_ease: Ease::default(),
            ws_ease: Ease::default(),
            open_style: crate::moves::Style::Grow(0.88),
            close_style: crate::moves::Style::Grow(0.92),
            border_ms: 0,
            border_ease: Ease::default(),
            ws_ms: 400,
            ws_fade: false,
            ipc: crate::ipc::Ipc::default(),
            ipc_dirty: true,
            ipc_at: Instant::now(),
            autostarted: false,
            env_told: None,
            born: Instant::now(),
            screens_sig: 0,
            corner: 10.0,
            corner_at: Instant::now(),
            desk: Default::default(),
            super_tap: None,
        };
        wm.outputs_read = config.output.clone();
        wm.apply_config(config);
        if let Some(m) = std::env::var("BEDROCK_MODE").ok().and_then(|m| Mode::parse(&m)) {
            wm.mode = m;
        }
        wm
    }

    pub fn apply_config(&mut self, c: Config) {
        let _slow = crate::slow::span("the settings put on");
        // (the mode last picked (Super+Alt+P, `bedrock msg mode`), kept for the next login; the
        // config's mode when it was changed in the file since)
        let conf = c.general.mode.as_deref().and_then(Mode::parse);
        match (conf, saved_mode()) {
            (Some(m), Some((sm, sc))) if sc == m.name() => self.mode = sm,
            (None, Some((sm, sc))) if sc == "-" => self.mode = sm,
            (Some(m), _) => self.mode = m,
            _ => {}
        }
        self.own = c.layouts.each();
        // ([general] direct_scanout; taken out of the file again: as with nothing set. What
        // `bedrock msg planes` set stays until then)
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            static FROM_FILE: AtomicBool = AtomicBool::new(false);
            match c.general.direct_scanout.as_deref().map(config::planes_of) {
                Some(Some(v)) => {
                    FROM_FILE.store(true, Ordering::Relaxed);
                    if crate::redraw::PLANES.swap(v, Ordering::Relaxed) != v {
                        crate::redraw::dirty();
                    }
                }
                Some(None) => tracing::warn!("config: direct_scanout is \"any\", \"same\", \"off\" or \"all\""),
                None => {
                    if FROM_FILE.swap(false, Ordering::Relaxed) {
                        crate::redraw::PLANES.store(1, Ordering::Relaxed);
                        crate::redraw::dirty();
                    }
                }
            }
        }
        // (as wide as a gap can be and still leave a window between two on a small screen)
        self.look = Look { gap_in: c.look.gap_in.clamp(0, 300), gap_out: c.look.gap_out.clamp(0, 300), border: c.look.border.clamp(0, 20) };
        self.active_color = config::color(&c.look.border_active, [0.54, 0.71, 0.98, 1.0]);
        self.inactive_color = config::color(&c.look.border_inactive, [0.27, 0.28, 0.35, 1.0]);
        // (Settings → Animations: animations.toml, over [look] animation_ms; each kind its own)
        let a = &c.animations;
        let base = c.look.animation_ms.min(2000);
        // (No animations: every one off, as set or not)
        let off = a.off || config::monolith_still();
        let pick = |x: Option<u64>, d: u64| if off { 0 } else { x.unwrap_or(d).min(3000) };
        self.anim_ms = pick(a.move_ms, base);
        self.open_ms = pick(a.open_ms, base);
        self.close_ms = pick(a.close_ms, base * 6 / 10);
        self.ws_ms = pick(a.workspace_ms, base);
        self.ws_fade = a.workspace_fade;
        let ease = |x: &Option<String>| x.as_deref().map(Ease::parse).unwrap_or_default();
        self.move_ease = ease(&a.move_ease);
        self.open_ease = ease(&a.open_ease);
        self.close_ease = ease(&a.close_ease);
        self.ws_ease = ease(&a.workspace_ease);
        {
            use crate::moves::{Style, Way, LAYER_IN, LAYER_OUT};
            let style = |x: &Option<String>, d: Style| x.as_deref().and_then(Style::parse).unwrap_or(d);
            self.open_style = style(&a.open_style, Style::Grow(0.88));
            self.close_style = style(&a.close_style, Style::Grow(0.92));
            // (no animations at all in config.toml: none for the panels either)
            let none = base == 0;
            let way = |ms: Option<u64>, e: &Option<String>, st: &Option<String>, d: Way| Way {
                ms: if none && ms.is_none() { 0 } else { pick(ms, d.ms) },
                ease: e.as_deref().map(Ease::parse).unwrap_or(d.ease),
                style: style(st, d.style),
            };
            crate::moves::set(way(a.layer_open_ms, &a.layer_open_ease, &a.layer_open_style, LAYER_IN), way(a.layer_close_ms, &a.layer_close_ease, &a.layer_close_style, LAYER_OUT));
            self.border_ms = pick(a.border_ms, 0);
            self.border_ease = ease(&a.border_ease);
        }
        crate::cursor::pick(c.look.cursor_theme.as_deref(), c.look.cursor_size);
        self.corner = c.look.corner_radius.fixed().or_else(config::monolith_corners).unwrap_or(10.0);
        self.binds = config::binds(&c);
        self.quit_key_taken = config::quit_key_taken(&c);
        self.super_tap = config::super_tap(&c);
        self.config = c;
    }

    /// which screen and workspace a window is on, and its place in the list there
    /// the window a screen's shown workspace gives the keys to: the one it had, unless that one
    /// was minimised since (then the first one shown). Focusing a minimised one brings it back,
    /// and crossing to a screen did that to one you'd put away (#10)
    pub fn shown_focus(&self, s: usize) -> Option<u64> {
        let f = self.screens.get(s)?.ws().shown_focus();
        // (Canvas: gone out of its view meanwhile, one that is in it, if any)
        let k = self.screens[s].active;
        match f {
            Some(id) if self.mode_at(s, k) == Mode::Drift && !self.desk.on && !self.in_view(s, k, id) => self.used_last(s, k).filter(|n| self.in_view(s, k, *n)).or(f),
            _ => f,
        }
    }

    /// how a screen's workspace arranges its windows: its own layout, else everyone's. Desktop mode
    /// places windows itself, on all of them
    pub fn mode_at(&self, _s: usize, k: usize) -> Mode {
        if self.desk.on { self.mode } else { self.own.get(k).copied().flatten().unwrap_or(self.mode) }
    }
    /// where a window is
    pub fn mode_of(&self, id: u64) -> Mode {
        self.find(id).map_or(self.mode, |(s, k, _)| self.mode_at(s, k))
    }
    /// on a screen's shown workspace
    pub fn mode_on(&self, s: usize) -> Mode {
        self.screens.get(s).map_or(self.mode, |x| self.mode_at(s, x.active))
    }
    /// on the workspace in use
    pub fn mode_here(&self) -> Mode {
        self.mode_on(self.screen)
    }

    pub fn find(&self, id: u64) -> Option<(usize, usize, usize)> {
        for (s, sc) in self.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                if let Some(i) = ws.wins.iter().position(|w| w.id == id) {
                    return Some((s, k, i));
                }
            }
        }
        None
    }

    pub fn win(&self, id: u64) -> Option<&Win> {
        let (s, k, i) = self.find(id)?;
        Some(&self.screens[s].wss[k].wins[i])
    }

    pub fn win_mut(&mut self, id: u64) -> Option<&mut Win> {
        let (s, k, i) = self.find(id)?;
        Some(&mut self.screens[s].wss[k].wins[i])
    }

    /// the window's screen position right now (gliding: where it is on its way)
    fn shown_at(&self, id: u64, now: Point<i32, Logical>) -> Point<f64, Logical> {
        match self.anims.get(&id) {
            Some(a) => {
                let t = self.progress(a);
                a.from + (a.to.to_f64() - a.from).upscale(t)
            }
            None => now.to_f64(),
        }
    }

    fn progress(&self, a: &Anim) -> f64 {
        if a.ms <= 0.0 {
            return 1.0;
        }
        motion(a.start.elapsed().as_secs_f64(), a.ms, a.v0, a.ease).0
    }

    /// a glide over (a bouncy one passes its end before it rests there)
    pub fn settled(&self, a: &Anim) -> bool {
        a.ms <= 0.0 || a.start.elapsed().as_secs_f64() >= a.ease.settle_s(a.ms)
    }

    /// how fast a glide moves now (logical px a second)
    fn velocity(&self, a: &Anim) -> Point<f64, Logical> {
        if a.ms <= 0.0 {
            return (0.0, 0.0).into();
        }
        let v = motion(a.start.elapsed().as_secs_f64(), a.ms, a.v0, a.ease).1;
        (a.to.to_f64() - a.from).upscale(v)
    }

    pub fn animating(&self) -> bool {
        // (a window waiting for its first picture (or hidden before it drew) isn't moving yet: it
        // kept every screen drawing each frame till it showed (#392); its commit wakes the loop)
        crate::zoom::moving() || crate::moves::moving() || self.room_for.is_some() || !self.anims.is_empty() || self.opening.values().any(|v| v.is_some()) || !self.sizing.is_empty() || !self.arriving.is_empty() || !self.fading.is_empty() || self.dragging.is_some() || self.pulled.is_some() || !self.closing.is_empty() || !self.restoring.is_empty() || !self.pulse.is_empty() || self.ghosts_until.is_some_and(|t| Instant::now() < t)
            || self.screens.iter().any(|s| s.wss.iter().any(|w| w.view.is_some() || w.zoom_view.is_some() || w.fling.is_some()))
    }

    /// 0 → 1 over the animation time, eased out (quick, then settling)
    fn eased(&self, start: Instant) -> f64 {
        Self::eased_ms(start, self.anim_ms, self.move_ease)
    }

    /// the same over `ms` (a window opening: its own time and feel)
    fn eased_ms(start: Instant, ms: u64, ease: Ease) -> f64 {
        if ms == 0 {
            return 1.0;
        }
        motion(start.elapsed().as_secs_f64(), ms as f64, 0.0, ease).0
    }

    /// whether one started at `start` is over
    fn over(start: Instant, ms: u64, ease: Ease) -> bool {
        ms == 0 || start.elapsed().as_secs_f64() >= ease.settle_s(ms as f64)
    }

    /// a size change's size right now
    /// the window of a workspace used last (minimised ones aside)
    fn used_last(&self, s: usize, k: usize) -> Option<u64> {
        let ws = &self.screens[s].wss[k];
        let shown = |id: &u64| ws.wins.iter().any(|w| w.id == *id && !w.minimized);
        // (Canvas: one that is in view first; the keys went to a window nobody could see (#357))
        if self.mode_at(s, k) == Mode::Drift && !self.desk.on {
            if let Some(f) = self.stack.iter().rev().copied().find(|id| shown(id) && self.in_view(s, k, *id)) {
                return Some(f);
            }
        }
        self.stack.iter().rev().copied().find(shown).or_else(|| ws.wins.iter().find(|w| !w.minimized).map(|w| w.id))
    }

    /// whether a window can be seen on its canvas as the view is (going) there: enough of it to know it by
    fn in_view(&self, s: usize, k: usize, id: u64) -> bool {
        let ws = &self.screens[s].wss[k];
        let Some(x) = ws.get(id) else { return false };
        if x.fullscreen || x.maxed.is_some() {
            return true;
        }
        let (Some(c), Some(room)) = (x.canvas, self.rooms.get(&self.screens[s].name)) else { return true };
        let z = ws.target_zoom();
        let view = Rectangle::<f64, Logical>::new(ws.cam, (room.w as f64 / z, room.h as f64 / z).into());
        c.to_f64().intersection(view).is_some_and(|i| i.size.w >= (c.size.w as f64).min(80.0) && i.size.h >= (c.size.h as f64).min(80.0))
    }

    /// who gets the keys once a window that was at `i` there is gone. Among floating ones, the one used
    /// before it: a neighbour in the list came up from behind it. Among tiles the one beside it, as
    /// Umbriel and Hyprland do: the nearest shown one on the left, else the first shown (a minimised
    /// one beside it was brought back (#9))
    fn next_after(&self, s: usize, k: usize, i: usize, floated: bool) -> Option<u64> {
        if floated || self.desk.on || self.mode_at(s, k) == Mode::Drift { return self.used_last(s, k); }
        let l = &self.screens[s].wss[k].wins;
        l[..i.min(l.len())].iter().rev().find(|w| !w.minimized).or_else(|| l.iter().find(|w| !w.minimized)).map(|w| w.id)
    }

    /// how much of a resized window's new picture shows over the old one: its text was somewhere
    /// else at once, laid out anew, while its frame had only set off
    fn mixed(&self, a: &SizeAnim) -> f32 {
        if a.whole { return 1.0; }
        let Some(t0) = a.drawn else { return 1.0 };
        let k = (t0.elapsed().as_secs_f64() * 1000.0 / (self.anim_ms as f64 * 0.45).clamp(1.0, 260.0)).min(1.0);
        (k * k * (3.0 - 2.0 * k)) as f32
    }

    /// a size change sent on to another size: the speed it had, along the new way
    fn size_v0(&self, a: &SizeAnim, from: Size<f64, Logical>, to: Size<i32, Logical>) -> f64 {
        let v = motion(a.start.elapsed().as_secs_f64(), self.anim_ms as f64, a.v0, self.move_ease).1;
        let (vx, vy) = ((a.to.w as f64 - a.from.w) * v, (a.to.h as f64 - a.from.h) * v);
        let (dx, dy) = (to.w as f64 - from.w, to.h as f64 - from.h);
        let dd = dx * dx + dy * dy;
        let most = 0.9 * 10.0 / (self.anim_ms as f64 / 1000.0).max(0.001);
        if dd > 1.0 { ((vx * dx + vy * dy) / dd).clamp(0.0, most) } else { 0.0 }
    }

    fn size_now(&self, a: &SizeAnim) -> Size<f64, Logical> {
        let t = motion(a.start.elapsed().as_secs_f64(), self.anim_ms as f64, a.v0, self.move_ease).0;
        let to = a.to.to_f64();
        // (a bouncy spring goes past it: a window made much smaller had a size below nothing on the way)
        let at = |from: f64, to: f64| (from + (to - from) * t).max(from.min(to) * 0.6).max(1.0);
        (at(a.from.w, to.w), at(a.from.h, to.h)).into()
    }
}

impl Default for Wm {
    fn default() -> Self {
        Wm::new()
    }
}

/// the usable part of a screen (without the bar's and dock's room) and the whole of it, on the
/// global layout
pub fn areas(space: &smithay::desktop::Space<WindowElement>, o: &Output) -> Option<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
    let geo = space.output_geometry(o)?;
    let zone = layer_map_for_output(o).non_exclusive_zone();
    let area = if zone.size.w > 0 && zone.size.h > 0 { Rectangle::new(geo.loc + zone.loc, zone.size) } else { geo };
    Some((area, geo))
}

impl<BackendData: Backend> AnvilState<BackendData> {
    /// the screens laid out: each where it was set to be, the rest to the right
    pub fn fixup_screens(&mut self) {
        let set: std::collections::BTreeMap<String, (i32, i32)> = self.wm.config.output.iter().filter_map(|(n, c)| c.position.map(|[x, y]| (n.clone(), crate::places::sane(x, y)))).collect();
        // (in the order they were first seen: one unplugged and back, or a monitor that slept, came last
        // and stood on the other side, left and right changed round)
        for o in self.space.outputs() {
            if !self.wm.screen_order.contains(&o.name()) {
                self.wm.screen_order.push(o.name());
            }
        }
        crate::shell::fixup_positions_with(&mut self.space, &set, &self.wm.screen_order);
        crate::screencopy::screens_now(&self.outputs());
    }

    pub(crate) fn outputs(&self) -> Vec<Output> {
        self.space.outputs().cloned().collect()
    }

    /// a screen of the layout's for every output there is (and the windows of one that went, to
    /// the first)
    pub(crate) fn sync_screens(&mut self) {
        let outs = self.outputs();
        let mut new = Vec::new();
        for o in &outs {
            if !self.wm.screens.iter().any(|s| s.name == o.name()) {
                self.wm.screens.push(Screen::new(&o.name()));
                new.push(o.name());
            }
        }
        if outs.is_empty() {
            return;
        }
        let gone: Vec<usize> = (0..self.wm.screens.len()).filter(|i| !outs.iter().any(|o| o.name() == self.wm.screens[*i].name)).collect();
        if !gone.is_empty() {
            let there: Vec<String> = outs.iter().map(|o| o.name()).collect();
            crate::zoom::only(&there);
            crate::behind::only(&there);
        }
        // (the screen the keys act on, by name: another one before it in the list going took its
        // number, and the workspace keys went to the next screen (#679))
        let keys_on = (!gone.is_empty()).then(|| self.wm.screens.get(self.wm.screen).map(|s| s.name.clone())).flatten();
        let any_gone = !gone.is_empty();
        // (the screen they go to: its size, for the floating windows to fit on it)
        let room = self.space.output_geometry(&outs[0]).map(|g| g.size);
        let mut came = false;
        for i in gone.into_iter().rev() {
            let sc = self.wm.screens.remove(i);
            came |= sc.wss.iter().any(|w| w.wins.iter().any(|w| Some(w.id) == self.wm.focused));
            let first = outs[0].name();
            if sc.wss.iter().any(|w| !w.wins.is_empty()) && sc.name != "pending" {
                let ids: Vec<u64> = sc.wss.iter().flat_map(|w| w.wins.iter().map(|w| w.id)).collect();
                // (some of them another gone screen's: they are on the next one now)
                for a in &mut self.wm.away {
                    for (_, on) in a.put.iter_mut().filter(|(id, _)| ids.contains(id)) {
                        if *on == sc.name {
                            *on = first.clone();
                        }
                    }
                }
                self.wm.away.retain(|a| a.screen.name != sc.name);
                self.wm.away.push(layout::Away { screen: sc.clone(), desk: self.wm.desk.on, put: ids.into_iter().map(|id| (id, first.clone())).collect() });
            }
            if let Some(t) = self.wm.screens.iter_mut().find(|s| s.name == first) {
                for (k, mut ws) in sc.wss.into_iter().enumerate() {
                    // (a floating window keeps its place on the screen it was on: from a bigger
                    // one it could be wholly off this one (x 2100 on a 1920 screen), so it's
                    // moved in, and made smaller if it's bigger than the screen (#19))
                    if let Some(room) = room {
                        for w in ws.wins.iter_mut() {
                            if let Some(r) = w.float_rect.as_mut() {
                                *r = crate::layout::fit_in(*r, room);
                            }
                        }
                    }
                    // (the ones Show Desktop put away there: with the desktop shown here too, they
                    // join its list; else they come back. The list was dropped, and the next toggle
                    // couldn't bring them back (#152))
                    if !ws.hidden_by_desktop.is_empty() {
                        if t.wss[k].hidden_by_desktop.is_empty() {
                            for w in ws.wins.iter_mut().filter(|w| ws.hidden_by_desktop.contains(&w.id)) {
                                w.minimized = false;
                            }
                        } else {
                            t.wss[k].hidden_by_desktop.extend(ws.hidden_by_desktop.iter().copied());
                        }
                    }
                    t.wss[k].wins.extend(ws.wins);
                }
            }
        }
        // (the focused window came over from a screen that went, onto a workspace that isn't the
        // one shown there: that workspace shown, so the window with the keys is one you can see
        // (#47: it kept them, hidden)). Only when a screen went: done at every layout, it took each
        // switch to another workspace straight back to the focused window's (Super+2 did nothing)
        if let Some(f) = self.wm.focused.filter(|_| any_gone) {
            if let Some((s, k, _)) = self.wm.find(f) {
                if self.wm.screens[s].active != k {
                    // (the one shown there comes back with that screen: windows_back)
                    let was = self.wm.turned_to.take().filter(|t| t.0 == self.wm.screens[s].name && t.2 == self.wm.screens[s].active).map_or(self.wm.screens[s].active, |t| t.1);
                    self.wm.turned_to = Some((self.wm.screens[s].name.clone(), was, k));
                    self.wm.screens[s].active = k;
                }
                if came {
                    // (and in sight there: it came in off the strip's end, or behind a fullscreen
                    // window, and what you typed went to it unseen. That one has the keys then: a game
                    // isn't taken out of fullscreen by another screen going)
                    let ws = &self.wm.screens[s].wss[k];
                    let own = |g: &u64| self.wm.windows.get(&f).zip(self.wm.windows.get(g)).is_some_and(|(me, fw)| self.belongs_to(me, fw));
                    let to = if ws.get(f).is_some_and(|w| w.fullscreen) { f } else { ws.full_over(f).into_iter().find(|g| !own(g)).unwrap_or(f) };
                    self.wm.screens[s].wss[k].focus = Some(to);
                    self.wm.keys_to = Some(to);
                }
            }
        }
        // (the places on a screen that went: a window's size was looked up there as well)
        if any_gone {
            let there: Vec<String> = self.wm.screens.iter().map(|s| s.name.clone()).collect();
            self.wm.places.retain(|n, _| there.contains(n));
        }
        match keys_on.map(|n| self.wm.screens.iter().position(|s| s.name == n)) {
            Some(Some(i)) => self.wm.screen = i,
            // (that screen itself went: the one its windows went to)
            Some(None) => self.wm.screen = self.wm.screens.iter().position(|s| s.name == outs[0].name()).unwrap_or(0),
            None => {}
        }
        self.wm.screen = self.wm.screen.min(self.wm.screens.len().saturating_sub(1));
        for name in new {
            self.windows_back(&name);
        }
    }

    /// a screen that's on again gets its windows back, where they were: they stayed piled up on
    /// the other screen each time a monitor was switched off or went to sleep
    fn windows_back(&mut self, name: &str) {
        let Some(i) = self.wm.away.iter().position(|a| a.screen.name == name) else { return };
        let away = self.wm.away.remove(i);
        let Some(new) = self.wm.screens.iter().position(|s| s.name == name) else { return };
        let same = away.desk == self.wm.desk.on;
        let sc = layout::give_back(&mut self.wm.screens, away, same);
        // (another gone screen's among them: here now)
        for w in sc.wss.iter().flat_map(|w| &w.wins) {
            for a in &mut self.wm.away {
                if let Some(on) = a.put.get_mut(&w.id) {
                    *on = name.to_string();
                }
            }
        }
        tracing::info!("screen {name} is back: {} windows with it", sc.wss.iter().map(|w| w.wins.len()).sum::<usize>());
        // (what came to it before that, from a screen that went at the same time, stays with it. It was
        // dropped: those windows ran on, on no screen and in no list)
        let had = std::mem::replace(&mut self.wm.screens[new], sc);
        self.wm.screens[new].take_in(had);
        // (the window with the keys went with it: on the workspace it's on, and that screen in use)
        if let Some((s, k, _)) = self.wm.focused.and_then(|f| self.wm.find(f)).filter(|(s, _, _)| *s == new) {
            self.wm.screens[s].active = k;
            self.wm.screens[s].wss[k].focus = self.wm.focused;
            self.wm.screen = s;
            // (the workspace the other screen had turned to for it: back to the one it showed. It
            // stayed there, so a monitor off and on again changed the workspace of another)
            if let Some((on, was, now)) = self.wm.turned_to.take() {
                if let Some(o) = self.wm.screens.iter_mut().find(|x| x.name == on && x.name != name && x.active == now) {
                    o.active = was;
                }
            }
        }
    }

    /// the pointer put in the middle of the main screen (Settings → Displays → Main monitor; none
    /// picked: the biggest). At the start, as each screen comes on, until the mouse is moved: the
    /// screens come on in no set order, and the pointer started at the layout's 0,0 (on no screen
    /// here) went to whichever was nearest when it first moved
    pub fn place_pointer_on_main(&mut self, force: bool) {
        if (!force && self.extras.pointer_moved) || self.is_locked() {
            return;
        }
        let want = crate::config::main_screen(&self.wm.config);
        let outs: Vec<(String, smithay::utils::Rectangle<i32, smithay::utils::Logical>)> = self.space.outputs().filter_map(|o| Some((o.name(), self.space.output_geometry(o)?))).collect();
        let pick = outs.iter().find(|(n, _)| want.as_deref() == Some(n.as_str())).or_else(|| {
            outs.iter().max_by(|a, b| (a.1.size.w as i64 * a.1.size.h as i64).cmp(&(b.1.size.w as i64 * b.1.size.h as i64)).then_with(|| b.0.cmp(&a.0)))
        });
        let Some((name, g)) = pick.cloned() else { return };
        tracing::info!("pointer on the main screen {name}{}", if want.as_deref() == Some(name.as_str()) { "" } else { " (the biggest: none picked, or the picked one isn't on)" });
        let at: smithay::utils::Point<f64, smithay::utils::Logical> = (g.loc.x as f64 + g.size.w as f64 / 2.0, g.loc.y as f64 + g.size.h as f64 / 2.0).into();
        let pointer = self.pointer.clone();
        let under = self.surface_under(at);
        pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: at, serial: smithay::utils::SERIAL_COUNTER.next_serial(), time: self.clock.now().as_millis() });
        pointer.frame(self);
        self.sync_screens();
        if let Some(i) = self.wm.screens.iter().position(|s| s.name == name) {
            // (the keys go over with it, to that screen's window: only the screen was changed,
            // and typing stayed with the old screen's app while the keys' actions found nothing (#649))
            let menu_keys = matches!(self.seat.get_keyboard().and_then(|k| k.current_focus()), Some(crate::focus::KeyboardFocusTarget::LayerSurface(_)));
            self.wm.screen = i;
            if force && !menu_keys && self.wm.focused.is_some_and(|f| self.wm.find(f).is_some_and(|(s, _, _)| s != i)) {
                let f = self.screen_focus(i).filter(|id| self.wm.windows.contains_key(id) && !self.wm.leaving.contains(id));
                self.wm_focus(f);
                self.wm.screen = i;
            }
            self.wm.pointer_on = Some(name.clone());
        }
        self.wm_hover();
    }

    pub(crate) fn screen_under_pointer(&self) -> usize {
        let at = self.pointer.current_location();
        self.space
            .output_under(at)
            .next()
            .and_then(|o| self.wm.screens.iter().position(|s| s.name == o.name()))
            .unwrap_or(self.wm.screen)
    }

    /// a new window: on the screen the pointer is on, beside the focused one, focused
    pub fn wm_add(&mut self, w: WindowElement) {
        self.sync_screens();
        let id = win_id(&w);
        if self.wm.windows.contains_key(&id) {
            return;
        }
        self.wm.windows.insert(id, w.clone());
        if self.wm.screens.is_empty() {
            self.wm.screens.push(Screen::new("pending"));
        }
        let s = self.screen_under_pointer().min(self.wm.screens.len() - 1);
        // (Desktop mode: a window an app opens by itself while you're in another doesn't take the
        // keys from it; see new_window_takes_keys)
        let takes = self.new_window_takes_keys(&w);
        let screen_was = self.wm.screen;
        let keys_were = (self.wm.focused, screen_was);
        self.wm.screen = s;
        // (Tiling, Hyprland's way: it splits the tile under the pointer, on the pointer's side of
        // it; no tile there: the focused one)
        let p = self.pointer.current_location();
        let under = self
            .space
            .element_under(p)
            .map(|(e, _)| (win_id(e), self.space.element_bbox(e)))
            // (its tile, which is what's split: the window's own box is another shape by a border,
            // and a square one was taken the other way than it's split (#912))
            .and_then(|(i, b)| self.wm.places.get(&self.wm.screens[s].name).and_then(|l| l.iter().find(|x| x.id == i)).map(|x| x.rect).or(b).map(|b| (i, b)))
            .filter(|(i, _)| self.wm.screens[s].ws().get(*i).is_some_and(|x| !x.floating && !x.minimized));
        let split_at = under.map(|(i, b)| {
            let c = b.loc.to_f64() + b.size.to_f64().downscale(2.0).to_point();
            (i, if layout::wide(b.size) { p.x < c.x } else { p.y < c.y })
        });
        let prev_focus = self.wm.screens[s].ws().focus;
        // (the window it's a dialog of: on the canvas it goes over that one's middle)
        let over = self.wm.windows.iter().find(|(p, x)| **p != id && child_of(&w, x)).map(|(p, _)| *p);
        let ws = self.wm.screens[s].ws_mut();
        ws.split_at = split_at.or(prev_focus.map(|f| (f, false)));
        let at = ws.focus.and_then(|f| ws.wins.iter().position(|x| x.id == f)).map_or(ws.wins.len(), |i| i + 1);
        let mut win = Win::new(id);
        // (Hyprland's own default: dialogs and fixed-size windows float)
        win.floating = is_dialog(&w);
        win.over = over;
        // (an X11 window says its size before it shows: a floating one keeps it)
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() {
            self.wm.x11_new.retain(|_, t| t.elapsed() < Duration::from_secs(3));
            self.wm.x11_new.insert(id, Instant::now());
            let g = x.geometry().size;
            if g.w > 1 && g.h > 1 {
                win.natural = g;
            }
            self.wm.asked_at.insert(id, x.geometry().loc);
            // (kept over the others: over the tiles, not one of them)
            win.floating |= x.is_above();
        }
        if self.wm.desk.on {
            crate::desk::desk_new(&mut win);
        }
        // (an X11 window that asked for fullscreen before it showed (games do): fullscreen here too)
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() { if x.is_fullscreen() { win.fullscreen = true; } }
        // (and one that comes back maximised as it was left: maximised on the desktop. It showed
        // at its normal size with the app's restore button (#526))
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() {
            if self.wm.desk.on && x.is_maximized() && !win.fullscreen {
                win.maxed = Some(win.natural);
            }
        }
        ws.wins.insert(at, win);
        if takes || ws.focus.is_none() {
            ws.focus = Some(id);
        }
        self.wm.stack.push(id);
        if self.wm.open_ms > 0 {
            self.wm.opening.insert(id, None);
        }
        // (the size it will get, before its first picture: the right size from the start)
        if let Some(t) = w.0.toplevel() {
            t.with_pending_state(|st| {
                st.decoration_mode = Some(smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode::ServerSide);
            });
        }
        self.wm.newcomers.push((id, takes, keys_were));
        self.wm.room_for = (self.wm.anim_ms > 0).then(Instant::now);
        self.wm.strip_was = self.wm.find(id).map(|(s, k, _)| (id, self.wm.screens[s].wss[k].scroll));
        self.relayout();
        if takes {
            self.wm_focus(Some(id));
        } else {
            // (The keys left where they are, and the new one put just under the window that has
            // them, as Windows and Plasma do: it doesn't cover what you're doing. The taskbar
            // shows it, asking for you, till it's clicked)
            self.wm.screen = screen_was;
            self.wm.stack.retain(|x| *x != id);
            // (one the app in front opened itself: over it, not behind it, the keys still its own)
            let over = self.wm.focused.and_then(|f| self.wm.windows.get(&f)).is_some_and(|f| kin_of(&w, f)) as usize;
            let under = self.wm.focused.and_then(|f| self.wm.stack.iter().position(|x| *x == f)).map_or(self.wm.stack.len(), |i| i + over);
            self.wm.stack.insert(under, id);
            self.wm.attention.retain(|x| *x != id);
            self.wm.attention.push(id);
            w.set_activate(false);
            self.restack();
            self.wm.ipc_dirty = true;
            tracing::info!("a new window opened by an app while another had the keys: not given them (Desktop mode)");
        }
    }

    /// a Wayland window says which app it is only after it was added: its app's rule taken with the
    /// first commit that has the name, before it draws anything
    pub fn wm_app_rule_first(&mut self, surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) {
        if self.wm.config.apps.app.is_empty() || self.wm.newcomers.is_empty() {
            return;
        }
        let Some(w) = self.wm.newcomers.iter().filter_map(|x| self.wm.windows.get(&x.0)).find(|w| w.0.toplevel().is_some_and(|t| t.wl_surface() == surface)).cloned() else { return };
        self.wm_app_rule(&w);
    }

    /// Settings → Windows → App rules: a new window put on its app's workspace and screen, and opened
    /// as the rule says. Its dialogs stay with it, wherever that is
    pub fn wm_app_rule(&mut self, w: &WindowElement) {
        let id = win_id(w);
        let app = window_names(w).1;
        // (once: what you do with the window after that is yours)
        if app.is_empty() || self.wm.ruled.contains(&id) {
            return;
        }
        self.wm.ruled.push(id);
        let Some(rule) = self.wm.config.apps.of(&app).cloned() else { return };
        let Some((took, (had, screen_was))) = self.wm.newcomers.iter().find(|x| x.0 == id).map(|x| (x.1, x.2)) else { return };
        if is_dialog(w) {
            return;
        }
        let Some((s, k, i)) = self.wm.find(id) else { return };
        let t = self.wm.screens.iter().position(|x| !rule.screen.is_empty() && x.name == rule.screen).unwrap_or(s);
        let to = if (1..=layout::WORKSPACES).contains(&rule.workspace) { rule.workspace - 1 } else if t == s { k } else { self.wm.screens[t].active };
        let moved = (t, to) != (s, k);
        if moved {
            let mut win = self.wm.screens[s].wss[k].wins.remove(i);
            win.canvas = None;
            // (the window used last on the workspace it leaves has the focus there again)
            self.wm.screens[s].wss[k].focus = self.wm.used_last(s, k);
            let ws = &mut self.wm.screens[t].wss[to];
            ws.wins.push(win);
            ws.focus = Some(id);
        }
        let desk = self.wm.desk.on;
        let bar = crate::desk::bar_h(w);
        let canvas = self.wm.mode_at(t, to) == Mode::Drift;
        if let Some(x) = self.wm.win_mut(id) {
            match rule.how.as_str() {
                "float" => {
                    x.floating = true;
                    x.float_rect = None;
                    match rule.size() {
                        // (in Desktop mode its place comes with its first picture: desk_first_size)
                        Some((a, b)) if !desk => {
                            x.natural = Size::from((a, b + bar));
                            x.desk_wait = false;
                            // (Canvas: placed anew at that size, and told it)
                            if canvas { x.canvas = None; x.guessed = false; x.want_size = true; }
                        }
                        Some(_) => {}
                        None => { x.desk_wait = true; x.natural = Size::default(); }
                    }
                }
                "tile" if !desk => { x.floating = false; x.float_rect = None; x.desk_wait = false; }
                "max" if !x.fullscreen => x.maxed = Some(x.natural),
                "full" => x.fullscreen = true,
                _ => {}
            }
            if x.desk_wait {
                if let Some(t) = w.0.toplevel() { t.with_pending_state(|st| st.size = None); }
            }
        }
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface().filter(|_| rule.how == "full") { let _ = x.set_fullscreen(true); }
        let go = took && self.wm.config.apps.follow;
        tracing::info!("app rule: {} on {} workspace {}, {:?}{}", window_names(w).1, self.wm.screens[t].name, to + 1, rule.how, if moved && !go { ", quietly" } else { "" });
        if moved && !go {
            // (it doesn't take the keys from where you are, now or with its first picture)
            for n in self.wm.newcomers.iter_mut().filter(|n| n.0 == id) { n.1 = false; }
            // (it never had them: they stay where they are, and so does the screen the keys act on)
            if !took {
                self.relayout();
                self.restack();
                return;
            }
            // (back to the window that had them, which may be on another screen than the pointer)
            self.wm.screen = screen_was.min(self.wm.screens.len() - 1);
            self.relayout();
            let had = had.filter(|h| self.wm.windows.contains_key(h) && self.wm.find(*h).is_some_and(|(s, k, _)| self.wm.screens[s].active == k));
            let back = had.or_else(|| self.wm.screens[self.wm.screen].ws().focus);
            self.wm_focus(back);
            return;
        }
        if moved && self.wm.screens[t].active != to {
            self.switch_workspace(t, to);
        }
        // (one that was shown without the keys leaves the screen they act on as it is)
        if took { self.wm.screen = t; }
        self.relayout();
        if go { self.wm_focus(Some(id)); }
        if moved && t != s && go { self.pointer_to_screen(t); }
    }

    /// Whether a new window gets the keys. Always, but in Desktop mode: there, as on Windows and
    /// Plasma, a window an app opens by itself while you're working in another one is shown but
    /// doesn't take the keys away (a game went on without its keys when it, or something else,
    /// opened a window). It still gets them when:
    /// - no window has them (or a menu of the shell's has);
    /// - you started it: a key that runs a command, the launcher, the taskbar, a desktop icon, a
    ///   few seconds ago;
    /// - it's the first window of an app that had none (an app started from a terminal or by
    ///   another app);
    /// - it belongs to the window that has the keys (its dialog: a file picker, "Save changes?");
    /// - the app asked for it with a token it got for your click or key (xdg-activation: what GTK,
    ///   Qt and the browsers do for a window you opened with a key or a menu).
    /// Settings → Desktop → "New windows take the focus" (desktop.newWindows = "focus") turns it off.
    fn new_window_takes_keys(&mut self, w: &WindowElement) -> bool {
        // (a game's own window over its picture (sats.rs), in any mode: the game keeps the keys)
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface().filter(|x| crate::sats::floats_free(x)) {
            let main = self.sat_main(x);
            if main.is_some() && main == self.wm.focused {
                return false;
            }
        }
        if !self.wm.desk.on || self.wm.desk.new_focus_always {
            return true;
        }
        let now = Instant::now();
        self.wm.activated.retain(|(_, t)| now.duration_since(*t) < Duration::from_secs(10));
        let Some(keyboard) = self.seat.get_keyboard() else { return true };
        // (the window that has them: the focused one, when the keys are really with a window)
        if !matches!(keyboard.current_focus(), Some(crate::focus::KeyboardFocusTarget::Window(_))) {
            return true;
        }
        let Some(has) = self.wm.focused.filter(|f| self.wm.win(*f).is_some_and(|x| !x.minimized)).and_then(|f| self.wm.windows.get(&f).cloned()) else { return true };
        if self.wm.user_launch.is_some_and(|t| now.duration_since(t) < Duration::from_secs(4)) {
            return true;
        }
        use smithay::reexports::wayland_server::Resource;
        if let Some(surface) = w.wl_surface() {
            let sid = surface.id();
            if let Some(i) = self.wm.activated.iter().position(|(a, _)| *a == sid) {
                self.wm.activated.remove(i);
                return true;
            }
        }
        // (its dialog)
        if let (Some(t), Some(ht)) = (w.0.toplevel(), has.0.toplevel()) {
            if t.parent().is_some_and(|p| p == *ht.wl_surface()) {
                return true;
            }
        }
        #[cfg(feature = "xwayland")]
        if let (Some(x), Some(hx)) = (w.0.x11_surface(), has.0.x11_surface()) {
            if x.is_transient_for() == Some(hx.window_id()) {
                return true;
            }
        }
        // (the first window of its app: no other window is the same program's)
        let same = |a: &WindowElement, b: &WindowElement| -> bool {
            #[cfg(feature = "xwayland")]
            if let (Some(x), Some(y)) = (a.0.x11_surface(), b.0.x11_surface()) {
                return match (x.pid(), y.pid()) {
                    (Some(p), Some(q)) => p == q,
                    _ => !x.class().is_empty() && x.class() == y.class(),
                };
            }
            match (a.0.toplevel(), b.0.toplevel()) {
                (Some(x), Some(y)) => x.wl_surface().client().is_some_and(|c| y.wl_surface().client().is_some_and(|d| c.id() == d.id())),
                _ => false,
            }
        };
        let id = win_id(w);
        !self.wm.windows.iter().any(|(i, o)| *i != id && same(w, o))
    }

    /// an X11 window's hints changed: one that turns out to be a dialog (a fixed size, a dialog's
    /// type, a parent) within a moment of showing floats at its own size, as if it had said so
    /// before it showed. GTK says its fixed size only then, so its dialogs were tiled
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_hints(&mut self, x: &smithay::xwayland::X11Surface) {
        let Some(w) = self.wm.windows.values().find(|w| w.0.x11_surface() == Some(x)).cloned() else { return };
        let id = win_id(&w);
        if !self.wm.x11_new.get(&id).is_some_and(|t| t.elapsed() < Duration::from_secs(2)) || !is_dialog(&w) {
            return;
        }
        let g = x.geometry().size;
        let size = x.min_size().filter(|m| m.w > 1 && m.h > 1).unwrap_or(g);
        let Some(win) = self.wm.win_mut(id) else { return };
        if win.floating {
            return;
        }
        win.floating = true;
        win.float_rect = None;
        if size.w > 1 && size.h > 1 {
            win.natural = size;
        }
        tracing::info!("x11: {} floats (a dialog by its hints), {}x{}", x.class(), size.w, size.h);
        self.relayout();
    }

    /// windows minimised or brought back since the last look (by a key, the taskbar, a title bar,
    /// Show Desktop): one put away shrinks into the bar as a ghost of its last picture (ghost.rs),
    /// one brought back grows out of the same point (window_fx). Before the layout unmaps them
    fn min_watch(&mut self) {
        let ids: Vec<u64> = self.wm.windows.keys().copied().collect();
        for id in ids {
            let min = self.wm.win(id).is_some_and(|x| x.minimized);
            if min == self.wm.min_seen.contains(&id) {
                continue;
            }
            let Some(w) = self.wm.windows.get(&id).cloned() else { continue };
            // (an X11 app told: a game stops drawing meanwhile, and starts again)
            #[cfg(feature = "xwayland")]
            if let Some(x) = w.0.x11_surface() {
                let _ = x.set_minimized(min);
            }
            if min {
                self.wm.min_seen.insert(id);
                // (half way back already: put away from there)
                let from = self.wm.restoring.remove(&id).map_or(0.0, |(t0, _, p0)| p0 * (1.0 - Wm::eased_ms(t0, self.wm.open_ms, self.wm.open_ease)));
                let Some(at) = self.space.element_location(&w) else { continue };
                let size = SpaceElement::geometry(&w).size;
                let Some(o) = self.space.outputs().find(|o| w.home().as_deref() == Some(o.name().as_str())).cloned() else { continue };
                let to = self.min_target(&o, at, size);
                self.wm.min_to.insert(id, to);
                if self.wm.close_ms == 0 || self.wm.leaving.contains(&id) {
                    continue;
                }
                let Some(pic) = w.decoration_state().last.take() else { continue };
                let ms = self.wm.close_ms as f64;
                crate::ghost::on(&o).0.borrow_mut().push(crate::ghost::Ghost {
                    at,
                    size,
                    start: Instant::now(),
                    ms,
                    ease: self.wm.close_ease,
                    style: self.wm.close_style,
                    layer: None,
                    zoom: self.window_zoom(&w),
                    pic,
                    ids: Vec::new(),
                    commit: Default::default(),
                    to: Some(to - at.to_f64()),
                    win: Some(id),
                    from: from.clamp(0.0, 1.0),
                    glass: None,
                    mine: Vec::new(),
                });
                let until = Instant::now() + Duration::from_millis(ms as u64 + 50);
                self.wm.ghosts_until = Some(self.wm.ghosts_until.map_or(until, |t| t.max(until)));
            } else {
                self.wm.min_seen.remove(&id);
                // (still on its way into the bar: back out from where it got to)
                let mut p0 = 1.0;
                for o in self.space.outputs() {
                    crate::ghost::on(o).0.borrow_mut().retain(|g| {
                        if g.win != Some(id) || g.done() {
                            return true;
                        }
                        p0 = g.eased();
                        false
                    });
                }
                if let (Some(to), true) = (self.wm.min_to.remove(&id), self.wm.open_ms > 0) {
                    self.wm.restoring.insert(id, (Instant::now(), to, p0));
                }
            }
        }
    }

    /// where a window minimised goes: the bar (the panel taking the most room off the window's
    /// screen), at the window's middle along it; none: the screen's bottom edge
    fn min_target(&self, o: &Output, at: Point<i32, Logical>, size: Size<i32, Logical>) -> Point<f64, Logical> {
        let og = self.space.output_geometry(o).unwrap_or_default();
        let mid = (at.x as f64 + size.w as f64 / 2.0, at.y as f64 + size.h as f64 / 2.0);
        let map = smithay::desktop::layer_map_for_output(o);
        let bar = map
            .layers()
            .filter_map(|l| match l.cached_state().exclusive_zone {
                smithay::wayland::shell::wlr_layer::ExclusiveZone::Exclusive(n) if n > 0 => map.layer_geometry(l).map(|g| (n, g)),
                _ => None,
            })
            .max_by_key(|(n, _)| *n)
            .map(|(_, g)| g);
        match bar {
            Some(g) => {
                let (x, y, w, h) = ((og.loc.x + g.loc.x) as f64, (og.loc.y + g.loc.y) as f64, g.size.w as f64, g.size.h as f64);
                if w >= h { (mid.0.clamp(x, x + w), y + h / 2.0).into() } else { (x + w / 2.0, mid.1.clamp(y, y + h)).into() }
            }
            None => (mid.0.clamp(og.loc.x as f64, (og.loc.x + og.size.w) as f64), (og.loc.y + og.size.h) as f64).into(),
        }
    }

    /// a window gone (closed, or an X11 one unmapped)
    pub fn wm_remove(&mut self, w: &WindowElement) {
        let id = win_id(w);
        // (its last picture fades where it was, at the zoom it was shown at: ghost.rs)
        let zoom = self.window_zoom(w);
        if self.wm.close_ms > 0 {
            let pic = w.decoration_state().last.take();
            if let (Some(at), Some(pic)) = (self.space.element_location(w), pic) {
                let home = w.home();
                let output = self.space.outputs().find(|o| home.as_deref() == Some(o.name().as_str())).cloned();
                if let Some(o) = output {
                    let ms = self.wm.close_ms as f64;
                    crate::ghost::on(&o).0.borrow_mut().push(crate::ghost::Ghost {
                        at,
                        size: SpaceElement::geometry(w).size,
                        start: Instant::now(),
                        ms,
                        ease: self.wm.close_ease,
                        style: self.wm.close_style,
                        layer: None,
                        zoom,
                        pic,
                        ids: Vec::new(),
                        commit: Default::default(),
                        to: None,
                        win: None,
                        from: 0.0,
                        glass: None,
                        mine: Vec::new(),
                    });
                    self.wm.ghosts_until = Some(Instant::now() + Duration::from_millis(ms as u64 + 50));
                }
            }
        }
        w.decoration_state().last = None;
        self.wm.windows.remove(&id);
        self.wm.anims.remove(&id);
        self.wm.opening.remove(&id);
        self.wm.x11_new.remove(&id);
        self.wm.asked_at.remove(&id);
        self.wm.full_on.remove(&id);
        self.wm.sizing.remove(&id);
        self.wm.sizes.remove(&id);
        self.wm.leaving.remove(&id);
        self.wm.closing.remove(&id);
        // (its fades and the rest go with it: one left behind kept animating() true, and both
        // screens drawing every frame for ever (#5))
        self.wm.fading.remove(&id);
        self.wm.arriving.remove(&id);
        self.wm.pulse.remove(&id);
        self.wm.sending.remove(&id);
        self.wm.titles_seen.remove(&id);
        // (one closed before it was ever focused stayed in the list for good: every such window
        // one more number to look through at each status (#929))
        self.wm.attention.retain(|x| *x != id);
        self.wm.ruled.retain(|x| *x != id);
        self.wm.newcomers.retain(|x| x.0 != id);
        self.wm.asked.remove(&id);
        if self.wm.pulled.is_some_and(|p| p.id == id) { self.wm.pulled = None; }
        self.wm.stack.retain(|x| *x != id);
        let mut next = None;
        if let Some((s, k, i)) = self.wm.find(id) {
            let here = s == self.wm.screen && k == self.wm.screens[s].active;
            let gone = self.wm.screens[s].wss[k].wins.remove(i);
            if self.wm.screens[s].wss[k].focus == Some(id) {
                let rest = self.wm.next_after(s, k, i, gone.floating);
                // (a fullscreen window's dialog closed: the keys back to it, not to a window
                // behind it that happens to be beside the dialog (#964))
                let f = self.full_first(s, k, rest);
                self.wm.screens[s].wss[k].focus = f;
                if here {
                    next = f;
                }
            }
        }
        self.space.unmap_elem(w);
        self.relayout();
        if self.wm.focused == Some(id) || self.wm.focused.is_none() {
            self.wm.focused = None;
            // (you're typing in a panel (Settings' search): the next window is the active one, and
            // the keys stay in the panel till it's gone. A window closing anywhere took them)
            self.wm.keys_stay = self.panel_has_keys();
            self.wm_focus_next(next);
            self.wm.keys_stay = false;
        }
    }

    /// the keys to the next window, once the one that had them went. Out of view on the Canvas (none
    /// there is in it): the view goes to it, so it's never one you can't see
    fn wm_focus_next(&mut self, next: Option<u64>) {
        match next.and_then(|id| self.wm.find(id)) {
            Some((s, k, i)) if self.wm.screens[s].active == k && self.wm.mode_at(s, k) == Mode::Drift && !self.wm.desk.on => {
                let id = self.wm.screens[s].wss[k].wins[i].id;
                if self.wm.in_view(s, k, id) { self.wm_focus(next) } else { self.focus_reveal(id) }
            }
            _ => self.wm_focus(next),
        }
    }

    /// windows closed without saying (a client gone): out of the layout
    fn prune(&mut self) {
        let dead: Vec<WindowElement> = self.wm.windows.values().filter(|w| !w.alive()).cloned().collect();
        for w in dead {
            self.wm_remove(&w);
        }
    }

    /// everything placed where the mode has it, now
    pub fn relayout(&mut self) {
        self.sync_screens();
        self.min_watch();
        let desk = self.wm.desk.on;
        // (Desktop mode: maximised fills the free part of the screen, no gaps)
        let look = if desk { Look { gap_out: 0, ..self.wm.look } } else { self.wm.look };
        let mut shown: Vec<u64> = Vec::new();
        let placing = Instant::now();
        for o in self.outputs() {
            let Some((area, full)) = areas(&self.space, &o) else { continue };
            let Some(s) = self.wm.screens.iter().position(|x| x.name == o.name()) else { continue };
            self.wm.rooms.insert(o.name(), area.size);
            let mode = self.wm.mode_on(s);
            // (a tile gone to with a maximised window over it: that one goes back to its place, as
            // on Hyprland. It stayed under them, over its own place; a floating one stayed over
            // every tile, the one with the keys too. Not while Alt+Tab only passes over them, nor
            // for a new one that hasn't shown yet: it may be the maximised window's own dialog)
            if !desk && mode != Mode::Drift && self.wm.cycle.is_none() {
                let new: Vec<u64> = self.wm.newcomers.iter().map(|x| x.0).collect();
                let part = Size::from((area.size.w * 3 / 5, area.size.h * 3 / 5));
                for id in maxed_behind(self.wm.screens[s].ws(), &self.wm.stack, mode, &new) {
                    if let Some(w) = self.wm.screens[s].ws_mut().get_mut(id) { unmax(w, part); }
                }
            }
            let before = if mode == Mode::Tiling { self.wm.places.get(&o.name()).cloned().unwrap_or_default() } else { Vec::new() };
            let mut places = layout::arrange(self.wm.screens[s].ws_mut(), mode, area, full, look);
            // (in front last: tiles, then by when they were raised, then floating and fullscreen ones)
            let stack = self.wm.stack.clone();
            places.sort_by_key(|p| (p.above, stack.iter().position(|x| *x == p.id).unwrap_or(0)));
            let mut full_win = None;
            // (a new window that hasn't drawn yet: the others make room as it comes, not before.
            // They went while there was nothing to go for, and it came to a gap. Not for long)
            let was: Vec<u64> = self.wm.places.get(&o.name()).map_or(Vec::new(), |l| l.iter().filter(|p| p.tiled).map(|p| p.id).collect());
            let new = |id: u64| self.wm.newcomers.iter().any(|n| n.0 == id);
            let wait = self.wm.room_for.is_some_and(|t| t.elapsed() < ROOM_WAIT)
                && places.iter().any(|p| p.tiled && new(p.id) && self.wm.windows.get(&p.id).is_some_and(|w| SpaceElement::geometry(w).size.is_empty()));
            let wait: Vec<u64> = if wait { places.iter().filter(|p| p.tiled && !new(p.id) && was.contains(&p.id)).map(|p| p.id).collect() } else { Vec::new() };
            for p in &places {
                let Some(w) = self.wm.windows.get(&p.id).cloned() else { continue };
                if wait.contains(&p.id) && self.space.element_location(&w).is_some() {
                    shown.push(p.id);
                    continue;
                }
                // (a column wholly off the screen: not mapped, it would show on the next screen)
                let column = mode == Mode::Tiling && !self.wm.win(p.id).is_some_and(|x| x.floating);
                if column && !p.rect.overlaps(full) {
                    // (it slides off with the strip first, then it's gone: it went at once, and
                    // the others slid over the empty place)
                    let on = self.space.element_location(&w).is_some_and(|at| Rectangle::new(at, SpaceElement::geometry(&w).size).overlaps(full));
                    if self.wm.anim_ms > 0 && !self.wm.growing && (on || self.wm.anims.contains_key(&p.id)) {
                        self.place(&w, p.id, p.rect.loc);
                        if self.wm.anims.contains_key(&p.id) {
                            self.wm.leaving.insert(p.id);
                        } else {
                            self.wm.leaving.remove(&p.id);
                        }
                    }
                    continue;
                }
                // (back from off the screen: in from where its column was)
                if column && self.wm.anim_ms > 0 && self.space.element_location(&w).is_none() {
                    if let Some(b) = before.iter().find(|b| b.id == p.id && !b.rect.overlaps(full)) {
                        self.space.map_element(w.clone(), b.rect.loc, false);
                    }
                }
                let fullscreen = self.wm.win(p.id).is_some_and(|x| x.fullscreen);
                if fullscreen {
                    full_win = Some(w.clone());
                }
                let maxed = self.wm.win(p.id).is_some_and(|x| x.maxed.is_some());
                // (Desktop mode's title bar: on a floating window that takes Bedrock's decorations)
                let bar = desk && self.wm.desk.titlebars && !fullscreen && !p.tiled && crate::desk::wants_bar(&w);
                {
                    let mut st = w.decoration_state();
                    st.is_ssd = bar;
                    if bar {
                        st.header_bar.title = window_names(&w).0;
                        st.header_bar.active = self.wm.focused == Some(p.id);
                        st.header_bar.maxed = maxed;
                        st.header_bar.snapped = self.wm.win(p.id).is_some_and(|x| x.desk_snapped.is_some());
                    }
                }
                self.configure_window(&w, p, fullscreen);
                let color = if self.wm.focused == Some(p.id) { self.wm.active_color } else { self.wm.inactive_color };
                let flat = fullscreen || (desk && maxed);
                w.set_border(if flat { 0 } else { self.wm.look.border }, color, self.wm.border_ms, self.wm.border_ease);
                w.set_radius(if flat { 0.0 } else { self.wm.corner });
                w.set_opacity(if fullscreen { 1.0 } else { self.wm.config.opacity.of(&window_names(&w).1, self.wm.focused == Some(p.id)) });
                w.set_home(&o.name());
                self.wm.leaving.remove(&p.id);
                // (the window's own corner there: the space's places are of windows' own boxes, the
                // shadow's margin round them is the space's to draw. Taken off here as well, it
                // put GTK windows (20 px of shadow) that far up and left once they'd drawn)
                let target = p.rect.loc;
                self.place(&w, p.id, target);
                shown.push(p.id);
            }
            // (a fullscreen window's own dialogs are drawn over it)
            for p in &places {
                let Some(w) = self.wm.windows.get(&p.id).cloned() else { continue };
                let over = full_win.as_ref().is_some_and(|f| f != &w && self.belongs_to(&w, f));
                w.set_over_full(over);
            }
            // (a fullscreen window is drawn alone: the output knows which)
            o.user_data().insert_if_missing(FullscreenSurface::default);
            let fs = o.user_data().get::<FullscreenSurface>().unwrap();
            match full_win {
                Some(w) => fs.set(w),
                None => {
                    fs.clear();
                }
            }
            // (their sizes change from now as well, with their places: each began when its app had
            // drawn, and the edges between two windows came apart on the way)
            let asked: Vec<(u64, Size<i32, Logical>)> = places.iter().filter(|p| p.sized && !wait.contains(&p.id)).map(|p| (p.id, p.rect.size)).collect();
            self.wm.places.insert(o.name(), places);
            let t0 = Instant::now();
            for (id, size) in asked {
                if self.wm.asked.insert(id, size).is_some_and(|s| s != size) {
                    self.size_ahead(id);
                    let larger = self.wm.sizing.get(&id).is_some_and(|a| a.ahead && a.start >= t0 && (a.to.w as f64 > a.from.w + 1.0 || a.to.h as f64 > a.from.h + 1.0));
                    if larger && self.wm.together.is_none() {
                        self.wm.together = Some(placing);
                    }
                }
            }
        }
        for w in self.space.elements().cloned().collect::<Vec<_>>() {
            let id = win_id(&w);
            // (X11's menus and tooltips aren't the layout's: left where they are)
            // (a window of the workspace left still sliding away: left to its slide)
            if !shown.contains(&id) && self.wm.windows.contains_key(&id) && !self.wm.leaving.contains(&id) {
                self.space.unmap_elem(&w);
                self.wm.anims.remove(&id);
            }
        }
        // (each mapped again above, the last one on top: maximised ones came over the window with
        // the keys on the Canvas, and over the one Alt+Tab had come to)
        self.restack();
        #[cfg(feature = "xwayland")]
        {
            self.sats_sync();
            self.menus_over_full();
        }
        self.hidden_tick();
        self.wm.ipc_dirty = true;
        if let Some(id) = self.wm.keys_to.take().filter(|id| self.wm.windows.contains_key(id)) {
            self.wm.keys_stay = self.panel_has_keys();
            self.focus_reveal(id);
            self.wm.keys_stay = false;
        }
    }

    /// the size and states the layout gives a window, told to it (only when they changed)
    fn configure_window(&mut self, w: &WindowElement, p: &Place, fullscreen: bool) {
        use xdg_toplevel::State;
        // (the place is the whole box, its title bar too: the window's own part is under it)
        let bar = crate::desk::bar_h(w);
        let maxed = self.wm.win(win_id(w)).is_some_and(|x| x.maxed.is_some());
        let p = &Place { rect: Rectangle::new((p.rect.loc.x, p.rect.loc.y + bar).into(), (p.rect.size.w, (p.rect.size.h - bar).max(1)).into()), ..p.clone() };
        if let Some(t) = w.0.toplevel() {
            let changed = t.with_pending_state(|st| {
                let before = (st.size, st.states.contains(State::TiledLeft), st.states.contains(State::Fullscreen), st.states.contains(State::Maximized));
                // (maximised on the desktop: told so (its own maximise button shows "back"))
                if maxed && !p.tiled {
                    st.states.set(State::Maximized);
                } else {
                    st.states.unset(State::Maximized);
                }
                if p.sized {
                    st.size = Some(p.rect.size);
                }
                for s in [State::TiledLeft, State::TiledRight, State::TiledTop, State::TiledBottom] {
                    if p.tiled {
                        st.states.set(s);
                    } else {
                        st.states.unset(s);
                    }
                }
                if fullscreen {
                    st.states.set(State::Fullscreen);
                } else {
                    st.states.unset(State::Fullscreen);
                }
                before != (st.size, st.states.contains(State::TiledLeft), st.states.contains(State::Fullscreen), st.states.contains(State::Maximized))
            });
            if changed && t.is_initial_configure_sent() {
                t.send_pending_configure();
            }
        }
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() {
            let size = if p.sized { p.rect.size } else { x.geometry().size };
            let want = Rectangle::new(p.rect.loc, size);
            let flip = x.is_fullscreen() != fullscreen;
            if flip { let _ = x.set_fullscreen(fullscreen); }
            // (maximised as the layout has it, so the app's own button says the truth (#26))
            let max = maxed && !p.tiled && !fullscreen;
            if x.is_maximized() != max { let _ = x.set_maximized(max); }
            // (told only when its box changes: it was told again at every relayout (a focus change,
            // the bar's room as the pointer went over it), and X11 games and Wine take each for a
            // resize, so a fullscreen game "resized randomly" as the pointer moved over the bar)
            if flip || x.geometry() != want { let _ = x.configure(want); }
        }
    }

    /// a window to its place: gliding there from where it is, if it was already on the screen
    fn place(&mut self, w: &WindowElement, id: u64, target: Point<i32, Logical>) {
        // (the one dragged by hand stays under the pointer)
        if self.wm.dragging.is_some_and(|(d, _)| d == id) {
            return;
        }
        // (resized by hand: straight there, following the pointer)
        if self.wm.growing {
            self.wm.anims.remove(&id);
            self.wm.sizing.remove(&id);
            self.space.map_element(w.clone(), target, false);
            return;
        }
        match self.space.element_location(w) {
            // (already sliding there by another animation (a workspace switch, its own speed):
            // left to it. With window moving off, it was put straight in place at the next
            // relayout, and the new workspace was there at once while the old one slid away)
            Some(now) if self.wm.anim_ms == 0 && self.wm.anims.get(&id).is_some_and(|a| a.to == target) => {
                let at = self.wm.shown_at(id, now);
                self.space.map_element(w.clone(), at.to_i32_round(), false);
            }
            Some(now) if self.wm.anim_ms > 0 && (now != target || self.wm.anims.get(&id).is_some_and(|a| a.to != target)) => {
                let from = self.wm.shown_at(id, now);
                if self.wm.anims.get(&id).is_none_or(|a| a.to != target) {
                    // (sent somewhere else on its way: its speed kept, along the new way)
                    let v0 = match self.wm.anims.get(&id) {
                        Some(a) => {
                            let v = self.wm.velocity(a);
                            let d = target.to_f64() - from;
                            let dd = d.x * d.x + d.y * d.y;
                            // (not faster than the spring's own pace: else it would overshoot its place)
                            let most = 0.9 * 10.0 / (self.wm.anim_ms as f64 / 1000.0).max(0.001);
                            if dd > 1.0 { ((v.x * d.x + v.y * d.y) / dd).clamp(0.0, most) } else { 0.0 }
                        }
                        None => 0.0,
                    };
                    self.wm.anims.insert(id, Anim { from, to: target, start: Instant::now(), v0, ms: self.wm.anim_ms as f64, ease: self.wm.move_ease });
                }
                self.space.map_element(w.clone(), from.to_i32_round(), false);
            }
            _ => {
                self.wm.anims.remove(&id);
                self.space.map_element(w.clone(), target, false);
            }
        }
    }

    /// each frame: the gliding windows a step further; and the IPC's picture sent when it
    /// changed. Whether something still moves (another frame wanted)
    pub fn wm_tick(&mut self) -> bool {
        // (the screens or their usable parts changed (one added, a bar's room): all placed anew)
        // (a hash of each screen's name, place and usable part: it was a string formatted anew on
        // every pass of the loop, a thousand and more a second with video playing)
        let sig: u64 = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for o in self.space.outputs() {
                o.name().hash(&mut h);
                self.space.output_geometry(o).map(|g| (g.loc.x, g.loc.y, g.size.w, g.size.h)).hash(&mut h);
                let z = layer_map_for_output(o).non_exclusive_zone();
                (z.loc.x, z.loc.y, z.size.w, z.size.h).hash(&mut h);
            }
            h.finish()
        };
        if sig != self.wm.screens_sig {
            self.wm.screens_sig = sig;
            // (a screen's scale changed, or a screen came or went: X11 apps follow)
            #[cfg(feature = "xwayland")]
            self.x11_scale_apply();
            self.desk_resnap();
            self.relayout();
        }
        // (corners as Monolith's Roundness: a change in its Settings shows within a second)
        if self.wm.corner_at.elapsed().as_millis() >= 1000 {
            let _part = crate::part::span(13);
            self.wm.corner_at = Instant::now();
            if self.wm.config.look.corner_radius.fixed().is_none() {
                let now = config::monolith_corners().unwrap_or(10.0);
                if (now - self.wm.corner).abs() > 0.01 {
                    self.wm.corner = now;
                    self.relayout();
                }
            }
        }
        self.desk_poll();
        self.maybe_autostart();
        self.prune();
        self.layer_keys_back();
        // (the new window takes its time: room made for it all the same)
        if self.wm.room_for.is_some_and(|t| t.elapsed() >= ROOM_WAIT) {
            self.wm.room_for = None;
            self.relayout();
        }
        self.set_off();
        if !self.wm.anims.is_empty() {
            let ids: Vec<u64> = self.wm.anims.keys().copied().collect();
            for id in ids {
                let Some(a) = self.wm.anims.get(&id).copied() else { continue };
                let Some(w) = self.wm.windows.get(&id).cloned() else {
                    self.wm.anims.remove(&id);
                    continue;
                };
                let done = self.wm.settled(&a);
                if done && self.wm.leaving.remove(&id) {
                    // (slid off with its workspace: gone from the screen now; the window list told
                    // again (a fullscreen one counted as shown till the next change, #46))
                    self.wm.anims.remove(&id);
                    self.space.unmap_elem(&w);
                    self.wm.ipc_dirty = true;
                    continue;
                }
                let at = if done { a.to } else { self.wm.shown_at(id, a.to).to_i32_round() };
                self.space.map_element(w, at, false);
                if done {
                    self.wm.anims.remove(&id);
                }
            }
            // (the stacking order as it was: mapping raised each)
            self.restack();
        }
        self.cam_tick();
        // (a window whose slide off the screen has just ended)
        self.hidden_tick();
        self.window_fx();
        self.lock_tick();
        self.focus_heal();
        self.shortcuts_tick();
        if !self.wm.ipc_dirty && !self.wm.ipc.subscribers.is_empty() && self.boxes_moved() {
            self.wm.ipc_dirty = true;
        }
        if self.wm.ipc_dirty && self.wm.ipc_at.elapsed() >= Duration::from_millis(30) {
            self.wm.ipc_dirty = false;
            self.wm.ipc_at = Instant::now();
            self.shares_sync();
            self.ipc_broadcast();
        }
        // (what a listener's socket couldn't take at once, sent on as it reads: it waited for the
        // next change before, half a line left hanging when nothing changed (#54))
        self.wm.ipc.flush_waiting();
        self.wm.animating()
    }

    /// windows that grow need their new picture to show more of themselves: till it's there (80 ms at
    /// most) all those placed with them stay where they are, and then go at the same moment
    fn set_off(&mut self) {
        let Some(t) = self.wm.together else { return };
        let waits = t.elapsed() < Duration::from_millis(80) && self.wm.sizing.values().any(|a| a.ahead && a.start >= t && (a.to.w as f64 > a.from.w + 1.0 || a.to.h as f64 > a.from.h + 1.0));
        // (not one that is moving already: it would stop on its way)
        let going = self.wm.anims.values().any(|a| a.start >= t && a.v0 > 0.01) || self.wm.sizing.values().any(|a| a.start >= t && a.v0 > 0.01);
        if !waits || going {
            self.wm.together = None;
            return;
        }
        let now = Instant::now();
        for a in self.wm.anims.values_mut().filter(|a| a.start >= t) { a.start = now; }
        for a in self.wm.sizing.values_mut().filter(|a| a.start >= t) { a.start = now; }
    }

    /// the windows raised in the order they should stand in (tiles under floating ones, the
    /// focused one in front in Drift)
    pub(crate) fn restack(&mut self) {
        let mut order: Vec<(u8, usize, WindowElement)> = Vec::new();
        let mut maxed: std::collections::HashSet<u64> = Default::default();
        for (s, sc) in self.wm.screens.iter().enumerate() {
            for (_, ws) in sc.wss.iter().enumerate().filter(|(k, _)| self.wm.mode_at(s, *k) != Mode::Drift) {
                maxed.extend(maxed_over(ws, &self.wm.stack));
            }
        }
        for w in self.space.elements() {
            let id = win_id(w);
            let above = maxed.contains(&id) || self.wm.win(id).is_some_and(|x| x.fullscreen || (x.floating && self.wm.mode_of(id) != Mode::Drift));
            let dragged = self.wm.dragging.is_some_and(|(d, _)| d == id);
            // (an X11 menu or tooltip, not the layout's: over everything, as it was mapped. It
            // went to the bottom, behind the floating window it belongs to (#530))
            let loose = !self.wm.windows.contains_key(&id);
            let top = dragged || loose;
            // (one that asked to be kept over the others, and a game's own little windows: over
            // every ordinary one, its menus over them)
            #[cfg(feature = "xwayland")]
            let kept = !w.0.x11_surface().is_some_and(|x| x.is_override_redirect()) && w.0.x11_surface().is_some_and(|x| x.is_above());
            #[cfg(not(feature = "xwayland"))]
            let kept = false;
            let pos = if top { usize::MAX } else { self.wm.stack.iter().position(|x| *x == id).unwrap_or(0) };
            order.push((if kept { 2 } else if top { 3 } else { above as u8 }, pos, w.clone()));
        }
        order.sort_by_key(|o| (o.0, o.1));
        for (_, _, w) in order {
            self.space.raise_element(&w, false);
        }
    }

    /// on the canvas a window's dialogs stay in front of it: they are over its middle, and raised
    /// by a click it would cover them
    fn dialogs_up(&mut self, id: u64) {
        if self.wm.mode_of(id) != Mode::Drift {
            return;
        }
        let mut of = vec![id];
        for _ in 0..4 {
            let mut kids: Vec<u64> = self.wm.screens.iter().flat_map(|s| s.wss.iter()).flat_map(|k| k.wins.iter()).filter(|w| w.over.is_some_and(|p| of.contains(&p))).map(|w| w.id).collect();
            if kids.is_empty() {
                break;
            }
            kids.sort_by_key(|k| self.wm.stack.iter().position(|x| x == k).unwrap_or(0));
            for k in &kids {
                self.wm.stack.retain(|x| x != k);
                self.wm.stack.push(*k);
            }
            of = kids;
        }
    }

    /// brought in front of the others by a key that made it bigger or floating. (It may have had the
    /// keys only from the pointer over it, which doesn't raise: the window clicked last stayed over it)
    fn wm_raise(&mut self, id: u64) {
        self.wm.stack.retain(|x| *x != id);
        self.wm.stack.push(id);
        self.dialogs_up(id);
        #[cfg(feature = "xwayland")]
        if let Some(x) = self.wm.windows.get(&id).and_then(|w| w.0.x11_surface().cloned()) {
            if let Some(xwm) = self.xwm.as_mut() {
                let _ = xwm.raise_window(&x);
            }
        }
        self.restack();
    }

    /// the windows on the screens, and those put away or on another workspace (which went on being told
    /// they were the active one)
    fn all_windows(&self) -> Vec<WindowElement> {
        let mut all: Vec<WindowElement> = self.space.elements().cloned().collect();
        all.extend(self.wm.windows.values().filter(|w| self.space.element_location(w).is_none()).cloned());
        all
    }

    /// the keys to this window (None: to nothing), raised, its workspace's focused one
    pub fn wm_focus(&mut self, id: Option<u64>) {
        let keyboard = self.seat.get_keyboard().unwrap();
        let serial = SERIAL_COUNTER.next_serial();
        match id.and_then(|i| self.wm.windows.get(&i).cloned()) {
            Some(w) => {
                let id = win_id(&w);
                if let Some(x) = self.wm.win_mut(id) {
                    // (focused: a minimised one comes back, as from a taskbar)
                    x.minimized = false;
                }
                // (brought back by hand: no longer Show Desktop's to bring back, so minimised
                // again by hand later it stays so when the desktop is toggled back (#394))
                for sc in &mut self.wm.screens {
                    for ws in &mut sc.wss {
                        ws.hidden_by_desktop.retain(|x| *x != id);
                    }
                }
                if let Some((s, k, _)) = self.wm.find(id) {
                    self.wm.screen = s;
                    let sc = &mut self.wm.screens[s];
                    sc.wss[k].focus = Some(id);
                    if sc.active != k {
                        sc.active = k;
                    }
                }
                self.wm.stack.retain(|x| *x != id);
                self.wm.stack.push(id);
                self.dialogs_up(id);
                self.wm.attention.retain(|x| *x != id);
                self.wm.focused = Some(id);
                #[cfg(feature = "xwayland")]
                if let Some(x) = w.0.x11_surface() {
                    if let Some(xwm) = self.xwm.as_mut() {
                        let _ = xwm.raise_window(x);
                    }
                    if x.is_minimized() {
                        let _ = x.set_minimized(false);
                    }
                }
                // (locked: the keys stay with the lock screen; the window gets them at unlock)
                if !self.is_locked() && !self.wm.keys_stay {
                    self.menus_let_go(w.wl_surface().as_deref());
                    let to: crate::focus::KeyboardFocusTarget = w.clone().into();
                    if self.x_grab.as_ref().is_some_and(|g| g.2.as_ref() != Some(&to)) {
                        self.x_keys_let_go(true);
                    }
                    keyboard.set_focus(self, Some(to), serial);
                }
                for e in self.all_windows() {
                    e.set_activate(win_id(&e) == id);
                    if let Some(t) = e.0.toplevel() {
                        t.send_pending_configure();
                    }
                }
                self.relayout();
                self.restack();
            }
            None => {
                let had = self.wm.focused.take();
                if !self.is_locked() && !self.wm.keys_stay {
                    self.menus_let_go(None);
                    keyboard.set_focus(self, None, serial);
                }
                // (the window that had them told it hasn't, and its border and title bar drawn so:
                // focusing an empty screen left it looking active on the other one (#648))
                if had.is_some() {
                    for e in self.all_windows() {
                        e.set_activate(false);
                        if let Some(t) = e.0.toplevel() {
                            t.send_pending_configure();
                        }
                    }
                    self.relayout();
                }
                self.wm.ipc_dirty = true;
            }
        }
    }

    /// the pointer moved (focus follows the mouse, when set): the window under it gets the keys,
    /// not raised. Not while a button is held or a grab runs, not through a bar or a menu over
    /// it, not while a panel or a menu has the keys; in Tiling only a window wholly on the screen
    /// (one half off would scroll the view under the pointer)
    pub fn wm_hover(&mut self) {
        self.desk_hover();
        if self.is_locked() || self.pointer.is_grabbed() {
            return;
        }
        let at = self.pointer.current_location();
        let Some(o) = self.space.output_under(at).next().cloned() else { return };
        // (a panel or a menu has the keys: they stay with it while the pointer is on its screen;
        // gone over to another screen, the keys go there too, unless a menu holds them all
        // (the launcher open). Before, any panel clicked kept the keys on its screen until a
        // window was clicked: the keys moved the top screen's window with the pointer below)
        let layer_keys = match self.seat.get_keyboard().and_then(|k| k.current_focus()) {
            Some(crate::focus::KeyboardFocusTarget::Window(_)) | None => None,
            Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => Some(l.cached_state().keyboard_interactivity == smithay::wayland::shell::wlr_layer::KeyboardInteractivity::Exclusive),
            Some(_) => Some(true),
        };
        match layer_keys {
            Some(true) => return,
            Some(false) => {
                self.pointer_crossed(&o);
                return;
            }
            None => self.pointer_crossed(&o),
        }
        // (Desktop mode: a window is picked by clicking it, as on a desktop, never by the pointer
        // passing over it)
        if !self.wm.config.input.focus_follows_mouse || self.wm.desk.on {
            return;
        }
        let Some(og) = self.space.output_geometry(&o) else { return };
        {
            let layers = layer_map_for_output(&o);
            let rel = at - og.loc.to_f64();
            use smithay::wayland::shell::wlr_layer::Layer;
            if crate::input_handler::layer_hit(&layers, rel, &[Layer::Overlay, Layer::Top]).is_some() {
                return;
            }
        }
        let Some((w, _)) = self.window_under(at) else {
            self.wm.hovered = None;
            return;
        };
        let id = win_id(&w);
        // (only on going into another window, as sway and Hyprland: the mouse nudged inside the
        // one it's on doesn't take the focus back from one picked by the keys (Alt+Tab))
        let entered = self.wm.hovered != Some(id);
        self.wm.hovered = Some(id);
        if !entered || self.wm.focused == Some(id) || !self.wm.windows.contains_key(&id) || self.wm.leaving.contains(&id) {
            return;
        }
        if self.wm.mode_of(id) == Mode::Tiling {
            let Some(g) = self.space.element_geometry(&w) else { return };
            if g.intersection(og) != Some(g) {
                return;
            }
        }
        let stack = self.wm.stack.clone();
        self.wm_focus(Some(id));
        self.wm.stack = stack;
        self.restack();
    }

    /// the pointer went over onto another screen: that one is where the keys act from now on
    /// (workspace keys, moving, closing…), as on sway and niri, and its focused window gets them
    /// (none there: nothing has them). Only on going over: a window focused on another screen by
    /// key (Alt+Tab) keeps the keys when the mouse is nudged where it is
    /// a panel or menu that had the keys and is gone, hidden or no longer takes them: the keys
    /// back to the window (and to the screen the pointer is on)
    pub fn layer_keys_back(&mut self) {
        if self.is_locked() {
            return;
        }
        let Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) = self.seat.get_keyboard().and_then(|k| k.current_focus()) else { return };
        use smithay::utils::IsAlive;
        let mapped = l.alive() && self.space.outputs().any(|o| layer_map_for_output(o).layers().any(|x| x == &l));
        let shown = mapped && smithay::backend::renderer::utils::with_renderer_surface_state(l.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
        let takes = mapped && l.cached_state().keyboard_interactivity != smithay::wayland::shell::wlr_layer::KeyboardInteractivity::None;
        if shown && takes {
            return;
        }
        tracing::debug!("a panel that had the keys let them go: back to the window");
        let f = self.wm.focused.filter(|id| self.wm.windows.contains_key(id) && !self.wm.leaving.contains(id));
        let stack = self.wm.stack.clone();
        self.wm_focus(f);
        self.wm.stack = stack;
        self.wm.pointer_on = None;
        let at = self.pointer.current_location();
        let under = self.space.output_under(at).next().cloned();
        if let Some(o) = under {
            self.pointer_crossed(&o);
        }
    }

    fn pointer_crossed(&mut self, o: &Output) {
        let name = o.name();
        if self.wm.pointer_on.as_deref() == Some(name.as_str()) {
            return;
        }
        self.wm.pointer_on = Some(name.clone());
        let Some(s) = self.wm.screens.iter().position(|x| x.name == name) else { return };
        // (the shell told, back on the keys' own screen too: it went on taking the pointer to be on
        // the other one, and its menus opened there)
        self.wm.ipc_dirty = true;
        if s == self.wm.screen {
            return;
        }
        // (Desktop mode: the keys stay with the window that has them till another is clicked, as
        // on a desktop. The pointer going over to another screen gave the window there the keys:
        // with two screens, moving the mouse across took them from the one you were typing in.
        // The shell is still told which screen the pointer is on: its menus open there)
        if self.wm.desk.on && self.wm.focused.is_some_and(|f| self.wm.windows.contains_key(&f) && self.wm.win(f).is_some_and(|x| !x.minimized)) {
            self.wm.ipc_dirty = true;
            return;
        }
        tracing::debug!("pointer over to screen {name}: the keys act there now");
        self.wm.screen = s;
        let f = self.screen_focus(s).filter(|id| self.wm.windows.contains_key(id) && !self.wm.leaving.contains(id));
        let stack = self.wm.stack.clone();
        self.wm_focus(f);
        self.wm.stack = stack;
        self.wm.screen = s;
        self.restack();
        self.wm.ipc_dirty = true;
    }

    /// each frame: the keys aren't left with something that's gone. A menu that had them closed
    /// (or hid, or no longer wants them), or they're with nothing at all: back to the focused window
    pub(crate) fn focus_heal(&mut self) {
        if self.is_locked() {
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        self.x_keys_let_go(false);
        // (an input method's hold on it aside: a launcher opened from a text field got the keys late, and
        // the first letter typed in it was lost)
        if keyboard.is_grabbed() && !smithay::wayland::input_method::InputMethodSeat::input_method(&self.seat).keyboard_grabbed() {
            return;
        }
        self.menu_keys(SERIAL_COUNTER.next_serial());
        let lost = match keyboard.current_focus() {
            Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => {
                let shown = smithay::backend::renderer::utils::with_renderer_surface_state(l.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
                !l.alive() || !l.can_receive_keyboard_focus() || !shown
            }
            // (an X11 menu that had them and was hidden: Wine keeps its menus, hidden, so it's
            // still alive. The keys stayed with it until a click)
            #[cfg(feature = "xwayland")]
            Some(crate::focus::KeyboardFocusTarget::Window(w)) if w.x11_surface().is_some_and(|x| x.is_override_redirect()) => {
                !w.alive() || !self.space.elements().any(|e| e.0 == w)
            }
            Some(t) => !t.alive(),
            None => self.wm.focused.is_some(),
        };
        if !lost {
            // (the window with the keys is the active one, whatever else was shown meanwhile)
            #[cfg(feature = "xwayland")]
            if let Some(w) = self.wm.focused.and_then(|id| self.wm.windows.get(&id)) {
                if w.0.x11_surface().is_some_and(|x| !x.is_activated()) && matches!(keyboard.current_focus(), Some(crate::focus::KeyboardFocusTarget::Window(f)) if f == w.0) {
                    w.set_activate(true);
                }
            }
            return;
        }
        let f = self.wm.focused.take().filter(|id| self.wm.windows.contains_key(id));
        match f {
            Some(id) => self.wm_focus(Some(id)),
            None => {
                if keyboard.current_focus().is_some() {
                    keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
                }
            }
        }
    }

    /// the keyboard went to this window by itself (clicked): the layout told
    pub fn wm_focused_by_click(&mut self, w: &WindowElement) {
        let id = win_id(w);
        if self.wm.focused != Some(id) && self.wm.windows.contains_key(&id) {
            self.wm_focus(Some(id));
        }
    }

    fn focused_screen_ws(&self) -> (usize, usize) {
        let s = self.wm.screen.min(self.wm.screens.len().saturating_sub(1));
        (s, self.wm.screens.get(s).map_or(0, |x| x.active))
    }

    /// another pointer theme or size picked: shown now (each screen loads it at its next pass, see
    /// Cursor::stale), on X11's empty places, and for the apps started from now on
    fn pointer_changed(&mut self) {
        crate::redraw::dirty();
        #[cfg(feature = "xwayland")]
        self.x11_pointer();
        if BackendData::OWN_SESSION {
            let (theme, size) = crate::cursor::in_use();
            let systemd = std::path::Path::new("/run/systemd/system").exists();
            std::thread::spawn(move || {
                let mut c = std::process::Command::new("dbus-update-activation-environment");
                if systemd {
                    c.arg("--systemd");
                }
                c.arg(format!("XCURSOR_THEME={theme}")).arg(format!("XCURSOR_SIZE={size}"));
                if let Ok(ch) = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn() {
                    wait_for(ch, Duration::from_secs(3));
                }
            });
        }
    }

    /// X11's own arrow (over its empty places and apps that set none): the pointer in use
    #[cfg(feature = "xwayland")]
    pub fn x11_pointer(&mut self) {
        let Some(xwm) = self.xwm.as_mut() else { return };
        // (as big on a screen as the other pointers, in Xwayland's own count)
        let image = crate::cursor::Cursor::load().get_image((self.x11_scale.round() as u32).clamp(1, 4), Duration::ZERO);
        let size = Size::from((image.width as u16, image.height as u16));
        if let Err(e) = xwm.set_cursor(&image.pixels_rgba, size, Point::from((image.xhot as u16, image.yhot as u16))) {
            tracing::warn!("X11's pointer not set: {e}");
        }
    }

    /// the pointer used (moved, clicked, scrolled): back if it was hidden, and hidden again once
    /// it has stood still for as long as the settings say
    pub fn pointer_used(&mut self) {
        self.extras.pointer_used = Instant::now();
        if std::mem::take(&mut self.extras.pointer_away) {
            crate::redraw::dirty();
        }
        let ms = self.wm.config.look.cursor_hide_ms;
        if ms == 0 || self.extras.pointer_timer {
            return;
        }
        use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
        // (one timer, set again for what's left while the pointer is in use; not one a move)
        let set = self.handle.insert_source(Timer::from_duration(Duration::from_millis(ms.max(100))), |_, _, state| {
            let ms = state.wm.config.look.cursor_hide_ms;
            if ms == 0 {
                state.extras.pointer_timer = false;
                return TimeoutAction::Drop;
            }
            let (still, want) = (state.extras.pointer_used.elapsed(), Duration::from_millis(ms.max(100)));
            // (something held by it, a window or a selection: not hidden under your hand)
            if still < want || state.pointer.is_grabbed() {
                return TimeoutAction::ToDuration(want.saturating_sub(still).max(Duration::from_millis(100)));
            }
            state.extras.pointer_timer = false;
            state.extras.pointer_away = true;
            crate::redraw::dirty();
            TimeoutAction::Drop
        });
        self.extras.pointer_timer = set.is_ok();
    }

    fn spawn(&self, cmd: &str) {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        if let Some(s) = &self.socket_name {
            c.env("WAYLAND_DISPLAY", s);
        }
        #[cfg(feature = "xwayland")]
        if let Some(d) = self.xdisplay {
            c.env("DISPLAY", format!(":{d}"));
        }
        c.env("XDG_CURRENT_DESKTOP", "Bedrock").env("XDG_SESSION_DESKTOP", "Bedrock");
        // (the pointer picked in the settings: apps that draw their own go by these)
        let (theme, size) = crate::cursor::in_use();
        c.env("XCURSOR_THEME", theme).env("XCURSOR_SIZE", size.to_string());
        if let Some(p) = self.wm.ipc.path.as_ref() {
            c.env("BEDROCK_SOCKET", p);
        }
        if std::env::var_os("GTK_USE_PORTAL").is_none() && config::strata_picks() {
            c.env("GTK_USE_PORTAL", "1");
        }
        c.stdin(std::process::Stdio::null());
        // (on its own: a program started here isn't a child left to wait for)
        unsafe {
            use std::os::unix::process::CommandExt;
            c.pre_exec(|| {
                libc_setsid();
                crate::files::as_before();
                Ok(())
            });
        }
        match c.spawn() {
            // (waited for on a thread: a program that ends isn't left a zombie of the compositor)
            Ok(mut ch) => {
                std::thread::spawn(move || ch.wait());
            }
            Err(e) => tracing::warn!("couldn't start {cmd:?}: {e}"),
        }
    }

    /// what starts with it, once XWayland is up (called each frame, when XWayland is ready and by
    /// a timer): started before, Monolith and everything it starts (Steam, the portals) had no
    /// DISPLAY ("Unable to open a connection to X"). XWayland not up in 4 s: started without it
    pub fn maybe_autostart(&mut self) {
        #[cfg(feature = "xwayland")]
        let x_ready = self.xdisplay.is_some();
        #[cfg(not(feature = "xwayland"))]
        let x_ready = true;
        if !self.wm.autostarted && self.socket_name.is_some() && (x_ready || self.wm.born.elapsed() > Duration::from_secs(4)) {
            // (the names told first, and waited for (at most 5 s): Monolith and the apps started
            // before then could start a portal that knew the last session, or none)
            let told = match &self.wm.env_told {
                Some(t) => t.clone(),
                None => {
                    // (before the first app: the portal looks for who answers it when it starts)
                    self.shortcuts_start();
                    let t = self.share_env();
                    self.wm.env_told = Some(t.clone());
                    t
                }
            };
            if told.load(std::sync::atomic::Ordering::SeqCst) || self.wm.born.elapsed() > Duration::from_secs(9) {
                self.wm.autostarted = true;
                self.autostart();
            }
        }
    }

    /// the session's display names in Bedrock's own environment and the session bus's, so
    /// programs it didn't start (D-Bus services: portals, notifications, the secret service) find it
    fn share_env(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        let mut names: Vec<String> = Vec::new();
        if let Some(s) = &self.socket_name {
            std::env::set_var("WAYLAND_DISPLAY", s);
            names.push(format!("WAYLAND_DISPLAY={s}"));
        }
        #[cfg(feature = "xwayland")]
        if let Some(d) = self.xdisplay {
            std::env::set_var("DISPLAY", format!(":{d}"));
            names.push(format!("DISPLAY=:{d}"));
        }
        if let Some(p) = self.wm.ipc.path.as_ref() {
            names.push(format!("BEDROCK_SOCKET={p}"));
        }
        for v in ["XDG_CURRENT_DESKTOP=Bedrock", "XDG_SESSION_DESKTOP=Bedrock", "XDG_SESSION_TYPE=wayland"] {
            names.push(v.to_string());
        }
        let (theme, size) = crate::cursor::in_use();
        names.push(format!("XCURSOR_THEME={theme}"));
        names.push(format!("XCURSOR_SIZE={size}"));
        if let Ok(x) = std::env::var("ELECTRON_OZONE_PLATFORM_HINT") {
            names.push(format!("ELECTRON_OZONE_PLATFORM_HINT={x}"));
        }
        let systemd = BackendData::OWN_SESSION && std::path::Path::new("/run/systemd/system").exists();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        // (a guest in a window, see main: the bus is the desktop's around it, and keeps its names)
        if std::env::var_os("BEDROCK_GUEST").is_some() {
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            return done;
        }
        let flag = done.clone();
        // (on a thread: the compositor never waits on the bus or systemd)
        std::thread::spawn(move || {
            let mut c = std::process::Command::new("dbus-update-activation-environment");
            // (systemd: its user manager told too. The portals are its services there, started
            // with its environment, not the bus's: without this they knew no Wayland display and
            // no Bedrock, and screen sharing found no screens (seen on Arch))
            if systemd {
                c.arg("--systemd");
            }
            c.args(&names).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
            let told = match c.spawn() {
                Ok(ch) => wait_for(ch, Duration::from_secs(3)),
                Err(e) => { tracing::warn!("dbus-update-activation-environment: {e}"); false }
            };
            // (systemd: the portals are services of the user manager, which lives on from before
            // this login (an earlier session's, KDE's, or started at boot before Bedrock told it
            // anything). Stopped now, before Monolith or any app has started: each is started
            // again, fresh and with this session's names, the first time it's asked for. They
            // were restarted a second into the session before, and a screen share started then
            // (by an app starting with the session, or the first one after boot) kept its first
            // picture: the portal sending it had been stopped under it)
            if systemd {
                let mut c = std::process::Command::new("systemctl");
                c.args(["--user", "stop", "xdg-desktop-portal.service", "xdg-desktop-portal-*.service"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let fresh = match c.spawn() {
                    Ok(ch) => wait_for(ch, Duration::from_secs(4)),
                    Err(e) => { tracing::warn!("systemctl: {e}"); false }
                };
                session_target();
                // (both done: what Bedrock starts is told so (autostart). Not done, or not in
                // time: `monolith start --login` hands the names over and restarts the portals
                // itself, as before. The flag was set up front, and with the helper missing or
                // failing nothing told the portals the session's display)
                if told && fresh {
                    PORTALS_FRESH.store(true, std::sync::atomic::Ordering::SeqCst);
                    tracing::info!("session names given to systemd; screen-sharing portals made fresh");
                } else {
                    tracing::warn!("session names or portals not done in time: Monolith does them itself");
                }
            }
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        done
    }

    fn autostart(&mut self) {
        if PORTALS_FRESH.load(std::sync::atomic::Ordering::SeqCst) {
            std::env::set_var("BEDROCK_PORTALS_FRESH", "1");
        }
        // (drawn by the processor, no graphics driver that draws: told to what's started, so
        // `monolith start --login` can say it on screen)
        #[cfg(feature = "udev")]
        if crate::udev::SOFTWARE.load(std::sync::atomic::Ordering::Relaxed) {
            std::env::set_var("BEDROCK_SOFTWARE", "1");
        }
        let list = self.wm.config.general.autostart.clone().unwrap_or_else(|| {
            // (nothing set: Monolith's shell, when it's there, and its keys made for Bedrock first)
            let on_path = std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).any(|d| d.join("monolith").is_file()))
                .unwrap_or(false);
            // (or in ~/.local/bin, where the installer puts it: a login screen's PATH often lacks
            // it (Arch), and nothing started was a black screen)
            let home = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/bin/monolith"));
            if on_path {
                vec!["monolith start --login".into()]
            } else if let Some(m) = home.filter(|m| m.is_file()) {
                vec![format!("'{}' start --login", m.display().to_string().replace('\'', "'\\''"))]
            } else {
                // (Bedrock on its own: the first time a settings file to start from and the keys on
                // screen, as an empty screen said nothing. After that what the file says)
                crate::first::begin(&self.wm.config).into_iter().collect()
            }
        });
        for cmd in list {
            self.spawn(&cmd);
        }
    }

    /// a message on screen (the shell's notifications: Monolith shows them)
    fn say(&self, title: &str, body: &str) {
        self.spawn(&format!("notify-send -a Bedrock -t 1500 -h string:x-canonical-private-synchronous:bedrock-mode {} {}", sh_quote(title), sh_quote(body)));
    }

    /// one that has to be read: something went wrong
    pub(crate) fn say_long(&self, title: &str, body: &str) {
        self.spawn(&format!("notify-send -a Bedrock -t 9000 {} {}", sh_quote(title), sh_quote(body)));
    }

    /// a workspace's own layout, kept in layouts.toml. Err: in words, it's this session's alone (it
    /// was said to be on, and gone at the next reload (#1272))
    fn keep_layout(&mut self, k: usize, m: Mode) -> Result<(), String> {
        self.wm.config.layouts.workspaces.insert((k + 1).to_string(), m.name().to_string());
        self.wm.config.layouts.save().map_err(|e| {
            tracing::warn!("layouts.toml: {e}");
            format!("Only for now: it couldn't be saved. {e}")
        })
    }

    /// how windows are arranged, picked (the mode's key, `bedrock msg mode`). With a layout for each
    /// workspace on (Settings → Workspaces), the workspace in use alone; else all of them
    pub fn set_mode(&mut self, m: Mode) {
        if self.wm.desk.on && self.wm.config.layouts.on {
            // (the workspace in use alone, as without Desktop mode: every workspace without a layout
            // of its own changed, and this one didn't (#1273). It's put on when Desktop mode is off)
            let k = self.focused_screen_ws().1;
            let title = format!("{} on workspace {}", m.title(), k + 1);
            match self.keep_layout(k, m) {
                Ok(()) => self.say("Desktop mode is on", &format!("{title} comes when Desktop mode is off (Settings → Desktop)")),
                Err(e) => self.say_long(&title, &e),
            }
            return;
        }
        if self.wm.desk.on {
            // (Desktop mode places the windows: the mode comes back when it's off)
            self.wm.desk.was_mode = Some(m);
            // (kept for the next login too: it was this session's alone (#355))
            save_mode(m, self.wm.config.general.mode.as_deref().and_then(Mode::parse));
            self.say("Desktop mode is on", &format!("{} comes when Desktop mode is off (Settings → Desktop)", m.title()));
            return;
        }
        // (the mode it's in already: nothing changes; the maximised ones were let go first, and
        // stayed big till a later change shrank them (#51))
        if self.wm.mode_here() == m && (self.wm.config.layouts.on || self.wm.mode == m) {
            return;
        }
        let one = self.wm.config.layouts.on;
        let k = self.focused_screen_ws().1;
        let mut lost = None;
        if one {
            lost = self.keep_layout(k, m).err();
            let own = self.wm.config.layouts.each();
            self.set_layouts(self.wm.mode, own);
        } else {
            self.set_layouts(m, self.wm.own);
            save_mode(m, self.wm.config.general.mode.as_deref().and_then(Mode::parse));
        }
        tracing::info!("mode: {}{}", m.name(), if one { format!(", workspace {}", k + 1) } else { String::new() });
        // (the keys named as they are here: Monolith's own can be on others than Bedrock's (#50))
        let key = |a: &str| config::key_for(&self.wm.config, a);
        let body = match m {
            Mode::Tiling => "The first window fills the screen; the next ones open beside it".to_string(),
            Mode::Hypr => match key("float") {
                Some(k) => format!("Each new window splits the one under the pointer; {k} floats a window"),
                None => "Each new window splits the one under the pointer".to_string(),
            },
            Mode::Drift => match key("pan left") {
                Some(k) if k.ends_with("Left") => format!("Windows stay where you put them; {}arrows move the view", &k[..k.len() - 4]),
                Some(k) => format!("Windows stay where you put them; {k} moves the view left"),
                None => "Windows stay where you put them".to_string(),
            },
        };
        let title = if one { format!("{} on workspace {}", m.title(), k + 1) } else { format!("{} mode", m.title()) };
        match lost {
            Some(e) => self.say_long(&title, &e),
            None => self.say(&title, &body),
        }
        self.relayout();
        self.wm.ipc_dirty = true;
        self.wm.ipc.send_event("mode", json!({ "mode": m.name() }));
    }

    /// the layouts changed: everyone's, and each workspace's own. Only the workspaces that end up
    /// with another one are touched
    pub(crate) fn set_layouts(&mut self, all: Mode, own: [Option<Mode>; layout::WORKSPACES]) {
        let outs = self.outputs();
        for s in 0..self.wm.screens.len() {
            let area = outs.iter().find(|o| o.name() == self.wm.screens[s].name).and_then(|o| areas(&self.space, o)).map(|a| a.0);
            for k in 0..self.wm.screens[s].wss.len() {
                let (was, now) = (self.wm.mode_at(s, k), if self.wm.desk.on { all } else { own.get(k).copied().flatten().unwrap_or(all) });
                if was == now {
                    continue;
                }
                let shown = k == self.wm.screens[s].active;
                // (maximised ones let go: each mode places its windows its own way)
                let mut big = false;
                for w in &mut self.wm.screens[s].wss[k].wins { if w.maxed.is_some() { unmax(w, Size::default()); big = true; } }
                // (into Drift: every window stays on the canvas where it is on the screen now, those
                // of a workspace not shown where the tiles would have them)
                if let (Mode::Drift, Some(area)) = (now, area) {
                    // (one was maximised: where they'd be without. It took the whole screen's box
                    // onto the canvas, as its own from then on)
                    let ps = if shown && !big { self.wm.places.get(&self.wm.screens[s].name).cloned().unwrap_or_default() }
                        else { layout::arrange(&mut self.wm.screens[s].wss[k], was, area, area, self.wm.look) };
                    let ws = &mut self.wm.screens[s].wss[k];
                    let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
                    for p in ps {
                        // (a fullscreen one keeps its own place on the canvas: the screen's box was
                        // taken as it (#651))
                        if let Some(w) = ws.get_mut(p.id).filter(|w| !w.fullscreen) {
                            w.canvas = Some(Rectangle::new((((p.rect.loc.x - area.loc.x) as f64 / z + cam.x) as i32, ((p.rect.loc.y - area.loc.y) as f64 / z + cam.y) as i32).into(), p.rect.size));
                        }
                    }
                }
                let ws = &mut self.wm.screens[s].wss[k];
                // (out of Drift: the size each had there is the one it floats at in Hyprland mode)
                if was == Mode::Drift {
                    for w in &mut ws.wins {
                        if let Some(c) = w.canvas {
                            w.natural = c.size;
                            // (and a floating one's own box takes the size it had there: it went
                            // back to its old one (#147))
                            if let Some(r) = &mut w.float_rect {
                                r.size = c.size;
                            }
                        }
                    }
                }
                // (a zoomed canvas back to its own size: the other modes draw windows as they are)
                ws.zoom = 1.0;
                ws.zoom_view = None;
                ws.zoom_anchor = None;
                ws.zoom_v = 0.0;
                ws.fling = None;
            }
        }
        self.wm.mode = all;
        self.wm.own = own;
    }

    /// one of Bedrock's actions, as a key or the IPC's "action" names it. Whether it was known
    pub fn wm_action(&mut self, action: &str) -> Result<(), String> {
        let action = action.trim();
        let (name, arg) = action.split_once(char::is_whitespace).map_or((action, ""), |(a, b)| (a, b.trim()));
        let (s, k) = self.focused_screen_ws();
        let focused = self.wm.focused.filter(|f| self.wm.find(*f).is_some_and(|(a, b, _)| a == s && b == k));
        if let Some(what) = crate::zoom::asked(action) {
            self.screen_zoom(what, 1.0);
            return Ok(());
        }
        // (no screen since the start: nothing to look at or move yet)
        if self.wm.screens.is_empty() && ["focus", "pan", "workspace", "show-desktop"].iter().any(|k| name.starts_with(k)) {
            return Err(format!("{name}: no screen is connected"));
        }
        match name {
            "spawn" | "exec" => {
                self.wm.user_launch = Some(Instant::now());
                self.spawn(arg)
            }
            "quit" | "exit" => self.running.store(false, Ordering::SeqCst),
            // (an app's global shortcuts taken back: shortcuts.rs)
            "forget-app-shortcuts" => self.shortcuts_forget(arg)?,
            // (the watchdog's test: the main loop held for 15 s; only with BEDROCK_WATCHDOG_TEST=1)
            "watchdog-test" if std::env::var("BEDROCK_WATCHDOG_TEST").is_ok_and(|v| v == "1") => {
                std::thread::sleep(Duration::from_secs(15));
            }
            // (tests only: the nested second screen switched off and on)
            "test-unplug" | "test-plug" if std::env::var("BEDROCK_TEST_SECOND_SCREEN").is_ok() => {
                #[cfg(feature = "winit")]
                crate::winit::TEST_PLUG.store(if action == "test-unplug" { 1 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
            }
            "close" | "window-close" => {
                // (a window named: that one, or nothing if it's gone; never the focused one in its place)
                let target = if arg.is_empty() { focused } else { Some(parse_win(arg)?) };
                if let Some(w) = target.and_then(|f| self.wm.windows.get(&f).cloned()) {
                    // (closed at once: once it's gone its last picture fades (ghost.rs), as any
                    // window closing does. One that asks "are you sure?" stays as it is)
                    close(&w);
                }
            }
            // (Desktop mode on: on from the one waiting for it to be off, not from Desktop's own:
            // it said Canvas each time (#354))
            "mode-next" | "mode" if arg.is_empty() => {
                let now = if self.wm.desk.on {
                    let own = self.wm.config.layouts.each()[self.focused_screen_ws().1.min(layout::WORKSPACES - 1)];
                    own.or(self.wm.desk.was_mode).unwrap_or(self.wm.mode)
                } else {
                    self.wm.mode_here()
                };
                self.set_mode(now.next())
            }
            "mode" | "mode-set" => self.set_mode(Mode::parse(arg).ok_or_else(|| format!("no mode {arg:?}"))?),
            // (Settings → Workspaces: the layout of every workspace without its own)
            "mode-set-all" => {
                let m = Mode::parse(arg).ok_or_else(|| format!("no mode {arg:?}"))?;
                if self.wm.desk.on {
                    self.wm.desk.was_mode = Some(m);
                } else if self.wm.mode != m {
                    self.set_layouts(m, self.wm.own);
                    self.relayout();
                    self.wm.ipc_dirty = true;
                }
                save_mode(m, self.wm.config.general.mode.as_deref().and_then(Mode::parse));
            }
            // (the strip's first or last window; on the Canvas, back to its middle)
            "focus" if matches!(arg, "first" | "last") => {
                if self.wm.mode_at(s, k) == Mode::Drift {
                    return self.wm_action("pan home");
                }
                let l = self.wm.screens[s].wss[k].tiled_ids(self.wm.mode_at(s, k));
                if let Some(n) = if arg == "first" { l.first() } else { l.last() }.copied() {
                    self.fullscreen_gives_way(n);
                    self.wm_focus(Some(n));
                }
            }
            "move" if matches!(arg, "first" | "last") => {
                let Some(f) = focused else { return Ok(()) };
                let mode = self.wm.mode_at(s, k);
                self.wm.screens[s].wss[k].move_to_end(f, mode, arg == "last");
                self.relayout();
            }
            // (from a floating window to the tiles, and back)
            "focus-floating" => {
                let ws = &self.wm.screens[s].wss[k];
                let now = focused.and_then(|f| ws.get(f)).is_some_and(|w| w.floating);
                // (the one used last there, else the first)
                let there: Vec<u64> = ws.wins.iter().filter(|w| !w.minimized && w.floating != now).map(|w| w.id).collect();
                let to = self.wm.stack.iter().rev().find(|i| there.contains(i)).or(there.first()).copied();
                if let Some(n) = to {
                    self.fullscreen_gives_way(n);
                    self.wm_focus(Some(n));
                }
            }
            "focus" => {
                let dir = Dir::parse(arg).ok_or("focus: left, right, up or down")?;
                let Some(f) = focused else { return Ok(()) };
                let places = self.places_here();
                let order = self.wm.screens[s].wss[k].tiled_ids(self.wm.mode_at(s, k));
                let zoom = self.wm.screens[s].wss[k].shown_zoom();
                match layout::neighbour(&places, f, dir, self.wm.mode_at(s, k), &order, zoom) {
                    // (Canvas: one out of view is glided to as well; typing went to a window
                    // you couldn't see (#357))
                    // (and a fullscreen window over it makes way, as for the taskbar and Alt+Tab:
                    // the keys went to the window beside it, behind it and unseen (#964))
                    Some(n) if self.wm.mode_at(s, k) == Mode::Drift => self.window_forward(n),
                    Some(n) => {
                        self.fullscreen_gives_way(n);
                        self.wm_focus(Some(n))
                    }
                    // (none that way in the strip: the next screen's, as Umbriel does)
                    None => self.focus_screen_toward(dir),
                }
            }
            "move" => {
                let dir = Dir::parse(arg).ok_or("move: left, right, up or down")?;
                let Some(f) = focused else { return Ok(()) };
                let places = self.places_here();
                let mode = self.wm.mode_at(s, k);
                let name = self.wm.screens[s].name.clone();
                let room = self.space.outputs().find(|o| o.name() == name).and_then(|o| areas(&self.space, o)).map_or(Size::from((i32::MAX / 4, i32::MAX / 4)), |a| a.0.size);
                let ws = &mut self.wm.screens[s].wss[k];
                // (moved off its half of the desktop, it isn't on it any more, as when it's dragged:
                // the next change of the bar's height put it back (#865))
                if let Some(x) = ws.get_mut(f).filter(|x| x.floating && x.maxed.is_none()) {
                    x.desk_snapped = None;
                }
                layout::move_window(ws, mode, &places, f, dir, room);
                self.relayout();
            }
            "workspace" | "workspace-switch" => {
                // (Desktop mode: the screen the pointer is on, as below)
                let k = if self.wm.desk.on { self.wm.screens[self.screen_under_pointer()].active } else { k };
                let n = layout::which_workspace(arg, k).ok_or("workspace: a number 1-10, next or prev")?;
                let t = std::time::Instant::now();
                // (Desktop mode: the screen the pointer is on. The keys stay with the window that
                // has them there, so "the screen in use" was that window's: with two screens the
                // number keys only ever switched the one screen, wherever the mouse was)
                let s = if self.wm.desk.on { self.screen_under_pointer() } else { s };
                self.switch_workspace(s, n - 1);
                crate::redraw::trace_note(&format!("workspace {n} (the switch itself {:.2} ms)", t.elapsed().as_secs_f64() * 1000.0));
            }
            "move-to-workspace" => {
                // (out of range: refused, the window left where it is; it went to the first or the
                // last workspace (#151))
                let n = layout::which_workspace(arg, k).ok_or("move-to-workspace: a number 1-10, next or prev")?;
                let Some(f) = focused else { return Ok(()) };
                let to = n - 1;
                if to == k {
                    return Ok(());
                }
                // (where it is now: it slides off from here toward its new workspace, down to a later
                // one, up to an earlier one (the workspaces are a column), fading as it goes)
                let was = self.wm.windows.get(&f).cloned().and_then(|w| self.space.element_location(&w).map(|at| (w, at)));
                // (a fullscreen one goes the whole way, off the screen, as it is: it stopped at two
                // thirds, not faded (fullscreen pictures aren't), and was gone from there at once)
                let full = self.wm.win(f).is_some_and(|x| x.fullscreen);
                if let Some(i) = self.wm.screens[s].wss[k].wins.iter().position(|w| w.id == f) {
                    let mut w = self.wm.screens[s].wss[k].wins.remove(i);
                    w.canvas = None;
                    let rest = self.wm.next_after(s, k, i, w.floating);
                    let sc = &mut self.wm.screens[s];
                    sc.wss[k].focus = rest;
                    sc.wss[to].focus = Some(w.id);
                    sc.wss[to].wins.push(w);
                }
                // (a fullscreen window still shown here: that one, not one behind it (#964))
                let next = self.full_first(s, k, self.wm.screens[s].wss[k].focus);
                self.wm.screens[s].wss[k].focus = next;
                if let Some((w, at)) = was.filter(|_| self.wm.ws_ms > 0) {
                    let name = self.wm.screens[s].name.clone();
                    let h = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(&o)).map_or(1080, |g| g.size.h);
                    let d = if to > k { 1 } else { -1 };
                    self.wm.leaving.insert(f);
                    self.wm.sending.insert(f);
                    self.wm.anims.insert(f, Anim { from: at.to_f64(), to: at + Point::from((0, d * if full { h } else { h * 2 / 3 })), start: Instant::now(), v0: 0.0, ms: self.wm.ws_ms as f64, ease: self.wm.ws_ease });
                    self.space.map_element(w, at, true);
                }
                self.relayout();
                self.wm_focus_next(next);
            }
            "float" | "toggle-float" => {
                let Some(f) = focused else { return Ok(()) };
                // (Canvas: every window floats there; the flag left as it is, or the window
                // came out of Canvas floating when it had been a tile (#53))
                if self.wm.mode_at(s, k) == Mode::Drift {
                    self.say("Floating", "In Canvas every window floats already");
                    return Ok(());
                }
                // (Desktop mode too: a window made a tile there filled the screen and lost its
                // title bar (#396))
                if self.wm.desk.on {
                    self.say("Floating", "In Desktop mode every window floats already");
                    return Ok(());
                }
                if let Some(w) = self.wm.win_mut(f) {
                    // (maximised: back from that first. It looked as if nothing happened, and it
                    // was a floating one over everything from then on)
                    unmax(w, Size::default());
                    w.floating = !w.floating;
                }
                self.relayout();
                self.wm_raise(f);
            }
            "fullscreen" => {
                let Some(f) = focused else { return Ok(()) };
                if let Some(w) = self.wm.win_mut(f) {
                    w.fullscreen = !w.fullscreen;
                    // (out of it: told its own size again; on the Canvas it kept the screen's (#455))
                    w.want_size |= !w.fullscreen;
                }
                self.relayout();
                self.wm_raise(f);
                self.size_ahead(f);
            }
            // (Super+T: maximised in any mode, inside the outer gaps with its borders; again: back
            // to its size and place. Zoomed out on the canvas, the view comes back to 1:1 first)
            "maximize" | "maximise" | "toggle-maximize" => {
                let Some(f) = focused else { return Ok(()) };
                self.max_toggle(f, true)?;
                self.wm_raise(f);
            }
            "width-next" | "width-prev" | "width-fill" => {
                let Some(f) = focused else { return Ok(()) };
                // (a floating one has no column: its width left alone, not changed out of sight
                // till it's a tile again (#359))
                if self.wm.win(f).is_some_and(|w| w.floating) {
                    return Ok(());
                }
                if self.wm.mode_at(s, k) == Mode::Tiling {
                    // (alone and untouched it fills the screen: the next step is from there, a
                    // third, as "grow" counts it. It went to two thirds (#358))
                    let lone = self.wm.screens[s].wss[k].tiled_ids(Mode::Tiling).len() == 1;
                    // (as wide as the others on the strip leave it, or the whole screen)
                    let others: f64 = self.wm.screens[s].wss[k].wins.iter().filter(|w| w.id != f && !w.floating && !w.minimized).map(|w| if w.maxed.is_some() { 1.0 } else { w.width }).sum();
                    if let Some(w) = self.wm.win_mut(f) {
                        // (maximised: from the whole width, and no longer maximised, as on niri. It
                        // changed out of sight)
                        let from = if w.maxed.take().is_some() || lone && !w.by_hand { 1.0 } else { w.width };
                        w.width = match name {
                            "width-fill" => if others < 0.9 { 1.0 - others } else { 1.0 },
                            "width-prev" => layout::prev_width(from),
                            _ => layout::next_width(from),
                        };
                        w.by_hand = true;
                    }
                    self.relayout();
                }
            }
            "grow" => {
                let d: f64 = arg.parse().ok().filter(|d: &f64| d.is_finite()).ok_or("grow: a share like 0.05 or -0.05")?;
                let Some(f) = focused else { return Ok(()) };
                // (floating: no share of the strip to grow (#359))
                if self.wm.mode_at(s, k) == Mode::Tiling && self.wm.win(f).is_some_and(|w| w.floating) {
                    return Ok(());
                }
                let mode = self.wm.mode_at(s, k);
                layout::resize(&mut self.wm.screens[s].wss[k], mode, f, d);
                self.relayout();
            }
            // (another screen, as niri's focus-monitor-left and move-column-to-monitor-left: by
            // where the screens are, "left", "right", "up", "down", or "next")
            "focus-screen" | "focus-monitor" => {
                let t = self.screen_toward(s, arg).ok_or("focus-screen: left, right, up, down or next")?;
                if t != s {
                    self.wm.screen = t;
                    let f = self.screen_focus(t);
                    self.wm_focus(f);
                    self.wm.screen = t;
                    self.pointer_to_screen(t);
                }
            }
            "move-to-screen" | "move-to-monitor" => {
                let t = self.screen_toward(s, arg).ok_or("move-to-screen: left, right, up, down or next")?;
                if let Some(f) = focused.filter(|_| t != s) {
                    self.move_to_screen(f, t, None);
                    self.pointer_to_screen(t);
                }
            }
            // (Alt+Tab, Bedrock's own: no card, straight to the window before; again with Alt
            // still held, further back. "prev": the other way)
            "cycle-windows" | "alt-tab" => self.cycle_step(if matches!(arg, "prev" | "back" | "previous") { -1 } else { 1 }),
            "zoom-in" => self.zoom_key("in")?,
            "zoom-out" => self.zoom_key("out")?,
            "zoom-reset" => self.zoom_key("reset")?,
            "pan" => {
                let ws = &mut self.wm.screens[s].wss[k];
                // (the view glides there: cam_tick)
                ws.view = Some(ws.shown_cam());
                // (a coast after a drag stops: it carried the view on from home (#148))
                ws.fling = None;
                let was = ws.cam;
                if arg == "home" {
                    ws.cam = Point::from((0.0, 0.0));
                } else {
                    let dir = Dir::parse(arg).ok_or("pan: left, right, up, down or home")?;
                    let (dx, dy) = layout::dir_step(dir, 400);
                    ws.cam += Point::from((dx as f64, dy as f64)); ws.cam = Point::from((ws.cam.x.clamp(-layout::CANVAS_FAR, layout::CANVAS_FAR), ws.cam.y.clamp(-layout::CANVAS_FAR, layout::CANVAS_FAR)));
                }
                // (zooming meanwhile: the point it zooms about goes along, so the pan shows as
                // it zooms, not all at once at its end (#652))
                if let Some((sp, cp)) = ws.zoom_anchor {
                    ws.zoom_anchor = Some((sp, cp + (ws.cam - was)));
                }
            }
            "window-focus" => {
                let id = parse_win(arg)?;
                // (gone by the time it's asked for (Alt+Tab's pick closed meanwhile): nothing
                // changes, the window you're in keeps the keys (#48))
                if !self.wm.windows.contains_key(&id) {
                    return Err(format!("no window {arg:?}"));
                }
                self.window_forward(id);
            }
            // (Desktop mode's kept window sizes forgotten, its own file too: for Settings' "Forget
            // them", which cleared Monolith's alone (#16))
            "forget-sizes" => self.desk_forget_sizes(),
            "window-minimize" => {
                let id = if arg.is_empty() { focused.ok_or("no window")? } else { parse_win(arg)? };
                // (gone since it was picked: said, not a quiet success (#559))
                if self.wm.win(id).is_none() {
                    return Err(format!("no window {arg:?}"));
                }
                if let Some(w) = self.wm.win_mut(id) {
                    w.minimized = true;
                }
                if self.wm.focused == Some(id) {
                    let at = self.wm.screens[s].wss[k].wins.iter().position(|w| w.id == id).unwrap_or(0);
                    let floated = self.wm.win(id).is_some_and(|w| w.floating);
                    let next = self.wm.next_after(s, k, at, floated);
                    // (a fullscreen window still shown: that one, not one behind it (#964))
                    let next = self.full_first(s, k, next);
                    self.relayout();
                    self.wm_focus_next(next);
                } else {
                    self.relayout();
                }
            }
            "workspace-toggle-show-desktop" | "show-desktop" => {
                // (what is put away and brought back: layout.rs show_desktop)
                if self.wm.screens[s].wss[k].show_desktop() {
                    // (the keys to one that is shown now. The one that had them closed meanwhile:
                    // none got them till a window was clicked (#965). It was brought back and
                    // minimised by hand since: focusing it brought it back with the rest (#966))
                    let f = self.wm.screens[s].wss[k].shown_focus();
                    self.relayout();
                    let f = self.full_first(s, k, f);
                    self.wm_focus(f);
                } else {
                    self.relayout();
                    self.wm_focus(None);
                }
            }
            "reload-config" => {
                // (a file that can't be read now: the settings in use kept, and why said)
                // (each file read once, so what was checked is what's used (#1006))
                let (mut c, bad) = config::load_checked(&self.wm.config).map_err(|e| {
                    tracing::warn!("reload-config: {e}; the settings in use are kept");
                    format!("not reloaded: {e}")
                })?;
                // (a file beside config.toml that's there but unreadable: what it last gave goes
                // on, the rest is reloaded, and the file is named in the answer (#1007))
                let mut trouble: Vec<String> = bad.into_iter().map(|b| format!("{b}; what this file last set is kept")).collect();
                let (before, own) = (self.wm.mode, self.wm.own);
                // (mice and touchpads: Settings' speed and acceleration now, not at the next plug-in)
                self.backend_data.pointer_settings(&c.input);
                // (the keyboard's layouts, variants and options: in use now, not only when the
                // keyboard was first made at the start (#49))
                if self.wm.config.input.keyboard() != c.input.keyboard() {
                    let (layout, variant) = (c.input.layout.clone().unwrap_or_default(), c.input.variant.clone().unwrap_or_default());
                    let xkb = smithay::input::keyboard::XkbConfig { layout: &layout, variant: &variant, options: c.input.options.clone(), ..Default::default() };
                    if let Some(k) = self.seat.get_keyboard() {
                        match k.set_xkb_config(self, xkb) {
                            Ok(()) => {
                                self.wm.kb_layout = 0;
                                self.wm.ipc_dirty = true;
                            }
                            // (refused: the keyboard goes on as it was, and so do the settings
                            // written down as in use. The refused ones were written down, so the
                            // next reload found nothing to do and never tried again (#1005))
                            Err(e) => {
                                tracing::warn!("keyboard layout {layout:?} not usable: {e:?}; the one before kept");
                                c.input.keep_keyboard(&self.wm.config.input);
                                trouble.push(format!("the keyboard layout {layout:?} can't be used; the one before is kept"));
                            }
                        }
                    }
                }
                let pointer = crate::cursor::in_use();
                let screens = self.wm.config.output.clone();
                self.wm.apply_config(c);
                if let Err(e) = self.screens_reread(screens) {
                    trouble.push(e);
                }
                // (Settings → Display → Real size for games and X11 apps, switched)
                #[cfg(feature = "xwayland")]
                self.x11_scale_apply();
                if crate::cursor::in_use() != pointer {
                    self.pointer_changed();
                }
                self.pointer_used();
                // (the mode as it is now: the file's is only where Bedrock starts)
                // (the workspaces' own layouts: theirs are what Settings just wrote)
                let now = std::mem::replace(&mut self.wm.own, own);
                self.wm.mode = before;
                // (Desktop mode on: put on when it's off (desk_apply))
                if now != own && !self.wm.desk.on {
                    self.set_layouts(before, now);
                    self.wm.ipc_dirty = true;
                }
                self.relayout();
                if !trouble.is_empty() {
                    let said = trouble.join("; ");
                    tracing::warn!("reload-config: {said}");
                    return Err(format!("reloaded, but {said}"));
                }
            }
            "keyboard-layout-next" => self.next_keyboard_layout(),
            // (Settings → Displays → Main monitor: "main-screen DP-1" kept, the pointer put there
            // now; "main-screen none" forgets it (the biggest screen then))
            "main-screen" => {
                let p = crate::config::main_screen_path();
                match arg {
                    "" => {}
                    // (not forgotten (the file couldn't be removed): said, not taken as done (#353))
                    "none" => match std::fs::remove_file(&p) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", p.display())),
                        _ => {}
                    },
                    n => {
                        if !self.space.outputs().any(|o| o.name() == n) && !self.wm.config.output.contains_key(n) {
                            return Err(format!("no screen called {n}"));
                        }
                        if let Some(d) = p.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        std::fs::write(&p, format!("{n}\n")).map_err(|e| format!("{}: {e}", p.display()))?;
                    }
                }
                self.place_pointer_on_main(true);
            }
            "planes" => {
                let v = match arg {
                    "all" => 2,
                    "normal" | "" => 1,
                    "none" => 0,
                    "same" => 3,
                    _ => return Err("planes: all, normal, same or none".into()),
                };
                crate::redraw::PLANES.store(v, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("planes {}", ["none: everything drawn into each screen's picture", "normal: a fullscreen window and the pointer straight on screen", "all: overlay planes too", "same: as normal, but only a window whose picture has the screen's own pixel format"][v as usize]);
                // (every screen drawn whole again, so what sat on a plane is in the picture at once)
                self.wm.ipc_dirty = true;
                for o in self.outputs() { self.backend_data.reset_buffers(&o); }
            }
            // (how long after a refresh the next picture is drawn, in thousandths of the time
            // between two: 0 at once (as it is), 600 as it was before; for comparing on real screens)
            "repaint-delay" => {
                let n: u32 = arg.trim().parse().map_err(|_| "repaint-delay: a number from 0 to 900 (thousandths of the time between two refreshes)".to_string())?;
                crate::redraw::DELAY.store(n.min(900), std::sync::atomic::Ordering::Relaxed);
                tracing::info!("repaint-delay {}: the next picture is drawn {}", n.min(900), if n == 0 { "as soon as a refresh has come".to_string() } else { format!("{:.0} % of the way to the next refresh", n.min(900) as f64 / 10.0) });
            }
            // (screen-share frames drawn on the graphics card when the app brings a picture there, or
            // plain memory only as it was: for telling apart what a broken share comes from)
            "share-card" => {
                let on = match arg.trim() {
                    "on" | "1" => true,
                    "off" | "0" => false,
                    _ => return Err("share-card: on or off".into()),
                };
                self.share_card_set(on);
                tracing::info!("share-card {}: {}", if on { "on" } else { "off" }, if on { "frames of new shares are drawn on the graphics card when the app can take them" } else { "shares get plain memory only (one going on moves over at its next frame)" });
            }
            "debug-frames" => {
                let t = &crate::redraw::FRAME_TRACE;
                let on = !t.load(std::sync::atomic::Ordering::Relaxed);
                t.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("debug-frames {}", if on { "on: each screen's frames while something moves, and any slow one, are said here" } else { "off" });
            }
            "debug-keys" => {
                let t = &crate::input_handler::KEY_TRACE;
                let on = !t.load(std::sync::atomic::Ordering::Relaxed);
                t.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("debug-keys {}", if on { "on: each key pressed is said here" } else { "off" });
            }
            // (screens off: Super+Shift+P, or Monolith when you've been away; any key or the
            // mouse turns them on again. They were said to be off and stayed on (#8))
            "dpms-off" | "power-off-monitors" => self.screens_power(false),
            "dpms-on" | "power-on-monitors" => self.screens_power(true),
            // (a screen that stays dark: all of them off and set up from nothing)
            "screens-again" => BackendData::screens_again(self),
            _ => return Err(format!("unknown action {name:?}")),
        }
        Ok(())
    }

    /// a window maximised, or back to its size and place (`leave_full`: out of fullscreen too, as
    /// the key does; an app asking leaves its fullscreen as it is, only what comes after changes
    /// (#694)). Never focused or shown by this: an app in the background asking for it stays
    /// where it is (#693)
    pub fn max_toggle(&mut self, f: u64, leave_full: bool) -> Result<(), String> {
        let Some((s, k, _)) = self.wm.find(f) else { return Ok(()) };
        let geo = self.wm.windows.get(&f).map(|w| SpaceElement::geometry(w).size);
        let zoomed = self.wm.mode_at(s, k) == Mode::Drift && self.wm.screens[s].wss[k].target_zoom() != 1.0;
        let name = self.wm.screens[s].name.clone();
        let part = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map_or(Size::from((960, 600)), |a| (a.0.size.w * 3 / 5, a.0.size.h * 3 / 5).into());
        if let Some(w) = self.wm.win_mut(f) {
            if leave_full {
                w.fullscreen = false;
            }
            match w.maxed {
                Some(_) => unmax(w, part),
                // (a floating one goes back to its floating size: the size it has now may be
                // one it asked for before it was placed (kitty starting maximised))
                None => w.maxed = Some(w.float_rect.filter(|_| w.floating).map(|r| r.size).or(w.canvas.map(|c| c.size)).or(geo).unwrap_or(w.natural)),
            }
        }
        // (Scrolling: back from it, the strip is where it was. It stayed where the whole screen's
        // column had it: a window beside it was gone from sight, and another one there)
        if self.wm.mode_at(s, k) == Mode::Tiling {
            let ws = &mut self.wm.screens[s].wss[k];
            if ws.get(f).is_some_and(|w| w.maxed.is_some()) { ws.scroll_was = Some((f, ws.scroll)); }
            else if let Some((_, at)) = ws.scroll_was.take_if(|x| x.0 == f) { ws.scroll = at; }
        }
        if zoomed && s == self.focused_screen_ws().0 { self.zoom_key("reset")?; }
        self.relayout();
        self.size_ahead(f);
        Ok(())
    }

    /// the screens turned off or on (see Backend::screens_power)
    pub fn screens_power(&mut self, on: bool) {
        if self.wm.screens_off == !on {
            return;
        }
        self.wm.screens_off = !on;
        tracing::info!("screens {}", if on { "on" } else { "off" });
        BackendData::screens_power(self, on);
        crate::redraw::dirty();
        self.hidden_tick();
    }

    fn places_here(&self) -> Vec<Place> {
        let (s, _) = self.focused_screen_ws();
        self.wm.screens.get(s).and_then(|sc| self.wm.places.get(&sc.name)).cloned().unwrap_or_default()
    }

    /// (the screen found as focus-screen finds it: by straight distance. This one went by the
    /// sum of the two offsets, and with three screens the two picked different ones (#243))
    fn focus_screen_toward(&mut self, dir: Dir) {
        let (s, _) = self.focused_screen_ws();
        let name = match dir {
            Dir::Left => "left",
            Dir::Right => "right",
            Dir::Up => "up",
            Dir::Down => "down",
        };
        let Some(t) = self.screen_toward(s, name).filter(|t| *t != s) else { return };
        self.wm.screen = t;
        let f = self.screen_focus(t);
        self.wm_focus(f);
    }

    /// a window `p` of the way in, the way that style comes
    fn style_fx(&self, w: &WindowElement, style: crate::moves::Style, p: f64, size: Size<i32, Logical>) -> Fx {
        let home = w.home();
        let screen = self.space.outputs().find(|o| home.as_deref() == Some(o.name().as_str())).or_else(|| self.space.outputs().next()).and_then(|o| self.space.output_geometry(o)).unwrap_or_default();
        let loc = self.space.element_location(w).unwrap_or(screen.loc) - screen.loc;
        let l = style.look(p, Rectangle::new(loc, size).to_f64(), screen.size.to_f64());
        Fx { sx: l.sx, sy: l.sy, alpha: l.alpha, anchor: crate::moves::middle(size), by: l.by, cut: crate::moves::strip(size.to_f64(), l.show), mix: 1.0 }
    }

    /// a window on its way to another size: how large it's shown now, and how
    fn sized_fx(&mut self, id: &u64, w: &WindowElement, size: Size<i32, Logical>) -> Option<(Size<f64, Logical>, Fx)> {
        let a = self.wm.sizing.get(id).copied()?;
        if Wm::over(a.start, self.wm.anim_ms, self.wm.move_ease) {
            self.wm.sizing.remove(id);
            return None;
        }
        let now = self.wm.size_now(&a);
        Some((now, size_fx(now, size, w.decoration_state().before.as_ref().map(|b| b.size), a.whole, self.wm.mixed(&a))))
    }

    /// each frame: opening windows grow in and fade in; a window whose size changed is drawn
    /// going from the old size to the new one
    fn window_fx(&mut self) {
        // (and anything left of a window gone some other way: never a reason to keep drawing)
        let wins = &self.wm.windows;
        self.wm.fading.retain(|id, _| wins.contains_key(id));
        self.wm.arriving.retain(|id, _| wins.contains_key(id));
        self.wm.pulse.retain(|id, _| wins.contains_key(id));
        self.wm.sending.retain(|id| wins.contains_key(id));
        self.wm.min_seen.retain(|id| wins.contains_key(id));
        self.wm.min_to.retain(|id, _| wins.contains_key(id));
        self.wm.restoring.retain(|id, _| wins.contains_key(id));
        let ids: Vec<u64> = self.wm.windows.keys().copied().collect();
        for id in ids {
            let Some(w) = self.wm.windows.get(&id).cloned() else { continue };
            let geo = SpaceElement::geometry(&w);
            let mapped = self.space.element_location(&w).is_some();
            let size = geo.size;
            // (a fullscreen window come over from another screen: unseen till it has drawn at its
            // new place's size, then in as when opened)
            if let Some((old, t0)) = self.wm.arriving.get(&id).copied() {
                let want = self.wm.places.values().flatten().find(|p| p.id == id).map(|p| p.rect.size);
                let there = want.is_none_or(|s| s == size) || (want.is_some() && want == Some(old) && size == old);
                if there || t0.elapsed() > Duration::from_millis(700) || !mapped {
                    self.wm.arriving.remove(&id);
                    self.wm.sizes.insert(id, size);
                    self.wm.sizing.remove(&id);
                    self.wm.opening.insert(id, None);
                } else {
                    self.wm.sizes.insert(id, size);
                    let fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: 1.0, sy: 1.0, alpha: 0.0, anchor: (0.0, 0.0).into() });
                    if w.fx() != fx {
                        w.set_fx(fx);
                    }
                    continue;
                }
            }
            // (a size change: not while it's being dragged bigger (it follows the pointer), nor
            // when it first gets a size. Going fullscreen and back too, as on niri: it grows to
            // the screen from where it was)
            let before = self.wm.sizes.insert(id, size);
            if let Some(b) = before {
                if b != size && !b.is_empty() && !size.is_empty() && mapped && self.wm.anim_ms > 0 && !resizing_by_hand(&w) && !self.wm.growing && !matches!(self.wm.opening.get(&id), Some(None)) {
                    let from = match self.wm.sizing.get(&id) {
                        Some(a) => {
                            // (scaled by its old picture: what's shown now, in the new size's terms)
                            let now = self.wm.size_now(a);
                            now
                        }
                        None => b.to_f64(),
                    };
                    // (what it showed till now: the new one comes up over it, and it's seen where that
                    // ends while the frame is still larger. Two changes close together: the one
                    // that reaches furthest)
                    {
                        let mut st = w.decoration_state();
                        let st = &mut *st;
                        let over = |s: Size<i32, Logical>| s.w as f64 + 1.0 >= from.w && s.h as f64 + 1.0 >= from.h;
                        if !st.before.as_ref().is_some_and(|x| over(x.size) && !over(b)) {
                            st.before = st.last.take().map(|pic| crate::shell::ssd::Before { pic, size: b, ids: Vec::new(), commit: Default::default() });
                        }
                    }
                    // (its new picture came for a change already on its way: carried on, not begun
                    // again; to the size it took, if that isn't quite the one it was told)
                    let now = Some(Instant::now());
                    let v0 = self.wm.sizing.get(&id).map_or(0.0, |a| self.wm.size_v0(a, from, size));
                    match self.wm.sizing.get_mut(&id) {
                        Some(a) if a.ahead => { a.to = size; a.ahead = false; a.drawn = now; }
                        _ => { self.wm.sizing.insert(id, SizeAnim { from, to: size, start: Instant::now(), ahead: false, whole: false, v0, drawn: now }); }
                    }
                }
            }
            let mut fx = None;
            if let Some(start) = self.wm.opening.get(&id).copied() {
                match start {
                    None if mapped && !size.is_empty() => {
                        self.wm.opening.insert(id, Some(Instant::now()));
                        fx = Some(self.style_fx(&w, self.wm.open_style, 0.0, size));
                    }
                    None => {}
                    Some(t0) => {
                        let t = Wm::eased_ms(t0, self.wm.open_ms, self.wm.open_ease);
                        if Wm::over(t0, self.wm.open_ms, self.wm.open_ease) {
                            self.wm.opening.remove(&id);
                        } else {
                            fx = Some(match self.sized_fx(&id, &w, size) {
                                // (still coming when it had to make room for the next one: both at
                                // once. It was at its new size in one frame)
                                Some((now, s)) => {
                                    let o = self.style_fx(&w, self.wm.open_style, t, now.to_i32_round());
                                    let whole = Rectangle::from_size((now.w / s.sx, now.h / s.sy).into());
                                    let cut = o.cut.map_or(whole, |c| Rectangle::new((c.loc.x / s.sx, c.loc.y / s.sy).into(), (c.size.w / s.sx, c.size.h / s.sy).into()));
                                    // (the point it grows from: the same one with both its scales)
                                    let at = |a: f64, o: f64, s: f64| if (1.0 - o * s).abs() > 1e-6 { a * (1.0 - o) / (1.0 - o * s) } else { 0.0 };
                                    Fx { sx: o.sx * s.sx, sy: o.sy * s.sy, anchor: (at(o.anchor.x, o.sx, s.sx), at(o.anchor.y, o.sy, s.sy)).into(), cut: Some(cut), mix: s.mix, ..o }
                                }
                                None => self.style_fx(&w, self.wm.open_style, t, size),
                            });
                        }
                    }
                }
            } else if let Some(a) = self.wm.sizing.get(&id).copied().filter(|a| a.ahead && a.to != size) {
                // (still waiting for the app's new size: its old picture till it's there, its frame
                // on its way already (not past a second and a half))
                let big = self.wm.win(id).is_some_and(|x| x.fullscreen || x.maxed.is_some());
                if a.start.elapsed() > Duration::from_millis(if big { 1500 } else { 400 }) {
                    // (it stays as it is: back to that, not at once)
                    let from = self.wm.size_now(&a);
                    self.wm.sizing.insert(id, SizeAnim { from, to: size, start: Instant::now(), ahead: false, whole: false, v0: 0.0, drawn: None });
                } else {
                    let now = self.wm.size_now(&a);
                    fx = Some(size_fx(now, size, w.decoration_state().before.as_ref().map(|b| b.size), a.whole, self.wm.mixed(&a)));
                }
            } else if let Some(a) = self.wm.sizing.get(&id).copied() {
                if Wm::over(a.start, self.wm.anim_ms, self.wm.move_ease) || a.to != size {
                    self.wm.sizing.remove(&id);
                } else {
                    let now = self.wm.size_now(&a);
                    fx = Some(size_fx(now, size, w.decoration_state().before.as_ref().map(|b| b.size), a.whole, self.wm.mixed(&a)));
                }
            }
            // (closing by a key: shrinking a little and fading; asked to close once faded. Still
            // there a while later (it asked "are you sure?"): shown again)
            if let Some((t0, asked)) = self.wm.closing.get(&id).copied() {
                let t = (t0.elapsed().as_secs_f64() * 1000.0 / (self.wm.anim_ms as f64 * 0.6).max(1.0)).min(1.0);
                let e = 1.0 - (1.0 - t).powi(3);
                match asked {
                    None if t >= 1.0 => {
                        close(&w);
                        self.wm.closing.insert(id, (t0, Some(Instant::now())));
                    }
                    Some(a) if a.elapsed() > Duration::from_millis(700) => {
                        self.wm.closing.remove(&id);
                        self.wm.opening.insert(id, None);
                    }
                    _ => {}
                }
                if self.wm.closing.contains_key(&id) {
                    fx = Some(self.style_fx(&w, self.wm.close_style, 1.0 - e, size));
                }
            }
            // (fullscreen and still gliding to its place: drawn as any window till it's there (the
            // screen's fullscreen picture is the window alone, at its place, with no effects))
            if fx.is_none() && self.wm.anims.contains_key(&id) && self.wm.win(id).is_some_and(|x| x.fullscreen) {
                fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: 1.0, sy: 1.0, alpha: 1.0, anchor: (0.0, 0.0).into() });
            }
            // (brought back after being minimised: growing out of the bar's point to its place)
            if let Some((t0, to, p0)) = self.wm.restoring.get(&id).copied() {
                match self.space.element_location(&w) {
                    _ if Wm::over(t0, self.wm.open_ms, self.wm.open_ease) => {
                        self.wm.restoring.remove(&id);
                    }
                    Some(loc) => {
                        let p = p0 * (1.0 - Wm::eased_ms(t0, self.wm.open_ms, self.wm.open_ease));
                        let (k, alpha) = crate::ghost::min_look(p);
                        fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: k, sy: k, alpha: alpha * fx.map_or(1.0, |f| f.alpha), anchor: to - loc.to_f64() });
                    }
                    None => {}
                }
            }
            // (Fade switching: coming up or going where it is)
            if let Some((t0, coming)) = self.wm.fading.get(&id).copied() {
                let t = (t0.elapsed().as_secs_f64() * 1000.0 / self.wm.ws_ms.max(1) as f64).min(1.0);
                if t >= 1.0 || !mapped {
                    self.wm.fading.remove(&id);
                } else {
                    let e = 1.0 - (1.0 - t).powi(3);
                    let a = (if coming { e } else { 1.0 - e }) as f32;
                    fx = Some(match fx {
                        Some(f) => Fx { alpha: f.alpha * a, ..f },
                        None => Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: 1.0, sy: 1.0, alpha: a, anchor: (0.0, 0.0).into() },
                    });
                }
            }
            // (sent to another workspace: fading and a little smaller as it slides off)
            if self.wm.sending.contains(&id) {
                match self.wm.anims.get(&id).copied().filter(|_| self.wm.leaving.contains(&id)) {
                    Some(a) => {
                        let t = self.wm.progress(&a).clamp(0.0, 1.0);
                        if fx.is_none() {
                            let k = 1.0 - 0.1 * t;
                            fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: k, sy: k, alpha: (1.0 - t) as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                        }
                    }
                    None => {
                        self.wm.sending.remove(&id);
                    }
                }
            }
            // (switched to by Alt+Tab: it breathes, a little smaller and softer and back, easing
            // in and out both ways)
            if let Some(t0) = self.wm.pulse.get(&id).copied() {
                let t = t0.elapsed().as_secs_f64() * 1000.0 / (self.wm.anim_ms as f64 * 0.9).max(1.0);
                if t >= 1.0 || self.wm.anim_ms == 0 {
                    self.wm.pulse.remove(&id);
                } else if fx.is_none() && !self.wm.win(id).is_some_and(|x| x.fullscreen) {
                    let b = 0.5 - 0.5 * (std::f64::consts::TAU * t).cos();
                    let k = 1.0 - 0.03 * b;
                    fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: k, sy: k, alpha: (1.0 - 0.15 * b) as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                }
            }
            // (held by the pointer: a little smaller and see-through, lifted off the strip)
            if let Some(p) = self.wm.pulled.filter(|p| p.id == id) {
                // (pulled out of fullscreen: shrinking round the pointer, its old picture too till
                // the app has drawn the new size; a floating one whole again at the end)
                let held = self.wm.dragging.is_some_and(|(d, _)| d == id);
                let t = self.wm.eased(p.start);
                let there = size == p.to || p.start.elapsed() > Duration::from_millis(1500);
                self.wm.sizing.remove(&id);
                if !held && (p.k < 1.0 || t >= 1.0 && there && Wm::over(p.start, self.wm.anim_ms, self.wm.move_ease)) {
                    self.wm.pulled = None;
                } else {
                    let (r, anchor) = p.drawn(size, t);
                    fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: r, sy: r, alpha: if held { 1.0 - 0.15 * t.clamp(0.0, 1.0) as f32 } else { 1.0 }, anchor });
                }
            } else if self.wm.dragging.is_some_and(|(d, _)| d == id) {
                fx = Some(Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: 0.96, sy: 0.96, alpha: 0.85, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
            }
            // (Canvas zoomed: drawn smaller about its box's corner, on top of any other effect)
            if self.wm.mode_of(id) == Mode::Drift {
                let z = self.wm.find(id).map_or(1.0, |(s, k, _)| self.wm.screens[s].wss[k].shown_zoom());
                // (a maximised one too stays whole: it fills the screen's room whatever the zoom,
                // and was shrunk into its corner while still told it was maximised (#456))
                if (z - 1.0).abs() > 1e-4 && !self.wm.win(id).is_some_and(|x| x.fullscreen || x.maxed.is_some()) {
                    fx = Some(match fx {
                        None => Fx { cut: None, mix: 1.0, by: (0.0, 0.0), sx: z, sy: z, alpha: 1.0, anchor: (0.0, 0.0).into() },
                        Some(f) => {
                            let (kx, ky) = (z * f.sx, z * f.sy);
                            let ax = if (1.0 - kx).abs() > 1e-6 { z * f.anchor.x * (1.0 - f.sx) / (1.0 - kx) } else { 0.0 };
                            let ay = if (1.0 - ky).abs() > 1e-6 { z * f.anchor.y * (1.0 - f.sy) / (1.0 - ky) } else { 0.0 };
                            Fx { sx: kx, sy: ky, alpha: f.alpha, anchor: (ax, ay).into(), by: f.by, cut: f.cut, mix: f.mix }
                        }
                    });
                }
            }
            // (still growing to fullscreen: its corners stay round till it's nearly at the screen's
            // edges. Square from the start, they stuck out over the Frame's round ones on the way)
            if self.wm.win(id).is_some_and(|x| x.fullscreen) {
                let full = self.wm.places.values().flatten().find(|p| p.id == id).map(|p| p.rect.size);
                w.set_radius(full.map_or(0.0, |full| growing_radius(self.wm.corner, full, size, fx.map(|f| (f.sx, f.sy)), fx.and_then(|f| f.cut).map(|c| c.size))));
            }
            if w.fx() != fx {
                w.set_fx(fx);
            }
            if !self.wm.sizing.contains_key(&id) {
                w.decoration_state().before = None;
            }
            move_log(id, self.space.element_location(&w), size, fx);
        }
    }

    /// the workspace switched while a window is held by the pointer (or a finger): it comes along
    /// and stays under it, as on niri and Hyprland. It was left behind on the workspace it was
    /// picked up on, so a floating window couldn't be dragged from one to another. Its id
    fn carry_held(&mut self, s: usize, from: usize, to: usize) -> Option<u64> {
        if from == to {
            return None;
        }
        let drift = self.wm.mode_at(s, from) == Mode::Drift;
        let id = self.wm.screens[s].wss[from].wins.iter().find(|x| {
            // (a tile being resized is held too, but isn't going anywhere)
            let free = (drift || x.floating) && !self.wm.growing;
            self.wm.dragging.is_some_and(|(d, _)| d == x.id) || free && self.wm.windows.get(&x.id).is_some_and(|w| w.held())
        })?.id;
        let at = self.wm.windows.get(&id).and_then(|w| self.space.element_location(w));
        let name = self.wm.screens[s].name.clone();
        let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
        let i = self.wm.screens[s].wss[from].wins.iter().position(|w| w.id == id)?;
        let old = self.wm.screens[s].wss[from].wins.remove(i);
        let rest = self.wm.next_after(s, from, i, old.floating);
        let next = self.full_first(s, from, rest);
        self.wm.screens[s].wss[from].focus = next;
        let onto_canvas = self.wm.mode_at(s, to) == Mode::Drift;
        let shown = self.wm.windows.get(&id).map(|w| w.geometry().size).unwrap_or_default();
        let ws = &mut self.wm.screens[s].wss[to];
        let mut w = old;
        // (held from a Canvas onto tiles: it floats over them where it's let go, as one from another
        // screen does. It lay over them at a tile's size, with an empty place in the layout)
        if drift && !onto_canvas && !w.floating {
            if let (Some(at), Some(area)) = (at, area) {
                w.floating = true;
                w.float_rect = Some(Rectangle::new(at - area.loc, if shown.is_empty() { w.natural } else { shown }));
            }
        }
        // (Canvas: the same place on the screen, seen from that workspace's own view)
        if let (Some(at), Some(area), Some(c)) = (at, area, w.canvas.as_mut()) {
            let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
            c.loc = (((at.x - area.loc.x) as f64 / z + cam.x) as i32, ((at.y - area.loc.y) as f64 / z + cam.y) as i32).into();
        }
        ws.focus = Some(id);
        ws.split_at = None;
        ws.wins.push(w);
        Some(id)
    }

    pub fn switch_workspace(&mut self, s: usize, to: usize) {
        let _slow = crate::slow::span("a workspace switched");
        if s >= self.wm.screens.len() || to >= layout::WORKSPACES {
            return;
        }
        self.wm.screen = s;
        let from_ws = self.wm.screens[s].active;
        let carried = self.carry_held(s, from_ws, to);
        // (the windows shown now, to slide away)
        // (and the glides they're on: the layout below ends those of windows not shown any more)
        let going: HashMap<u64, Anim> = self.wm.screens[s].wss[from_ws].wins.iter().filter_map(|x| Some((x.id, *self.wm.anims.get(&x.id)?))).collect();
        let shown: HashMap<u64, Point<f64, Logical>> = going.iter().map(|(id, a)| (*id, self.wm.shown_at(*id, a.to))).collect();
        let leaving: Vec<(u64, WindowElement, Point<i32, Logical>)> = if from_ws != to && self.wm.ws_ms > 0 {
            self.wm.screens[s].wss[from_ws]
                .wins
                .iter()
                .filter_map(|x| {
                    let w = self.wm.windows.get(&x.id)?;
                    let at = self.space.element_location(w)?;
                    Some((x.id, w.clone(), at))
                })
                .collect()
        } else {
            Vec::new()
        };
        self.wm.screens[s].active = to;
        // (one held, onto a fullscreen window: that one gives way, or it went behind it unseen)
        if let Some(c) = carried { self.fullscreen_gives_way(c); }
        // (the window carried along: neither slid nor faded, it's under the pointer)
        let arriving = |state: &Self| state.wm.screens[s].ws().wins.iter().map(|w| w.id).filter(|x| Some(*x) != carried).collect::<Vec<_>>();
        // (the one it had, else the first shown: its own was minimised meanwhile, and none had the
        // keys on the way back (#240))
        let f = self.screen_focus(s);
        self.relayout();
        // (no glide in from where the windows were on the other workspace; one still sliding off
        // to here (just sent) is simply here)
        // (the workspace it's on already: nothing comes from elsewhere, a window on its way to a
        // new place carries on. It was put straight there (#647))
        let stay = from_ws == to;
        for id in self.wm.screens[s].ws().wins.iter().map(|w| w.id).collect::<Vec<_>>() {
            if stay && !self.wm.leaving.contains(&id) && !self.wm.sending.contains(&id) {
                continue;
            }
            self.wm.leaving.remove(&id);
            self.wm.sending.remove(&id);
            if let Some(a) = self.wm.anims.remove(&id) {
                if let Some(w) = self.wm.windows.get(&id).cloned() {
                    self.space.map_element(w, a.to, false);
                }
            }
        }
        // (the workspaces as a column, as on niri: going to a later one, the old slides up and
        // the new comes from below; to an earlier one, the other way)
        // (Fade: each in its place, the new ones coming up as the old ones go. Nothing travels: the
        // slide went up through the screen above, and quick switches up and down showed pieces
        // of it. A window already fading carries on from how faded it is)
        if from_ws != to && self.wm.ws_ms > 0 && self.wm.ws_fade {
            let ms = self.wm.ws_ms;
            let now = Instant::now();
            let from_seen = |f: Option<&(Instant, bool)>, coming: bool| -> Instant {
                match f {
                    Some((t0, was_in)) => {
                        // (by how much is seen now, through the fade's curve both ways: the time
                        // taken as the part seen flashed it, 87 % seen going on from 12 % (#391))
                        let t = (t0.elapsed().as_secs_f64() * 1000.0 / ms as f64).min(1.0);
                        let e = 1.0 - (1.0 - t).powi(3);
                        let seen = if *was_in { e } else { 1.0 - e };
                        let want = if coming { seen } else { 1.0 - seen };
                        let k = 1.0 - (1.0 - want).clamp(0.0, 1.0).cbrt();
                        now - Duration::from_secs_f64(k * ms as f64 / 1000.0)
                    }
                    None => now,
                }
            };
            for id in arriving(self) {
                let t0 = from_seen(self.wm.fading.get(&id), true);
                self.wm.fading.insert(id, (t0, true));
            }
            for (id, w, at) in leaving {
                let t0 = from_seen(self.wm.fading.get(&id), false);
                self.wm.fading.insert(id, (t0, false));
                self.wm.leaving.insert(id);
                // (unmapped when its fade is over: a glide that goes nowhere, as long)
                let left = ms as f64 - t0.elapsed().as_secs_f64() * 1000.0;
                self.wm.anims.insert(id, Anim { from: at.to_f64(), to: at, start: now, v0: 0.0, ms: left.max(1.0), ease: Ease::default() });
                self.space.map_element(w, at, false);
            }
        } else if from_ws != to && self.wm.ws_ms > 0 {
            let name = self.wm.screens[s].name.clone();
            let h = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(&o)).map_or(1080, |g| g.size.h);
            let (ms, ease) = (self.wm.ws_ms as f64, self.wm.ws_ease);
            // (one that's over: a new column, from the workspace shown)
            let mut col = self.wm.screens[s].column.take().filter(|c| c.row(from_ws) == Some(c.to) && !c.over(c.start.elapsed().as_secs_f64())).unwrap_or_else(|| Column::new(from_ws));
            let was = col.to;
            self.wm.together = None;
            col.go(to, to > from_ws, col.start.elapsed().as_secs_f64(), ms, ease);
            let (start, v0, view) = (col.start, col.v0, col.from);
            for id in arriving(self) {
                let Some(w) = self.wm.windows.get(&id).cloned() else { continue };
                // (a fullscreen one slides in too: drawn as any window till it's in place)
                let Some(at) = self.space.element_location(&w) else { continue };
                let from = at.to_f64() + Point::from((0.0, (col.to as f64 - view) * h as f64));
                self.wm.anims.insert(id, Anim { from, to: at, start, v0, ms, ease });
                self.space.map_element(w, from.to_i32_round(), false);
            }
            // (those of the workspace just left, and of any before it still going by)
            let before: Vec<u64> = self.wm.leaving.iter().copied().filter(|x| !self.wm.sending.contains(x) && !leaving.iter().any(|l| l.0 == *x)).collect();
            let before: Vec<_> = before.into_iter().filter_map(|id| { let w = self.wm.windows.get(&id)?.clone(); let at = self.space.element_location(&w)?; Some((id, w, at)) }).collect();
            for (id, w, at) in leaving.into_iter().chain(before) {
                let Some(row) = self.wm.find(id).filter(|f| f.0 == s).and_then(|f| col.row(f.1)) else { continue };
                // (its own place on its workspace: where it was going, less how far that row was
                // from the view's; one that rests is in it)
                let home = going.get(&id).or_else(|| self.wm.anims.get(&id)).map_or(at, |a| a.to - Point::from((0, (row - was) * h)));
                let from = shown.get(&id).copied().unwrap_or_else(|| self.wm.shown_at(id, at));
                self.wm.leaving.insert(id);
                self.wm.anims.insert(id, Anim { from, to: home + Point::from((0, (row - col.to) * h)), start, v0, ms, ease });
                self.space.map_element(w, at, false);
            }
            self.wm.screens[s].column = Some(col);
        }
        self.wm_focus(f);
        if f.is_none() {
            self.wm_focus(None);
        }
    }

    fn next_keyboard_layout(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.with_xkb_state(self, |mut ctx| {
            let n = ctx.xkb().lock().unwrap_or_else(|e| e.into_inner()).layouts().count() as u32;
            if n > 1 {
                let cur = ctx.xkb().lock().unwrap_or_else(|e| e.into_inner()).active_layout().0;
                ctx.set_layout(smithay::input::keyboard::Layout((cur + 1) % n));
            }
        });
        self.wm.ipc_dirty = true;
    }

    /// a key pressed with modifiers: Bedrock's action for it, if it has one
    pub fn bind_for(&self, m: &smithay::input::keyboard::ModifiersState, sym: smithay::input::keyboard::Keysym) -> Option<String> {
        self.wm.binds.iter().find(|(c, _)| c.matches(m, sym)).map(|(_, a)| a.clone())
    }

    /// a window moved by hand (dragged): where the layout keeps it, so it stays there
    pub fn wm_moved(&mut self, w: &WindowElement, loc: Point<i32, Logical>) {
        self.wm_moved_on(w, loc, None);
    }

    /// a window dragged by the pointer, now at `pointer`: over another screen it goes to it.
    /// (The pointer's place handed in: asked of the pointer here, inside its own grab, it waited
    /// on itself for ever: Bedrock froze and the watchdog ended the session, 12-11)
    pub fn wm_dragged(&mut self, w: &WindowElement, loc: Point<i32, Logical>, pointer: Point<f64, Logical>) {
        self.wm_moved_on(w, loc, Some(pointer));
        self.desk_drag_snap(w, pointer);
    }

    /// (`pointer`: where a drag's pointer is; None for a resize, whose edge may go to another
    /// screen without the window going there)
    fn wm_moved_on(&mut self, w: &WindowElement, loc: Point<i32, Logical>, pointer: Option<Point<f64, Logical>>) {
        let id = win_id(w);
        self.wm.anims.remove(&id);
        let Some((s, k, _)) = self.wm.find(id) else { return };
        // (let go over another screen: the window goes over to it, where it was dropped)
        let under = pointer.and_then(|p| self.space.output_under(p).next().map(|o| o.name()));
        if let Some(t) = under.and_then(|n| self.wm.screens.iter().position(|x| x.name == n)) {
            if t != s {
                self.move_to_screen(id, t, Some(loc));
                return;
            }
        }
        let name = self.wm.screens[s].name.clone();
        let Some(o) = self.outputs().into_iter().find(|o| o.name() == name) else { return };
        let Some((area, _)) = areas(&self.space, &o) else { return };
        // (just out of fullscreen, the app not at its new size yet: that one, not the screen's)
        let size = self.wm.pulled.filter(|p| p.id == id).map_or_else(|| SpaceElement::geometry(w).size, |p| p.to);
        // (`loc` is the window's own corner, as the space has it: the shadow isn't in it)
        let at = loc;
        let mode = self.wm.mode_at(s, k);
        let ws = &mut self.wm.screens[s].wss[k];
        let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
        // (fullscreen or maximised while it was held: the place it goes back to stays)
        if let Some(x) = ws.get_mut(id).filter(|x| !x.fullscreen && x.maxed.is_none()) {
            match mode {
                Mode::Drift => x.canvas = Some(Rectangle::new((((at.x - area.loc.x) as f64 / z + cam.x) as i32, ((at.y - area.loc.y) as f64 / z + cam.y) as i32).into(), size)),
                // (a floating one keeps where it's put; a tile stays a tile: the layout has it)
                Mode::Hypr | Mode::Tiling if x.floating => x.float_rect = Some(Rectangle::new(at - area.loc, size)),
                Mode::Hypr | Mode::Tiling => {}
            }
        }
        #[cfg(feature = "xwayland")]
        if z == 1.0 {
            self.x11_told_place(w, loc, false);
        }
    }

    /// An X11 window moved by hand is told where it is as it goes (not for every step of a fast
    /// mouse; `now`: let go, its last place). It wasn't told till the next layout: a game's menus
    /// opened where its window had been, and the bars it keeps round it (sats.rs) stayed behind
    #[cfg(feature = "xwayland")]
    pub fn x11_told_place(&mut self, w: &WindowElement, loc: Point<i32, Logical>, now: bool) {
        let Some(x) = w.0.x11_surface().cloned() else { return };
        if self.wm.win(win_id(w)).is_none_or(|x| x.fullscreen) || !now && self.wm.x11_told.elapsed() < Duration::from_millis(8) {
            return;
        }
        self.wm.x11_told = Instant::now();
        let want = Rectangle::new(loc + Point::from((0, crate::desk::bar_h(w))), x.geometry().size);
        if x.geometry() != want {
            let _ = x.configure(want);
        }
        // (held, it's raised over everything: its own bars and pop-ups stay over it)
        self.restack();
    }

    /// resized by its top or left edge, the window moved: a floating or drifting one's spot follows
    /// (a tile keeps its place: the layout has it)
    pub fn wm_resize_moved(&mut self, w: &WindowElement, loc: Point<i32, Logical>) {
        let id = win_id(w);
        let mode = self.wm.mode_of(id);
        let floats = self.wm.win(id).is_some_and(|x| match mode {
            Mode::Drift => true,
            Mode::Hypr | Mode::Tiling => x.floating,
        });
        if floats {
            self.wm_moved_on(w, loc, None);
        }
    }

    /// a window moved or resized by hand let go: one that's the layout's by now (the layout changed
    /// by its key while it was held) goes to its place. (After the grab's own turn: the layout
    /// moves the pointer's focus)
    pub fn wm_let_go(&mut self, w: &WindowElement) {
        if self.wm_can_size(w) { return; }
        let w = w.clone();
        self.handle.insert_idle(move |d| if d.wm.win(win_id(&w)).is_some() { d.relayout(); });
    }

    /// an app may resize this window by its own edge: a tile has the layout's size (it grew over
    /// the ones beside it), a fullscreen or maximised one the screen's
    pub fn wm_can_size(&self, w: &WindowElement) -> bool {
        !self.wm_is_tile(w) && !self.wm.win(win_id(w)).is_some_and(|x| x.fullscreen || x.maxed.is_some())
    }

    /// an open menu of another app closes as the keys go elsewhere (`keep`: the surface that gets
    /// them): a menu keeps the keys while it's open, and what was typed in the launcher or in the
    /// next window went to it
    pub(crate) fn menus_let_go(&mut self, keep: Option<&smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>) {
        use smithay::desktop::{find_popup_root_surface, PopupManager};
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let Some(crate::focus::KeyboardFocusTarget::Popup(p)) = keyboard.current_focus() else { return };
        let root = find_popup_root_surface(&p).ok();
        if root.is_some() && root.as_ref() == keep { return; }
        if let Some(r) = root {
            let open: Vec<_> = PopupManager::popups_for_surface(&r).map(|(p, _)| p).collect();
            for p in open { let _ = PopupManager::dismiss_popup(&r, &p); }
        }
        // (an input method's hold on the keyboard isn't the menu's)
        if keyboard.is_grabbed() && !smithay::wayland::input_method::InputMethodSeat::input_method(&self.seat).keyboard_grabbed() {
            keyboard.unset_grab(self);
        }
    }

    /// a panel (or a menu of one) has the keys and is still up
    fn panel_has_keys(&self) -> bool {
        use crate::focus::KeyboardFocusTarget as K;
        let of = match self.seat.get_keyboard().and_then(|k| k.current_focus()) {
            Some(K::LayerSurface(l)) => l.wl_surface().clone(),
            Some(K::Popup(p)) => match smithay::desktop::find_popup_root_surface(&p) { Ok(r) => r, Err(_) => return false },
            _ => return false,
        };
        self.space.outputs().any(|o| layer_map_for_output(o).layers().any(|l| {
            *l.wl_surface() == of
                && l.cached_state().keyboard_interactivity != smithay::wayland::shell::wlr_layer::KeyboardInteractivity::None
                && smithay::backend::renderer::utils::with_renderer_surface_state(&of, |s| s.buffer().is_some()).unwrap_or(false)
        }))
    }

    /// Super with the left or right mouse button on a window (as on niri and Hyprland): left drags
    /// it (a floating or drifting one moves; a tile is dropped on another to swap with it), right
    /// resizes it (from the nearest corner; a tile's share follows the pointer). true: taken
    pub fn super_button(&mut self, button: u32, serial: smithay::utils::Serial) -> bool {
        use crate::shell::{PointerMoveSurfaceGrab, ResizeEdge, SuperGrab, SuperKind};
        use smithay::input::pointer::{Focus, GrabStartData};
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        if button != LEFT && button != RIGHT {
            return false;
        }
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() {
            return false;
        }
        let at = pointer.current_location();
        let Some((window, loc)) = self.window_under(at) else {
            // (Canvas, nothing under it: the canvas itself is held and moved)
            if self.wm.mode_on(self.screen_under_pointer()) == Mode::Drift && button == LEFT && !self.is_locked() {
                // (the canvas under the pointer, kept till it's let go: the keys' screen was
                // panned, another one when a window there had been focused by key (#277))
                let s = self.screen_under_pointer();
                let k = self.wm.screens.get(s).map_or(0, |x| x.active);
                self.wm.pan_ws = self.wm.screens.get(s).map(|x| (x.name.clone(), k));
                if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
                    ws.fling = None;
                }
                self.wm.pan_track.clear();
                let start_data = GrabStartData { focus: None, button, location: at };
                let grab = SuperGrab { start_data, window: None, kind: SuperKind::Pan { last: at } };
                pointer.set_grab(self, grab, serial, Focus::Clear);
                return true;
            }
            return false;
        };
        let id = win_id(&window);
        let Some((s, k, _)) = self.wm.find(id) else { return false };
        if self.wm.screens[s].wss[k].get(id).is_some_and(|w| w.fullscreen) {
            if button != LEFT {
                return false;
            }
            // (fullscreen: out of it once the pointer has gone a little way, and dragged on from
            // there, as on Hyprland and Plasma. It did nothing)
            self.wm_focus(Some(id));
            let start_data = GrabStartData { focus: None, button, location: at };
            let grab = SuperGrab { start_data, window: None, kind: SuperKind::Pull { window, from: at, done: false } };
            pointer.set_grab(self, grab, serial, Focus::Clear);
            return true;
        }
        let mode = self.wm.mode_at(s, k);
        let floating = self.wm.screens[s].wss[k].get(id).is_some_and(|w| w.floating);
        let free = mode == Mode::Drift || floating;
        self.wm_focus(Some(id));
        let start_data = GrabStartData { focus: None, button, location: at };
        if button == LEFT {
            if free {
                // (Desktop mode, maximised or snapped: back to its size under the pointer first, as
                // its title bar dragged does; it was dragged at the screen's size and its place
                // to come back to lost (#399))
                if self.wm.desk.on || self.wm.win(id).is_some_and(|x| x.maxed.is_some()) {
                    let held = self.space.element_location(&window).map_or((0.0, 0.0).into(), |c| at - c.to_f64());
                    self.desk_pull_free(&window, at, held);
                }
                // (from its own corner, as the space has it: `loc` is its drawn one, shadow and all,
                // and the window jumped by its shadow as the drag began)
                let initial_window_location = self.space.element_location(&window).unwrap_or(loc);
                let grab = PointerMoveSurfaceGrab { start_data, window, initial_window_location };
                pointer.set_grab(self, grab, serial, Focus::Clear);
            } else {
                // (a tile, in Scrolling and Tiling alike: it comes up, follows the pointer and drops
                // back into the layout, as on niri and Hyprland. Only floating ones (Super+R) move
                // freely)
                self.wm_tile_drag(&window, button, at, serial);
            }
            return true;
        }
        if !free {
            let width = self.space.output_under(at).next().and_then(|o| self.space.output_geometry(o)).map_or(1920.0, |g| g.size.w as f64);
            self.wm.growing = true;
            let grab = SuperGrab { start_data, window: Some(window), kind: SuperKind::Grow { last_x: at.x, width } };
            pointer.set_grab(self, grab, serial, Focus::Clear);
            return true;
        }
        // (maximised: it's resized from the size it has now, and stays that; it snapped back)
        if self.wm.win_mut(id).is_some_and(|x| x.maxed.take().is_some()) {
            if let Some(at) = self.space.element_location(&window) { self.wm_moved_on(&window, at, None); }
            self.relayout();
        }
        // (a floating or drifting window: from the corner nearest the pointer. An X11 one too, as
        // its edge held does: it needed a Wayland one, and the click went to the app (#398))
        let geo = window.geometry();
        // (its box on the screen; zoomed out, drawn that much smaller)
        let corner = self.space.element_location(&window).unwrap_or(loc + geo.loc);
        let rel = (at - corner.to_f64()).downscale(self.window_zoom(&window));
        let mut edges = ResizeEdge::empty();
        edges |= if rel.x < geo.size.w as f64 / 2.0 { ResizeEdge::LEFT } else { ResizeEdge::RIGHT };
        edges |= if rel.y < geo.size.h as f64 / 2.0 { ResizeEdge::TOP } else { ResizeEdge::BOTTOM };
        self.start_resize(window, edges, button, serial, at)
    }

    /// a fullscreen window dragged with Super: out of fullscreen, under the pointer at the place
    /// it was held by, and on with the drag: a tile is carried (smaller) and dropped into the
    /// layout, here or on another screen; a floating one, or one on the Canvas or the desktop,
    /// moves at its own size
    pub fn wm_pull_full(&mut self, w: &WindowElement, button: u32) {
        use crate::shell::{PointerMoveSurfaceGrab, SuperGrab, SuperKind};
        use smithay::input::pointer::{Focus, GrabStartData};
        let id = win_id(w);
        let pointer = self.pointer.clone();
        // (let go, closed or out of fullscreen meanwhile)
        if !pointer.is_grabbed() || !w.alive() || !self.wm.win(id).is_some_and(|x| x.fullscreen) {
            return;
        }
        let at = pointer.current_location();
        let Some((s, k, _)) = self.wm.find(id) else { return };
        let name = self.wm.screens[s].name.clone();
        let Some((area, full)) = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)) else { return };
        let was = SpaceElement::geometry(w).size;
        let loc = self.space.element_location(w).unwrap_or(full.loc);
        let frac = (((at.x - loc.x as f64) / was.w.max(1) as f64).clamp(0.0, 1.0), ((at.y - loc.y as f64) / was.h.max(1) as f64).clamp(0.0, 1.0));
        let mode = self.wm.mode_at(s, k);
        let ws = &mut self.wm.screens[s].wss[k];
        let (cam, z) = if mode == Mode::Drift { (ws.shown_cam(), ws.shown_zoom()) } else { ((0.0, 0.0).into(), 1.0) };
        let Some(x) = ws.get_mut(id) else { return };
        let free = mode == Mode::Drift || x.floating;
        x.fullscreen = false;
        x.want_size = true;
        let before = x.desk_snapped.take().map(|d| d.0).or(x.maxed.take());
        let mut corner = at;
        let mut to = was;
        if free {
            // (the size it had; none, or the screen's own (a game that began fullscreen): part of it)
            let had = before.or(if mode == Mode::Drift { x.canvas.map(|c| c.size) } else { x.float_rect.map(|r| r.size) }).unwrap_or(x.natural);
            to = if had.w < 1 || had.h < 1 || (had.w >= area.size.w * 19 / 20 && had.h >= area.size.h * 19 / 20) {
                (area.size.w * 3 / 5, area.size.h * 3 / 5).into()
            } else {
                (had.w.min(area.size.w), had.h.min(area.size.h)).into()
            };
            corner = Point::from((at.x - frac.0 * to.w as f64 * z, at.y - frac.1 * to.h as f64 * z));
            let c = corner.to_i32_round::<i32>() - area.loc;
            if mode == Mode::Drift {
                x.canvas = Some(Rectangle::new((c.to_f64().downscale(z) + cam).to_i32_round(), to));
            } else {
                x.float_rect = Some(Rectangle::new(c, to));
            }
        } else {
            // (before the layout's turn: it leaves the one carried where it is)
            self.wm.dragging = Some((id, (0.0, 0.0).into()));
        }
        self.wm.anims.remove(&id);
        self.wm.sizing.remove(&id);
        self.relayout();
        self.wm.anims.remove(&id);
        let mut small = 1.0;
        if !free {
            to = self.wm.places.get(&name).and_then(|v| v.iter().find(|p| p.id == id)).map_or_else(|| (area.size.w * 3 / 5, area.size.h * 3 / 5).into(), |p| p.rect.size);
            small = 0.96_f64.min(0.6 * full.size.w as f64 / to.w.max(1) as f64).min(0.6 * full.size.h as f64 / to.h.max(1) as f64);
            let off = Point::from((-frac.0 * to.w as f64, -frac.1 * to.h as f64));
            self.wm.dragging = Some((id, off));
            corner = at + off;
        }
        self.wm.pulled = Some(Pull { id, frac, from: was.to_f64(), to, k: small, start: Instant::now() });
        self.space.map_element(w.clone(), corner.to_i32_round(), true);
        self.restack();
        w.set_held(true);
        tracing::info!("fullscreen {id} pulled out by a drag: {}x{} to {}x{}", was.w, was.h, to.w, to.h);
        let serial = SERIAL_COUNTER.next_serial();
        let start_data = GrabStartData { focus: None, button, location: at };
        if free {
            let grab = PointerMoveSurfaceGrab { start_data, window: w.clone(), initial_window_location: corner.to_i32_round() };
            pointer.set_grab(self, grab, serial, Focus::Clear);
        } else {
            let grab = SuperGrab { start_data, window: Some(w.clone()), kind: SuperKind::Swap };
            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    /// a window resized by the pointer from these edges (Desktop mode: held by its edge)
    pub fn start_resize(&mut self, window: WindowElement, edges: crate::shell::ResizeEdge, button: u32, serial: smithay::utils::Serial, at: Point<f64, Logical>) -> bool {
        use crate::shell::{PointerResizeSurfaceGrab, ResizeData, ResizeState, SurfaceData};
        use smithay::input::pointer::{Focus, GrabStartData};
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() {
            return false;
        }
        let geo = window.geometry();
        let Some(initial_window_location) = self.space.element_location(&window) else { return false };
        let initial_window_size = geo.size;
        // (an X11 one too: the grab's end looks for it on its surface)
        let Some(surface) = window.wl_surface().map(|s| s.into_owned()) else { return false };
        with_states(&surface, |states| {
            let d = states.data_map.get_or_insert(|| std::cell::RefCell::new(SurfaceData::default()));
            d.borrow_mut().resize_state = ResizeState::Resizing(ResizeData { edges, initial_window_location, initial_window_size });
        });
        let start_data = GrabStartData { focus: None, button, location: at };
        let grab = PointerResizeSurfaceGrab { start_data, window, edges, initial_window_location, initial_window_size, last_window_size: initial_window_size };
        pointer.set_grab(self, grab, serial, Focus::Clear);
        true
    }

    /// a tile's share grown (or shrunk) by d, by hand
    pub fn wm_grow(&mut self, w: &WindowElement, d: f64) {
        let id = win_id(w);
        let Some((s, k, _)) = self.wm.find(id) else { return };
        let mode = self.wm.mode_at(s, k);
        layout::resize(&mut self.wm.screens[s].wss[k], mode, id, d);
        self.relayout();
    }

    /// a tile dropped on another of its workspace: the two change places
    /// the tile dragged in Tiling: it follows the pointer, in front of the rest
    pub fn wm_drag_follow(&mut self, w: &WindowElement, at: Point<f64, Logical>) {
        let id = win_id(w);
        let Some((_, off)) = self.wm.dragging.filter(|(d, _)| *d == id) else { return };
        self.wm.anims.remove(&id);
        if self.wm_put_away(w) && self.space.element_location(w).is_none() { return; }
        self.space.map_element(w.clone(), (at + off).to_i32_round(), true);
    }

    /// closed, or minimised: not one to be put on the screen by a drag that still holds it
    pub fn wm_put_away(&self, w: &WindowElement) -> bool {
        self.wm.win(win_id(w)).is_none_or(|x| x.minimized)
    }

    /// whether a window is a tile: in the layout, not floating (Super+R), fullscreen or on the Canvas
    pub fn wm_is_tile(&self, w: &WindowElement) -> bool {
        self.wm.mode_of(win_id(w)) != Mode::Drift && self.wm.win(win_id(w)).is_some_and(|x| !x.floating && !x.fullscreen)
    }

    /// a tile picked up (Super+drag, or its title bar dragged): it follows the pointer in front of
    /// the rest and, let go, drops back into the layout: in the place of the tile it's over, else
    /// its own. It never comes loose: floating is Super+R's
    pub fn wm_tile_drag(&mut self, window: &WindowElement, button: u32, at: Point<f64, Logical>, serial: smithay::utils::Serial) {
        use crate::shell::{SuperGrab, SuperKind};
        use smithay::input::pointer::{Focus, GrabStartData};
        let id = win_id(window);
        let now = self.space.element_location(window).unwrap_or_default().to_f64();
        self.wm.dragging = Some((id, now - at));
        self.restack();
        let start_data = GrabStartData { focus: None, button, location: at };
        let grab = SuperGrab { start_data, window: Some(window.clone()), kind: SuperKind::Swap };
        let pointer = self.pointer.clone();
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    pub fn wm_swap_at(&mut self, w: &WindowElement, at: Point<f64, Logical>) {
        let id = win_id(w);
        // (let go: back into the strip, gliding from where it was dropped (to the other's place,
        // when over another tile)
        self.wm.dragging = None;
        // (pulled out of fullscreen, drawn smaller while held: it grows into its place from what
        // was shown, where it was shown)
        if let Some(p) = self.wm.pulled.take_if(|p| p.id == id) {
            let size = SpaceElement::geometry(w).size;
            if let (Some(loc), true) = (self.space.element_location(w), self.wm.anim_ms > 0 && !size.is_empty()) {
                let (r, anchor) = p.drawn(size, self.wm.eased(p.start));
                self.space.map_element(w.clone(), (loc.to_f64() + anchor.upscale(1.0 - r)).to_i32_round(), true);
                self.wm.sizing.insert(id, SizeAnim { from: size.to_f64().upscale(r), to: size, start: Instant::now(), ahead: false, whole: true, v0: 0.0, drawn: None });
            }
        }
        // (the tile under the pointer: not the dragged one, which is in front there; and one of
        // the screen the pointer is on, shown there: a tile of the next screen reaching past its
        // edge (the strip's) isn't under it, though its box is (#272))
        let to_screen = self.space.output_under(at).next().map(|o| o.name());
        let other = self
            .space
            .elements()
            .rev()
            .filter(|e| win_id(e) != id)
            .filter(|e| {
                self.wm.find(win_id(e)).is_some_and(|(s2, k2, _)| Some(&self.wm.screens[s2].name) == to_screen.as_ref() && self.wm.screens[s2].active == k2)
            })
            .find(|e| self.space.element_bbox(e).is_some_and(|b| b.to_f64().contains(at)))
            .map(win_id);
        let Some(other) = other else {
            // (let go over another screen: the window goes to that screen's workspace, as on niri)
            let to = self.space.output_under(at).next().map(|o| o.name());
            if let (Some(to), Some((s, k, i))) = (to, self.wm.find(id)) {
                if let Some(t) = self.wm.screens.iter().position(|x| x.name == to).filter(|t| *t != s) {
                    let mut win = self.wm.screens[s].wss[k].wins.remove(i);
                    win.canvas = None;
                    win.float_rect = None;
                    let rest = self.wm.used_last(s, k);
                    self.wm.screens[s].wss[k].focus = rest;
                    let ta = self.wm.screens[t].active;
                    self.wm.screens[t].wss[ta].focus = Some(id);
                    self.wm.screens[t].wss[ta].wins.push(win);
                    self.fullscreen_gives_way(id);
                    self.relayout();
                    self.wm_focus(Some(id));
                    return;
                }
            }
            self.relayout();
            return;
        };
        let (Some((s, k, _)), Some((s2, k2, _))) = (self.wm.find(id), self.wm.find(other)) else {
            self.relayout();
            return;
        };
        if (s, k) != (s2, k2) {
            // (let go over a window of another screen: the dragged one goes there, beside it (split
            // from it, or after it in the strip). It went back where it came from, and a window
            // could only be dragged to a screen with nothing on it (#271))
            let Some(i) = self.wm.screens[s].wss[k].wins.iter().position(|w| w.id == id) else {
                self.relayout();
                return;
            };
            let mut win = self.wm.screens[s].wss[k].wins.remove(i);
            win.canvas = None;
            win.float_rect = None;
            let rest = self.wm.used_last(s, k);
            self.wm.screens[s].wss[k].focus = rest;
            let ws = &mut self.wm.screens[s2].wss[k2];
            let at_other = ws.wins.iter().position(|w| w.id == other).map_or(ws.wins.len(), |j| j + 1);
            ws.wins.insert(at_other, win);
            if ws.get(other).is_some_and(|x| !x.floating) {
                ws.split_at = Some((other, false));
            }
            ws.focus = Some(id);
            // (a fullscreen window there gives way: it was dropped behind it, with the keys)
            self.fullscreen_gives_way(id);
            self.relayout();
            self.wm_focus(Some(id));
            return;
        }
        // (dropped on a floating one: back to its own place)
        let ws = &mut self.wm.screens[s].wss[k];
        // (a maximised tile in Tiling: it fills the screen again, so its place stays. In the strip
        // it is a column of it, and changes places)
        let big = ws.get(id).is_some_and(|x| x.maxed.is_some());
        if ws.get(other).is_some_and(|x| !x.floating && !x.minimized) && !(big && self.wm.mode_at(s, k) == Mode::Hypr) {
            self.wm.screens[s].wss[k].swap_tiles(id, other);
        }
        self.relayout();
    }

    /// whether a window may be dragged by hand now (Tiling's are in the strip; Hyprland's tiled
    /// ones come loose and float)
    pub fn wm_can_move(&self, w: &WindowElement) -> bool {
        self.wm.mode_of(win_id(w)) != Mode::Tiling
    }

    /// a window resized by hand: its new size kept
    pub fn wm_resized(&mut self, w: &WindowElement, size: Size<i32, Logical>) {
        let id = win_id(w);
        // (resized by hand: its size is the one it has now)
        if let Some(x) = self.wm.win_mut(id) {
            x.desk_snapped = None;
        }
        if self.wm.win(id).is_some_and(|x| x.floating && x.maxed.is_none()) {
            self.desk_resized(w, size);
        }
        let mode = self.wm.mode_of(id);
        // (Canvas: placed before its size was known, and now on top of another: moved to a
        // free place beside, as a new one would be)
        if mode == Mode::Drift && !size.is_empty() {
            if let Some((s, k, _)) = self.wm.find(id) {
                let ws = &mut self.wm.screens[s].wss[k];
                let others: Vec<Rectangle<i32, Logical>> = ws.wins.iter().filter(|x| x.id != id && !x.minimized).filter_map(|x| x.canvas).collect();
                let z = ws.target_zoom();
                let cam = ws.cam;
                let name = self.wm.screens[s].name.clone();
                let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
                // (a dialog says whose it is after it was first placed: known by now)
                let owner = self.wm.windows.iter().find(|(p, x)| **p != id && child_of(w, x)).map(|(p, _)| *p);
                let ws = &mut self.wm.screens[s].wss[k];
                let owner_at = owner.and_then(|p| ws.wins.iter().find(|x| x.id == p && !x.minimized)).and_then(|x| x.canvas);
                if let (Some(x), Some(area)) = (ws.wins.iter_mut().find(|x| x.id == id), area) {
                    if x.guessed {
                        x.guessed = false;
                        x.over = owner.or(x.over);
                        if let Some(c) = x.canvas {
                            // (its middle kept where it was put)
                            let mid = c.loc + Point::from((c.size.w / 2, c.size.h / 2));
                            let want = Rectangle::new(mid - Point::from((size.w / 2, size.h / 2)), size);
                            let view = Rectangle::<f64, Logical>::new(want.to_f64().loc + Point::from((want.size.w as f64 / 2.0, want.size.h as f64 / 2.0)) - Point::from((area.size.w as f64 / (2.0 * z), area.size.h as f64 / (2.0 * z))), (area.size.w as f64 / z, area.size.h as f64 / z).into());
                            // (a dialog: over the middle of the window it belongs to. Beside it, as any
                            // new window, the view glided over to it and left its window half out of sight)
                            let r = match owner_at {
                                Some(o) => Rectangle::new((o.loc.x + o.size.w / 2 - size.w / 2, o.loc.y + o.size.h / 2 - size.h / 2).into(), size),
                                None => layout::free_spot(&others, size, view, None),
                            };
                            x.canvas = Some(r);
                            // (the view after it, when that took it out of sight)
                            let v = Rectangle::<f64, Logical>::new(cam, (area.size.w as f64 / z, area.size.h as f64 / z).into());
                            let rf = r.to_f64();
                            let within = |at: Point<f64, Logical>| rf.loc.x >= at.x && rf.loc.y >= at.y && rf.loc.x + rf.size.w <= at.x + v.size.w && rf.loc.y + rf.size.h <= at.y + v.size.h;
                            let inside = within(v.loc);
                            if owner_at.is_some() && within(ws.shown_cam()) {
                                // (the view had set off for the place first guessed: it stays where it is)
                                ws.cam = ws.shown_cam();
                            } else if !inside && ws.focus.is_none_or(|f| f == id) {
                                // (only after the one with the keys: a slow app that said its size late
                                // took the view away from the window opened since)
                                ws.view = Some(ws.shown_cam());
                                ws.cam = Point::from((rf.loc.x + rf.size.w / 2.0 - v.size.w / 2.0, rf.loc.y + rf.size.h / 2.0 - v.size.h / 2.0));
                            }
                            self.relayout();
                        }
                    }
                }
            }
        }
        if let Some(x) = self.wm.win_mut(id) {
            x.natural = size;
            match mode {
                Mode::Drift => {
                    if let Some(c) = &mut x.canvas {
                        c.size = size;
                    }
                }
                Mode::Hypr | Mode::Tiling => {
                    if let Some(c) = &mut x.float_rect {
                        c.size = size;
                    }
                }
            }
        }
    }

    /// a mouse button with a shortcut on it (#85): done. false: none on it, or "none": the app's click
    pub fn wm_button_key(&mut self, m: &smithay::input::keyboard::ModifiersState, code: u32) -> bool {
        let on = |c: Option<Combo>| self.wm.binds.iter().find(|b| Some(b.0) == c).map(|b| b.1.clone());
        let Some(act) = on(Combo::button(m, code)).or_else(|| Combo::button_else(m, code).and_then(|c| on(Some(c)))) else { return false };
        if act.trim() == "none" {
            return false;
        }
        if let Err(e) = self.wm_action(&act) {
            tracing::warn!("{act}: {e}");
        }
        true
    }

    /// the wheel turned with keys held that have a shortcut: done once a notch. Some(false): "none"
    /// there, nothing of Bedrock's own either; None: no shortcut on it
    pub fn wm_wheel_key(&mut self, m: &smithay::input::keyboard::ModifiersState, dx: f64, dy: f64) -> Option<bool> {
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        let side = dx.abs() > dy.abs();
        let d = if side { dx } else { dy };
        let combo = Combo::wheel(m, match (side, d > 0.0) { (false, false) => 0, (false, true) => 1, (true, false) => 2, (true, true) => 3 });
        let act = self.wm.binds.iter().find(|(c, _)| *c == combo)?.1.clone();
        if act.trim() == "none" {
            return Some(false);
        }
        // (the screen's zoom follows the wheel itself, a touchpad's smallest turn too, not step by step)
        if let Some(what @ ("in" | "out")) = crate::zoom::asked(&act) {
            self.screen_zoom(what, d.abs() / 15.0);
            return Some(true);
        }
        let over = self.screen_under_pointer();
        for _ in 0..wheel_steps(&mut self.wm.wheel_key, (combo, over), d.abs()) {
            if let Err(e) = self.wm_action(&act) {
                tracing::warn!("{act}: {e}");
            }
        }
        Some(true)
    }

    /// Super and the wheel in Tiling and Hypr, as on niri: up and down go to the workspace above
    /// or below (on the pointer's screen), sideways (or with Shift) to the window beside. A notch a
    /// step; a touchpad's smooth turning gathered into steps. true: taken
    pub fn wm_wheel(&mut self, dx: f64, dy: f64) -> bool {
        if self.wm.mode_on(self.screen_under_pointer()) == Mode::Drift {
            return false;
        }
        // (a pause starts the count again: half a turn long ago isn't half a step; so does
        // another screen: part of a turn over one isn't the next one's (#274))
        let s = self.screen_under_pointer();
        if self.wm.wheel.2.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) || self.wm.wheel_on != s {
            self.wm.wheel.0 = 0.0;
            self.wm.wheel.1 = 0.0;
        }
        self.wm.wheel_on = s;
        self.wm.wheel.2 = Some(Instant::now());
        self.wm.wheel.0 += dx;
        self.wm.wheel.1 += dy;
        const STEP: f64 = 15.0;
        // (every whole step taken, the rest kept: two notches at once are two steps, as two
        // one after the other (#273))
        if self.wm.wheel.1.abs() >= STEP {
            let down = self.wm.wheel.1 > 0.0;
            let steps = (self.wm.wheel.1.abs() / STEP).floor();
            self.wm.wheel.1 -= self.wm.wheel.1.signum() * steps * STEP;
            self.wm.wheel.0 = 0.0;
            if let Some(sc) = self.wm.screens.get(s) {
                let now = sc.active;
                let n = steps as usize;
                let to = if down { (now + n).min(layout::WORKSPACES - 1) } else { now.saturating_sub(n) };
                if to != now {
                    self.switch_workspace(s, to);
                }
            }
        } else if self.wm.wheel.0.abs() >= STEP {
            let right = self.wm.wheel.0 > 0.0;
            let steps = (self.wm.wheel.0.abs() / STEP).floor().min(10.0);
            self.wm.wheel.0 -= self.wm.wheel.0.signum() * steps * STEP;
            for _ in 0..steps as usize {
                let _ = self.wm_action(if right { "focus right" } else { "focus left" });
            }
        }
        true
    }

    /// Super and the wheel in Drift: the view moves over the canvas
    pub fn wm_scroll_pan(&mut self, dx: f64, dy: f64) -> bool {
        if self.pan_mode() != Mode::Drift {
            return false;
        }
        // (the canvas under the pointer, as the wheel's zoom and a drag take (#878))
        let (s, k) = self.pan_target();
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            // (the view glides after the wheel: cam_tick; turned on, it keeps its speed)
            ws.view = Some(ws.shown_cam());
            ws.cam += Point::from((dx, dy)); ws.cam = Point::from((ws.cam.x.clamp(-layout::CANVAS_FAR, layout::CANVAS_FAR), ws.cam.y.clamp(-layout::CANVAS_FAR, layout::CANVAS_FAR)));
            // (zooming meanwhile: the point it zooms about goes along, or all of it showed at once
            // at the zoom's end (#879))
            if let Some((sp, cp)) = ws.zoom_anchor {
                ws.zoom_anchor = Some((sp, cp + Point::from((dx, dy))));
            }
        }
        true
    }

    /// Super and the left button on empty canvas: the canvas follows the pointer, as if held
    pub fn wm_drag_pan(&mut self, dx: f64, dy: f64) {
        if self.pan_mode() != Mode::Drift {
            return;
        }
        let (s, k) = self.pan_target();
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            // (from where the view is drawn now, at the zoom drawn now: a glide or a zoom on its
            // way stops there. The move was put on where it was going, and it jumped (#275))
            let z = ws.shown_zoom();
            ws.cam = ws.shown_cam();
            ws.zoom = z;
            ws.cam -= Point::from((dx / z, dy / z));
            ws.view = None;
            ws.view_v = Point::from((0.0, 0.0));
            ws.fling = None;
            ws.zoom_view = None;
            ws.zoom_anchor = None;
            // (and no speed left from it for the next zoom (#276))
            ws.zoom_v = 0.0;
        }
        // (the last moments of it kept: how fast it was going when let go)
        let now = Instant::now();
        self.wm.pan_track.push_back((now, Point::from((dx, dy))));
        while self.wm.pan_track.front().is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_millis(80)) {
            self.wm.pan_track.pop_front();
        }
        self.cam_relayout();
    }

    /// a pan let go: the canvas coasts on at the speed it had (none when it was held still)
    pub fn wm_pan_release(&mut self) {
        let now = Instant::now();
        let track: Vec<(Instant, Point<f64, Logical>)> = self.wm.pan_track.drain(..).collect();
        let fresh: Vec<_> = track.iter().filter(|(t, _)| now.duration_since(*t) <= Duration::from_millis(80)).collect();
        let (s, k) = self.pan_target();
        self.wm.pan_ws = None;
        if self.wm.mode_at(s, k) != Mode::Drift || self.wm.anim_ms == 0 || fresh.len() < 2 {
            return;
        }
        let span = now.duration_since(fresh[0].0).as_secs_f64().max(0.008);
        let total = fresh.iter().skip(1).fold(Point::<f64, Logical>::from((0.0, 0.0)), |a, (_, d)| a + *d);
        let v = total.downscale(span);
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            let z = ws.shown_zoom();
            // (the canvas went the other way to the pointer)
            ws.fling = Some(Point::from((-v.x / z, -v.y / z)));
        }
    }

    /// the layout of the workspace a pan would move
    fn pan_mode(&self) -> Mode {
        let (s, k) = self.pan_target();
        self.wm.mode_at(s, k)
    }

    /// the canvas a pan moves: the one held (a Super-drag), else the one under the pointer
    fn pan_target(&self) -> (usize, usize) {
        if let Some((n, k)) = &self.wm.pan_ws {
            if let Some(s) = self.wm.screens.iter().position(|x| &x.name == n) {
                return (s, (*k).min(layout::WORKSPACES - 1));
            }
        }
        let s = self.screen_under_pointer().min(self.wm.screens.len().saturating_sub(1));
        (s, self.wm.screens.get(s).map_or(0, |x| x.active))
    }

    /// a two-finger pan on a touchpad (Canvas): the canvas follows the fingers, coasting when
    /// they're lifted
    pub fn wm_finger_pan(&mut self, dx: f64, dy: f64, lifted: bool) -> bool {
        if self.pan_mode() != Mode::Drift {
            return false;
        }
        if lifted {
            self.wm_pan_release();
        } else if dx != 0.0 || dy != 0.0 {
            self.wm_drag_pan(-dx, -dy);
        }
        true
    }

    /// the mouse wheel zooms the canvas about the pointer (Canvas, as DriftWM's: Super and the
    /// wheel anywhere, or the wheel on empty canvas); 10 % a notch, out to a tenth, in to 1
    pub fn wm_scroll_zoom(&mut self, v: f64) -> bool {
        let p = self.pointer.current_location();
        self.wm_zoom_at(p, v)
    }

    /// the canvas zoomed a step (v: as the wheel gives it, 15 a notch, down = out) about a point
    pub fn wm_zoom_at(&mut self, p: Point<f64, Logical>, v: f64) -> bool {
        if self.wm.mode_on(self.wm.screens.iter().position(|x| self.space.output_under(p).next().is_some_and(|o| o.name() == x.name)).unwrap_or(self.wm.screen)) != Mode::Drift || v == 0.0 {
            return false;
        }
        let Some(o) = self.space.output_under(p).next().cloned() else { return true };
        let Some((area, _)) = areas(&self.space, &o) else { return true };
        let Some(s) = self.wm.screens.iter().position(|x| x.name == o.name()) else { return true };
        let ws = self.wm.screens[s].ws_mut();
        let z_now = ws.shown_zoom();
        let cam_now = ws.shown_cam();
        let target = (ws.target_zoom() * 1.1f64.powf(-v / 15.0)).clamp(0.1, 1.0);
        if (target - ws.target_zoom()).abs() < 1e-6 {
            return true;
        }
        let sp = p - area.loc.to_f64();
        let cp = match ws.zoom_anchor {
            // (still zooming about the same place: the same canvas point)
            Some((osp, ocp)) if (osp.x - sp.x).abs() < 2.0 && (osp.y - sp.y).abs() < 2.0 => ocp,
            _ => cam_now + sp.downscale(z_now),
        };
        ws.fling = None;
        ws.zoom_anchor = Some((sp, cp));
        ws.zoom_view = Some(z_now);
        ws.zoom = target;
        ws.cam = cp - sp.downscale(target);
        if self.wm.anim_ms == 0 {
            ws.zoom_view = None;
            ws.zoom_anchor = None;
            ws.view = None;
            self.cam_relayout();
        }
        true
    }

    /// the pointer's screen magnified round it, closer or further by so many notches (zoom.rs)
    fn screen_zoom(&mut self, what: &str, notches: f64) {
        let Some(o) = self.space.output_under(self.pointer.current_location()).next().map(|o| o.name()) else { return };
        crate::zoom::step(&o, what, notches, self.wm.anim_ms > 0);
        crate::redraw::dirty();
    }

    /// zoom steps by a key (Canvas): about the middle of the screen; "reset" back to 1
    fn zoom_key(&mut self, arg: &str) -> Result<(), String> {
        if self.wm.mode_here() != Mode::Drift {
            return Ok(());
        }
        let (s, _) = self.focused_screen_ws();
        let name = self.wm.screens.get(s).map(|x| x.name.clone()).unwrap_or_default();
        let Some(o) = self.outputs().into_iter().find(|o| o.name() == name) else { return Ok(()) };
        let Some((area, _)) = areas(&self.space, &o) else { return Ok(()) };
        let mid = area.loc.to_f64() + area.size.to_f64().downscale(2.0).to_point();
        let v = match arg {
            "in" => -15.0,
            "out" => 15.0,
            _ => {
                let z = self.wm.screens[s].ws().target_zoom();
                15.0 * z.ln() / 1.1f64.ln()
            }
        };
        self.wm_zoom_at(mid, v);
        Ok(())
    }

    /// which window is under a point: Smithay's answer, or on a zoomed canvas the one drawn there
    /// (its box shrunk about its corner). Its location as Smithay's element_under gives it
    pub fn window_under(&self, pos: Point<f64, Logical>) -> Option<(WindowElement, Point<i32, Logical>)> {
        // (only the windows of the screen the pointer is on: one of the next screen's sticking
        // out past its edge isn't drawn here, and must not take the pointer or the focus (a
        // fullscreen game lost its keys as the pointer neared the edge, 12-11))
        let here = self.space.output_under(pos).next().map(|o| o.name());
        // (nor the windows of a workspace left, still sliding or fading away: a click on one gave
        // it the keys, and its workspace came back (#646))
        // (nor the little picture an X11 app drags along under the pointer)
        #[cfg(feature = "xwayland")]
        let drags = self.xout_on.is_some();
        #[cfg(not(feature = "xwayland"))]
        let drags = false;
        let carried = |e: &WindowElement| drags && e.0.x11_surface().is_some_and(|x| x.is_override_redirect());
        let mine = |e: &WindowElement| !carried(e) && (here.is_none() || e.home().is_none_or(|h| Some(h) == here)) && !self.wm.leaving.contains(&win_id(e));
        if self.canvas_zoom_at(pos).is_some() {
            for e in self.space.elements().filter(|e| mine(e)).collect::<Vec<_>>().into_iter().rev() {
                let Some(at) = self.space.element_location(e) else { continue };
                // (each at the zoom it's drawn at: a maximised one is whole)
                let z = self.window_zoom(e);
                let geo = SpaceElement::geometry(e);
                let local = (pos - at.to_f64()).downscale(z) + geo.loc.to_f64();
                if e.is_in_input_region(&local) {
                    return Some((e.clone(), at - geo.loc));
                }
            }
            return None;
        }
        // (as Smithay's element_under, front to back, the other screens' left out)
        for e in self.space.elements().filter(|e| mine(e)).collect::<Vec<_>>().into_iter().rev() {
            let Some(at) = self.space.element_location(e) else { continue };
            let geo = SpaceElement::geometry(e);
            let render_at = at - geo.loc;
            if e.is_in_input_region(&(pos - render_at.to_f64())) {
                return Some((e.clone(), render_at));
            }
        }
        None
    }

    /// a window's commit on the Canvas: the size it has now kept as its canvas size (placed again
    /// if it was placed at a guessed one)
    pub fn wm_size_seen(&mut self, surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) {
        if self.wm.desk.on {
            if let Some(w) = self.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned() {
                self.desk_size_seen(&w);
            }
            return;
        }
        let Some(w) = self.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned() else { return };
        if self.wm.mode_of(win_id(&w)) != Mode::Drift {
            return;
        }
        let size = w.geometry().size;
        if size.is_empty() {
            return;
        }
        let id = win_id(&w);
        let stale = self.wm.win(id).is_some_and(|x| !x.fullscreen && x.maxed.is_none() && !x.minimized && !x.want_size && (x.guessed || x.canvas.is_some_and(|c| c.size != size)));
        if stale {
            self.wm_resized(&w, size);
        }
    }

    /// the screen beside screen s that way (by where they are), or the next one round
    fn screen_toward(&self, s: usize, dir: &str) -> Option<usize> {
        let geo = |i: usize| {
            let n = &self.wm.screens.get(i)?.name;
            let o = self.space.outputs().find(|o| o.name() == *n)?;
            self.space.output_geometry(o)
        };
        let n = self.wm.screens.len();
        if n == 0 {
            return None;
        }
        if dir == "next" || dir == "prev" || dir == "previous" {
            let k = if dir == "next" { 1 } else { n - 1 };
            return Some((s + k) % n);
        }
        let (dx, dy) = match dir {
            "left" => (-1.0, 0.0),
            "right" => (1.0, 0.0),
            "up" => (0.0, -1.0),
            "down" => (0.0, 1.0),
            _ => return None,
        };
        let Some(me) = geo(s) else { return Some(s) };
        let mid = |g: Rectangle<i32, Logical>| (g.loc.x as f64 + g.size.w as f64 / 2.0, g.loc.y as f64 + g.size.h as f64 / 2.0);
        let (mx, my) = mid(me);
        let best = (0..n)
            .filter(|i| *i != s)
            .filter_map(|i| geo(i).map(|g| (i, mid(g))))
            .filter(|(_, (x, y))| (x - mx) * dx + (y - my) * dy > 0.0)
            .min_by(|a, b| {
                let d = |(x, y): (f64, f64)| (x - mx).powi(2) + (y - my).powi(2);
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|x| x.0);
        Some(best.unwrap_or(s))
    }

    /// the pointer to the middle of a screen (focus or a window moved there by key)
    fn pointer_to_screen(&mut self, t: usize) {
        let Some(name) = self.wm.screens.get(t).map(|x| x.name.clone()) else { return };
        let Some(g) = self.space.outputs().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(o)) else { return };
        let pos = g.loc.to_f64() + g.size.to_f64().downscale(2.0).to_point();
        let under = self.surface_under(pos);
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        let time = self.clock.now().as_millis();
        pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: pos, serial, time });
        pointer.frame(self);
        self.wm.pointer_on = Some(name);
    }

    /// a window over to screen t's workspace in view: dropped there (`at`: its box's corner on
    /// the desktop, kept), or by key (placed as a new one would be there)
    pub fn move_to_screen(&mut self, id: u64, t: usize, at: Option<Point<i32, Logical>>) {
        let Some((s, k, i)) = self.wm.find(id) else { return };
        if t >= self.wm.screens.len() || t == s {
            self.relayout();
            return;
        }
        let canvas = self.wm.mode_at(s, k) == Mode::Drift;
        let mut win = self.wm.screens[s].wss[k].wins.remove(i);
        let full = win.fullscreen;
        let rest = self.wm.used_last(s, k);
        if self.wm.screens[s].wss[k].focus == Some(id) {
            self.wm.screens[s].wss[k].focus = rest;
        }
        let name = self.wm.screens[t].name.clone();
        let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
        let ta = self.wm.screens[t].active;
        let into = self.wm.mode_at(t, ta);
        let ws = &mut self.wm.screens[t].wss[ta];
        let size = self.wm.pulled.filter(|p| p.id == id).map(|p| p.to).or_else(|| self.wm.windows.get(&id).map(|w| w.geometry().size)).unwrap_or_default();
        win.canvas = None;
        win.guessed = false;
        match (at, area) {
            (Some(at), Some(area)) => {
                let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
                win.canvas = Some(Rectangle::new(
                    (((at.x - area.loc.x) as f64 / z + cam.x) as i32, ((at.y - area.loc.y) as f64 / z + cam.y) as i32).into(),
                    if size.is_empty() { win.natural } else { size },
                ));
                // (dragged in Tiling mode, a tile comes loose and floats, as on its own screen)
                // (and one from a Canvas, which is no tile yet)
                if win.floating || into == Mode::Hypr || canvas && into != Mode::Drift {
                    win.floating = true;
                    win.float_rect = Some(Rectangle::new(at - area.loc, if size.is_empty() { win.natural } else { size }));
                }
            }
            _ => {
                // (by key: Canvas puts it in the view's middle or beside; floating: in the middle,
                // no longer snapped: its next drag kept the size from before the snap (#697))
                if win.floating {
                    win.float_rect = None;
                }
                win.desk_snapped = None;
            }
        }
        // (fullscreen: its size is the old screen's, not its own: kept for when it's back)
        if !size.is_empty() && !full {
            win.natural = size;
        }
        ws.focus = Some(id);
        ws.split_at = None;
        ws.wins.push(win);
        self.wm.screen = t;
        self.relayout();
        // (fullscreen: no glide from the other screen (a screen-sized window sliding in from the
        // edge, its old picture stretched to the new screen while the app caught up: the lag and
        // the bad animation). Straight to its place, unseen till it has drawn at the new size,
        // then in as a window opening)
        if full && self.wm.anim_ms > 0 && self.wm.dragging.is_none_or(|(d, _)| d != id) {
            if let Some(w) = self.wm.windows.get(&id).cloned() {
                if let Some(a) = self.wm.anims.remove(&id) {
                    self.space.map_element(w, a.to, false);
                }
                self.wm.sizing.remove(&id);
                self.wm.opening.remove(&id);
                self.wm.arriving.insert(id, (size, Instant::now()));
            }
        }
        // (another is fullscreen there: it makes way, as for a window that opens. The one moved had
        // the keys behind it, unseen)
        if !full {
            self.fullscreen_gives_way(id);
        }
        self.wm_focus(Some(id));
    }

    /// one Alt+Tab step: the next window (most recent first) focused at once, brought into view
    fn cycle_step(&mut self, d: i32) {
        if self.wm.cycle.is_none() {
            let mut list: Vec<u64> = Vec::new();
            let had = self.wm.focused.filter(|f| self.wm.find(*f).is_some());
            if let Some(f) = had {
                list.push(f);
            }
            for id in self.wm.stack.iter().rev() {
                if !list.contains(id) && self.wm.win(*id).is_some_and(|x| !x.minimized) {
                    list.push(*id);
                }
            }
            let mut rest: Vec<u64> = self.wm.windows.keys().copied().filter(|id| !list.contains(id) && self.wm.win(*id).is_some_and(|x| !x.minimized)).collect();
            rest.sort();
            list.extend(rest);
            // (nothing focused (an empty workspace): the first step goes to the most recent one,
            // a lone one too; it needed two, and skipped the first (#237))
            let start = if had.is_some() {
                if list.len() < 2 {
                    return;
                }
                0
            } else {
                if list.is_empty() {
                    return;
                }
                // (backwards: to the last one (#846))
                if d < 0 { 0 } else { list.len() - 1 }
            };
            self.wm.cycle = Some((list, start, self.wm.stack.clone()));
            self.wm.cycle_mods = self.seat.get_keyboard().map(|k| { let m = k.modifier_state(); (m.ctrl, m.alt, m.logo) }).unwrap_or((false, true, false));
        }
        // (the ones closed or minimised since the cycle began: passed over, not stopped on or
        // brought back (#239))
        let Some((mut list, idx, stack)) = self.wm.cycle.take() else { return };
        let next = layout::cycle_next(&mut list, idx, d, |id| self.wm.win(id).is_some_and(|x| !x.minimized) || (self.wm.focused == Some(id) && self.wm.find(id).is_some()));
        let Some(idx) = next else { return };
        let id = list[idx];
        tracing::debug!("alt-tab: {:?} at {} → {}", list, idx, id);
        self.wm.cycle = Some((list, idx, stack));
        self.focus_reveal(id);
        if self.wm.anim_ms > 0 {
            self.wm.pulse.insert(id, Instant::now());
        }
        // (no key held (a mouse button's shortcut, `bedrock msg`): nothing will be let go, so that's
        // the pick. It stayed half done, behind a fullscreen window, till the next key)
        if self.wm.cycle_mods == (false, false, false) {
            self.cycle_end();
        }
    }

    /// Alt let go: the window picked is now the most recent, the rest as they were
    pub fn cycle_end(&mut self) {
        let Some((list, idx, mut stack)) = self.wm.cycle.take() else { return };
        tracing::debug!("alt-tab done: {:?}", list.get(idx));
        if let Some(id) = list.get(idx).copied().filter(|id| self.wm.windows.contains_key(id)) {
            // (the stack as it is now, not as it was when the cycle began: a window opened
            // meanwhile kept its place, a closed one isn't put back (#238))
            let live = self.wm.stack.clone();
            stack.retain(|x| *x != id && live.contains(x));
            for x in live {
                if x != id && !stack.contains(&x) {
                    stack.push(x);
                }
            }
            stack.push(id);
            self.wm.stack = stack;
            // (the one picked in the end, not each one passed on the way: a fullscreen window
            // of its workspace makes way)
            self.fullscreen_gives_way(id);
            self.relayout();
        }
    }

    /// a window asked for (the taskbar, Alt+Tab, an app that opened a file in it): shown as
    /// Alt+Tab's own cycle shows it, a fullscreen one over it making way, its workspace, the Canvas
    /// view panned to it (#23: Monolith's Alt+Tab focused one off the view and left it there)
    /// may an app bring its own window to the front now? Yes when nothing has the keys or its own app
    /// does, or right after a click or Enter; over a fullscreen window only from the shell (in a game
    /// one clicks all the time)
    #[cfg(feature = "xwayland")]
    pub fn wm_may_come_forward(&self, w: &WindowElement) -> bool {
        let Some(has) = self.wm.focused.and_then(|f| self.wm.windows.get(&f)) else { return true };
        if kin_of(w, has) || self.wm.user_launch.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
            return true;
        }
        let full = self.wm.focused.and_then(|f| self.wm.win(f)).is_some_and(|x| x.fullscreen);
        !full && self.wm.last_press.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }

    /// a window asks for you, or has stopped to: said to the bar and the taskbar, till it's gone to
    pub fn wm_attention(&mut self, id: u64, on: bool) {
        self.wm.attention.retain(|x| *x != id);
        if on && self.wm.focused != Some(id) && self.wm.windows.contains_key(&id) {
            self.wm.attention.push(id);
        }
        self.wm.ipc_dirty = true;
        crate::redraw::dirty();
    }

    pub fn window_forward(&mut self, id: u64) {
        self.fullscreen_gives_way(id);
        self.focus_reveal(id);
    }

    /// a window focused and shown: its workspace slid to, the Canvas view gliding over to it
    fn focus_reveal(&mut self, id: u64) {
        let Some((s, k, _)) = self.wm.find(id) else { return };
        if self.wm.screens[s].active != k {
            // (this one straight away: the one used there last had the keys for a moment first, and
            // an X11 app took them back once it got to it)
            self.wm.screens[s].wss[k].focus = Some(id);
            self.switch_workspace(s, k);
        }
        self.wm_focus(Some(id));
        if self.wm.mode_at(s, k) == Mode::Drift && !self.wm.win(id).is_some_and(|x| x.fullscreen) {
            let name = self.wm.screens[s].name.clone();
            let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
            let ws = &mut self.wm.screens[s].wss[k];
            if let (Some(area), Some(r)) = (area, ws.get(id).and_then(|x| x.canvas)) {
                // (a pan still coasting stops: it carried the view on past the window (#881))
                ws.fling = None;
                let z = ws.target_zoom();
                let v = Rectangle::<f64, Logical>::new(ws.cam, (area.size.w as f64 / z, area.size.h as f64 / z).into());
                let rf = r.to_f64();
                let inside = rf.loc.x >= v.loc.x && rf.loc.y >= v.loc.y && rf.loc.x + rf.size.w <= v.loc.x + v.size.w && rf.loc.y + rf.size.h <= v.loc.y + v.size.h;
                if !inside {
                    ws.view = Some(ws.shown_cam());
                    ws.cam = Point::from((rf.loc.x + rf.size.w / 2.0 - v.size.w / 2.0, rf.loc.y + rf.size.h / 2.0 - v.size.h / 2.0));
                }
            }
        }
        self.relayout();
    }

    /// the zoom a window is drawn at (1: not on a zoomed canvas)
    pub fn window_zoom(&self, w: &WindowElement) -> f64 {
        if self.wm.mode_of(win_id(w)) != Mode::Drift {
            return 1.0;
        }
        let id = win_id(w);
        if self.wm.win(id).is_some_and(|x| x.fullscreen || x.maxed.is_some()) {
            return 1.0;
        }
        self.wm.find(id).map_or(1.0, |(s, k, _)| self.wm.screens[s].wss[k].shown_zoom())
    }

    /// the zoom of the canvas under a point (None: not Canvas, or not zoomed)
    pub fn canvas_zoom_at(&self, pos: Point<f64, Logical>) -> Option<f64> {
        let o = self.space.output_under(pos).next()?;
        let s = self.wm.screens.iter().position(|x| x.name == o.name())?;
        if self.wm.mode_on(s) != Mode::Drift {
            return None;
        }
        let z = self.wm.screens[s].ws().shown_zoom();
        ((z - 1.0).abs() > 1e-4).then_some(z)
    }

    /// each frame: Canvas views on their way glide on (a spring, as the windows' glides: quick,
    /// then slowing to rest)
    fn cam_tick(&mut self) {
        let dt = self.wm.cam_at.elapsed().as_secs_f64().min(0.05);
        self.wm.cam_at = Instant::now();
        let mut moved = false;
        let w = 10.0 / (self.wm.anim_ms.max(1) as f64 / 1000.0);
        // (the springs taken in steps short against their own pace: one step of a whole frame
        // overshot and swung wider each frame with short times, 100 ms (#149))
        let steps = (dt * w / 0.1).ceil().clamp(1.0, 200.0) as usize;
        let h = dt / steps as f64;
        let canvas: Vec<Vec<bool>> = self.wm.screens.iter().enumerate().map(|(s, sc)| (0..sc.wss.len()).map(|k| self.wm.mode_at(s, k) == Mode::Drift).collect()).collect();
        for (s, sc) in self.wm.screens.iter_mut().enumerate() {
            for (k, ws) in sc.wss.iter_mut().enumerate() {
                let drift = canvas[s][k];
                let off = self.wm.anim_ms == 0 || !drift;
                // (coasting after a pan: slowing as DriftWM's does, gentle ones sooner)
                if let Some(v) = ws.fling {
                    let speed = (v.x * v.x + v.y * v.y).sqrt();
                    if speed < 15.0 / ws.shown_zoom() || !drift {
                        ws.fling = None;
                    } else {
                        ws.cam += v.upscale(dt);
                        let keep = coast_keep(speed * ws.shown_zoom()).powf(dt * 60.0);
                        ws.fling = Some(v.upscale(keep));
                        ws.view = None;
                        moved = true;
                    }
                }
                // (zooming: the zoom glides, the point under the pointer stays under it)
                if let Some(mut z) = ws.zoom_view {
                    if off {
                        ws.zoom_view = None;
                        ws.zoom_anchor = None;
                        moved = true;
                    } else {
                        for _ in 0..steps {
                            let a = (ws.target_zoom() - z) * w * w - ws.zoom_v * 2.0 * w;
                            ws.zoom_v += a * h;
                            z += ws.zoom_v * h;
                        }
                        if (ws.target_zoom() - z).abs() < 0.0005 && ws.zoom_v.abs() < 0.01 {
                            ws.zoom_view = None;
                            ws.zoom_v = 0.0;
                            z = ws.target_zoom();
                        } else {
                            ws.zoom_view = Some(z.max(0.01));
                        }
                        if let Some((sp, cp)) = ws.zoom_anchor {
                            let c = cp - sp.downscale(z.max(0.01));
                            if ws.zoom_view.is_some() {
                                ws.view = Some(c);
                                ws.view_v = Point::from((0.0, 0.0));
                            } else {
                                ws.view = None;
                                ws.zoom_anchor = None;
                            }
                        }
                        moved = true;
                        continue;
                    }
                }
                let Some(mut x) = ws.view else { continue };
                // (no glide: straight there, the windows placed for it now. They stayed where
                // they were till something else placed them (#52))
                if off {
                    ws.view = None;
                    moved = true;
                    continue;
                }
                for _ in 0..steps {
                    let d = ws.cam - x;
                    let a = d.upscale(w * w) - ws.view_v.upscale(2.0 * w);
                    ws.view_v += a.upscale(h);
                    x += ws.view_v.upscale(h);
                }
                let left = ws.cam - x;
                if left.x.abs() < 0.3 && left.y.abs() < 0.3 && ws.view_v.x.abs() < 5.0 && ws.view_v.y.abs() < 5.0 {
                    ws.view = None;
                    ws.view_v = Point::from((0.0, 0.0));
                } else {
                    ws.view = Some(x);
                }
                moved = true;
            }
        }
        if moved {
            self.cam_relayout();
        }
    }

    /// the windows put where the view has them now, straight there (the view itself glides)
    fn cam_relayout(&mut self) {
        let anim = self.wm.anim_ms;
        self.wm.anim_ms = 0;
        self.relayout();
        self.wm.anim_ms = anim;
    }

    /// an X11 app's own maximise or restore (its button, a double click on its title): Desktop
    /// mode's maximise; elsewhere the layout's size stays and the app is told it isn't. true: one
    /// of the layout's windows
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_max_request(&mut self, x: &smithay::xwayland::X11Surface, max: bool) -> bool {
        let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(x)).map(|(i, _)| *i) else { return false };
        let is = self.wm.win(id).is_some_and(|w| w.maxed.is_some());
        if self.wm.desk.on && is != max {
            let _ = self.max_toggle(id, false);
        } else {
            let want = is && !self.wm.win(id).is_some_and(|w| w.fullscreen);
            if x.is_maximized() != want {
                let _ = x.set_maximized(want);
            }
        }
        true
    }

    /// An X11 window says which screen it wants to fill (Wine for a game, a presentation), before it goes
    /// fullscreen or while it is: `at`, a place on that screen. It filled the one it was on, and Wine,
    /// given another than it asked for, left fullscreen again
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_full_on(&mut self, x: &smithay::xwayland::X11Surface, at: Point<i32, Logical>) {
        let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(x)).map(|(i, _)| *i) else { return };
        let Some(name) = self.space.outputs().find(|o| self.space.output_geometry(o).is_some_and(|g| g.contains(at))).map(|o| o.name()) else { return };
        self.wm.full_on.insert(id, name);
        if self.wm.win(id).is_some_and(|w| w.fullscreen) {
            self.wm_x11_full_go(id);
        }
    }

    /// over to the screen it asked for (wm_x11_full_on), once
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_full_go(&mut self, id: u64) {
        let Some(name) = self.wm.full_on.remove(&id) else { return };
        if let (Some(t), Some((s, _, _))) = (self.wm.screens.iter().position(|x| x.name == name), self.wm.find(id)) {
            if t != s {
                self.move_to_screen(id, t, None);
            }
        }
    }

    /// nobody sees this window: on no screen, or the screens are off or another session is in front (nothing
    /// is drawn then, so nothing told a game or a video that its picture was shown)
    fn unseen(&self, w: &WindowElement) -> bool {
        self.wm.screens_off || BackendData::away(self) || self.space.element_location(w).is_none()
    }

    /// Windows on no screen now (another workspace, minimised) go on, slowly: one that waits for its
    /// picture to be shown before it draws the next (fifo, commit-timing: Vulkan with vsync) waited till
    /// you were back on it, a game's connection or a video's sound with it. Only while there is one
    pub fn hidden_tick(&mut self) {
        use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
        if self.wm.hidden_tick || !self.wm.windows.values().any(|w| self.unseen(w)) {
            return;
        }
        self.wm.hidden_tick = true;
        let _ = self.handle.insert_source(Timer::from_duration(std::time::Duration::from_millis(100)), |_, _, d| {
            let hidden: Vec<WindowElement> = d.wm.windows.values().filter(|w| d.unseen(w)).cloned().collect();
            let mut waits = false;
            for w in &hidden {
                waits |= d.let_go_on(w);
            }
            d.wm.hidden_tick = waits;
            if waits { TimeoutAction::ToDuration(std::time::Duration::from_millis(100)) } else { TimeoutAction::Drop }
        });
    }

    /// One of the layout's that its app keeps round its own window and places itself (sats.rs), but
    /// that may have the keys: put where it asks. false: not one of those
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_own_place(&mut self, x: &smithay::xwayland::X11Surface, ax: Option<i32>, ay: Option<i32>, w: Option<u32>, h: Option<u32>) -> bool {
        if ax.is_none() && ay.is_none() {
            return false;
        }
        let Some(id) = self.wm.windows.iter().find(|(_, e)| e.0.x11_surface() == Some(x)).map(|(i, _)| *i) else { return false };
        let was = self.wm.asked_at.get(&id).copied().unwrap_or(x.geometry().loc);
        let at = Point::from((ax.unwrap_or(was.x), ay.unwrap_or(was.y)));
        self.wm.asked_at.insert(id, at);
        if !crate::sats::floats_free(x) || self.sat_main(x).is_none() || self.wm.dragging.is_some_and(|(d, _)| d == id) {
            return false;
        }
        let Some((s, _, _)) = self.wm.find(id) else { return false };
        let name = self.wm.screens[s].name.clone();
        let Some((area, _)) = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)) else { return false };
        let g = x.geometry().size;
        let Some(win) = self.wm.win_mut(id) else { return false };
        let Some(r) = win.float_rect.as_mut().filter(|_| win.floating && win.maxed.is_none()) else { return false };
        *r = Rectangle::new(at - area.loc, Size::from((w.map_or(g.w, |v| v as i32).max(1), h.map_or(g.h, |v| v as i32).max(1))));
        win.natural = r.size;
        // (straight there: it moves itself step by step, gliding each would trail behind)
        let was = std::mem::replace(&mut self.wm.growing, true);
        self.relayout();
        self.wm.growing = was;
        self.restack();
        true
    }

    /// An X11 window of the layout's asks for a size of its own (a game picking its resolution).
    /// A tile, a fullscreen or a maximised one stays as the layout has it and is told so again;
    /// a floating one gets the size, kept as its own. false: not the layout's, or not placed yet
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_own_size(&mut self, x: &smithay::xwayland::X11Surface, w: Option<u32>, h: Option<u32>) -> bool {
        let Some((id, elem)) = self.wm.windows.iter().find(|(_, e)| e.0.x11_surface() == Some(x)).map(|(i, e)| (*i, e.clone())) else { return false };
        let Some(place) = self.wm.places.values().flatten().find(|p| p.id == id).cloned() else { return false };
        let Some(win) = self.wm.win(id) else { return false };
        if win.fullscreen || win.maxed.is_some() || place.tiled {
            let _ = x.configure(None);
            return true;
        }
        let mut own = x.geometry().size;
        if let Some(w) = w { own.w = w as i32; }
        if let Some(h) = h { own.h = h as i32; }
        if own.w < 1 || own.h < 1 {
            return false;
        }
        // (the layout's boxes are whole ones, the title bar with them)
        let whole = Size::from((own.w, own.h + crate::desk::bar_h(&elem)));
        let Some(win) = self.wm.win_mut(id) else { return false };
        let kept = match (&mut win.float_rect, &mut win.canvas) {
            (Some(r), _) if win.floating => { r.size = whole; true }
            (_, Some(c)) if !win.floating => { c.size = whole; win.want_size = true; true }
            _ => false,
        };
        if !kept {
            return false;
        }
        win.natural = whole;
        self.relayout();
        true
    }

    /// a window's fullscreen asked for by the window itself (a game, F11)
    /// a window asked for by name (Alt+Tab, window-focus) where another window of its workspace
    /// is fullscreen: that one leaves fullscreen, or the window picked had the keys while still
    /// unseen behind it (#18). A dialog of the fullscreen app's own leaves it as it is
    /// a new window that took the keys has its first picture: a fullscreen window of its
    /// workspace makes way, as on Hyprland (its own dialog is shown over it instead). The new one
    /// opened behind it, unseen, with the keys
    pub fn wm_newcomer_shown(&mut self, w: &WindowElement) {
        let id = win_id(w);
        let Some(took) = self.wm.newcomers.iter().find(|x| x.0 == id).map(|x| x.1) else { return };
        if SpaceElement::geometry(w).size.is_empty() {
            return;
        }
        self.wm.newcomers.retain(|x| x.0 != id);
        if self.wm.newcomers.is_empty() && self.wm.room_for.take().is_some() && !took {
            self.relayout();
        }
        // (a dialog that floats: its own size, now that it has one)
        if !self.wm.desk.on {
            let whole = Size::from((SpaceElement::geometry(w).size.w, SpaceElement::geometry(w).size.h + crate::desk::bar_h(w)));
            if let Some(x) = self.wm.win_mut(id).filter(|x| x.desk_wait) {
                x.desk_wait = false;
                x.natural = if x.natural == whole { Size::default() } else { whole };
            }
        }
        if !took {
            // (Desktop mode, not given the keys: it's the dialog of the window that has them after
            // all. Whose it is was said after it was added, so "Save changes?" opened without them)
            let its = self.wm.focused.and_then(|f| self.wm.windows.get(&f).cloned()).is_some_and(|f| self.dialog_of(w, &f) || own_box(w, &f));
            if its && matches!(self.seat.get_keyboard().and_then(|k| k.current_focus()), Some(crate::focus::KeyboardFocusTarget::Window(_))) {
                self.wm_focus(Some(id));
            }
            return;
        }
        // (a dialog of the fullscreen window: in the middle of it, at its own size. Whose it is was
        // said after it was added as a tile, and it stood in the corner)
        if self.wm.mode_of(id) != Mode::Drift && !self.wm.desk.on {
            let of_full = self.wm.find(id).is_some_and(|(s, k, _)| {
                self.wm.screens[s].wss[k].wins.iter().filter(|x| x.id != id && x.fullscreen).any(|x| self.wm.windows.get(&x.id).is_some_and(|f| self.belongs_to(w, f)))
            });
            let size = SpaceElement::geometry(w).size;
            let tile = self.wm.places.values().flatten().find(|p| p.id == id).map(|p| p.rect.size);
            if let Some(x) = self.wm.win_mut(id).filter(|x| of_full && !x.floating && !x.fullscreen) {
                x.floating = true;
                x.float_rect = None;
                // (grown to the tile it was first told: not its own size, so the usual one)
                x.natural = if tile == Some(size) { Size::default() } else { size };
            }
        }
        self.fullscreen_gives_way(id);
        // (whose dialog it is was said after it was added)
        self.relayout();
    }

    /// a window that hasn't shown yet says whose dialog it is: in the tiling layouts it floats, in
    /// the middle and at the size it picks itself (wm_newcomer_shown). It was added as a tile
    /// before it could say so, and every Wayland dialog stayed one
    pub fn wm_parent_said(&mut self, t: &smithay::wayland::shell::xdg::ToplevelSurface) {
        if self.wm.desk.on || t.parent().is_none() {
            return;
        }
        let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.toplevel() == Some(t)).map(|(i, _)| *i) else { return };
        if self.wm.mode_of(id) == Mode::Drift {
            return;
        }
        if !self.wm.newcomers.iter().any(|x| x.0 == id) {
            return;
        }
        // (told the tile's size already: one that comes in that size never had its own)
        let told = if t.is_initial_configure_sent() { t.with_pending_state(|st| st.size) } else { None };
        let Some(x) = self.wm.win_mut(id).filter(|x| !x.floating && !x.fullscreen) else { return };
        x.natural = told.unwrap_or_default();
        x.floating = true;
        x.float_rect = None;
        x.desk_wait = true;
        t.with_pending_state(|st| st.size = None);
        // (the strip as it was before it: it had moved over for a new column, and a maximised
        // window's dialog left half of that window off the screen)
        if let (Some((_, at)), Some((s, k, _))) = (self.wm.strip_was.take_if(|x| x.0 == id), self.wm.find(id)) {
            self.wm.screens[s].wss[k].scroll = at;
        }
        self.relayout();
    }

    /// an X11 app's own menus and tooltips (not the layout's windows) are drawn over its fullscreen
    /// window, as its dialogs are: they took the clicks there but weren't drawn. Another app's
    /// aren't: a game isn't covered by a tooltip left open elsewhere
    #[cfg(feature = "xwayland")]
    pub(crate) fn menus_over_full(&self) {
        let full: Vec<WindowElement> = self
            .space
            .outputs()
            .filter_map(|o| o.user_data().get::<FullscreenSurface>().and_then(|f| f.get()))
            .collect();
        for e in self.space.elements() {
            let Some(x) = e.0.x11_surface().filter(|x| x.is_override_redirect() || self.is_sat(e)) else { continue };
            if !x.is_override_redirect() {
                e.set_over_full(full.iter().filter_map(|f| f.0.x11_surface()).any(|f| crate::sats::kin(x, f).is_some()));
                continue;
            }
            e.set_over_full(full.iter().filter_map(|f| f.0.x11_surface()).any(|f| same_app((x.pid(), x.class()), (f.pid(), f.class())) || x.is_transient_for() == Some(f.window_id())));
        }
    }

    /// whether a window is shown over this one when it's fullscreen: its dialog, or a window its
    /// app keeps over the others, or a message box of the app's own
    fn belongs_to(&self, w: &WindowElement, root: &WindowElement) -> bool {
        #[cfg(feature = "xwayland")]
        if w != root && w.0.x11_surface().is_some_and(|x| x.is_above()) && kin_of(w, root) {
            return true;
        }
        self.dialog_of(w, root) || own_box(w, root)
    }

    /// whether a window is a dialog of this one, or a dialog's dialog
    fn dialog_of(&self, w: &WindowElement, root: &WindowElement) -> bool {
        let mut at = w.clone();
        for _ in 0..8 {
            if child_of(&at, root) {
                return true;
            }
            let Some(up) = self.wm.windows.values().find(|p| **p != at && child_of(&at, p)).cloned() else { return false };
            at = up;
        }
        false
    }

    /// the window a screen gives the keys to: the one it had, or the fullscreen one shown over it
    /// (one sent there by key was behind it, with the keys)
    fn screen_focus(&self, s: usize) -> Option<u64> {
        let k = self.wm.screens.get(s)?.active;
        self.full_first(s, k, self.wm.shown_focus(s))
    }

    /// the window Bedrock gives the keys by itself (the one beside a closed one, after Show
    /// Desktop): `want`, unless a fullscreen window is shown on that workspace and `want` isn't
    /// drawn over it (its own dialog). Then the fullscreen one: it's what is seen, and the keys
    /// went to a window behind it (#964)
    fn full_first(&self, s: usize, k: usize, want: Option<u64>) -> Option<u64> {
        let Some(id) = want else { return want };
        let Some(ws) = self.wm.screens.get(s).and_then(|sc| sc.wss.get(k)) else { return want };
        if ws.get(id).is_some_and(|x| x.fullscreen) {
            return want;
        }
        // (the one in front, when there's more than one)
        let rank = |f: &u64| self.wm.stack.iter().position(|x| x == f);
        let Some(full) = ws.full_over(id).into_iter().max_by_key(rank) else { return want };
        let over = match (self.wm.windows.get(&id), self.wm.windows.get(&full)) {
            (Some(w), Some(f)) => self.belongs_to(w, f),
            _ => false,
        };
        if over { want } else { Some(full) }
    }

    fn fullscreen_gives_way(&mut self, id: u64) {
        let Some((s, k, _)) = self.wm.find(id) else { return };
        if self.wm.win(id).is_some_and(|x| x.fullscreen) {
            return;
        }
        // (only the ones shown: a minimised one covers nothing, and came back out of fullscreen
        // after another window was picked (#967))
        let full = self.wm.screens[s].wss[k].full_over(id);
        let Some(me) = self.wm.windows.get(&id).cloned() else { return };
        for f in full {
            let Some(fw) = self.wm.windows.get(&f).cloned() else { continue };
            if self.belongs_to(&me, &fw) {
                continue;
            }
            self.wm_set_fullscreen(&fw, false);
            #[cfg(feature = "xwayland")]
            if let Some(x) = fw.0.x11_surface() {
                let _ = x.set_fullscreen(false);
            }
        }
    }

    pub fn wm_set_fullscreen(&mut self, w: &WindowElement, on: bool) {
        let id = win_id(w);
        if let Some(x) = self.wm.win_mut(id) {
            // (out of it: told its own size again; on the Canvas it kept the screen's (#455))
            x.want_size |= x.fullscreen && !on;
            x.fullscreen = on;
        }
        self.relayout();
        self.size_ahead(id);
        // (it covers the screen now: the keys are its. One that opened without them, in Desktop
        // mode, left them with the window behind it)
        let shown = self.wm.find(id).is_some_and(|(s, k, _)| s == self.wm.screen && self.wm.screens[s].active == k) && self.wm.win(id).is_some_and(|x| !x.minimized);
        let with_window = matches!(self.seat.get_keyboard().and_then(|k| k.current_focus()), Some(crate::focus::KeyboardFocusTarget::Window(_)));
        if on && shown && with_window && self.wm.focused.is_some_and(|f| f != id) {
            self.wm_focus(Some(id));
        }
    }

    /// a window just given a new size (by a key, or to make room): its change shown from now, as its
    /// place is, its old picture till the app has drawn the new size (SizeAnim::ahead)
    fn size_ahead(&mut self, id: u64) {
        if self.wm.anim_ms == 0 || self.wm.growing { return; }
        let Some(w) = self.wm.windows.get(&id).cloned() else { return };
        if self.space.element_location(&w).is_none() || resizing_by_hand(&w) { return; }
        let size = SpaceElement::geometry(&w).size;
        let Some(to) = self.wm.places.values().flatten().find(|p| p.id == id && p.sized).map(|p| p.rect.size) else { return };
        if to == size || size.is_empty() || to.is_empty() { return; }
        if self.wm.sizing.get(&id).is_some_and(|a| a.to == to) || matches!(self.wm.opening.get(&id), Some(None)) || self.wm.arriving.contains_key(&id) { return; }
        let (from, v0) = match self.wm.sizing.get(&id) { Some(a) => { let now = self.wm.size_now(a); (now, self.wm.size_v0(a, now, to)) } None => (size.to_f64(), 0.0) };
        self.wm.sizing.insert(id, SizeAnim { from, to, start: Instant::now(), ahead: true, whole: false, v0, drawn: None });
    }

    /// the cursor's look as a client set it: nothing for the layout (kept for symmetry)
    pub fn wm_cursor(&mut self, _c: &CursorImageStatus) {}

    // ── the IPC's picture ──

    /// the panels and backgrounds on each screen (wlr-layer-shell): their names, layers, places
    pub fn ipc_layers(&self) -> Value {
        let mut v = Vec::new();
        // (which of them has the keys, if one does)
        let keys = match self.seat.get_keyboard().and_then(|k| k.current_focus()) { Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => Some(l), _ => None };
        for o in self.outputs() {
            let map = layer_map_for_output(&o);
            for l in map.layers() {
                let g = map.layer_geometry(l).unwrap_or_default();
                v.push(json!({
                    "output": o.name(),
                    "namespace": l.namespace(),
                    "layer": format!("{:?}", l.layer()),
                    "x": g.loc.x, "y": g.loc.y, "w": g.size.w, "h": g.size.h,
                    "keys": keys.as_ref() == Some(l),
                }));
            }
        }
        Value::Array(v)
    }

    pub fn ipc_outputs(&self) -> Value {
        let mut l = Vec::new();
        for o in self.outputs() {
            let geo = self.space.output_geometry(&o).unwrap_or_default();
            let (area, _) = areas(&self.space, &o).unwrap_or((geo, geo));
            let ws = self.wm.screens.iter().find(|s| s.name == o.name()).map(|s| format!("ws-{}-{}", s.name, s.active + 1));
            l.push(json!({
                "name": o.name(), "enabled": true, "focused": if self.wm.desk.on && self.wm.pointer_on.is_some() { self.wm.pointer_on.as_deref() == Some(o.name().as_str()) } else { self.wm.screens.get(self.wm.screen).is_some_and(|s| s.name == o.name()) },
                "position": { "x": geo.loc.x, "y": geo.loc.y },
                "logical_size": { "width": geo.size.w, "height": geo.size.h },
                "usable_area": { "x": area.loc.x, "y": area.loc.y, "width": area.size.w, "height": area.size.h },
                "scale": o.current_scale().fractional_scale(), "transform": crate::outman::transform_name(o.current_transform()),
                "active_workspace": ws, "description": o.description(),
            }));
        }
        json!(l)
    }

    pub fn ipc_workspaces(&self) -> Value {
        let mut l = Vec::new();
        for (s, sc) in self.wm.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                l.push(json!({
                    "id": format!("ws-{}-{}", sc.name, k + 1), "index": k + 1, "name": (k + 1).to_string(), "named": false,
                    "output": sc.name, "active": sc.active == k, "focused": s == self.wm.screen && sc.active == k, "urgent": ws_asks(ws, &self.wm.attention),
                    "focused_window": ws.focus.map(|f| format!("win-{f}")).unwrap_or_default(), "windows": ws.wins.len(),
                    "layout": self.wm.mode_at(s, k).name(),
                }));
            }
        }
        json!(l)
    }

    /// a window's title looked at after its commit: changed since the last look, the windows
    /// told again (the broadcast sends only what changed)
    pub fn wm_title_seen(&mut self, surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) {
        let Some(e) = self.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned() else { return };
        self.wm_title_changed(&e);
    }

    /// a window's title looked at again: changed, the windows told and its title bar (Bedrock's
    /// own, Desktop mode) shows the new one. It showed the old one till the next layout (#620)
    pub fn wm_title_changed(&mut self, e: &WindowElement) {
        let id = win_id(e);
        let now = window_names(e);
        // (its app name too: an app that says which app it is after its title, with nothing
        // else changing, stayed the old app for the bar till something else changed (#930))
        let (title, app) = names_changed(self.wm.titles_seen.get(&id), &now);
        if title {
            {
                let mut st = e.decoration_state();
                if st.is_ssd {
                    st.header_bar.title = now.0.clone();
                }
            }
            crate::redraw::dirty();
        }
        if title || app {
            self.wm.titles_seen.insert(id, now);
            self.wm.ipc_dirty = true;
        }
    }

    /// a window's box isn't what it was at the last look: an app that takes its new size a moment
    /// after it was told (Discord), one dragged or pulled by its edge. Nothing said so to the shell:
    /// it went on with the size from before, and the ornament round the window stood there empty
    fn boxes_moved(&mut self) -> bool {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for w in self.space.elements() {
            let id = win_id(w);
            // (on its way somewhere: where it's going, as ipc_windows says it)
            let at = self.wm.anims.get(&id).map(|a| a.to).or_else(|| self.space.element_location(w)).unwrap_or_default();
            let size = w.geometry().size;
            (id, at.x, at.y, size.w, size.h).hash(&mut h);
        }
        let now = h.finish();
        std::mem::replace(&mut self.wm.boxes_seen, now) != now
    }

    pub fn ipc_windows(&self) -> Value {
        let mut l = Vec::new();
        for (s, sc) in self.wm.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                for w in &ws.wins {
                    let Some(e) = self.wm.windows.get(&w.id) else { continue };
                    let (title, app_id) = window_names(e);
                    let geo = self.space.element_geometry(e);
                    // (on its screen as drawn (at the Canvas's zoom): one panned wholly off it
                    // was said to be shown (#587))
                    let og = self.space.outputs().find(|o| o.name() == sc.name).and_then(|o| self.space.output_geometry(o));
                    let visible = geo.is_some_and(|g| {
                        let z = self.window_zoom(e);
                        let drawn = Rectangle::new(g.loc, ((g.size.w as f64 * z).ceil() as i32, (g.size.h as f64 * z).ceil() as i32).into());
                        og.is_none_or(|og| drawn.overlaps(og))
                    });
                    let r = geo
                        // (moving: where its box is going, as the box: its shadow's inset was added again (#588))
                        .map(|g| self.wm.anims.get(&w.id).map_or(g, |a| Rectangle::new(a.to, g.size)))
                        .or_else(|| self.wm.places.get(&sc.name).and_then(|p| p.iter().find(|p| p.id == w.id)).map(|p| p.rect))
                        .unwrap_or_default();
                    l.push(json!({
                        "id": format!("win-{}", w.id), "title": title, "app_id": app_id, "pid": window_pid(e, &self.display_handle),
                        "workspace": format!("ws-{}-{}", sc.name, k + 1), "output": sc.name,
                        "active": self.wm.focused == Some(w.id), "focused": ws.focus == Some(w.id) && s == self.wm.screen && sc.active == k,
                        "floating": self.wm.mode_at(s, k) == Mode::Drift || w.floating,
                        "fullscreen": w.fullscreen, "maximized": w.maxed.is_some(), "minimized": w.minimized, "urgent": self.wm.attention.contains(&w.id), "visible": visible,
                        "x": r.loc.x, "y": r.loc.y, "w": r.size.w, "h": r.size.h,
                        "xwayland": e.is_x11(),
                        // (its name in the list screen sharing picks from: the picker knows it again)
                        "share": self.share_name(w.id),
                    }));
                }
            }
        }
        json!(l)
    }

    pub fn ipc_keyboard(&mut self) -> Value {
        let keyboard = self.seat.get_keyboard().unwrap();
        let (names, cur) = keyboard.with_xkb_state(self, |ctx| {
            let xkb = ctx.xkb().lock().unwrap_or_else(|e| e.into_inner());
            let names: Vec<String> = xkb.layouts().map(|l| xkb.layout_name(l).to_string()).collect();
            (names, xkb.active_layout().0)
        });
        json!({ "names": names, "current_index": cur })
    }

    /// what the IPC's subscribers are sent: each family that changed since it was last sent
    pub fn ipc_broadcast(&mut self) {
        if self.wm.ipc.subscribers.is_empty() {
            return;
        }
        let fams: [(&'static str, Value); 5] = [
            ("outputs", self.ipc_outputs()),
            ("workspaces", self.ipc_workspaces()),
            ("windows", self.ipc_windows()),
            ("keyboard_layout", self.ipc_keyboard()),
            ("mode", json!({ "mode": self.wm.mode_here().name() })),
        ];
        // (each subscriber sent what changed since it was last sent: send_event)
        for (name, v) in fams {
            self.wm.ipc.send_event(name, v);
        }
    }
}

/// The newest xdg-desktop-portal (1.22, seen on NixOS) is refused by systemd while its
/// graphical-session.target isn't there: no screen sharing, no file pickers in sandboxed apps. That
/// target can't be started by itself, only by a desktop's own one. Only where the portal asks for
/// it: it brings along every service that waits for a desktop, other shells' bars and notifications
/// among them, which Bedrock never started so far. It ends with the session (start-bedrock).
fn session_target() {
    use std::process::{Command, Stdio};
    let sys = |args: &[&str]| {
        let mut c = Command::new("systemctl");
        c.arg("--user").args(args).stdin(Stdio::null()).stderr(Stdio::null());
        c
    };
    let ask = |args: &[&str]| sys(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let needs = ask(&["show", "xdg-desktop-portal.service", "-p", "Requisite", "-p", "Requires", "-p", "BindsTo"]);
    if !target_wanted(&needs, &ask(&["is-active", "graphical-session.target"])) {
        return;
    }
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::PathBuf::from(d).join("systemd/user")) else { return };
    let unit = "[Unit]\nDescription=A Bedrock session\nBindsTo=graphical-session.target\nWants=graphical-session-pre.target\nAfter=graphical-session-pre.target\n";
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("bedrock-session.target"), unit)) {
        tracing::warn!("systemd isn't told of the session: {e}");
        return;
    }
    for args in [&["daemon-reload"][..], &["start", "--no-block", "bedrock-session.target"][..]] {
        match sys(args).stdout(Stdio::null()).spawn() {
            Ok(ch) => { wait_for(ch, Duration::from_secs(4)); }
            Err(e) => tracing::warn!("systemctl: {e}"),
        }
    }
    tracing::info!("systemd told that a desktop session is on (the portals ask for it)");
}

/// do the portals ask for graphical-session.target (`systemctl show`'s lines), with nobody having
/// started it
fn target_wanted(needs: &str, active: &str) -> bool {
    needs.split(['=', ' ', '\n']).any(|w| w == "graphical-session.target") && !matches!(active, "active" | "activating")
}

/// a helper waited for, at most `limit` (then left to finish on its own, and waited for later
/// so it's never a zombie)
/// waited for, `limit` at most: true when it ended in time and well (else left to end by itself)
fn wait_for(mut ch: std::process::Child, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if let Ok(Some(st)) = ch.try_wait() {
            return st.success();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::spawn(move || ch.wait());
    false
}

/// the session's names reached systemd and the portals were made fresh (share_env): only then is
/// `monolith start --login` told it needn't do either itself
static PORTALS_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn libc_setsid() {
    extern "C" {
        fn setsid() -> i32;
    }
    unsafe {
        setsid();
    }
}

/// two X11 windows of one app: by its process, or by its class when one doesn't say its process
fn same_app(a: (Option<u32>, String), b: (Option<u32>, String)) -> bool {
    match (a.0, b.0) {
        (Some(p), Some(q)) => p == q,
        _ => !a.1.is_empty() && a.1 == b.1,
    }
}

/// `w` opened by the app of `root`'s (an X11 one: a game's window made by a helper of its own)
fn kin_of(w: &WindowElement, root: &WindowElement) -> bool {
    #[cfg(feature = "xwayland")]
    if let (Some(x), Some(r)) = (w.0.x11_surface(), root.0.x11_surface()) {
        return crate::sats::kin(x, r).is_some();
    }
    #[cfg(not(feature = "xwayland"))]
    let _ = (w, root);
    false
}

/// a message box of the very program `root` is, though it doesn't say whose it is ("CRASH DETAILS")
fn own_box(w: &WindowElement, root: &WindowElement) -> bool {
    #[cfg(feature = "xwayland")]
    if let (Some(x), Some(r)) = (w.0.x11_surface(), root.0.x11_surface()) {
        return w != root && is_dialog(w) && !is_dialog(root) && !crate::sats::floats_free(x) && crate::sats::kin(x, r) == Some(0);
    }
    #[cfg(not(feature = "xwayland"))]
    let _ = (w, root);
    false
}

/// `w` a dialog of `parent`'s (xdg's parent, X11's transient-for)
fn child_of(w: &WindowElement, parent: &WindowElement) -> bool {
    if let (Some(t), Some(p)) = (w.0.toplevel(), parent.0.toplevel()) {
        return t.parent().is_some_and(|s| &s == p.wl_surface());
    }
    #[cfg(feature = "xwayland")]
    if let (Some(x), Some(p)) = (w.0.x11_surface(), parent.0.x11_surface()) {
        return x.is_transient_for() == Some(p.window_id());
    }
    false
}

fn parse_win(s: &str) -> Result<u64, String> {
    s.trim().trim_start_matches("win-").parse().map_err(|_| format!("no window {s:?}"))
}

/// a window asked to close (an X11 one too)
pub fn close(w: &WindowElement) {
    if let Some(t) = w.0.toplevel() {
        t.send_close();
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        let _ = x.close();
    }
}

/// a dialog or a window of fixed size: floats in Hyprland mode, as Hyprland does by default
pub fn is_dialog_pub(w: &WindowElement) -> bool {
    is_dialog(w)
}

fn is_dialog(w: &WindowElement) -> bool {
    if let Some(t) = w.0.toplevel() {
        if t.parent().is_some() {
            return true;
        }
        let (min, max) = with_states(t.wl_surface(), |st| {
            let c = *st.cached_state.get::<smithay::wayland::shell::xdg::SurfaceCachedState>().current();
            (c.min_size, c.max_size)
        });
        return max.w > 0 && max.h > 0 && min == max;
    }
    // (an X11 window: a dialog, a splash or a tool window by its type, one with a parent, or one
    // that can't be resized (Steam's "Starting game" box). They were never dialogs here, so in
    // the tiling layouts they were stretched to a whole tile)
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        use smithay::xwayland::xwm::WmWindowType as T;
        if x.is_transient_for().is_some() || x.is_popup() {
            return true;
        }
        if matches!(x.window_type(), Some(T::Dialog | T::Utility | T::Splash | T::Toolbar)) {
            return true;
        }
        if let (Some(a), Some(b)) = (x.min_size(), x.max_size()) {
            return a.w > 0 && a.h > 0 && a == b;
        }
    }
    false
}

/// whether a workspace has a window that asks for you (one of `asking`): what the status says
/// for it. It always said no, whatever its windows said (#928)
fn ws_asks(ws: &layout::Ws, asking: &[u64]) -> bool {
    ws.wins.iter().any(|w| asking.contains(&w.id))
}

/// a window's names (title, app) against the ones last looked at: whether the title changed,
/// whether the app's name did. Only the title was compared (#930)
fn names_changed(seen: Option<&(String, String)>, now: &(String, String)) -> (bool, bool) {
    seen.map_or((true, true), |s| (s.0 != now.0, s.1 != now.1))
}

/// the maximised tiles that stand over the floating windows too: one in front of every other tile of
/// its workspace (a tile focused after it shows over it)
fn maxed_over(ws: &layout::Ws, stack: &[u64]) -> Vec<u64> {
    let rank = |id: u64| stack.iter().position(|x| *x == id);
    let tile = |w: &&Win| !w.floating && !w.minimized && !w.fullscreen;
    let front = ws.wins.iter().filter(tile).max_by_key(|w| rank(w.id));
    front.filter(|w| w.maxed.is_some()).map(|w| w.id).into_iter().collect()
}

/// the maximised windows that give way: in Tiling a tile that isn't the one gone to last, and in
/// both layouts of tiles a floating one once a tile is gone to. `new`: windows that haven't shown yet
/// (they make nothing give way)
fn maxed_behind(ws: &layout::Ws, stack: &[u64], mode: Mode, new: &[u64]) -> Vec<u64> {
    let rank = |id: u64| stack.iter().position(|x| *x == id);
    let shown = |w: &&Win| !w.minimized && !w.fullscreen && !new.contains(&w.id);
    // (the one with the keys, though it may not be raised: the pointer going over it doesn't)
    let gone_to = ws.wins.iter().filter(shown).find(|w| Some(w.id) == ws.focus && !w.floating).map(|w| w.id);
    let front = gone_to.or_else(|| ws.wins.iter().filter(shown).filter(|w| !w.floating).max_by_key(|w| rank(w.id)).map(|w| w.id));
    ws.wins.iter().filter(shown).filter(|w| w.maxed.is_some())
        .filter(|w| if w.floating { gone_to.is_some() } else { mode == Mode::Hypr && front != Some(w.id) })
        .map(|w| w.id).collect()
}

/// a window no longer maximised: back to the size it had (`part`: one that never had its own)
fn unmax(w: &mut Win, part: Size<i32, Logical>) {
    let Some(was) = w.maxed.take() else { return };
    // (opened maximised by an app rule, its own size never known: part of the screen. It went back
    // to nothing wide)
    let was = if was.is_empty() { part } else { was };
    w.want_size = true;
    if was.is_empty() { return; }
    if let Some(c) = &mut w.canvas { c.size = was; }
    // (a tile's was its tile's: the size it floats at stays its own)
    if let Some(c) = w.float_rect.as_mut().filter(|_| w.floating) { c.size = was; }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    /// Tiling: a maximised window goes back to its tile when another tile comes in front, not for
    /// a floating one, nor while it's put away
    #[test]
    fn a_maximised_tile_gives_way() {
        let mut ws = layout::Ws::default();
        for i in 1..=3 { ws.wins.push(Win::new(i)); }
        ws.wins[2].floating = true;
        ws.wins[0].maxed = Some((800, 600).into());
        let behind = |ws: &layout::Ws, stack: &[u64]| maxed_behind(ws, stack, Mode::Hypr, &[]);
        assert!(behind(&ws, &[2, 1]).is_empty());
        assert!(behind(&ws, &[2, 1, 3]).is_empty(), "a floating one opened over it");
        assert_eq!(behind(&ws, &[1, 3, 2]), [1]);
        // (a new tile that hasn't shown: it may be a dialog of it)
        ws.focus = Some(2);
        assert!(maxed_behind(&ws, &[1, 3, 2], Mode::Hypr, &[2]).is_empty());
        // (maximised with the keys only from the pointer over it: not raised yet)
        ws.focus = Some(1);
        assert!(behind(&ws, &[1, 3, 2]).is_empty());
        ws.focus = None;
        ws.wins[0].minimized = true;
        assert!(behind(&ws, &[1, 2]).is_empty());
        // (a floating one: over every tile till one is gone to, in the strip too)
        ws.wins[2].maxed = Some((500, 400).into());
        for m in [Mode::Hypr, Mode::Tiling] {
            ws.focus = Some(3);
            assert!(maxed_behind(&ws, &[2, 3], m, &[]).is_empty());
            ws.focus = Some(2);
            assert_eq!(maxed_behind(&ws, &[3, 2], m, &[]), [3]);
        }
    }

    /// back from maximised: a floating one to the size it had, a tile leaves its floating size be
    #[test]
    fn unmaximised_to_its_own_size() {
        let mut w = Win::new(1);
        w.float_rect = Some(Rectangle::new((5, 6).into(), (300, 200).into()));
        w.maxed = Some((900, 700).into());
        unmax(&mut w, (640, 480).into());
        assert_eq!((w.maxed, w.float_rect.unwrap().size), (None, (300, 200).into()));
        w.floating = true;
        w.maxed = Some(Size::default());
        unmax(&mut w, (640, 480).into());
        assert_eq!(w.float_rect.unwrap().size, (640, 480).into(), "one a rule opened maximised");
    }

    /// maximised, a window is over the floating ones as well, till another tile is focused
    #[test]
    fn a_maximised_window_is_in_front() {
        let mut ws = layout::Ws::default();
        for i in 1..=3 { ws.wins.push(Win::new(i)); }
        ws.wins[2].floating = true;
        assert!(maxed_over(&ws, &[1, 2, 3]).is_empty());
        ws.wins[0].maxed = Some((800, 600).into());
        assert_eq!(maxed_over(&ws, &[2, 3, 1]), [1]);
        // (a floating one focused after it: it's still over the tiles, that one over it)
        assert_eq!(maxed_over(&ws, &[2, 1, 3]), [1]);
        assert!(maxed_over(&ws, &[3, 1, 2]).is_empty(), "the other tile focused shows over it");
        ws.wins[1].minimized = true;
        assert_eq!(maxed_over(&ws, &[3, 1, 2]), [1]);
    }

    /// a workspace is urgent while one of its windows asks for you, and no longer (#928)
    #[test]
    fn a_workspace_asks_while_one_of_its_windows_does() {
        let (mut here, mut there) = (layout::Ws::default(), layout::Ws::default());
        here.wins.push(Win::new(1));
        there.wins.push(Win::new(2));
        there.wins.push(Win::new(3));
        let mut asking: Vec<u64> = vec![3];
        assert!(!ws_asks(&here, &asking));
        assert!(ws_asks(&there, &asking));
        // (moved to the other workspace: that one asks now)
        let w = there.wins.pop().unwrap();
        here.wins.push(w);
        assert!(ws_asks(&here, &asking) && !ws_asks(&there, &asking));
        // (focused or closed: out of the list, and nothing asks)
        asking.retain(|x| *x != 3);
        assert!(!ws_asks(&here, &asking));
        // (a number of a window that's gone asks for nothing)
        assert!(!ws_asks(&here, &[99]));
    }

    /// a new app name alone is a change to tell, without the title bar drawn again (#930)
    #[test]
    fn a_new_app_name_alone_is_told() {
        let n = |t: &str, a: &str| (t.to_string(), a.to_string());
        assert_eq!(names_changed(None, &n("Untitled", "")), (true, true));
        assert_eq!(names_changed(Some(&n("Untitled", "")), &n("Untitled", "org.example.Editor")), (false, true));
        assert_eq!(names_changed(Some(&n("Untitled", "a")), &n("Notes", "a")), (true, false));
        assert_eq!(names_changed(Some(&n("Notes", "a")), &n("Notes", "a")), (false, false));
    }
}

pub fn window_names(w: &WindowElement) -> (String, String) {
    if let Some(t) = w.0.toplevel() {
        return with_states(t.wl_surface(), |st| {
            st.data_map
                .get::<XdgToplevelSurfaceData>()
                .map(|d| {
                    let g = d.lock().unwrap_or_else(|e| e.into_inner());
                    (g.title.clone().unwrap_or_default(), g.app_id.clone().unwrap_or_default())
                })
                .unwrap_or_default()
        });
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        return (x.title(), x.class());
    }
    (String::new(), String::new())
}

fn window_pid(w: &WindowElement, dh: &smithay::reexports::wayland_server::DisplayHandle) -> Option<i32> {
    if let Some(t) = w.0.toplevel() {
        use smithay::reexports::wayland_server::Resource;
        let c = t.wl_surface().client()?;
        return c.get_credentials(dh).ok().map(|c| c.pid);
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        return x.pid().map(|p| p as i32);
    }
    None
}

/// a window being resized by hand right now (a drag at its edge): its size follows the pointer
fn resizing_by_hand(w: &WindowElement) -> bool {
    let Some(surface) = w.wl_surface() else { return false };
    smithay::wayland::compositor::with_states(&surface, |states| {
        states
            .data_map
            .get::<std::cell::RefCell<crate::shell::SurfaceData>>()
            .is_some_and(|d| !matches!(d.borrow().resize_state, crate::shell::ResizeState::NotResizing))
    })
}

/// where the last picked mode is kept: ~/.local/state/bedrock/mode ("<mode> <the config's mode
/// then>", "-" when the config had none)
fn mode_file() -> std::path::PathBuf {
    // (set but empty counts as not set (#1004))
    let base = config::xdg_home("XDG_STATE_HOME", ".local/state").unwrap_or_default();
    base.join("bedrock/mode")
}

fn saved_mode() -> Option<(Mode, String)> {
    let t = std::fs::read_to_string(mode_file()).ok()?;
    let mut it = t.split_whitespace();
    let m = Mode::parse(it.next()?)?;
    Some((m, it.next().unwrap_or("-").to_string()))
}

fn save_mode(m: Mode, conf: Option<Mode>) {
    let f = mode_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&f, format!("{} {}\n", m.name(), conf.map_or("-", |c| c.name())));
}

/// how much of a coasting canvas's speed is kept each 60th of a second (DriftWM's curve at its
/// default drift, 0.5: gentle pans stop soon, hard flings coast on)
fn coast_keep(speed: f64) -> f64 {
    let fling = 0.05 * (2.3f64 / 0.05).powf(0.5);
    let t = (speed / 2500.0).min(1.0);
    let half = fling * 0.28f64.powf(1.0 - t);
    0.5f64.powf(1.0 / (60.0 * half)).min(0.995)
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn a_games_menu_is_its_own() {
        let w = |p: Option<u32>, c: &str| (p, c.to_string());
        assert!(same_app(w(Some(7), ""), w(Some(7), "osu!.exe")));
        assert!(!same_app(w(Some(8), "steam"), w(Some(7), "osu!.exe")));
        assert!(same_app(w(None, "osu!.exe"), w(Some(7), "osu!.exe")));
        // (neither says anything: not taken for the same)
        assert!(!same_app(w(None, ""), w(None, "")));
    }

    #[test]
    fn workspaces_slide_by_as_one_column() {
        let e = Ease::Spring(1.0);
        // from the third to the second, and on to the first before that's over
        let mut c = Column::new(2);
        c.go(1, false, 0.0, 400.0, e);
        assert_eq!((c.to, c.from), (-1, 0.0));
        let (at, v) = c.view(0.05);
        assert!(at < 0.0 && at > -1.0 && v < 0.0);
        c.go(0, false, 0.05, 400.0, e);
        assert_eq!(c.to, -2);
        // (no jump, and as fast as it was)
        assert!((c.view(0.0).0 - at).abs() < 1e-9 && (c.view(0.0).1 - v).abs() < 1e-6, "{:?} {at} {v}", c.view(0.0));
        // the one passed by ends a whole screen away, never half over the first
        assert_eq!(c.row(1).unwrap() - c.to, 1);
        assert_eq!(c.view(9.0), (-2.0, 0.0));
        // back again in the middle: its own row, not a second one
        c.go(1, true, 0.05, 400.0, e);
        assert_eq!((c.to, c.rows.len()), (-1, 3));
        // one never shown so far, up from there: past the others, over none of them
        c.go(5, true, 0.05, 400.0, e);
        assert_eq!(c.to, 1);
        let mut rows: Vec<i32> = c.rows.iter().map(|r| r.1).collect();
        rows.sort();
        rows.dedup();
        assert_eq!(rows.len(), c.rows.len());
    }

    #[test]
    fn bounce_and_curves_reach_bedrock() {
        // a bouncy spring goes past its end, then rests exactly there; the still one never does
        let mut most: f64 = 0.0;
        for i in 0..400 { most = most.max(motion(i as f64 / 1000.0, 300.0, 0.0, Ease::Spring(0.6)).0); }
        assert!(most > 1.02, "{most}");
        assert_eq!(motion(1.0, 300.0, 0.0, Ease::Spring(0.6)), (1.0, 0.0));
        for i in 0..400 { assert!(motion(i as f64 / 1000.0, 300.0, 0.0, Ease::Spring(1.0)).0 <= 1.0 + 1e-9); }
        // Smooth and Even at the same time are different motions now
        let half = |e| motion(0.09, 180.0, 0.0, e).0;
        assert!((half(Ease::OutExpo) - half(Ease::Linear)).abs() > 0.2);
        // each curve starts at 0 and ends at 1, never going back
        for e in [Ease::Linear, Ease::OutQuad, Ease::OutCubic, Ease::OutExpo, Ease::Bezier(0.25, 0.1, 0.25, 1.0)] {
            let mut last = -1.0;
            for i in 0..=100 { let x = curve(e, i as f64 / 100.0).0; assert!(x >= last - 1e-9, "{e:?}"); last = x; }
            assert!(curve(e, 0.0).0.abs() < 1e-3 && (curve(e, 1.0).0 - 1.0).abs() < 1e-3, "{e:?}");
        }
        assert_eq!(Ease::parse("spring 0.6"), Ease::Spring(0.6));
        assert_eq!(Ease::parse("ease-out-expo"), Ease::OutExpo);
        assert_eq!(Ease::parse("nonsense"), Ease::Spring(1.0));
    }
}

#[cfg(test)]
mod pull_tests {
    use super::*;

    /// the place a window is held by stays under the pointer all the way, whatever size its
    /// picture is just then (the app takes a moment to draw the new one)
    #[test]
    fn held_place_stays_under_the_pointer() {
        for k in [0.6, 1.0] {
            let p = Pull { id: 1, frac: (0.7, 0.2), from: (2560.0, 1440.0).into(), to: (1264, 1370).into(), k, start: Instant::now() };
            for size in [(2560, 1440), (1264, 1370), (900, 500)] {
                for t in [0.0, 0.3, 1.0] {
                    let (r, a) = p.drawn(size.into(), t);
                    // (its corner is at the pointer less frac × to; a point d of the picture is drawn
                    // at a + (d - a) × r from there)
                    let at = |a: f64, d: f64| a + (d - a) * r;
                    assert!((at(a.x, 0.7 * size.0 as f64) - 0.7 * 1264.0).abs() < 0.01, "{k} {size:?} {t}");
                    assert!((at(a.y, 0.2 * size.1 as f64) - 0.2 * 1370.0).abs() < 0.01, "{k} {size:?} {t}");
                    assert!(r > 0.0 && size.0 as f64 * r <= 2560.0 + 0.01);
                }
            }
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::target_wanted;

    #[test]
    fn systemd_is_told_of_the_session_only_where_the_portal_asks() {
        assert!(target_wanted("Requires=\nRequisite=graphical-session.target\nBindsTo=", "inactive"));
        assert!(target_wanted("Requires=dbus.service graphical-session.target\nRequisite=", "failed"));
        assert!(!target_wanted("Requisite=graphical-session.target", "active"));
        assert!(!target_wanted("Requires=dbus.service\nRequisite=\nBindsTo=", "inactive"));
        assert!(!target_wanted("", ""));
    }
}
