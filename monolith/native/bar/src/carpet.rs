//! The carpet on Desktop mode's desktop: its weave (drawn here once, no picture file) and the cloth:
//! a corner folded back, laid down again with a wave running out to its edge, rolled out and up.
//! What it does with the icons and the pointer is carpetwin.rs.

use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

/// the wool's colours
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wool { pub field: Color, pub deep: Color, pub border: Color, pub light: Color, pub gold: Color, pub red: Color, pub leaf: Color, pub ink: Color }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pattern { Persian, Kilim, Plain }

fn mix(a: Color, b: Color, t: f32) -> Color { let f = |x: f32, y: f32| (x + (y - x) * t).clamp(0.0, 1.0); Color::from_rgba(f(a.red(), b.red()), f(a.green(), b.green()), f(a.blue(), b.blue()), 1.0).unwrap_or(a) }

/// the fringe at each end, a share of the rug's width
pub const FRINGE: f32 = 0.022;

struct Loom<'a> { pm: &'a mut Pixmap, t: Transform }
impl Loom<'_> {
    fn fill(&mut self, p: Option<Path>, c: Color) { if let Some(p) = p { let mut q = Paint::default(); q.set_color(c); q.anti_alias = true; self.pm.fill_path(&p, &q, FillRule::Winding, self.t, None); } }
    fn line(&mut self, p: Option<Path>, c: Color, w: f32) { if let Some(p) = p { let mut q = Paint::default(); q.set_color(c); q.anti_alias = true; self.pm.stroke_path(&p, &q, &Stroke { width: w, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, self.t, None); } }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) { self.fill(tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect), c); }
    fn dot(&mut self, x: f32, y: f32, r: f32, c: Color) { self.fill(PathBuilder::from_circle(x, y, r), c); }
    /// petals round a middle: `n` of them, from r0 out to r1, `fat` of the room each has
    fn petals(&mut self, x: f32, y: f32, r0: f32, r1: f32, n: usize, fat: f32, turn: f32, c: Color) {
        let mut b = PathBuilder::new();
        for i in 0..n {
            let a = (i as f32 + turn) / n as f32 * std::f32::consts::TAU;
            let half = std::f32::consts::PI / n as f32 * fat;
            let p = |r: f32, a: f32| (x + r * a.cos(), y + r * a.sin());
            let (s, m1, e, m2) = (p(r0, a), p(r0 + (r1 - r0) * 0.6, a - half * 1.25), p(r1, a), p(r0 + (r1 - r0) * 0.6, a + half * 1.25));
            b.move_to(s.0, s.1); b.quad_to(m1.0, m1.1, e.0, e.1); b.quad_to(m2.0, m2.1, s.0, s.1); b.close();
        }
        self.fill(b.finish(), c);
    }
    /// an edge of lobes round a middle
    fn lobes(&mut self, x: f32, y: f32, rx: f32, ry: f32, n: usize, deep: f32, c: Color) {
        let mut b = PathBuilder::new();
        let m = n * 14;
        for i in 0..m {
            let a = i as f32 / m as f32 * std::f32::consts::TAU;
            let k = 1.0 - deep + deep * (a * n as f32 / 2.0).cos().abs().sqrt();
            let (px, py) = (x + rx * k * a.cos(), y + ry * k * a.sin());
            if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
        }
        b.close();
        self.fill(b.finish(), c);
    }
    /// a tendril curling in on itself, leaves along it
    fn curl(&mut self, x: f32, y: f32, r: f32, from: f32, way: f32, c: Color, leaf: Color, w: f32) {
        let mut b = PathBuilder::new();
        let n = 40;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let a = from + way * t * 1.55 * std::f32::consts::TAU;
            let q = r * (1.0 - t).powf(0.8) + r * 0.08;
            let (px, py) = (x + q * a.cos(), y + q * a.sin());
            if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
            if i % 7 == 3 && t < 0.75 { let o = r * 0.2 * (1.2 - t); self.petal(px, py, a + way * 0.5, o * 1.7, leaf); }
        }
        self.line(b.finish(), c, w);
        self.dot(x, y, r * 0.17, leaf);
    }
    /// one leaf from a place, pointing somewhere
    fn petal(&mut self, x: f32, y: f32, a: f32, len: f32, c: Color) {
        let (dx, dy) = (a.cos() * len, a.sin() * len);
        let (nx, ny) = (-dy * 0.36, dx * 0.36);
        let mut b = PathBuilder::new();
        b.move_to(x, y); b.quad_to(x + dx * 0.5 + nx, y + dy * 0.5 + ny, x + dx, y + dy); b.quad_to(x + dx * 0.5 - nx, y + dy * 0.5 - ny, x, y); b.close();
        self.fill(b.finish(), c);
    }
    fn diamond(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Color) { let mut b = PathBuilder::new(); b.move_to(x - rx, y); b.line_to(x, y - ry); b.line_to(x + rx, y); b.line_to(x, y + ry); b.close(); self.fill(b.finish(), c); }
    /// a flower seen from the front
    fn rosette(&mut self, x: f32, y: f32, r: f32, a: Color, b: Color, c: Color) { self.petals(x, y, r * 0.2, r, 8, 0.9, 0.0, a); self.petals(x, y, r * 0.1, r * 0.66, 8, 0.8, 0.5, b); self.dot(x, y, r * 0.24, c); }
}

