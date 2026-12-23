//! The widgets' Cyberpunk looks (the Quickshell shell's wall/faces/*Cyber.qml): a dark panel with
//! a cut corner and neon edges, a yellow tag, text with red and cyan ghosts, bars of blocks.

use crate::draw::{c, Painter};
use crate::faces::{alpha, fill, opt_num, opt_on, opt_str, Buttons, Now};
use crate::wfaces::{elide, fit_px, lh};
use tiny_skia::{Color, PathBuilder, PixmapMut};

pub struct Card { pub neon: Color, pub edge: Color, pub hot: Color, pub ink: Color, pub dim: Color, pub bold: u8, pub semi: u8, pub u: f32, pub line: f32, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

fn own(p: &Painter, n: &Now, key: &str, d: Color) -> Color {
    match opt_str(n.o, key, "") { "" => d, "accent" => p.colors.accent, "text" => p.colors.text, v if v.len() == 7 && v.starts_with('#') => crate::faces::opt_col(p, n.o, key, d), _ => d }
}
const DARK: (u8, u8, u8) = (0x0a, 0x0a, 0x12);

/// the panel: its corners cut top-left and bottom-right, a thin neon edge, three accents on it
#[allow(clippy::too_many_arguments)]
fn panel(pm: &mut PixmapMut, w: f32, h: f32, cut: f32, line: f32, u: f32, a: f32, neon: Color, edge: Color, bars: (f32, f32, f32, f32), s: f32) {
    let poly = |inset: f32| {
        let mut pb = PathBuilder::new();
        let (i, k) = (inset, inset * 0.414);
        pb.move_to(cut + k, i); pb.line_to(w - i, i); pb.line_to(w - i, h - cut - k); pb.line_to(w - cut - k, h - i); pb.line_to(i, h - i); pb.line_to(i, cut + k);
        pb.close();
        pb.finish()
    };
    if let Some(path) = poly(0.0) { fill(pm, &path, alpha(edge, 0.85)); }
    if let Some(path) = poly(line) {
        let mut paint = tiny_skia::Paint { anti_alias: true, blend_mode: tiny_skia::BlendMode::Source, ..Default::default() };
        paint.set_color(c(5, 5, 13, (a.clamp(0.0, 1.0) * 255.0) as u8));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
    // (faint scan lines over the panel)
    let mut y = line + 2.0 * s;
    while y < h - line { Painter::pill_plain(pm, line + if y < cut { cut - y } else { 0.0 }, y, w - 2.0 * line - if y < cut { cut - y } else { 0.0 } - if y > h - cut { y - (h - cut) } else { 0.0 }, s.max(1.0), 0.0, c(255, 255, 255, 8)); y += 3.0 * s; }
    let (bw1, bw2, bh2, t) = bars;
    let t = t.max(2.0 * s);
    Painter::pill_plain(pm, w * 0.62, 0.0, u * bw1, t, 0.0, neon);
    Painter::pill_plain(pm, 0.0, h - t, u * bw2, t, 0.0, edge);
    Painter::pill_plain(pm, 0.0, h - u * bh2, t, u * bh2, 0.0, edge);
}

pub fn card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, label: &str) -> Card {
    let neon = own(p, n, "mainColor", c(0xfc, 0xee, 0x0a, 255));
    let edge = own(p, n, "accentColor", c(0x00, 0xf0, 0xff, 255));
    let (bold, semi) = (p.font_k("Rajdhani", 3), p.font_k("Rajdhani", 5));
    let u = w.min(h).max(40.0 * s);
    let cut = w.min(h) * 0.12;
    let line = (u * 0.008).max(s);
    if opt_on(n.o, "frame", true) { panel(pm, w, h, cut, line, u, opt_num(n.o, "bgOpacity", 0.7) as f32, neon, edge, (0.28, 0.16, 0.2, u * 0.018), s); }
    let (tx, ty, th) = (cut + u * 0.04, u * 0.07, (u * 0.12).max(14.0 * s));
    if !label.is_empty() {
        let up = label.to_uppercase();
        let px = (th * 0.72).max(9.0 * s);
        let tw = p.width_k(&up, px, bold) + s * up.chars().count().saturating_sub(1) as f32;
        Painter::pill_plain(pm, tx, ty, tw + u * 0.08, th, 0.0, neon);
        let mut cx = tx + u * 0.04;
        for ch in up.chars() { let mut b = [0u8; 4]; cx = p.text_k(pm, ch.encode_utf8(&mut b), cx, ty + th / 2.0, px, c(DARK.0, DARK.1, DARK.2, 255), bold) + s; }
    }
    let bx = cut * 0.6 + u * 0.04;
    let by = if label.is_empty() { u * 0.07 } else { ty + th + u * 0.05 };
    Card { neon, edge, hot: c(0xff, 0x2a, 0x6d, 255), ink: c(0xe8, 0xf6, 0xff, 255), dim: c(191, 230, 255, 128), bold, semi, u, line, x: bx, y: by, w: (w - bx - u * 0.08).max(1.0), h: (h - by - u * 0.08).max(1.0) }
}

/// text as big as its box allows, a red ghost to its left and a cyan one to its right (CyberText);
/// `align` 0 left, 1 centre. Returns the text's width
#[allow(clippy::too_many_arguments)]
fn text(p: &mut Painter, pm: &mut PixmapMut, cd: &Card, t: &str, x: f32, y: f32, w: f32, h: f32, col: Color, k: u8, ghosts: bool, align: u8) -> f32 {
    if w < 2.0 || h < 2.0 { return 0.0; }
    let px = fit_px(p, t, k, w, h).max(8.0).min(h.max(8.0));
    let shown = elide(p, t, px, k, w);
    let tw = p.width_k(&shown, px, k);
    let tx = x + if align == 1 { (w - tw) / 2.0 } else { 0.0 };
    let mid = y + h / 2.0;
    if ghosts {
        let split = (h * 0.03).max(1.0);
        p.text_k(pm, &shown, tx - split, mid, px, alpha(cd.hot, 0.55), k);
        p.text_k(pm, &shown, tx + split, mid, px, alpha(cd.edge, 0.55), k);
    }
    p.text_k(pm, &shown, tx, mid, px, col, k);
    tw
}

/// a line of text of a set size, in the card's font, sitting in a row `h` tall
#[allow(clippy::too_many_arguments)]
fn label(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, h: f32, px: f32, col: Color, k: u8, room: f32) -> f32 {
    let shown = elide(p, t, px, k, room);
    p.text_k(pm, &shown, x, y + h / 2.0, px, col, k)
}

/// a bar of blocks: so many lit, the last one hot (CyberBar)
#[allow(clippy::too_many_arguments)]
fn bar(pm: &mut PixmapMut, cd: &Card, x: f32, y: f32, w: f32, h: f32, value: f32, count: usize) {
    let lit = (value.clamp(0.0, 1.0) * count as f32).round() as usize;
    let sp = (h * 0.25).max(1.0);
    let bw = ((w - sp * (count - 1) as f32) / count as f32).max(1.0);
    for i in 0..count { Painter::pill_plain(pm, x + i as f32 * (bw + sp), y, bw, h, 0.0, if i < lit { if i + 1 == lit { cd.hot } else { cd.edge } } else { alpha(cd.edge, 0.12) }); }
}

pub fn clock(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let has = |k: &str| !opt_str(n.o, k, "").is_empty();
    let neon = if has("mainColor") { crate::faces::opt_col(p, n.o, "mainColor", p.colors.text) } else { c(0xfc, 0xee, 0x0a, 255) };
    let edge = if has("accentColor") { crate::faces::opt_col(p, n.o, "accentColor", p.colors.accent) } else { c(0x00, 0xf0, 0xff, 255) };
    let hot = c(0xff, 0x2a, 0x6d, 255);
    let fam = opt_str(n.o, "font", "");
    let (bold, semi) = (p.font_k(if fam.is_empty() { "Rajdhani" } else { fam }, 3), p.font_k(if fam.is_empty() { "Rajdhani" } else { fam }, 5));
    let h12 = crate::faces::hour12(n.o);
    let u = (w / 3.2).min(h);
    let cut = u * 0.12;
    if opt_on(n.o, "frame", true) { panel(pm, w, h, cut, (u * 0.012).max(s), u, 0.62, neon, edge, (0.32, 0.18, 0.22, u * 0.02), s); }
    let (bx, by, bw, bh) = (cut + u * 0.04, u * 0.08, w - cut - u * 0.04 - u * 0.1, h - u * 0.08 - u * 0.09);
    // the heading: a tag and the line's state
    let (hh, hpx) = (u * 0.15, u * 0.1);
    let lw = p.width_k("LOCAL TIME", hpx, bold) + u * 0.01 * 9.0;
    Painter::pill_plain(pm, bx, by, lw + u * 0.1, hh, 0.0, neon);
    let mut cx = bx + u * 0.05;
    for ch in "LOCAL TIME".chars() { let mut b = [0u8; 4]; cx = p.text_k(pm, ch.encode_utf8(&mut b), cx, by + hh / 2.0, hpx, c(0x0a, 0x0a, 0x0f, 255), bold) + u * 0.01; }
    let state = if h12 { if n.hms.0 < 12 { "AM" } else { "PM" } } else { "SYNC OK" };
    let mut cx = bx + lw + u * 0.1 + u * 0.05;
    for ch in state.chars() { let mut b = [0u8; 4]; cx = p.text_k(pm, ch.encode_utf8(&mut b), cx, by + hh / 2.0, hpx, alpha(edge, 0.9), semi) + u * 0.012; }
    // the foot: the seconds as thirty blocks, the date over them
    let seg_h = (u * 0.035).max(3.0 * s);
    let seg_y = by + bh - seg_h;
    let sp = (u * 0.012).max(1.0);
    let sw = (bw - sp * 29.0) / 30.0;
    let lit = (n.hms.2 / 2 + 1) as usize;
    for i in 0..30 { Painter::pill_plain(pm, bx + i as f32 * (sw + sp), seg_y, sw, seg_h, 0.0, if i < lit { if i + 1 == lit { neon } else { edge } } else { alpha(edge, 0.16) }); }
    let dpx = u * 0.11;
    let dl = lh(p, dpx, bold);
    let dy = seg_y - u * 0.04 - dl;
    let d = crate::wfaces::today();
    let mut cx = bx;
    for ch in crate::wfaces::day3(d.wday).to_uppercase().chars() { let mut b = [0u8; 4]; cx = p.text_k(pm, ch.encode_utf8(&mut b), cx, dy + dl / 2.0, dpx, hot, bold) + u * 0.015; }
    cx = p.text_k(pm, "//", cx - u * 0.015 + u * 0.04, dy + dl / 2.0, dpx, alpha(edge, 0.5), bold) + u * 0.04;
    for ch in format!("{:02}.{:02}.{}", d.mday, d.mon + 1, d.year).chars() { let mut b = [0u8; 4]; cx = p.text_k(pm, ch.encode_utf8(&mut b), cx, dy + dl / 2.0, dpx, alpha(edge, 0.95), semi) + u * 0.015; }
    // the time between them, as big as fits, the seconds small after it
    let (ty, th) = (by + hh + u * 0.02, dy - u * 0.02 - (by + hh + u * 0.02));
    if th < 6.0 { return; }
    let hour = if h12 { match n.hms.0 % 12 { 0 => 12, x => x } } else { n.hms.0 };
    let t = format!("{:02}:{:02}", hour, n.hms.1);
    let secs = format!("{:02}", n.hms.2);
    let tight = p.glyph_k('8', 100.0, bold).map_or(70.0, |(m, _)| m.height as f32).max(1.0);
    let (adv_big, adv_small) = (p.width_k("88:88", 100.0, bold), p.width_k("88", 100.0, bold));
    let px = (th / tight * 92.0).min(bw / (adv_big + adv_small * 0.4 + 6.0) * 96.0).max(10.0);
    let split = (u * 0.012).max(1.5);
    let mid = ty + th / 2.0;
    // (a digit changing: the time glitches. Torn into slices pushed sideways, its colours split
    // wider, the old and the new digit flickering in turn until it locks: digitfade::glitch)
    let mut going: Option<f32> = None;
    let shown: String = t.chars().enumerate().map(|(i, ch)| match crate::digitfade::step(0, i, ch) {
        Some((was, v)) => { going = Some(going.map_or(v, |g: f32| g.min(v))); (ch, Some(was)) }
        None => (ch, None),
    }).collect::<Vec<_>>().into_iter().map(|(ch, was)| match (was, going) {
        (Some(was), Some(v)) => if crate::digitfade::glitch(v, n.hms.1 * 60 + n.hms.0, 1).0 { ch } else { was },
        _ => ch,
    }).collect();
    let (a, de) = p.metrics(px, bold);
    let base = (mid + (a + de) / 2.0).round();
    let draw_time = |p: &mut Painter, pm: &mut PixmapMut, t: &str, split: f32| -> f32 {
        p.text_k(pm, t, bx - split, mid, px, alpha(hot, 0.55), bold);
        p.text_k(pm, t, bx + split, mid, px, alpha(edge, 0.55), bold);
        // (the digits themselves: one colour, a colour each, or a gradient over them)
        if opt_str(n.o, "colorMode", "solid") == "solid" { p.text_at(pm, t, bx, base, px, neon, bold) } else {
            match tiny_skia::Pixmap::new(pm.width(), pm.height()) {
                Some(mut layer) => {
                    let e = crate::wfaces::inked(p, &mut layer.as_mut(), n, t, bx, base, px, bold, neon, 0, 0.0, 0.0);
                    crate::wfaces::tint(p, &mut layer.as_mut(), n);
                    pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                    e
                }
                None => p.text_at(pm, t, bx, base, px, neon, bold),
            }
        }
    };
    let end = match (going, tiny_skia::Pixmap::new(pm.width(), pm.height())) {
        (Some(v), Some(mut layer)) => {
            let (_, shifts, wider) = crate::digitfade::glitch(v, n.hms.1 * 60 + n.hms.0, 9);
            let e = crate::digitfade::scoped(None, || draw_time(p, &mut layer.as_mut(), &shown, split + wider * px));
            tear(pm, &layer, ty, ty + th, &shifts, px);
            e
        }
        _ => crate::digitfade::scoped(None, || draw_time(p, pm, &shown, split)),
    };
    // (the seconds: each fading as it changes)
    let mut sx = end + px * 0.06;
    let spx = px * 0.4;
    for (i, ch) in secs.chars().enumerate() {
        let mut b = [0u8; 4];
        let now = &*ch.encode_utf8(&mut b);
        let col = alpha(edge, 0.9);
        match crate::digitfade::step(1, i, ch) {
            None => { sx = p.text_at(pm, now, sx, base, spx, col, bold); }
            Some((was, v)) => {
                let (oa, lift, na, drop) = crate::digitfade::fade(v);
                let mut b2 = [0u8; 4];
                if oa > 0.0 { p.text_at(pm, was.encode_utf8(&mut b2), sx, base - lift * spx, spx, alpha(col, oa), bold); }
                let e = sx + p.width_k(now, spx, bold);
                if na > 0.0 { p.text_at(pm, now, sx, base + drop * spx, spx, alpha(col, na), bold); }
                sx = e;
            }
        }
    }
}

/// `layer` laid over `pm`, the rows from `y0` to `y1` cut into as many slices as `shifts`, each
/// pushed sideways by its shift (a share of `px`)
fn tear(pm: &mut PixmapMut, layer: &tiny_skia::Pixmap, y0: f32, y1: f32, shifts: &[f32], px: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    if layer.width() as usize != w || layer.height() as usize != h { return; }
    let (a, b) = (y0.max(0.0) as usize, (y1.ceil().max(0.0) as usize).min(h));
    let band = ((b.saturating_sub(a)) as f32 / shifts.len().max(1) as f32).max(1.0);
    let src = layer.data();
    let dst = pm.data_mut();
    for y in 0..h {
        let dx = if y >= a && y < b { shifts.get(((y - a) as f32 / band) as usize).map_or(0, |s| (s * px).round() as i32) } else { 0 };
        for x in 0..w {
            let sx = x as i32 - dx;
            if sx < 0 || sx >= w as i32 { continue; }
            let si = (y * w + sx as usize) * 4;
            let sa = src[si + 3] as u32;
            if sa == 0 { continue; }
            let di = (y * w + x) * 4;
            for k in 0..4 { dst[di + k] = (src[si + k] as u32 + dst[di + k] as u32 * (255 - sa) / 255) as u8; }
        }
    }
}

pub fn date(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Date");
    let d = crate::wfaces::today();
    let (dw, dh) = (cd.w * 0.42, cd.h * 0.78);
    text(p, pm, &cd, &format!("{:02}", d.mday), cd.x, cd.y, dw, dh, cd.ink, cd.bold, true, 0);
    let x = cd.x + dw + cd.u * 0.06;
    let (h1, h2, sp) = (cd.u * 0.2, cd.u * 0.15, cd.u * 0.03);
    let top = cd.y + dh / 2.0 - (h1 + sp + h2) / 2.0;
    text(p, pm, &cd, &crate::wfaces::day(d.wday).to_uppercase(), x, top, cd.x + cd.w - x, h1, cd.neon, cd.bold, false, 0);
    text(p, pm, &cd, &format!("{} {}", crate::wfaces::month(d.mon), d.year).to_uppercase(), x, top + h1 + sp, cd.x + cd.w - x, h2, cd.dim, cd.semi, false, 0);
    let (bh, gap) = ((cd.u * 0.035).max(3.0 * s), cd.u * 0.02);
    let bw = (cd.w - gap * 6.0) / 7.0;
    for i in 0..7 { Painter::pill_plain(pm, cd.x + i as f32 * (bw + gap), cd.y + cd.h - bh, bw, bh, 0.0, if i == (d.wday + 6) % 7 { cd.neon } else { alpha(cd.edge, 0.2) }); }
}

pub fn weather(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Atmos");
    let (ic, temp, words, city) = match n.weather { Some(wt) => (crate::desk::weather_icon(wt.code, wt.day), format!("{}°", wt.temp.round()), crate::desk::describe(wt.code), wt.city.clone()), None => ("cloud", "--°".to_string(), "", String::new()) };
    text(p, pm, &cd, &temp, cd.x, cd.y, cd.w * 0.62, cd.h * 0.62, cd.ink, cd.bold, true, 0);
    let isz = (cd.h * 0.55).min(cd.w * 0.32);
    crate::wfaces::icon(p, pm, ic, cd.x + cd.w - isz / 2.0, cd.y + isz / 2.0, isz, cd.edge, true);
    text(p, pm, &cd, &words.to_uppercase(), cd.x, cd.y + cd.h - cd.u * 0.12 - cd.u * 0.14, cd.w, cd.u * 0.14, cd.neon, cd.bold, false, 0);
    text(p, pm, &cd, &city.to_uppercase(), cd.x, cd.y + cd.h - cd.u * 0.1, cd.w, cd.u * 0.1, cd.dim, cd.semi, false, 0);
}

pub fn music(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV};
    let m = n.media;
    let has = !m.title.is_empty();
    let cd = card(p, pm, w, h, s, n, if has && m.playing { "Audio feed // live" } else { "Audio feed" });
    let th = cd.h * 0.3;
    text(p, pm, &cd, if has { &m.title } else { "No signal" }, cd.x, cd.y, cd.w, th, cd.ink, cd.bold, true, 0);
    if has { text(p, pm, &cd, &m.artist.to_uppercase(), cd.x, cd.y + th + cd.u * 0.02, cd.w, cd.h * 0.17, cd.neon, cd.bold, false, 0); }
    bar(pm, &cd, cd.x, cd.y + cd.h * 0.58, cd.w, (cd.u * 0.045).max(3.0 * s), if m.len > 0.0 { (m.pos / m.len) as f32 } else { 0.0 }, 24);
    let (kh, sp) = (cd.u * 0.22, cd.u * 0.06);
    let widths = [cd.u * 0.26, cd.u * 0.34, cd.u * 0.26];
    let mut x = cd.x + (cd.w - widths.iter().sum::<f32>() - 2.0 * sp) / 2.0;
    let y = cd.y + cd.h - kh;
    let mut out = Vec::new();
    for (i, (glyph, id)) in [("skip_previous", PREV), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY), ("skip_next", NEXT)].into_iter().enumerate() {
        let kw = widths[i];
        if i == 1 { Painter::pill_plain(pm, x, y, kw, kh, 0.0, cd.edge); } else {
            Painter::pill_plain(pm, x, y, kw, kh, 0.0, cd.edge);
            Painter::clear_box(pm, x + cd.line, y + cd.line, kw - 2.0 * cd.line, kh - 2.0 * cd.line, 0.0);
            if n.hover == Some(id) { Painter::pill_plain(pm, x + cd.line, y + cd.line, kw - 2.0 * cd.line, kh - 2.0 * cd.line, 0.0, alpha(cd.edge, 0.18)); }
        }
        crate::wfaces::icon(p, pm, glyph, x + kw / 2.0, y + kh / 2.0, kh * 0.8, if i == 1 { c(DARK.0, DARK.1, DARK.2, 255) } else { cd.edge }, true);
        out.push((x / s, y / s, kw / s, kh / s, id));
        x += kw + sp;
    }
    out
}

