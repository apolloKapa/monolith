//! How a widget lies on the desktop: turned by an angle, leaned back or to a side as a sheet in a
//! room is (Tilt), and each of its corners pulled where you want it (the widget editor's corners
//! button). It's drawn flat as always; that picture is then laid into the four corners, nearer
//! parts bigger. Kept in the widget's settings: "rotation", "tiltX", "tiltY" (degrees), "corners"
//! (how far each is from its place, in shares of the width and height: top left, top right,
//! bottom right, bottom left).

use serde_json::Value;
use tiny_skia::{Pixmap, PixmapMut};

pub type P = (f32, f32);
/// how far it can be leaned
pub const LEAN: f32 = 65.0;
/// how far a corner can be pulled off its place, in shares of the widget
const FAR: f32 = 1.5;

/// where points go when a rectangle is laid into four corners, and the way back
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Map { f: [f32; 9], b: [f32; 9] }

fn go(m: &[f32; 9], x: f32, y: f32) -> P {
    let d = m[6] * x + m[7] * y + m[8];
    // (at or past the horizon: nowhere on the widget)
    if d <= 1e-6 { return (f32::MAX / 4.0, f32::MAX / 4.0); }
    ((m[0] * x + m[1] * y + m[2]) / d, (m[3] * x + m[4] * y + m[5]) / d)
}
fn times(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] { std::array::from_fn(|n| (0..3).map(|k| a[n / 3 * 3 + k] * b[k * 3 + n % 3]).sum()) }
fn back(m: &[f64; 9]) -> Option<[f64; 9]> {
    let c = |a: usize, b: usize, x: usize, y: usize| m[a] * m[b] - m[x] * m[y];
    let i = [c(4, 8, 5, 7), c(2, 7, 1, 8), c(1, 5, 2, 4), c(5, 6, 3, 8), c(0, 8, 2, 6), c(2, 3, 0, 5), c(3, 7, 4, 6), c(1, 6, 0, 7), c(0, 4, 1, 3)];
    let det = m[0] * i[0] + m[1] * i[3] + m[2] * i[6];
    (det.is_finite() && det.abs() > 1e-12).then(|| i.map(|v| v / det))
}
impl Map {
    fn of(f: [f64; 9]) -> Option<Map> {
        let b = back(&f)?;
        // (its third row signed so that points on the widget count as before the horizon, both ways)
        let sure = |m: [f64; 9], x: f64, y: f64| { let d = m[6] * x + m[7] * y + m[8]; m.map(|v| (v / d) as f32) };
        let mid = (f[2] / f[8], f[5] / f[8]);
        let (f, b) = (sure(f, 0.0, 0.0), sure(b, mid.0, mid.1));
        f.iter().chain(&b).all(|v| v.is_finite()).then_some(Map { f, b })
    }
    /// the rectangle (0, 0, w, h) into the corners `q` (from the top left, clockwise)
    pub fn quad(w: f32, h: f32, q: [P; 4]) -> Option<Map> {
        let q = q.map(|p| (p.0 as f64, p.1 as f64));
        let (dx1, dx2, sx) = (q[1].0 - q[2].0, q[3].0 - q[2].0, q[0].0 - q[1].0 + q[2].0 - q[3].0);
        let (dy1, dy2, sy) = (q[1].1 - q[2].1, q[3].1 - q[2].1, q[0].1 - q[1].1 + q[2].1 - q[3].1);
        let det = dx1 * dy2 - dx2 * dy1;
        if det.abs() < 1e-9 { return None; }
        let (g, k) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
        let unit = [q[1].0 - q[0].0 + g * q[1].0, q[3].0 - q[0].0 + k * q[3].0, q[0].0, q[1].1 - q[0].1 + g * q[1].1, q[3].1 - q[0].1 + k * q[3].1, q[0].1, g, k, 1.0];
        Map::of(times(&unit, &[1.0 / w.max(0.01) as f64, 0.0, 0.0, 0.0, 1.0 / h.max(0.01) as f64, 0.0, 0.0, 0.0, 1.0]))
    }
    pub fn onto(&self, x: f32, y: f32) -> P { go(&self.f, x, y) }
    pub fn from(&self, x: f32, y: f32) -> P { go(&self.b, x, y) }
    /// its own points laid out from (ox, oy), those it goes to from (x, y)
    pub fn placed(&self, ox: f32, oy: f32, x: f32, y: f32) -> Map {
        let by = |x: f32, y: f32| [1.0, 0.0, x as f64, 0.0, 1.0, y as f64, 0.0, 0.0, 1.0];
        let m = |a: [f64; 9], m: &[f32; 9], b: [f64; 9]| times(&times(&a, &m.map(|v| v as f64)), &b).map(|v| v as f32);
        Map { f: m(by(x, y), &self.f, by(-ox, -oy)), b: m(by(ox, oy), &self.b, by(-x, -y)) }
    }
    /// the same in another measure: every point p is `k` p + (x, y) there, on both sides
    pub fn moved(&self, k: f32, x: f32, y: f32) -> Map {
        let (k, x, y) = (k as f64, x as f64, y as f64);
        let (to, fro) = ([k, 0.0, x, 0.0, k, y, 0.0, 0.0, 1.0], [1.0 / k, 0.0, -x / k, 0.0, 1.0 / k, -y / k, 0.0, 0.0, 1.0]);
        // (signs as they are: only the measure changes)
        let m = |m: &[f32; 9]| times(&times(&to, &m.map(|v| v as f64)), &fro).map(|v| v as f32);
        Map { f: m(&self.f), b: m(&self.b) }
    }
}

