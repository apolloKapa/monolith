//! What a list or a grid does when what's in it changes, as you type in the launcher: what stays
//! glides to its new place, what's gone fades out, what's new comes in after it, and the light
//! under the chosen row glides along (as the Riel look has it: riel.rs). The list draws itself as
//! it will be at rest, on a layer of its own; here that picture is taken apart into its rows and
//! put together again with each of them where it is on its way.
//! Only for a menu that's open (`live`): a preview of one in Settings is drawn as it is.

use crate::draw::{ms, Tween, SPRINGY, STANDARD};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapMut};

/// one row (or tile) of the picture: whose it is, and its box in it (px)
#[derive(Clone, Copy)]
pub struct Item { pub key: u64, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

/// on its way: how far from its place still, how solid; it waits a moment for the others to leave
struct Way { dx: Tween, dy: Tween, a: Tween, from: Instant }
/// leaving: its picture, and where its middle was
struct Gone { key: u64, pic: Pixmap, x: f32, y: f32, a: Tween }

#[derive(Default)]
struct Ways {
    sig: Option<u64>,
    /// as it was last drawn at rest, and each row's box there, where it really was and how solid
    last: Option<Pixmap>, seen: Vec<(Item, f32, f32, f32)>,
    ways: HashMap<u64, Way>, gone: Vec<Gone>, moving: bool,
    /// the light under the chosen row: where it is, how much it shows; whether the drawing before had it
    light: Option<(Tween, Tween)>, lit: bool,
}

thread_local! {
    static WAYS: RefCell<Ways> = RefCell::new(Ways::default());
    /// 0: a preview, nothing kept; 1: an open menu; 2: its picture for its opening, all in place
    static LIVE: Cell<u8> = const { Cell::new(0) };
}

/// the open menu's list is being drawn while this lives
pub struct Live;
impl Drop for Live { fn drop(&mut self) { LIVE.with(|c| c.set(0)); } }
pub fn live(still: bool) -> Live { LIVE.with(|c| c.set(if still { 2 } else { 1 })); WAYS.with(|w| {
    let mut w = w.borrow_mut();
    w.moving = false;
    if !std::mem::take(&mut w.lit) { w.light = None; }
}); Live }
/// something is on its way: another frame
pub fn moving() -> bool { WAYS.with(|w| w.borrow().moving) }
/// a menu opened or closed: nothing of the one before
pub fn clear() { WAYS.with(|w| *w.borrow_mut() = Ways::default()); }

/// whose row it is: the same as long as it shows the same (`kind`: a tile and a row aren't one)
pub fn key(kind: &str, parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in std::iter::once(&kind).chain(parts) { for b in p.bytes().chain([0x1f]) { h = (h ^ b as u64).wrapping_mul(0x100000001b3); } }
    h
}
/// an entry of a list as a row of it
pub fn entry(kind: &str, e: &crate::launcher::Entry) -> u64 { key(kind, &[&e.id, &e.name, &e.sub, &e.icon]) }

/// where the light under the chosen row is (its place in the list, px), on its way to `to`; how
/// much of it shows (a grid had none: it comes in with the rows)
pub fn light(to: f32) -> (f32, f32) {
    let mode = LIVE.with(|c| c.get());
    if mode == 0 { return (to, 1.0); }
    WAYS.with(|w| {
        let mut w = w.borrow_mut();
        w.lit = true;
        let first = w.sig.is_none();
        let (t, a) = w.light.get_or_insert_with(|| (Tween::at(to), Tween::at(first as u8 as f32)));
        if mode == 2 { (*t, *a) = (Tween::at(to), Tween::at(1.0)); } else { t.go(to, ms(300.0), SPRINGY); a.go(1.0, ms(220.0), STANDARD); }
        let (now, on) = ((t.now(), a.now()), t.moving() || a.moving());
        w.moving |= on;
        now
    })
}

/// `pic`, the list as it is at rest, with its rows where they are on their way. `whole`: the rows
/// in it, in order (`items`: those that show)
pub fn lay(pic: &mut Pixmap, items: &[Item], whole: impl Iterator<Item = u64>) {
    let mode = LIVE.with(|c| c.get());
    if mode == 0 { return; }
    WAYS.with(|w| {
        let w = &mut *w.borrow_mut();
        let sig = whole.fold(0x9E3779B97F4A7C15u64, |a, k| a.rotate_left(5) ^ k);
        if w.sig != Some(sig) { w.change(sig, items, mode == 2 || !crate::draw::animations_on()); }
        // (what's drawn now is what the next change starts from)
        match &mut w.last {
            Some(l) if l.width() == pic.width() && l.height() == pic.height() => l.data_mut().copy_from_slice(pic.data()),
            l => *l = Some(pic.clone()),
        }
        w.seen.clear();
        w.gone.retain(|g| g.a.moving());
        if w.ways.is_empty() && w.gone.is_empty() { w.seen.extend(items.iter().map(|i| (*i, i.x, i.y, 1.0))); return; }
        let Ways { last, seen, ways, gone, .. } = w;
        let Some(src) = last.as_ref() else { return };
        pic.data_mut().fill(0);
        let mut pm = pic.as_mut();
        for g in gone.iter() { let a = g.a.now(); part(&mut pm, &g.pic, (0.0, 0.0, g.pic.width() as f32, g.pic.height() as f32), g.x, g.y, 0.92 + 0.08 * a, a); }
        for i in items {
            let (mut dx, mut dy, mut a) = (0.0, 0.0, 1.0);
            if let Some(way) = ways.get_mut(&i.key) {
                if Instant::now() >= way.from { way.a.go(1.0, ms(200.0), STANDARD); way.dx.go(0.0, ms(420.0), SPRINGY); way.dy.go(0.0, ms(420.0), SPRINGY); }
                (dx, dy, a) = (way.dx.now(), way.dy.now(), way.a.now());
                if a >= 1.0 && !way.dx.moving() && !way.dy.moving() && !way.a.moving() && dx == 0.0 && dy == 0.0 { ways.remove(&i.key); }
            }
            part(&mut pm, src, (i.x, i.y, i.w, i.h), i.x + dx + i.w / 2.0, i.y + dy + i.h / 2.0, 0.94 + 0.06 * a.min(1.0), a);
            seen.push((*i, i.x + dx, i.y + dy, a));
        }
        ways.retain(|k, _| items.iter().any(|i| i.key == *k));
        w.moving |= !w.ways.is_empty() || !w.gone.is_empty();
    });
}

impl Ways {
    /// what's in it is another: who stays goes on from where it is, who's gone leaves, who's new comes
    fn change(&mut self, sig: u64, items: &[Item], still: bool) {
        let first = self.sig.is_none();
        self.sig = Some(sig);
        self.ways.clear();
        let mut old = std::mem::take(&mut self.seen);
        if first || still { self.gone.clear(); return; }
        let now = Instant::now();
        let mut new = 0;
        for i in items {
            let way = match old.iter().position(|o| o.0.key == i.key) {
                Some(at) => { let o = old.swap_remove(at); Way { dx: Tween::at(o.1 - i.x), dy: Tween::at(o.2 - i.y), a: Tween::at(o.3), from: now } }
                None => { new += 1; Way { dx: Tween::at(0.0), dy: Tween::at(i.h * 0.25), a: Tween::at(0.0), from: now + Duration::from_secs_f32(ms(70.0 + 14.0 * (new.min(9) - 1) as f32)) } }
            };
            self.ways.insert(i.key, way);
        }
        self.gone.retain(|g| !items.iter().any(|i| i.key == g.key));
        for (i, x, y, a) in old {
            let Some(pic) = self.last.as_ref().and_then(|l| cut(l, &i)) else { continue };
            // (cut to what's in the picture: its middle is that part's)
            let (w, h) = (pic.width() as f32, pic.height() as f32);
            let (cx, cy) = (x + i.x.max(0.0) - i.x + w / 2.0, y + i.y.max(0.0) - i.y + h / 2.0);
            let mut t = Tween::at(a);
            t.go(0.0, ms(120.0), crate::draw::OUT_CUBIC);
            self.gone.push(Gone { key: i.key, pic, x: cx, y: cy, a: t });
        }
        let n = self.gone.len();
        if n > 80 { self.gone.drain(..n - 80); }
    }
}

/// a row's own part of the picture
fn cut(src: &Pixmap, i: &Item) -> Option<Pixmap> {
    let (x0, y0) = ((i.x.floor() as i32).max(0), (i.y.floor() as i32).max(0));
    let (x1, y1) = (((i.x + i.w).ceil() as i32).min(src.width() as i32), ((i.y + i.h).ceil() as i32).min(src.height() as i32));
    if x1 <= x0 || y1 <= y0 { return None; }
    let (w, sw) = ((x1 - x0) as usize * 4, src.width() as usize * 4);
    let mut out = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
    for (n, row) in out.data_mut().chunks_exact_mut(w).enumerate() { let at = (y0 as usize + n) * sw + x0 as usize * 4; row.copy_from_slice(&src.data()[at..at + w]); }
    Some(out)
}

/// the part (x, y, w, h) of `src` laid with its middle at (cx, cy), `k` times its size, `a` solid
fn part(pm: &mut PixmapMut, src: &Pixmap, r: (f32, f32, f32, f32), cx: f32, cy: f32, k: f32, a: f32) {
    if a <= 0.004 || k <= 0.01 { return; }
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (rx0, ry0) = ((r.0.floor() as i32).max(0), (r.1.floor() as i32).max(0));
    let (rx1, ry1) = (((r.0 + r.2).ceil() as i32).min(sw), ((r.1 + r.3).ceil() as i32).min(sh));
    if rx1 <= rx0 || ry1 <= ry0 { return; }
    // (from a place here to its place there)
    let (mx, my) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let (px, py) = |x: f32, y: f32| -> (f32, f32) { (cx + (x - mx) * k, cy + (y - my) * k) }(rx0 as f32, ry0 as f32);
    let (qx, qy) = (cx + (rx1 as f32 - mx) * k, cy + (ry1 as f32 - my) * k);
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let (ax, ay, bx, by) = ((px.floor() as i32).max(0), (py.floor() as i32).max(0), (qx.ceil() as i32).min(dw), (qy.ceil() as i32).min(dh));
    if bx <= ax || by <= ay { return; }
    let al = (a.clamp(0.0, 1.0) * 256.0) as u32;
    let at = |d: i32, c: f32, m: f32, lo: i32, hi: i32| -> (usize, usize, u32) {
        let f = ((((d as f32 + 0.5 - c) / k + m - 0.5) * 256.0) as i64).clamp((lo as i64) << 8, ((hi - 1) as i64) << 8);
        let i = (f >> 8) as i32;
        (i as usize, (i + 1).min(hi - 1) as usize, (f & 255) as u32)
    };
    let cols: Vec<(usize, usize, u32)> = (ax..bx).map(|x| at(x, cx, mx, rx0, rx1)).collect();
    let (row, sd) = (sw as usize * 4, src.data());
    let dd = pm.data_mut();
    for y in ay..by {
        let (r0, r1, fy) = at(y, cy, my, ry0, ry1);
        let (l0, l1) = (&sd[r0 * row..][..row], &sd[r1 * row..][..row]);
        let d = &mut dd[(y as usize * dw as usize + ax as usize) * 4..][..cols.len() * 4];
        for (o, &(c0, c1, fx)) in d.chunks_exact_mut(4).zip(&cols) {
            let mix = |b: usize| {
                let t = l0[c0 * 4 + b] as u32 * (256 - fx) + l0[c1 * 4 + b] as u32 * fx;
                let u = l1[c0 * 4 + b] as u32 * (256 - fx) + l1[c1 * 4 + b] as u32 * fx;
                (((t * (256 - fy) + u * fy) >> 16) * al) >> 8
            };
            let sa = mix(3);
            if sa == 0 { continue; }
            for (b, v) in o.iter_mut().enumerate() { *v = (mix(b) + *v as u32 * (255 - sa) / 255).min(255) as u8; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draw(keys: &[u64]) -> (Pixmap, Vec<Item>) {
        let mut p = Pixmap::new(40, 80).unwrap();
        let items: Vec<Item> = keys.iter().enumerate().map(|(n, k)| Item { key: *k, x: 0.0, y: n as f32 * 20.0, w: 40.0, h: 20.0 }).collect();
        for i in &items { for y in i.y as usize..(i.y + i.h) as usize { p.data_mut()[y * 160..(y + 1) * 160].fill(i.key as u8 * 40 + 60); } }
        (p, items)
    }
    /// typed: who stays starts where it was, who's new isn't there yet, who's gone still is; at
    /// rest it's the very picture the list drew, and nothing asks for more frames
    #[test]
    fn rows_go_their_ways_and_come_to_rest() {
        if !crate::draw::animations_on() { return; }
        clear();
        let _l = live(false);
        let (mut a, i) = draw(&[1, 2, 3]);
        let was = a.clone();
        lay(&mut a, &i, [1u64, 2, 3].into_iter());
        assert!(a.data() == was.data() && !moving(), "the first one is just there");
        let (mut b, i) = draw(&[3, 4]);
        let rest = b.clone();
        lay(&mut b, &i, [3u64, 4].into_iter());
        assert!(moving());
        let at = |p: &Pixmap, y: usize| p.data()[y * 160 + 80];
        assert!(at(&b, 50).abs_diff(180) < 25, "the third row is still down there: {}", at(&b, 50));
        assert!(at(&b, 30) < 190 && at(&b, 10) > 50, "the others fade where they were");
        std::thread::sleep(Duration::from_secs_f32(ms(700.0)));
        let (mut c, i) = draw(&[3, 4]);
        lay(&mut c, &i, [3u64, 4].into_iter());
        std::thread::sleep(Duration::from_secs_f32(ms(500.0)));
        let (mut c, i) = draw(&[3, 4]);
        let _l = live(false);
        lay(&mut c, &i, [3u64, 4].into_iter());
        let _l = live(false);
        let (mut c, _) = { drop(c); draw(&[3, 4]) };
        lay(&mut c, &i, [3u64, 4].into_iter());
        assert!(!moving() && c.data() == rest.data());
        clear();
    }
    /// a preview in Settings leaves the open menu's rows alone
    #[test]
    fn a_preview_moves_nothing() {
        let (mut a, i) = draw(&[7]);
        lay(&mut a, &i, [7u64].into_iter());
        WAYS.with(|w| assert!(w.borrow().sig.is_none()));
        assert_eq!(light(33.0), (33.0, 1.0));
    }
}
