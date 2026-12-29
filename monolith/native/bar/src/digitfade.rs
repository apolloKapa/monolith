//! A clock's digits changing: the old one fades out as it rises a little, the new one fades in
//! from a little below. Every digital clock (the bar's, the widgets', the lock screen's, the mini
//! bars', the control center's) asks here for each place of its time as it draws it.
//!
//! Which clock is drawing is said first (`scope`): each keeps its own digits, so two clocks don't
//! take each other's change for their own. Without one (a preview in Settings, the widget editor)
//! nothing moves. While any digit is on its way, `moving()`: the surfaces showing clocks are drawn
//! again each frame until it's done.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

thread_local! {
    static SCOPE: Cell<Option<u64>> = const { Cell::new(None) };
    /// each clock's places: what it shows, what it showed, since when it changed
    static SLOTS: RefCell<HashMap<(u64, u32, usize), (char, char, Instant)>> = RefCell::new(HashMap::new());
    static LAST_CHANGE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// and each clock's own
    static LAST_OF: RefCell<HashMap<u64, Instant>> = RefCell::new(HashMap::new());
}

/// the clock about to be drawn (None: a still picture, nothing fades)
pub fn scope(id: Option<u64>) { SCOPE.with(|s| s.set(id)); }

/// one for each kind of surface, so their numbers never meet: the bar's (by bar), a widget (by its
/// place in the list), the lock screen's (screen and widget), the mini bars', the side panel's,
/// the control center's
pub fn bar(i: usize) -> u64 { (1 << 40) | i as u64 }
pub fn widget(i: usize) -> u64 { (2 << 40) | i as u64 }
pub fn lock(screen: &str, i: usize) -> u64 {
    let h = screen.bytes().fold(5381u64, |h, b| h.wrapping_mul(33) ^ b as u64) & 0xff_ffff;
    (3 << 40) | (h << 12) | i as u64
}
pub fn mini(i: usize) -> u64 { (4 << 40) | i as u64 }
pub fn panel(i: usize) -> u64 { (5 << 40) | i as u64 }
pub const HUB: u64 = 6 << 40;

/// every clock of one kind (`HUB`, or `lock("", 0)` for all the lock screen's) let go: shown again
/// later, it starts as it is then, not with a change from what it showed last time
pub fn forget(kind: u64) { SLOTS.with(|m| m.borrow_mut().retain(|k, _| k.0 >> 40 != kind >> 40)); }

/// `f` run with no clock being drawn (what it draws stays still), then the clock as it was
pub fn scoped<T>(id: Option<u64>, f: impl FnOnce() -> T) -> T {
    let was = SCOPE.with(|s| s.replace(id));
    let r = f();
    SCOPE.with(|s| s.set(was));
    r
}

/// how long a digit takes to change (seconds; 0 with animations off)
pub fn dur() -> f32 { if crate::draw::animations_on() { crate::draw::ms(420.0) } else { 0.0 } }

/// the character `ch` drawn at place `idx` of part `tag` of the clock being drawn: None when it's
/// settled, else what it was and how far along the change is (0 … 1)
pub fn step(tag: u32, idx: usize, ch: char) -> Option<(char, f32)> {
    // (a clock drawing its change itself (dots, flaps, a glitch): what's being recorded can't be
    // drawn again from text alone)
    if SCOPE.with(|s| s.get()).is_some() { REC.with(|r| if let Some(r) = r.borrow_mut().as_mut() { r.other = true; }); }
    step_in(tag, idx, ch)
}

fn step_in(tag: u32, idx: usize, ch: char) -> Option<(char, f32)> {
    let id = SCOPE.with(|s| s.get())?;
    let d = dur();
    SLOTS.with(|m| {
        let mut m = m.borrow_mut();
        let now = Instant::now();
        // (seen for the first time: as it is, no change to show)
        let e = m.entry((id, tag, idx)).or_insert((ch, ch, now - std::time::Duration::from_secs(60)));
        if e.0 != ch {
            *e = (ch, e.0, now);
            LAST_CHANGE.with(|l| l.set(Some(now)));
            LAST_OF.with(|l| l.borrow_mut().insert(id, now));
        }
        if d <= 0.0 || e.1 == e.0 { return None; }
        let u = e.2.elapsed().as_secs_f32() / d;
        (u < 1.0).then_some((e.1, u.max(0.0)))
    })
}

/// a digit on its way somewhere: another frame wanted
pub fn moving() -> bool {
    let d = dur();
    d > 0.0 && LAST_CHANGE.with(|l| l.get()).is_some_and(|t| t.elapsed().as_secs_f32() < d)
}