pub fn visualizer(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Signal");
    let v = crate::wfaces::Vis { continuous: false, mirror: false, flip: false, bars: 0, spacing: (cd.u * 0.02).max(2.0 * s), min_bar: (cd.u * 0.03).max(4.0 * s), min_len: 3.0 * s, round: 0.0, scale_y: 1.0, fade: true, dynamic: true, fill: 0.9, col: cd.edge, col2: cd.hot };
    // (square blocks: drawn through a mask of the whole body, so their corners stay sharp)
    let mask = tiny_skia::Mask::new(pm.width(), pm.height()).map(|mut m| { if let Some(r) = tiny_skia::Rect::from_xywh(cd.x, cd.y, cd.w, cd.h) { m.fill_path(&PathBuilder::from_rect(r), tiny_skia::FillRule::Winding, false, tiny_skia::Transform::identity()); } m });
    crate::wfaces::cava_bars(pm, cd.x, cd.y, cd.w, cd.h, n.levels, n.editing, &v, 1.0, mask.as_ref());
}

pub fn calendar(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let d = crate::wfaces::today();
    let cd = card(p, pm, w, h, s, n, &format!("{} {}", crate::wfaces::month(d.mon), d.year));
    let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
    let days = match d.mon { 1 => if (d.year % 4 == 0 && d.year % 100 != 0) || d.year % 400 == 0 { 29 } else { 28 }, 3 | 5 | 8 | 10 => 30, _ => 31 };
    let (cw, ch) = (cd.w / 7.0, cd.h / 7.0);
    let px = (ch * 0.6).max(8.0 * s);
    for (i, l) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        let tw = p.width_k(l, px, cd.bold);
        p.text_k(pm, l, cd.x + i as f32 * cw + (cw - tw) / 2.0, cd.y + ch / 2.0, px, cd.edge, cd.bold);
    }
    let hol = crate::holidays::of_month(d.year, d.mon as u32 + 1);
    for i in first..first + days {
        let day = (i - first + 1) as u32;
        let (cx, cy) = (cd.x + (i % 7) as f32 * cw + cw / 2.0, cd.y + (1 + i / 7) as f32 * ch + ch / 2.0);
        let now = day == d.mday;
        if now { Painter::pill_plain(pm, cx - cw * 0.43, cy - ch * 0.43, cw * 0.86, ch * 0.86, 0.0, cd.neon); }
        // (a public holiday (#84): framed in the hot colour)
        let off = hol >> day & 1 == 1;
        if off { Painter::edge_only(pm, cx - cw * 0.43, cy - ch * 0.43, cw * 0.86, ch * 0.86, 0.0, (cd.line * 1.2).max(1.5 * s), cd.hot); }
        let t = day.to_string();
        let k = if now { cd.bold } else { cd.semi };
        let tw = p.width_k(&t, px, k);
        p.text_k(pm, &t, cx - tw / 2.0, cy, px, if now { c(DARK.0, DARK.1, DARK.2, 255) } else if off { cd.hot } else if i % 7 >= 5 { cd.dim } else { cd.ink }, k);
    }
}

