//! One menu turning into another: a key for a menu pressed while another is open. Before, the
//! old one faded out where it was while the new one zoomed in where it goes, two things at once.
//! Now there's one box: it starts as the old menu, glides to the new one's place and size, and
//! what's in it changes from the one to the other on the way (as the control center's own pages
//! do inside it).
//!
//! The two menus are different surfaces, of different sizes, so the journey is drawn on a surface
//! of its own over both (the box round the two); the old menu goes once that's on screen, the new
//! one's own surface stays clear until the box has arrived, then takes over.
//!
//! The pictures are the menus as they drew themselves, finished. Nothing in them is ever stretched
//! (icons and words pulled wide looked cheap): the box is the menu's own panel, its border and
//! corners as they are and its colour between them, and what was in the old menu fades out of it at
//! its own size, then what's in the new one fades in, at the size and place it ends up. (`frame`, the
//! two pictures fitted to the box, is still the bar's own fall: fall.rs)

use crate::ExactBuffer as _;
use std::time::{Duration, Instant};

use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm};
use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_shm;

/// how much of a menu's edge keeps its shape (logical pixels): more than the roundest corner
const EDGE: f32 = 44.0;

/// a menu's finished picture: premultiplied, the buffer's byte order, `w` × `h` pixels
pub struct Pic { pub px: Vec<u8>, pub w: usize, pub h: usize }
impl Pic {
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> u32 { let i = (y * self.w + x) * 4; u32::from_ne_bytes([self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]) }
}

pub struct Morph {
    pub layer: LayerSurface,
    pool: Option<SlotPool>,
    pub configured: bool,
    /// a frame of it is on screen: the old menu can go
    pub drawn: bool,
    /// the surface's box on the screen (logical: x, y, w, h)
    pub bbox: [i32; 4],
    /// the old menu's box on the screen, and its picture
    from: [f32; 4],
    old: Pic,
    /// the new menu's picture, once it has drawn itself
    pub new: Option<Pic>,
    /// the new menu: its kind (App::menu_rect) and its surface
    pub to_kind: u8,
    pub target: ObjectId,
    /// the panel of each, without what's in it (made once for each picture)
    skins: [Option<Skin>; 2],
    /// the old menu's kind
    pub from_kind: u8,
    /// when it started moving (once the new picture is there)
    t0: Option<Instant>,
    pub born: Instant,
    dur: f32,
    scale: i32,
    /// which one this is (the timer that ends one that never finished)
    pub serial: u64,
    /// the box as drawn last (the blur behind it follows)
    pub now: [f32; 4],
    /// the blur behind it: the menus' corner for it (None: none)
    pub blur_r: Option<i32>,
    /// as a liquid (flow.rs): how the old menu stands and how it's drawn (None: the box glides)
    pub flow: Option<(crate::flow::End, crate::flow::Look)>,
    /// the panes of glass of the old menu and the new one, its own first (Bedrock; empty: not glass)
    pub glass: [Vec<crate::realglass::Pane>; 2],
    /// the box's corners as drawn last
    pub now_r: f32,
}

/// the box round the two menus, on a screen `sw` × `sh`
pub fn bbox(a: [f32; 4], b: [f32; 4], sw: f32, sh: f32) -> [i32; 4] {
    let x0 = a[0].min(b[0]).max(0.0).floor();
    let y0 = a[1].min(b[1]).max(0.0).floor();
    let x1 = (a[0] + a[2]).max(b[0] + b[2]).min(sw).ceil();
    let y1 = (a[1] + a[3]).max(b[1] + b[3]).min(sh).ceil();
    [x0 as i32, y0 as i32, (x1 - x0).max(1.0) as i32, (y1 - y0).max(1.0) as i32]
}

impl Morph {
    #[allow(clippy::too_many_arguments)]
    pub fn new(layer: LayerSurface, bbox: [i32; 4], from: [f32; 4], old: Pic, from_kind: u8, to_kind: u8, target: ObjectId, scale: i32, dur_ms: f32, serial: u64) -> Morph {
        Morph { layer, pool: None, configured: false, drawn: false, bbox, from, old, new: None, skins: [None, None], to_kind, target, from_kind, t0: None, born: Instant::now(), dur: dur_ms.max(1.0), scale, serial, now: from, blur_r: None, flow: None, glass: [Vec::new(), Vec::new()], now_r: 0.0 }
    }

