//! The big badge beside "Monolith is up to date" (Updates & about) and "Everything's fine" (System
//! check). Its scalloped edge turns slowly
//! (faster while it's looking for a new version) round a sign. The tick bends into an arrow that goes
//! round while it looks, runs out and bends back (`Sign`). Only its own box is
//! drawn again as it turns: the window is kept as it was drawn (`Base`), and the badge laid on it.

use crate::draw::Painter;
use std::cell::RefCell;
use std::time::Instant;
use tiny_skia::*;

/// degrees a second: at rest, and while it's looking
const SLOW: f32 = 24.0;
const FAST: f32 = 210.0;
const LOBES: f32 = 10.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Turn { No, Slow, Fast }

/// the badge as it was last drawn with its page: where, how, what was under it (`under`) and what
/// it looked like (`drawn`: something over it, or cut by the scroll, and it isn't turned)
struct Spot { cx: f32, cy: f32, r: f32, icon: &'static str, fill: Color, ink: Color, turn: Turn, s: f32, at: [usize; 4], under: Vec<u8>, drawn: Vec<u8> }

/// how the sign stands: at rest, on its way to the arrow, going round, or running out to upright
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way { Rest, Bend, Spin, Land { t: f32, from: f32, by: f32 } }

/// the sign in the middle: `rest` while nothing is looked for ("" = never drawn), `m` how much of it
/// is the arrow, `deg` how far that is turned, `swap` how far `rest` has taken the place of `old`
struct Sign { rest: &'static str, old: &'static str, swap: f32, way: Way, m: f32, deg: f32, spun: f32 }

/// the arrow's degrees a second, and how long the tick takes to become it
const SPIN: f32 = 440.0;
const BEND: f32 = 0.45;
const ARROW: &str = "refresh";

fn soft(k: f32) -> f32 { let k = k.clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }

impl Sign {
    /// as it ends up, at once
    fn snap(&mut self, icon: &'static str) {
        let busy = icon == ARROW;
        if !busy || self.rest.is_empty() { self.rest = if busy { "check" } else { icon }; }
        (self.swap, self.deg, self.spun, self.m) = (1.0, 0.0, 0.0, busy as u8 as f32);
        self.way = if busy { Way::Spin } else { Way::Rest };
    }
    fn step(&mut self, icon: &'static str, dt: f32) {
        let busy = icon == ARROW;
        if self.swap < 1.0 { self.swap = (self.swap + dt / 0.32).min(1.0); }
        match self.way {
            Way::Rest if busy => { self.way = Way::Bend; self.swap = 1.0; }
            Way::Rest => if self.rest != icon { self.old = std::mem::replace(&mut self.rest, icon); self.swap = 0.0; },
            Way::Bend => {
                self.m = (self.m + dt / BEND).min(1.0);
                self.deg += SPIN * soft(self.m) * dt;
                if self.m >= 1.0 { self.way = Way::Spin; self.spun = 0.0; }
            }
            // (once round at least, however quick the answer was)
            Way::Spin => {
                self.deg = (self.deg + SPIN * dt) % 360.0;
                self.spun += SPIN * dt;
                if !busy && self.spun >= 300.0 {
                    let left = 360.0 - self.deg;
                    self.rest = icon;
                    self.way = Way::Land { t: 0.0, from: self.deg, by: if left < 200.0 { left + 360.0 } else { left } };
                }
            }
            Way::Land { .. } if busy => self.way = Way::Bend,
            Way::Land { t, from, by } => {
                // (it slows down evenly from the speed it had)
                let t = t + dt;
                let k = (t * SPIN / (2.0 * by)).min(1.0);
                self.rest = icon;
                self.deg = from + by * (1.0 - (1.0 - k) * (1.0 - k));
                self.m = 1.0 - ((k - 0.4) / 0.6).max(0.0);
                self.way = Way::Land { t, from, by };
                if k >= 1.0 { (self.way, self.m, self.deg) = (Way::Rest, 0.0, 0.0); }
            }
        }
    }
    fn moves(&self) -> bool { self.way != Way::Rest || self.swap < 1.0 }
}

/// a point of the tick, and of the arrow's bow, `k` along it (0..1), from the middle, in 24ths of the sign
fn tick(k: f32) -> (f32, f32) {
    const T: [(f32, f32); 3] = [(-7.2, 0.6), (-2.6, 5.2), (7.4, -4.8)];
    let a = 0.315;
    let (p, q, f) = if k < a { (T[0], T[1], k / a) } else { (T[1], T[2], (k - a) / (1.0 - a)) };
    (p.0 + (q.0 - p.0) * f, p.1 + (q.1 - p.1) * f)
}
fn bow(k: f32) -> (f32, f32) {
    let a = (32.0 + 306.0 * k).to_radians();
    (7.4 * a.cos(), 7.4 * a.sin())
}

/// a line of strokes, `m` of the way from the tick to the arrow, `size` px high, turned by `deg`
#[allow(clippy::too_many_arguments)]
fn strokes(pm: &mut PixmapMut, cx: f32, cy: f32, size: f32, m: f32, deg: f32, col: Color) {
    let u = size / 24.0;
    let (sn, cs) = deg.to_radians().sin_cos();
    let at = |q: (f32, f32)| (cx + (q.0 * cs - q.1 * sn) * u, cy + (q.0 * sn + q.1 * cs) * u);
    let mut b = PathBuilder::new();
    for i in 0..=108 {
        // (108 steps: one of them is the tick's corner)
        let k = i as f32 / 108.0;
        let (a, z) = (tick(k), bow(k));
        let q = at((a.0 + (z.0 - a.0) * m, a.1 + (z.1 - a.1) * m));
        if i == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) }
    }
    // (its head grows out of the bow's end)
    let h = soft((m - 0.45) / 0.55);
    if h > 0.0 {
        let e = (bow(1.0).0 + 0.5, bow(1.0).1 + 0.4);
        for (k, q) in [(e.0, e.1 - 5.6 * h), e, (e.0 - 5.6 * h, e.1)].map(at).into_iter().enumerate() { if k == 0 { b.move_to(q.0, q.1) } else { b.line_to(q.0, q.1) } }
    }
    let Some(path) = b.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(&path, &paint, &Stroke { width: 2.3 * u, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), None);
}

