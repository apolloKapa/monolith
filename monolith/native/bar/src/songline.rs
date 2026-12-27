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

/// playing or not, since when (the shell's clock, s), how high the wave was then (0..1)
#[derive(Clone, Copy)]
struct Side { playing: bool, since: f64, from: f32 }
static SIDES: Mutex<[Side; 2]> = Mutex::new([Side { playing: false, since: -9.0, from: 0.0 }; 2]);
/// how long each has played in all, up to when it last started or stopped (s, by the shell's clock)
static SPUN: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);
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
        if s.playing { SPUN.lock().unwrap_or_else(|e| e.into_inner())[of as usize] += (now - s.since).max(0.0) as f32; }
        *s = Side { playing, since: now, from: high };
    }
}
/// how long it has played in all (s): it goes on while it plays and stands still while it doesn't.
/// What turns with the song (a disc) turns by this
pub fn spun(of: Of) -> f32 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    SPUN.lock().unwrap_or_else(|e| e.into_inner())[of as usize] + if s.playing { (crate::draw::clock() - s.since).max(0.0) as f32 } else { 0.0 }
}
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
    s.playing || since(&s) < SETTLE + 0.05
}
/// how much of its way to rest is left: 1 while it plays, 0 at rest
pub fn slack(of: Of) -> f32 {
    let s = SIDES.lock().unwrap_or_else(|e| e.into_inner())[of as usize];
    if s.playing { 1.0 } else if !crate::draw::animations_on() { 0.0 } else { (1.0 - since(&s) / SETTLE).clamp(0.0, 1.0) }
}
/// the same for the lines that only wave with Wavy lines on
pub fn waves(of: Of) -> bool { crate::draw::look().wavy && moves(of) }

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