/// the rug as it's woven, `w`×`h` px, its fringe at the left and right ends
pub fn weave(w: u32, h: u32, pattern: Pattern, c: &Wool) -> Option<Pixmap> {
    let mut pm = Pixmap::new(w.max(8), h.max(8))?;
    // (drawn as if 600 high: a quarter of it, then that turned over to the other three)
    let k = h as f32 / 600.0;
    let (fw, fh) = (w as f32 / k, 600.0);
    let fr = fw * FRINGE;
    let mut l = Loom { pm: &mut pm, t: Transform::from_scale(k, k) };
    let (x0, y0, cx, cy) = (fr, 0.0, fw / 2.0, fh / 2.0);
    match pattern { Pattern::Persian => persian(&mut l, x0, y0, cx, cy, c), Pattern::Kilim => kilim(&mut l, x0, y0, cx, cy, c), Pattern::Plain => plain(&mut l, x0, y0, cx, cy, c) }
    let (w, h) = (w as usize, h as usize);
    let d = pm.pixels_mut();
    for y in 0..h { for x in 0..w {
        let (sx, sy) = (x.min(w - 1 - x), y.min(h - 1 - y));
        if (sx, sy) != (x, y) { d[y * w + x] = d[sy * w + sx]; }
    } }
    knots(&mut pm, k, fr * k);
    Some(pm)
}