pub fn usage(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Sys diag");
    let y = &n.sys;
    let rows = [("CPU", y.cpu, format!("{}%", (y.cpu * 100.0).round())), ("MEM", y.mem, format!("{}%", (y.mem * 100.0).round())), ("GPU", y.gpu, format!("{}%", (y.gpu * 100.0).round())), ("TMP", (y.temp / 100.0).min(1.0), format!("{}°", y.temp.round()))];
    let rh = cd.h * 0.2;
    let gap = (cd.h - 4.0 * rh) / 3.0;
    let px = (rh * 0.75).max(6.0);
    for (i, (name, v, val)) in rows.iter().enumerate() {
        let ry = cd.y + i as f32 * (rh + gap);
        label(p, pm, name, cd.x, ry, rh, px, cd.neon, cd.bold, cd.w * 0.18);
        bar(pm, &cd, cd.x + cd.w * 0.18, ry + rh * 0.275, cd.w * 0.6, rh * 0.45, *v, 16);
        let vw = p.width_k(val, px, cd.bold);
        p.text_k(pm, val, cd.x + cd.w - vw, ry + rh / 2.0, px, cd.ink, cd.bold);
    }
}

/// one reading big over a bar of blocks: the CPU, memory, temperature, disk or the battery (MetricCyber)
pub fn metric(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, kind: &str) {
    let b = (kind == "battery").then(crate::wfaces::battery);
    let value = match (kind, &b) { (_, Some(b)) => b.level, ("ram", _) => n.sys.mem, ("temp", _) => (n.sys.temp / 100.0).min(1.0), ("disk", _) => { let (u, a) = crate::wfaces::disk(); if a > 0 { u as f32 / a as f32 } else { 0.0 } } _ => n.sys.cpu };
    let number = if kind == "temp" { format!("{}°", n.sys.temp.round()) } else { format!("{}%", (value * 100.0).round()) };
    let name = match (kind, &b) { (_, Some(b)) => if b.charging { "Power // charging" } else { "Power" }, ("ram", _) => "Memory", ("temp", _) => "Thermal", ("disk", _) => "Storage", _ => "CPU" };
    let cd = card(p, pm, w, h, s, n, name);
    text(p, pm, &cd, &number, cd.x, cd.y, cd.w, cd.h * 0.62, if value > 0.85 { cd.hot } else { cd.ink }, cd.bold, true, 1);
    let bh = (cd.u * 0.06).max(4.0 * s);
    bar(pm, &cd, cd.x, cd.y + cd.h - bh, cd.w, bh, value, 12);
}

