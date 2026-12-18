//! The stats' drop-down (status/SysDrop.qml): six tiles (CPU, GPU, memory, video memory, the CPU's
//! and the GPU's temperature), each with its number and the last minute as a filled line, and
//! "More" (the control center's Monitor).

use tiny_skia::{Color, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::Painter;
use crate::glyphs::icon;
use crate::stats::Stats;

pub const W: u32 = 520;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const TILE_H: f32 = 92.0;
pub fn h() -> u32 { (pad() * 2.0 + 3.0 * TILE_H + 2.0 * 8.0 + 10.0 + 40.0) as u32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { More }

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
fn gb(b: u64) -> String { format!("{:.1} GB", b as f64 / 1073741824.0) }

/// the last minute as a line over a soft fill (Spark), in a box cut to the tile's lower corners
fn spark(pm: &mut PixmapMut, vals: &std::collections::VecDeque<f32>, x: f32, y: f32, w: f32, h: f32, col: Color, mask: Option<&tiny_skia::Mask>) {
    let mut v: Vec<f32> = vals.iter().copied().collect();
    if v.len() > 1 && v[0] == 0.0 { v.remove(0); }
    if v.len() < 2 { return; }
    while v.len() < 60 { v.insert(0, v[0]); }
    let step = w / (v.len() - 1) as f32;
    let at = |i: usize| (x + i as f32 * step, y + h - v[i].clamp(0.0, 1.0) * (h - 2.0) - 1.0);
    let mut area = PathBuilder::new();
    area.move_to(x, y + h);
    for i in 0..v.len() { let (px, py) = at(i); area.line_to(px, py); }
    area.line_to(x + w, y + h);
    area.close();
    let mut paint = Paint::default();
    paint.anti_alias = true;
    if let Some(p) = area.finish() { paint.set_color(alpha(col, 0.22)); pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, Transform::identity(), mask); }
    let mut line = PathBuilder::new();
    for i in 0..v.len() { let (px, py) = at(i); if i == 0 { line.move_to(px, py); } else { line.line_to(px, py); } }
    if let Some(p) = line.finish() { paint.set_color(col); pm.stroke_path(&p, &paint, &Stroke { width: 2.0 * (h / 46.0).max(1.0), ..Default::default() }, Transform::identity(), mask); }
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &Stats, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(&mut pm) { crate::cc::edged(&mut pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 23.0 * s, s, accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 23.0 * s);
    let vram = if st.vram_total > 0 { st.vram_used as f32 / st.vram_total as f32 } else { 0.0 };
    let tiles: [(&str, &str, String, String, usize, f32, f32); 6] = [
        ("memory", "CPU", format!("{}%", st.cpu), String::new(), 0, st.cpu as f32 / 100.0, 0.95),
        ("videogame_asset", "GPU", format!("{}%", st.gpu), if st.gpu_clock > 0.0 { format!("{} MHz   ·   {} W", st.gpu_clock.round(), st.gpu_watts.round()) } else { String::new() }, 1, st.gpu as f32 / 100.0, 0.98),
        ("data_usage", "Memory", format!("{}%", st.mem), format!("{} of {}", gb(st.mem_used), gb(st.mem_total)), 2, st.mem as f32 / 100.0, 0.9),
        ("developer_board", "Video memory", if st.vram_total > 0 { format!("{}%", (vram * 100.0).round()) } else { "—".into() }, if st.vram_total > 0 { format!("{} of {}", gb(st.vram_used), gb(st.vram_total)) } else { String::new() }, 4, vram, 0.9),
        ("thermostat", "CPU temperature", format!("{}°", st.temp.round()), String::new(), 3, st.temp / 100.0, 0.9),
        ("device_thermostat", "GPU temperature", if st.gpu_temp > 0.0 { format!("{}°", st.gpu_temp.round()) } else { "—".into() }, String::new(), 5, st.gpu_temp / 100.0, 0.9),
    ];
    let tw = (wf - 2.0 * pad() - 8.0) / 2.0;
    for (i, (ic, name, value, detail, hk, now, hot)) in tiles.iter().enumerate() {
        let (x, y) = (pad() + (i % 2) as f32 * (tw + 8.0), pad() + (i / 2) as f32 * (TILE_H + 8.0));
        Painter::pill(&mut pm, x * s, y * s, tw * s, TILE_H * s, 16.0 * s, edge);
        crate::notify::clear_inside(&mut pm, (x + 1.0) * s, (y + 1.0) * s, (tw - 2.0) * s, (TILE_H - 2.0) * s, 15.0 * s);
        Painter::pill(&mut pm, (x + 1.0) * s, (y + 1.0) * s, (tw - 2.0) * s, (TILE_H - 2.0) * s, 15.0 * s, high);
        let tint = if now >= hot { danger } else { accent };
        let mut mask = tiny_skia::Mask::new(w, h);
        if let Some(m) = &mut mask { crate::draw::pill_mask(m, (x + 1.0) * s, (y + 1.0) * s, (tw - 2.0) * s, (TILE_H - 2.0) * s, 15.0 * s); }
        spark(&mut pm, &st.hist[*hk], (x + 1.0) * s, (y + TILE_H - 46.0) * s, (tw - 2.0) * s, (46.0 - 1.0) * s, tint, mask.as_ref());
        // (in from the tile's corners as far as they cut in: Roundness)
        let tp = crate::draw::pad_in(16.0, tw, TILE_H, 12.0);
        let (tx, ty) = (x + tp, y + tp - 2.0);
        p.text_k(&mut pm, &icon(ic).to_string(), tx * s, (ty + 8.0) * s, 16.0 * s, sub, 1);
        let vw = p.width_k(value, 16.0 * s, 5) / s;
        let name = p.fit(name, 11.0 * s, 0, (tw - 2.0 * tp - 22.0 - vw - 6.0).max(0.0) * s);
        p.text_k(&mut pm, &name, (tx + 22.0) * s, (ty + 8.0) * s, 11.0 * s, sub, 0);
        p.text_k(&mut pm, value, (x + tw - tp - vw) * s, (ty + 8.5) * s, 16.0 * s, if now >= hot { danger } else { text }, 5);
        if !detail.is_empty() { let d = p.fit(detail, 9.0 * s, 0, (tw - 2.0 * tp) * s); p.text_k(&mut pm, &d, tx * s, (ty + 26.0) * s, 9.0 * s, sub, 0); }
    }
    // More
    let by = pad() + 3.0 * TILE_H + 2.0 * 8.0 + 10.0;
    let lw = p.width_k("More", 13.0 * s, 5) / s;
    let bw = (18.0 + 6.0 + lw + 32.0).max(96.0);
    let bx = wf - pad() - bw;
    let ctl = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    Painter::pill(&mut pm, bx * s, by * s, bw * s, 40.0 * s, 10.0 * s, if hover == Some(Hit::More) { high } else { ctl });
    let cx = bx + (bw - (18.0 + 6.0 + lw)) / 2.0;
    p.text_k(&mut pm, &icon("monitoring").to_string(), cx * s, (by + 20.0) * s, 18.0 * s, text, 1);
    p.text_k(&mut pm, "More", (cx + 24.0) * s, (by + 20.0) * s, 13.0 * s, text, 5);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    vec![(bx, by, bw, 40.0, Hit::More)]
}
