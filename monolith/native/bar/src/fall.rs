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
    /// the bar's own colour (its picture's commonest opaque pixel, as the picture's bytes are)
    fill: Option<[u8; 4]>,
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
        let fill = commonest(&old).or_else(|| commonest(&new));
        Part { screen, layer, pool: None, configured: false, bbox, from, to, old, new, scale, fill }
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
        // (turning, from across an edge to down a side or back: a picture stretched to the other
        // shape was all streaks. The box turns in the bar's colour instead, the old picture fading
        // out of it as it is, the new one fading in)
        let turning = (self.from[2] >= self.from[3]) != (self.to[2] >= self.to[3]);
        match self.fill.filter(|_| turning) {
            Some(fill) => turn_frame(canvas, w as usize, h as usize, &self.old, &self.new, at, t, fill, sf),
            None => crate::morph::frame(canvas, w as usize, h as usize, &self.old, Some(&self.new), at, k, EDGE * sf),
        }
        let surf = self.layer.wl_surface();
        surf.set_buffer_scale(s);
        surf.damage_buffer(0, 0, w, h);
        buffer.attach_to(surf).is_ok()
    }
}

/// a picture's commonest opaque pixel (its background), sampled
fn commonest(p: &Pic) -> Option<[u8; 4]> {
    if p.w == 0 || p.h == 0 || p.px.len() < p.w * p.h * 4 { return None; }
    let mut n: std::collections::HashMap<[u8; 4], u32> = std::collections::HashMap::new();
    for px in p.px.chunks_exact(4).step_by(7) { if px[3] == 255 { *n.entry([px[0], px[1], px[2], px[3]]).or_default() += 1; } }
    n.into_iter().max_by_key(|e| e.1).map(|e| e.0)
}

/// the turning box at `at` (pixels): filled in `fill`, round, the old picture in it as it is
/// over the first third of the way, the new one over the last
#[allow(clippy::too_many_arguments)]
fn turn_frame(canvas: &mut [u8], cw: usize, ch: usize, old: &Pic, new: &Pic, at: [f32; 4], t: f32, fill: [u8; 4], s: f32) {
    let [x, y, w, h] = at;
    if w < 2.0 || h < 2.0 || canvas.len() < cw * ch * 4 { return; }
    if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, cw as u32, ch as u32) {
        let col = tiny_skia::Color::from_rgba8(fill[0], fill[1], fill[2], fill[3]);
        crate::draw::Painter::pill_plain(&mut pm, x, y, w, h, (w.min(h) * 0.3).min(24.0 * s), col);
    }
    let ko = (1.0 - t / 0.35).clamp(0.0, 1.0);
    let kn = ((t - 0.65) / 0.35).clamp(0.0, 1.0);
    blit(canvas, cw, ch, old, at, ko);
    blit(canvas, cw, ch, new, at, kn);
}

/// a picture over the canvas at the box's top left, as it is (cut off at the box), `a` faint
fn blit(canvas: &mut [u8], cw: usize, ch: usize, p: &Pic, at: [f32; 4], a: f32) {
    if a <= 0.004 || p.w == 0 || p.h == 0 || p.px.len() < p.w * p.h * 4 { return; }
    let ai = (a * 256.0) as u32;
    let (x0, y0) = (at[0].round() as i64, at[1].round() as i64);
    let x1 = ((at[0] + at[2]).round() as i64).min(x0 + p.w as i64).min(cw as i64);
    let y1 = ((at[1] + at[3]).round() as i64).min(y0 + p.h as i64).min(ch as i64);
    for py in y0.max(0)..y1 {
        for px in x0.max(0)..x1 {
            let si = (((py - y0) as usize) * p.w + (px - x0) as usize) * 4;
            let di = (py as usize * cw + px as usize) * 4;
            let sa = p.px[si + 3] as u32 * ai >> 8;
            if sa == 0 { continue; }
            for c in 0..4 {
                let sv = p.px[si + c] as u32 * ai >> 8;
                canvas[di + c] = (sv + canvas[di + c] as u32 * (255 - sa) / 255).min(255) as u8;
            }
        }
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
