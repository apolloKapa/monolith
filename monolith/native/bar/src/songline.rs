//! A song's line, the same everywhere it shows (the widgets, the control center, the Media page, the
//! player card, the bar's peek): a string. While the song plays the played part lies slack and runs
//! as a wave; paused, it's pulled taut: the waves draw out longer and it quivers flat; played on, it
//! springs back into itself. How the string lies goes by the clock alone, so every line of the same
//! player moves as one, however often each is drawn.

use std::sync::Mutex;

use tiny_skia::{Color, LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::Painter;

/// whose song: the shell's (widgets, menus), or the player the dock and the bar follow
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Of { Shell = 0, Dock = 1 }

/// playing or not, since when (the shell's clock, s), how high the wave was then (0..1), how fast
/// what turns with it turned then (1: its playing speed)
#[derive(Clone, Copy)]
struct Side { playing: bool, since: f64, from: f32, speed: f32 }
static SIDES: Mutex<[Side; 2]> = Mutex::new([Side { playing: false, since: -9.0, from: 0.0, speed: 0.0 }; 2]);
/// how far what turns with each has come, up to when it last started or stopped (in seconds at
/// its playing speed)
static SPUN: Mutex<[f64; 2]> = Mutex::new([0.0; 2]);
/// a record takes this long to come up to its speed, and to run down to a stop (s)
const UP: f32 = 1.2;
pub const DOWN: f32 = 1.8;
/// a song gone back to its start: its line runs back there in this long (s)
const BACK: f32 = 0.55;
/// how far ahead of the song its line was shown as it went back (a part of the line), and when
static AHEAD: Mutex<[(f32, f64); 2]> = Mutex::new([(0.0, -9.0); 2]);
/// a song started over: its record is wound back a turn in this long, then plays on (s)
const WIND: f64 = 1.0;
/// how far each record has been wound back: up to `since` (turns, and how fast it went then, turns
/// a second), and how far it's to come from there
#[derive(Clone, Copy)]
struct Wound { at: f64, speed: f64, by: f64, since: f64 }
static WOUND: Mutex<[Wound; 2]> = Mutex::new([Wound { at: 0.0, speed: 0.0, by: 0.0, since: -9.0 }; 2]);
/// what comes out with the playing (the Record look's disc) takes this long, out or back (s)
const OUT: f32 = 0.38;

/// how long the string takes to come to rest (s)
const SETTLE: f32 = 1.1;

/// how it lies `t` s after it was let go or pulled: how high its waves are (below 0: the other way
/// up, as a plucked string) and how long they are (1: as while it plays)
fn lies(playing: bool, t: f32, from: f32, bounce: f32) -> (f32, f32) {
    if t >= SETTLE { return (playing as u8 as f32, 1.0); }
    let t = t.max(0.0);
    // (to nothing by SETTLE, not only nearly)
    let end = 1.0 - (t / SETTLE).powi(4);
    if playing {
        let swing = (-t / 0.2).exp() * end;
        (1.0 - (1.0 - from) * swing * crate::draw::lerp_f(1.0, (t * 13.0).cos(), bounce), 1.0 + 1.6 * swing)
    } else {
        let swing = (-t / 0.24).exp() * end;
        (from * swing * crate::draw::lerp_f(1.0, (t * 21.0).cos(), bounce), 1.0 + 1.8 * (1.0 - (-t / 0.2).exp()))
    }
}
fn since(s: &Side) -> f32 { ((crate::draw::clock() - s.since) as f32) * crate::draw::anim_speed().max(0.05) }
fn now(of: Of) -> (f32, f32) {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if !crate::draw::animations_on() { return (s.playing as u8 as f32, 1.0); }
    lies(s.playing, since(&s), s.from, crate::draw::intensity().min(1.0))
}

/// the player started or stopped (said each time it's known; the same as before: nothing)
pub fn set(of: Of, playing: bool) {
    let high = now(of).0.clamp(0.0, 1.0);
    let mut g = SIDES.lock().unwrap_or_else(|e| e.into_inner());
    let s = &mut g[of as usize];
    if s.playing != playing {
        let now = crate::draw::clock();
        let (come, speed) = turning_at(s, now);
        SPUN.lock().unwrap_or_else(|e| e.into_inner())[of as usize] += come;
        *s = Side { playing, since: now, from: high, speed };
    }
}
/// what turns with the song, `t` s after it started or stopped, turning at `v` then: how far it has
/// come since (s at its playing speed) and how fast it turns. As a real record: up to its speed as
/// it starts, down to a stop as it's paused; `k` how fast the shell's animations go (0: at once)
fn turned(playing: bool, t: f64, v: f32, k: f32) -> (f64, f32) {
    let (goal, over) = if playing { (1.0, UP) } else { (0.0, DOWN) };
    if k <= 0.0 { return (t * goal, goal as f32); }
    let over = (over / k) as f64;
    let left = 1.0 - (t / over).clamp(0.0, 1.0);
    let off = v as f64 - goal;
    (t * goal + off * over / 3.0 * (1.0 - left.powi(3)), (goal + off * left * left) as f32)
}
fn turning_at(s: &Side, now: f64) -> (f64, f32) {
    turned(s.playing, (now - s.since).max(0.0), s.speed, if crate::draw::animations_on() { crate::draw::anim_speed().max(0.05) } else { 0.0 })
}
/// how far what turns with the song (a record) has come in all (s at its playing speed): it runs up
/// as the song starts, goes on while it plays, and runs down as it's paused
pub fn spun(of: Of) -> f64 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    SPUN.lock().unwrap_or_else(|e| e.into_inner())[of as usize] + turning_at(&s, crate::draw::clock()).0
}
/// how fast it turns now: 1 its playing speed, 0 it stands
pub fn speed(of: Of) -> f32 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    turning_at(&s, crate::draw::clock()).1
}

