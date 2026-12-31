//! "Dynamic" (Settings → Menus → How menus open), as the shell's island did it: the menu grows
//! out of the bar's module it belongs to and goes back into it. A rounded shape starts as the
//! module's own box and changes its size and place into the menu's, on a spring: it leaves fast,
//! goes a touch past and settles (coming a little under-damped, about 2 % past; going back it's
//! pulled straight into the module and stops there). The menu's picture rides in the shape's
//! top-left corner at full size, uncovered as the shape grows and fading in over the first part.
//!
//! The module is outside the menu's own surface, so the journey is drawn on a surface of its own
//! (the box round both) while the menu's stays clear; once there, the menu's own takes over.

use crate::realglass::Pane;
use crate::ExactBuffer as _;
use std::time::Instant;

use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm};
use wayland_client::protocol::wl_shm;

pub struct Dyn {
    pub layer: LayerSurface,
    /// what's behind it blurred, for a menu that has that (Blur behind panels)
    pub blur: Option<crate::ExtBackgroundEffectSurfaceV1>,
    pool: Option<SlotPool>,
    pub configured: bool,
    /// a frame of it is on screen (closing: the menu's own surface clears only then)
    pub drawn: bool,
    /// the surface's box on the screen, the module's and the menu's (logical: x, y, w, h)
    pub bbox: [i32; 4],
    from: [f32; 4],
    card: [f32; 4],
    k: f32,
    v: f32,
    at: Instant,
    scale: i32,
    /// how stiff the spring is coming and going (the speed settings)
    fast: (f32, f32),
}

/// the box round the module and the menu (the menu a little bigger: the overshoot), on a screen `sw` × `sh`
pub fn bbox(from: [f32; 4], card: [f32; 4], sw: f32, sh: f32) -> [i32; 4] {
    let (ox, oy) = (card[2] * 0.04 + 4.0, card[3] * 0.04 + 4.0);
    let x0 = from[0].min(card[0] - ox).max(0.0).floor();
    let y0 = from[1].min(card[1] - oy).max(0.0).floor();
    let x1 = (from[0] + from[2]).max(card[0] + card[2] + ox).min(sw).ceil();
    let y1 = (from[1] + from[3]).max(card[1] + card[3] + oy).min(sh).ceil();
    [x0 as i32, y0 as i32, (x1 - x0).max(1.0) as i32, (y1 - y0).max(1.0) as i32]
}

/// the menu's panes in the shape as it is now (`at` on its surface): its own the shape itself, the
/// ones in it where the picture has them, no further than the shape goes
fn panes_at(glass: &[Pane], at: [f32; 4], r: f32, ca: f32, ck: f32) -> Vec<Pane> {
    let Some(own) = glass.first() else { return Vec::new() };
    let mut v = vec![Pane { x: at[0], y: at[1], w: at[2], h: at[3], r, k: own.k * ca, rows: (0.0, 0.0), corner: if own.r > 0.5 { (own.corner.0 * (r / own.r).min(1.0), own.corner.1) } else { own.corner }, ..*own }];
    for p in &glass[1..] {
        let (x, y) = (p.x + at[0], p.y + at[1]);
        // (cut off across by the shape's side: not yet, its edge would be bent there)
        if ck <= 0.0 || p.x + p.w > at[2] || p.y >= at[3] { continue; }
        let (a, b) = if p.rows.1 > p.rows.0 { (p.rows.0 + at[1], p.rows.1 + at[1]) } else { (y, y + p.h) };
        let end = b.min(at[1] + at[3]);
        if end <= a { continue; }
        let rows = if p.rows.1 > p.rows.0 || end < b { (a, end) } else { (0.0, 0.0) };
        v.push(Pane { x, y, k: p.k * ca * ck, rows, ..*p });
    }
    v
}
#[cfg(test)]
mod pane_test {
    use super::*;
    /// the shape is glass from the start, what's in it as far as it's uncovered
    #[test]
    fn the_glass_goes_with_the_shape() {
        let g = [Pane { w: 400.0, h: 300.0, r: 20.0, k: 1.0, ..Default::default() }, Pane { x: 10.0, y: 10.0, w: 100.0, h: 100.0, k: 1.0, ..Default::default() }, Pane { x: 200.0, y: 10.0, w: 190.0, h: 50.0, k: 1.0, ..Default::default() }];
        let v = panes_at(&g, [50.0, 60.0, 150.0, 80.0], 12.0, 0.5, 0.5);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].x, v[0].y, v[0].w, v[0].h, v[0].r, v[0].k), (50.0, 60.0, 150.0, 80.0, 12.0, 0.5));
        assert_eq!((v[1].x, v[1].y, v[1].rows, v[1].k), (60.0, 70.0, (70.0, 140.0), 0.25));
        assert_eq!(panes_at(&g, [0.0, 0.0, 400.0, 300.0], 20.0, 1.0, 1.0), g.to_vec());
        assert!(panes_at(&[], [0.0, 0.0, 9.0, 9.0], 2.0, 1.0, 1.0).is_empty());
    }
}