struct Wheel { deg: f32, speed: f32, last: Option<Instant> }

thread_local! {
    static SPOT: RefCell<Option<Spot>> = const { RefCell::new(None) };
    static SIGN: RefCell<Sign> = const { RefCell::new(Sign { rest: "", old: "", swap: 1.0, way: Way::Rest, m: 0.0, deg: 0.0, spun: 0.0 }) };
    // (a style whose own lines move over the window: the badge gets no pictures of its own there)
    static ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static WHOSE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    static WHEEL: RefCell<Wheel> = const { RefCell::new(Wheel { deg: 0.0, speed: 0.0, last: None }) };
}

/// whether things that move all the time may (Animations, Reduce motion)
pub fn alone(yes: bool) { ALONE.with(|c| c.set(yes)); }
fn may() -> bool { ALONE.with(|c| c.get()) && crate::draw::animations_on() && !crate::settings::still() }

/// where the edge is now. A long time without a picture (the page was shut) isn't caught up on
fn step(w: &mut Wheel, goal: f32, dt: f32) -> f32 {
    let dt = dt.clamp(0.0, 0.05);
    w.speed = goal + (w.speed - goal) * (-dt / 0.45).exp();
    if (w.speed - goal).abs() < 0.2 { w.speed = goal; }
    w.deg = (w.deg + w.speed * dt) % 360.0;
    w.deg
}
/// a moment later: where the edge is, and the sign moved on
fn angle(turn: Turn, icon: &'static str) -> f32 {
    WHEEL.with(|w| SIGN.with(|g| {
        let (mut w, mut g) = (w.borrow_mut(), g.borrow_mut());
        if !may() { w.last = None; w.speed = 0.0; g.snap(icon); return w.deg; }
        let now = Instant::now();
        let gap = w.last.replace(now).map_or(f32::MAX, |t| (now - t).as_secs_f32());
        // (the page was shut meanwhile, or this is its first picture: nothing to finish)
        if g.rest.is_empty() || gap > 1.0 && (g.moves() || icon != ARROW) { g.snap(icon); }
        g.step(icon, if gap == f32::MAX { 0.0 } else { gap.min(0.05) });
        let turn = if matches!(g.way, Way::Bend | Way::Spin) { Turn::Fast } else { turn };
        step(&mut w, match turn { Turn::No => 0.0, Turn::Slow => SLOW, Turn::Fast => FAST }, if gap == f32::MAX { 0.0 } else { gap })
    }))
}

/// a round shape with soft scallops, `r` to their tips
fn edge(cx: f32, cy: f32, r: f32, deg: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    let n = 240;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let q = r * (0.94 + 0.06 * (a * LOBES).cos());
        let (sn, cs) = (a + deg.to_radians()).sin_cos();
        if i == 0 { b.move_to(cx + q * cs, cy + q * sn) } else { b.line_to(cx + q * cs, cy + q * sn) }
    }
    b.close();
    b.finish()
}