pub fn github(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let crate::github::Seen { days, total, failed, user, loaded } = crate::github::days();
    // (contributions in the last year, as the other face and GitHub's count say: "Commits" and
    // "this year" they weren't (#512))
    let cd = card(p, pm, w, h, s, n, &crate::i18n::trf("Contributions // {}", &[&(if user.is_empty() { "set a user" } else { &user })]));
    // (a number only once one's come in: "0" stood there while loading, or when GitHub couldn't be
    // reached (#511))
    let shown = if loaded { total.to_string() } else if failed && !user.is_empty() { "--".into() } else { "…".into() };
    let tw = text(p, pm, &cd, &shown, cd.x, cd.y, cd.w * 0.4, cd.h * 0.42, cd.ink, cd.bold, true, 0);
    let px = (cd.u * 0.09).max(9.0 * s);
    label(p, pm, "LAST 12 MONTHS", cd.x + tw.min(cd.w * 0.4) + cd.u * 0.04, cd.y, cd.h * 0.42, px, cd.neon, cd.bold, cd.w * 0.5);
    let gh = cd.h * 0.5;
    let gy = cd.y + cd.h - gh;
    let sp = (gh / 7.0 * 0.18).max(1.0);
    let cell = (gh - sp * 6.0) / 7.0;
    let weeks = ((cd.w / (gh / 7.0)).floor() as usize).max(4);
    // (calendar weeks, each day in its weekday's row, the last week as far as it's got (#513))
    let cols = crate::github::weeks(&days);
    let shown = &cols[cols.len().saturating_sub(weeks)..];
    for (ci, col) in shown.iter().enumerate() {
        for (ri, d) in col.iter().enumerate() {
            let Some(d) = d else { continue };
            let col = if d.level == 0 { alpha(cd.edge, 0.1) } else if d.level >= 4 { cd.hot } else { alpha(cd.edge, 0.3 + 0.2 * d.level as f32) };
            Painter::pill_plain(pm, cd.x + ci as f32 * (cell + sp), gy + ri as f32 * (cell + sp), cell, cell, 0.0, col);
        }
    }
}