    /// how far along it is (0..1, by the clock; 0 until the new picture is there)
    pub fn t(&self) -> f32 {
        match self.t0 { Some(t) => (t.elapsed().as_secs_f32() * 1000.0 / self.dur).min(1.0), None => 0.0 }
    }

    /// waited too long for the new menu's picture
    pub fn stale(&self) -> bool { self.new.is_none() && self.born.elapsed() > Duration::from_millis(450) }

    /// a frame: the box on its way to `to` (the new menu's box on the screen now), attached; the
    /// caller commits (what goes with the frame: its callback, the blur). False: nothing could be drawn
    pub fn draw(&mut self, shm: &Shm, end: crate::flow::End) -> bool {
        let to = end.rect;
        let s = self.scale.max(1);
        let (w, h) = (self.bbox[2] * s, self.bbox[3] * s);
        if self.pool.is_none() { self.pool = SlotPool::new((w * h * 4) as usize * 2, shm).ok(); }
        let Some(pool) = &mut self.pool else { return false };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return false };
        canvas.fill(0);
        if self.new.is_some() && self.t0.is_none() { self.t0 = Some(Instant::now()); }
        let t = match self.t0 { Some(t0) => (t0.elapsed().as_secs_f32() * 1000.0 / self.dur).min(1.0), None => 0.0 };
        let sf = s as f32;
        let (bx, _) = shape(self.from, to, t);
        self.now = bx;
        let ro = self.glass[0].first().map_or(0.0, |p| p.r);
        let rn = self.glass[1].first().map_or(ro, |p| p.r);
        self.now_r = ro + (rn - ro) * t;
        let at = [(bx[0] - self.bbox[0] as f32) * sf, (bx[1] - self.bbox[1] as f32) * sf, bx[2] * sf, bx[3] * sf];
        if self.skins[0].is_none() { self.skins[0] = Some(Skin::made(&self.old, sf, self.glass[0].first())); }
        if self.skins[1].is_none() { self.skins[1] = self.new.as_ref().map(|n| Skin::made(n, sf, self.glass[1].first())); }
        let new = self.new.as_ref().zip(self.skins[1].as_ref());
        if let (Some((from, look)), Some(sk)) = (&self.flow, &self.skins[0]) {
            let new = new.map(|(pic, sk)| crate::flow::Side { pic, sk, end: &end });
            (self.now, self.now_r) = crate::flow::draw(canvas, w as usize, h as usize, &crate::flow::Side { pic: &self.old, sk, end: from }, new.as_ref(), &end, t, sf, (self.bbox[0] as f32, self.bbox[1] as f32), look);
        } else if let Some(sk) = &self.skins[0] { carry(canvas, w as usize, h as usize, (&self.old, sk), new, at, t); }
        let surf = self.layer.wl_surface();
        surf.set_buffer_scale(s);
        surf.damage_buffer(0, 0, w, h);
        buffer.attach_to(surf).is_ok()
    }
}