fn persian(l: &mut Loom, x0: f32, y0: f32, cx: f32, cy: f32, c: &Wool) {
    let pale = mix(c.light, c.border, 0.35);
    // the borders, from the edge in: a plain cord, a row of beads, the wide one, beads again
    l.rect(x0, y0, cx, cy, c.ink);
    l.rect(x0 + 5.0, y0 + 5.0, cx, cy, c.red);
    l.rect(x0 + 13.0, y0 + 13.0, cx, cy, pale);
    beads(l, x0 + 19.0, y0 + 19.0, cx, cy, 12.0, 3.4, c.red, c.gold);
    l.rect(x0 + 25.0, y0 + 25.0, cx, cy, c.ink);
    l.rect(x0 + 28.0, y0 + 28.0, cx, cy, c.border);
    let b = 78.0;
    let (bx, by) = (x0 + 28.0, y0 + 28.0);
    // (the wide one: flowers in a row, a vine waving between them)
    let mid = b / 2.0;
    let along = |l: &mut Loom, from: f32, to: f32, across: f32, down: bool| {
        let n = ((to - from) / 74.0).round().max(1.0);
        let step = (to - from) / n;
        let at = |t: f32, o: f32| if down { (across + o, t) } else { (t, across + o) };
        let mut v = PathBuilder::new();
        let m = (n * 22.0) as usize;
        for i in 0..=m { let t = i as f32 / 22.0; let p = at(from + t * step, 25.0 * (t * std::f32::consts::PI).sin()); if i == 0 { v.move_to(p.0, p.1) } else { v.line_to(p.0, p.1) } }
        l.line(v.finish(), c.leaf, 3.2);
        for i in 0..=(n as usize) {
            let p = at(from + i as f32 * step, 0.0);
            l.rosette(p.0, p.1, 25.0, c.red, c.light, c.gold);
            let way = if i % 2 == 0 { 1.0 } else { -1.0 };
            let q = at(from + (i as f32 + 0.5) * step, 24.0 * way);
            l.rosette(q.0, q.1, 13.0, c.deep, c.gold, c.light);
            for s in [-1.0f32, 1.0] { let e = at(from + (i as f32 + 0.5) * step + s * 21.0, -19.0 * way); let a = if down { if s > 0.0 { 1.2 } else { -1.2 } } else if s > 0.0 { 0.4 } else { 2.74 }; l.petal(e.0, e.1, a, 15.0, c.leaf); }
        }
    };
    along(l, bx + b, cx, by + mid, false);
    along(l, by + b, cy, bx + mid, true);
    // (the corner of it)
    l.rect(bx + 4.0, by + 4.0, b - 8.0, b - 8.0, mix(c.border, c.light, 0.35));
    l.rosette(bx + mid, by + mid, 33.0, c.deep, c.gold, c.red);
    l.petals(bx + mid, by + mid, 28.0, 40.0, 16, 0.6, 0.5, c.red);
    let (ix, iy) = (bx + b, by + b);
    l.rect(ix, iy, cx, cy, c.ink);
    l.rect(ix + 3.0, iy + 3.0, cx, cy, pale);
    beads(l, ix + 9.0, iy + 9.0, cx, cy, 12.0, 3.4, c.leaf, c.red);
    l.rect(ix + 15.0, iy + 15.0, cx, cy, c.gold);
    l.rect(ix + 18.0, iy + 18.0, cx, cy, c.field);
    let (ix, iy) = (ix + 18.0, iy + 18.0);
    // the field: vines over it, a corner piece, the medallion in the middle
    let deep = mix(c.field, c.deep, 0.7);
    for (i, (fx, fy)) in [(0.30, 0.80), (0.52, 0.42), (0.74, 0.16), (0.60, 0.86), (0.36, 0.55), (0.80, 0.50), (0.17, 0.93), (0.93, 0.10)].into_iter().enumerate() {
        let (px, py) = (ix + (cx - ix) * fx, iy + (cy - iy) * fy);
        l.curl(px, py, 27.0, i as f32 * 1.3, if i % 2 == 0 { 1.0 } else { -1.0 }, mix(c.field, c.gold, 0.55), mix(c.leaf, c.light, 0.25), 2.4);
        l.rosette(px + 31.0, py - 13.0, 9.5, c.red, c.light, c.gold);
    }
    let r = (cy - iy) * 0.80;
    for (k2, col) in [(1.0, c.gold), (0.955, c.border), (0.80, c.gold), (0.77, deep)] {
        let mut b = PathBuilder::new();
        let q = r * k2;
        b.move_to(ix, iy); b.line_to(ix + q * 1.25, iy);
        let n = 5;
        for i in 0..n {
            let a0 = i as f32 / n as f32 * std::f32::consts::FRAC_PI_2; let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::FRAC_PI_2;
            let am = (a0 + a1) / 2.0;
            b.quad_to(ix + q * 1.25 * am.cos() * 0.80, iy + q * am.sin() * 0.80, ix + q * 1.25 * a1.cos(), iy + q * a1.sin());
        }
        b.close(); l.fill(b.finish(), col);
    }
    l.curl(ix + r * 0.40, iy + r * 0.32, r * 0.24, 0.4, 1.0, c.light, c.gold, 3.0);
    l.curl(ix + r * 0.22, iy + r * 0.58, r * 0.13, 2.4, -1.0, c.light, c.red, 2.4);
    l.curl(ix + r * 0.80, iy + r * 0.18, r * 0.12, 1.4, -1.0, c.light, c.red, 2.4);
    // the medallion
    let q = (cy - iy) * 0.86;
    let up = |l: &mut Loom| { // (a pendant above it, and at its sides)
        l.petal(cx, cy - q * 0.74, -std::f32::consts::FRAC_PI_2, q * 0.36, c.gold); l.petal(cx, cy - q * 0.76, -std::f32::consts::FRAC_PI_2, q * 0.27, c.red);
        l.petal(cx - q * 0.74, cy, std::f32::consts::PI, q * 0.62, c.gold); l.petal(cx - q * 0.77, cy, std::f32::consts::PI, q * 0.49, c.red); l.rosette(cx - q * 1.02, cy, 11.0, c.light, c.gold, c.deep);
    };
    up(l);
    l.lobes(cx, cy, q * 0.84, q * 0.84, 16, 0.10, c.gold);
    l.lobes(cx, cy, q * 0.80, q * 0.80, 16, 0.10, c.border);
    l.petals(cx, cy, q * 0.50, q * 0.77, 24, 0.85, 0.5, c.red);
    l.petals(cx, cy, q * 0.50, q * 0.70, 24, 0.55, 0.5, c.light);
    l.dot(cx, cy, q * 0.56, c.gold);
    l.dot(cx, cy, q * 0.535, deep);
    for i in 0..16 { let a = i as f32 / 16.0 * std::f32::consts::TAU; l.rosette(cx + q * 0.445 * a.cos(), cy + q * 0.445 * a.sin(), q * 0.068, if i % 2 == 0 { c.light } else { c.red }, c.gold, c.deep); }
    l.dot(cx, cy, q * 0.35, c.gold);
    l.dot(cx, cy, q * 0.33, c.red);
    l.petals(cx, cy, q * 0.10, q * 0.32, 12, 0.9, 0.5, c.light);
    l.petals(cx, cy, q * 0.10, q * 0.25, 12, 0.7, 0.0, c.leaf);
    l.rosette(cx, cy, q * 0.15, c.gold, c.deep, c.light);
}
fn beads(l: &mut Loom, x: f32, y: f32, cx: f32, cy: f32, step: f32, r: f32, a: Color, b: Color) {
    let n = ((cx - x) / step).round(); let s = (cx - x) / n;
    for i in 0..=n as usize { l.dot(x + i as f32 * s, y, r, if i % 2 == 0 { a } else { b }); }
    let n = ((cy - y) / step).round(); let s = (cy - y) / n;
    for i in 1..=n as usize { l.dot(x, y + i as f32 * s, r, if i % 2 == 0 { a } else { b }); }
}
/// steps and diamonds, all straight lines
fn kilim(l: &mut Loom, x0: f32, y0: f32, cx: f32, cy: f32, c: &Wool) {
    l.rect(x0, y0, cx, cy, c.ink);
    l.rect(x0 + 10.0, y0 + 10.0, cx, cy, c.light);
    let teeth = |l: &mut Loom, x: f32, y: f32, s: f32, col: Color| {
        let n = ((cx - x) / s).round().max(1.0); let k = (cx - x) / n;
        for i in 0..=n as usize { l.diamond(x + i as f32 * k, y, k * 0.46, s * 0.46, col); }
        let n = ((cy - y) / s).round().max(1.0); let k = (cy - y) / n;
        for i in 1..=n as usize { l.diamond(x, y + i as f32 * k, s * 0.46, k * 0.46, col); }
    };
    teeth(l, x0 + 32.0, y0 + 32.0, 40.0, c.red);
    l.rect(x0 + 54.0, y0 + 54.0, cx, cy, c.ink);
    l.rect(x0 + 60.0, y0 + 60.0, cx, cy, c.gold);
    l.rect(x0 + 72.0, y0 + 72.0, cx, cy, c.field);
    let (ix, iy) = (x0 + 72.0, y0 + 72.0);
    // (rows of stepped diamonds, one in another)
    let step = |l: &mut Loom, x: f32, y: f32, r: f32, col: Color| { let n = 6; for i in 0..n { let t = i as f32 / n as f32; let hh = r * (1.0 - t); let ww = r * (t + 1.0 / n as f32); l.rect(x - ww, y - hh, 2.0 * ww, 2.0 * hh, col); } };
    let n = ((cx - ix) / 150.0).round().max(1.0); let s = (cx - ix) / n;
    for i in 0..=n as usize {
        let x = ix + i as f32 * s;
        if i > 0 {
        let own = if (n as usize - i) % 2 == 0 { (c.red, c.light, c.deep, c.gold) } else { (c.leaf, c.gold, c.ink, c.red) };
        step(l, x, cy, s * 0.52, own.1); step(l, x, cy, s * 0.46, own.0); step(l, x, cy, s * 0.32, own.1); step(l, x, cy, s * 0.24, own.2); step(l, x, cy, s * 0.12, own.3);
        }
        let x = ix + (i as f32 + 0.5) * s; let y = cy - (cy - iy) * 0.62;
        step(l, x, y, s * 0.26, c.light); step(l, x, y, s * 0.21, c.border); step(l, x, y, s * 0.12, c.deep); step(l, x, y, s * 0.05, c.gold);
        l.diamond(x, iy + 16.0, 22.0, 14.0, c.gold); if i > 0 { l.diamond(x - s / 2.0, iy + 16.0, 22.0, 14.0, c.red); }
    }
}
/// one colour, a line round it
fn plain(l: &mut Loom, x0: f32, y0: f32, cx: f32, cy: f32, c: &Wool) {
    l.rect(x0, y0, cx, cy, c.field);
    l.rect(x0 + 34.0, y0 + 34.0, cx, cy, c.light);
    l.rect(x0 + 42.0, y0 + 42.0, cx, cy, c.field);
    l.rect(x0 + 52.0, y0 + 52.0, cx, cy, mix(c.field, c.light, 0.5));
    l.rect(x0 + 55.0, y0 + 55.0, cx, cy, c.field);
}