/// how much of the menu's own shadow is there `k` of the way: it comes over the last of it, the
/// shape as good as in its place, not all at once after
pub fn shadow(k: f32) -> f32 { let t = ((k - 0.965) / 0.033).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

impl Dyn {
    pub fn new(layer: LayerSurface, bbox: [i32; 4], from: [f32; 4], card: [f32; 4], scale: i32, closing: bool, fast: (f32, f32)) -> Dyn {
        Dyn { layer, blur: None, pool: None, configured: false, drawn: false, bbox, from, card, k: if closing { 1.0 } else { 0.0 }, v: 0.0, at: Instant::now(), scale, fast }
    }

    pub fn ready(&mut self) { self.configured = true; self.at = Instant::now(); }

    /// the spring a step on (by the time gone); how far it is: 1 only once it's there, 0 only once
    /// it's back in the module
    pub fn step(&mut self, closing: bool) -> f32 {
        if !self.configured { return if closing { 0.9985 } else { 0.0005 }; }
        let frame = self.at.elapsed().as_secs_f32().min(0.05);
        self.at = Instant::now();
        let goal = if closing { 0.0 } else { 1.0 };
        let (w, z) = if closing { (17.3 * self.fast.1, 0.8) } else { (22.0 * self.fast.0, 0.78) };
        let (n, mut k, mut v) = (4, self.k, self.v);
        let dt = frame / n as f32;
        for _ in 0..n { v += (w * w * (goal - k) - 2.0 * z * w * v) * dt; k += v * dt; }
        if closing && k <= 0.0 { k = 0.0; v = 0.0; }
        else if (goal - k).abs() < 0.0006 && v.abs() < 0.02 { k = goal; v = 0.0; }
        self.k = k;
        self.v = v;
        if closing { if k <= 0.0 { 0.0 } else { k.clamp(0.0005, 0.9985) } }
        else if k == 1.0 && v == 0.0 { 1.0 } else { k.clamp(0.0005, 0.9985) }
    }

    /// a frame: the shape where the spring has it, the menu's picture (`still`, `sw` × `sh`
    /// pixels) in its corner; `fill` the menu's own colour (premultiplied, the buffer's byte order).
    /// `glass`: the menu's panes where Bedrock draws what's behind them, its own first (realglass::menu),
    /// in the picture's own coordinates: the shape has them as it goes (they were only there once the
    /// menu's own surface was: it came out of the bar as bare words, its glass all at once at the end)
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, shm: &Shm, compositor: &smithay_client_toolkit::compositor::CompositorState, still: &[u8], sw: usize, sh: usize, fill: [u8; 4], radius: f32, glass: &[Pane]) {
        let s = self.scale.max(1);
        let (w, h) = (self.bbox[2] * s, self.bbox[3] * s);
        if self.pool.is_none() { self.pool = SlotPool::new((w * h * 4) as usize * 2, shm).ok(); }
        let Some(pool) = &mut self.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        let (f, c) = (self.from, self.card);
        // (as the shell worked the shape out: its place stops where the menu is, the overshoot
        // only makes it a touch bigger, evenly round its middle)
        let mk = self.k.max(0.0);
        let mp = mk.min(1.0);
        let (ow, oh) = if mk > 1.0 { ((c[2] - f[2]) * (mk - 1.0), (c[3] - f[3]) * (mk - 1.0)) } else { (0.0, 0.0) };
        let bx = c[0] + (f[0] - c[0]) * (1.0 - mp) - ow / 2.0;
        let by = c[1] + (f[1] - c[1]) * (1.0 - mp) - oh / 2.0;
        let bw = (f[2] + (c[2] - f[2]) * mk).max(8.0);
        let bh = (f[3] + (c[3] - f[3]) * mk).max(8.0);
        // (the shape there over the first of the way, what's in it a little after)
        let ca = (self.k / 0.14).clamp(0.0, 1.0);
        let ck = ((self.k - 0.2) / 0.45).clamp(0.0, 1.0);
        let sf = s as f32;
        crate::draw::dyn_frame(canvas, w as usize, h as usize, still, sw, sh,
            (bx - self.bbox[0] as f32) * sf, (by - self.bbox[1] as f32) * sf, bw * sf, bh * sf, radius.min(bw / 2.0).min(bh / 2.0) * sf, fill, ca, ck);
        let surf = self.layer.wl_surface();
        if crate::finish::real() { crate::realglass::painted(surf, panes_at(glass, [bx - self.bbox[0] as f32, by - self.bbox[1] as f32, bw, bh], radius.min(bw / 2.0).min(bh / 2.0), ca, ck)); }
        if let (Some(b), Ok(region)) = (&self.blur, smithay_client_toolkit::compositor::Region::new(compositor)) {
            let (x, y, w, h) = ((bx - self.bbox[0] as f32).round() as i32, (by - self.bbox[1] as f32).round() as i32, bw.round() as i32, bh.round() as i32);
            let r = radius.min(bw / 2.0).min(bh / 2.0).round() as i32;
            if ca > 0.5 { for (a, c, rw, rh) in crate::hub::blur_rects(w, h, r) { if rw > 0 && rh > 0 { region.add(x + a, y + c, rw, rh); } } }
            b.set_blur_region(Some(region.wl_region()));
        }
        surf.set_buffer_scale(s);
        surf.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surf).is_ok() { self.layer.commit(); self.drawn = true; }
    }
}

impl Drop for Dyn { fn drop(&mut self) { if let Some(b) = self.blur.take() { b.destroy(); } } }
