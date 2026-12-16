//! A pinned screenshot (the shell's capture/Pin.qml): it stays over your windows on its screen, on
//! a small surface of its own, where it was taken (shrunk and centred when it's over 70 % of the
//! screen). Drag it to move it, scroll to make it see-through, double-click (or ×) to let it go;
//! hovering shows Copy, Edit and ×. A file pinned (`monolith pin-image`) shows at its own size,
//! centred.

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::Painter;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Copy, Edit, Close, Body }

/// where a picture `pw` × `ph` (logical) taken at (x, y) goes on a screen `sw` × `sh`: as it was,
/// or shrunk to 70 % of the screen and centred
pub fn place(at: Option<(f32, f32)>, pw: f32, ph: f32, sw: f32, sh: f32) -> (i32, i32, u32, u32) {
    let k = (sw * 0.7 / pw).min(sh * 0.7 / ph).min(1.0);
    // (wide enough for its three buttons (Copy, Edit, ×: 114 px) and tall enough for them: a
    // narrow one had Copy off its edge (#195); the picture sits in the middle of the extra)
    let (w, h) = ((pw * k).round().max(120.0), (ph * k).round().max(48.0));
    let (x, y) = match at { Some((x, y)) if k >= 1.0 => (x.round(), y.round()), _ => ((sw - w) / 2.0, (sh - h) / 2.0) };
    (x.max(0.0) as i32, y.max(0.0) as i32, w as u32, h as u32)
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, img: &Pixmap, see: f32, hover: bool, hit: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    let r = 10.0 * s;
    let c = &p.colors;
    let mut edge = if hover { c.accent } else { c.text };
    if !hover { edge.set_alpha(0.25); }
    let alpha = |mut col: tiny_skia::Color, a: f32| { col.set_alpha((col.alpha() * a).clamp(0.0, 1.0)); col };
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, alpha(edge, see));
    crate::notify::clear_inside(&mut pm, 2.0 * s, 2.0 * s, wf - 4.0 * s, hf - 4.0 * s, r - 2.0 * s);
    Painter::pill(&mut pm, 2.0 * s, 2.0 * s, wf - 4.0 * s, hf - 4.0 * s, r - 2.0 * s, alpha(c.frame(), see));
    // the picture, fitted inside the edge (its corners clipped round)
    let (iw, ih) = (wf - 4.0 * s, hf - 4.0 * s);
    let k = (iw / img.width() as f32).min(ih / img.height() as f32);
    let (dx, dy) = (2.0 * s + (iw - img.width() as f32 * k) / 2.0, 2.0 * s + (ih - img.height() as f32 * k) / 2.0);
    let mut mask = tiny_skia::Mask::new(w, h);
    if let (Some(m), Some(rect)) = (&mut mask, tiny_skia::Rect::from_xywh(2.0 * s, 2.0 * s, iw, ih)) {
        let path = rounded(rect, r - 2.0 * s).unwrap_or_else(|| tiny_skia::PathBuilder::from_rect(rect));
        m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity());
    }
    pm.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { opacity: see, quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), mask.as_ref());
    hits.push((0.0, 0.0, wf / s, hf / s, Hit::Body));
    if hover {
        let high = c.m("surface_container_high", (26, 26, 26), 1.0);
        let (frame, text) = (c.frame(), c.text);
        let mut x = wf / s - 8.0 - 30.0;
        for (ic, h) in [("close", Hit::Close), ("edit", Hit::Edit), ("content_copy", Hit::Copy)] {
            Painter::pill(&mut pm, x * s, 8.0 * s, 30.0 * s, 30.0 * s, 15.0 * s, if hit == Some(h) { high } else { alpha(frame, 0.85) });
            glyph_f(p, &mut pm, ic, x + 15.0, 23.0, 17.0, text, s, false);
            hits.insert(0, (x, 8.0, 30.0, 30.0, h));
            x -= 34.0;
        }
    }
    hits
}

fn rounded(r: tiny_skia::Rect, rad: f32) -> Option<tiny_skia::Path> {
    let (x, y, w, h) = (r.x(), r.y(), r.width(), r.height());
    let k = rad.min(w / 2.0).min(h / 2.0);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + k, y);
    pb.line_to(x + w - k, y);
    pb.quad_to(x + w, y, x + w, y + k);
    pb.line_to(x + w, y + h - k);
    pb.quad_to(x + w, y + h, x + w - k, y + h);
    pb.line_to(x + k, y + h);
    pb.quad_to(x, y + h, x, y + h - k);
    pb.line_to(x, y + k);
    pb.quad_to(x, y, x + k, y);
    pb.close();
    pb.finish()
}