fn noise(x: u32, y: u32) -> f32 { let mut h = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263)); h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177); ((h ^ (h >> 16)) & 1023) as f32 / 511.5 - 1.0 }
/// made of wool: each knot a little lighter or darker than the next, rows showing, and the fringe
fn knots(pm: &mut Pixmap, k: f32, fringe: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let a = (2.3 * k).max(1.6);
    let src = pm.pixels().to_vec();
    let out = pm.pixels_mut();
    for y in 0..h { for x in 0..w {
        let i = y * w + x;
        let end = x.min(w - 1 - x) as f32;
        if end < fringe {
            // (threads, in little bunches, each as long as it is)
            let t = y as f32 / (4.6 * k).max(2.4);
            let (n, f) = (t.floor() as u32, t.fract());
            let long = 0.72 + 0.28 * noise(n, 77).abs();
            let on = (f > 0.22) as u8 as f32 * ((end - fringe * (1.0 - long)) / (1.5 * k)).clamp(0.0, 1.0);
            let v = (0.80 + 0.14 * noise(n, 5)) * (0.85 + 0.15 * (f * 6.28).sin());
            let c = Color::from_rgba((v * 1.0).min(1.0), (v * 0.98).min(1.0), (v * 0.94).min(1.0), on).unwrap_or(Color::TRANSPARENT);
            out[i] = c.premultiply().to_color_u8();
            continue;
        }
        let (kx, ky) = ((x as f32 / a) as u32, (y as f32 / a) as u32);
        // (the colour at the knot's own middle: the lines are stepped as woven ones are)
        let (sx, sy) = ((((kx as f32 + 0.5) * a) as usize).min(w - 1), (((ky as f32 + 0.5) * a) as usize).min(h - 1));
        let (p, q) = (src[sy * w + sx], src[i]);
        let (fx, fy) = ((x as f32 / a).fract(), (y as f32 / a).fract());
        let v = 1.0 + 0.075 * noise(kx, ky) + 0.05 * noise(kx / 9, ky) - 0.10 * (fy < 0.25) as u8 as f32 - 0.05 * (fx < 0.25) as u8 as f32;
        let f = |a: u8, b: u8| ((a as f32 * 0.6 + b as f32 * 0.4) * v).clamp(0.0, 255.0) as u8;
        out[i] = tiny_skia::PremultipliedColorU8::from_rgba(f(p.red(), q.red()), f(p.green(), q.green()), f(p.blue(), q.blue()), 255).unwrap_or(q);
    } }
}

