//! How the Network page of the newer control center (#120) moves. The page is drawn as it is now
//! (netpage.rs), and each card and row of it is a piece: when something on it changes (switched on or
//! off, joined, looked again, a row opened) the pieces glide from where they were to where they are,
//! what's new comes up one after another and what's gone fades. What turns or sweeps while it's
//! looking is put down as parts (hubart.rs), so the page itself stands still meanwhile.

use super::*;
use crate::draw::{curve, OUT_CUBIC, STANDARD};
use std::time::Instant;

/// a piece as it's drawn: its name, where it starts and how tall it is, how much of its top stays as
/// it is when it grows (none: all of it; a card with rows has only its head), whether it's in the list
#[derive(Clone)]
pub struct Piece { pub key: String, pub y: f32, pub h: f32, pub head: Option<f32>, pub inside: bool }
/// something that turns while it's `on`: whose, its icon, where, how big, its colour
#[derive(Clone)]
pub struct Spin { pub id: &'static str, pub icon: &'static str, pub cx: f32, pub cy: f32, pub px: f32, pub col: Color, pub on: bool }

#[derive(Default)]
struct Now { pieces: Vec<Piece>, knobs: Vec<[f32; 4]>, spins: Vec<Spin>, sweep: Option<([f32; 3], bool, Color)>, moving: bool }
struct Turn { angle: f32, at: Instant, on: bool, stop: Option<(Instant, f32, f32)> }
struct Go { t0: Instant, old: (crate::draw::Scratch, Vec<Piece>), wave: bool }
thread_local! {
    static NOW: std::cell::RefCell<Now> = std::cell::RefCell::new(Now::default());
    static TURNS: std::cell::RefCell<std::collections::HashMap<&'static str, Turn>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// what was shown last (the picture, its pieces), what the page said then, and the change on its way
    static LAST: std::cell::RefCell<Option<(crate::draw::Scratch, Vec<Piece>)>> = const { std::cell::RefCell::new(None) };
    static SAID: std::cell::RefCell<Option<Said>> = const { std::cell::RefCell::new(None) };
    static GO: std::cell::RefCell<Option<Go>> = const { std::cell::RefCell::new(None) };
}
/// what the page is about, so a change of it is seen (not each per cent of a signal)
#[derive(PartialEq, Clone, Debug)]
pub struct Said { pub tab: usize, pub at: (i32, i32, i32), pub words: String, pub on: usize, pub looking: bool }

