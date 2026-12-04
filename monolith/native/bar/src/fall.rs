//! Desktop mode switched on: the bar doesn't vanish from the top while a taskbar appears at the
//! bottom. It falls: the bar leaves its edge, glides down to where the taskbar goes and turns
//! into it on the way, while the dock sinks out of its way (the shell's own move, back again).
//! Switched off, the taskbar rises to the bar's place the same way.
//!
//! The bar and the taskbar are one surface set up two ways, so the journey is drawn on a surface
//! of its own over both places (as one menu turning into another is, morph.rs): the bar's own
//! surface is clear meanwhile, the switch is made once the box has landed, and this surface goes
//! when the taskbar has drawn itself under it.

use crate::ExactBuffer as _;
use std::time::{Duration, Instant};

use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm};
use wayland_client::protocol::wl_shm;

use crate::morph::Pic;

/// how much of each end keeps its shape while the box changes length (logical pixels)
const EDGE: f32 = 30.0;

/// one screen's falling bar
pub struct Part {
    pub screen: String,
    pub layer: LayerSurface,
    pool: Option<SlotPool>,
    pub configured: bool,
    /// the surface's box on the screen (logical: x, y, w, h)
    bbox: [i32; 4],
    from: [f32; 4],
    to: [f32; 4],
    old: Pic,
    new: Pic,
    scale: i32,
}

pub struct Fall {
    pub parts: Vec<Part>,
    /// when it started moving: once its first frame (the bar, still in its place) is on screen
    pub t0: Option<Instant>,
    pub born: Instant,
    dur: f32,
    /// the switch to the taskbar is made (the box has landed), and when
    pub switched: Option<Instant>,
    /// which one this is (the timer that ends one that never finished)
    pub serial: u64,
    /// the bar falling to the taskbar's place (Desktop mode switched on); not: the taskbar rising
    pub down: bool,
}

impl Fall {
    pub fn new(parts: Vec<Part>, dur_ms: f32, serial: u64, down: bool) -> Fall {
        Fall { parts, t0: None, born: Instant::now(), dur: dur_ms.max(1.0), switched: None, serial, down }
    }
    /// how far along it is (0..1, by the clock)
    pub fn t(&self) -> f32 {
        match self.t0 { Some(t) => (t.elapsed().as_secs_f32() * 1000.0 / self.dur).min(1.0), None => 0.0 }
    }
    /// every screen's surface is ready (or it waited long enough for one that isn't coming)
    pub fn ready(&self) -> bool { self.parts.iter().all(|p| p.configured) || self.born.elapsed() > Duration::from_millis(250) }
}

impl Part {
    #[allow(clippy::too_many_arguments)]
    pub fn new(screen: String, layer: LayerSurface, bbox: [i32; 4], from: [f32; 4], to: [f32; 4], old: Pic, new: Pic, scale: i32) -> Part {
        Part { screen, layer, pool: None, configured: false, bbox, from, to, old, new, scale }
    }

    /// a frame: the box `t` of its way down, attached; the caller commits. False: nothing drawn
    pub fn draw(&mut self, shm: &Shm, t: f32) -> bool {
        let s = self.scale.max(1);
        let (w, h) = (self.bbox[2] * s, self.bbox[3] * s);
        if self.pool.is_none() { self.pool = SlotPool::new((w * h * 4) as usize * 2, shm).ok(); }
        let Some(pool) = &mut self.pool else { return false };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return false };
        canvas.fill(0);
        let (bx, k) = shape(self.from, self.to, t);
        let sf = s as f32;
        let at = [(bx[0] - self.bbox[0] as f32) * sf, (bx[1] - self.bbox[1] as f32) * sf, bx[2] * sf, bx[3] * sf];
        crate::morph::frame(canvas, w as usize, h as usize, &self.old, Some(&self.new), at, k, EDGE * sf);
        let surf = self.layer.wl_surface();
        surf.set_buffer_scale(s);
        surf.damage_buffer(0, 0, w, h);
        buffer.attach_to(surf).is_ok()
    }
}

/// the box `t` of the way down, and how much of the taskbar shows in it. It leaves its edge
/// slowly, falls, and settles (the shell's standard curve); it's still the bar over the first
/// part of the way and all taskbar a little before it lands
pub fn shape(from: [f32; 4], to: [f32; 4], t: f32) -> ([f32; 4], f32) {
    let e = crate::draw::curve(crate::draw::STANDARD, t.clamp(0.0, 1.0));
    let l = |a: f32, b: f32| a + (b - a) * e;
    let k = ((t - 0.22) / 0.56).clamp(0.0, 1.0);
    ([l(from[0], to[0]), l(from[1], to[1]), l(from[2], to[2]), l(from[3], to[3])], k * k * (3.0 - 2.0 * k))
}

#[cfg(test)]
mod tests {
    use super::shape;
    #[test]
    fn starts_as_the_bar_and_lands_as_the_taskbar() {
        let (from, to) = ([700.0, 0.0, 1160.0, 40.0], [790.0, 1376.0, 980.0, 52.0]);
        let (a, ka) = shape(from, to, 0.0);
        let (b, kb) = shape(from, to, 1.0);
        for i in 0..4 { assert!((a[i] - from[i]).abs() < 0.01); }
        assert_eq!(ka, 0.0);
        for i in 0..4 { assert!((b[i] - to[i]).abs() < 0.01); }
        assert_eq!(kb, 1.0);
        // (always on its way down, never past its place)
        let mut last = -1.0;
        for n in 0..=50 { let y = shape(from, to, n as f32 / 50.0).0[1]; assert!(y >= last && y <= to[1] + 0.01); last = y; }
    }
}