// ── the cloth ──

/// room round the rug for its shadow
pub const EDGE: f32 = 34.0;
/// a rug as it lies at a moment
#[derive(Clone, Debug, PartialEq)]
pub struct Lie {
    /// the corner that's folded back: right or not, down or not
    pub corner: (bool, bool),
    /// how far (0 flat, 1 as far as it goes)
    pub fold: f32,
    /// how thick the fold is (1: as it rests)
    pub fat: f32,
    /// a wave going out over it: where it is (0 at the fold's end .. 1.4 past the corner), how high
    pub wave: (f32, f32),
    /// rolled out only so far (1: all)
    pub roll: f32,
    /// what's under it: places on it (shares) that stick up
    pub lumps: Vec<(f32, f32)>,
}
impl Default for Lie { fn default() -> Self { Lie { corner: (false, true), fold: 0.0, fat: 1.0, wave: (0.0, 0.0), roll: 1.0, lumps: Vec::new() } } }

/// how the fold goes: its line's angle from upright, and how far in it gets, a share of the width
const LEAN: f32 = 0.68;
const FAR: f32 = 0.41;

struct Fold { n: (f32, f32), at: f32, r: f32, c: (f32, f32) }
impl Lie {
    fn line(&self, w: f32, h: f32) -> Fold {
        let c = (if self.corner.0 { w } else { 0.0 }, if self.corner.1 { h } else { 0.0 });
        let n = (LEAN.cos() * if self.corner.0 { -1.0 } else { 1.0 }, LEAN.sin() * if self.corner.1 { -1.0 } else { 1.0 });
        let r = (h * 0.020 * self.fat).max(2.0);
        Fold { n, at: self.fold * (w * FAR) + if self.fold > 0.0 { r } else { -1.0 }, r, c }
    }
    /// whether a place on it (px from its top left) is cloth, not the floor laid bare
    pub fn covers(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if x < 0.0 || y < 0.0 || x > w * self.roll || y > h { return false; }
        if self.fold <= 0.0 { return true; }
        let f = self.line(w, h);
        (x - f.c.0) * f.n.0 + (y - f.c.1) * f.n.1 >= f.at - f.r
    }
    /// whether there's cloth at a place, the corner folded over it too
    fn cloth(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if self.covers(x, y, w, h) { return true; }
        if self.fold <= 0.0 { return false; }
        let f = self.line(w, h);
        let u = (x - f.c.0) * f.n.0 + (y - f.c.1) * f.n.1;
        if u < f.at { return false; }
        let t = 2.0 * f.at - std::f32::consts::PI * f.r - u;
        let (qx, qy) = (x + (t - u) * f.n.0, y + (t - u) * f.n.1);
        qx >= 0.0 && qy >= 0.0 && qx <= w && qy <= h
    }
    /// where a click is the carpet's: boxes a few pixels high (left, top, wide, high)
    pub fn boxes(&self, w: f32, h: f32) -> Vec<(i32, i32, i32, i32)> {
        let mut out: Vec<(i32, i32, i32, i32)> = Vec::new();
        let mut y = 0;
        while y < h as i32 {
            let tall = 6.min(h as i32 - y);
            let row = (0..w as i32 / 4).filter(|i| self.cloth(*i as f32 * 4.0 + 2.0, y as f32 + tall as f32 / 2.0, w, h));
            if let Some((a, b)) = row.fold(None, |s: Option<(i32, i32)>, i| Some(s.map_or((i, i), |s| (s.0, i)))) {
                let (x, wide) = (a * 4, (b - a + 1) * 4);
                match out.last_mut() { Some(l) if l.0 == x && l.2 == wide && l.1 + l.3 == y => l.3 += tall, _ => out.push((x, y, wide, tall)) }
            }
            y += tall;
        }
        out
    }
}

