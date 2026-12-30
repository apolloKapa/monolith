//! One menu turning into another as a liquid would (Menu opening → One menu into another →
//! Absorbed): the box's front pulls ahead and its back catches up, its corners round off like a
//! drop's on the way, and it settles with a little give. A menu that's part of the frame stretches
//! off it, a neck between them that thins and lets go; one going into the frame is taken in the
//! same way. Nothing in a menu is stretched (as in morph.rs): only the shape flows, the pictures
//! fade from the one to the other at their own size.
//!
//! The shape is a distance to its edge: the box, the necks and the frame's sides melted together
//! (`round`, a fillet between two shapes). Worked out for squares of 8 px first, and pixel by
//! pixel only along the edge, so a frame is mostly plain copying.

use crate::morph::{mix, Pic, Skin};

/// where a menu is: its box on the screen, its corners (logical), and which sides of it are part of
/// the frame (top, bottom, left, right), the one it comes out of first
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct End { pub rect: [f32; 4], pub r: f32, pub sides: [bool; 4], pub out_of: Option<u8> }

/// how it's drawn: the curve between a menu and the frame (logical), the frame's fill and its line
/// (the buffer's byte order; how wide, logical), and whether shapes are round at all in this style
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub ear: f32, pub fill: u32, pub line: Option<(u32, f32)>, pub soft: bool,
    /// one of the two is glass: its pane is a box, so the box stays straight
    pub glass: bool }

/// how much further than the two boxes it can reach (logical)
pub const REACH: f32 = 60.0;
/// how far into the frame a menu that's part of it goes on, so it stretches before it lets go
const DEEP: f32 = 40.0;
/// how long a neck gets before it lets go (logical): further away there's none
const SNAP: f32 = 190.0;
/// how far along a neck is broken in the middle; from there on its two ends draw back
const BREAK: f32 = 0.62;

fn smooth(a: f32, b: f32, x: f32) -> f32 { let k = ((x - a) / (b - a)).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }
/// from 0 to 1, a little past it and back
fn spring(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); if u >= 1.0 { 1.0 } else { let k = 1.0 - (-6.5 * u).exp() * (3.8 * u).cos(); k + (1.0 - k) * smooth(0.8, 1.0, u) } }
fn ahead(t: f32) -> f32 { spring(t.clamp(0.0, 1.0).powf(1.18)) }
fn behind(t: f32) -> f32 { spring(((t - 0.06) / 0.94).clamp(0.0, 1.0).powf(1.4)) }
/// how much like a drop it is: gone by the time the box is where it goes (its corners were still
/// round long after)
fn drop_like(t: f32) -> f32 { smooth(0.0, 0.14, t) * (1.0 - smooth(0.2, 0.52, t)) }

/// the shape at one moment, in whatever measure it was asked for
pub struct Shape {
    /// the menu's box (x0, y0, x1, y1), and as drawn, going on into the frame where it's part of it
    pub see: [f32; 4],
    body: [f32; 4],
    r: f32,
    /// how far the middle runs ahead of the ends, and which way
    lean: f32, down: bool,
    /// the frame's sides there: which, where, the fillet with the box; from and to along it that's open
    planes: Vec<Plane>,
    necks: Vec<Neck>,
}
struct Plane { side: u8, at: f32, k: f32, a: f32, b: f32 }
/// (`far`: broken, the end that's the menu's; `r`: how round its ends are then)
struct Neck { plane: usize, bx: [f32; 4], far: Option<[f32; 4]>, r: f32, k: f32, kb: f32 }

fn boxed(x: f32, y: f32, b: &[f32; 4], r: f32) -> f32 {
    let (hw, hh) = ((b[2] - b[0]) / 2.0, (b[3] - b[1]) / 2.0);
    let r = r.min(hw).min(hh).max(0.0);
    let (qx, qy) = ((x - (b[0] + b[2]) / 2.0).abs() - hw + r, (y - (b[1] + b[3]) / 2.0).abs() - hh + r);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (if ox > 0.0 && oy > 0.0 { (ox * ox + oy * oy).sqrt() } else { ox + oy }) + qx.max(qy).min(0.0) - r
}
/// two shapes as one, with a fillet of `k` where they meet
#[inline]
fn round(a: f32, b: f32, k: f32) -> f32 {
    if k < 0.05 || a >= k || b >= k { return a.min(b); }
    let (u, v) = (k - a, k - b);
    a.min(b).max(k) - (u * u + v * v).sqrt()
}
/// how far out of the frame's side a place is
#[inline]
fn out(side: u8, at: f32, x: f32, y: f32) -> f32 { match side { 0 => y - at, 1 => at - y, 2 => x - at, _ => at - x } }