pub fn notes(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Memo");
    crate::wfaces::notes_board(p, pm, cd.x, cd.y, cd.w, cd.h, (cd.u * 0.06).max(11.0 * s), s, cd.ink, cd.dim);
}

pub fn words(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, opt_str(n.o, "cyberLabel", "Transmission"));
    let t = match opt_str(n.o, "textContent", "") { "" => "Wake up, samurai", t => t };
    text(p, pm, &cd, t, cd.x, cd.y, cd.w, cd.h, cd.ink, cd.bold, true, 0);
}

pub fn picture(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Visual");
    let own = opt_str(n.o, "imagePath", "");
    let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
    let path = path.trim_start_matches("file://");
    match crate::wfaces::pic_for(path, true, 3, cd.w.round(), cd.h.round()) {
        Some(pic) => {
            pm.draw_pixmap(cd.x.round() as i32, cd.y.round() as i32, pic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            let mut y = cd.y;
            while y < cd.y + cd.h { Painter::pill_plain(pm, cd.x, y, cd.w, s.max(1.0), 0.0, c(0, 0, 0, 30)); y += 3.0 * s; }
        }
        None => crate::wfaces::icon(p, pm, "image", cd.x + cd.w / 2.0, cd.y + cd.h / 2.0, cd.w.min(cd.h) * 0.35, cd.dim, false),
    }
}

pub fn user(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Operator");
    let side = cd.h.min(cd.w * 0.38);
    let py = cd.y + (cd.h - side) / 2.0;
    Painter::pill_plain(pm, cd.x, py, side, side, 0.0, cd.edge);
    Painter::clear_box(pm, cd.x + cd.line, py + cd.line, side - 2.0 * cd.line, side - 2.0 * cd.line, 0.0);
    match n.avatar {
        Some(a) => crate::wfaces::cover(pm, a, cd.x + cd.line * 2.0, py + cd.line * 2.0, side - cd.line * 4.0, side - cd.line * 4.0, 0.0, 1.0),
        None => crate::wfaces::icon(p, pm, "person", cd.x + side / 2.0, py + side / 2.0, side * 0.6, cd.dim, true),
    }
    Painter::pill_plain(pm, cd.x + side * 0.65, py, side * 0.35, (cd.u * 0.018).max(2.0 * s), 0.0, cd.neon);
    let x = cd.x + side + cd.u * 0.06;
    let room = cd.x + cd.w - x;
    let (h1, h2, h3, sp) = (cd.u * 0.22, cd.u * 0.12, cd.u * 0.11, cd.u * 0.03);
    let top = cd.y + (cd.h - (h1 + h2 + h3 + 2.0 * sp)) / 2.0;
    let host = std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).ok().filter(|h| !h.is_empty()).unwrap_or("local".into());
    let up = crate::cc::up_secs().map_or(String::new(), |t| crate::faces::fmt(t as u64));
    text(p, pm, &cd, &n.user.to_uppercase(), x, top, room, h1, cd.ink, cd.bold, true, 0);
    text(p, pm, &cd, &crate::i18n::trf("NODE // {}", &[&(host.to_uppercase())]), x, top + h1 + sp, room, h2, cd.neon, cd.bold, false, 0);
    text(p, pm, &cd, &crate::i18n::trf("UPTIME {}", &[&(up.to_uppercase())]), x, top + h1 + h2 + 2.0 * sp, room, h3, cd.dim, cd.semi, false, 0);
}

