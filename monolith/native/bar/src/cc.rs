//! The control center (hub/QuickPage.qml + hub/cc/Controls.qml, with your look): the header,
//! you and the time you've been up, the tabs, nine tiles (Wi-Fi, Bluetooth, Do not disturb,
//! Night light, Stay awake, Airplane mode, Power mode, Keyboard, Record), the levels (volume,
//! microphone, brightness: wavy), the media card and the power row. Sizes as the shell's.

use tiny_skia::{Color, LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::Painter;
use crate::glyphs::icon;

pub const PAGE_W: f32 = 1040.0;
pub const PAD: f32 = 11.0;
pub const W: u32 = (PAGE_W + 2.0 * PAD) as u32 + 1;
const NAV_Y: f32 = 66.0;
const BODY_Y: f32 = NAV_Y + 52.0 + 10.0;
const TILE_H: f32 = 104.0;
const LEVELS_H: f32 = 3.0 * 36.0 + 2.0 * 8.0 + 28.0;
pub const H: u32 = (BODY_Y + 3.0 * TILE_H + 2.0 * 8.0 + 10.0 + LEVELS_H + 10.0) as u32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Tile(usize), Level(usize), LevelIcon(usize), Tab(usize), Prev, Play, Next, Expand, Power(usize), Avatar }