/// a digit of this one clock on its way. A clock on the desktop went by `moving`: the bar's seconds
/// changing, it was drawn 70 times a second all day, though its own digits change once a minute
pub fn moving_in(id: u64) -> bool {
    let d = dur();
    d > 0.0 && LAST_OF.with(|l| l.borrow().get(&id).is_some_and(|t| t.elapsed().as_secs_f32() < d))
}

/// eased: quick at first, gentle at the end
pub fn ease(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); 1.0 - (1.0 - u) * (1.0 - u) * (1.0 - u) }

/// how the two show at `u`: (old one's alpha, its lift as a share of the size, new one's alpha,
/// how far below it still is). The old one is gone by about two thirds of the way, the new one
/// starts at a third: they cross in the middle
pub fn fade(u: f32) -> (f32, f32, f32, f32) {
    let out = ease((u / 0.66).min(1.0));
    let inn = ease(((u - 0.3) / 0.7).max(0.0));
    (1.0 - out, out * 0.22, inn, (1.0 - inn) * 0.22)
}

/// `off` of its way (a share of its size, as `fade` gives it) in px, no more than there's `room` for:
/// with none left under a clock as tall as its widget, the new digits came up from outside it, cut off
pub fn way(off: f32, size: f32, room: f32) -> f32 { off * size.min(room.max(0.0) / 0.22) }

/// a colour's alpha times `a`
pub fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// `s` drawn as `Painter::text_k` would, each changed character fading as it changes; where it
/// ends (as text_k)
#[allow(clippy::too_many_arguments)]
pub fn text_k(p: &mut crate::draw::Painter, pm: &mut tiny_skia::PixmapMut, tag: u32, s: &str, x: f32, mid: f32, px: f32, col: tiny_skia::Color, k: u8) -> f32 {
    let Some(scope) = SCOPE.with(|c| c.get()) else { return p.text_k(pm, s, x, mid, px, col, k) };
    // (recording the picture without its digits: each place's change noted, nothing drawn; the
    // call kept, to be drawn over that picture, now and on each frame of the change)
    let base = REC.with(|r| r.borrow().as_ref().is_some_and(|r| r.base));
    if base {
        let mut cx = x;
        for (i, ch) in s.chars().enumerate() {
            let _ = step_in(tag, i, ch);
            let mut b = [0u8; 4];
            cx += p.width_k(ch.encode_utf8(&mut b), px, k);
        }
        REC.with(|r| if let Some(r) = r.borrow_mut().as_mut() { r.calls.push(Call { scope, tag, s: s.to_string(), x, mid, px, col, k, end: cx }); });
        return cx;
    }
    each(p, tag, s, x, px, k, &mut |p, now, cx, dy, a| p.text_k(pm, now, cx, mid + dy, px, if a < 1.0 { alpha(col, a) } else { col }, k))
}
/// a clock's digits one by one, those on their way too: `draw` gets the digit, where it goes, how
/// far above or below its line and how much of it is there, and says where it ended
#[allow(clippy::too_many_arguments)]
pub fn each(p: &mut crate::draw::Painter, tag: u32, s: &str, x: f32, px: f32, k: u8, draw: &mut dyn FnMut(&mut crate::draw::Painter, &str, f32, f32, f32) -> f32) -> f32 {
    let mut cx = x;
    for (i, ch) in s.chars().enumerate() {
        let mut b = [0u8; 4];
        let now = &*ch.encode_utf8(&mut b);
        match step(tag, i, ch) {
            None => { cx = draw(p, now, cx, 0.0, 1.0); }
            Some((was, u)) => {
                let (oa, olift, na, ndrop) = fade(u);
                let mut b2 = [0u8; 4];
                if oa > 0.0 { draw(p, was.encode_utf8(&mut b2), cx, -olift * px, oa); }
                // (the new one's room taken as it is, whatever it shows yet)
                let end = cx + p.width_k(now, px, k);
                if na > 0.0 { draw(p, now, cx, ndrop * px, na); }
                cx = end;
            }
        }
    }
    cx
}

/// one clock text drawn while recording (text_k's arguments, where it ended)
#[derive(Clone)]
pub struct Call { scope: u64, tag: u32, s: String, x: f32, mid: f32, px: f32, col: tiny_skia::Color, k: u8, end: f32 }

/// a picture's clock texts, drawn apart from it (#43: a bar's seconds changing drew the whole bar
/// again for each frame of the 420 ms change, about 25 a second; now only the digits' corner)
#[derive(Clone, Default)]
pub struct Rec { pub calls: Vec<Call>, /// a clock that draws its change itself: not drawn from these alone
    pub other: bool, base: bool,
    /// the bar's visualiser, likewise: how to draw it for given levels, and the box it's in (px)
    pub vis: Vec<(VisDraw, (f32, f32, f32, f32))> }

