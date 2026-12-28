//! What moves behind Settings' pieces (Islands): stars that shine and dim and now and then one that
//! falls, over the desert or the forest, or rain in the forest.
//!
//! The drawing behind stays the one that's kept. While nothing else on the window moves, only the
//! boxes of what changed are drawn: the page is painted once more, over nothing (`Sky::page`), so
//! what's behind it can change without painting it again, and the pictures handed to the screen are
//! used again, with only those boxes put into them.

use std::cell::{Cell, RefCell};
use tiny_skia::PixmapMut;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode { #[default] Still, Stars, Rain }

pub fn mode(v: &serde_json::Value, sand: bool) -> Mode {
    match v["menus"][if sand { "desertSky" } else { "forestSky" }].as_str() { Some("stars") => Mode::Stars, Some("rain") if !sand => Mode::Rain, _ => Mode::Still }
}

/// one thing in the sky: where it is, in the picture's pixels (its box: left, top, right, bottom)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Thing { at: [i32; 4], what: What, a: f32, grey: u8 }
#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    /// its middle, its size, and the glow round a big one (0: none)
    Star { x: f32, y: f32, r: f32, glow: f32 },
    /// from its tail to its head, how wide; `low`: fading out between these two heights (over the
    /// dunes and the trees); `moon`: not across it (its middle and size)
    Line { from: (f32, f32), to: (f32, f32), w: f32, low: (f32, f32), moon: (f32, f32, f32), head: f32 },
}

/// the drawing is 1440 by 810: how it lies on this window (prefisl::covers)
#[derive(Clone, Copy)]
pub struct Place { pub k: f32, pub x: f32, pub y: f32, pub w: usize, pub h: usize, pub sand: bool, pub light: bool }

/// the moon over the forest (prefisl::forest)
const MOON: (f32, f32, f32) = (420.0, 210.0, 60.0);
/// how often one falls, at most two to a turn (seconds)
const TURN: f64 = 4.4;
const DROPS: usize = 180;

/// the same number for the same thing each time, 0 to 1
fn chance(n: u64, salt: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0xD1B5_4A32_D192_ED03);
    x ^= x >> 31; x = x.wrapping_mul(0x94D0_49BB_1331_11EB); x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// seconds, as exact after a week as at first
pub fn now() -> f64 { static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); T.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() + 60.0 }

/// the falling ones of this moment: when each began, how long it takes, its number
fn falling(t: f64) -> impl Iterator<Item = (f64, f64, u64)> {
    let turn = (t / TURN) as u64;
    [turn.saturating_sub(1), turn].into_iter().flat_map(move |n| (0..2u64).filter_map(move |i| {
        let id = n * 2 + i;
        // (one each turn, a second one in every fourth)
        if i == 1 && chance(id, 7) > 0.25 { return None; }
        let from = n as f64 * TURN + chance(id, 1) as f64 * (TURN - 1.0);
        let long = 0.75 + chance(id, 2) as f64 * 0.45;
        Some((from, long, id))
    })).filter(move |(from, long, _)| t >= *from && t < from + long)
}

/// how long till the next one has to be drawn, in ms: a falling one and rain as they move, stars a
/// little change at a time
pub fn step(mode: Mode, t: f64) -> u64 {
    if mode == Mode::Rain { return 13; }
    if falling(t).next().is_some() { return 7; }
    // (not past the moment the next one begins)
    let turn = (t / TURN) as u64;
    let next = [turn, turn + 1].into_iter().flat_map(|n| [n * 2, n * 2 + 1]).filter(|id| id % 2 == 0 || chance(*id, 7) <= 0.25)
        .map(|id| (id / 2) as f64 * TURN + chance(id, 1) as f64 * (TURN - 1.0)).filter(|f| *f > t).fold(f64::MAX, f64::min);
    (((next - t) * 1000.0) as u64).clamp(3, 46)
}