pub fn greeting(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Link established");
    let hr = n.hms.0;
    let part = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    let cur = cd.u * 0.06;
    let (gw, gh) = (cd.w - cur - cd.u * 0.03, cd.h * 0.55);
    let tw = text(p, pm, &cd, &format!("{part}, {}", n.user), cd.x, cd.y, gw, gh, cd.ink, cd.bold, true, 0);
    Painter::pill_plain(pm, cd.x + tw.min(gw) + cd.u * 0.02, cd.y + gh * 0.2, cur, gh * 0.6, 0.0, cd.neon);
    let msg = if n.notes > 0 { format!("{} MESSAGES WAITING", n.notes) } else { "NO NEW MESSAGES".to_string() };
    text(p, pm, &cd, &msg, cd.x, cd.y + cd.h - cd.h * 0.22, cd.w, cd.h * 0.22, cd.dim, cd.semi, false, 0);
}

pub fn notifications(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, &crate::i18n::trf("Inbox // {}", &[&(n.feed.len())]));
    if n.feed.is_empty() {
        let px = (cd.u * 0.12).max(10.0 * s);
        let tw = p.width_k("NO MESSAGES", px, cd.bold);
        p.text_k(pm, "NO MESSAGES", cd.x + (cd.w - tw) / 2.0, cd.y + cd.h / 2.0, px, cd.dim, cd.bold);
        return;
    }
    let (rh, gap) = ((cd.u * 0.12).max(14.0 * s), cd.u * 0.03);
    let fit = ((cd.h / (rh + gap)).floor() as usize).max(1);
    let px = rh * 0.75;
    for (i, note) in n.feed.iter().take(fit).enumerate() {
        let y = cd.y + i as f32 * (rh + gap);
        let mut x = p.text_k(pm, ">", cd.x, y + rh / 2.0, px, cd.edge, cd.bold) + cd.u * 0.03;
        if !note.app.is_empty() { x = label(p, pm, &note.app.to_uppercase(), x, y, rh, px, cd.neon, cd.bold, cd.w * 0.4) + cd.u * 0.03; }
        label(p, pm, &note.summary, x, y, rh, px, cd.ink, cd.semi, cd.x + cd.w - x);
    }
}

