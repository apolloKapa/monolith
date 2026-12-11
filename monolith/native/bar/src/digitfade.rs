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

/// a colour's alpha times `a`
pub fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// `s` drawn as `Painter::text_k` would, each changed character fading as it changes; where it
/// ends (as text_k)
#[allow(clippy::too_many_arguments)]
pub fn text_k(p: &mut crate::draw::Painter, pm: &mut tiny_skia::PixmapMut, tag: u32, s: &str, x: f32, mid: f32, px: f32, col: tiny_skia::Color, k: u8) -> f32 {
    if SCOPE.with(|c| c.get()).is_none() { return p.text_k(pm, s, x, mid, px, col, k); }
    let mut cx = x;
    for (i, ch) in s.chars().enumerate() {
        let mut b = [0u8; 4];
        let now = &*ch.encode_utf8(&mut b);
        match step(tag, i, ch) {
            None => { cx = p.text_k(pm, now, cx, mid, px, col, k); }
            Some((was, u)) => {
                let (oa, olift, na, ndrop) = fade(u);
                let mut b2 = [0u8; 4];
                if oa > 0.0 { p.text_k(pm, was.encode_utf8(&mut b2), cx, mid - olift * px, px, alpha(col, oa), k); }
                // (the new one's room taken as it is, whatever it shows yet)
                let end = cx + p.width_k(now, px, k);
                if na > 0.0 { p.text_k(pm, now, cx, mid + ndrop * px, px, alpha(col, na), k); }
                cx = end;
            }
        }
    }
    cx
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