impl Morph {
    /// the glass of this frame, in the journey's surface: the box's own, as much as the menus it goes
    /// from and to are glass, and what's glass in each as it fades
    pub fn panes(&self) -> Vec<crate::realglass::Pane> {
        let t = if self.new.is_some() { self.t() } else { 0.0 };
        let ease = |a: f32, b: f32| { let k = ((t - a) / (b - a)).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) };
        let (ko, kn, ks) = if self.flow.is_some() { (1.0 - ease(0.0, 0.3), ease(0.3, 0.72), ease(0.0, 0.6)) } else { (1.0 - ease(0.0, 0.34), ease(0.22, 0.7), ease(0.0, 0.6)) };
        let (x, y, w, h) = (self.now[0] - self.bbox[0] as f32, self.now[1] - self.bbox[1] as f32, self.now[2], self.now[3]);
        let mut v = Vec::new();
        let k = self.glass[0].first().map_or(0.0, |p| p.k * (1.0 - ks)) + self.glass[1].first().map_or(0.0, |p| p.k * ks);
        if let Some(p) = self.glass[if t < 0.5 && !self.glass[0].is_empty() { 0 } else { 1 }].first().or(self.glass[0].first()) {
            let r = self.now_r;
            v.push(crate::realglass::Pane { x, y, w, h, r, k, rows: (0.0, 0.0), corner: if p.r > 0.5 { (p.corner.0 * r / p.r, p.corner.1) } else { p.corner }, ..*p });
        }
        for (g, k) in [(&self.glass[0], ko), (&self.glass[1], kn)] {
            let Some(own) = g.first() else { continue };
            let (dx, dy) = ((w - own.w) / 2.0 - own.x, (h - own.h) / 2.0 - own.y);
            if k <= 0.0 { continue; }
            for p in &g[1..] {
                if p.x + dx < 0.0 || p.y + dy < 0.0 || p.x + dx + p.w > w || p.y + dy + p.h > h { continue; }
                let rows = if p.rows.1 > p.rows.0 { (p.rows.0 + dy + y, p.rows.1 + dy + y) } else { p.rows };
                v.push(crate::realglass::Pane { x: p.x + dx + x, y: p.y + dy + y, k: p.k * k, rows, ..*p });
            }
        }
        v
    }
}

/// the box `t` of the way from `from` to `to` (the shell's standard curve: it leaves at once and
/// settles), and how much of the new menu shows in it: the old one goes over the first part, the
/// new one is all there a little before the box stops
pub fn shape(from: [f32; 4], to: [f32; 4], t: f32) -> ([f32; 4], f32) {
    let e = crate::draw::curve(crate::draw::STANDARD, t.clamp(0.0, 1.0));
    let l = |a: f32, b: f32| a + (b - a) * e;
    let k = ((t - 0.08) / 0.47).clamp(0.0, 1.0);
    ([l(from[0], to[0]), l(from[1], to[1]), l(from[2], to[2]), l(from[3], to[3])], k * k * (3.0 - 2.0 * k))
}

/// a menu's panel: its colour, and which pixels near its edge are its border, its corners or outside
/// it (the rest of the picture is what's in it)
pub struct Skin { pub base: u32, ring: usize, w: usize, h: usize, pub edge: Vec<bool> }