#[allow(clippy::too_many_arguments)]
fn put(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, fill: Color, ink: Color, deg: f32, s: f32) {
    if let Some(path) = edge(cx * s, cy * s, r * s, deg) {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color(fill);
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    let px = r * 0.96;
    let mut rest = |pm: &mut PixmapMut, icon: &str, k: f32| {
        if k <= 0.02 { return; }
        let mut col = ink;
        col.set_alpha(ink.alpha() * k);
        if icon == "check" { strokes(pm, cx * s, cy * s, px * k * s, 0.0, 0.0, col); } else { crate::cc::glyph_f(p, pm, icon, cx, cy, px * k, col, s, true); }
    };
    SIGN.with(|g| {
        let g = g.borrow();
        if g.way == Way::Rest {
            if g.swap < 0.5 { rest(pm, g.old, 1.0 - soft(g.swap * 2.0)) } else { rest(pm, g.rest, soft(g.swap * 2.0 - 1.0)) }
        } else if g.rest == "check" { strokes(pm, cx * s, cy * s, px * s, soft(g.m), g.deg, ink); }
        else {
            // (another sign makes room for the arrow)
            let m = soft(g.m);
            rest(pm, g.rest, 1.0 - m * 2.0);
            if m > 0.5 { let mut col = ink; col.set_alpha(ink.alpha() * (m * 2.0 - 1.0)); strokes(pm, cx * s, cy * s, px * (m * 2.0 - 1.0) * s, 1.0, g.deg, col); }
        }
    });
}

/// a box of the picture, copied out (None: not all of it is in the picture)
fn cut(data: &[u8], pw: usize, at: [usize; 4]) -> Option<Vec<u8>> {
    let [x, y, w, h] = at;
    if x + w > pw || data.len() < (y + h) * pw * 4 { return None; }
    Some((y..y + h).flat_map(|r| data[(r * pw + x) * 4..(r * pw + x + w) * 4].iter().copied()).collect())
}
fn lay(data: &mut [u8], pw: usize, at: [usize; 4], from: &[u8]) {
    let [x, y, w, _] = at;
    for (k, row) in from.chunks_exact(w * 4).enumerate() { let i = ((y + k) * pw + x) * 4; data[i..i + w * 4].copy_from_slice(row); }
}

/// the badge, drawn with its page (`whose`): its middle, `r` to its edge
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, whose: &'static str, cx: f32, cy: f32, r: f32, icon: &'static str, fill: Color, ink: Color, turn: Turn, s: f32) {
    let pw = pm.width() as usize;
    let (x0, y0) = (((cx - r) * s).floor() - 1.0, ((cy - r) * s).floor() - 1.0);
    let side = (2.0 * r * s).ceil() as usize + 3;
    let at = (x0 >= 0.0 && y0 >= 0.0).then_some([x0 as usize, y0 as usize, side, side]);
    let under = at.and_then(|at| cut(pm.data_mut(), pw, at));
    // (another page's badge: nothing of this one to finish)
    if WHOSE.with(|c| c.replace(whose)) != whose { SIGN.with(|g| g.borrow_mut().snap(icon)); }
    let deg = angle(turn, icon);
    put(p, pm, cx, cy, r, fill, ink, deg, s);
    let spot = at.zip(under).and_then(|(at, under)| Some(Spot { cx, cy, r, icon, fill, ink, turn, s, at, under, drawn: cut(pm.data_mut(), pw, at)? }));
    SPOT.with(|c| *c.borrow_mut() = spot);
}

/// The window's picture is done: whether the badge is on it whole, with nothing over it, and turns.
/// It's put where it is now (a page kept from before has it as it was then)
pub fn settle(p: &mut Painter, canvas: &mut [u8], pw: usize) -> bool {
    let whole = SPOT.with(|c| c.borrow().as_ref().is_some_and(|b| cut(canvas, pw, b.at).is_some_and(|now| now == b.drawn)));
    whole && turned(p, canvas, pw).is_some() && turning()
}
fn turning() -> bool { may() && (SPOT.with(|c| c.borrow().as_ref().is_some_and(|b| b.turn != Turn::No)) || WHEEL.with(|w| w.borrow().speed != 0.0) || SIGN.with(|g| g.borrow().moves())) }

