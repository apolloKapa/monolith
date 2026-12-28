//! The Settings window changing its layout (or what's behind Islands): the new one opens out of the
//! place that was pressed, in a circle with a soft edge, over the old one as it was last drawn. With
//! Reduce motion the one fades into the other; with animations off it's there at once.

use crate::draw::{ms, Tween};
use std::time::{Duration, Instant};

/// how it goes: off gently, settling at the far corners
const WAY: [f32; 4] = [0.45, 0.05, 0.2, 1.0];
/// the circle's soft edge (logical)
const SOFT: f32 = 140.0;

pub struct Reveal {
    /// what the window looked like when it was last drawn, kept on the pages it can be changed from
    seen: Vec<u8>,
    key: String,
    from: Vec<u8>, at: (f32, f32), fade: bool, t: Tween,
    press: Option<((f32, f32), Instant)>,
}
impl Default for Reveal { fn default() -> Self { Reveal { seen: Vec::new(), key: String::new(), from: Vec::new(), at: (0.0, 0.0), fade: false, t: Tween::at(1.0), press: None } } }

impl Reveal {
    pub fn pressed(&mut self, x: f32, y: f32) { self.press = Some(((x, y), Instant::now())); }
    /// how much of the new one there is, 0 to 1
    pub fn k(&self) -> f32 { if self.from.is_empty() { 1.0 } else { self.t.now() } }

    /// the window is drawn on `canvas` (`w` wide, `s` its scale), looking as `key` says; `there`: it's
    /// open and stands still; `keep`: it can be changed from the page it's on. True: another frame
    pub fn frame(&mut self, canvas: &mut [u8], w: usize, s: f32, key: String, there: bool, keep: bool) -> bool {
        if !there { let press = self.press.take(); *self = Reveal { key, press, ..Default::default() }; return false; }
        if self.key != key {
            let was = std::mem::replace(&mut self.key, key);
            if !was.is_empty() && self.seen.len() == canvas.len() && crate::draw::animations_on() {
                self.from = std::mem::take(&mut self.seen);
                self.fade = crate::draw::reduced_motion();
                let mid = (w as f32 / 2.0, (canvas.len() / 4 / w.max(1)) as f32 / 2.0);
                // (by the keyboard: out of the middle)
                self.at = self.press.take().filter(|p| p.1.elapsed() < Duration::from_millis(1500)).map_or(mid, |p| (p.0.0 * s, p.0.1 * s));
                self.t = Tween::at(0.0);
                self.t.go(1.0, ms(if self.fade { 200.0 } else { 560.0 }), WAY);
            }
        }
        let going = !self.from.is_empty() && self.t.moving() && self.from.len() == canvas.len();
        if going { if self.fade { fade(&self.from, canvas, self.t.now()); } else { open(&self.from, canvas, w, self.at, self.t.now(), SOFT * s); } }
        else if !self.from.is_empty() { self.from = Vec::new(); }
        if keep { self.seen.clear(); self.seen.extend_from_slice(canvas); } else if !self.seen.is_empty() { self.seen = Vec::new(); }
        going
    }
}