impl Skin {
    /// of a menu that's glass (`pane`: its own) or isn't
    pub fn made(p: &Pic, s: f32, pane: Option<&crate::realglass::Pane>) -> Skin { match pane { Some(g) => Skin::glass(p, s, g), None => Skin::of(p, s) } }
    /// a menu of glass Bedrock draws behind it: all but clear itself, so its colour can be none at
    /// all and its edge doesn't show in how solid it is. (Its colour was taken for a button's, the
    /// commonest thing that isn't clear, and all round it stayed that)
    fn glass(p: &Pic, s: f32, g: &crate::realglass::Pane) -> Skin {
        let (w, h) = (p.w, p.h);
        let ring = ((EDGE * s) as usize).min(w / 2).min(h / 2);
        let mut n: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for d in [9.0f32, 12.0, 15.0] {
            let d = (d * s) as usize;
            if 2 * d + 2 >= w || 2 * d + 2 >= h { continue; }
            for x in (d..w - d).step_by(3) { for y in [d, h - 1 - d] { *n.entry(p.at(x, y)).or_default() += 1; } }
            for y in (d..h - d).step_by(3) { for x in [d, w - 1 - d] { *n.entry(p.at(x, y)).or_default() += 1; } }
        }
        let base = n.iter().max_by_key(|e| (*e.1, *e.0)).map_or(0, |e| *e.0);
        let (gx, gy, hw, hh) = ((g.x + g.w / 2.0) * s, (g.y + g.h / 2.0) * s, g.w * s / 2.0, g.h * s / 2.0);
        let r = (g.r * s).min(hw).min(hh);
        let mut edge = vec![false; w * h];
        for y in 0..h { for x in 0..w {
            if y >= ring && y < h - ring && x >= ring && x < w - ring { continue; }
            let (qx, qy) = ((x as f32 + 0.5 - gx).abs() - hw + r, (y as f32 + 0.5 - gy).abs() - hh + r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            edge[y * w + x] = d > -5.0 * s;
        } }
        Skin { base, ring, w, h, edge }
    }
    pub fn of(p: &Pic, s: f32) -> Skin {
        let (w, h) = (p.w, p.h);
        let ring = ((EDGE * s) as usize).min(w / 2).min(h / 2);
        let px = |x: usize, y: usize| { let i = (y * w + x) * 4; u32::from_ne_bytes([p.px[i], p.px[i + 1], p.px[i + 2], p.px[i + 3]]) };
        // (its colour: the commonest a little inside its edge, where menus have nothing)
        let mut n: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for d in [9.0f32, 12.0, 15.0] {
            let d = (d * s) as usize;
            if 2 * d + 2 >= w || 2 * d + 2 >= h { continue; }
            for x in (d..w - d).step_by(3) { for y in [d, h - 1 - d] { *n.entry(px(x, y)).or_default() += 1; } }
            for y in (d..h - d).step_by(3) { for x in [d, w - 1 - d] { *n.entry(px(x, y)).or_default() += 1; } }
        }
        let alpha = |v: u32| v.to_ne_bytes()[3];
        let base = n.iter().filter(|e| alpha(*e.0) > 0).max_by_key(|e| (*e.1, *e.0)).map(|e| *e.0).unwrap_or_else(|| if w > 0 && h > 0 { px(w / 2, h / 2) } else { 0 });
        // (the border: as far in as `b` of the shape's edge, wherever that is: a rounded or cut
        // corner, a side that curves out to the screen's edge)
        let b = (5.0 * s) as i64;
        let half = alpha(base) / 2;
        let gone = |x: i64, y: i64| x < 0 || y < 0 || x >= w as i64 || y >= h as i64 || alpha(px(x as usize, y as usize)) < half.max(1);
        let mut edge = vec![false; w * h];
        for y in 0..h {
            let inner = y >= ring && y < h - ring;
            let mut x = 0;
            while x < w {
                if inner && x >= ring && x < w - ring { x = w - ring; continue; }
                let (i, j) = (x as i64, y as i64);
                let c = b * 7 / 10;
                edge[y * w + x] = gone(i, j) || gone(i - b, j) || gone(i + b, j) || gone(i, j - b) || gone(i, j + b)
                    || gone(i - c, j - c) || gone(i + c, j - c) || gone(i - c, j + c) || gone(i + c, j + c);
                x += 1;
            }
        }
        Skin { base, ring, w, h, edge }
    }
    /// the panel at (x, y) of a box `bw` × `bh`: its own pixel where that's its edge (true), else
    /// its colour. None: not in the box
    pub fn panel(&self, p: &Pic, x: i64, y: i64, bw: i64, bh: i64) -> Option<(u32, bool)> {
        if x < 0 || y < 0 || x >= bw || y >= bh { return None; }
        let side = |d: i64, len: i64, pic: usize| -> i64 { let m = (self.ring as i64).min(len / 2); if d < m { d } else if d >= len - m { pic as i64 - (len - d) } else { -1 } };
        let (c, r) = (side(x, bw, self.w), side(y, bh, self.h));
        if c < 0 && r < 0 { return Some((self.base, false)); }
        let (sx, sy) = (if c < 0 { self.w / 2 } else { c as usize }, if r < 0 { self.h / 2 } else { r as usize });
        Some(if self.edge[sy * self.w + sx] { (p.at(sx, sy), true) } else { (self.base, false) })
    }
}

#[inline]
pub fn mix(a: u32, b: u32, k: u32) -> u32 {
    let i = 256 - k;
    ((((a & 0x00ff_00ff) * i + (b & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff) | ((((a >> 8) & 0x00ff_00ff) * i + ((b >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00)
}

/// a frame of one menu turning into another, `t` of the way: the box at `at` (x, y, w, h; pixels of
/// the canvas), each menu's picture in its middle at its own size
pub fn carry(canvas: &mut [u8], cw: usize, ch: usize, old: (&Pic, &Skin), new: Option<(&Pic, &Skin)>, at: [f32; 4], t: f32) {
    let ok = |p: &Pic, s: &Skin| p.w > 1 && p.h > 1 && p.px.len() >= p.w * p.h * 4 && (s.w, s.h) == (p.w, p.h);
    let [x, y, w, h] = at;
    if w < 2.0 || h < 2.0 || canvas.len() < cw * ch * 4 || !ok(old.0, old.1) { return; }
    let new = new.filter(|n| ok(n.0, n.1));
    let ease = |a: f32, b: f32| { let k = ((t - a) / (b - a)).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) };
    // (the old one's things out first, then the new one's in: both at once read as a jumble)
    let ko = if new.is_some() { ((1.0 - ease(0.0, 0.34)) * 256.0) as u32 } else { 256 };
    let kn = if new.is_some() { (ease(0.22, 0.7) * 256.0) as u32 } else { 0 };
    let ks = if new.is_some() { (ease(0.0, 0.6) * 256.0) as u32 } else { 0 };
    let (bx, by) = (x.round() as i64, y.round() as i64);
    let (bw, bh) = (((x + w).round() as i64 - bx).max(1), ((y + h).round() as i64 - by).max(1));
    let (x0, x1) = (bx.max(0), (bx + bw).min(cw as i64));
    let (y0, y1) = (by.max(0), (by + bh).min(ch as i64));
    if x1 <= x0 || y1 <= y0 { return; }
    // (a place in the box as a place in the picture: the outer ring one to one from its own side;
    // -1: between them, the panel's plain colour)
    let side = |d: i64, len: i64, pic: usize, ring: usize| -> i64 {
        let m = (ring as i64).min(len / 2);
        if d < m { d } else if d >= len - m { pic as i64 - (len - d) } else { -1 }
    };
    struct Of<'a> { px: &'a [u8], sk: &'a Skin, w: usize, h: usize, cols: Vec<(i64, i64)> }
    let part = |(p, sk): (&'_ Pic, &'_ Skin)| -> Vec<(i64, i64)> {
        let off = (p.w as i64 - bw).div_euclid(2);
        (x0..x1).map(|px| { let d = px - bx; let i = d + off; (side(d, bw, p.w, sk.ring), if i >= 0 && i < p.w as i64 { i } else { -1 }) }).collect()
    };
    let o = Of { px: &old.0.px, sk: old.1, w: old.0.w, h: old.0.h, cols: part(old) };
    let n = new.map(|n| Of { px: &n.0.px, sk: n.1, w: n.0.w, h: n.0.h, cols: part(n) });
    let get = |px: &[u8], i: usize| u32::from_ne_bytes([px[i], px[i + 1], px[i + 2], px[i + 3]]);
    for py in y0..y1 {
        let d = py - by;
        let row = |f: &Of| -> (i64, i64) { let i = d + (f.h as i64 - bh).div_euclid(2); (side(d, bh, f.h, f.sk.ring), if i >= 0 && i < f.h as i64 { i } else { -1 }) };
        let (ro, rn) = (row(&o), n.as_ref().map(&row));
        // (the panel there: its edge's pixel, or its colour. A side's ring runs along the middle of
        // the picture's side)
        let skin = |f: &Of, i: usize, r: (i64, i64)| -> (u32, bool) {
            let (c, y) = (f.cols[i].0, r.0);
            if c < 0 && y < 0 { return (f.sk.base, false); }
            let (sx, sy) = (if c < 0 { (f.w / 2) as i64 } else { c }, if y < 0 { (f.h / 2) as i64 } else { y });
            let k = sy as usize * f.w + sx as usize;
            if f.sk.edge[k] { (get(f.px, k * 4), true) } else { (f.sk.base, false) }
        };
        let inside = |f: &Of, i: usize, r: (i64, i64)| -> Option<u32> {
            let (c, y) = (f.cols[i].1, r.1);
            if c < 0 || y < 0 { return None; }
            let k = y as usize * f.w + c as usize;
            (!f.sk.edge[k]).then(|| get(f.px, k * 4))
        };
        let out = &mut canvas[(py as usize * cw + x0 as usize) * 4..(py as usize * cw + x1 as usize) * 4];
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            let (so, eo) = skin(&o, i, ro);
            let mut v = so;
            let mut rim = eo;
            if let (Some(n), Some(rn)) = (&n, rn) {
                if ks > 0 { let (sn, en) = skin(n, i, rn); v = if ks >= 256 { sn } else { mix(so, sn, ks) }; rim = if ks >= 256 { en } else { eo || en }; }
            }
            if !rim {
                if ko > 0 { if let Some(c) = inside(&o, i, ro) { v = if ko >= 256 { c } else { mix(v, c, ko) }; } }
                if kn > 0 { if let Some(c) = n.as_ref().zip(rn).and_then(|(n, r)| inside(n, i, r)) { v = if kn >= 256 { c } else { mix(v, c, kn) }; } }
            }
            px.copy_from_slice(&v.to_ne_bytes());
        }
    }
}

/// where along a picture `pic` long a place `d` along a box `len` long is: the outer `m` at each
/// end one to one, the middle stretched over what's left
#[inline]
fn fit(d: f32, len: f32, pic: f32, m: f32) -> f32 {
    if d < m { d } else if d > len - m { pic - (len - d) } else { m + (d - m) * ((pic - 2.0 * m) / (len - 2.0 * m).max(1.0)) }
}

/// the box at `at` (x, y, w, h; pixels of the canvas) with the old picture in it, the new one
/// `k` of the way in over it
pub fn frame(canvas: &mut [u8], cw: usize, ch: usize, old: &Pic, new: Option<&Pic>, at: [f32; 4], k: f32, edge: f32) {
    let [x, y, w, h] = at;
    if w < 2.0 || h < 2.0 || canvas.len() < cw * ch * 4 || old.px.len() < old.w * old.h * 4 { return; }
    let new = new.filter(|n| n.px.len() >= n.w * n.h * 4 && n.w > 0 && n.h > 0);
    let kn = if new.is_some() { (k.clamp(0.0, 1.0) * 256.0) as u32 } else { 0 };
    let (x0, x1) = ((x.round() as i64).max(0), ((x + w).round() as i64).min(cw as i64));
    let (y0, y1) = ((y.round() as i64).max(0), ((y + h).round() as i64).min(ch as i64));
    if x1 <= x0 || y1 <= y0 { return; }
    // (where each column of the box is in each picture: worked out once, the same on every row)
    let cols = |p: &Pic| -> Vec<u32> {
        let m = edge.min(w / 2.0).min(p.w as f32 / 2.0).max(0.0);
        (x0..x1).map(|px| (fit(px as f32 + 0.5 - x, w, p.w as f32, m).max(0.0) as usize).min(p.w - 1) as u32).collect()
    };
    let row_of = |p: &Pic, py: i64| -> usize {
        let m = edge.min(h / 2.0).min(p.h as f32 / 2.0).max(0.0);
        (fit(py as f32 + 0.5 - y, h, p.h as f32, m).max(0.0) as usize).min(p.h - 1)
    };
    if old.w == 0 || old.h == 0 { return; }
    let oc = cols(old);
    let nc = new.map(cols);
    let ik = 256 - kn;
    for py in y0..y1 {
        let orow = &old.px[row_of(old, py) * old.w * 4..];
        let nrow = new.map(|n| &n.px[row_of(n, py) * n.w * 4..]);
        let out = &mut canvas[(py as usize * cw + x0 as usize) * 4..(py as usize * cw + x1 as usize) * 4];
        match (nrow, &nc) {
            (Some(nrow), Some(nc)) if kn > 0 => {
                for (i, px) in out.chunks_exact_mut(4).enumerate() {
                    let (a, b) = (oc[i] as usize * 4, nc[i] as usize * 4);
                    let n = u32::from_ne_bytes([nrow[b], nrow[b + 1], nrow[b + 2], nrow[b + 3]]);
                    let v = if kn >= 256 { n } else {
                        let o = u32::from_ne_bytes([orow[a], orow[a + 1], orow[a + 2], orow[a + 3]]);
                        ((((o & 0x00ff_00ff) * ik + (n & 0x00ff_00ff) * kn) >> 8) & 0x00ff_00ff) | ((((o >> 8) & 0x00ff_00ff) * ik + ((n >> 8) & 0x00ff_00ff) * kn) & 0xff00_ff00)
                    };
                    px.copy_from_slice(&v.to_ne_bytes());
                }
            }
            _ => {
                for (i, px) in out.chunks_exact_mut(4).enumerate() {
                    let a = oc[i] as usize * 4;
                    px.copy_from_slice(&orow[a..a + 4]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(w: usize, h: usize, c: [u8; 4]) -> Pic {
        // (a border of its own colour all round, 2 px, so the edges can be told from the middle)
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w {
            let edge = x < 2 || y < 2 || x >= w - 2 || y >= h - 2;
            let v = if edge { [255, 255, 255, 255] } else { c };
            px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&v);
        } }
        Pic { px, w, h }
    }
    fn at(c: &[u8], cw: usize, x: usize, y: usize) -> [u8; 4] { let i = (y * cw + x) * 4; [c[i], c[i + 1], c[i + 2], c[i + 3]] }

    #[test]
    fn starts_as_the_old_and_ends_as_the_new() {
        let (a, b) = ([100.0, 80.0, 200.0, 120.0], [40.0, 20.0, 400.0, 300.0]);
        let (s0, k0) = shape(a, b, 0.0);
        let (s1, k1) = shape(a, b, 1.0);
        assert_eq!((s0, k0), (a, 0.0));
        for i in 0..4 { assert!((s1[i] - b[i]).abs() < 0.01, "{s1:?}"); }
        assert_eq!(k1, 1.0);
        // (it never leaves the box round the two, whatever the curve does)
        let bb = bbox(a, b, 1920.0, 1080.0);
        for i in 0..=100 {
            let (s, k) = shape(a, b, i as f32 / 100.0);
            assert!(s[0] >= bb[0] as f32 - 0.01 && s[1] >= bb[1] as f32 - 0.01 && s[0] + s[2] <= (bb[0] + bb[2]) as f32 + 0.01 && s[1] + s[3] <= (bb[1] + bb[3]) as f32 + 0.01, "{s:?} out of {bb:?}");
            assert!((0.0..=1.0).contains(&k));
        }
    }

    /// nothing in a menu changes size on the way: what's in it is where its middle is, one to one, and
    /// the border keeps its width whatever the box's size
    #[test]
    fn nothing_is_stretched() {
        let mut old = pic(300, 200, [10, 20, 30, 255]);
        let mut new = pic(500, 360, [10, 20, 30, 255]);
        // (a mark in the middle of each, 20 x 20)
        for (p, c) in [(&mut old, [0, 0, 250, 255]), (&mut new, [0, 250, 0, 255])] {
            for y in p.h / 2 - 10..p.h / 2 + 10 { for x in p.w / 2 - 10..p.w / 2 + 10 { let i = (y * p.w + x) * 4; p.px[i..i + 4].copy_from_slice(&c); } }
        }
        let (so, sn) = (Skin::of(&old, 1.0), Skin::of(&new, 1.0));
        let (cw, ch) = (600usize, 460usize);
        let draw = |at: [f32; 4], t: f32| { let mut c = vec![0u8; cw * ch * 4]; carry(&mut c, cw, ch, (&old, &so), Some((&new, &sn)), at, t); c };
        let count = |c: &[u8], f: &dyn Fn([u8; 4]) -> bool| c.chunks_exact(4).filter(|p| f([p[0], p[1], p[2], p[3]])).count();
        // the ends: each picture exactly
        let c = draw([30.0, 20.0, 300.0, 200.0], 0.0);
        for (x, y) in [(0, 0), (1, 1), (3, 3), (150, 100), (141, 91), (299, 199), (60, 60)] { assert_eq!(at(&c, cw, 30 + x, 20 + y), at(&old.px, old.w, x, y), "{x},{y}"); }
        let c = draw([10.0, 15.0, 500.0, 360.0], 1.0);
        for (x, y) in [(0, 0), (3, 3), (250, 180), (241, 171), (499, 359)] { assert_eq!(at(&c, cw, 10 + x, 15 + y), at(&new.px, new.w, x, y), "{x},{y}"); }
        assert_eq!(at(&c, cw, 9, 15), [0; 4]);
        // on the way: each mark is 20 x 20 still, and the border 2 wide all round
        let c = draw([20.0, 20.0, 400.0, 280.0], 0.15);
        assert_eq!(count(&c, &|p| p[2] > 60 && p[0] < 100), 400);
        let c = draw([20.0, 20.0, 460.0, 330.0], 0.5);
        assert_eq!(count(&c, &|p| p[1] > 60 && p[0] < 100), 400);
        for (x, y) in [(0, 0), (1, 160), (230, 1), (459, 329), (230, 329)] { assert_eq!(at(&c, cw, 20 + x, 20 + y), [255; 4], "border at {x},{y}"); }
        assert_eq!(at(&c, cw, 20 + 100, 20 + 2), [10, 20, 30, 255]);
        // partly off the canvas: clipped
        draw([-50.0, -40.0, 700.0, 600.0], 0.3);
        draw([580.0, 440.0, 200.0, 120.0], 0.3);
    }

    #[test]
    fn the_pictures_fill_the_box_with_their_own_edges() {
        let (old, new) = (pic(200, 120, [10, 20, 30, 255]), pic(400, 300, [200, 100, 50, 255]));
        let (cw, ch) = (500usize, 400usize);
        // at the start, at the old menu's own size: the old picture exactly, pixel for pixel
        let mut c = vec![0u8; cw * ch * 4];
        frame(&mut c, cw, ch, &old, Some(&new), [60.0, 50.0, 200.0, 120.0], 0.0, 44.0);
        for (x, y) in [(0, 0), (1, 1), (2, 2), (100, 60), (199, 119), (197, 117)] { assert_eq!(at(&c, cw, 60 + x, 50 + y), at(&old.px, old.w, x, y), "old at {x},{y}"); }
        assert_eq!(at(&c, cw, 59, 50), [0, 0, 0, 0], "nothing outside the box");
        assert_eq!(at(&c, cw, 260, 100), [0, 0, 0, 0]);
        // at the end, at the new menu's size: the new picture exactly
        let mut c = vec![0u8; cw * ch * 4];
        frame(&mut c, cw, ch, &old, Some(&new), [20.0, 10.0, 400.0, 300.0], 1.0, 44.0);
        for (x, y) in [(0, 0), (2, 2), (200, 150), (399, 299), (397, 3)] { assert_eq!(at(&c, cw, 20 + x, 10 + y), at(&new.px, new.w, x, y), "new at {x},{y}"); }
        // half way, at a size between: the border still 2 px all round (not stretched), a mix inside
        let mut c = vec![0u8; cw * ch * 4];
        frame(&mut c, cw, ch, &old, Some(&new), [30.0, 20.0, 300.0, 210.0], 0.5, 44.0);
        for (x, y) in [(0, 0), (1, 100), (150, 1), (299, 209), (298, 100), (150, 208)] { assert_eq!(at(&c, cw, 30 + x, 20 + y), [255, 255, 255, 255], "border at {x},{y}"); }
        let mid = at(&c, cw, 30 + 150, 20 + 105);
        assert!(mid[0] > 90 && mid[0] < 120 && mid[3] == 255, "a mix of the two in the middle: {mid:?}");
        assert_ne!(at(&c, cw, 30 + 2, 20 + 2), [255, 255, 255, 255], "inside the border at once");
        // off the canvas's edge: clipped, nothing written past it
        let mut c = vec![0u8; cw * ch * 4];
        frame(&mut c, cw, ch, &old, Some(&new), [-50.0, -40.0, 700.0, 600.0], 0.3, 44.0);
        frame(&mut c, cw, ch, &old, None, [450.0, 380.0, 200.0, 120.0], 0.3, 44.0);
    }
}