/// all that's in the sky at `t`; `moves`: nothing falls while it doesn't (Reduce motion)
pub fn things(mode: Mode, p: Place, t: f64, moves: bool, stars: &[(u16, u16, f32, f32)]) -> Vec<Thing> {
    let mut out = Vec::new();
    let (w, h) = (p.w as i32, p.h as i32);
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32| [(x0.floor() as i32).clamp(0, w), (y0.floor() as i32).clamp(0, h), (x1.ceil() as i32).clamp(0, w), (y1.ceil() as i32).clamp(0, h)];
    let seen = |b: &[i32; 4]| b[2] > b[0] && b[3] > b[1];
    // (as thin on a large window: k is what the drawing is scaled by)
    let k = p.k;
    if mode == Mode::Rain {
        if !moves { return out; }
        // (seen part of the drawing, from side to side)
        let (l, wide) = (-p.x / k, p.w as f32 / k);
        for n in 0..DROPS as u64 {
            let near = chance(n, 11);
            let speed = 620.0 + 560.0 * near;
            let long = 14.0 + 24.0 * near;
            let turn = (810.0 + 2.0 * long + 120.0 * chance(n, 12)) as f64;
            let gone = t * speed as f64 + chance(n, 13) as f64 * turn;
            // (somewhere else each time it comes down)
            let (time, y) = ((gone / turn) as u64, (gone % turn) as f32 - long);
            let lean = 0.13;
            let x = l + chance(n ^ (time << 9), 14) * (wide + 810.0 * lean) - y * lean;
            let (hx, hy, tx, ty) = (x * k + p.x, y * k + p.y, (x + long * lean) * k + p.x, (y - long) * k + p.y);
            let at = boxed(hx.min(tx) - 2.0, ty - 2.0, hx.max(tx) + 3.0, hy + 3.0);
            if !seen(&at) { continue; }
            out.push(Thing { at, a: 0.24 + 0.36 * near, grey: if p.light { 70 } else { 225 }, what: What::Line { from: (tx, ty), to: (hx, hy), w: (0.9 + 0.7 * near) * k.max(1.0), low: (f32::MAX, f32::MAX), moon: (0.0, 0.0, 0.0), head: 0.0 } });
        }
        return out;
    }
    let (squeeze, low) = if p.sand { (1.0, (415.0, 478.0)) } else { (0.74, (262.0, 326.0)) };
    for (n, &(x, y, r, a)) in stars.iter().enumerate() {
        let (x, y) = (x as f32, y as f32 * squeeze);
        if !p.sand && (x - MOON.0).hypot(y - MOON.1) < MOON.2 + 12.0 { continue; }
        let n = n as u64;
        let long = 2.6 + 4.2 * chance(n, 21) as f64;
        let wave = 0.5 + 0.5 * ((t / long + chance(n, 22) as f64) * std::f64::consts::TAU).sin() as f32;
        // (one in four is bright: larger, with a glow that comes and goes with it)
        let big = n % 4 == 2;
        let most = (a * 1.2 + 0.3 + if big { 0.4 } else { 0.0 }).min(1.0);
        // (in steps too small to be seen: between two of them there's nothing to draw)
        let a = ((0.12 + 0.88 * wave.powf(1.3)) * most * 48.0).round() / 48.0;
        let r = r * k * if big { 1.5 } else { 1.1 };
        let glow = if big { 8.0 * k } else { 0.0 };
        let (px, py) = (x * k + p.x, y * k + p.y);
        let o = r.max(glow) + 1.0;
        // (off the window's side: kept in the list, so each keeps its number in it)
        out.push(Thing { at: boxed(px - o, py - o, px + o + 1.0, py + o + 1.0), a, grey: 255, what: What::Star { x: px, y: py, r, glow } });
    }
    if moves {
        for (from, long, id) in falling(t) {
            let g = ((t - from) / long) as f32;
            let (l, wide) = (-p.x / k, p.w as f32 / k);
            // (they all come from the same side, each its own way down)
            let (deg, far) = (20.0 + 16.0 * chance(id, 3), 330.0 + 190.0 * chance(id, 4));
            let (dy, dx) = f32::to_radians(deg).sin_cos();
            let (x0, y0) = (l + wide * (0.24 + 0.72 * chance(id, 5)), 14.0 + (low.0 * 0.5) * chance(id, 6));
            let gone = far * (g * (1.35 - 0.35 * g));
            let tail = (150.0 * (g * 3.2).min(1.0)).min(gone);
            let (hx, hy) = (x0 - dx * gone, y0 + dy * gone);
            let (tx, ty) = (hx + dx * tail, hy - dy * tail);
            let a = (g * 7.0).min(1.0) * ((1.0 - g) * 2.6).min(1.0);
            let on = |x: f32, y: f32| (x * k + p.x, y * k + p.y);
            let (head, tail) = (on(hx, hy), on(tx, ty));
            let o = 5.0 * k + 1.0;
            let at = boxed(head.0.min(tail.0) - o, tail.1 - o, tail.0.max(head.0) + o, head.1 + o);
            if !seen(&at) { continue; }
            let moon = if p.sand { (0.0, 0.0, 0.0) } else { let m = on(MOON.0, MOON.1); (m.0, m.1, MOON.2 * k + 1.0) };
            out.push(Thing { at, a, grey: 255, what: What::Line { from: tail, to: head, w: 2.3 * k, low: (low.0 * k + p.y, low.1 * k + p.y), moon, head: 5.0 * k } });
        }
    }
    out
}

