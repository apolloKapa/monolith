//! What the shell's painters (finish.rs, aero.rs, aqua.rs, copied from the shell) ask of its
//! draw.rs, for Vessel (taken from Strata's src/skin/draw.rs): the look (set from the shell's settings by skin::Skin), the canvas's colour
//! order (blue first, as the shell's), its clock, and its rounded boxes (copied as they are).
#![allow(dead_code, clippy::all)]

use std::cell::Cell;
use tiny_skia::{Color, PixmapMut};

/// the shell's Look, the parts its painters read
#[derive(Clone, Copy)]
pub struct Look {
    pub round: f32, pub square: bool, pub chamfer: bool,
    pub material: &'static str, pub mat_strength: f32, pub grain: bool, pub edge_light: bool,
    pub smooth: f32, pub blobs: bool, pub liquid: bool, pub festive: bool, pub aero: bool, pub aqua: bool, pub manga: bool,
    /// Dark Aero: black glass (in light mode charcoal)
    pub noir: bool, pub charcoal: bool,
    /// Settings → Animations (the shell's animations_on)
    pub animations: bool,
    /// No animations: what would move is drawn, standing still (with only Animations off it isn't)
    pub still: bool,
}

pub const PLAIN: Look = Look { round: 0.0, square: false, chamfer: false, material: "", mat_strength: 1.0, grain: false, edge_light: false, smooth: 0.0, blobs: false, liquid: false, festive: false, aero: false, aqua: false, noir: false, charcoal: false, manga: false, animations: true, still: false };

thread_local! {
    static LOOK: Cell<Look> = const { Cell::new(PLAIN) };
    static IN_MENU: Cell<bool> = const { Cell::new(false) };
    static CAP: Cell<f32> = const { Cell::new(f32::MAX) };
    static EXACT: Cell<bool> = const { Cell::new(false) };
}

pub fn set_look(l: Look) { LOOK.with(|c| c.set(l)); }
pub fn look() -> Look { LOOK.with(|c| c.get()) }
/// a colour in the canvas's order (blue first), as the shell's draw::c
pub fn c(r: u8, g: u8, b: u8, a: u8) -> Color { Color::from_rgba8(b, g, r, a) }
pub fn animations_on() -> bool { look().animations }
pub fn still() -> bool { look().still }
fn clock_start() -> std::time::Instant { static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); *T.get_or_init(std::time::Instant::now) }
pub fn clock_s() -> f32 { clock_start().elapsed().as_secs_f32() }
pub fn clock_ms() -> u64 { clock_start().elapsed().as_millis() as u64 }
pub fn in_menu() -> bool { IN_MENU.with(|b| b.get()) }
/// drawing a menu's (here: the window's) page till it goes
pub struct Bubbly(bool);
impl Drop for Bubbly { fn drop(&mut self) { IN_MENU.with(|b| b.set(self.0)); } }
pub fn bubbly() -> Bubbly { Bubbly(IN_MENU.with(|b| b.replace(true))) }

/// a box's corner as drawn (logical), as the shell's
pub fn corner_now(r: f32, w: f32, h: f32) -> f32 { corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &look()) }

