//! "Dynamic" (Settings → Menus → How menus open), as the shell's island did it: the menu grows
//! out of the bar's module it belongs to and goes back into it. A rounded shape starts as the
//! module's own box and changes its size and place into the menu's, on a spring: it leaves fast,
//! goes a touch past and settles (coming a little under-damped, about 2 % past; going back it's
//! pulled straight into the module and stops there). The menu's picture rides in the shape's
//! top-left corner at full size, uncovered as the shape grows and fading in over the first part.
//!
//! The module is outside the menu's own surface, so the journey is drawn on a surface of its own
//! (the box round both) while the menu's stays clear; once there, the menu's own takes over.

use crate::ExactBuffer as _;
use std::time::Instant;

use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm};
use wayland_client::protocol::wl_shm;

pub struct Dyn {
    pub layer: LayerSurface,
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

impl Dyn {
    pub fn new(layer: LayerSurface, bbox: [i32; 4], from: [f32; 4], card: [f32; 4], scale: i32, closing: bool, fast: (f32, f32)) -> Dyn {
        Dyn { layer, pool: None, configured: false, drawn: false, bbox, from, card, k: if closing { 1.0 } else { 0.0 }, v: 0.0, at: Instant::now(), scale, fast }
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
    /// pixels) in its corner; `fill` the menu's own colour (premultiplied, the buffer's byte order)
    pub fn draw(&mut self, shm: &Shm, still: &[u8], sw: usize, sh: usize, fill: [u8; 4], radius: f32) {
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
        surf.set_buffer_scale(s);
        surf.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surf).is_ok() { self.layer.commit(); self.drawn = true; }
    }
}