impl Shape {
    /// `t` of the way from `a` to `b`, `s` pixels to their measure, from `o` (the canvas's corner)
    pub fn at(a: &End, b: &End, t: f32, s: f32, o: (f32, f32), look: &Look) -> Shape {
        let t = t.clamp(0.0, 1.0);
        let px = |r: &[f32; 4]| [(r[0] - o.0) * s, (r[1] - o.1) * s, (r[0] + r[2] - o.0) * s, (r[1] + r[3] - o.1) * s];
        let (ra, rb) = (px(&a.rect), px(&b.rect));
        // (which side of the frame each side of a box is: x0 left, y0 top, x1 right, y1 bottom)
        const SIDE: [usize; 4] = [2, 0, 3, 1];
        let (mut see, mut body) = ([0.0; 4], [0.0; 4]);
        for i in 0..4 {
            let away = if i < 2 { rb[i] < ra[i] } else { rb[i] > ra[i] };
            let k = if away { ahead(t) } else { behind(t) };
            see[i] = ra[i] + (rb[i] - ra[i]) * k;
            let deep = |e: &End| if e.sides[SIDE[i]] { DEEP * s * if i < 2 { -1.0 } else { 1.0 } } else { 0.0 };
            let (p, q) = (ra[i] + deep(a), rb[i] + deep(b));
            body[i] = p + (q - p) * k;
        }
        let mid = drop_like(t);
        let (w, h) = (see[2] - see[0], see[3] - see[1]);
        let r0 = a.r + (b.r - a.r) * smooth(0.0, 0.5, t);
        let r = r0 * s + if look.soft { (w.min(h) * 0.16).clamp(0.0, 60.0 * s) * mid } else { 0.0 };
        let (dx, dy) = ((rb[0] + rb[2] - ra[0] - ra[2]) / 2.0, (rb[1] + rb[3] - ra[1] - ra[3]) / 2.0);
        let down = dy.abs() >= dx.abs();
        let far = if down { dy } else { dx };
        let lean = if look.soft && !look.glass { far.signum() * (far.abs() * 0.1).min(18.0 * s) * mid } else { 0.0 };
        let mut sh = Shape { see, body, r, lean, down, planes: Vec::new(), necks: Vec::new() };
        let ear = look.ear * s;
        for (e, rect, leaving) in [(a, &ra, true), (b, &rb, false)] {
            for side in 0..4u8 {
                if !e.sides[side as usize] { continue; }
                let i = [1usize, 3, 0, 2][side as usize];
                let at = rect[i];
                // (how far the box has left it: under 0, still in it)
                let edge = body[i];
                let gap = match side { 0 | 2 => edge - at, _ => at - edge };
                let k = ear * (1.0 - gap / ear.max(1.0)).clamp(0.0, 1.0);
                let (lo, hi) = if side < 2 { (0, 2) } else { (1, 3) };
                let n = sh.planes.len();
                let (mut from, mut to) = if gap <= ear { (see[lo], see[hi]) } else { (f32::MAX, f32::MIN) };
                // (the neck: as wide as the menu while it's part of the frame, thinner the further it's
                // stretched, broken in the middle past a length, its ends drawn back into the two. By
                // the clock too: a menu that stops near the frame lets go of it all the same)
                let gone = (gap / (SNAP * s)).max(if leaving { (t - 0.02) / 0.46 } else { (0.84 - t) / 0.5 }).clamp(0.0, 1.0);
                if look.soft && e.out_of == Some(side) && gone < 1.0 {
                    let c = (rect[lo] + rect[hi]) / 2.0;
                    let c = c + ((see[lo] + see[hi]) / 2.0 - c) * smooth(0.0, 60.0 * s, gap) * 0.5;
                    let half = ((rect[hi] - rect[lo]) / 2.0).min((see[hi] - see[lo]) / 2.0);
                    let back = smooth(BREAK, 1.0, gone);
                    let hw = (half + (half.min(9.0 * s) - half) * smooth(0.0, BREAK, gone)) * (1.0 - 0.7 * back);
                    let reach = 26.0 * s + r;
                    // (an end of it from the frame `a` long, and one from the menu)
                    let part = |from: f32, to: f32| { let (p, q) = (from.min(to), from.max(to)); if side < 2 { [c - hw, p, c + hw, q] } else { [p, c - hw, q, c + hw] } };
                    let dir = if matches!(side, 0 | 2) { 1.0 } else { -1.0 };
                    let (root, tip) = (at - dir * DEEP * s, edge + dir * reach);
                    let long = gap.max(0.0) / 2.0 * (1.0 - back);
                    let (bx, far) = if back > 0.0 { (part(root, at + dir * long), Some(part(edge - dir * long, tip))) } else { (part(root, tip), None) };
                    // (big curves at both its ends as it stretches: thinnest half way between the two)
                    let k = ear.max(gap * 0.5).min(hw * (1.3 + 3.4 * smooth(0.2, BREAK, gone))) * (1.0 - back);
                    sh.necks.push(Neck { plane: n, bx, far, r: hw * smooth(0.0, 0.1, back), k, kb: k * smooth(0.0, 40.0 * s, gap) });
                    from = from.min(c - hw - k); to = to.max(c + hw + k);
                }
                sh.planes.push(Plane { side, at, k, a: from - ear - 2.0, b: to + ear + 2.0 });
            }
        }
        sh
    }