/// a visualiser drawn for the levels it's given
pub type VisDraw = std::rc::Rc<dyn Fn(&mut tiny_skia::PixmapMut, &[f32])>;

/// pictures being recorded apart: what draws fast-changing parts asks, to note itself instead
pub fn recording() -> bool { REC.with(|r| r.borrow().as_ref().is_some_and(|r| r.base)) }
/// a visualiser noted, to be drawn over the picture with each new set of levels
pub fn note_vis(f: VisDraw, rect: (f32, f32, f32, f32)) { REC.with(|r| if let Some(r) = r.borrow_mut().as_mut() { r.vis.push((f, rect)); }); }

thread_local! {
    static REC: RefCell<Option<Rec>> = const { RefCell::new(None) };
}

/// from here, the clock texts drawn are noted and left out of the picture (drawn after with `replay`)
pub fn record() { REC.with(|r| *r.borrow_mut() = Some(Rec { base: true, ..Default::default() })); }
/// what was noted since `record`
pub fn recorded() -> Rec { REC.with(|r| r.borrow_mut().take()).unwrap_or_default() }

impl Rec {
    /// the texts drawn, each as its clock shows it now (a change on its way: that far along)
    pub fn replay(&self, p: &mut crate::draw::Painter, pm: &mut tiny_skia::PixmapMut, levels: &[f32]) {
        for (f, _) in &self.vis { f(pm, levels); }
        for c in &self.calls { scoped(Some(c.scope), || { text_k(p, pm, c.tag, &c.s, c.x, c.mid, c.px, c.col, c.k); }); }
    }
    /// every box that changes from frame to frame: the digits' reach and each visualiser's box
    pub fn areas(&self, w: u32, h: u32) -> Vec<(u32, u32, u32, u32)> {
        let cl = |v: f32, m: u32| v.clamp(0.0, m as f32);
        let mut out: Vec<(u32, u32, u32, u32)> = self.reach(w, h).into_iter().collect();
        for (_, (x0, y0, x1, y1)) in &self.vis {
            let b = (cl(x0.floor(), w) as u32, cl(y0.floor(), h) as u32, cl(x1.ceil(), w) as u32, cl(y1.ceil(), h) as u32);
            if b.2 > b.0 && b.3 > b.1 { out.push(b); }
        }
        out
    }
    /// the pixels they can reach, whatever they show (a digit rising out or coming up from below
    /// included): x0, y0, x1, y1 inside `w`×`h`; None with no texts
    pub fn reach(&self, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        let mut r: Option<(f32, f32, f32, f32)> = None;
        for c in &self.calls {
            // (a glyph's ink: up to about its size above and below the middle with the lift, a
            // little past its advance on both sides)
            let (x0, x1) = (c.x - c.px * 0.25 - 2.0, c.end + c.px * 0.25 + 2.0);
            let (y0, y1) = (c.mid - c.px - 2.0, c.mid + c.px + 2.0);
            r = Some(match r { None => (x0, y0, x1, y1), Some(o) => (o.0.min(x0), o.1.min(y0), o.2.max(x1), o.3.max(y1)) });
        }
        let (x0, y0, x1, y1) = r?;
        let cl = |v: f32, m: u32| v.clamp(0.0, m as f32);
        let (x0, y0, x1, y1) = (cl(x0.floor(), w) as u32, cl(y0.floor(), h) as u32, cl(x1.ceil(), w) as u32, cl(y1.ceil(), h) as u32);
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
    }
}