pub fn forget() {
    NOW.with(|n| *n.borrow_mut() = Now::default());
    TURNS.with(|t| t.borrow_mut().clear());
    LAST.with(|l| *l.borrow_mut() = None);
    SAID.with(|l| *l.borrow_mut() = None);
    GO.with(|l| *l.borrow_mut() = None);
}
/// the page is about to be drawn
pub fn begin() { NOW.with(|n| *n.borrow_mut() = Now::default()); }
pub fn piece(key: impl Into<String>, y: f32, h: f32, head: Option<f32>, inside: bool) { NOW.with(|n| n.borrow_mut().pieces.push(Piece { key: key.into(), y, h, head, inside })); }
pub fn spin(s: Spin) { NOW.with(|n| n.borrow_mut().spins.push(s)); }
pub fn sweep(x: f32, y: f32, w: f32, on: bool, col: Color) { NOW.with(|n| n.borrow_mut().sweep = Some(([x, y, w], on, col))); }
fn num(t: &str) -> usize { t.bytes().fold(7usize, |k, b| k.wrapping_mul(31).wrapping_add(b as usize)) % 1_000_003 }
/// something on its way to `goal`: the page is drawn on till it's there
pub fn go(name: &str, goal: f32, ms: f32) -> f32 {
    let id = crate::draw::mid("hubnet", num(name));
    let v = art::glide(id, goal, ms);
    if (v - goal).abs() > 0.0005 { NOW.with(|n| n.borrow_mut().moving = true); }
    v
}
/// a switch whose knob slides over, growing as it comes on
pub fn flip(p: &mut Painter, pm: &mut PixmapMut, name: &str, x: f32, y: f32, on: bool, s: f32) {
    NOW.with(|n| n.borrow_mut().knobs.push([x - 1.0, y - 1.0, 54.0, 34.0]));
    let v = go(name, on as u8 as f32, 300.0);
    if v <= 0.001 || v >= 0.999 { toggle(p, pm, x, y, v > 0.5, s); return; }
    let (accent, control) = (p.colors.accent, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
    let (off, lit) = (p.colors.m("on_surface_variant", (160, 160, 160), 1.0), p.colors.m("on_primary", (0, 0, 0), 1.0));
    let mix = crate::draw::lerp;
    edged(pm, x, y, 52.0, 32.0, 16.0, s, mix(control, accent, v), alpha(mix(p.colors.text, accent, v), 0.45 + 0.55 * v));
    // (longest half way: it's pulled over)
    let d = 16.0 + 8.0 * v;
    let long = d + 9.0 * (v * std::f32::consts::PI).sin();
    let mid = 16.0 + 20.0 * v;
    Painter::pill(pm, (x + mid - long / 2.0) * s, (y + 16.0 - d / 2.0) * s, long * s, d * s, d / 2.0 * s, mix(off, lit, v));
    if v > 0.45 { glyph(p, pm, "check", x + mid, y + 16.0, 16.0 * (v - 0.45) / 0.55, alpha(accent, (v - 0.45) / 0.55), s); }
}

/// how far something that turns has got (degrees), and whether it still moves: off, it goes on to
/// the end of its round and rests upright
fn turned(id: &'static str, on: bool) -> (f32, bool) {
    if !art::moving_on() { return (0.0, false); }
    TURNS.with(|t| {
        let mut t = t.borrow_mut();
        let now = Instant::now();
        let e = t.entry(id).or_insert(Turn { angle: 0.0, at: now, on: false, stop: None });
        let dt = now.duration_since(e.at).as_secs_f32().min(0.1);
        e.at = now;
        if on { e.stop = None; e.angle = (e.angle + 300.0 * dt) % 360.0; }
        else if e.on { let end = if e.angle > 250.0 { 720.0 } else { 360.0 }; e.stop = Some((now, e.angle, end)); }
        e.on = on;
        if let Some((t0, a, b)) = e.stop {
            let k = t0.elapsed().as_secs_f32() / 0.7;
            if k >= 1.0 { e.stop = None; e.angle = 0.0; } else { e.angle = a + (b - a) * curve(OUT_CUBIC, k); }
        }
        (e.angle, on || e.stop.is_some())
    })
}
fn draw_spin(p: &mut Painter, pm: &mut PixmapMut, i: &Spin, dy: f32, a: f32, s: f32) {
    let (deg, _) = turned(i.id, i.on);
    crate::prefs::glyph_turn(p, pm, i.icon, i.cx, i.cy + dy, i.px, alpha(i.col, a), s, false, deg, 1.0);
}

thread_local! { /// where the switches were in what was shown last
    static KNOBS: std::cell::RefCell<Vec<[f32; 4]>> = const { std::cell::RefCell::new(Vec::new()) }; }
fn cover_knob(pm: &mut tiny_skia::Pixmap, b: [f32; 4], s: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let (x0, x1) = (((b[0] - 2.0) * s).max(0.0) as usize, (((b[0] + b[2] + 1.0) * s) as usize).min(w));
    for y in (b[1] * s).max(0.0) as usize..(((b[1] + b[3]) * s).max(0.0) as usize).min(h) {
        if x0 >= x1 { return; }
        let row = &mut pm.data_mut()[(y * w + x0) * 4..(y * w + x1) * 4];
        let px = [row[0], row[1], row[2], row[3]];
        for q in row.chunks_exact_mut(4) { q.copy_from_slice(&px); }
    }
}

const SPAN: f32 = 480.0;
/// a piece of `src` on `out`, `k` of it: from `y` on and `h` tall there (px), whatever it is in its own
/// picture: its foot stays at the foot, what's between is made longer or cut. Only between `clip`
#[allow(clippy::too_many_arguments)]
fn lay(out: &mut tiny_skia::Pixmap, src: &tiny_skia::Pixmap, pc: &Piece, s: f32, (x0, x1): (usize, usize), y: f32, h: f32, k: f32, clip: (f32, f32)) {
    if k <= 0.004 { return; }
    let (sy, sh) = ((pc.y * s).round() as isize, (pc.h * s).round() as isize);
    let (dy, dh) = ((y * s).round() as isize, (h * s).round() as isize);
    // (as tall as its corners are round: a row of them made longer would break its outline)
    let foot = ((if pc.head.is_some() { 12.0 } else { 16.0 } * s) as isize).min(sh / 2);
    // (what's put in between when it's made longer: its own ground, with its outline at both sides)
    let (plain, sides) = (sy + (5.0 * s) as isize, sy + sh.min((56.0 * s) as isize) / 2);
    let rim = ((2.0 + if pc.inside { 20.0 } else { 8.0 }) * s) as usize;
    let head = pc.head.map_or(sh - foot, |v| ((v * s) as isize).min(sh - foot));
    let (w, sh_all, oh_all) = (src.width() as usize, src.height() as isize, out.height() as isize);
    let a = (k.min(1.0) * 256.0) as u32;
    for r in 0..dh {
        let to = dy + r;
        if to < 0 || to >= oh_all || (to as f32) < clip.0 * s || (to as f32) >= clip.1 * s { continue; }
        let own = if r >= dh - foot { Some(sh - (dh - r)) } else if r < head { Some(r) } else { None };
        let from = own.map_or(plain, |r| sy + r);
        if from < 0 || from >= sh_all || sides < 0 || sides >= sh_all { continue; }
        let f = &src.data()[(from as usize * w + x0) * 4..(from as usize * w + x1) * 4];
        let row = to as usize * w;
        let t = &mut out.data_mut()[(row + x0) * 4..(row + x1) * 4];
        if own.is_none() && x1 - x0 > 2 * rim {
            let e = &src.data()[(sides as usize * w + x0) * 4..(sides as usize * w + x1) * 4];
            let n = t.len();
            for (i, (t, f)) in t.iter_mut().zip(f).enumerate() { let f = if i < rim * 4 || i >= n - rim * 4 { e[i] } else { *f }; *t = ((*t as u32 * (256 - a) + f as u32 * a) >> 8) as u8; }
        } else if a >= 256 { t.copy_from_slice(f); } else { for (t, f) in t.iter_mut().zip(f) { *t = ((*t as u32 * (256 - a) + *f as u32 * a) >> 8) as u8; } }
    }
}

/// the page (`layer`, as `said`) shown on `pm` in `view` (its left, top, width, height): as it is, or
/// on its way there from what was shown last. True while it's on its way
pub fn show(p: &mut Painter, pm: &mut PixmapMut, layer: crate::draw::Scratch, said: Said, (vx, vy, vw, vh): (f32, f32, f32, f32), s: f32) -> bool {
    let now = NOW.with(|n| std::mem::take(&mut *n.borrow_mut()));
    let old = SAID.with(|l| l.replace(Some(said.clone())));
    let alike = |a: &crate::draw::Scratch| a.width() == layer.width() && a.height() == layer.height();
    // (another page, another size, scrolled: nothing to glide from)
    let same = old.as_ref().is_some_and(|o| o.tab == said.tab && o.at == said.at);
    if !same || !art::moving_on() { GO.with(|g| *g.borrow_mut() = None); }
    else if let Some(o) = old.filter(|o| *o != said) {
        if let Some(mut l) = LAST.with(|l| l.borrow_mut().take()).filter(|l| alike(&l.0)) {
            // (its switches painted over with what's beside them: only the new one, sliding, is seen)
            KNOBS.with(|k| for b in k.borrow().iter() { cover_knob(&mut l.0, *b, s); });
            GO.with(|g| *g.borrow_mut() = Some(Go { t0: Instant::now(), old: l, wave: o.looking && !said.looking }));
        }
    }
    let (x0, x1) = ((((vx - 2.0) * s).max(0.0)) as usize, (((vx + vw + 2.0) * s) as usize).min(layer.width() as usize));
    let mut shifts: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut busy = false;
    let whole = GO.with(|g| {
        let mut g = g.borrow_mut();
        let go = g.as_ref()?;
        let ms = go.t0.elapsed().as_secs_f32() * 1000.0 * crate::draw::anim_speed().max(0.2);
        let (was, old) = (&go.old.0, &go.old.1);
        let fresh = |k: &str| !old.iter().any(|o| o.key == k);
        let news = now.pieces.iter().filter(|n| fresh(&n.key)).count().min(12);
        let end = SPAN.max(if news > 0 { 70.0 + 30.0 * news as f32 + 320.0 } else { 0.0 }).max(if go.wave { 34.0 * now.pieces.len().min(12) as f32 + 300.0 } else { 0.0 });
        if ms >= end || !alike(was) { *g = None; return None; }
        busy = true;
        let mut out = crate::draw::scratch(layer.width(), layer.height())?;
        out.data_mut().fill(0);
        let e = curve(STANDARD, (ms / SPAN).clamp(0.0, 1.0));
        let fade = curve(OUT_CUBIC, (ms / 280.0).clamp(0.0, 1.0));
        let all = (vy - 4.0, vy + vh + 4.0);
        // (the list as it is on its way: its rows stay in it)
        let list = |l: &[Piece]| l.iter().find(|n| n.key == "list").map(|n| (n.y, n.y + n.h));
        let bounds = match (list(old), list(&now.pieces)) { (Some(a), Some(b)) => Some((a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e)), (a, b) => b.or(a) };
        let clip = |n: &Piece| match bounds.filter(|_| n.inside) { Some(b) => (b.0.max(all.0), (b.1 - 6.0).min(all.1)), None => all };
        let mut cur = Vec::with_capacity(now.pieces.len());
        let gone = (1.0 - ms / 200.0).clamp(0.0, 1.0);
        let left = |n: &&Piece| !now.pieces.iter().any(|x| x.key == n.key);
        for n in old.iter().filter(left).filter(|n| !n.inside) { lay(&mut out, was, &Piece { head: None, ..n.clone() }, s, (x0, x1), n.y - 8.0 * (1.0 - gone), n.h, gone, clip(n)); }
        // (a whole list that's new comes with its rows in it)
        let whole = fresh("list");
        let (mut i, mut row) = (0usize, 0usize);
        for n in &now.pieces {
            if whole && n.key == "list" { let k = curve(OUT_CUBIC, ((ms - 90.0) / 360.0).clamp(0.0, 1.0)); lay(&mut out, &layer, n, s, (x0, x1), n.y + 20.0 * (1.0 - k), n.h, k, all); shifts.push((n.y, n.y + n.h, 20.0 * (1.0 - k), k)); cur.push(n.clone()); continue; }
            let was_at = old.iter().find(|o| o.key == n.key);
            let (mut y, h, k) = match was_at {
                Some(o) => (o.y + (n.y - o.y) * e, o.h + (n.h - o.h) * e, 1.0),
                None => { let k = curve(OUT_CUBIC, ((ms - 70.0 - 30.0 * i.min(12) as f32) / 320.0).clamp(0.0, 1.0)); i += 1; (n.y + 20.0 * (1.0 - k), n.h, k) }
            };
            // (looked again: a small wave goes down the list)
            if go.wave && n.inside && was_at.is_some() { let q = ((ms - 34.0 * row.min(12) as f32) / 300.0).clamp(0.0, 1.0); y -= 5.0 * (q * std::f32::consts::PI).sin(); }
            if n.inside { row += 1; }
            if let Some(o) = was_at { if fade < 1.0 { lay(&mut out, was, o, s, (x0, x1), y, h, 1.0, clip(n)); } }
            let k = if was_at.is_some() { fade } else { k };
            lay(&mut out, &layer, n, s, (x0, x1), y, h, k, clip(n));
            // (a switch isn't blended with what it was: its own knob slides)
            if was_at.is_some() && k < 1.0 { for b in now.knobs.iter().filter(|b| b[1] >= n.y - 1.0 && b[1] < n.y + n.h) {
                let at = Piece { key: String::new(), y: b[1], h: b[3], head: None, inside: false };
                lay(&mut out, &layer, &at, s, (((b[0] * s) as usize).max(x0), (((b[0] + b[2]) * s) as usize).min(x1)), b[1] + y - n.y, b[3], 1.0, clip(n));
            } }
            shifts.push((n.y, n.y + n.h, y - n.y, if was_at.is_some() { 1.0 } else { k }));
            cur.push(Piece { y, h, ..n.clone() });
            // (the list's own old rows fade in it, under the new)
            if n.key == "list" { for o in old.iter().filter(left).filter(|o| o.inside) { lay(&mut out, was, o, s, (x0, x1), o.y - 8.0 * (1.0 - gone), o.h, gone, clip(o)); } }
        }
        Some((out, cur))
    });
    let (shown, pieces) = match whole { Some(t) => t, None => (layer, now.pieces.clone()) };
    // (what turns: on its way with its piece, or a part of its own once the page is at rest)
    let inside = |y0: f32, y1: f32| y0 >= vy + 1.0 && y1 <= vy + vh - 1.0;
    crate::draw::blit_clip(pm, &shown, (vx - 2.0) * s, vy * s, (vw + 4.0) * s, vh * s);
    for i in now.spins {
        let r = i.px * 0.8;
        if !inside(i.cy - r, i.cy + r) { continue; }
        if busy { let (dy, a) = shifts.iter().rev().find(|t| i.cy >= t.0 && i.cy < t.1).map_or((0.0, 1.0), |t| (t.2, t.3)); draw_spin(p, pm, &i, dy, a, s); continue; }
        art::put([i.cx - r, i.cy - r, 2.0 * r, 2.0 * r], 16, { let i = i.clone(); move || turned(i.id, i.on).1 }, move |p, pm, s| draw_spin(p, pm, &i, 0.0, 1.0, s));
    }
    if let Some(([x, y, w], on, col)) = now.sweep.filter(|t| !busy && inside(t.0[1], t.0[1] + 3.0)) {
        // (a light going back and forth while it looks)
        let id = crate::draw::mid("hubsweep", 0);
        art::put([x, y, w, 2.0], 16, move || on && art::moving_on() || art::on_way(id), move |_, pm, s| {
            let v = art::glide(id, on as u8 as f32, 350.0);
            if v < 0.01 { return; }
            let q = 0.5 - 0.5 * (crate::draw::clock() as f32 % 3600.0 * 2.6).cos();
            let long = w * 0.34;
            let from = x + (w - long) * q;
            for j in 0..5 { let c = j as f32 * long * 0.1; Painter::pill_plain(pm, (from + c) * s, y * s, (long - 2.0 * c) * s, 2.0 * s, s, alpha(col, 0.26 * v)); }
        });
    }
    KNOBS.with(|k| *k.borrow_mut() = now.knobs.iter().map(|b| { let dy = shifts.iter().rev().find(|t| b[1] + 9.0 >= t.0 && b[1] + 9.0 < t.1).map_or(0.0, |t| t.2); [b[0], b[1] + dy, b[2], b[3]] }).collect());
    LAST.with(|l| *l.borrow_mut() = Some((shown, pieces)));
    busy || now.moving
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a piece made taller keeps its head and its foot; one cut shorter too
    #[test]
    fn a_piece_keeps_its_head_and_foot() {
        let mut src = tiny_skia::Pixmap::new(4, 40).unwrap();
        for y in 0..40 { for x in 0..4 { let o = (y * 4 + x) * 4; src.data_mut()[o..o + 4].copy_from_slice(&[y as u8 + 1, 0, 0, 255]); } }
        let pc = Piece { key: "a".into(), y: 4.0, h: 30.0, head: None, inside: false };
        for h in [50usize, 30, 18] {
            let mut out = tiny_skia::Pixmap::new(4, 80).unwrap();
            lay(&mut out, &src, &pc, 1.0, (0, 4), 10.0, h as f32, 1.0, (0.0, 80.0));
            let at = |y: usize| out.data()[y * 16];
            assert_eq!((at(9), at(10), at(10 + h - 1), at(10 + h)), (0, 5, 34, 0), "{h}");
        }
    }
    /// half of a piece over another is half of each
    #[test]
    fn half_way_is_half_of_each() {
        let mut a = tiny_skia::Pixmap::new(2, 20).unwrap();
        a.data_mut().fill(200);
        let pc = Piece { key: "a".into(), y: 0.0, h: 20.0, head: None, inside: false };
        let mut out = tiny_skia::Pixmap::new(2, 20).unwrap();
        lay(&mut out, &a, &pc, 1.0, (0, 2), 0.0, 20.0, 0.5, (0.0, 20.0));
        assert!(out.data().iter().all(|b| *b == 100));
    }
}