/// it put on a picture. `page`: what lies over the sky there, painted over nothing (none: nothing
/// does yet); `scene`: what's behind it all, for the window's own shape
fn put(data: &mut [u8], pw: usize, t: &Thing, page: Option<&[u8]>, scene: Option<&[u8]>) {
    let mut dot = |x: i32, y: i32, a: f32| {
        let a = (a * 256.0) as i32;
        if a <= 0 { return; }
        let i = (y as usize * pw + x as usize) * 4;
        let there = match page { Some(p) => 255 - p[i + 3] as i32, None => 255 };
        if there == 0 { return; }
        // (cut to the window's round corners as the scene is)
        let shape = match scene { Some(s) => s[i + 3], None => data[i + 3] } as i32;
        let full = t.grey as i32 * there * shape / (255 * 255);
        for c in 0..3 {
            let over = page.map_or(0, |p| p[i + c] as i32);
            let o = data[i + c] as i32;
            data[i + c] = (o + (full + over - o) * a / 256).clamp(0, 255) as u8;
        }
    };
    let [x0, y0, x1, y1] = t.at;
    match t.what {
        What::Star { x, y, r, glow } => for yy in y0..y1 { for xx in x0..x1 {
            let d = (xx as f32 + 0.5 - x).hypot(yy as f32 + 0.5 - y);
            let mut a = (r + 0.5 - d).clamp(0.0, 1.0) * (r * 2.0).min(1.0) * t.a;
            if glow > 0.0 { let g = (1.0 - d / glow).max(0.0); a = a.max(g * g * 0.55 * t.a * t.a); }
            dot(xx, yy, a);
        } },
        What::Line { from, to, w, low, moon, head } => {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let len = dx.hypot(dy).max(0.01);
            let (ux, uy) = (dx / len, dy / len);
            for yy in y0..y1 {
                let y = yy as f32 + 0.5;
                // (only as far along each row as the line, or the glow at its head, is there)
                let o = if head > 0.0 { w + 1.0 } else { w * 0.5 + 0.6 };
                let at = |y: f32| from.0 + if uy.abs() > 0.001 { ((y - from.1) / uy).clamp(0.0, len) * ux } else { 0.0 };
                let (a, b) = (at(y - o), at(y + o));
                let (mut l, mut r) = (a.min(b) - o, a.max(b) + o);
                if head > 0.0 && (y - to.1).abs() < head { l = l.min(to.0 - head); r = r.max(to.0 + head); }
                let fade = if y <= low.0 { 1.0 } else { ((low.1 - y) / (low.1 - low.0)).max(0.0) };
                if fade <= 0.0 { continue; }
                for xx in (l.floor() as i32).max(x0)..(r.ceil() as i32).min(x1) {
                    let x = xx as f32 + 0.5;
                    if moon.2 > 0.0 && (x - moon.0).hypot(y - moon.1) < moon.2 { continue; }
                    let (rx, ry) = (x - from.0, y - from.1);
                    let on = rx * ux + ry * uy;
                    let along = on.clamp(0.0, len);
                    let aside = (rx * uy - ry * ux).abs();
                    let d = if on == along { aside } else { aside.hypot(on - along) };
                    let u = along / len;
                    let half = w * 0.5 * (0.45 + 0.55 * u);
                    if head == 0.0 && d >= half + 0.5 { continue; }
                    let mut a = (half + 0.5 - d).clamp(0.0, 1.0) * (half * 2.0).min(1.0) * if head > 0.0 { u * u } else { 0.25 + 0.75 * u };
                    if head > 0.0 { let g = (1.0 - (x - to.0).hypot(y - to.1) / head).max(0.0); a = a.max(g * g * 0.6); }
                    dot(xx, yy, a * t.a * fade);
                }
            }
        }
    }
}