pub fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Uplink // today");
    let full = match n.o["fullAt"].as_str().and_then(|v| v.parse::<u64>().ok()).or(n.o["fullAt"].as_u64()) { Some(hours) if hours > 0 => hours * 3600, _ => if d.goal > 0 { d.goal } else { 8 * 3600 } }.max(1);
    let th = cd.h * 0.36;
    text(p, pm, &cd, &format!("{}:{:02}", d.total / 3600, d.total % 3600 / 60), cd.x, cd.y, cd.w, th, if d.total > full { cd.hot } else { cd.ink }, cd.bold, true, 0);
    bar(pm, &cd, cd.x, cd.y + th + cd.u * 0.03, cd.w, (cd.u * 0.05).max(4.0 * s), d.total as f32 / full as f32, 20);
    let (rh, sp) = ((cd.u * 0.1).max(12.0 * s), cd.u * 0.015);
    let top: Vec<&(String, String, u64)> = d.top.iter().take(3).collect();
    let mut y = cd.y + cd.h - top.len() as f32 * rh - top.len().saturating_sub(1) as f32 * sp;
    for (name, _, secs) in top.iter().map(|t| (&t.0, &t.1, t.2)) {
        label(p, pm, &name.to_uppercase(), cd.x, y, rh, rh * 0.75, cd.dim, cd.semi, cd.w * 0.6);
        let t = crate::faces::fmt_short(secs);
        let tw = p.width_k(&t, rh * 0.75, cd.bold);
        p.text_k(pm, &t, cd.x + cd.w - tw, y + rh / 2.0, rh * 0.75, cd.ink, cd.bold);
        y += rh + sp;
    }
}