    /// how far (x, y) is out of the shape (under 0: in it), the frame's sides part of it
    #[inline]
    pub fn dist(&self, x: f32, y: f32) -> f32 {
        let (mut bx, mut by) = (x, y);
        if self.lean != 0.0 {
            let b = &self.body;
            let u = if self.down { (x - (b[0] + b[2]) / 2.0) / ((b[2] - b[0]) / 2.0).max(1.0) } else { (y - (b[1] + b[3]) / 2.0) / ((b[3] - b[1]) / 2.0).max(1.0) };
            let l = self.lean * (1.0 - (u * u).min(1.0));
            if self.down { by -= l } else { bx -= l }
        }
        let m = boxed(bx, by, &self.body, self.r);
        let mut d = m;
        for p in &self.planes { let f = out(p.side, p.at, x, y); d = d.min(round(m, f, p.k)); }
        for n in &self.necks {
            let p = &self.planes[n.plane];
            let c = boxed(x, y, &n.bx, n.r);
            let f = n.far.as_ref().map_or(c, |b| boxed(x, y, b, n.r));
            d = d.min(round(c, out(p.side, p.at, x, y), n.k)).min(round(f, m, n.kb));
        }
        d
    }
    /// how far out of the frame it is there (far: no side of it is near), and whether the frame's
    /// own line is to be left alone there
    #[inline]
    fn frame(&self, x: f32, y: f32, lw: f32) -> (f32, bool) {
        let (mut near, mut keep) = (f32::MAX, false);
        for p in &self.planes {
            let v = out(p.side, p.at, x, y);
            near = near.min(v);
            let u = if p.side < 2 { x } else { y };
            keep |= v < -lw || (v < 0.0 && (u < p.a || u > p.b));
        }
        (near, keep)
    }
}

/// a menu's outline from its edge in, a pixel at a time: read off the middle of its sides
fn outline(p: &Pic, sk: &Skin, n: usize) -> Vec<u32> {
    (0..n).map(|d| {
        let mut seen: Vec<(u32, u32)> = Vec::new();
        for i in 1..12 {
            let y = p.h * i / 12;
            for x in [d, p.w.saturating_sub(1 + d)] {
                let v = p.at(x.min(p.w - 1), y);
                match seen.iter_mut().find(|s| s.0 == v) { Some(s) => s.1 += 1, None => seen.push((v, 1)) }
            }
        }
        seen.into_iter().max_by_key(|s| (s.1, s.0)).map_or(sk.base, |s| s.0)
    }).collect()
}

/// a menu as the journey needs it: its picture, its panel, its outline
pub struct Side<'a> { pub pic: &'a Pic, pub sk: &'a Skin, pub end: &'a End }