#[inline(always)]
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// The rug drawn as it lies on rows of a picture `pw` wide (`row0` the first), `EDGE` round it.
/// Each pixel asks what's on top there: the cloth folded over, the bend, the cloth lying flat
pub fn lay(out: &mut [u8], pw: usize, row0: usize, tex: &Pixmap, s: f32, lie: &Lie) {
    let (tw, th) = (tex.width() as i32, tex.height() as i32);
    let (w, h) = (tw as f32, th as f32);
    let f = lie.line(w, h);
    let px = tex.pixels();
    let e = EDGE * s;
    let unit = h / 600.0;
    let pi = std::f32::consts::PI;
    let seen = if rolled_up(lie) { smooth(0.02, 0.10, lie.roll) } else { 1.0 };
    let folded = lie.fold > 0.0;
    let rolled = lie.roll < 0.999;
    let (rx, rr) = (w * lie.roll, h * (0.030 + 0.045 * (1.0 - lie.roll)));
    let get = |x: f32, y: f32| -> [f32; 4] {
        // (between four pixels)
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let mut o = [0.0; 4];
        for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (ix, iy) = (x0 as i32 + dx, y0 as i32 + dy);
            if k <= 0.0 || ix < 0 || iy < 0 || ix >= tw || iy >= th { continue; }
            let p = px[(iy * tw + ix) as usize];
            o[0] += p.red() as f32 * k; o[1] += p.green() as f32 * k; o[2] += p.blue() as f32 * k; o[3] += p.alpha() as f32 * k;
        }
        o
    };
    // (how far outside the rug's box a place is; less than 0 inside)
    let past = |x: f32, y: f32| (-x).max(x - w).max(-y).max(y - h);
    let wave_at = lie.wave.0 * (w * FAR + f.r) ;
    let long = (w * h).sqrt() * 0.16;
    for (row, line) in out.chunks_exact_mut(pw * 4).enumerate() {
        let y = (row + row0) as f32 + 0.5 - e;
        let g = 24.0 * s;
        let lumps: Vec<(f32, f32)> = lie.lumps.iter().map(|b| (b.0 * w, b.1 * h)).filter(|b| (b.1 - y).abs() < g * 2.3).collect();
        // (the lasting creases are the same all along a row)
        let q = y / unit;
        let creased = ((q * 0.021).sin() * 1.9 + (q * 0.047 + 1.3).sin() * 1.1) * unit;
        let sloped = (q * 0.021).cos() * 0.055 + (q * 0.047 + 1.3).cos() * 0.045;
        for (col, o) in line.chunks_exact_mut(4).enumerate() {
            let x = col as f32 + 0.5 - e;
            let u = (x - f.c.0) * f.n.0 + (y - f.c.1) * f.n.1;
            let near = x.min(w - x);
            let waved = lie.wave.1 > 0.001 && ((wave_at - u) / long).abs() < 2.0;
            // (lying still, nothing over it: the weave itself. Most of it, most of the time)
            if near > 90.0 * unit && y > 0.0 && y < h && !waved && !rolled && lumps.is_empty() {
                let still = !folded || u >= f.at && {
                    let t = 2.0 * f.at - pi * f.r - u;
                    let (qx, qy) = (x + (t - u) * f.n.0, y + (t - u) * f.n.1);
                    past(qx, qy).min(past(qx, qy - 7.0 * unit)) > 24.0 * unit * (0.6 + 0.4 * lie.fat).max(1.0)
                };
                if still {
                    let p = px[(y as i32).min(th - 1) as usize * tw as usize + (x as i32).min(tw - 1) as usize];
                    o.copy_from_slice(&[p.red(), p.green(), p.blue(), p.alpha()]);
                    continue;
                }
            }
            // the cloth's own unevenness: a few lasting creases, the wave going out, what's under it
            let mut hx = 0.0; let mut hy = 0.0; // (which way it slopes)
            let edge = 1.0 - smooth(0.0, 90.0 * unit, near.max(0.0));
            hy += edge * sloped;
            let mut shift = edge * creased;
            if waved {
                let d = (wave_at - u) / long; // (behind it, it has settled)
                let env = (-d * d * 1.6).exp() * lie.wave.1;
                let a = d * 5.2;
                let slope = a.cos() * env;
                hx += f.n.0 * slope * 0.80; hy += f.n.1 * slope * 0.80;
                shift += a.sin() * env * 8.0 * unit;
            }
            for b in &lumps {
                let (dx, dy) = (x - b.0, y - b.1);
                let d2 = (dx * dx + dy * dy) / (g * g);
                if d2 < 5.0 { let k = (-d2 * 1.15).exp() * 0.36; hx -= dx / g * k; hy -= dy / g * k; }
            }
            let (sx, sy) = (x + shift * if x < w / 2.0 { 1.0 } else { -1.0 }, y + shift * 0.35);
            let light = (1.0 - hx * 0.9 - hy * 1.1).clamp(0.45, 1.5);
            // the layers, top first
            let mut c = [0.0f32; 4];
            let over = |c: &mut [f32; 4], v: [f32; 4], l: f32| { let k = 1.0 - c[3] / 255.0; for i in 0..3 { c[i] += (v[i] * l).min(v[3]) * k; } c[3] += v[3] * k; };
            let back = |v: [f32; 4]| -> [f32; 4] { // (the underside: the pattern pale, through the warp)
                let g = (v[0] + v[1] + v[2]) / 3.0; let m = v[3] / 255.0;
                let t = |a: f32| (a * 0.38 + g * 0.26 + 72.0 * m).min(v[3]); [t(v[0]), t(v[1]), t(v[2]), v[3]]
            };
            let mut shade = 1.0f32; // (what the fold throws on the cloth under it)
            if folded {
                if u >= f.at {
                    let t = f.at - pi * f.r - (u - f.at);
                    let (qx, qy) = (x + (t - u) * f.n.0, y + (t - u) * f.n.1);
                    let p = past(qx, qy);
                    if p < 1.0 { let near = smooth(0.0, 26.0 * unit, u - f.at); over(&mut c, back(get(qx, qy)), 0.84 + 0.16 * near); }
                    let far = past(qx, qy - 7.0 * unit);
                    shade *= 1.0 - 0.52 * (1.0 - smooth(-4.0 * unit, 24.0 * unit * (0.6 + 0.4 * lie.fat), far));
                } else if u > f.at - f.r {
                    let g = ((f.at - u) / f.r).clamp(0.0, 1.0).asin();
                    let t = f.at - f.r * (pi - g);
                    let (qx, qy) = (x + (t - u) * f.n.0, y + (t - u) * f.n.1);
                    if past(qx, qy) < 1.0 { over(&mut c, back(get(qx, qy)), 0.50 + 0.52 * g.cos()); }
                    // (the under half of the bend, where the upper one has ended)
                    let t = f.at - f.r * g;
                    let (qx, qy) = (x + (t - u) * f.n.0, y + (t - u) * f.n.1);
                    if past(qx, qy) < 1.0 { over(&mut c, get(qx, qy), 0.45 + 0.4 * g.cos()); }
                }
            }
            if rolled && (x - rx).abs() < rr {
                let g = (x - rx) / rr;
                if y > -1.0 && y < h + 1.0 { over(&mut c, back(get((rx + (g.asin()) * rr).clamp(w * 0.03, w * 0.97), y)), 0.42 + 0.62 * (1.0 - g * g).sqrt()); }
            }
            let flat = u >= f.at && (!rolled || x < rx);
            if flat && c[3] < 254.0 { let v = get(sx, sy); if v[3] > 0.0 { over(&mut c, v, light * shade * if rolled { 0.55 + 0.45 * smooth(0.0, rr * 2.2, rx - x) } else { 1.0 }); } }
            // the shadow on the floor
            if c[3] < 254.0 {
                let mut d = past(sx, sy - 5.0 * unit);
                if folded { d = d.max(f.at - f.r - u - 6.0 * unit * lie.fat.min(2.5)); }
                if rolled { d = past(x, y - 5.0 * unit).max(x - rx - rr * 1.1); }
                let soft = 20.0 * s * if folded { 0.8 + 0.35 * lie.fat.min(2.5) } else { 1.0 };
                let k = 1.0 - smooth(-soft * 0.35, soft, d);
                if k > 0.0 { over(&mut c, [0.0, 0.0, 0.0, 255.0 * 0.46 * k * k], 1.0); }
            }
            for i in 0..4 { o[i] = (c[i] * seen).clamp(0.0, 255.0) as u8; }
        }
    }
}
fn rolled_up(l: &Lie) -> bool { l.roll < 0.10 }
/// `lay`, the rows shared out
pub fn draw(out: &mut [u8], pw: usize, ph: usize, tex: &Pixmap, s: f32, lie: &Lie) {
    let n = 6;
    let tall = (ph / (n * 4)).max(8);
    let strips = std::sync::Mutex::new(out.chunks_mut(tall * pw * 4).enumerate());
    let work = || loop { let Some((i, a)) = strips.lock().unwrap_or_else(|e| e.into_inner()).next() else { return }; lay(a, pw, i * tall, tex, s, lie); };
    std::thread::scope(|sc| { for _ in 1..n { sc.spawn(work); } work(); });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(v: u8) -> Color { Color::from_rgba8(v, v, v, 255) }
    fn wool() -> Wool { Wool { field: grey(40), deep: grey(20), border: grey(160), light: grey(230), gold: grey(180), red: grey(90), leaf: grey(120), ink: grey(10) } }

    /// flat it covers all of itself; folded its corner is bare, and the opposite one isn't
    #[test]
    fn a_corner_folds_back() {
        let flat = Lie::default();
        assert!(flat.covers(5.0, 395.0, 600.0, 400.0) && flat.covers(595.0, 5.0, 600.0, 400.0) && !flat.covers(610.0, 5.0, 600.0, 400.0));
        for corner in [(false, false), (true, false), (false, true), (true, true)] {
            let l = Lie { corner, fold: 1.0, ..Default::default() };
            let at = |c: (bool, bool), d: f32| (if c.0 { 600.0 - d } else { d }, if c.1 { 400.0 - d } else { d });
            let (a, b) = (at(corner, 30.0), at((!corner.0, !corner.1), 30.0));
            assert!(!l.covers(a.0, a.1, 600.0, 400.0), "{corner:?}");
            assert!(l.covers(b.0, b.1, 600.0, 400.0), "{corner:?}");
            // (a click on the bare floor is the icons', one on the cloth its own)
            let boxes = l.boxes(600.0, 400.0);
            let hit = |p: (f32, f32)| boxes.iter().any(|r| p.0 >= r.0 as f32 && p.1 >= r.1 as f32 && p.0 < (r.0 + r.2) as f32 && p.1 < (r.1 + r.3) as f32);
            assert!(!hit(a) && hit(b) && hit((300.0, 200.0)), "{corner:?}");
        }
    }

    /// drawn: cloth where it lies, the floor's shadow only round it, nothing at the picture's edge
    #[test]
    fn it_is_laid_with_its_shadow() {
        for pattern in [Pattern::Persian, Pattern::Kilim, Pattern::Plain] {
            let tex = weave(300, 200, pattern, &wool()).unwrap();
            let e = EDGE as usize;
            let (pw, ph) = (300 + 2 * e, 200 + 2 * e);
            let see = |l: &Lie| { let mut o = vec![0u8; pw * ph * 4]; draw(&mut o, pw, ph, &tex, 1.0, l); o };
            let a = |o: &[u8], x: usize, y: usize| o[(y * pw + x) * 4 + 3];
            let flat = see(&Lie::default());
            assert_eq!(a(&flat, e + 150, e + 100), 255);
            assert_eq!(a(&flat, 0, 0), 0);
            let open = see(&Lie { fold: 1.0, ..Default::default() });
            assert!(a(&open, e + 12, e + 180) < 160, "the corner is bare");
            assert_eq!(a(&open, e + 280, e + 20), 255);
            // (the corner folded over stays inside the picture)
            for x in 0..pw { assert_eq!(a(&open, x, 0), 0); }
            let up = see(&Lie { roll: 0.0, ..Default::default() });
            assert!(up.iter().all(|v| *v == 0));
        }
    }
}