#[cfg(test)]
mod rec_test {
    use super::*;
    /// a picture recorded without its digits and drawn with them is the picture drawn at once, on
    /// every frame of a change; and the digits stay inside their reach
    #[test]
    fn digits_apart_are_the_same_picture() {
        let mut p = crate::draw::Painter::new();
        let (w, h) = (220u32, 48u32);
        let col = tiny_skia::Color::from_rgba8(230, 230, 240, 255);
        let draw = |p: &mut crate::draw::Painter, pm: &mut tiny_skia::PixmapMut, t: &str| {
            pm.fill(tiny_skia::Color::from_rgba8(20, 20, 30, 255));
            scope(Some(bar(7)));
            text_k(p, pm, 0, t, 40.0, 24.0, 22.0, col, 3);
            scope(None);
        };
        let mut whole = tiny_skia::Pixmap::new(w, h).unwrap();
        draw(&mut p, &mut whole.as_mut(), "09:30:36");
        // (the next second: recorded apart, then drawn together)
        let mut base = tiny_skia::Pixmap::new(w, h).unwrap();
        record();
        draw(&mut p, &mut base.as_mut(), "09:30:37");
        let rec = recorded();
        assert_eq!(rec.calls.len(), 1);
        assert!(!rec.other);
        let plain = base.clone();
        let mut apart = base.clone();
        rec.replay(&mut p, &mut apart.as_mut(), &[]);
        // (the same, drawn at once by a second clock that saw the same change at the same time)
        let mut at_once = tiny_skia::Pixmap::new(w, h).unwrap();
        at_once.fill(tiny_skia::Color::from_rgba8(20, 20, 30, 255));
        scope(Some(bar(7)));
        text_k(&mut p, &mut at_once.as_mut(), 0, "09:30:37", 40.0, 24.0, 22.0, col, 3);
        scope(None);
        let differ = apart.data().iter().zip(at_once.data()).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
        assert!(differ < 8, "{differ} bytes differ");
        let (x0, y0, x1, y1) = rec.reach(w, h).unwrap();
        for y in 0..h { for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if apart.data()[i..i + 4] != plain.data()[i..i + 4] { assert!(x >= x0 && x < x1 && y >= y0 && y < y1, "ink at {x},{y} outside {x0},{y0}..{x1},{y1}"); }
        } }
    }
}

/// the Dot clocks' own change, for one dot of a digit's grid at (`row`, `col`): the old digit's dots
/// that go drop down and shrink away, the new one's pop in row by row from the top (each a little
/// after the one before it along its row), a touch too big, then settle. None: not drawn (yet);
/// else (size as a share of a dot's, drop in dots, alpha)
pub fn dot(was_on: bool, now_on: bool, row: usize, col: usize, u: f32) -> Option<(f32, f32, f32)> {
    if was_on && now_on { return Some((1.0, 0.0, 1.0)); }
    let delay = row as f32 * 0.06 + col as f32 * 0.025;
    let v = ((u - delay) / 0.5).clamp(0.0, 1.0);
    if was_on {
        let e = ease(v);
        return (e < 1.0).then_some((1.0 - 0.7 * e, 0.9 * e, 1.0 - e));
    }
    if now_on {
        if v <= 0.0 { return None; }
        let size = if v < 0.7 { 1.18 * ease(v / 0.7) } else { 1.18 - 0.18 * ((v - 0.7) / 0.3) };
        return Some((size, 0.0, (v * 3.0).min(1.0)));
    }
    None
}

/// the Cyberpunk clocks' own change, at `u`: which to show (true: the new one), the slices the
/// picture is cut into (each one's shift, as a share of the size, for `bands` bands from the top),
/// and how far its colours split. The old and the new flicker in turn, torn sideways, then it locks
pub fn glitch(u: f32, seed: u32, bands: usize) -> (bool, Vec<f32>, f32) {
    let u = u.clamp(0.0, 1.0);
    // (a different jolt every 40th of the change)
    let tick = (u * 24.0) as u32;
    let rnd = |n: u32| { let mut x = seed.wrapping_mul(2654435761) ^ n.wrapping_mul(2246822519) ^ tick.wrapping_mul(3266489917); x ^= x >> 15; x = x.wrapping_mul(668265263); x ^= x >> 13; (x & 0xffff) as f32 / 65535.0 };
    let show_new = u > 0.62 || (u > 0.15 && rnd(99) > 0.55 - u * 0.5);
    let strength = if u < 0.75 { 1.0 } else { (1.0 - u) / 0.25 };
    let shifts = (0..bands).map(|b| { let r = rnd(b as u32); if r > 0.55 { (rnd(b as u32 + 50) - 0.5) * 0.5 * strength } else { 0.0 } }).collect();
    (show_new, shifts, 0.08 * strength)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_change_is_seen_once_then_settles() {
        super::scope(Some(super::bar(7)));
        assert!(super::step(0, 0, '1').is_none());
        // (the same again: nothing)
        assert!(super::step(0, 0, '1').is_none());
        let changed = super::step(0, 0, '2');
        if super::dur() > 0.0 { let (was, u) = changed.expect("changing"); assert_eq!(was, '1'); assert!(u < 0.2); }
        // (another clock's place of the same name is its own)
        super::scope(Some(super::bar(8)));
        assert!(super::step(0, 0, '5').is_none());
        super::scope(None);
        assert!(super::step(0, 0, '9').is_none());
    }

    #[test]
    fn the_fade_crosses_and_lands() {
        let (oa, _, na, _) = super::fade(0.0);
        assert!(oa > 0.99 && na < 0.01);
        let (oa, _, na, nd) = super::fade(1.0);
        assert!(oa < 0.01 && na > 0.99 && nd.abs() < 0.001);
    }
}