/// how it lies
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pose { pub a: f32, pub tilt: P, pub corners: [f32; 8] }

/// a widget laid down: the box it takes on the screen, its own middle in that box, its corners
/// there, and where its own points go in that box (None: upright, or only turned)
#[derive(Clone, Copy, Debug)]
pub struct Laid { pub bw: f32, pub bh: f32, pub mid: P, pub quad: [P; 4], pub map: Option<Map> }

impl Laid {
    /// a point of the widget (shares of its width and height) in its box
    pub fn at(&self, w: f32, h: f32, fx: f32, fy: f32) -> P {
        match &self.map { Some(m) => m.onto(fx * w, fy * h), None => { let q = &self.quad; (q[0].0 + fx * (q[1].0 - q[0].0) + fy * (q[3].0 - q[0].0), q[0].1 + fx * (q[1].1 - q[0].1) + fy * (q[3].1 - q[0].1)) } }
    }
}

fn number(v: &Value) -> f32 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) as f32 }

impl Pose {
    pub fn of(opts: &Value) -> Pose {
        let lean = |k: &str| { let v = number(&opts[k]); if v.is_finite() { v.clamp(-LEAN, LEAN) } else { 0.0 } };
        let mut corners = [0.0f32; 8];
        if let Some(l) = opts["corners"].as_array().filter(|l| l.len() == 8) {
            for (c, v) in corners.iter_mut().zip(l) { *c = number(v).clamp(-FAR, FAR); }
        }
        Pose { a: crate::wspec::rot(opts), tilt: (lean("tiltX"), lean("tiltY")), corners }
    }
    pub fn flat(&self) -> bool { self.a == 0.0 && !self.shaped() }
    /// more than turned
    pub fn shaped(&self) -> bool { self.tilt != (0.0, 0.0) || self.corners.iter().any(|c| *c != 0.0) }
    /// its corners about its own middle
    fn corners_of(&self, w: f32, h: f32) -> [P; 4] {
        let far = 1.5 * w.max(h);
        let ((sx, cx), (sy, cy)) = (self.tilt.0.to_radians().sin_cos(), self.tilt.1.to_radians().sin_cos());
        let (sa, ca) = self.a.to_radians().sin_cos();
        std::array::from_fn(|n| {
            let (x, y) = ([-0.5, 0.5, 0.5, -0.5][n] * w, [-0.5, -0.5, 0.5, 0.5][n] * h);
            // (leaned about its middle, seen from a little way off)
            let (x1, z1) = (x * cy, x * sy);
            let (y1, z) = (y * cx - z1 * sx, y * sx + z1 * cx);
            let k = far / (far + z).max(far * 0.2);
            let (x, y) = (x1 * k + self.corners[2 * n] * w, y1 * k + self.corners[2 * n + 1] * h);
            (x * ca - y * sa, x * sa + y * ca)
        })
    }
    pub fn lay(&self, w: f32, h: f32) -> Laid {
        if self.shaped() {
            let q = self.corners_of(w, h);
            if fair(&q, w, h) {
                let lo = q.iter().fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
                let hi = q.iter().fold((f32::MIN, f32::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
                let quad = q.map(|p| (p.0 - lo.0, p.1 - lo.1));
                if let Some(map) = Map::quad(w, h, quad) { return Laid { bw: hi.0 - lo.0, bh: hi.1 - lo.1, mid: (-lo.0, -lo.1), quad, map: Some(map) }; }
            }
        }
        let (bw, bh) = crate::wspec::turned_box(w, h, self.a);
        let (sa, ca) = self.a.to_radians().sin_cos();
        let quad = std::array::from_fn(|n| { let (x, y) = ([-0.5, 0.5, 0.5, -0.5][n] * w, [-0.5, -0.5, 0.5, 0.5][n] * h); (bw / 2.0 + x * ca - y * sa, bh / 2.0 + x * sa + y * ca) });
        Laid { bw, bh, mid: (bw / 2.0, bh / 2.0), quad, map: None }
    }
    /// whether a widget of this size can lie like this (its corners still go round, none folded over)
    pub fn fits(&self, w: f32, h: f32) -> bool { !self.shaped() || fair(&self.corners_of(w, h), w, h) }
}
/// four corners that make a sheet: each turns the same way, and none is a sliver
fn fair(q: &[P; 4], w: f32, h: f32) -> bool {
    let least = (w * h * 0.03).max(16.0);
    (0..4).all(|n| { let (a, b, c) = (q[n], q[(n + 1) % 4], q[(n + 2) % 4]); (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) > least })
}

/// how points of the upright widget go to the screen, for what's drawn on it and pressed
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Turn { /// about a point, by so many degrees
    By(f32, f32, f32), Warp(Map) }
impl Turn {
    pub fn onto(&self, x: f32, y: f32) -> P { match self { Turn::By(cx, cy, a) => about(x, y, *cx, *cy, *a), Turn::Warp(m) => m.onto(x, y) } }
    pub fn from(&self, x: f32, y: f32) -> P { match self { Turn::By(cx, cy, a) => about(x, y, *cx, *cy, -a), Turn::Warp(m) => m.from(x, y) } }
    pub fn moved(&self, k: f32, x: f32, y: f32) -> Turn { match self { Turn::By(cx, cy, a) => Turn::By(cx * k + x, cy * k + y, *a), Turn::Warp(m) => Turn::Warp(m.moved(k, x, y)) } }
}
fn about(x: f32, y: f32, cx: f32, cy: f32, a: f32) -> P {
    let (s, c) = a.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * c - dy * s, cy + dx * s + dy * c)
}

/// `src` (a picture of the widget at `s` pixels a unit, with `room` pixels more on each side) laid by
/// `map` onto `pm`, whose top left is the point (ox, oy) of the box, in pixels
pub fn blit(pm: &mut PixmapMut, src: &Pixmap, map: &Map, s: f32, room: f32, ox: f32, oy: f32) {
    // (from a pixel there to a pixel of the picture)
    let m = map.moved(s, 0.0, 0.0);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    // (the part of it that it can reach)
    let ends = [(-room, -room), (sw as f32 - room, -room), (sw as f32 - room, sh as f32 - room), (-room, sh as f32 - room)].map(|p| m.onto(p.0, p.1));
    let wild = ends.iter().any(|p| p.0.abs() > 1e7 || p.1.abs() > 1e7);
    let edge = |lo: bool, f: fn(&P) -> f32, off: f32, most: i32| { let v = if lo { ends.iter().map(f).fold(f32::MAX, f32::min) - off - 1.0 } else { ends.iter().map(f).fold(f32::MIN, f32::max) - off + 2.0 }; if wild { if lo { 0 } else { most } } else { (v as i32).clamp(0, most) } };
    let (x0, x1, y0, y1) = (edge(true, |p| p.0, ox, dw), edge(false, |p| p.0, ox, dw), edge(true, |p| p.1, oy, dh), edge(false, |p| p.1, oy, dh));
    if x0 >= x1 || y0 >= y1 || sw < 1 || sh < 1 { return; }
    let data = src.data();
    let wide = sw as usize * 4;
    let texel = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= sw || y >= sh { return [0.0; 4]; }
        let at = ((y * sw + x) * 4) as usize;
        [data[at] as f32, data[at + 1] as f32, data[at + 2] as f32, data[at + 3] as f32]
    };
    let b = m.b;
    let row = |y: i32, line: &mut [u8]| {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5 + ox, y as f32 + 0.5 + oy);
            let d = b[6] * px + b[7] * py + b[8];
            if d <= 1e-6 { continue; }
            let (u, v) = ((b[0] * px + b[1] * py + b[2]) / d + room, (b[3] * px + b[4] * py + b[5]) / d + room);
            // (how many of its pixels one here covers: far parts are made of several)
            let (ux, vx) = ((b[0] - (u - room) * b[6]) / d, (b[3] - (v - room) * b[6]) / d);
            let (uy, vy) = ((b[1] - (u - room) * b[7]) / d, (b[4] - (v - room) * b[7]) / d);
            let near = (ux.abs() + uy.abs()) + 1.0;
            let tall = (vx.abs() + vy.abs()) + 1.0;
            if u < -near || v < -tall || u > sw as f32 + near || v > sh as f32 + tall { continue; }
            let n = |a: f32, b: f32| { let q = a * a + b * b; if q <= 1.32 { 1 } else { (q.sqrt() - 0.15).ceil().min(4.0) as i32 } };
            let (nx, ny) = (n(ux, vx), n(uy, vy));
            // (most of it: one look, inside the picture, between four of its pixels in whole numbers)
            if nx == 1 && ny == 1 && u >= 0.5 && v >= 0.5 && u < sw as f32 - 1.5 && v < sh as f32 - 1.5 {
                let (u, v) = (((u - 0.5) * 256.0) as u32, ((v - 0.5) * 256.0) as u32);
                let (fu, fv) = (u & 255, v & 255);
                let at = ((v >> 8) as usize * sw as usize + (u >> 8) as usize) * 4;
                let (Some(a), Some(c)) = (data.get(at..at + 8), data.get(at + wide..at + wide + 8)) else { continue };
                let (k0, k1, k2, k3) = ((256 - fu) * (256 - fv), fu * (256 - fv), (256 - fu) * fv, fu * fv);
                let px: [u32; 4] = std::array::from_fn(|k| (a[k] as u32 * k0 + a[k + 4] as u32 * k1 + c[k] as u32 * k2 + c[k + 4] as u32 * k3 + 32768) >> 16);
                if px[3] == 0 { continue; }
                let over = 255 - px[3];
                let dst = &mut line[(x * 4) as usize..(x * 4 + 4) as usize];
                for k in 0..4 { dst[k] = (px[k] + (dst[k] as u32 * over + 127) / 255).min(255) as u8; }
                continue;
            }
            let mut sum = [0.0f32; 4];
            for j in 0..ny { for i in 0..nx {
                let (fx, fy) = ((i as f32 + 0.5) / nx as f32 - 0.5, (j as f32 + 0.5) / ny as f32 - 0.5);
                let (u, v) = (u + fx * ux + fy * uy - 0.5, v + fx * vx + fy * vy - 0.5);
                let (iu, iv) = (u.floor(), v.floor());
                let (fu, fv) = (u - iu, v - iv);
                let (iu, iv) = (iu as i32, iv as i32);
                let (a, b, c, e) = (texel(iu, iv), texel(iu + 1, iv), texel(iu, iv + 1), texel(iu + 1, iv + 1));
                for k in 0..4 { sum[k] += (a[k] * (1.0 - fu) + b[k] * fu) * (1.0 - fv) + (c[k] * (1.0 - fu) + e[k] * fu) * fv; }
            } }
            let part = 1.0 / (nx * ny) as f32;
            let over = 1.0 - sum[3] * part / 255.0;
            if over >= 0.9995 { continue; }
            let dst = &mut line[(x * 4) as usize..(x * 4 + 4) as usize];
            for k in 0..4 { dst[k] = (sum[k] * part + dst[k] as f32 * over + 0.5).min(255.0) as u8; }
        }
    };
    let rows = &mut pm.data_mut()[(y0 * dw * 4) as usize..(y1 * dw * 4) as usize];
    let len = dw as usize * 4;
    // (a big one: four parts of it at once)
    if (x1 - x0) * (y1 - y0) > 120_000 {
        let each = ((y1 - y0) as usize).div_ceil(4);
        std::thread::scope(|t| for (n, part) in rows.chunks_mut(each * len).enumerate() {
            let row = &row;
            let mut some = move || for (j, line) in part.chunks_exact_mut(len).enumerate() { row(y0 + (n * each + j) as i32, line); };
            if n == 3 { some(); } else { t.spawn(some); }
        });
    } else { for (j, line) in rows.chunks_exact_mut(len).enumerate() { row(y0 + j as i32, line); } }
}
/// a widget's picture `face` laid into its box `pm` (both at `s` pixels a unit), however it lies
pub fn put(pm: &mut PixmapMut, face: &Pixmap, pose: &Pose, w: f32, h: f32, s: f32) {
    let l = pose.lay(w, h);
    match &l.map {
        Some(m) => blit(pm, face, m, s, 0.0, 0.0, 0.0),
        None => { let (pw, ph) = (pm.width() as i32, pm.height() as i32); crate::draw::blit_turned(pm, face, (pw - face.width() as i32) / 2, (ph - face.height() as i32) / 2, pose.a, pw as f32 / 2.0, ph as f32 / 2.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn near(a: P, b: P, by: f32) -> bool { (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by }

    #[test]
    fn a_corner_goes_to_its_corner_and_back() {
        let q = [(0.0, 20.0), (260.0, 0.0), (300.0, 160.0), (40.0, 110.0)];
        let m = Map::quad(300.0, 100.0, q).unwrap();
        for (p, to) in [(0.0, 0.0), (300.0, 0.0), (300.0, 100.0), (0.0, 100.0)].into_iter().zip(q) { assert!(near(m.onto(p.0, p.1), to, 0.05), "{p:?} {:?} {to:?}", m.onto(p.0, p.1)); }
        for p in [(10.0, 10.0), (150.0, 50.0), (299.0, 3.0)] { let o = m.onto(p.0, p.1); assert!(near(m.from(o.0, o.1), p, 0.05)); }
        // (in another measure: the same points)
        let k = m.moved(2.0, 7.0, -3.0);
        let o = m.onto(30.0, 40.0);
        assert!(near(k.onto(67.0, 77.0), (o.0 * 2.0 + 7.0, o.1 * 2.0 - 3.0), 0.05));
    }
    #[test]
    fn upright_and_turned_stay_as_they_were() {
        let p = Pose::of(&json!({}));
        assert!(p.flat() && p.lay(200.0, 80.0).map.is_none() && p.lay(200.0, 80.0).bw == 200.0);
        let p = Pose::of(&json!({ "rotation": 90 }));
        let l = p.lay(200.0, 80.0);
        assert!(!p.flat() && !p.shaped() && l.map.is_none() && l.bw.round() == 80.0 && near(l.quad[0], (80.0, 0.0), 0.01));
    }
    #[test]
    fn leaned_the_far_side_is_smaller() {
        let l = Pose::of(&json!({ "tiltY": 45 })).lay(300.0, 100.0);
        let (left, right) = (l.quad[3].1 - l.quad[0].1, l.quad[2].1 - l.quad[1].1);
        assert!(left > 100.0 && right < 100.0 && l.bw < 300.0, "{l:?}");
        // (leaned back: its top is the far one)
        let l = Pose::of(&json!({ "tiltX": -45 })).lay(300.0, 100.0);
        assert!(l.quad[1].0 - l.quad[0].0 < l.quad[2].0 - l.quad[3].0, "{l:?}");
    }
    #[test]
    fn nonsense_lies_flat() {
        for o in [json!({ "corners": [1, 2] }), json!({ "corners": "x" }), json!({ "corners": [1.2, 0, -1.2, 0, 0, 0, 0, 0] }), json!({ "tiltX": "a", "tiltY": null })] {
            let l = Pose::of(&o).lay(120.0, 60.0);
            assert!(l.map.is_none() && l.bw == 120.0 && l.bh == 60.0, "{o}");
        }
        let far = Pose::of(&json!({ "tiltX": 900, "tiltY": -900 }));
        assert_eq!(far.tilt, (LEAN, -LEAN));
        for (w, h) in [(1500.0, 60.0), (60.0, 900.0), (300.0, 300.0)] { assert!(far.fits(w, h) == far.lay(w, h).map.is_some()); }
    }
    #[test]
    fn its_picture_fills_its_corners() {
        let mut src = Pixmap::new(200, 100).unwrap();
        src.fill(tiny_skia::Color::from_rgba8(200, 100, 50, 255));
        for (o, big) in [(json!({ "tiltY": 40 }), 1.0), (json!({ "corners": [0.1, 0.2, 0, 0, 0, 0.3, 0, 0], "rotation": 20 }), 1.0), (json!({ "tiltX": 60 }), 1.0)] {
            let l = Pose::of(&o).lay(200.0, 100.0);
            let mut pm = Pixmap::new(l.bw.ceil() as u32, l.bh.ceil() as u32).unwrap();
            put(&mut pm.as_mut(), &src, &Pose::of(&o), 200.0, 100.0, big);
            let area: f32 = (0..4).map(|n| { let (a, b) = (l.quad[n], l.quad[(n + 1) % 4]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>().abs() / 2.0;
            let seen: f32 = pm.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).sum();
            assert!((seen - area).abs() < area * 0.02, "{o}: {seen} of {area}");
            assert!(pm.data().chunks_exact(4).filter(|p| p[3] == 255).all(|p| (p[0] as i32 - 200).abs() < 2 && (p[2] as i32 - 50).abs() < 2));
        }
    }
    /// (a wide visualiser on a sharp screen, every frame of it; release only)
    #[test]
    fn laying_one_down_is_quick() {
        if cfg!(debug_assertions) { return; }
        let src = Pixmap::new(1800, 400).unwrap();
        let pose = Pose::of(&json!({ "tiltY": 35, "tiltX": 20 }));
        let l = pose.lay(900.0, 200.0);
        let mut pm = Pixmap::new((l.bw * 2.0) as u32, (l.bh * 2.0) as u32).unwrap();
        // (the quickest of ten: what it takes, not what else the computer was doing)
        let ms = (0..10).map(|_| { let t = std::time::Instant::now(); put(&mut pm.as_mut(), &src, &pose, 900.0, 200.0, 2.0); t.elapsed().as_secs_f32() * 1000.0 }).fold(f32::MAX, f32::min);
        eprintln!("laid down in {ms:.2} ms");
        assert!(ms < 25.0, "{ms} ms");
    }
}