/// the song's place is `now` (s, of how many), and was `was` a moment ago: gone back (the button
/// pressed, another song), its line runs back there from where it was shown instead of jumping
/// `same`: it's the same song. Back at its start (the button pressed, or it plays again), its
/// record is wound back too
pub fn placed(of: Of, was: (f64, f64), now: (f64, f64), same: bool) -> bool {
    let wound = same && started_over(was.0, now.0) && wind(of);
    let part = |(at, len): (f64, f64)| if len > 0.0 { (at / len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let shown = (part(was) + ahead(of)).min(1.0);
    let off = shown - part(now);
    if was.0 - now.0 < 1.2 || off < 0.01 || !crate::draw::animations_on() || crate::draw::still() { return wound; }
    AHEAD.lock().unwrap_or_else(|e| e.into_inner())[of as usize] = (off, crate::draw::clock());
    true
}
/// from `was` to `now` (s) in the same song: it began again (its place is told a moment late, up to
/// a look of the shell's at the player)
fn started_over(was: f64, now: f64) -> bool { was - now >= 1.2 && now < 3.0 }
/// how far a record is wound back `t` s after that began (turns), and how fast it goes (turns a
/// second): out of what it did before and to a stop at the end, no jolt at either
fn winds(w: &Wound, t: f64) -> (f64, f64) {
    let k = (t / WIND).clamp(0.0, 1.0);
    (w.at + w.by * k * k * (3.0 - 2.0 * k) + w.speed * WIND * k * (1.0 - k) * (1.0 - k),
     w.by * 6.0 * k * (1.0 - k) / WIND + w.speed * (1.0 - k) * (1.0 - 3.0 * k))
}
fn winding_for(w: &Wound) -> f64 { (crate::draw::clock() - w.since).max(0.0) * crate::draw::anim_speed().max(0.05) as f64 }
/// the record wound back from now (pressed again on its way: a turn more, from where it is)
fn wind(of: Of) -> bool {
    if !crate::draw::animations_on() || crate::draw::still() || crate::draw::motion().reduced { return false; }
    let mut g = WOUND.lock().unwrap_or_else(|e| e.into_inner());
    let w = &mut g[of as usize];
    let (at, speed) = winds(w, winding_for(w));
    // (to a whole turn: a record that stands stands as it did)
    *w = Wound { at, speed, by: (w.at + w.by + 1.0) - at, since: crate::draw::clock() };
    true
}
/// how far the song's records have been wound back in all (turns; a whole number at rest): taken
/// off how far each has turned
pub fn wound(of: Of) -> f64 {
    let w = WOUND.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if crate::draw::animations_on() { winds(&w, winding_for(&w)).0 } else { w.at + w.by }
}
/// they're being wound back now
pub fn winding(of: Of) -> bool {
    let w = WOUND.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    crate::draw::animations_on() && winding_for(&w) < WIND
}
/// how far the black record (island::record_disc) has turned, in s at its speed: once round in
/// 1.8, and wound back twice round (it turns fast: once is hardly seen)
pub fn record(of: Of) -> f64 { spun(of) - wound(of) * 2.0 * 1.8 }

/// how much of the way back is left, `t` s after it set off: 1 all of it, 0 there. It eases off and in
fn left(t: f32) -> f32 {
    let k = (t / BACK).clamp(0.0, 1.0);
    1.0 - if k < 0.5 { 4.0 * k * k * k } else { 1.0 - (2.0 - 2.0 * k).powi(3) / 2.0 }
}
/// how far ahead of the song its line is still shown (a part of the line): 0 but on its way back
pub fn ahead(of: Of) -> f32 {
    let (off, since) = AHEAD.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if off <= 0.0 || !crate::draw::animations_on() { return 0.0; }
    off * left((crate::draw::clock() - since) as f32 * crate::draw::anim_speed().max(0.05))
}
/// the line is on its way back now
pub fn going_back(of: Of) -> bool { ahead(of) > 0.0 }
/// where the song is shown (s): where it is (`at`), or on the way back there
pub fn shown(of: Of, at: f64, len: f64) -> f64 { if len > 0.0 { (at + ahead(of) as f64 * len).min(len) } else { at } }
/// how far out what comes with the playing is, `t` s after it started or stopped: 0 in, 1 out
fn out_at(playing: bool, t: f32) -> f32 {
    let k = (t / OUT).clamp(0.0, 1.0);
    let e = 1.0 - (1.0 - k).powi(3);
    if playing { e } else { 1.0 - e }
}
/// how far out what comes with the playing is now (the Record look's disc): 0 in, 1 out
pub fn out(of: Of) -> f32 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if !crate::draw::animations_on() { return s.playing as u8 as f32; }
    out_at(s.playing, since(&s))
}
/// it's on its way out or back now
pub fn sliding(of: Of) -> bool {
    if !crate::draw::animations_on() { return false; }
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    since(&s) < OUT + 0.05
}
/// the line moves by itself now (running, or coming to rest): more pictures of it wanted
pub fn moves(of: Of) -> bool {
    if !crate::draw::animations_on() { return false; }
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    s.playing || since(&s) < SETTLE + 0.05 || going_back(of)
}
/// how much of its way to rest is left: 1 while it plays, 0 at rest
pub fn slack(of: Of) -> f32 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if s.playing { 1.0 } else if !crate::draw::animations_on() { 0.0 } else { (1.0 - since(&s) / SETTLE).clamp(0.0, 1.0) }
}
/// the same for the lines that only wave with Wavy lines on (all of them run back)
pub fn waves(of: Of) -> bool { (crate::draw::look().wavy && moves(of)) || going_back(of) }