/// the badge a moment later on a picture of the window: the box that changed (x, y, w, h, px).
/// None: it stands still
pub fn turned(p: &mut Painter, canvas: &mut [u8], pw: usize) -> Option<[usize; 4]> {
    SPOT.with(|c| {
        let c = c.borrow();
        let b = c.as_ref()?;
        let ph = canvas.len() / (pw * 4).max(1);
        if b.at[0] + b.at[2] > pw || b.at[1] + b.at[3] > ph { return None; }
        lay(canvas, pw, b.at, &b.under);
        let mut pm = PixmapMut::from_bytes(canvas, pw as u32, ph as u32)?;
        let deg = angle(b.turn, b.icon);
        put(p, &mut pm, b.cx, b.cy, b.r, b.fill, b.ink, deg, b.s);
        Some(b.at)
    })
}
/// the page painted once more, for something else (sky.rs): the badge stays the one that's shown
pub fn aside<T>(f: impl FnOnce() -> T) -> T {
    let kept = SPOT.with(|c| c.borrow_mut().take());
    let r = f();
    SPOT.with(|c| *c.borrow_mut() = kept);
    r
}
pub fn goes_on() -> bool { turning() }

#[cfg(test)]
mod tests {
    use super::*;

    /// it runs up to its speed and down again softly, and never jumps after a wait
    #[test]
    fn the_badge_never_jumps() {
        let mut w = Wheel { deg: 0.0, speed: 0.0, last: None };
        for goal in [SLOW, FAST, SLOW, 0.0] {
            for _ in 0..400 {
                let was = w.deg;
                let now = step(&mut w, goal, 0.016);
                assert!((now - was).rem_euclid(360.0) <= FAST * 0.016 + 0.01);
            }
            assert_eq!(w.speed, goal);
        }
        w.speed = SLOW;
        let was = w.deg;
        assert!((step(&mut w, SLOW, 30.0) - was).rem_euclid(360.0) <= SLOW * 0.05 + 0.01);
    }

    /// the tick becomes the arrow and the tick again, never jumping, and stands upright at the end
    #[test]
    fn the_sign_bends_spins_and_comes_to_rest() {
        let mut g = Sign { rest: "", old: "", swap: 1.0, way: Way::Rest, m: 0.0, deg: 0.0, spun: 0.0 };
        g.snap("check");
        assert!(!g.moves() && g.m == 0.0);
        // (looked for a moment only, a while, and with other answers)
        for (looks, answer) in [(1, "check"), (90, "check"), (133, "upgrade"), (200, "error"), (60, "check")] {
            let mut full = false;
            for i in 0..1000 {
                let (deg, m) = (g.deg, g.m);
                g.step(if i < looks { ARROW } else { answer }, 0.016);
                let by = (g.deg - deg).rem_euclid(360.0);
                assert!(by <= SPIN * 0.016 + 0.5 || by >= 359.0, "{by}");
                assert!((g.m - m).abs() < 0.08, "{} {}", g.m, m);
                full |= g.m == 1.0;
                if i > looks && !g.moves() { break; }
            }
            assert!(full && !g.moves() && g.rest == answer && g.m == 0.0 && g.deg == 0.0);
        }
        g.step("cloud_off", 0.016);
        assert!(g.moves() && g.old == "check");
        g.snap(ARROW);
        assert!(g.m == 1.0);
        // (all of it stays inside the badge)
        for i in 0..=20 { let (a, b) = (tick(i as f32 / 20.0), bow(i as f32 / 20.0)); assert!(a.0.hypot(a.1) < 10.0 && b.0.hypot(b.1) < 10.0); }
    }

    /// what it leaves is what was there: only its own box changes, and the box holds all of it
    #[test]
    fn only_its_box_changes() {
        let (r, side) = (46.0f32, 95.0f32);
        for deg in [0.0, 7.0, 18.0, 33.3] {
            let b = edge(100.0, 100.0, r, deg).unwrap().bounds();
            assert!(b.left() >= 100.0 - r - 0.01 && b.right() <= 100.0 + r + 0.01 && b.width() < side && b.height() < side);
        }
        let mut pic: Vec<u8> = (0..200 * 200 * 4).map(|i| (i % 251) as u8).collect();
        let was = pic.clone();
        let at = [50, 60, 95, 95];
        let under = cut(&pic, 200, at).unwrap();
        lay(&mut pic, 200, at, &vec![9; under.len()]);
        assert_ne!(pic, was);
        lay(&mut pic, 200, at, &under);
        assert_eq!(pic, was);
        assert!(cut(&pic, 200, [150, 0, 95, 95]).is_none());
    }
}
