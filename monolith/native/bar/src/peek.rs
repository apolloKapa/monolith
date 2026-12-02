//! The Now playing peek (Bar → Now playing peek, the shell's status/MediaPeek): hovering the bar's
//! media module a moment shows a small player under it: the cover, the title and artist, how far
//! through it is, and back / play-pause / next. A click on the cover opens the Media page.

use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;

pub const W: u32 = 360;
pub const H: u32 = 128;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Art, Prev, Play, Next }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the card at `progress` (opening); returns each control's box (logical) and what it is
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, m: &crate::widgets::Media, at: f64, art: Option<&tiny_skia::Pixmap>, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let control = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::cc::edged(&mut pm, 0.0, 0.0, wf, hf, 18.0, s, c.drop_fill(), if ow > 0.0 { oc } else { c.hair });
    crate::finish::panel(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s);
    // the cover
    let (ax, ay, ad) = (12.0, 12.0, 104.0);
    Painter::pill(&mut pm, ax * s, ay * s, ad * s, ad * s, 14.0 * s, control);
    match art {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let Some(mk) = &mut mask {
                let r = 14.0 * s;
                let (x0, y0, x1, y1) = (ax * s, ay * s, (ax + ad) * s, (ay + ad) * s);
                let k = 0.5523 * r;
                let mut pb = tiny_skia::PathBuilder::new();
                pb.move_to(x0 + r, y0); pb.line_to(x1 - r, y0); pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
                pb.line_to(x1, y1 - r); pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
                pb.line_to(x0 + r, y1); pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
                pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0); pb.close();
                if let Some(path) = pb.finish() { mk.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity()); }
            }
            let k = ad * s / a.width().min(a.height()).max(1) as f32;
            let (ox, oy) = (ax * s - (a.width() as f32 * k - ad * s) / 2.0, ay * s - (a.height() as f32 * k - ad * s) / 2.0);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, ox, oy), mask.as_ref());
        }
        None => crate::cc::glyph(p, &mut pm, "music_note", ax + ad / 2.0, ay + ad / 2.0, 40.0, sub, s),
    }
    hits.push((ax, ay, ad, ad, Hit::Art));
    // the title and artist
    let tx = ax + ad + 14.0;
    let room = wf - tx - 14.0;
    let cut = |p: &mut Painter, t: &str, px: f32, k: u8| -> String {
        let mut t = t.to_string();
        if p.width_k(&t, px * s, k) / s <= room { return t; }
        while p.width_k(&format!("{t}…"), px * s, k) / s > room && t.chars().count() > 1 { t.pop(); }
        format!("{t}…")
    };
    let title = cut(p, if m.title.is_empty() { "Unknown track" } else { m.title.as_str() }, 14.0, 5);
    p.text_k(&mut pm, &title, tx * s, (ay + 12.0) * s, 14.0 * s, text, 5);
    let artist = cut(p, &m.artist, 12.0, 0);
    p.text_k(&mut pm, &artist, tx * s, (ay + 31.0) * s, 12.0 * s, sub, 0);
    // how far through it is
    let frac = if m.len > 0.0 { (at / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (by, bw) = (66.0, room);
    if crate::draw::look().wavy { crate::cc::wavy_line(&mut pm, tx * s, by * s, bw * s, frac, s, accent, control); }
    else {
        Painter::pill(&mut pm, tx * s, (by - 2.0) * s, bw * s, 4.0 * s, 2.0 * s, control);
        Painter::pill(&mut pm, tx * s, (by - 2.0) * s, (bw * frac).max(4.0) * s, 4.0 * s, 2.0 * s, accent);
    }
    // back, play or pause, next
    let mut bx = tx - 4.0;
    let cy = hf - 12.0 - 18.0;
    for (ic, d, hit) in [("skip_previous", 36.0, Hit::Prev), (if m.playing { "pause" } else { "play_arrow" }, 48.0, Hit::Play), ("skip_next", 36.0, Hit::Next)] {
        let lead = hit == Hit::Play;
        let hk = if hover == Some(hit) { 0.1 } else { 0.0 };
        let body = if lead { accent } else { alpha(high, 1.0) };
        let body = crate::draw::lerp(body, if lead { on_accent } else { text }, hk);
        Painter::pill(&mut pm, bx * s, (cy - 18.0) * s, d * s, 36.0 * s, 18.0 * s, body);
        crate::cc::glyph_f(p, &mut pm, ic, bx + d / 2.0, cy, if lead { 22.0 } else { 18.0 }, if lead { on_accent } else { text }, s, lead);
        hits.push((bx, cy - 18.0, d, 36.0, hit));
        bx += d + 6.0;
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}