// ── while the window is painted ──

thread_local! {
    /// the page is being painted over nothing (Sky::rest)
    static BARE: Cell<bool> = const { Cell::new(false) };
    static LAST: RefCell<Vec<Thing>> = const { RefCell::new(Vec::new()) };
}
pub fn bare() -> bool { BARE.with(|b| b.get()) }

/// the sky under a page that's being painted: on the scene, before any piece
pub fn under(pm: &mut PixmapMut, mode: Mode, p: Place, stars: &[(u16, u16, f32, f32)]) {
    if bare() { pm.data_mut().fill(0); return; }
    let moves = crate::draw::animations_on();
    let all = things(mode, p, if moves { now() } else { 0.0 }, moves, stars);
    let pw = p.w;
    for t in &all { put(pm.data_mut(), pw, t, None, None); }
    LAST.with(|l| *l.borrow_mut() = all);
}

// ── while nothing else moves ──

type Buffer = smithay_client_toolkit::shm::slot::Buffer;

/// the window at rest: its page over nothing, the picture as it is now, what's in the sky of it,
/// and the pictures given to the screen, each with the boxes it hasn't got yet (None: all of it)
#[derive(Default)]
pub struct Sky {
    /// when its last picture was made
    pub told: Option<std::time::Instant>, page: Vec<u8>, base: Vec<u8>, was: Vec<Thing>, open: Vec<bool>, pub bufs: Vec<(Buffer, Option<Vec<[i32; 4]>>)>, size: (usize, usize), owed: Vec<[i32; 4]>, pub badge: bool }

/// a piece this solid hides what's behind it: nothing is drawn there
const THERE: u8 = 236;
const TILE: usize = 32;

impl Sky {
    pub fn on(&self) -> bool { !self.base.is_empty() }
    pub fn size(&self) -> (usize, usize) { self.size }
    /// let go of: the window moves by itself again, or it's gone still
    pub fn off(&mut self) { if self.on() || !self.bufs.is_empty() { *self = Sky::default(); } }