/// `new` a `k`th of the way (0 to 256) in over `old`, onto `new` (a whole pixel in two goes)
fn mix(old: &[u8], new: &mut [u8], k: impl Fn(usize) -> u32) {
    for (i, (n, o)) in new.chunks_exact_mut(4).zip(old.chunks_exact(4)).enumerate() {
        let k = k(i).min(256);
        let (p, q) = (u32::from_ne_bytes([o[0], o[1], o[2], o[3]]), u32::from_ne_bytes([n[0], n[1], n[2], n[3]]));
        let ik = 256 - k;
        let lo = (((p & 0x00ff_00ff) * ik + (q & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff;
        let hi = (((p >> 8) & 0x00ff_00ff) * ik + ((q >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00;
        n.copy_from_slice(&(lo | hi).to_ne_bytes());
    }
}
fn fade(old: &[u8], canvas: &mut [u8], k: f32) { let k = (k * 256.0) as u32; mix(old, canvas, |_| k); }

/// the new picture in a circle round `at`, the old one outside it
fn open(old: &[u8], canvas: &mut [u8], w: usize, at: (f32, f32), k: f32, soft: f32) {
    let h = canvas.len() / 4 / w.max(1);
    let far = [(0.0, 0.0), (w as f32, 0.0), (0.0, h as f32), (w as f32, h as f32)].into_iter().map(|c: (f32, f32)| (c.0 - at.0).hypot(c.1 - at.1)).fold(0.0, f32::max);
    // (from nothing at all to past the farthest corner)
    let out = k * (far + soft);
    let inn = out - soft;
    for (y, row) in canvas.chunks_exact_mut(w * 4).enumerate() {
        let was = &old[y * w * 4..(y + 1) * w * 4];
        let dy = (y as f32 + 0.5 - at.1).abs();
        let half = |r: f32| if r > dy { (r * r - dy * dy).sqrt() } else { -1.0 };
        let (a, b) = (half(out), half(inn));
        if a < 0.0 { row.copy_from_slice(was); continue; }
        let px = |x: f32| x.clamp(0.0, w as f32) as usize;
        let (x0, x1) = (px((at.0 - a).floor()), px((at.0 + a).ceil()));
        row[..x0 * 4].copy_from_slice(&was[..x0 * 4]);
        row[x1 * 4..].copy_from_slice(&was[x1 * 4..]);
        // (the soft edge on both sides; between them all new)
        let (i0, i1) = if b > 0.0 { (px((at.0 - b).ceil()).clamp(x0, x1), px((at.0 + b).floor()).clamp(x0, x1)) } else { (x1, x1) };
        for (from, to) in [(x0, i0), (i1.max(i0), x1)] {
            mix(&was[from * 4..to * 4], &mut row[from * 4..to * 4], |i| {
                let d = (from as f32 + i as f32 + 0.5 - at.0).hypot(dy);
                let t = ((out - d) / soft).clamp(0.0, 1.0);
                (t * t * (3.0 - 2.0 * t) * 256.0) as u32
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_from_where_it_was_pressed_to_every_corner() {
        let (w, h) = (300usize, 200usize);
        let old = vec![0u8; w * h * 4];
        let at = |b: &[u8], x: usize, y: usize| b[(y * w + x) * 4];
        let go = |k: f32| { let mut c = vec![200u8; w * h * 4]; open(&old, &mut c, w, (250.0, 40.0), k, 60.0); c };
        assert!(go(0.0).iter().all(|b| *b == 0) && go(1.0).iter().all(|b| *b == 200));
        let c = go(0.5);
        assert!(at(&c, 250, 40) == 200 && at(&c, 0, 199) == 0);
        // (no pixel goes back, and none is brighter nearer the edge than further in)
        let mut last = go(0.0);
        for i in 1..=20 { let c = go(i as f32 / 20.0); assert!(c.iter().zip(&last).all(|(a, b)| a >= b)); last = c; }
        let c = go(0.6);
        for x in 1..=250 { assert!(at(&c, x, 40) >= at(&c, x - 1, 40), "{x}"); }
    }

    #[test]
    fn a_change_is_shown_only_on_an_open_window() {
        let (w, h) = (40usize, 30usize);
        let mut r = Reveal::default();
        let pic = |v: u8| vec![v; w * h * 4];
        assert!(!r.frame(&mut pic(10), w, 1.0, "a".into(), true, true), "the first picture is no change");
        r.pressed(5.0, 5.0);
        let mut c = pic(90);
        // (animations may be off where the tests run)
        if r.frame(&mut c, w, 1.0, "b".into(), true, true) {
            assert_eq!(c[(29 * w + 39) * 4], 10, "the far corner is still the old one");
            assert!(r.k() < 1.0);
        }
        assert!(!r.frame(&mut pic(90), w, 1.0, "c".into(), false, true), "it's closing");
        assert_eq!(r.k(), 1.0);
    }
}