fn corner(r: f32, w: f32, h: f32, l: &Look) -> f32 {
    if l.square { return 0.0; }
    let cap = CAP.with(|c| c.get());
    let half = (w.min(h) / 2.0).min(cap);
    if EXACT.with(|c| c.get()) { return r.min(half); }
    // (small fixed corners, a mark's, a handle's, stay as they are: the shell's Theme.rnd; the
    // rest are Roundness and a little, the shell's Theme.corner)
    if r < 6.0 || r >= half - 0.75 { return r.min(half); }
    (r + l.round).clamp(2.0, half)
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn box_sdf(px: f32, py: f32, mx: f32, my: f32, hx: f32, hy: f32, r: f32, chamfer: bool, (e, n): (f32, f32)) -> f32 {
    if chamfer {
        // (the Cyberpunk style cuts one corner, the bottom right, as the shell's SmoothRect did; the
        // others square. It cut all four)
        let (dx, dy) = (px - mx, py - my);
        let boxd = (dx.abs() - hx).max(dy.abs() - hy);
        if dx > 0.0 && dy > 0.0 { return boxd.max((dx + dy - (hx + hy - r)) * std::f32::consts::FRAC_1_SQRT_2); }
        return boxd;
    }
    // continuous corners (the shell's ui/SmoothRect): a superellipse that reaches further along
    // each side and crosses the circle of radius r at 45°, so it reads as just as round
    if n > 2.05 {
        let (qx, qy) = ((px - mx).abs() - (hx - e), (py - my).abs() - (hy - e));
        let (ox, oy) = ((qx.max(0.0) / e), (qy.max(0.0) / e));
        let lp = (ox.powf(n) + oy.powf(n)).powf(1.0 / n) * e;
        return lp + qx.max(qy).min(0.0) - e;
    }
    let (qx, qy) = ((px - mx).abs() - (hx - r), (py - my).abs() - (hy - r));
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

pub fn smooth_corner(r: f32, half: f32, sm: f32) -> (f32, f32) {
    if sm <= 0.01 || r < 4.0 { return (r, 2.0); }
    let e = half.min(r * (1.0 + 0.85 * sm));
    if e <= r + 0.01 { return (r, 2.0); }
    (e, -std::f32::consts::LN_2 / (1.0 - 0.292893 * r / e).ln())
}

pub struct Painter;
impl Painter {
    /// the shell's rounded box; here always the plain one (Vessel's cards aren't drawn on this canvas)
    pub fn pill(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) { Painter::pill_plain(pm, x, y, w, h, r, col) }
    pub fn pill_plain(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        if !(w > 0.0 && h > 0.0) || col.alpha() <= 0.0 { return; }
        // (the look's own corners: rounder or less with Roundness and the style, square, or cut)
        let lk = look();
        let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
        let sa = cp.alpha() as u32;
        let (hx, hy) = (w / 2.0, h / 2.0);
        let (mx, my) = (x + hx, y + hy);
        let cut = lk.chamfer && r > 1.5;
        let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
        // the signed distance from a pixel's middle to the box's edge (< 0 inside)
        // (its continuous corner worked out once for the box, not for each pixel of its edge)
        let corner_sn = smooth_corner(r, hx.min(hy), lk.smooth);
        let sdf = |px: f32, py: f32| -> f32 { box_sdf(px, py, mx, my, hx, hy, r, cut, corner_sn) };
        let blend = |d: &mut [u8], cov: u32| {
            if cov >= 255 && sa == 255 { d.copy_from_slice(&src); return; }
            let a = sa * cov / 255;
            for k in 0..4 { d[k] = ((src[k] as u32 * cov / 255) + (d[k] as u32 * (255 - a) + 127) / 255) as u8; }
        };
        let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
        let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
        if x0 >= x1 || y0 >= y1 { return; }
        let data = pm.data_mut();
        let mut keep: Option<[u8; 256]> = None;
        for py in y0..y1 {
            let yc = py as f32 + 0.5;
            let row = &mut data[(py * cw * 4) as usize..((py + 1) * cw * 4) as usize];
            // from the left until a pixel is wholly in, then the same from the right; between, solid
            let mut l = x0;
            while l < x1 {
                let d = sdf(l as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if cov > 0 { blend(&mut row[(l * 4) as usize..(l * 4 + 4) as usize], cov); }
                l += 1;
            }
            let mut rr = x1 - 1;
            while rr >= l {
                let d = sdf(rr as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if cov > 0 { blend(&mut row[(rr * 4) as usize..(rr * 4 + 4) as usize], cov); }
                rr -= 1;
            }
            if l > rr { continue; }
            let span = &mut row[(l * 4) as usize..((rr + 1) * 4) as usize];
            if sa == 255 { for d in span.chunks_exact_mut(4) { d.copy_from_slice(&src); } }
            else {
                // (what's under, kept by the colour's see-through part: one table for the box)
                let lut = keep.get_or_insert_with(|| { let ia = 255 - sa; std::array::from_fn::<u8, 256, _>(|v| ((v as u32 * ia + 127) / 255) as u8) });
                for d in span.chunks_exact_mut(4) { for k in 0..4 { d[k] = src[k].saturating_add(lut[d[k] as usize]); } }
            }
        }
    }
}