    /// the window has come to rest as `canvas` shows it. `paint`: paints it again, over nothing
    pub fn rest(&mut self, canvas: &[u8], pw: usize, paint: impl FnOnce(&mut [u8])) {
        let ph = canvas.len() / (pw * 4).max(1);
        if self.size != (pw, ph) { self.bufs.clear(); self.size = (pw, ph); }
        self.was = LAST.with(|l| l.borrow().clone());
        // (the paint writes every byte of it: not cleared first)
        if self.page.len() != canvas.len() { self.page.clear(); self.page.resize(canvas.len(), 0); }
        BARE.with(|b| b.set(true));
        paint(&mut self.page);
        BARE.with(|b| b.set(false));
        self.base.clear();
        self.base.extend_from_slice(canvas);
        for b in &mut self.bufs { b.1 = None; }
        self.owed.clear();
        // (where anything behind can be seen at all)
        let across = pw.div_ceil(TILE);
        self.open.clear();
        self.open.resize(across * ph.div_ceil(TILE), false);
        for (y, row) in self.page.chunks_exact(pw * 4).enumerate() {
            let open = &mut self.open[y / TILE * across..][..across];
            for (o, part) in open.iter_mut().zip(row.chunks(TILE * 4)) { if !*o { *o = part.iter().skip(3).step_by(4).any(|a| *a < THERE); } }
        }
    }

    fn seen(&self, b: &[i32; 4]) -> bool {
        if b[2] <= b[0] || b[3] <= b[1] { return false; }
        let across = self.size.0.div_ceil(TILE);
        (b[1] as usize / TILE..=(b[3] as usize - 1) / TILE).any(|y| (b[0] as usize / TILE..=(b[2] as usize - 1) / TILE).any(|x| self.open[y * across + x]))
    }

    /// a moment later: the boxes of the picture that changed
    pub fn next(&mut self, mode: Mode, p: Place, stars: &[(u16, u16, f32, f32)], scene: &[u8]) -> Vec<[i32; 4]> {
        let now = things(mode, p, now(), true, stars);
        self.go(now, scene)
    }