/// the fingerprint reader's finger on a HUD panel: the print in the edge colour, a scan line over
/// it while it waits
pub fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
    let granted = n.fp.st == 3;
    let cd = card(p, pm, w, h, s, n, if granted { "Granted" } else if wrong { "Denied" } else { "Biometric" });
    let there = n.fp.there || n.fp.st != 0 || n.editing;
    let dx = shake * w.min(h) * 0.09;
    let side = cd.w.min(cd.h * 0.74);
    let (px, py) = (cd.x + (cd.w - side) / 2.0 + dx, cd.y + ((cd.h - side - cd.u * 0.2) / 2.0).max(0.0));
    let (cx, cy) = (px + side / 2.0, py + side / 2.0);
    let okc = ok.clamp(0.0, 1.0);
    let print_a = (if there { 1.0 } else { 0.35 }) * (1.0 - ok * 1.6).max(0.0);
    if print_a > 0.01 { crate::wfaces::icon(p, pm, "fingerprint", cx, cy, side * 0.74 * (1.0 - 0.4 * okc), alpha(if wrong { cd.hot } else { cd.edge }, print_a), false); }
    let tick_a = (ok * 1.6 - 0.3).clamp(0.0, 1.0);
    if tick_a > 0.01 { crate::wfaces::icon(p, pm, "check", cx, cy, side * 0.8 * (0.3 + 0.7 * ok), c(255, 255, 255, (tick_a * 255.0) as u8), false); }
    if n.fp.st == 1 {
        let lh_ = (cd.line * 2.0).max(2.0);
        let y = py + breath * (side - lh_);
        let tail = side * 0.14;
        let steps = 8;
        for i in 0..steps {
            let ty = y - tail + tail * i as f32 / steps as f32;
            if ty >= py { Painter::pill_plain(pm, px, ty, side, tail / steps as f32 + 0.5, 0.0, alpha(cd.neon, 0.25 * (i + 1) as f32 / steps as f32)); }
        }
        Painter::pill_plain(pm, px, y, side, lh_, 0.0, cd.neon);
    }
    let words = if granted { "ACCESS GRANTED" } else if wrong { "ACCESS DENIED" } else if there { "SCAN FINGER" } else { "NO READER" };
    let tpx = (cd.u * 0.085).max(8.0);
    let tw = p.width_k(words, tpx, cd.bold) + 1.5 * s * (words.len() - 1) as f32;
    let mut x = cd.x + (cd.w - tw) / 2.0 + dx;
    let ty = py + side + cd.u * 0.03 + lh(p, tpx, cd.bold) / 2.0;
    let col = if granted { c(255, 255, 255, 255) } else if wrong { cd.hot } else { cd.dim };
    for ch in words.chars() { let mut b = [0u8; 4]; x = p.text_k(pm, ch.encode_utf8(&mut b), x, ty, tpx, col, cd.bold) + 1.5 * s; }
}
