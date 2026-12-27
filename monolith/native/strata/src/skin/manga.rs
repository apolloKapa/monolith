//! The Manga style's page (from the shell's manga.rs: keep in step with it): screentone from the
//! bottom right corner, and thin focus lines out of the top right one on a big window

use tiny_skia::{Color, PixmapMut};

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85EB_CA6B) ^ (y as u32).wrapping_mul(0xC2B2_AE35) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15; h = h.wrapping_mul(0x2C1B_3C6D); h ^= h >> 12; h = h.wrapping_mul(0x297A_2D39); h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// a pixel towards the ink `to` (canvas order, 0…1) by `a`, only as solid as it is already
#[inline]
fn ink(d: &mut [u8], to: [f32; 3], a: f32) {
    if a <= 0.004 || d[3] == 0 { return; }
    let al = d[3] as f32;
    for c in 0..3 { d[c] = (d[c] as f32 + (to[c] * al - d[c] as f32) * a).round().clamp(0.0, al) as u8; }
}

/// a menu's page: screentone from its bottom right corner, dots shrinking as they go, and on a big
/// one focus lines running in from its top right. Over its fill, under what's on it
#[allow(clippy::too_many_arguments)]
pub fn page(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, col: Color) {
    if w < 40.0 * s || h < 24.0 * s { return; }
    let to = [col.red(), col.green(), col.blue()];
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let reach = (w.min(h * 1.6) * 0.62).min(420.0 * s);
    // ── the screentone, a dot at a time: only the pixels of dots are looked at
    let step = 6.0 * s;
    let (px, py) = (x + w, y + h);
    let data = pm.data_mut();
    let rows = (reach / (step * 0.5)) as i32 + 1;
    for r in 0..rows {
        let dy = py - r as f32 * step * 0.5;
        for q in 0..(reach / step) as i32 + 1 {
            let dx = px - (q as f32 + if r % 2 == 1 { 0.5 } else { 0.0 }) * step;
            let k = 1.0 - ((px - dx).hypot(py - dy)) / reach;
            if k <= 0.08 { break; }
            let rad = 2.1 * s * k.powf(0.8);
            let (x0, x1) = (((dx - rad - 1.0) as i32).max(x as i32).max(0), ((dx + rad + 2.0) as i32).min((x + w) as i32).min(cw));
            for yy in ((dy - rad - 1.0) as i32).max(y as i32).max(0)..((dy + rad + 2.0) as i32).min((y + h) as i32).min(ch) {
                for xx in x0..x1 {
                    let d = (xx as f32 + 0.5 - dx).hypot(yy as f32 + 0.5 - dy);
                    let i = ((yy * cw + xx) * 4) as usize;
                    ink(&mut data[i..i + 4], to, (rad + 0.5 - d).clamp(0.0, 1.0) * 0.22);
                }
            }
        }
    }
    // ── the focus lines: thin wedges out of the top right corner, each its own length
    if w < 300.0 * s || h < 220.0 * s { return; }
    let (cx, cy) = (x + w * 0.38, y + h * 0.62);
    let far = (x + w - cx).hypot(cy - y);
    let mut pb = tiny_skia::PathBuilder::new();
    for i in 0..26 {
        let n = hash(i, 7, 0x4D41);
        let t = -(0.10 + 1.02 * (i as f32 + 0.7 * n) / 26.0);
        let near = far * (0.80 + 0.17 * hash(i, 3, 0x4E47));
        let half = 0.0022 + 0.0045 * hash(i, 5, 0x4741);
        let at = |t: f32, d: f32| (cx + t.cos() * d, cy + t.sin() * d);
        let (a, b, c) = (at(t - half, far * 1.25), at(t + half, far * 1.25), at(t, near));
        pb.move_to(a.0, a.1); pb.line_to(b.0, b.1); pb.line_to(c.0, c.1); pb.close();
    }
    let Some(path) = pb.finish() else { return };
    // (kept inside the panel: laid only on what's already solid there)
    let mut paint = tiny_skia::Paint { anti_alias: true, blend_mode: tiny_skia::BlendMode::SourceAtop, ..Default::default() };
    let mut c = col; c.set_alpha(col.alpha() * 0.13); paint.set_color(c);
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}