pub struct View<'a> {
    pub data: &'a crate::hub::Data,
    pub dnd: bool,
    pub hover: Option<Hit>,
    /// a level being dragged: which, to what
    pub drag: Option<(usize, f32)>,
    pub brightness: f32,
    pub avatar: Option<&'a tiny_skia::Pixmap>,
    pub user: &'a str,
    pub date: &'a str,
    pub uptime: &'a str,
    pub layout: &'a str,
}

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn clear(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.blend_mode = tiny_skia::BlendMode::Clear;
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}
/// a box with the style's 1 px edge
pub fn edged(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, body: Color, edge: Color) {
    Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, edge);
    clear(pm, (x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, (r - 1.0) * s);
    Painter::pill(pm, (x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, (r - 1.0) * s, body);
}
fn centered(p: &mut Painter, pm: &mut PixmapMut, t: &str, cx: f32, mid: f32, px: f32, col: Color, k: u8, s: f32) {
    let w = p.width_k(t, px * s, k);
    p.text_k(pm, t, cx * s - w / 2.0, mid * s, px * s, col, k);
}
pub fn glyph(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, mid: f32, px: f32, col: Color, s: f32) { glyph_f(p, pm, name, cx, mid, px, col, s, false) }
/// an icon, filled (the shell's `filled: true`) or not
#[allow(clippy::too_many_arguments)]
pub fn glyph_f(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, mid: f32, px: f32, col: Color, s: f32, filled: bool) {
    let g = icon(name).to_string();
    let k = if filled { 6 } else { 1 };
    let w = p.width_k(&g, px * s, k);
    p.text_k(pm, &g, cx * s - w / 2.0, mid * s, px * s, col, k);
}

/// a wavy level (WavyBar + its handle): `to` 0..1 along `len`
#[allow(clippy::too_many_arguments)]
pub fn wavy(pm: &mut PixmapMut, x: f32, mid: f32, len: f32, to: f32, s: f32, col: Color, track: Color) {
    let (thick, gap, amp, wl) = (4.0, 7.0, 3.2f32, 32.0f32);
    let hi = to.clamp(0.0, 1.0) * len;
    let (wa, wb, rb) = (0.0f32, (hi - gap).max(0.0), hi + gap);
    let stroke = |pm: &mut PixmapMut, pb: PathBuilder, col: Color| {
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.stroke_path(&path, &paint, &Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    };
    if len - rb > 1.0 {
        let mut pb = PathBuilder::new();
        pb.move_to((x + rb.min(len)) * s, mid * s);
        pb.line_to((x + len) * s, mid * s);
        stroke(pm, pb, track);
    }
    if wb - wa >= 1.0 {
        let edge = 10.0f32.min((wb - wa) / 2.0);
        let k2 = std::f32::consts::TAU / wl;
        let mut pb = PathBuilder::new();
        let mut xx = wa;
        let mut first = true;
        loop {
            let px = xx.min(wb);
            let k = 1.0f32.min((px - wa) / edge).min((wb - px) / edge);
            let y = mid + amp * k * (px * k2).sin();
            if first { pb.move_to((x + px) * s, y * s); first = false; } else { pb.line_to((x + px) * s, y * s); }
            if px >= wb { break; }
            xx += 2.0;
        }
        stroke(pm, pb, col);
    }
    Painter::pill(pm, (x + hi - 3.0) * s, (mid - 12.0) * s, 6.0 * s, 24.0 * s, 3.0 * s, col);
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let d = v.data;
    let mut hits = Vec::new();
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_box = p.colors.m("primary_container", (100, 100, 100), 1.0);
    let on_text = p.colors.m("on_primary_container", (0, 0, 0), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let edge = alpha(accent, 0.5);
    let dy = (1.0 - progress) * 14.0;
    // the panel
    edged(pm, 0.0, dy, wf, hf - dy, 16.0, s, p.colors.card(), edge);
    let y0 = dy;
    // the header: the page's icon on the accent, its name
    Painter::pill(pm, 19.0 * s, (y0 + 19.0) * s, 32.0 * s, 32.0 * s, 8.0 * s, accent);
    glyph_f(p, pm, "page_info", 35.0, y0 + 35.0, 20.0, on_accent, s, true);
    p.text_k(pm, "Control center", 57.0 * s, (y0 + 35.0) * s, 18.0 * s, text, 0);
    // you: your picture, a hello, the date and how long it's been up
    let ny = y0 + NAV_Y;
    let (ax, ay) = (PAD + 4.0, ny + 4.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, PathBuilder::from_circle((ax + 22.0) * s, (ay + 22.0) * s, 22.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = 44.0 * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => { Painter::pill(pm, ax * s, ay * s, 44.0 * s, 44.0 * s, 22.0 * s, control); glyph(p, pm, "person", ax + 22.0, ay + 22.0, 24.0, text, s); }
    }
    hits.push((ax, ay, 44.0, 44.0, Hit::Avatar));
    let hr = crate::stats::clock_parts().0 .0;
    let hello = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    p.text_k(pm, &format!("{hello}, {}", v.user), (ax + 44.0 + 12.0) * s, (ny + 17.5) * s, 16.0 * s, text, 5);
    let line2 = if v.uptime.is_empty() { v.date.to_string() } else { format!("{}  ·  up {}", v.date, v.uptime) };
    p.text_k(pm, &line2, (ax + 44.0 + 12.0) * s, (ny + 37.0) * s, 12.0 * s, sub, 0);
    // the tabs
    let (tx, ty, tw, th) = (PAD + PAGE_W - 580.0, ny + 4.0, 580.0, 44.0);
    Painter::pill(pm, tx * s, ty * s, tw * s, th * s, 10.0 * s, container);
    let seg = (tw - 8.0) / 4.0;
    Painter::pill(pm, (tx + 4.0) * s, (ty + 4.0) * s, seg * s, (th - 8.0) * s, 10.0 * s, selected);
    for (i, (ic, label)) in [("toggle_on", "Controls"), ("dashboard", "Overview"), ("monitoring", "Monitor"), ("sports_esports", "Gaming")].iter().enumerate() {
        let on = i == 0;
        let k = if on { 5 } else { 0 };
        let lw = p.width_k(label, 13.0 * s, k) / s;
        let total = 18.0 + 6.0 + lw;
        let cx = tx + 4.0 + seg * i as f32 + (seg - total) / 2.0;
        let mid = ty + th / 2.0;
        glyph_f(p, pm, ic, cx + 9.0, mid, 18.0, text, s, on);
        p.text_k(pm, label, (cx + 24.0) * s, mid * s, 13.0 * s, text, k);
        hits.push((tx + 4.0 + seg * i as f32, ty + 4.0, seg, th - 8.0, Hit::Tab(i)));
    }
    // the tiles
    let by = y0 + BODY_Y;
    let left_w = (PAGE_W - 10.0) * 620.0 / 1000.0;
    let right_x = PAD + left_w + 10.0;
    let right_w = PAGE_W - left_w - 10.0;
    let tile_w = (left_w - 16.0) / 3.0;
    let wifi = d.wifi.unwrap_or(false);
    let bt = d.bluetooth.unwrap_or(false);
    let prof = d.profile.clone();
    let prof_name = if prof.is_empty() { "—".to_string() } else { let mut c = prof.replace('-', " "); if let Some(f) = c.get_mut(0..1) { f.make_ascii_uppercase(); } c };
    let tiles: [(&str, &str, String, bool); 9] = [
        ("wifi", "Wi-Fi", String::new(), wifi),
        ("bluetooth", "Bluetooth", if d.bluetooth.is_none() { "No adapter".into() } else { String::new() }, bt),
        ("do_not_disturb_on", "Do not disturb", String::new(), v.dnd),
        ("nightlight", "Night light", "Off".into(), false),
        ("coffee", "Stay awake", String::new(), false),
        ("airplanemode_active", "Airplane mode", String::new(), !wifi && !bt),
        (if prof == "performance" { "bolt" } else if prof == "power-saver" { "energy_savings_leaf" } else { "balance" }, "Power mode", prof_name, prof == "performance"),
        ("keyboard", "Keyboard", if !v.layout.is_empty() { v.layout.to_string() } else if d.layout.is_empty() { "—".into() } else { d.layout.clone() }, false),
        ("screen_record", "Record", "A region".into(), false),
    ];
    for (i, (ic, title, status, on)) in tiles.iter().enumerate() {
        let (c, r) = (i % 3, i / 3);
        let (x, y) = (PAD + c as f32 * (tile_w + 8.0), by + r as f32 * (TILE_H + 8.0));
        Painter::pill(pm, x * s, y * s, tile_w * s, TILE_H * s, 18.0 * s, if *on { on_box } else { high });
        let hov = v.hover == Some(Hit::Tile(i));
        let bs = if hov { 43.2 } else { 40.0 };
        let (bx, byy) = (x + 14.0 + (40.0 - bs) / 2.0, y + 14.0 + (40.0 - bs) / 2.0);
        Painter::pill(pm, bx * s, byy * s, bs * s, bs * s, (if *on { 13.0 } else { 20.0 }) * bs / 40.0 * s, if *on { accent } else { control });
        glyph_f(p, pm, ic, x + 34.0, y + 34.0, 21.0, if *on { on_accent } else { text }, s, *on);
        let dw = if *on { 22.0 } else { 8.0 };
        Painter::pill(pm, (x + tile_w - 16.0 - dw) * s, (y + 18.0) * s, dw * s, 8.0 * s, 4.0 * s, if *on { accent } else { faint });
        p.text_k(pm, title, (x + 16.0) * s, (y + 67.5) * s, 13.0 * s, if *on { on_text } else { text }, 5);
        let st = if status.is_empty() { if *on { "On" } else { "Off" } } else { status.as_str() };
        p.text_k(pm, st, (x + 16.0) * s, (y + 84.0) * s, 11.0 * s, if *on { alpha(on_text, 0.8) } else { sub }, 0);
        hits.push((x, y, tile_w, TILE_H, Hit::Tile(i)));
    }
    // the levels
    let ly = by + 3.0 * TILE_H + 2.0 * 8.0 + 10.0;
    edged(pm, PAD, ly, left_w, LEVELS_H, 18.0, s, container, edge);
    let vol = match v.drag { Some((0, x)) => x, _ => d.volume.min(1.0) };
    let mic = match v.drag { Some((1, x)) => x, _ => d.mic.min(1.0) };
    let bri = match v.drag { Some((2, x)) => x, _ => v.brightness };
    let levels = [("Volume", if d.muted { "volume_off" } else { "volume_up" }, vol, d.muted),
                  ("Microphone", if d.mic_muted { "mic_off" } else { "mic" }, mic, d.mic_muted),
                  ("Brightness", "light_mode", bri, false)];
    for (i, (name, ic, val, muted)) in levels.iter().enumerate() {
        let (rx, ry) = (PAD + 16.0, ly + 14.0 + i as f32 * 44.0);
        let mid = ry + 18.0;
        p.text_k(pm, name, rx * s, mid * s, 12.0 * s, sub, 0);
        let sx = rx + 84.0 + 12.0;
        let sw = left_w - 32.0 - 84.0 - 12.0;
        glyph_f(p, pm, ic, sx + 18.0, mid, 20.0, text, s, true);
        let pct = format!("{}%", (val * 100.0).round());
        let pw = (p.width_k(&pct, 11.0 * s, 0) / s).max(40.0);
        let line_w = (sw - 36.0 - pw - 26.0).max(10.0);
        wavy(pm, sx + 36.0, mid, line_w, *val, s, if *muted { faint } else { accent }, control);
        let tw = p.width_k(&pct, 11.0 * s, 0) / s;
        p.text_k(pm, &pct, (sx + sw - 14.0 - tw) * s, mid * s, 11.0 * s, sub, 0);
        hits.push((sx, mid - 18.0, 36.0, 36.0, Hit::LevelIcon(i)));
        hits.push((sx + 36.0, mid - 18.0, line_w, 36.0, Hit::Level(i)));
    }
    // the media card
    let mh = 3.0 * TILE_H + 2.0 * 8.0 + 10.0 + LEVELS_H - 64.0 - 10.0;
    edged(pm, right_x, by, right_w, mh, 18.0, s, container, edge);
    let cw = (right_w - 36.0).min(mh - 190.0).max(80.0);
    let cx = right_x + (right_w - cw) / 2.0;
    Painter::pill(pm, cx * s, (by + 18.0) * s, cw * s, cw * s, 16.0 * s, control);
    let playing = d.media.as_ref();
    glyph(p, pm, if playing.is_some() { "music_note" } else { "music_off" }, cx + cw / 2.0, by + 18.0 + cw / 2.0, 48.0, faint, s);
    let title = playing.map(|m| if m.1.is_empty() { "Unknown".to_string() } else { m.1.clone() }).unwrap_or_else(|| "Nothing playing".into());
    let artist = playing.map(|m| m.2.clone()).unwrap_or_else(|| "Play something and it shows up here".into());
    let mid_x = right_x + right_w / 2.0;
    let bot = by + mh - 16.0;
    let btn_y = bot - 44.0;
    centered(p, pm, &title, mid_x, btn_y - 4.0 - 6.0 - 4.0 - 8.0 - 4.0 - 8.5 - 25.0, 17.0, text, 5, s);
    centered(p, pm, &artist, mid_x, btn_y - 4.0 - 6.0 - 4.0 - 8.0 - 4.0 - 8.5, 13.0, sub, 0, s);
    let has = playing.is_some();
    let total = 44.0 + 72.0 + 44.0 + 44.0 + 3.0 * 8.0;
    let mut bx = mid_x - total / 2.0;
    for (ic, bw, hit, lead, enabled) in [("skip_previous", 44.0, Hit::Prev, false, has), (if playing.is_some_and(|m| m.0) { "pause" } else { "play_arrow" }, 72.0, Hit::Play, true, has),
                                          ("skip_next", 44.0, Hit::Next, false, has), ("open_in_full", 44.0, Hit::Expand, false, true)] {
        let a = if enabled { 1.0 } else { 0.4 };
        let hov = v.hover == Some(hit) && enabled;
        let body = if lead { accent } else if hov { control } else { high };
        Painter::pill(pm, bx * s, btn_y * s, bw * s, 44.0 * s, 10.0 * s, alpha(body, a));
        glyph_f(p, pm, ic, bx + bw / 2.0, btn_y + 22.0, if lead { 24.0 } else { 20.0 }, alpha(if lead { on_accent } else { text }, a), s, lead);
        if enabled { hits.push((bx, btn_y, bw, 44.0, hit)); }
        bx += bw + 8.0;
    }
    // the power row (sleep, log out, restart and off are held to do in the shell; here a click)
    let py = by + mh + 10.0;
    let pw = (right_w - 4.0 * 8.0) / 5.0;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    for (i, (ic, label)) in [("lock", "Lock"), ("bedtime", "Sleep"), ("logout", "Log out"), ("restart_alt", "Restart"), ("power_settings_new", "Off")].iter().enumerate() {
        let x = right_x + i as f32 * (pw + 8.0);
        let hov = v.hover == Some(Hit::Power(i));
        let body = if i == 4 { alpha(danger, if hov { 0.3 } else { 0.18 }) } else if hov { control } else { high };
        Painter::pill(pm, x * s, py * s, pw * s, 64.0 * s, 14.0 * s, body);
        glyph(p, pm, ic, x + pw / 2.0, py + 26.0, 20.0, text, s);
        centered(p, pm, label, x + pw / 2.0, py + 46.0, 11.0, sub, 0, s);
        hits.push((x, py, pw, 64.0, Hit::Power(i)));
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// how long the computer has been up ("5 h 18 min")
pub fn uptime() -> String {
    std::fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok()).map(|t| crate::faces::fmt(t as u64)).unwrap_or_default()
}

/// a level as the shell's Slider draws it with wavy lines: its icon in the first `h`, the wave,
/// the percentage at the right; returns the wave's box (logical: x, y, w, h) for dragging
#[allow(clippy::too_many_arguments)]
pub fn slider(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, ic: &str, value: f32, muted: bool) -> (f32, f32, f32, f32) {
    let mid = y + h / 2.0;
    let accent = p.colors.accent;
    let faint = alpha(p.colors.text, 0.45);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    glyph_f(p, pm, ic, x + h / 2.0, mid, 20.0, p.colors.text, s, true);
    let pct = format!("{}%", (value * 100.0).round());
    let tw = p.width_k(&pct, 11.0 * s, 0) / s;
    let line_w = (w - h - tw.max(40.0) - 26.0).max(10.0);
    wavy(pm, x + h, mid, line_w, value.clamp(0.0, 1.0), s, if muted { faint } else { accent }, control);
    p.text_k(pm, &pct, (x + w - 14.0 - tw) * s, mid * s, 11.0 * s, sub, 0);
    (x + h, y, line_w, h)
}