/// once round in 2.2 s, by the clock
fn phase() -> f32 { if crate::draw::still() { 0.0 } else { (crate::draw::clock() % 2.2) as f32 * std::f32::consts::TAU / 2.2 } }

/// the played part (canvas pixels): from `x` for `len`, `amp` high while it plays, `kk` a wave's
/// length over a whole turn, `thick`; flat at both ends
#[allow(clippy::too_many_arguments)]
pub fn played(pm: &mut PixmapMut, of: Of, x: f32, mid: f32, len: f32, amp: f32, kk: f32, thick: f32, col: Color) {
    if len < 1.0 { return; }
    let (high, long) = now(of);
    let (amp, kk) = (amp * high, kk * long);
    let mut pb = PathBuilder::new();
    pb.move_to(x + (thick / 2.0).min(len), mid);
    if amp.abs() > 0.05 {
        let (ease, ph) = (kk * 1.6, phase());
        let mut i = thick / 2.0;
        while i < len {
            let t = (i / ease).min((len - i) / ease).clamp(0.0, 1.0);
            pb.line_to(x + i, mid + amp * t * t * (3.0 - 2.0 * t) * (i / kk + ph).sin());
            i += 1.0;
        }
    }
    pb.line_to(x + len, mid);
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(&path, &paint, &Stroke { width: thick, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
}

/// a whole line (logical): the played part as the string (flat with Wavy lines off), the rest after it
#[allow(clippy::too_many_arguments)]
pub fn line(pm: &mut PixmapMut, of: Of, x: f32, mid: f32, w: f32, frac: f32, thick: f32, s: f32, col: Color, track: Color) {
    let at = w * frac.clamp(0.0, 1.0);
    let from = (at - thick / 2.0).max(0.0);
    if w - from > thick { Painter::pill_plain(pm, (x + from) * s, (mid - thick / 2.0) * s, (w - from) * s, thick * s, thick / 2.0 * s, track); }
    played(pm, of, x * s, mid * s, at * s, if crate::draw::look().wavy { thick * 0.8 * s } else { 0.0 }, 6.4 * s, thick * s, col);
}

/// a thin line with a head (logical): the played part, a wave `amp` high and `wave` long with Wavy
/// lines on (pulled flat when paused, as every line), a dot `head` in radius where the song is, a
/// little of nothing after it, then the rest straight
#[allow(clippy::too_many_arguments)]
pub fn thin(pm: &mut PixmapMut, of: Of, x: f32, mid: f32, w: f32, frac: f32, thick: f32, amp: f32, wave: f32, head: f32, s: f32, col: Color, track: Color) {
    let at = (w * frac.clamp(0.0, 1.0)).max(head).min(w - head.min(w / 2.0));
    let after = at + head + 3.0;
    if w - after > thick { Painter::pill_plain(pm, (x + after) * s, (mid - thick / 2.0) * s, (w - after) * s, thick * s, thick / 2.0 * s, track); }
    played(pm, of, x * s, mid * s, (at - head * 0.5).max(0.0) * s, if crate::draw::look().wavy { amp * s } else { 0.0 }, wave / std::f32::consts::TAU * s, thick * s, col);
    Painter::pill_plain(pm, (x + at - head) * s, (mid - head) * s, 2.0 * head * s, 2.0 * head * s, head * s, col);
}

/// the same with a round knob and its halo at the song's place (`grow`: under the pointer or held)
#[allow(clippy::too_many_arguments)]
pub fn slider(pm: &mut PixmapMut, of: Of, x: f32, mid: f32, w: f32, frac: f32, s: f32, tone: Color, track: Color, grow: f32) {
    line(pm, of, x, mid, w, frac, 4.0, s, tone, track);
    let fx = x + w * frac.clamp(0.0, 1.0);
    let mut halo = tone;
    halo.set_alpha(tone.alpha() * 0.22);
    for (d, c) in [(11.0 * grow + 8.0, halo), (11.0 * grow, tone)] { Painter::pill_plain(pm, (fx - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, c); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_record_runs_up_and_runs_down() {
        // (paused at full speed: slower and slower, never back, and it stands after DOWN)
        let (mut at, mut fast) = (0.0, 1.0);
        for i in 1..=40 {
            let (a, v) = turned(false, i as f64 * 0.05, 1.0, 1.0);
            assert!(a >= at && v <= fast && a - at < 0.0501, "{i}: {a} {v}");
            (at, fast) = (a, v);
        }
        assert_eq!(fast, 0.0);
        assert_eq!(turned(false, 60.0, 1.0, 1.0).0, at, "it stands where it stopped");
        assert!(at > 0.3 && at < DOWN as f64);
        // (started: from standing to its speed, then on at it)
        assert!(turned(true, 0.0, 0.0, 1.0) == (0.0, 0.0) && turned(true, 0.3, 0.0, 1.0).1 < 0.6);
        assert_eq!(turned(true, UP as f64, 0.0, 1.0).1, 1.0);
        assert!((turned(true, 9.0, 0.0, 1.0).0 - turned(true, 8.0, 0.0, 1.0).0 - 1.0).abs() < 1e-6);
        // (started again while it runs down: from the speed it has)
        let v = turned(false, 0.5, 1.0, 1.0).1;
        assert!((turned(true, 0.0, v, 1.0).1 - v).abs() < 1e-5);
        // (Animations off: at once)
        assert_eq!((turned(false, 3.0, 1.0, 0.0), turned(true, 3.0, 0.0, 0.0)), ((0.0, 0.0), (3.0, 1.0)));
    }
    /// a song started over: its record goes backwards a turn and plays on, with no jolt; pressed
    /// again on the way, it goes on back from there
    #[test]
    fn a_record_is_wound_back_and_plays_on() {
        let w = Wound { at: 3.0, speed: 0.0, by: 1.0, since: 0.0 };
        assert_eq!((winds(&w, 0.0), winds(&w, WIND), winds(&w, 99.0)), ((3.0, 0.0), (4.0, 0.0), (4.0, 0.0)));
        // (as it's seen, on a record at an eighth of a turn a second: forward, back, forward)
        let seen = |t: f64| t / 8.0 - winds(&w, t).0;
        let step = |t: f64| seen(t + 0.01) - seen(t);
        assert!(step(0.0) > 0.0 && step(WIND / 2.0) < -0.01 && step(WIND) > 0.0);
        let mut was = 3.0;
        for i in 1..=100 { let v = winds(&w, i as f64 * WIND / 100.0).0; assert!(v >= was && v - was < 0.016, "{i}"); was = v; }
        // (again half way: as fast as it went, and to a whole turn)
        let (at, speed) = winds(&w, 0.5);
        let again = Wound { at, speed, by: 5.0 - at, since: 0.0 };
        assert!((winds(&again, 0.0).1 - speed).abs() < 1e-9 && (winds(&again, 1e-4).0 - at - speed * 1e-4).abs() < 1e-6);
        assert_eq!(winds(&again, WIND).0, 5.0);
        // (the start of the same song, not a jump back inside it, nor the clock put right a little)
        assert!(started_over(100.0, 0.1) && started_over(2.0, 0.0) && !started_over(100.0, 60.0) && !started_over(0.9, 0.0));
    }
    #[test]
    fn the_line_runs_back_in_small_steps() {
        assert_eq!((left(0.0), left(BACK), left(9.0)), (1.0, 0.0, 0.0));
        let mut was = 1.0;
        for i in 1..=66 { let v = left(BACK * i as f32 / 66.0); assert!(v <= was && was - v < 0.05, "{i}"); was = v; }
    }
    #[test]
    fn the_string_sets_off_where_it_was_and_comes_to_rest() {
        // (paused: from as high as it was to flat, past it the other way on the way there)
        assert!((lies(false, 0.0, 1.0, 1.0).0 - 1.0).abs() < 1e-4);
        assert_eq!(lies(false, SETTLE, 1.0, 1.0).0, 0.0);
        assert!((0..100).any(|i| lies(false, i as f32 * 0.01, 1.0, 1.0).0 < -0.1), "it quivers");
        // (drawn out as it's pulled)
        assert!(lies(false, 0.4, 1.0, 1.0).1 > 2.0);
        // (played: from flat and long into itself, a little past)
        assert!(lies(true, 0.0, 0.0, 1.0).0.abs() < 1e-4 && lies(true, 0.0, 0.0, 1.0).1 > 2.5);
        assert!((0..100).any(|i| lies(true, i as f32 * 0.01, 0.0, 1.0).0 > 1.1), "it bounces");
        assert_eq!(lies(true, SETTLE, 0.0, 1.0), (1.0, 1.0));
        // (Reduce motion: no quiver, no bounce)
        assert!((0..100).all(|i| (0.0..=1.0).contains(&lies(false, i as f32 * 0.01, 1.0, 0.0).0) && lies(true, i as f32 * 0.01, 0.0, 0.0).0 <= 1.0));
    }
    #[test]
    fn what_comes_out_with_the_playing_goes_all_the_way_and_back() {
        assert_eq!(out_at(true, 0.0), 0.0);
        assert_eq!(out_at(true, OUT), 1.0);
        assert_eq!(out_at(false, 0.0), 1.0);
        assert_eq!(out_at(false, OUT * 3.0), 0.0);
        // (no step on the way)
        let mut was = 0.0;
        for i in 1..=100 { let v = out_at(true, OUT * i as f32 / 100.0); assert!(v >= was && v - was < 0.04); was = v; }
    }
    #[test]
    fn no_step_as_it_comes_to_rest() {
        for playing in [true, false] {
            let from = !playing as u8 as f32;
            let mut was = lies(playing, 0.0, from, 1.0).0;
            for i in 1..=600 { let v = lies(playing, i as f32 * 0.002, from, 1.0).0; assert!((v - was).abs() < 0.06, "{playing} {i}: {was} {v}"); was = v; }
        }
    }
}