/// a frame of it, `t` of the way. `s`: pixels to the logical measure; `o`: the canvas's corner on
/// the screen (logical). Gives back the box as drawn, on the screen, and its corners
#[allow(clippy::too_many_arguments)]
pub fn draw(canvas: &mut [u8], cw: usize, ch: usize, old: &Side, new: Option<&Side>, to: &End, t: f32, s: f32, o: (f32, f32), look: &Look) -> ([f32; 4], f32) {
    let sh = Shape::at(old.end, to, t, s, o, look);
    let see = [sh.see[0] / s + o.0, sh.see[1] / s + o.1, (sh.see[2] - sh.see[0]) / s, (sh.see[3] - sh.see[1]) / s];
    let whole = |p: &Pic| p.w > 1 && p.h > 1 && p.px.len() >= p.w * p.h * 4;
    let see = (see, sh.r / s);
    if canvas.len() < cw * ch * 4 || !whole(old.pic) { return see; }
    let new = new.filter(|n| whole(n.pic));
    let k256 = |v: f32| (v * 256.0) as u32;
    let (ko, kn, ks) = if new.is_some() { (k256(1.0 - smooth(0.0, 0.3, t)), k256(smooth(0.3, 0.72, t)), k256(smooth(0.0, 0.6, t))) } else { (256, 0, 0) };
    let lw = look.line.map_or(0.0, |l| l.1 * s);
    let n = ((5.0 * s) as usize).max(lw.ceil() as usize + 1) + 1;
    let framed: Vec<u32> = (0..n).map(|d| look.line.map_or(look.fill, |(c, w)| mix(look.fill, c, k256((w * s - d as f32).clamp(0.0, 1.0))))).collect();
    let lines = |m: &Side| if m.end.out_of.is_some() { framed.clone() } else { outline(m.pic, m.sk, n) };
    let rim: Vec<u32> = match new { Some(m) => lines(old).iter().zip(&lines(m)).map(|(a, b)| mix(*a, *b, ks)).collect(), None => lines(old) };
    let base = new.map_or(old.sk.base, |m| mix(old.sk.base, m.sk.base, ks));
    // (the ends are the menus' own pictures, their corners too: in and out of them over a few frames)
    let (ends, own) = match new { Some(m) if t > 0.5 => (smooth(0.84, 1.0, t), m), _ => (1.0 - smooth(0.0, 0.1, t), old) };
    let own = (ends > 0.0 && own.end.out_of.is_none()).then_some((own, k256(ends)));
    // (each picture in the middle of the box, at its own size)
    let mid = |p: &Pic| ((((sh.see[0] + sh.see[2]) - p.w as f32) / 2.0).round() as i64, (((sh.see[1] + sh.see[3]) - p.h as f32) / 2.0).round() as i64);
    let (oo, on) = (mid(old.pic), new.map(|m| mid(m.pic)));
    let (sx, sy) = (sh.see[0].round() as i64, sh.see[1].round() as i64);
    let (bw, bh) = (sh.see[2].round() as i64 - sx, sh.see[3].round() as i64 - sy);
    let inside = |v: u32, x: i64, y: i64| -> u32 {
        let mut v = v;
        for (m, at, k) in [(Some(old), Some(oo), ko), (new, on, kn)] {
            let (Some(m), Some(at)) = (m, at) else { continue };
            if k == 0 { continue; }
            let (px, py) = (x - at.0, y - at.1);
            if px < 0 || py < 0 || px >= m.pic.w as i64 || py >= m.pic.h as i64 { continue; }
            if m.sk.edge[py as usize * m.pic.w + px as usize] { continue; }
            v = mix(v, m.pic.at(px as usize, py as usize), k);
        }
        v
    };
    // (a row of one of them laid over a stretch well inside the box: its pixels straight across,
    // the outline's own left out)
    let lay = |row: &mut [u8], x0: i64, y: i64| {
        for (m, at, k) in [(Some(old), Some(oo), ko), (new, on, kn)] {
            let (Some(m), Some(at)) = (m, at) else { continue };
            let (px, py, w) = (x0 - at.0, y - at.1, m.pic.w as i64);
            if k == 0 || py < 0 || py >= m.pic.h as i64 { continue; }
            let (a, b) = ((-px).max(0), (w - px).min(row.len() as i64 / 4));
            if a >= b { continue; }
            let from = (py * w + px + a) as usize;
            let n = (b - a) as usize;
            let (src, edge) = (&m.pic.px[from * 4..(from + n) * 4], &m.sk.edge[from..from + n]);
            for ((d, p), e) in row[a as usize * 4..b as usize * 4].chunks_exact_mut(4).zip(src.chunks_exact(4)).zip(edge) {
                if *e { continue; }
                let v = u32::from_ne_bytes([p[0], p[1], p[2], p[3]]);
                let v = if k >= 256 { v } else { mix(u32::from_ne_bytes([d[0], d[1], d[2], d[3]]), v, k) };
                d.copy_from_slice(&v.to_ne_bytes());
            }
        }
    };
    const CELL: usize = 8;
    // (in a few strips at once: a menu's a million pixels, and there's a frame every few ms)
    let strip = |canvas: &mut [u8], top: usize| {
    let ch = canvas.len() / 4 / cw;
    for y0 in (0..ch).step_by(CELL) {
      // (a stretch of squares well inside, filled in one go)
      let mut run: Option<usize> = None;
      let plain = |canvas: &mut [u8], a: usize, b: usize| for y in y0..(y0 + CELL).min(ch) {
        let row = &mut canvas[(y * cw + a) * 4..(y * cw + b) * 4];
        for px in row.chunks_exact_mut(4) { px.copy_from_slice(&base.to_ne_bytes()); }
        lay(row, a as i64, (y + top) as i64);
      };
      for x0 in (0..cw).step_by(CELL) {
        let (x1, y1) = ((x0 + CELL).min(cw), (y0 + CELL).min(ch));
        let c = (x0 as f32 + CELL as f32 / 2.0, (y0 + top) as f32 + CELL as f32 / 2.0);
        let d = sh.dist(c.0, c.1);
        let (near, _) = sh.frame(c.0, c.1, lw);
        // (well inside, and clear of the frame: the menus' own pixels and the panel's colour)
        if d < -(n as f32 + CELL as f32) && near > 24.0 * s + CELL as f32 { run.get_or_insert(x0); if x1 < cw { continue; } }
        if let Some(a) = run.take() { let b = if d < -(n as f32 + CELL as f32) && near > 24.0 * s + CELL as f32 { x1 } else { x0 }; plain(canvas, a, b); if b == x1 { continue; } }
        if d > CELL as f32 { continue; }
        for y in y0..y1 { for x in x0..x1 {
            let (fx, fy) = (x as f32 + 0.5, (y + top) as f32 + 0.5);
            let (near, keep) = sh.frame(fx, fy, lw);
            if keep { continue; }
            let d = sh.dist(fx, fy);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let deep = (-d - 0.5).max(0.0);
            let i = deep as usize;
            // (near the frame it's the frame: its colour, its line)
            let kf = if near < f32::MAX { k256(1.0 - (near / (24.0 * s)).clamp(0.0, 1.0)) } else { 0 };
            let step = |r: &[u32], b: u32| if i + 1 < n { mix(r[i], r[i + 1], k256(deep - i as f32)) } else { b };
            let mut v = mix(step(&rim, base), step(&framed, look.fill), kf);
            if deep >= n as f32 - 1.0 { v = inside(v, x as i64, (y + top) as i64); }
            if cover < 1.0 { v = mix(0, v, k256(cover)); }
            if let Some((m, k)) = own {
                if let Some((p, true)) = m.sk.panel(m.pic, x as i64 - sx, (y + top) as i64 - sy, bw, bh) { v = mix(v, p, k); }
            }
            let at = (y * cw + x) * 4;
            canvas[at..at + 4].copy_from_slice(&v.to_ne_bytes());
        } }
      }
    }
    };
    let each = ch.div_ceil(STRIPS).next_multiple_of(CELL).max(CELL) * cw * 4;
    std::thread::scope(|sc| {
        let mut parts = canvas[..cw * ch * 4].chunks_mut(each).enumerate();
        let first = parts.next();
        for (i, part) in parts { let strip = &strip; sc.spawn(move || strip(part, i * each / 4 / cw)); }
        if let Some((_, part)) = first { strip(part, 0); }
    });
    see
}
/// how many strips a frame is drawn in at once
const STRIPS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;
    const A: End = End { rect: [734.0, 46.0, 1060.0, 636.0], r: 17.0, sides: [true, false, false, false], out_of: Some(0) };
    const B: End = End { rect: [664.0, 287.0, 1160.0, 875.0], r: 17.0, sides: [false; 4], out_of: None };
    const C: End = End { rect: [40.0, 700.0, 500.0, 600.0], r: 17.0, sides: [false; 4], out_of: None };
    const L: Look = Look { ear: 18.0, fill: 0xff20_1010, line: Some((0xffff_a0a0, 2.0)), soft: true, glass: false };

    fn pic(w: usize, h: usize, c: [u8; 4]) -> Pic {
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { let edge = x < 2 || y < 2 || x >= w - 2 || y >= h - 2; px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&if edge { [250, 250, 250, 255] } else { c }); } }
        Pic { px, w, h }
    }

    /// it starts as the one box and ends as the other, and is never out of the room its surface has
    #[test]
    fn from_the_one_to_the_other() {
        for (a, b) in [(A, B), (B, A), (B, C), (C, B), (C, A)] {
            for (t, e) in [(0.0, a), (1.0, b)] {
                let sh = Shape::at(&a, &b, t, 1.0, (0.0, 0.0), &L);
                for (i, v) in [e.rect[0], e.rect[1], e.rect[0] + e.rect[2], e.rect[1] + e.rect[3]].into_iter().enumerate() { assert!((sh.see[i] - v).abs() < 0.01, "{:?} {e:?}", sh.see); }
                // (in it, just out of its bottom, and its corner cut)
                let (x, y1) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3]);
                assert!((sh.dist(x, y1 - 3.0) + 3.0).abs() < 0.1 && (sh.dist(x, y1 + 3.0) - 3.0).abs() < 0.1, "{}", sh.dist(x, y1 - 3.0));
                assert!(sh.dist(e.rect[0] + 1.0, y1 - 1.0) > 2.0);
            }
            let bb = crate::morph::bbox(a.rect, b.rect, 2560.0, 1440.0);
            for i in 0..=60 {
                let sh = Shape::at(&a, &b, i as f32 / 60.0, 1.0, (0.0, 0.0), &L);
                let out = REACH + 1.0;
                for x in (0..2560).step_by(20) { for y in (0..1440).step_by(20) {
                    let (fx, fy) = (x as f32, y as f32);
                    if sh.frame(fx, fy, 2.0).1 { continue; }
                    if sh.dist(fx, fy) < 0.0 { assert!(fx > bb[0] as f32 - out && fy > bb[1] as f32 - out && fx < (bb[0] + bb[2]) as f32 + out && fy < (bb[1] + bb[3]) as f32 + out, "{i}: {x},{y} of {bb:?}"); }
                } }
            }
        }
    }

    /// out of the frame: the curves at its foot at first, then a neck that thins and lets go; and the
    /// other way round
    #[test]
    fn a_neck_that_lets_go() {
        let open = |a: &End, b: &End, t: f32| { let sh = Shape::at(a, b, t, 1.0, (0.0, 0.0), &L); (0..2560).filter(|x| sh.dist(*x as f32, 47.0) < 0.0).count() };
        let first = open(&A, &B, 0.0);
        assert!(first > 1060 && first < 1100, "the menu and its curves: {first}");
        let a = open(&A, &B, 0.2);
        assert!(a < first && a > 20, "{first} {a}");
        // (never a long thread between the two: past its length it's broken in the middle)
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let sh = Shape::at(&A, &B, t, 1.0, (0.0, 0.0), &L);
            let gap = sh.body[1] - 46.0;
            let through = (0..2560).any(|x| (47..sh.body[1].max(48.0) as i32).step_by(3).all(|y| sh.dist(x as f32, y as f32) < 0.0));
            assert!(!through || gap < SNAP * 0.8, "{t}: {gap}");
        }
        // (its corners are its own again once it's there)
        let sh = Shape::at(&A, &B, 0.53, 1.0, (0.0, 0.0), &L);
        assert!((sh.r - 17.0).abs() < 0.1 && (sh.see[2] - 1824.0).abs() < 12.0, "{} {:?}", sh.r, sh.see);
        assert_eq!(open(&A, &B, 0.62), 0);
        assert_eq!(open(&B, &A, 0.1), 0);
        assert!(open(&B, &A, 1.0) == first, "{}", open(&B, &A, 1.0));
    }

    /// the journey as a sheet to look at: FLOW_SHEET=file.png
    #[test]
    #[ignore]
    fn sheet() {
        let Ok(to) = std::env::var("FLOW_SHEET") else { return };
        let left = End { rect: [10.0, 500.0, 430.0, 560.0], r: 13.0, sides: [false, false, true, false], out_of: Some(2) };
        let mid = End { rect: [900.0, 400.0, 740.0, 640.0], r: 13.0, sides: [false; 4], out_of: None };
        let top = End { rect: [1500.0, 46.0, 430.0, 560.0], r: 13.0, sides: [true, false, false, false], out_of: Some(0) };
        let (cw, ch, rows) = (2100usize, 1100usize, [(left, mid), (mid, left), (top, mid)]);
        let shots = 12usize;
        let mut out = tiny_skia::Pixmap::new((cw / 5 * 6) as u32, (ch / 5 * 2 * rows.len()) as u32).unwrap();
        for (n, (a, b)) in rows.iter().enumerate() {
            let p = pic(a.rect[2] as usize, a.rect[3] as usize, [40, 24, 24, 255]);
            let q = pic(b.rect[2] as usize, b.rect[3] as usize, [24, 24, 44, 255]);
            let (sp, sq) = (Skin::of(&p, 1.0), Skin::of(&q, 1.0));
            for i in 0..shots {
                let (from, by) = std::env::var("FLOW_AT").ok().and_then(|v| { let (a, b) = v.split_once(' ')?; Some((a.parse().ok()?, b.parse().ok()?)) }).unwrap_or((0.05, 0.055));
                let t = from + i as f32 * by;
                let mut c = vec![0u8; cw * ch * 4];
                for y in 0..ch { for x in 0..cw { let v = if x < 10 || y < 46 { 40 } else { 120 }; c[(y * cw + x) * 4..(y * cw + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]); } }
                let mut m = vec![0u8; cw * ch * 4];
                draw(&mut m, cw, ch, &Side { pic: &p, sk: &sp, end: a }, Some(&Side { pic: &q, sk: &sq, end: b }), b, t, 1.0, (0.0, 0.0), &L);
                let (ox, oy) = (i % 6 * (cw / 5), (n * 2 + i / 6) * (ch / 5));
                let ow = out.width() as usize;
                for y in 0..ch / 5 { for x in 0..cw / 5 {
                    let k = (y * 5 * cw + x * 5) * 4;
                    let (s, d) = (if m[k + 3] > 0 { &m[k..k + 4] } else { &c[k..k + 4] }, ((oy + y) * ow + ox + x) * 4);
                    let v = if x == 0 || y == 0 { [0, 0, 0, 255] } else { [s[0], s[1], s[2], 255] };
                    out.data_mut()[d..d + 4].copy_from_slice(&v);
                } }
            }
        }
        out.save_png(to).unwrap();
    }

    #[test]
    fn the_ends_are_the_pictures() {
        let (p, q) = (pic(1160, 875, [40, 20, 20, 255]), pic(500, 600, [20, 40, 20, 255]));
        let (sp, sq) = (Skin::of(&p, 1.0), Skin::of(&q, 1.0));
        let (sb, sc) = (End { r: 0.0, ..B }, End { r: 0.0, ..C });
        let (cw, ch) = (1900usize, 1300usize);
        let look = Look { soft: false, ..L };
        let run = |t: f32| { let mut c = vec![0u8; cw * ch * 4]; draw(&mut c, cw, ch, &Side { pic: &p, sk: &sp, end: &sb }, Some(&Side { pic: &q, sk: &sq, end: &sc }), &sc, t, 1.0, (0.0, 100.0), &look); c };
        for (t, m, e) in [(0.0, &p, sb), (1.0, &q, sc)] {
            let c = run(t);
            for y in 0..m.h { for x in 0..m.w {
                let i = ((e.rect[1] as usize - 100 + y) * cw + e.rect[0] as usize + x) * 4;
                let (got, want) = (&c[i..i + 4], &m.px[(y * m.w + x) * 4..(y * m.w + x) * 4 + 4]);
                assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(*b) < 3), "{t}: {x},{y} {got:?} {want:?}");
            } }
            assert_eq!(c.chunks_exact(4).filter(|p| p[3] > 0).count(), m.w * m.h);
        }
        let at = std::time::Instant::now();
        for i in 0..10 { std::hint::black_box(run(i as f32 / 10.0)); }
        eprintln!("a frame: {:?}", at.elapsed() / 10);
        // (each strip meets the next: as drawn in one)
        assert!(run(0.5).chunks_exact(4).filter(|p| p[3] == 255).count() > 250_000);
    }
}