    fn go(&mut self, now: Vec<Thing>, scene: &[u8]) -> Vec<[i32; 4]> {
        if scene.len() != self.base.len() { return Vec::new(); }
        let mut new = vec![false; now.len()];
        let mut dirty: Vec<[i32; 4]> = Vec::new();
        for i in 0..now.len().max(self.was.len()) {
            let (a, b) = (self.was.get(i), now.get(i));
            if a == b { continue; }
            if let Some(n) = new.get_mut(i) { *n = true; }
            // (one that moved on a little: where it was and where it is as one box)
            if let (Some(a), Some(b)) = (a, b) {
                let both = [a.at[0].min(b.at[0]), a.at[1].min(b.at[1]), a.at[2].max(b.at[2]), a.at[3].max(b.at[3])];
                let size = |b: &[i32; 4]| (b[2] - b[0]) * (b[3] - b[1]);
                if size(&both) <= size(&a.at) + size(&b.at) { if self.seen(&both) { dirty.push(both); } continue; }
            }
            for t in [a, b].into_iter().flatten() { if self.seen(&t.at) { dirty.push(t.at); } }
        }
        // (what hasn't changed but lies in one of those boxes is put back as well)
        let meet = |a: &[i32; 4], b: &[i32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
        let mut from = 0;
        while from < dirty.len() {
            let to = dirty.len();
            for (t, n) in now.iter().zip(&mut new) { if !*n && self.seen(&t.at) && dirty[from..to].iter().any(|d| meet(d, &t.at)) { *n = true; dirty.push(t.at); } }
            from = to;
        }
        let pw = self.size.0;
        for b in &dirty { for y in b[1] as usize..b[3] as usize {
            let (i, j) = ((y * pw + b[0] as usize) * 4, (y * pw + b[2] as usize) * 4);
            for ((o, p), s) in self.base[i..j].chunks_exact_mut(4).zip(self.page[i..j].chunks_exact(4)).zip(scene[i..j].chunks_exact(4)) {
                let t = 255 - p[3] as u32;
                if t == 255 { o.copy_from_slice(s); continue; }
                for c in 0..4 { o[c] = (p[c] as u32 + (s[c] as u32 * t + 127) / 255).min(255) as u8; }
            }
        } }
        for (t, n) in now.iter().zip(&new) { if *n && self.seen(&t.at) { put(&mut self.base, pw, t, Some(&self.page), Some(scene)); } }
        self.was = now;
        for (_, less) in &mut self.bufs { if let Some(l) = less { l.extend_from_slice(&dirty); if l.len() > 4000 { *less = None; } } }
        dirty
    }

    /// changed, with no picture free to show it on: said to the screen with the next one
    pub fn late(&mut self, boxes: &[[i32; 4]]) { self.owed.extend_from_slice(boxes); }
    pub fn owed(&mut self) -> Vec<[i32; 4]> { std::mem::take(&mut self.owed) }

    /// what a picture hasn't got yet (`less`), put into it
    pub fn bring(&self, less: &mut Option<Vec<[i32; 4]>>, canvas: &mut [u8]) {
        let pw = self.size.0;
        match less.replace(Vec::new()) {
            None => canvas[..self.base.len()].copy_from_slice(&self.base),
            Some(boxes) => for b in boxes { for y in b[1] as usize..b[3] as usize {
                let (i, j) = ((y * pw + b[0] as usize) * 4, (y * pw + b[2] as usize) * 4);
                canvas[i..j].copy_from_slice(&self.base[i..j]);
            } }
        }
    }
}

/// the boxes said to the screen: as they are when they're few, else the parts of a coarse grid
/// they're in, side by side ones as one (a screen goes through each of them)
pub fn told(boxes: &[[i32; 4]], w: usize, h: usize) -> Vec<[i32; 4]> {
    if boxes.len() <= 12 { return boxes.to_vec(); }
    const G: usize = 64;
    let (across, down) = (w.div_ceil(G), h.div_ceil(G));
    let mut on = vec![false; across * down];
    for b in boxes { for y in b[1] as usize / G..=(b[3] as usize - 1) / G { for x in b[0] as usize / G..=(b[2] as usize - 1) / G { on[y * across + x] = true; } } }
    let mut out: Vec<[i32; 4]> = Vec::new();
    for y in 0..down {
        let mut x = 0;
        while x < across {
            if !on[y * across + x] { x += 1; continue; }
            let from = x;
            while x < across && on[y * across + x] { x += 1; }
            let b = [(from * G) as i32, (y * G) as i32, (x * G).min(w) as i32, ((y + 1) * G).min(h) as i32];
            match out.iter_mut().find(|o| o[0] == b[0] && o[2] == b[2] && o[3] == b[1]) { Some(o) => o[3] = b[3], None => out.push(b) }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const STARS: [(u16, u16, f32, f32); 5] = [(300, 40, 1.4, 0.8), (304, 44, 1.0, 0.5), (700, 300, 1.4, 0.7), (900, 120, 0.7, 0.6), (640, 200, 1.4, 0.9)];
    fn place(sand: bool) -> Place { Place { k: 1.0, x: 0.0, y: 0.0, w: 1440, h: 810, sand, light: false } }

    /// box by box it's the picture painted whole, to a hair: no trail of what went, no hole where two meet
    #[test]
    fn a_moment_later_is_as_if_painted_whole() {
        for (mode, sand) in [(Mode::Stars, true), (Mode::Stars, false), (Mode::Rain, false)] {
            let p = place(sand);
            let n = p.w * p.h * 4;
            let scene: Vec<u8> = (0..n).map(|i| if i % 4 == 3 { 255 } else { (i / 4 / p.w / 6) as u8 }).collect();
            // (a page: one piece half see-through, one solid)
            let mut page = vec![0u8; n];
            for y in 100..400 { for x in 200..1000 { let i = (y * p.w + x) * 4; page[i..i + 4].copy_from_slice(if x < 600 { &[20, 20, 20, 128] } else { &[30, 30, 30, 255] }); } }
            let whole = |t: f64| {
                let mut px = tiny_skia::Pixmap::new(p.w as u32, p.h as u32).unwrap();
                px.data_mut().copy_from_slice(&scene);
                let all = things(mode, p, t, true, &STARS);
                for t in &all { put(px.data_mut(), p.w, t, None, None); }
                for (o, q) in px.data_mut().chunks_exact_mut(4).zip(page.chunks_exact(4)) { let t = 255 - q[3] as u32; for c in 0..4 { o[c] = (q[c] as u32 + (o[c] as u32 * t + 127) / 255) as u8; } }
                (px.data().to_vec(), all)
            };
            // (from when one falls: the busiest)
            let start = (0..4000).map(|i| 60.0 + i as f64 * 0.01).find(|t| falling(*t).next().is_some()).unwrap();
            let (first, all) = whole(start);
            LAST.with(|l| *l.borrow_mut() = all);
            let mut sky = Sky::default();
            sky.rest(&first, p.w, |c| c.copy_from_slice(&page));
            for i in 1..60 {
                let t = start + i as f64 * 0.02;
                let boxes = sky.go(things(mode, p, t, true, &STARS), &scene);
                assert!(boxes.iter().all(|b| b[0] >= 0 && b[1] >= 0 && b[2] <= 1440 && b[3] <= 810));
                if i % 10 == 9 {
                    let far = sky.base.iter().zip(&whole(t).0).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    assert!(far <= 3, "{mode:?} {i}: {far}");
                }
            }
        }
    }

    /// what a moment costs (said, not checked: `--nocapture`)
    #[test]
    fn what_a_moment_costs() {
        for (mode, sand) in [(Mode::Stars, true), (Mode::Rain, false)] {
            let p = Place { w: 1160, h: 874, ..place(sand) };
            let (scene, page) = (vec![255u8; p.w * p.h * 4], vec![0u8; p.w * p.h * 4]);
            let mut sky = Sky::default();
            LAST.with(|l| *l.borrow_mut() = things(mode, p, 60.0, true, &crate::prefisl::STARS));
            sky.rest(&scene, p.w, |c| c.copy_from_slice(&page));
            let from = std::time::Instant::now();
            let mut px = 0;
            for i in 1..=200 { let b = sky.go(things(mode, p, 60.0 + i as f64 * 0.016, true, &crate::prefisl::STARS), &scene); px += b.iter().map(|b| (b[2] - b[0]) * (b[3] - b[1])).sum::<i32>(); }
            eprintln!("cost: {mode:?} {:.2} ms, {} px", from.elapsed().as_secs_f64() * 1000.0 / 200.0, px / 200);
        }
    }

    #[test]
    fn it_shines_and_dims_and_falls_only_in_the_sky() {
        let p = place(false);
        let (mut least, mut most, mut fell) = (1.0f32, 0.0f32, 0);
        for i in 0..3000 {
            let t = 60.0 + i as f64 * 0.01;
            let all = things(Mode::Stars, p, t, true, &STARS);
            least = least.min(all[0].a); most = most.max(all[0].a);
            fell += (all.len() > things(Mode::Stars, p, t, false, &STARS).len()) as usize;
            assert!(step(Mode::Stars, t) >= 3 && step(Mode::Stars, t) <= 46);
        }
        assert!(least < 0.3 && most > 0.8, "{least} {most}");
        assert!(fell > 200 && fell < 1500, "{fell}");
        // (without motion they stand there, and no rain hangs in the air)
        assert_eq!(things(Mode::Rain, p, 60.0, false, &STARS).len(), 0);
        assert!(things(Mode::Rain, p, 60.0, true, &STARS).len() > 100);
    }

    #[test]
    fn few_boxes_are_said_and_they_hold_them_all() {
        let b: Vec<[i32; 4]> = (0..200).map(|n| { let (x, y) = ((chance(n, 1) * 1100.0) as i32, (chance(n, 2) * 700.0) as i32); [x, y, x + 6, y + 20] }).collect();
        let t = told(&b, 1160, 760);
        assert!(t.len() < 60, "{}", t.len());
        assert!(b.iter().all(|b| (b[0]..b[2]).all(|x| (b[1]..b[3]).all(|y| t.iter().any(|t| x >= t[0] && x < t[2] && y >= t[1] && y < t[3])))));
    }
}
