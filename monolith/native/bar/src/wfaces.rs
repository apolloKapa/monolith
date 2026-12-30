//! More of the widgets' looks (the Quickshell shell's wall/faces): the text and hand clocks, the
//! date, the system and battery looks, the weather, the calendar, notes, text, a picture and the
//! notifications. Each draws into the widget's own picture (`w` x `h` px, `s` px to the logical px).

use crate::i18n::Caps as _;
use crate::draw::{c, Painter};
use crate::faces::{alpha, circle, fill, lighter_col, opt_col, opt_num, opt_on, opt_str, plate, rgb, stroke, Now};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS3: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS3: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// the weekday and the month by name in the language picked, whole and short (dates were put
/// together from the English names, and the short ones cut from those: #56)
pub fn day(i: usize) -> &'static str { crate::i18n::tr(DAYS[i % 7]) }
pub fn month(i: usize) -> &'static str { crate::i18n::tr(MONTHS[i % 12]) }
pub fn day3(i: usize) -> &'static str { crate::i18n::tr(DAYS3[i % 7]) }
pub fn month3(i: usize) -> &'static str { crate::i18n::tr(MONTHS3[i % 12]) }

/// today: the weekday (0 Sunday), the day of the month, the month (0 January), the year
pub struct Day { pub wday: usize, pub mday: u32, pub mon: usize, pub year: i32 }
pub fn today() -> Day {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        Day { wday: tm.tm_wday.clamp(0, 6) as usize, mday: tm.tm_mday.max(1) as u32, mon: tm.tm_mon.clamp(0, 11) as usize, year: tm.tm_year + 1900 }
    }
}
pub(crate) fn month_days(year: i32, mon: usize) -> u32 {
    match mon { 1 => if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 { 29 } else { 28 }, 3 | 5 | 8 | 10 => 30, _ => 31 }
}

pub(crate) fn sub(p: &Painter) -> Color { rgb(p, "on_surface_variant", (160, 160, 160), 1.0) }
fn danger(p: &Painter) -> Color { rgb(p, "error", (255, 120, 110), 1.0) }
/// a corner as the style has it (Theme.rnd)
fn rnd(r: f32) -> f32 { if crate::draw::look().square { 0.0 } else { r } }
pub(crate) fn lh(p: &Painter, px: f32, k: u8) -> f32 { let (a, d) = p.metrics(px, k); a - d }

/// the font a look writes with: the widget's own Font setting, else the shell's (`d`: its weight)
pub(crate) fn font(p: &mut Painter, n: &Now, d: u8) -> u8 { let f = opt_str(n.o, "font", ""); if f.is_empty() { d } else { p.font_k(f, d) } }

pub(crate) fn icon(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, cy: f32, px: f32, col: Color, filled: bool) {
    let g = crate::glyphs::icon(name).to_string();
    let k = if filled { 6 } else { 1 };
    let w = p.width_k(&g, px, k);
    p.text_k(pm, &g, cx - w / 2.0, cy, px, col, k);
}

/// `t` no wider than `room` (… at its end when it's cut)
pub(crate) fn elide(p: &mut Painter, t: &str, px: f32, k: u8, room: f32) -> String {
    if p.width_k(t, px, k) <= room { return t.to_string(); }
    let mut out: String = t.to_string();
    while !out.is_empty() && p.width_k(&format!("{out}…"), px, k) > room { out.pop(); }
    format!("{}…", out.trim_end())
}

// ── drawn straight on the wallpaper: a soft shadow under it ──

fn blur_alpha(a: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 { return; }
    let mut t = vec![0f32; a.len()];
    let n = (2 * r + 1) as f32;
    for _ in 0..3 {
        for y in 0..h {
            let row = &a[y * w..(y + 1) * w];
            let mut acc: f32 = row.iter().take(r).sum();
            for x in 0..w { if x + r < w { acc += row[x + r]; } if x > r { acc -= row[x - r - 1]; } t[y * w + x] = acc / n; }
        }
        for x in 0..w {
            let mut acc: f32 = (0..r.min(h)).map(|y| t[y * w + x]).sum();
            for y in 0..h { if y + r < h { acc += t[(y + r) * w + x]; } if y > r { acc -= t[(y - r - 1) * w + x]; } a[y * w + x] = acc / n; }
        }
    }
}

/// what `draw` paints, over its own soft dark shadow `dy` lower (a look with no card: it has to
/// read on any wallpaper)
pub(crate) fn shadowed(pm: &mut PixmapMut, dy: f32, blur: f32, strength: f32, draw: impl FnOnce(&mut PixmapMut)) {
    let (w, h) = (pm.width(), pm.height());
    let Some(mut layer) = Pixmap::new(w, h) else { return draw(pm) };
    draw(&mut layer.as_mut());
    let (wu, hu) = (w as usize, h as usize);
    let mut a: Vec<f32> = layer.data().chunks_exact(4).map(|px| px[3] as f32 / 255.0).collect();
    blur_alpha(&mut a, wu, hu, (blur / 2.0).round().max(1.0) as usize);
    let off = dy.round() as i32;
    let data = pm.data_mut();
    for y in 0..hu {
        let sy = y as i32 - off;
        if sy < 0 || sy >= hu as i32 { continue; }
        for x in 0..wu {
            let v = a[sy as usize * wu + x] * strength;
            if v <= 0.002 { continue; }
            let i = (y * wu + x) * 4;
            for k in 0..3 { data[i + k] = (data[i + k] as f32 * (1.0 - v)) as u8; }
            data[i + 3] = (data[i + 3] as f32 * (1.0 - v) + 255.0 * v).min(255.0) as u8;
        }
    }
    crate::draw::blit_over(pm, &layer, 0, 0, None);
}

/// text on the wallpaper (Inked): over its soft shadow. Colouring "digits": each digit its own
/// colour (`first`: which digit of the clock `s` starts at); "gradient": white, tinted after
#[allow(clippy::too_many_arguments)]
pub(crate) fn inked(p: &mut Painter, pm: &mut PixmapMut, n: &Now, s: &str, x: f32, base: f32, px: f32, k: u8, col: Color, first: usize, dy: f32, strength: f32) -> f32 {
    let mode = opt_str(n.o, "colorMode", "solid");
    if strength > 0.0 { p.text_shadow(pm, s, x, base, px, Color::TRANSPARENT, k, strength, dy, (px * 0.18).clamp(3.0, 40.0)); }
    let (mut cx, mut i) = (x, first);
    for (at, ch) in s.chars().enumerate() {
        let cc = if mode == "gradient" { Color::WHITE } else if mode == "digits" && ch.is_ascii_digit() { i += 1; opt_col(p, n.o, &format!("digit{i}"), col) } else { col };
        let mut b = [0u8; 4];
        let now = &*ch.encode_utf8(&mut b);
        // (a clock's digit changing: the old one fades out rising, the new one fades in; `first`
        // tells this part of the clock from its others)
        match crate::digitfade::step(first as u32, at, ch) {
            None => { cx = p.text_at(pm, now, cx, base, px, cc, k); }
            Some((was, u)) => {
                let (oa, lift, na, drop) = crate::digitfade::fade(u);
                let mut b2 = [0u8; 4];
                // (only as far as there's room for in the picture)
                let (up, down) = (base - px * 0.76, pm.height() as f32 - base - px * 0.03);
                if oa > 0.0 { p.text_at(pm, was.encode_utf8(&mut b2), cx, base - crate::digitfade::way(lift, px, up), px, alpha(cc, oa), k); }
                let end = cx + p.width_k(now, px, k);
                if na > 0.0 { p.text_at(pm, now, cx, base + crate::digitfade::way(drop, px, down), px, alpha(cc, na), k); }
                cx = end;
            }
        }
    }
    cx
}

/// Colouring "gradient": what's drawn so far (white ink) takes the gradient's colours, its shadow
/// stays dark
pub(crate) fn tint(p: &Painter, pm: &mut PixmapMut, n: &Now) {
    if opt_str(n.o, "colorMode", "solid") != "gradient" { return; }
    let (from, to) = (opt_col(p, n.o, "gradFrom", p.colors.accent), opt_col(p, n.o, "gradTo", p.colors.text));
    let (vx, vy): (f32, f32) = match opt_str(n.o, "gradDir", "down") { "up" => (0.0, -1.0), "right" => (1.0, 0.0), "left" => (-1.0, 0.0), "downRight" => (1.0, 1.0), "upRight" => (1.0, -1.0), "downLeft" => (-1.0, 1.0), "upLeft" => (-1.0, -1.0), _ => (0.0, 1.0) };
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let norm = vx.abs() + vy.abs();
    let data = pm.data_mut();
    for y in 0..h { for x in 0..w {
        let i = (y * w + x) * 4;
        if data[i + 3] == 0 { continue; }
        let t = (((x as f32 / w as f32 - 0.5) * vx + (y as f32 / h as f32 - 0.5) * vy) / norm + 0.5).clamp(0.0, 1.0);
        let g = [from.red() + (to.red() - from.red()) * t, from.green() + (to.green() - from.green()) * t, from.blue() + (to.blue() - from.blue()) * t];
        for k in 0..3 { data[i + k] = (data[i + k] as f32 * g[k]) as u8; }
    } }
}

/// the biggest size `t` fits a `bw` x `bh` box at (Text.Fit: its line no taller, the text no wider)
pub(crate) fn fit_px(p: &mut Painter, t: &str, k: u8, bw: f32, bh: f32) -> f32 {
    let px = bh / (lh(p, 100.0, k) / 100.0).max(0.5);
    let tw = p.width_k(t, px, k);
    (if tw > bw && tw > 0.0 { px * bw / tw } else { px }).max(4.0)
}

/// one line filling the widget less an edge (FillText), centred
#[allow(clippy::too_many_arguments)]
/// as fill_text, the text in parts of their own colours. Each part's `first`: how many digits
/// come before it (Colouring "Each digit" counts on from it), and its own place for the digits'
/// fades (a part with no digits: one of its own, past the others)
#[allow(clippy::too_many_arguments)]
fn fill_parts(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, n: &Now, parts: &[(String, Color, usize)], k: u8, edge: f32, dy: f32, strength: f32) {
    let t: String = parts.iter().map(|x| x.0.as_str()).collect();
    let m = w.min(h) * edge;
    let px = fit_px(p, &t, k, w - 2.0 * m, h - 2.0 * m);
    let (a, d) = p.metrics(px, k);
    let tw = p.width_k(&t, px, k);
    let mut x = (w - tw) / 2.0;
    for (s, col, first) in parts { x = inked(p, pm, n, s, x, h / 2.0 + (a + d) / 2.0, px, k, *col, *first, dy, strength); }
    tint(p, pm, n);
}
fn fill_text(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, n: &Now, t: &str, k: u8, edge: f32, col: Color, dy: f32, strength: f32) {
    let m = w.min(h) * edge;
    let (bw, bh) = (w - 2.0 * m, h - 2.0 * m);
    let px = fit_px(p, t, k, bw, bh);
    let (a, d) = p.metrics(px, k);
    let tw = p.width_k(t, px, k);
    inked(p, pm, n, t, (w - tw) / 2.0, h / 2.0 + (a + d) / 2.0, px, k, col, 0, dy, strength);
    tint(p, pm, n);
}

// ── the clocks ──

pub fn clock_digital(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let k = font(p, n, 3);
    let (main, accent, _) = crate::faces::inks(p, n);
    let ink = if opt_str(n.o, "mainColor", "").is_empty() { crate::draw::lerp(p.colors.text, accent, 0.14) } else { main };
    // (an Accent colour picked: the minutes in it, as the Stacked clock has them)
    let mins = if opt_str(n.o, "accentColor", "").is_empty() { ink } else { accent };
    fill_parts(p, pm, w, h, n, &[(format!("{:02}", n.hms.0), ink, 0), (format!("{:02}", n.hms.1), mins, 2)], k, 0.06, 3.0 * s, 0.5);
}

pub fn clock_minimal(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let k = font(p, n, 3);
    let (main, accent, _) = crate::faces::inks(p, n);
    // (an Accent colour picked: the colon in it)
    let colon = if opt_str(n.o, "accentColor", "").is_empty() { main } else { accent };
    fill_parts(p, pm, w, h, n, &[(format!("{:02}", n.hms.0), main, 0), (":".into(), colon, 100), (format!("{:02}", n.hms.1), main, 2)], k, 0.05, 1.5 * s, 0.55);
}

pub fn clock_stacked(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let k = font(p, n, 3);
    let (main, accent, _) = crate::faces::inks(p, n);
    for (i, (t, px0, col)) in [(format!("{:02}", n.hms.0), h * 0.5, main), (format!("{:02}", n.hms.1), h * 0.55, accent)].into_iter().enumerate() {
        let tw0 = p.width_k(&t, px0, k);
        let px = if tw0 > w * 0.98 { px0 * w * 0.98 / tw0 } else { px0 };
        let (a, d) = p.metrics(px, k);
        let tw = p.width_k(&t, px, k);
        inked(p, pm, n, &t, (w - tw) / 2.0, h * (0.25 + 0.5 * i as f32) + (a + d) / 2.0, px, k, col, i * 2, 2.0 * s, 0.55);
    }
    tint(p, pm, n);
}

/// the lock screen's clock: the hours in the accent, the minutes, the date under them; stacked
/// when the widget is tall
pub fn clock_lockscreen(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, _s: f32, n: &Now) {
    let k = font(p, n, 3);
    let km = font(p, n, 0);
    let (main, accent, subc) = crate::faces::inks(p, n);
    // (the minutes in the Main colour: they stayed the theme's text whatever it was)
    let text = main;
    let tall = w < h * 1.25;
    let dpx = if tall { 150.0 } else { 120.0 };
    let (hh, mm) = (format!("{:02}", n.hms.0), format!("{:02}", n.hms.1));
    let d = today();
    let date = format!("{}, {} {}", day(d.wday), d.mday, month(d.mon)).caps();
    // (laid out at its design size, then scaled to the widget)
    let date_w = |p: &mut Painter, px: f32, sp: f32| p.width_k(&date, px, km) + sp * date.chars().count().saturating_sub(1) as f32;
    let (lhd, lh16) = (lh(p, dpx, k), lh(p, 16.0, km));
    let (whh, wmm, wcol) = (p.width_k(&hh, dpx, k), p.width_k(&mm, dpx, k), p.width_k(":", 80.0, k));
    let (bw, bh) = if tall { (whh.max(wmm).max(date_w(p, 16.0, 1.4)), lhd - 28.0 + 8.0 + lhd + 8.0 + lh16) } else { ((whh + 4.0 + wcol + 4.0 + wmm).max(date_w(p, 16.0, 1.4)), lhd + 8.0 + lh16) };
    let z = (w / bw.max(1.0)).min(h / bh.max(1.0));
    let (x0, y0) = ((w - bw * z) / 2.0, (h - bh * z) / 2.0);
    let px = dpx * z;
    let (a, de) = p.metrics(px, k);
    let (dy, st) = (3.0 * z, 0.4);
    let date_top;
    if tall {
        let (w1, w2) = (p.width_k(&hh, px, k), p.width_k(&mm, px, k));
        inked(p, pm, n, &hh, x0 + (bw * z - w1) / 2.0, y0 + a, px, k, accent, 0, dy, st);
        let top2 = y0 + (lhd - 28.0 + 8.0) * z;
        inked(p, pm, n, &mm, x0 + (bw * z - w2) / 2.0, top2 + a, px, k, text, 2, dy, st);
        date_top = top2 + (lhd + 8.0) * z;
    } else {
        let row = (whh + 4.0 + wcol + 4.0 + wmm) * z;
        let mut x = x0 + (bw * z - row) / 2.0;
        x = inked(p, pm, n, &hh, x, y0 + a, px, k, accent, 0, dy, st) + 4.0 * z;
        let cpx = 80.0 * z;
        let (ca, cd) = p.metrics(cpx, k);
        x = inked(p, pm, n, ":", x, y0 + (a - de) / 2.0 + (ca + cd) / 2.0, cpx, k, subc, 9, dy, st) + 4.0 * z;
        inked(p, pm, n, &mm, x, y0 + a, px, k, text, 2, dy, st);
        date_top = y0 + (lhd + 8.0) * z;
    }
    // (the date, its letters spaced out)
    let (px2, sp) = (16.0 * z, 1.4 * z);
    let (a2, _) = p.metrics(px2, km);
    let mut x = x0 + (bw * z - date_w(p, px2, sp)) / 2.0;
    let gcol = if opt_str(n.o, "colorMode", "solid") == "gradient" { Color::WHITE } else { subc };
    p.text_shadow(pm, &date, x, date_top + a2, px2, Color::TRANSPARENT, km, 0.4, dy, (px2 * 0.3).max(2.0));
    for ch in date.chars() { let mut b = [0u8; 4]; x = p.text_at(pm, ch.encode_utf8(&mut b), x, date_top + a2, px2, gcol, km) + sp; }
    tint(p, pm, n);
}

/// a hand: a rounded bar from the middle outwards (`deg` clockwise from 12)
fn hand(pm: &mut PixmapMut, cx: f32, cy: f32, deg: f32, len: f32, thick: f32, back: f32, col: Color) {
    let (dx, dy) = (deg.to_radians().sin(), -deg.to_radians().cos());
    let (a, b) = ((-back + thick / 2.0).min(len / 2.0), (len - thick / 2.0).max(thick / 2.0));
    let mut pb = PathBuilder::new();
    pb.move_to(cx + dx * a, cy + dy * a);
    pb.line_to(cx + dx * b, cy + dy * b);
    if let Some(path) = pb.finish() { stroke(pm, &path, col, thick); }
}

pub fn clock_analog(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let side = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    plate(p, pm, cx - side / 2.0, cy - side / 2.0, side, side, s, n, side / s / 2.0);
    let (main, accent, subc) = crate::faces::inks(p, n);
    let (hh, mm, ss) = (n.hms.0 % 12, n.hms.1, n.hms.2);
    hand(pm, cx, cy, hh as f32 * 30.0 + mm as f32 / 2.0 + ss as f32 / 120.0, side * 0.32, side * 0.045, 0.0, main);
    hand(pm, cx, cy, mm as f32 * 6.0 + ss as f32 / 10.0, side * 0.42, side * 0.03, 0.0, subc);
    if opt_on(n.o, "showSeconds", true) { hand(pm, cx, cy, ss as f32 * 6.0, side * 0.46, side * 0.015, 0.0, accent); }
    circle(pm, cx, cy, side / 40.0, accent);
}

/// Material's clock: the four digits two over two, each in the middle of its cell
pub fn clock_material(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, _s: f32, n: &Now) {
    let own = opt_str(n.o, "font", "");
    let k = p.font_k(if own.is_empty() { "Google Sans Flex" } else { own }, 3);
    let (main, accent, _) = crate::faces::inks(p, n);
    let accent_on = !opt_str(n.o, "accentColor", "").is_empty();
    let mode = opt_str(n.o, "colorMode", "solid");
    // (the digits' own boxes, at a size to measure them by)
    let probe = 100.0;
    let boxes: Vec<(f32, f32, f32, f32)> = (0..10u8).map(|d| p.glyph_k((b'0' + d) as char, probe, k).map_or((0.0, 60.0, 72.0, 0.0), |(m, _)| (m.xmin as f32, m.width as f32, m.height as f32, m.ymin as f32))).collect();
    // (how far the round ones reach under their line: left out, the clock stood that much too low
    // and its shadow was cut off at the widget's foot)
    let under = boxes.iter().map(|b| -b.3).fold(0.0, f32::max);
    let (uw, uh) = (boxes.iter().map(|b| b.1).fold(1.0, f32::max), boxes.iter().map(|b| b.2).fold(1.0, f32::max));
    let px = probe * (w * 0.94 / (2.0 * uw)).min(h * 0.94 / (2.0 * uh));
    let (cw, ch) = (uw * px / probe, uh * px / probe);
    let (x0, y0) = (w / 2.0 - cw, h / 2.0 - ch);
    let digits = format!("{:02}{:02}", n.hms.0, n.hms.1);
    for (i, d) in digits.chars().enumerate() {
        let bx = boxes[d.to_digit(10).unwrap_or(0) as usize];
        let x = x0 + (i % 2) as f32 * cw + (cw - bx.1 * px / probe) / 2.0 - bx.0 * px / probe;
        let base = y0 + (i / 2) as f32 * ch + ch - under * px / probe;
        // (every digit the Main colour, the minutes the Accent colour only once one is picked: the
        // theme's accent on two of them made the Main colour colour half the clock)
        let mine = if accent_on && i >= 2 { accent } else { main };
        let col = if mode == "gradient" { Color::WHITE } else if mode == "digits" { opt_col(p, n.o, &format!("digit{}", i + 1), mine) } else { mine };
        let t = d.to_string();
        // (changing: the old digit fades out rising, the new one in, each over its own shadow)
        let going = crate::digitfade::step(0, i, d);
        let draw = |p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, base: f32, a: f32| {
            for (drop, sa) in [(0.045, 0.14), (0.022, 0.26)] { p.text_at(pm, t, x, base + px * drop, px, c(0, 0, 0, (sa * a * 255.0) as u8), k); }
            p.text_at(pm, t, x, base, px, alpha(col, a), k);
        };
        match going {
            None => draw(p, pm, &t, x, base, 1.0),
            Some((was, u)) => {
                let (oa, lift, na, drop) = crate::digitfade::fade(u);
                let wb = boxes[was.to_digit(10).unwrap_or(0) as usize];
                let wx = x0 + (i % 2) as f32 * cw + (cw - wb.1 * px / probe) / 2.0 - wb.0 * px / probe;
                // (the digits fill the widget: each moves only as far as it stays inside)
                let (up, down) = (base - ch - 1.0, h - base - px * 0.045 - 1.0);
                if oa > 0.0 { draw(p, pm, &was.to_string(), wx, base - crate::digitfade::way(lift, px, up), oa); }
                if na > 0.0 { draw(p, pm, &t, x, base + crate::digitfade::way(drop, px, down), na); }
            }
        }
    }
    tint(p, pm, n);
}

/// Material's clock with hands: a dial with twelve soft lobes, two thick hands, the seconds a dot
/// going round its edge
pub fn clock_material_analog(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, _s: f32, n: &Now) {
    let side = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let dial = rgb(p, "primary_container", (70, 70, 80), 1.0);
    let has = |key: &str| !opt_str(n.o, key, "").is_empty();
    let (main, accent, _) = crate::faces::inks(p, n);
    let hour_ink = if has("mainColor") { main } else { rgb(p, "secondary", (190, 190, 200), 1.0) };
    let minute_ink = if has("accentColor") { accent } else { rgb(p, "primary", (200, 200, 220), 1.0) };
    let second_ink = if has("accentColor") { accent } else { rgb(p, "tertiary", (220, 190, 210), 1.0) };
    let mut pb = PathBuilder::new();
    for i in 0..=240 {
        let deg = i as f32 * 1.5;
        let r = side * 0.46 + side * 0.012 * (12.0 * deg.to_radians()).cos();
        let (x, y) = (cx + r * deg.to_radians().sin(), cy - r * deg.to_radians().cos());
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    pb.close();
    if let Some(path) = pb.finish() { fill(pm, &path, dial); }
    let (hh, mm, ss) = (n.hms.0 % 12, n.hms.1, n.hms.2);
    let (t1, t2) = (side * 0.076, side * 0.082);
    hand(pm, cx, cy, hh as f32 * 30.0 + mm as f32 / 2.0, side * 0.24 + t1 / 2.0, t1, t1 / 2.0, hour_ink);
    hand(pm, cx, cy, mm as f32 * 6.0 + ss as f32 / 10.0, side * 0.36 + t2 / 2.0, t2, t2 / 2.0, minute_ink);
    if opt_on(n.o, "showSeconds", true) {
        let dot = side * 0.0425;
        let orbit = (side / 2.0 - h * 0.075 - dot).max(1.0);
        let a = (ss as f32 * 6.0).to_radians();
        circle(pm, cx + orbit * a.sin(), cy - orbit * a.cos(), dot, second_ink);
    }
    circle(pm, cx, cy, side * 0.015, dial);
}

// ── the date ──

pub fn date_full(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let d = today();
    // (its own font and colours when set)
    let k = font(p, n, 3);
    let (t1, t2) = (day(d.wday).to_string(), format!("{} {} {}", d.mday, month(d.mon), d.year));
    let (px1, px2) = (fit_px(p, &t1, k, w, h * 0.6), fit_px(p, &t2, k, w, h * 0.32));
    let (_, d1) = p.metrics(px1, k);
    let (a2, _) = p.metrics(px2, k);
    let y0 = h * 0.04;
    let (text, sub0, _) = crate::faces::inks(p, n);
    let subc = crate::faces::opt_col(p, n.o, "accentColor", if n.o["mainColor"].as_str().is_some_and(|v| !v.is_empty()) { sub0 } else { sub(p) });
    p.text_shadow(pm, &t1, 0.0, y0 + h * 0.6 + d1, px1, text, k, 0.55, 2.0 * s, (px1 * 0.18).clamp(3.0, 40.0));
    p.text_shadow(pm, &t2, 0.0, y0 + h * 0.6 + a2, px2, subc, k, 0.55, 2.0 * s, (px2 * 0.18).clamp(3.0, 40.0));
}

pub fn date_compact(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let d = today();
    let k = font(p, n, 3);
    let t = format!("{} {} {}", day3(d.wday), d.mday, month3(d.mon));
    let px = fit_px(p, &t, k, w, h);
    let (a, de) = p.metrics(px, k);
    let tw = p.width_k(&t, px, k);
    let (text, _, _) = crate::faces::inks(p, n);
    p.text_shadow(pm, &t, (w - tw) / 2.0, h / 2.0 + (a + de) / 2.0, px, text, k, 0.55, 2.0 * s, (px * 0.18).clamp(3.0, 40.0));
}

// ── the computer's use ──

/// the root disk: used and all of it (bytes), read again every half minute
pub fn disk() -> (u64, u64) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(std::time::Instant, (u64, u64))>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() { if at.elapsed().as_secs() < 30 { return *v; } }
    let v = unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/".as_ptr(), &mut st) == 0 { let (bs, all) = (st.f_frsize as u64, st.f_blocks as u64); (all.saturating_sub(st.f_bfree as u64) * bs, all * bs) } else { (0, 0) }
    };
    *g = Some((std::time::Instant::now(), v));
    v
}
/// a disk's size as its maker counts it (GB and TB of 1000s: a 1 TB drive is 1 TB, not "931 GB" (#256))
fn bytes(b: u64) -> String {
    let g = b as f64 / 1e9;
    if g >= 1000.0 { format!("{:.1} TB", g / 1000.0) } else if g >= 100.0 { format!("{g:.0} GB") } else { format!("{g:.1} GB") }
}
/// memory as the system counts it (GiB, of 1024s)
fn gib(b: u64) -> String { format!("{:.1} GiB", b as f64 / 1073741824.0) }

struct Metric { value: f32, text: String, title: &'static str, detail: String, icon: &'static str, col: Color }
fn metric(p: &Painter, n: &Now, kind: &str) -> Metric {
    let y = &n.sys;
    let accent = p.colors.accent;
    match kind {
        "ram" => Metric { value: y.mem, text: format!("{:.1}G", y.mem_used as f64 / 1073741824.0), title: "Memory", detail: format!("{}% of {}", (y.mem * 100.0).round(), gib(y.mem_total)), icon: "memory_alt", col: lighter_col(accent, 1.1) },
        "temp" => Metric { value: (y.temp / 100.0).min(1.0), text: crate::stats::temp_text(y.temp, "°"), title: "Temperature", detail: if y.gpu_temp > 0.0 { crate::i18n::trf("GPU {}°", &[&(y.gpu_temp.round())]) } else { String::new() }, icon: "device_thermostat", col: rgb(p, "tertiary", (192, 192, 192), 1.0) },
        "disk" => { let (used, all) = disk(); let v = if all > 0 { used as f32 / all as f32 } else { 0.0 };
            Metric { value: v, text: format!("{}%", (v * 100.0).round()), title: "Disk", detail: format!("{} of {}", bytes(used), bytes(all)), icon: "hard_drive", col: rgb(p, "secondary", (192, 192, 192), 1.0) } }
        _ => Metric { value: y.cpu, text: format!("{}%", (y.cpu * 100.0).round()), title: "CPU", detail: if y.cpu_avg > 0.0 { format!("avg {}%", (y.cpu_avg * 100.0).round()) } else { String::new() }, icon: "developer_board", col: lighter_col(accent, 1.3) },
    }
}

/// a liquid filling a rounded box from the bottom (or from the left), its surface a wave while
/// it's partly full (WaveFill)
#[allow(clippy::too_many_arguments)]
fn wave_fill(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, value: f32, col: Color, horizontal: bool, max_amp: f32, phase: f32) {
    let level = value.clamp(0.0, 1.0);
    if level <= 0.001 { return; }
    let amp = if level > 0.01 && level < 0.99 { max_amp * (level * std::f32::consts::PI).sin() } else { 0.0 };
    let wave = |i: usize| amp * (phase + std::f32::consts::TAU * i as f32 / 48.0).sin();
    let mut pb = PathBuilder::new();
    if horizontal {
        let at = x + w * level;
        pb.move_to(x, y);
        for i in 0..=48 { pb.line_to(at + wave(i), y + h * i as f32 / 48.0); }
        pb.line_to(x, y + h);
    } else {
        let at = y + h * (1.0 - level);
        pb.move_to(x, y + h);
        for i in 0..=48 { pb.line_to(x + w * i as f32 / 48.0, at + wave(i)); }
        pb.line_to(x + w, y + h);
    }
    pb.close();
    let Some(path) = pb.finish() else { return };
    let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) else { return };
    // (the card's own shape: exactly its corner, as the plate under it is drawn)
    crate::draw::exact(|| crate::draw::box_mask(&mut mask, x, y, w, h, r.min(w / 2.0).min(h / 2.0)));
    let (from, to) = (lighter_col(col, 1.0 / 1.05), lighter_col(col, 1.18));
    let (a, b) = if horizontal { ((x, y), (x + w, y)) } else { ((x, y + h), (x, y)) };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.shader = tiny_skia::LinearGradient::new(a.into(), b.into(), vec![tiny_skia::GradientStop::new(0.0, from), tiny_skia::GradientStop::new(1.0, to)], tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(tiny_skia::Shader::SolidColor(col));
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), Some(&mask));
}

/// a usage card's liquid: its level gliding from one reading to the next, its surface's wave and
/// when it was last stirred
struct Flow { from: f32, to: f32, since: std::time::Instant, phase: f32, at: std::time::Instant, stirred: std::time::Instant }
thread_local! {
    /// each reading's liquid (CPU, memory, temperature, disk), as its cards show it
    static FLOW: std::cell::RefCell<std::collections::HashMap<&'static str, Flow>> = Default::default();
}
fn flow_key(kind: &str) -> &'static str { match kind { "cpu" => "cpu", "ram" => "ram", "temp" => "temp", _ => "disk" } }
/// how long the level takes to a new reading (s), and how long the surface rolls after one (its
/// last 0.7 s slowing to a stop: a reading every two seconds keeps it rolling)
fn flow_times() -> (f32, f32) { (crate::draw::ms(800.0).max(0.001), 2.6) }
/// a usage card's liquid is moving: the card is drawn by frames until it's still
pub fn metric_moving(kind: &str) -> bool {
    if !crate::draw::animations_on() { return false; }
    let (dur, roll) = flow_times();
    FLOW.with(|f| f.borrow().get(flow_key(kind)).is_some_and(|e| e.since.elapsed().as_secs_f32() < dur || (e.stirred.elapsed().as_secs_f32() < roll && e.to > 0.01 && e.to < 0.99)))
}
/// a usage card's level as it's shown now and its wave's phase: the liquid rises from empty when
/// the card comes, glides to each new reading (0.8 s, easing out) and its surface rolls for a
/// moment after one, as the shell's WaveFill did. (It was a still picture that jumped to each
/// reading: nothing of it ever moved)
fn metric_flow(value: f32, kind: &str, n: &Now) -> (f32, f32) {
    let value = value.clamp(0.0, 1.0);
    if !crate::draw::animations_on() || n.editing { return (value, 0.8); }
    let (dur, roll) = flow_times();
    let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(5);
    let now = std::time::Instant::now();
    FLOW.with(|f| {
        let mut f = f.borrow_mut();
        let e = f.entry(flow_key(kind)).or_insert(Flow { from: 0.0, to: value, since: now, phase: 0.8, at: now, stirred: now });
        if (e.to - value).abs() > 0.001 {
            let k = ease(e.since.elapsed().as_secs_f32() / dur);
            e.from += (e.to - e.from) * k; e.to = value; e.since = now; e.stirred = now;
        }
        let level = e.from + (e.to - e.from) * ease(e.since.elapsed().as_secs_f32() / dur);
        // (the surface rolls once every 1.8 s, slowing to a stop at the end)
        let speed = ((roll - e.stirred.elapsed().as_secs_f32()) / 0.7).clamp(0.0, 1.0);
        e.phase = (e.phase + std::f32::consts::TAU / 1.8 * now.duration_since(e.at).as_secs_f32().min(0.1) * speed) % std::f32::consts::TAU;
        e.at = now;
        (level, e.phase)
    })
}

/// one reading as a card that fills up with it (MetricCard)
pub fn metric_card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, kind: &str) {
    let mut m = metric(p, n, kind);
    let (level, phase) = metric_flow(m.value, kind, n);
    m.value = level;
    let small = h / s < 100.0 || w / s < 140.0;
    let base = crate::draw::theme_corner(80.0, if small { 10.0 } else { 12.0 });
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let r = crate::faces::plate_r(n.o, base, w / s, h / s) * s;
    wave_fill(pm, 0.0, 0.0, w, h, r, m.value, m.col, false, if small { 4.0 } else { 5.0 } * s, phase);
    let surface = h * (1.0 - m.value.clamp(0.0, 1.0));
    let sunk = |y: f32| m.value > 0.01 && surface < y;
    let text = p.colors.text;
    let on = rgb(p, "on_primary", (27, 27, 31), 1.0);
    let ink = |y: f32| if sunk(y) { on } else { text };
    // (in from the corners as far as they cut in: Roundness)
    let pad = (if small { 10.0 } else { 12.0 } * s).max(r * (1.0 - std::f32::consts::FRAC_1_SQRT_2) * (1.0 + 0.6 * crate::draw::look().smooth) + 3.0 * s);
    let ic = if small { 26.0 } else { 30.0 } * s;
    let top = sunk(pad + ic / 2.0);
    let bubble = if top { c(0, 0, 0, 38) } else { alpha(p.colors.soft, 0.7) };
    Painter::pill(pm, pad, pad, ic, ic, rnd((ic / 2.0).min(crate::draw::theme_corner(30.0, 8.0) * s)), bubble);
    icon(p, pm, m.icon, pad + ic / 2.0, pad + ic / 2.0, ic * 0.58, ink(pad + ic / 2.0), false);
    let px = if small { 18.0 } else { 24.0 } * s;
    let tw = p.width_k(&m.text, px, 3);
    p.text_k(pm, &m.text, w - pad - tw, pad + ic / 2.0, px, ink(pad + ic / 2.0), 3);
    let (npx, dpx) = (if small { 11.0 } else { 13.0 } * s, 11.0 * s);
    let show_detail = !small && !m.detail.is_empty();
    let (nl, dl) = (lh(p, npx, 3), if show_detail { lh(p, dpx, 0) } else { 0.0 });
    let ny = h - pad - dl - nl / 2.0;
    p.text_k(pm, m.title, pad, ny, npx, alpha(ink(ny), 0.9), 3);
    if show_detail { let dy = h - pad - dl / 2.0; let t = elide(p, &m.detail, dpx, 0, w - 2.0 * pad); p.text_k(pm, &t, pad, dy, dpx, alpha(ink(dy), 0.75), 0); }
}

/// a ring with what it reads in its middle (MetricCircle, BatteryCircle)
#[allow(clippy::too_many_arguments)]
fn ring_face(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, value: f32, col: Color, ic: (&str, bool, Color), text: &str, title: Option<&str>) {
    let d = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let track = rgb(p, "surface_container_highest", (42, 42, 42), 1.0);
    let (wavy, thick) = (opt_on(n.o, "sineWave", true), opt_num(n.o, "lineThickness", 8.0) as f32);
    let (tc, sc) = (p.colors.text, sub(p));
    let dl = d / s;
    shadowed(pm, 1.5 * s, 6.0 * s, 0.55, |pm| {
        crate::faces::wave_ring_as(pm, cx, cy, d, value, thick, col, track, wavy);
        let ipx = if dl >= 72.0 { d * 0.16 } else { 0.0 };
        let tpx = d * if dl < 110.0 { 0.2 } else { 0.22 };
        let lpx = if dl >= 96.0 && title.is_some() { d * 0.095 } else { 0.0 };
        let gap = 2.0 * s;
        let (il, tl, ll) = (if ipx > 0.0 { ipx + gap } else { 0.0 }, lh(p, tpx, 3), if lpx > 0.0 { lh(p, lpx, 5) + gap } else { 0.0 });
        let mut y = cy - (il + tl + ll) / 2.0;
        if ipx > 0.0 { icon(p, pm, ic.0, cx, y + ipx / 2.0, ipx, ic.2, ic.1); y += il; }
        let tw = p.width_k(text, tpx, 3);
        p.text_k(pm, text, cx - tw / 2.0, y + tl / 2.0, tpx, tc, 3);
        y += tl + gap;
        if let (true, Some(t)) = (lpx > 0.0, title) { let lw = p.width_k(t, lpx, 5); p.text_k(pm, t, cx - lw / 2.0, y + (ll - gap) / 2.0, lpx, sc, 5); }
    });
}

pub fn metric_circle(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, kind: &str) {
    let m = metric(p, n, kind);
    let sc = sub(p);
    ring_face(p, pm, w, h, s, n, m.value, m.col, (m.icon, false, sc), &m.text, Some(m.title));
}

/// CPU, memory, GPU and temperature as four bars (UsageBars)
pub fn usage_bars(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let z = (w / 300.0).min(h / 170.0).max(0.05);
    let (lw, lhh) = (w / z, h / z);
    let gap = (lhh - 28.0 - 120.0) / 3.0;
    let y = &n.sys;
    let rows = [("CPU", y.cpu, format!("{}%", (y.cpu * 100.0).round())), ("Memory", y.mem, format!("{}%", (y.mem * 100.0).round())),
        ("GPU", y.gpu, format!("{}%", (y.gpu * 100.0).round())), ("Temperature", (y.temp / 100.0).min(1.0), crate::stats::temp_text(y.temp, "°"))];
    let (text, accent, _) = crate::faces::inks(p, n);
    let subc = crate::faces::opt_col(p, n.o, "mainColor", sub(p));
    let k = font(p, n, 3);
    let px = 12.0 * z;
    let l = lh(p, px, k);
    for (i, (name, v, val)) in rows.iter().enumerate() {
        let top = (14.0 + i as f32 * (30.0 + gap)) * z;
        p.text_k(pm, name, 16.0 * z, top + l / 2.0, px, subc, k);
        let vw = p.width_k(val, px, k);
        p.text_k(pm, val, (lw - 16.0) * z - vw, top + l / 2.0, px, text, k);
        let (bx, by, bw, bh) = (16.0 * z, top + 18.0 * z, (lw - 32.0) * z, 9.0 * z);
        Painter::pill(pm, bx, by, bw, bh, rnd(bh / 2.0), alpha(text, 0.12));
        Painter::pill(pm, bx, by, (bw * v.clamp(0.0, 1.0)).max(bh), bh, rnd(bh / 2.0), accent);
    }
}

pub fn usage_rings(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    crate::faces::usage(p, pm, w, h, s, n.sys.cpu, n.sys.mem, n.sys.mem_used, n.sys.temp, false);
}

// ── the battery ──

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Batt { pub present: bool, pub level: f32, pub charging: bool, pub full: bool, pub secs: u64, pub name: String }

/// the battery (the laptop's, else a device's that reports one), read again every 20 s
pub fn battery() -> Batt {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(std::time::Instant, Batt)>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() { if at.elapsed().as_secs() < 20 { return v.clone(); } }
    let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).ok().map(|s| s.trim().to_string());
    #[cfg_attr(any(target_os = "openbsd", target_os = "freebsd"), allow(unused_variables))]
    let num = |p: &std::path::Path, f: &str| read(p, f).and_then(|s| s.parse::<f64>().ok());
    #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
    {
        let v = crate::bsdsys::apm().map(|a| Batt { present: true, level: a.level, charging: a.charging || (a.mains && a.level >= 0.99), full: a.mains && a.level >= 0.99,
            secs: a.mins.map_or(0, |m| m * 60), name: "Battery".into() }).unwrap_or(Batt { name: "No battery".into(), ..Default::default() });
        *g = Some((std::time::Instant::now(), v.clone()));
        return v;
    }
    #[allow(unreachable_code)]
    let mut found: Vec<(bool, Batt)> = std::fs::read_dir("/sys/class/power_supply").ok().map(|rd| rd.flatten().filter_map(|e| {
        let p = e.path();
        if read(&p, "type")? != "Battery" { return None; }
        let laptop = read(&p, "scope").as_deref() != Some("Device");
        let level = num(&p, "capacity")? as f32 / 100.0;
        let status = read(&p, "status").unwrap_or_default();
        let (full, charging) = (status == "Full", status == "Charging" || status == "Full");
        // (how long: what's left (or missing) over what flows)
        let (now, top, flow) = match (num(&p, "energy_now"), num(&p, "energy_full"), num(&p, "power_now")) {
            (Some(a), Some(b), Some(c)) => (a, b, c),
            _ => (num(&p, "charge_now").unwrap_or(0.0), num(&p, "charge_full").unwrap_or(0.0), num(&p, "current_now").unwrap_or(0.0)),
        };
        let secs = if flow.abs() > 1.0 { ((if charging { (top - now).max(0.0) } else { now }) / flow.abs() * 3600.0) as u64 } else { 0 };
        Some((laptop, Batt { present: true, level: level.clamp(0.0, 1.0), charging, full, secs, name: if laptop { "Battery".into() } else { read(&p, "model_name").filter(|m| !m.is_empty()).unwrap_or("Battery".into()) } }))
    }).collect()).unwrap_or_default();
    if let Some(b) = crate::lowbatt::laptop() {
        found.insert(0, (true, Batt { present: true, level: b.level, charging: b.charging || b.full, full: b.full, secs: b.secs, name: "Battery".into() }));
    }
    found.sort_by_key(|f| !f.0);
    // (a device at 0% is still there, and empty: it was left out, and the widget said "On mains
    // power" just as it ran out (#255))
    let v = found.into_iter().next().map(|f| f.1).unwrap_or(Batt { name: "No battery".into(), ..Default::default() });
    *g = Some((std::time::Instant::now(), v.clone()));
    v
}
/// (rounded to minutes first: 1 h 59 min 50 s was "1 h 60 min" (#254))
pub(crate) fn hm(secs: u64) -> String { let mins = (secs + 30) / 60; let (h, m) = (mins / 60, mins % 60); if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") } }
impl Batt {
    fn time(&self) -> String {
        if !self.present { "On mains power".into() } else if self.full { "Fully charged".into() }
        else if self.charging { if self.secs > 0 { format!("{} until full", hm(self.secs)) } else { "Charging".into() } }
        else if self.secs > 0 { format!("{} left", hm(self.secs)) } else { self.name.clone() }
    }
    fn icon(&self) -> &'static str {
        if !self.present { "power" } else if self.charging { "battery_charging_full" } else if self.level > 0.8 { "battery_full" } else if self.level > 0.6 { "battery_5_bar" }
        else if self.level > 0.4 { "battery_3_bar" } else if self.level > 0.2 { "battery_2_bar" } else { "battery_alert" }
    }
    fn col(&self, p: &Painter) -> Color {
        if !self.present { sub(p) } else if self.charging { c(0x7b, 0xd8, 0x8f, 255) } else if self.level <= 0.2 { danger(p) } else { rgb(p, "primary", (200, 200, 220), 1.0) }
    }
    fn pct(&self) -> String { if self.present { format!("{}%", (self.level * 100.0).round()) } else { "—".into() } }
}

/// a battery widget moving: its charge gliding, or it's charging (main.rs draws it again by frames)
pub static BATT_MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// each battery widget's charge as shown (by its size and look): from, to, since when
    static BATT_GLIDE: std::cell::RefCell<std::collections::HashMap<(u32, u32, &'static str), (f32, f32, std::time::Instant)>> = Default::default();
}

/// a battery widget's charge as it's shown now, and the time its charging moves by (s; 0: still).
/// The charge fills up from empty when the widget comes, and glides to a new level; while it
/// charges, its liquid waves, its blocks light up one after another, its bolt breathes. (Every
/// look was a still picture: nothing on it ever moved)
fn batt_now(b: &mut Batt, w: f32, h: f32, look: &'static str, n: &Now) -> f32 {
    let on = crate::draw::animations_on() && !n.editing;
    if !on || !b.present { return 0.0; }
    let dur = crate::draw::ms(1100.0).max(0.001);
    let target = b.level;
    let shown = BATT_GLIDE.with(|g| {
        let mut g = g.borrow_mut();
        let e = g.entry((w as u32, h as u32, look)).or_insert((0.0, target, std::time::Instant::now()));
        if (e.1 - target).abs() > 0.0005 {
            let k = crate::draw::curve(crate::draw::OUT_CUBIC, (e.2.elapsed().as_secs_f32() / dur).min(1.0));
            *e = (e.0 + (e.1 - e.0) * k, target, std::time::Instant::now());
        }
        let k = crate::draw::curve(crate::draw::OUT_CUBIC, (e.2.elapsed().as_secs_f32() / dur).min(1.0));
        (e.0 + (e.1 - e.0) * k, k < 1.0)
    });
    b.level = shown.0;
    let moving = shown.1 || b.charging && !b.full;
    if moving { BATT_MOVING.store(true, std::sync::atomic::Ordering::Relaxed); }
    if b.charging && !b.full { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| (d.as_millis() % 600_000) as f32 / 1000.0) } else { 0.0 }
}

/// the battery as a card its charge fills from the left (BatteryBar)
pub fn battery_bar(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let mut b = battery();
    let t = batt_now(&mut b, w, h, "bar", n);
    let b = b;
    let base = crate::draw::theme_corner(80.0, 12.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let r = crate::faces::plate_r(n.o, base, w / s, h / s) * s;
    let col = b.col(p);
    wave_fill(pm, 0.0, 0.0, w, h, r, b.level, col, true, if b.charging { 10.0 } else { 6.5 } * s, 0.8 + t * 2.4);
    let (text, subc) = (p.colors.text, sub(p));
    let dark = c(0x15, 0x16, 0x1a, 255);
    let (ipx, px1, px2) = ((h * 0.36).clamp(22.0 * s, 36.0 * s), (h * 0.26).clamp(14.0 * s, 24.0 * s), (h * 0.13).clamp(9.0 * s, 12.0 * s));
    let t1 = if b.present { b.pct() } else { "No battery found".into() };
    let t2 = b.time();
    let readout = |p: &mut Painter, pm: &mut PixmapMut, darkened: bool| {
        icon(p, pm, b.icon(), 16.0 * s + ipx / 2.0, h / 2.0, ipx, if darkened { dark } else { col }, true);
        let x = 16.0 * s + ipx + 14.0 * s;
        let room = w - x - 16.0 * s;
        let (l1, l2) = (lh(p, px1, 3), lh(p, px2, 3));
        let top = (h - (l1 + 2.0 * s + l2)) / 2.0;
        let (e1, e2) = (elide(p, &t1, px1, 3, room), elide(p, &t2, px2, 3, room));
        p.text_k(pm, &e1, x, top + l1 / 2.0, px1, if darkened { dark } else { text }, 3);
        p.text_k(pm, &e2, x, top + l1 + 2.0 * s + l2 / 2.0, px2, if darkened { alpha(dark, 0.85) } else if b.charging { c(0x7b, 0xd8, 0x8f, 255) } else { subc }, 3);
    };
    readout(p, pm, false);
    // (over the charge: the same words dark, cut where the charge ends)
    if b.present && b.level > 0.001 {
        if let Some(mut over) = Pixmap::new(pm.width(), pm.height()) {
            readout(p, &mut over.as_mut(), true);
            crate::draw::blit_over(pm, &over, 0, 0, Some((0, 0, (w * b.level).round() as i32, h as i32)));
        }
    }
}

pub fn battery_circle(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let mut b = battery();
    let shown_pct = b.pct();
    let t = batt_now(&mut b, w, h, "circle", n);
    // (charging: its colour breathing)
    let col = if t > 0.0 { alpha(b.col(p), 0.7 + 0.3 * (t * 2.6).cos().abs()) } else { b.col(p) };
    let label = if b.present { shown_pct } else { "--".into() };
    ring_face(p, pm, w, h, s, n, b.level, col, (b.icon(), true, col), &label, b.charging.then_some("Charging"));
}

/// text with a thin dark edge round it (on a fill of any colour)
fn edged(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8, s: f32, a: f32) {
    let e = c(0, 0, 0, (a * 255.0) as u8);
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] { p.text_k(pm, t, x + dx * s, mid + dy * s, px, e, k); }
    p.text_k(pm, t, x, mid, px, col, k);
}

/// a box that's only its edge, `t` thick
fn frame(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, t: f32, col: Color, inside: Option<Color>) {
    Painter::pill(pm, x, y, w, h, r, col);
    Painter::clear_box(pm, x + t, y + t, w - 2.0 * t, h - 2.0 * t, (r - t).max(0.0));
    if let Some(i) = inside { Painter::pill(pm, x + t, y + t, w - 2.0 * t, h - 2.0 * t, (r - t).max(0.0), i); }
}

/// the battery as a cell lying down, five blocks in it (BatteryCell)
pub fn battery_cell(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let mut b = battery();
    let label = b.pct();
    let tm = batt_now(&mut b, w, h, "cell", n);
    let (main, _, _) = crate::faces::inks(p, n);
    let col = b.col(p);
    let text = p.colors.text;
    shadowed(pm, 1.5 * s, 6.0 * s, 0.45, |pm| {
        let bw = (w * 0.86).min(h * 2.3);
        let bh = bw / 2.3;
        let t = (bh * 0.07).max(2.0 * s);
        let (x0, y0) = ((w - bw) / 2.0, (h - bh) / 2.0);
        let sw = bw * 0.93;
        frame(pm, x0, y0, sw, bh, rnd(bh * 0.2), t, main, None);
        let pad = t * 2.2;
        let (cw, ch) = ((sw - 2.0 * pad - 4.0 * t) / 5.0, bh - 2.0 * pad);
        for i in 0..5 {
            let k = (b.level * 5.0 - i as f32).clamp(0.0, 1.0);
            let cx = x0 + pad + i as f32 * (cw + t);
            Painter::pill(pm, cx, y0 + pad, cw, ch, rnd(ch * 0.14), alpha(main, 0.12));
            if k > 0.02 { Painter::pill(pm, cx, y0 + pad, cw * k, ch, rnd(ch * 0.14).min(cw * k / 2.0), alpha(col, if b.charging { 0.85 } else { 1.0 })); }
            // (charging: the empty blocks light up one after another, over and over)
            if tm > 0.0 && k < 1.0 {
                let first = (b.level * 5.0).floor() as i32;
                let step = (tm * 2.5) as i32 % (6 - first).max(1);
                if (i as i32) >= first && (i as i32) < first + step {
                    Painter::pill(pm, cx, y0 + pad, cw, ch, rnd(ch * 0.14), alpha(col, 0.35));
                }
            }
        }
        let px = (bh * 0.38).max(10.0 * s);
        let tw = p.width_k(&label, px, 3);
        edged(p, pm, &label, x0 + (sw - tw) / 2.0, y0 + bh / 2.0, px, text, 3, s, 0.45);
        let (nw, nh) = (bw * 0.045, bh * 0.36);
        Painter::pill(pm, x0 + sw + t * 0.6, y0 + (bh - nh) / 2.0, nw, nh, rnd(nw * 0.5), main);
    });
}

/// the battery standing up, its charge rising in it (BatteryTall)
pub fn battery_tall(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let mut b = battery();
    let label = b.pct();
    let tm = batt_now(&mut b, w, h, "tall", n);
    let (main, _, _) = crate::faces::inks(p, n);
    let col = b.col(p);
    let text = p.colors.text;
    shadowed(pm, 1.5 * s, 6.0 * s, 0.45, |pm| {
        let txt = (w * 0.26).min(h * 0.12).max(11.0 * s);
        let bw = (w * 0.62).min((h - txt * 1.9) * 0.56).max(8.0);
        let bh = bw * 1.72;
        let t = (bw * 0.07).max(2.0 * s);
        let (x0, y0) = ((w - bw) / 2.0, ((h - (bh + txt * 1.7)) / 2.0).max(0.0));
        Painter::pill(pm, x0 + bw * 0.32, y0, bw * 0.36, bh * 0.05, rnd(bh * 0.025), main);
        let (sy, sh) = (y0 + bh * 0.06, bh * 0.94);
        frame(pm, x0, sy, bw, sh, rnd(bw * 0.2), t, main, Some(alpha(main, 0.08)));
        let pad = t * 2.0;
        let (ww, wh) = (bw - 2.0 * pad, sh - 2.0 * pad);
        let r = rnd(ww * 0.14);
        let fh = if b.present && b.level > 0.0 { (wh * b.level).max(2.0 * r) } else { 0.0 };
        if fh > 0.5 { Painter::pill(pm, x0 + pad, sy + pad + wh - fh, ww, fh, r, col); }
        // (charging: a brighter band rising through the charge, and the bolt breathing)
        if tm > 0.0 && fh > 4.0 * s {
            let bandh = (fh * 0.35).max(3.0 * s);
            let y = sy + pad + wh - ((tm * 0.6).fract() * (fh + bandh));
            let (top, bot) = (y.max(sy + pad + wh - fh), (y + bandh).min(sy + pad + wh));
            if bot > top { Painter::pill(pm, x0 + pad, top, ww, bot - top, r.min((bot - top) / 2.0), alpha(Color::WHITE, 0.18)); }
        }
        if b.charging { let g = crate::glyphs::icon("bolt").to_string(); let px = bw * 0.5 * if tm > 0.0 { 0.92 + 0.08 * (tm * 3.0).sin() } else { 1.0 }; let gw = p.width_k(&g, px, 6); edged(p, pm, &g, x0 + (bw - gw) / 2.0, sy + sh / 2.0, px, text, 6, s, 0.4); }
        let tw = p.width_k(&label, txt, 3);
        p.text_k(pm, &label, (w - tw) / 2.0, y0 + bh + txt * 0.35 + lh(p, txt, 3) / 2.0, txt, main, 3);
    });
}

/// the battery as a number over a thin line (BatteryMinimal)
pub fn battery_minimal(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let mut b = battery();
    let real = b.level;
    let t = batt_now(&mut b, w, h, "minimal", n);
    let (main, _, subc) = crate::faces::inks(p, n);
    let col = b.col(p);
    shadowed(pm, 1.5 * s, 6.0 * s, 0.5, |pm| {
        let big = (h * 0.5).min(w * 0.3).max(16.0 * s);
        let x = (h * 0.08).max(4.0 * s);
        let cw = w - 2.0 * x;
        let gap = (h * 0.05).max(3.0 * s);
        let (rowh, barh) = (lh(p, big, 3), (h * 0.045).max(3.0 * s));
        let tpx = (big * 0.3).max(10.0 * s);
        let texth = if h / s > 70.0 { lh(p, tpx, 0) + gap } else { 0.0 };
        let top = (h - (rowh + gap + barh + texth)) / 2.0;
        let (a, _) = p.metrics(big, 3);
        let num = if b.present { format!("{}", (real * 100.0).round()) } else { "—".into() };
        let mut cx = p.text_at(pm, &num, x, top + a, big, main, 3) + big * 0.2;
        if b.present { cx = p.text_at(pm, "%", cx, top + a, big * 0.42, subc, 0) + big * 0.2; }
        if b.charging { icon(p, pm, "bolt", cx + big * 0.25, top + rowh / 2.0, big * 0.5, if t > 0.0 { alpha(col, 0.55 + 0.45 * (t * 2.6).cos().abs()) } else { col }, true); }
        let by = top + rowh + gap;
        Painter::pill(pm, x, by, cw, barh, rnd(barh / 2.0), alpha(main, 0.16));
        if b.present { Painter::pill(pm, x, by, (cw * b.level).max(barh), barh, rnd(barh / 2.0), col); }
        if texth > 0.0 { let t = elide(p, &b.time(), tpx, 0, cw); p.text_k(pm, &t, x, by + barh + gap + (texth - gap) / 2.0, tpx, subc, 0); }
    });
}

// ── the weather ──

fn sky(p: &Painter, n: &Now) -> (Color, &'static str, String) {
    match n.weather {
        Some(wt) => (crate::faces::tone(wt.code), crate::desk::weather_icon(wt.code, wt.day), format!("{}°", wt.temp.round())),
        None => (p.colors.accent, "cloud", "--°".into()),
    }
}

pub fn weather_compact(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 14.0));
    let (col, ic, temp) = sky(p, n);
    let side = w > h * 1.15;
    let pad = (w.min(h) * 0.08).clamp(6.0 * s, 16.0 * s);
    let (hw, hh) = if side { ((w - 2.0 * pad) / 2.0, h - 2.0 * pad) } else { (w - 2.0 * pad, (h - 2.0 * pad) / 2.0) };
    let half = hw.min(hh);
    let (c1, c2) = if side { ((w / 2.0 - pad / 4.0 - hw / 2.0, h / 2.0), (w / 2.0 + pad / 4.0 + hw / 2.0, h / 2.0)) } else { ((w / 2.0, h / 2.0 - pad / 4.0 - hh / 2.0), (w / 2.0, h / 2.0 + pad / 4.0 + hh / 2.0)) };
    icon(p, pm, ic, c1.0, c1.1, half * 0.7, col, true);
    let px = half / 2.0;
    let tw = p.width_k(&temp, px, 3);
    let text = p.colors.text;
    p.text_k(pm, &temp, c2.0 - tw / 2.0, c2.1, px, text, 3);
}

pub fn weather_full(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(26.0));
    crate::faces::weather_full(p, pm, w, h, s, n.weather, n.hms.0, false);
}

/// where the round weather's card is: a pill leaning 45°, as (its two ends' middles, its width)
pub fn weather_pill(w: f32, h: f32) -> ((f32, f32), (f32, f32), f32) {
    let side = w.min(h);
    let (pw, ph) = (side * 0.54, side * 0.94);
    let d = (ph - pw) / 2.0 * std::f32::consts::FRAC_1_SQRT_2;
    ((w / 2.0 + d, h / 2.0 - d), (w / 2.0 - d, h / 2.0 + d), pw)
}

/// the weather in a leaning pill: the sky at its top end, the degrees at the other (WeatherRound)
pub fn weather_round(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (up, low, pw) = weather_pill(w, h);
    if let Some((body, edge)) = crate::faces::plate_cols(p, n) {
        let mut pb = PathBuilder::new();
        pb.move_to(up.0, up.1);
        pb.line_to(low.0, low.1);
        if let Some(path) = pb.finish() {
            stroke(pm, &path, edge, pw);
            let mut paint = Paint { anti_alias: true, blend_mode: tiny_skia::BlendMode::Source, ..Default::default() };
            paint.set_color(body);
            let st = tiny_skia::Stroke { width: pw - 2.0 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
        }
    }
    let (col, ic, _) = sky(p, n);
    let e = pw * 0.68;
    icon(p, pm, ic, up.0, up.1, e * 0.8, col, true);
    let t = n.weather.map_or("--".to_string(), |wt| format!("{}", wt.temp.round()));
    let px = e * 0.58;
    let tw = p.width_k(&t, px, 3);
    let text = p.colors.text;
    let end = p.text_k(pm, &t, low.0 - tw / 2.0, low.1, px, text, 3);
    let dpx = e * 0.3;
    p.text_k(pm, "°", end + s, low.1 - lh(p, px, 3) / 2.0 + e * 0.04 + lh(p, dpx, 3) / 2.0, dpx, text, 3);
}

// ── the calendar ──

pub fn calendar_month(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let z = (w / 270.0).min(h / 250.0).max(0.05);
    let (lw, lhh) = (w / z, h / z);
    let d = today();
    // (the week starts on Monday: where the 1st falls)
    let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
    let days = month_days(d.year, d.mon);
    let (text, subc, accent, on) = (p.colors.text, sub(p), p.colors.accent, p.colors.ink);
    p.text_k(pm, month(d.mon), 18.0 * z, 14.0 * z + lh(p, 18.0 * z, 3) / 2.0, 18.0 * z, text, 3);
    let yr = d.year.to_string();
    let yw = p.width_k(&yr, 14.0 * z, 3);
    p.text_k(pm, &yr, (lw - 18.0) * z - yw, 17.0 * z + lh(p, 14.0 * z, 3) / 2.0, 14.0 * z, subc, 3);
    let (gx, gy) = (14.0 * z, 46.0 * z);
    let (cw, ch) = ((lw - 28.0) * z / 7.0, (lhh - 46.0 - 12.0) * z / 7.0);
    for (i, l) in crate::cc::day_heads().iter().enumerate() {
        let px = 11.0 * z * (cw * 0.9 / p.width_k(l, 11.0 * z, 3).max(1.0)).min(1.0);
        let tw = p.width_k(l, px, 3);
        p.text_k(pm, l, gx + i as f32 * cw + (cw - tw) / 2.0, gy + ch / 2.0, px, subc, 3);
    }
    let (hol, hink) = (crate::holidays::of_month(d.year, d.mon as u32 + 1), crate::holidays::ink(&p.colors));
    for i in 0..first + days as usize {
        if i < first { continue; }
        let day = (i - first + 1) as u32;
        let off = hol >> day & 1 == 1;
        let (cx, cy) = (gx + (i % 7) as f32 * cw + cw / 2.0, gy + (1 + i / 7) as f32 * ch + ch / 2.0);
        let now = day == d.mday;
        if now { let r = (cw.min(ch) - 2.0 * z) / 2.0; Painter::pill(pm, cx - r, cy - r, 2.0 * r, 2.0 * r, rnd(r), accent); }
        // (a public holiday: a ring in its colour (#84); today's lies round today's own)
        if off { let r = (cw.min(ch) - 2.0 * z) / 2.0 + if now { 0.8 * z } else { 0.0 }; Painter::edge_only(pm, cx - r, cy - r, 2.0 * r, 2.0 * r, rnd(r), 1.4 * z, hink); }
        let t = day.to_string();
        let k = if now || off { 3 } else { 0 };
        let tw = p.width_k(&t, 12.0 * z, k);
        p.text_k(pm, &t, cx - tw / 2.0, cy, 12.0 * z, if now { on } else if off { hink } else { text }, k);
    }
}

// ── notes ──

/// what the notes widget shows changes with this
pub fn notes_stamp() -> (usize, u64) {
    let v = crate::settings::current();
    match v["notes"]["list"].as_array() {
        Some(a) => (a.len(), a.iter().map(|x| x["updatedAt"].as_u64().unwrap_or(0) % 1_000_000_007 + x["pinned"].as_bool().unwrap_or(false) as u64).sum()),
        None => (0, v["notes"]["text"].as_str().map_or(0, |t| t.len() as u64)),
    }
}

pub fn notes_card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let (text, subc, accent) = (p.colors.text, sub(p), p.colors.accent);
    // (a shared look's picture: any widget with your own things on it, its card and its name only)
    let named = opt_str(n.o, "_name", "");
    let (sign, name) = if named.is_empty() { ("sticky_note_2", "Notes") } else { (opt_str(n.o, "_icon", "widgets"), named) };
    icon(p, pm, sign, 16.0 * s + 9.0 * s, 14.0 * s + 10.0 * s, 18.0 * s, accent, true);
    p.text_k(pm, name, 16.0 * s + 26.0 * s, 14.0 * s + 10.0 * s, 15.0 * s, text, 3);
    if !named.is_empty() { return; }
    notes_board(p, pm, 14.0 * s, 44.0 * s, w - 28.0 * s, h - 56.0 * s, 13.0 * s, s, text, subc);
}

/// your notes one under the other, as many as fit the box
#[allow(clippy::too_many_arguments)]
pub(crate) fn notes_board(p: &mut Painter, pm: &mut PixmapMut, x: f32, top: f32, room: f32, height: f32, px: f32, s: f32, text: Color, subc: Color) {
    let (mut y, bottom) = (top, top + height);
    let line = lh(p, px, 0) + 2.0 * s;
    let notes = crate::toolspage::notes();
    if notes.is_empty() { p.text_k(pm, "Nothing written yet", x, y + line / 2.0, px, subc, 0); return; }
    // (your own words: never looked up, a note "Home" was "Accueil" in French)
    crate::i18n::as_it_is(|| 'all: for (i, note) in notes.iter().enumerate() {
        if i > 0 { y += 5.0 * s; if y + line > bottom { break; } crate::draw::divider(pm, x, y, room, s, alpha(text, 0.12)); y += 6.0 * s; }
        if !note.title.trim().is_empty() {
            if y + line > bottom { break; }
            let t = elide(p, note.title.trim(), px, 3, room);
            p.text_k(pm, &t, x, y + line / 2.0, px, text, 3);
            y += line;
        }
        for para in note.content.lines() {
            for l in crate::faces::wrap_pub(p, para, px, room, 0) {
                if y + line > bottom { break 'all; }
                let l = elide(p, &l, px, 0, room);
                p.text_k(pm, &l, x, y + line / 2.0, px, if note.title.trim().is_empty() { text } else { subc }, 0);
                y += line;
            }
        }
    })
}

// ── your own text ──

pub fn text_plain(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) { crate::i18n::as_it_is(|| text_on(p, pm, w, h, s, n)) }
fn text_on(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let own = opt_str(n.o, "textContent", "");
    let (t, a) = if own.trim().is_empty() { (crate::i18n::tr("Your text"), 0.4) } else { (own, 1.0) };
    // (its own font and colour when set)
    let k = font(p, n, 3);
    let m = w.min(h) * 0.05;
    let (bw, bh) = (w - 2.0 * m, h - 2.0 * m);
    // (as big as it fits, wrapped: the biggest size whose lines fit the box)
    let lay = |p: &mut Painter, px: f32| -> Vec<String> { t.lines().flat_map(|para| crate::faces::wrap_pub(p, para, px, bw, k)).collect() };
    let fits = |p: &mut Painter, px: f32| { let ls = lay(p, px); ls.len() as f32 * lh(p, px, k) <= bh && ls.iter().all(|l| p.width_k(l, px, k) <= bw + 0.5) };
    let (mut lo, mut hi) = (8.0 * s, (bh / (lh(p, 100.0, k) / 100.0)).max(8.0 * s));
    if fits(p, hi) { lo = hi; } else { for _ in 0..12 { let mid = (lo + hi) / 2.0; if fits(p, mid) { lo = mid; } else { hi = mid; } } }
    let px = lo;
    let lines = lay(p, px);
    let l = lh(p, px, k);
    let (asc, _) = p.metrics(px, k);
    let col = alpha(crate::faces::inks(p, n).0, a);
    let top = h / 2.0 - lines.len() as f32 * l / 2.0;
    for (i, ln) in lines.iter().enumerate() {
        let tw = p.width_k(ln, px, k);
        p.text_shadow(pm, ln, (w - tw) / 2.0, top + i as f32 * l + asc, px, col, k, 0.55 * a, 1.5 * s, (px * 0.18).clamp(3.0, 40.0));
    }
}

// ── a picture ──

thread_local! {
    /// the pictures widgets show, each made for the size it's shown at: (file, when it changed, shape, w, h) → its pixels
    static PICS: std::cell::RefCell<Vec<((String, Option<std::time::SystemTime>, u8, u32, u32), Option<Pixmap>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// the picture widget: your picture whole inside the box with rounded corners (0), with square
/// ones (1), or filling a disc (2)
pub fn picture(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, shape: u8) {
    let own = opt_str(n.o, "imagePath", "");
    let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
    let path = path.trim_start_matches("file://").to_string();
    let round = shape == 2;
    let (fw, fh) = if round { (w.min(h), w.min(h)) } else { (w, h) };
    let (fx, fy) = ((w - fw) / 2.0, (h - fh) / 2.0);
    let corner = crate::draw::theme_corner(80.0, 14.0) * s;
    let pic = pic_for(&path, round, shape, fw, fh);
    crate::draw::exact(|| draw_picture(p, pm, w, h, s, pic, &path, shape, (fx, fy, fw, fh), corner));
}

/// the picture file made for a `fw` x `fh` box (`fill`: filling it, what doesn't fit cut off; else
/// whole inside it), kept for the next drawing
pub(crate) fn pic_for(path: &str, fill: bool, shape: u8, fw: f32, fh: f32) -> Option<Pixmap> {
    let round = fill;
    if path.is_empty() { None } else {
        let key = (path.to_string(), std::fs::metadata(path).and_then(|m| m.modified()).ok(), shape, fw as u32, fh as u32);
        PICS.with(|c| {
            let mut c = c.borrow_mut();
            if let Some(hit) = c.iter().find(|e| e.0 == key) { return hit.1.clone(); }
            let made = crate::wall::decode_for(&std::path::PathBuf::from(path), fw.ceil().max(1.0) as u32, fh.ceil().max(1.0) as u32).and_then(|src| {
                let (sw, sh) = (src.width() as f32, src.height() as f32);
                // (a disc: filled, what doesn't fit cut off; else the whole picture inside the box)
                let k = if round { (fw / sw).max(fh / sh) } else { (fw / sw).min(fh / sh) };
                let (dw, dh) = if round { (fw, fh) } else { ((sw * k).round().max(1.0), (sh * k).round().max(1.0)) };
                let mut out = Pixmap::new(dw as u32, dh as u32)?;
                out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() },
                    Transform::from_row(k, 0.0, 0.0, k, (dw - sw * k) / 2.0, (dh - sh * k) / 2.0), None);
                for px in out.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                Some(out)
            });
            if c.len() >= 8 { c.remove(0); }
            c.push((key, made.clone()));
            made
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_picture(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, pic: Option<Pixmap>, path: &str, shape: u8, (fx, fy, fw, fh): (f32, f32, f32, f32), corner: f32) {
    match pic {
        Some(pic) => {
            let (dw, dh) = (pic.width() as f32, pic.height() as f32);
            let (x, y) = ((fx + (fw - dw) / 2.0).round(), (fy + (fh - dh) / 2.0).round());
            let r = match shape { 2 => dw / 2.0, 1 => 0.0, _ => corner.min(dw / 2.0).min(dh / 2.0) };
            let mask = (r > 0.0).then(|| tiny_skia::Mask::new(pm.width(), pm.height())).flatten().map(|mut m| { crate::faces::round_mask(&mut m, x, y, dw, dh, r); m });
            pm.draw_pixmap(x as i32, y as i32, pic.as_ref(), &PixmapPaint::default(), Transform::identity(), mask.as_ref());
        }
        None => {
            let r = match shape { 2 => fw / 2.0, 1 => 0.0, _ => corner.min(fw / 2.0).min(fh / 2.0) };
            Painter::pill(pm, fx, fy, fw, fh, r, rgb(p, "surface_container", (20, 20, 20), 0.85));
            let subc = sub(p);
            let how = path.is_empty() && fw / s >= 150.0 && fh / s >= 110.0;
            let ipx = (fw.min(fh) * 0.35).max(16.0 * s);
            icon(p, pm, "image", w / 2.0, h / 2.0 - if how { 10.0 * s } else { 0.0 }, ipx, subc, false);
            if how {
                let px = 12.0 * s;
                let l = lh(p, px, 0);
                let mut y = h / 2.0 - 10.0 * s + ipx / 2.0 + 4.0 * s;
                for ln in crate::faces::wrap_pub(p, "Right-click, Move & resize, then Picture… to choose one", px, fw - 20.0 * s, 0) {
                    let tw = p.width_k(&ln, px, 0);
                    p.text_k(pm, &ln, (w - tw) / 2.0, y + l / 2.0, px, subc, 0);
                    y += l;
                }
            }
        }
    }
}

// ── the notifications ──

/// how many of the notifications the list has room for, and each one's box (logical px)
pub fn notification_rows(lw: f32, lh_: f32, have: usize) -> Vec<(f32, f32, f32, f32)> {
    let fit = (((lh_ + 8.0) / 62.0).floor() as usize).max(1);
    (0..have.min(fit)).map(|i| (0.0, i as f32 * 62.0, lw, 54.0)).collect()
}

pub fn notifications_list(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (text, subc) = (p.colors.text, sub(p));
    if n.feed.is_empty() {
        let px = 16.0 * s;
        let (a, _) = p.metrics(px, 3);
        p.text_shadow(pm, "No notifications", 0.0, a, px, subc, 3, 0.55, 2.0 * s, 4.0 * s);
        return;
    }
    let (bub, on) = (rgb(p, "primary_container", (70, 70, 80), 1.0), rgb(p, "on_primary_container", (230, 230, 240), 1.0));
    let rows = notification_rows(w / s, h / s, n.feed.len());
    for ((_, ry, _, rh), note) in rows.iter().zip(n.feed.iter()) {
        let (y, rh) = (ry * s, rh * s);
        plate(p, pm, 0.0, y, w, rh, s, n, crate::draw::theme_corner(54.0, 8.0));
        Painter::pill(pm, 8.0 * s, y + (rh - 38.0 * s) / 2.0, 38.0 * s, 38.0 * s, rnd(19.0 * s), bub);
        icon(p, pm, "notifications", 27.0 * s, y + rh / 2.0, 19.0 * s, on, true);
        let x = 56.0 * s;
        let room = w - x - 14.0 * s;
        let (px1, px2) = (11.0 * s, 14.0 * s);
        let (l1, l2) = (lh(p, px1, 0), lh(p, px2, 3));
        let top = y + (rh - l1 - l2) / 2.0;
        let app = elide(p, &if note.app.is_empty() { "Notification".to_string() } else { crate::i18n::theirs(&note.app) }, px1, 0, room);
        let sum = elide(p, &crate::i18n::theirs(&note.summary), px2, 3, room);
        p.text_k(pm, &app, x, top + l1 / 2.0, px1, subc, 0);
        p.text_k(pm, &sum, x, top + l1 + l2 / 2.0, px2, text, 3);
    }
}

// ── music ──

/// a picture filling a rounded box (cut to fit), from the song's cover
pub(crate) fn cover(pm: &mut PixmapMut, art: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32) {
    let k = (w / art.width() as f32).max(h / art.height() as f32);
    let (dx, dy) = (x + (w - art.width() as f32 * k) / 2.0, y + (h - art.height() as f32 * k) / 2.0);
    let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) else { return };
    crate::faces::round_mask(&mut mask, x, y, w, h, r.min(w / 2.0).min(h / 2.0));
    pm.draw_pixmap(0, 0, art.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), Some(&mask));
}

fn stamp2(sec: f64) -> String { let t = sec.max(0.0) as u64; format!("{:02}:{:02}", t / 60, t % 60) }

/// the sound's bars, `count` of them from what cava sent (`still`: a made-up curve when it's quiet)
fn levels_for(levels: &[f32], count: usize, still: bool) -> Vec<f32> {
    let quiet = levels.is_empty() || levels.iter().all(|x| *x < 0.01);
    (0..count).map(|i| {
        if quiet { return if still { 0.25 + 0.5 * (i as f32 / 3.0).sin().abs() } else { 0.0 }; }
        let pos = i as f32 / (count.max(2) - 1) as f32 * (levels.len() - 1) as f32;
        let (a, b) = (pos.floor() as usize, (pos.floor() as usize + 1).min(levels.len() - 1));
        levels[a] + (levels[b] - levels[a]) * (pos - a as f32)
    }).collect()
}

/// what the visualiser looks like (CavaBars's settings)
pub(crate) struct Vis { pub continuous: bool, pub mirror: bool, pub flip: bool, pub bars: usize, pub spacing: f32, pub min_bar: f32, pub min_len: f32, pub round: f32, pub scale_y: f32, pub fade: bool, pub dynamic: bool, pub fill: f32, pub col: Color, pub col2: Color,
    /// the Dots look: a grid of dots, each column lit as high as its level
    pub dots: bool }

/// a bar as it's drawn: its box (px), how round its ends are, its colour
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Bar { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub r: f32, pub col: Color }
impl Bar {
    /// the whole pixels it touches: left, top, right, bottom (inside a canvas cw × ch)
    fn px(&self, cw: i32, ch: i32) -> [i32; 4] { [(self.x.floor() as i32).clamp(0, cw), (self.y.floor() as i32).clamp(0, ch), ((self.x + self.w).ceil() as i32).clamp(0, cw), ((self.y + self.h).ceil() as i32).clamp(0, ch)] }
}
fn join(a: [i32; 4], b: [i32; 4]) -> [i32; 4] { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }
fn meet(a: [i32; 4], b: [i32; 4]) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }

/// A bar onto pixels that are clear (its own box of whole pixels, all of it written: no reading
/// what's there, no blending), the very pixels Painter::pill_plain gives. A bar is straight along
/// most of its length: those rows (or, lying down, the middle of each row) are copied in whole,
/// and only the few pixels of its round ends are worked out one by one. pill_plain works out each
/// pixel of a soft edge, a bar's whole length of them: 1.4 ms for 140 long bars, this 0.2 ms.
/// (false: a look it doesn't do, the Cyberpunk cut corners; pill_plain then)
fn bar_write(canvas: &mut [u8], cw: i32, ch: i32, b: &Bar) -> bool {
    let lk = crate::draw::look();
    if lk.chamfer { return false; }
    let [x0, y0, x1, y1] = b.px(cw, ch);
    if x0 >= x1 || y0 >= y1 { return true; }
    let stride = cw as usize * 4;
    let cp = b.col.premultiply().to_color_u8();
    let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
    if !(b.w > 0.0 && b.h > 0.0) || src[3] == 0 { for y in y0..y1 { canvas[y as usize * stride + x0 as usize * 4..y as usize * stride + x1 as usize * 4].fill(0); } return true; }
    let (hx, hy) = (b.w / 2.0, b.h / 2.0);
    let (mx, my) = (b.x + hx, b.y + hy);
    let r = crate::draw::corner_now(b.r, b.w, b.h);
    let sn = crate::draw::smooth_corner(r, hx.min(hy), lk.smooth);
    // (how far a corner reaches along a side, and a pixel more: past that an edge is straight)
    let cz = sn.0.max(r) + 1.0;
    let part = |d: f32| -> [u8; 4] {
        let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        if cov >= 255 { src } else { [(src[0] as u32 * cov / 255) as u8, (src[1] as u32 * cov / 255) as u8, (src[2] as u32 * cov / 255) as u8, (src[3] as u32 * cov / 255) as u8] }
    };
    // a straight row: across it only the two sides' soft pixels differ
    // (worked out as pill_plain does, with the same sums: a rounding apart is a shade apart)
    let row: Vec<u8> = (x0..x1).flat_map(|px| part(crate::draw::box_sdf(px as f32 + 0.5, my, mx, my, hx, hy, r, false, sn))).collect();
    // (the columns clear of both ends' corners)
    let (ml, mr) = ((((mx - (hx - cz)).ceil() as i32).clamp(x0, x1)), (((mx + (hx - cz)).floor() as i32).clamp(x0, x1)));
    // (the rows clear of both ends, one stretch of them, come first: a bar is nearly all such rows)
    let straight = |py: i32| ((py as f32 + 0.5) - my).abs() <= hy - cz;
    let (mut na, mut nz) = (y0, y1);
    while na < y1 && !straight(na) { na += 1; }
    while nz > na && !straight(nz - 1) { nz -= 1; }
    let n = row.len();
    for py in na..nz {
        let at = py as usize * stride + x0 as usize * 4;
        canvas[at..at + n].copy_from_slice(&row);
    }
    for py in (y0..na).chain(nz..y1) {
        let yc = py as f32 + 0.5;
        let line = &mut canvas[py as usize * stride + x0 as usize * 4..py as usize * stride + x1 as usize * 4];
        // a row through the corners: its ends pixel by pixel, between them one colour
        let (a, z) = if ml < mr { (ml, mr) } else { (x1, x1) };
        for px in (x0..a).chain(z..x1) {
            let d = crate::draw::box_sdf(px as f32 + 0.5, yc, mx, my, hx, hy, r, false, sn);
            let k = (px - x0) as usize * 4;
            line[k..k + 4].copy_from_slice(&part(d));
        }
        if ml < mr {
            let c = part(crate::draw::box_sdf(mx, yc, mx, my, hx, hy, r, false, sn));
            for d in line[(ml - x0) as usize * 4..(mr - x0) as usize * 4].chunks_exact_mut(4) { d.copy_from_slice(&c); }
        }
    }
    true
}
/// `old` cleared where `new` doesn't cover it (whole pixels: left, top, right, bottom)
fn clear_outside(canvas: &mut [u8], cw: i32, old: [i32; 4], new: [i32; 4]) {
    let stride = cw as usize * 4;
    for y in old[1]..old[3] {
        let line = &mut canvas[y as usize * stride..(y as usize + 1) * stride];
        if y < new[1] || y >= new[3] || new[0] >= new[2] { line[old[0] as usize * 4..old[2] as usize * 4].fill(0); continue; }
        if old[0] < new[0] { line[old[0] as usize * 4..new[0].min(old[2]) as usize * 4].fill(0); }
        if new[2] < old[2] { line[new[2].max(old[0]) as usize * 4..old[2] as usize * 4].fill(0); }
    }
}

/// the bars for these levels in a box (the visualiser's Bars look)
#[allow(clippy::too_many_arguments)]
pub(crate) fn bars_of(x: f32, y: f32, w: f32, h: f32, levels: &[f32], still: bool, v: &Vis, opacity: f32) -> Vec<Bar> {
    if v.dots { return dots_of(x, y, w, h, levels, still, v, opacity); }
    let count = if v.bars > 0 { v.bars } else { (((w + v.spacing) / (v.min_bar + v.spacing)).floor() as usize).clamp(4, 160) };
    let vals = levels_for(levels, count, still);
    let mix = |t: f32| Color::from_rgba(v.col.red() + (v.col2.red() - v.col.red()) * t, v.col.green() + (v.col2.green() - v.col.green()) * t, v.col.blue() + (v.col2.blue() - v.col.blue()) * t, 1.0).unwrap_or(v.col);
    let bw = ((w - v.spacing * (count - 1) as f32) / count as f32).max(1.0);
    vals.iter().enumerate().map(|(i, val)| {
        let bh = (val * h * 0.96 * v.scale_y).min(h).max(v.min_len);
        let edge = i.min(count - 1 - i) as f32 / (count as f32 / 2.0).max(1.0);
        let a = (if v.dynamic { 0.3 + 0.7 * val } else { 1.0 }) * (if v.fade { 0.35 + 0.65 * (edge * 1.6).min(1.0) } else { 1.0 }) * opacity;
        let bx = x + i as f32 * (bw + v.spacing);
        let by = if v.mirror { y + (h - bh) / 2.0 } else if v.flip { y } else { y + h - bh };
        Bar { x: bx, y: by, w: bw, h: bh, r: (bw / 2.0).min(bh / 2.0) * v.round, col: alpha(mix(if count > 1 { i as f32 / (count - 1) as f32 } else { 0.0 }), a.clamp(0.0, 1.0)) }
    }).collect()
}

/// how many dots of a column of `rows` are lit at level `val` (whole dots; `rest`: the least, the
/// row that's lit in silence)
pub(crate) fn dots_lit(val: f32, rows: usize, rest: usize) -> usize { ((val.clamp(0.0, 1.0) * rows as f32).round() as usize).max(rest).min(rows) }

/// the Dots look: a grid of dots as many as fit (one every dot and gap, both ways), each column lit
/// from where it grows as high as its level. Every dot is there every time, lit or dim, a column
/// after the other: the drawing that only touches what changed (visualizer_bars) keeps each its place
#[allow(clippy::too_many_arguments)]
fn dots_of(x: f32, y: f32, w: f32, h: f32, levels: &[f32], still: bool, v: &Vis, opacity: f32) -> Vec<Bar> {
    let dot = v.min_bar.max(1.0);
    let pitch = (dot + v.spacing).round().max(dot.ceil() + 1.0);
    let fit = |room: f32| (((room + pitch - dot) / pitch).floor() as usize).max(1);
    let cols = (if v.bars > 0 { v.bars.min(fit(w)) } else { fit(w) }).min(400);
    let rows = fit(h).min(120);
    let (gw, gh) = ((cols - 1) as f32 * pitch + dot, (rows - 1) as f32 * pitch + dot);
    let (x0, y0) = (x + ((w - gw) / 2.0).round(), y + ((h - gh) / 2.0).round());
    let vals = levels_for(levels, cols, still);
    let mix = |t: f32| Color::from_rgba(v.col.red() + (v.col2.red() - v.col.red()) * t, v.col.green() + (v.col2.green() - v.col.green()) * t, v.col.blue() + (v.col2.blue() - v.col.blue()) * t, 1.0).unwrap_or(v.col);
    let rest = if v.min_len > 0.0 { 1 } else { 0 };
    let mut out = Vec::with_capacity(cols * rows);
    for (i, val) in vals.iter().enumerate() {
        let lit = dots_lit(val * v.scale_y, rows, rest);
        let edge = i.min(cols - 1 - i) as f32 / (cols as f32 / 2.0).max(1.0);
        let fade = (if v.fade { 0.35 + 0.65 * (edge * 1.6).min(1.0) } else { 1.0 }) * opacity;
        let col = mix(if cols > 1 { i as f32 / (cols - 1) as f32 } else { 0.0 });
        let on = alpha(col, ((if v.dynamic { 0.3 + 0.7 * val.clamp(0.0, 1.0) } else { 1.0 }) * fade).clamp(0.0, 1.0));
        let off = alpha(col, (0.16 * fade).clamp(0.0, 1.0));
        for j in 0..rows {
            // (`j` counts from the top; lit from the bottom up, the top down, or the middle both ways)
            let is = if v.mirror { let from = (rows - lit) / 2; j >= from && j < from + lit } else if v.flip { j < lit } else { j >= rows - lit };
            out.push(Bar { x: x0 + i as f32 * pitch, y: y0 + j as f32 * pitch, w: dot, h: dot, r: dot / 2.0 * v.round, col: if is { on } else { off } });
        }
    }
    out
}

/// what a Visualiser widget last drew, so the next picture only touches what moved: the bars in
/// each buffer it has drawn into (the compositor hands them back in turn), and the ones on screen
#[derive(Default)]
pub struct VisKeep { key: String, bufs: Vec<(usize, Vec<Bar>)>, shown: Vec<Bar>,
    /// the Wave look: its edge in each buffer and on screen (wave_edge), each column's colour
    wbufs: Vec<(usize, Vec<f32>)>, wshown: Vec<f32>, wcols: Vec<[u8; 4]> }
impl VisKeep {
    /// something else drew into its buffers: nothing known of them any more
    pub fn forget(&mut self) { self.key.clear(); self.bufs.clear(); self.shown.clear(); self.wbufs.clear(); self.wshown.clear(); self.wcols.clear(); }
}

/// the Wave look's edge in a widget w × h px: how far down it is at each pixel column's left side
/// (one more than there are columns), and the line it rises from. The curve cava_bars draws: from
/// one level to the next, level at both
fn wave_edge(w: f32, h: f32, levels: &[f32], v: &Vis) -> Option<(Vec<f32>, f32)> {
    let count = if v.bars > 0 { v.bars } else { (((w + v.spacing) / (v.min_bar + v.spacing)).floor() as usize).clamp(4, 160) };
    let vals = levels_for(levels, count, false);
    let n = vals.len();
    if n < 2 || !(w >= 1.0 && h >= 1.0) { return None; }
    let step = w / (n - 1) as f32;
    let mid = if v.mirror { h / 2.0 } else if v.flip { 0.0 } else { h };
    let amp = (if v.mirror { h / 2.0 * 0.95 } else { h * 0.92 }) * v.scale_y;
    let dir = if v.flip && !v.mirror { -1.0 } else { 1.0 };
    let top = |i: usize| mid - dir * (vals[i] * amp).max(v.min_len).min(if v.mirror { h / 2.0 } else { h });
    Some(((0..=w.ceil() as usize).map(|k| {
        let at = (k as f32).min(w) / step;
        let seg = (at.floor() as usize).min(n - 2);
        let u = (at - seg as f32).clamp(0.0, 1.0);
        // (how far along the curve this column is: the curve's x is t³ − 1.5t² + 1.5t of the way)
        let mut t = u;
        for _ in 0..6 { t -= (t * t * t - 1.5 * t * t + 1.5 * t - u) / (3.0 * t * t - 3.0 * t + 1.5); }
        top(seg) + (top(seg + 1) - top(seg)) * (t * t * (3.0 - 2.0 * t))
    }).collect(), mid))
}
/// how much of pixel row `py` lies below an edge that runs from `a` to `b` (px down) across it
fn below(a: f32, b: f32, py: f32) -> f32 {
    // (wholly above it, wholly below it: said outright; worked out, a nearly level edge far away
    // came to 0.998 of a pixel, a shade off)
    if py + 1.0 <= a.min(b) { return 0.0; }
    if py >= a.max(b) { return 1.0; }
    if (b - a).abs() < 1e-2 { return (py + 1.0 - (a + b) / 2.0).clamp(0.0, 1.0); }
    let g = |v: f32| { let d = (v - py).clamp(0.0, 1.0); (v - py).min(0.0) + d - d * d / 2.0 };
    ((g(b) - g(a)) / (b - a)).clamp(0.0, 1.0)
}

/// The Visualiser widget's Wave look straight into its buffer, upright or turned by quarter turns,
/// as visualizer_bars does the bars: each pixel column only where its edge moved. Returns the
/// boxes that differ from what's on screen (None: all of it).
/// (filled whole as one shape it took 5 ms a frame for a big one, 16 ms turned)
#[allow(clippy::too_many_arguments)]
pub fn visualizer_wave(p: &Painter, canvas: &mut [u8], pw: u32, ph: u32, s: f32, o: &serde_json::Value, levels: &[f32], own: (f32, f32), quarter: u8, opacity: f32, keep: &mut VisKeep) -> Option<Vec<[i32; 4]>> {
    let v = vis_of(p, o, s, true);
    let Some((tops, mid)) = wave_edge(own.0, own.1, levels, &v) else { canvas.fill(0); keep.forget(); return None };
    let (wn, hn) = (tops.len() as i32 - 1, own.1.ceil() as i32);
    let q = quarter % 4;
    // each column's colour: across the widget from one colour to the other, fainter at the ends
    let (ea, fa) = ((if v.fade { 0.25 } else { v.fill }) * opacity, v.fill * opacity);
    let cols: Vec<[u8; 4]> = (0..wn).map(|x| {
        let t = ((x as f32 + 0.5) / own.0).clamp(0.0, 1.0);
        let c = |a: f32, b: f32| a + (b - a) * t;
        let a = (if t < 0.5 { ea + (fa - ea) * t * 2.0 } else { fa + (ea - fa) * (t - 0.5) * 2.0 }).clamp(0.0, 1.0);
        [c(v.col.red(), v.col2.red()), c(v.col.green(), v.col2.green()), c(v.col.blue(), v.col2.blue()), 1.0].map(|k| (k * a * 255.0 + 0.5) as u8)
    }).collect();
    let key = format!("wave/{pw}x{ph}/{q}/{wn}x{hn}/{mid}/{}", v.mirror);
    if keep.key != key || keep.wcols != cols { keep.forget(); keep.key = key; keep.wcols = cols.clone(); }
    let ptr = canvas.as_ptr() as usize;
    let held: Vec<f32> = match keep.wbufs.iter().position(|b| b.0 == ptr) { Some(k) => keep.wbufs.remove(k).1, None => { canvas.fill(0); vec![mid; tops.len()] } };
    // where a pixel of the widget upright is in the buffer (turned about its middle)
    let (bw, bh) = if q % 2 == 1 { (hn, wn) } else { (wn, hn) };
    let (ox, oy) = ((pw as i32 - bw) / 2, (ph as i32 - bh) / 2);
    let (cw, ch) = (pw as i32, ph as i32);
    let at = |x: i32, y: i32| -> Option<usize> {
        let (bx, by) = match q { 1 => (hn - 1 - y, x), 2 => (wn - 1 - x, hn - 1 - y), 3 => (y, wn - 1 - x), _ => (x, y) };
        let (bx, by) = (bx + ox, by + oy);
        (bx >= 0 && by >= 0 && bx < cw && by < ch).then(|| (by as usize * cw as usize + bx as usize) * 4)
    };
    // the rows of a column between two edges: where its top went, and mirrored, its bottom too
    let spans = |a0: f32, b0: f32, a1: f32, b1: f32| -> [(i32, i32); 2] {
        let (lo, hi) = (a0.min(b0).min(a1).min(b1), a0.max(b0).max(a1).max(b1));
        let cut = |l: f32, h: f32| ((l.floor() as i32 - 1).clamp(0, hn), (h.ceil() as i32 + 1).clamp(0, hn));
        [cut(lo, hi), if v.mirror { cut(2.0 * mid - hi, 2.0 * mid - lo) } else { (0, 0) }]
    };
    for x in 0..wn as usize {
        let (ta, tb) = (tops[x], tops[x + 1]);
        if held[x] == ta && held[x + 1] == tb { continue; }
        let (oa, ob) = if v.mirror { (2.0 * mid - ta, 2.0 * mid - tb) } else { (mid, mid) };
        let c = cols[x];
        for (y0, y1) in spans(held[x], held[x + 1], ta, tb) {
            for y in y0..y1 {
                let Some(k) = at(x as i32, y) else { continue };
                let cov = (below(ta, tb, y as f32) - below(oa, ob, y as f32)).abs();
                let px = if cov >= 0.999 { c } else if cov <= 0.001 { [0; 4] } else { c.map(|k| (k as f32 * cov + 0.5) as u8) };
                canvas[k..k + 4].copy_from_slice(&px);
            }
        }
    }
    // what differs from the screen's picture: a box for every 64 columns (two, mirrored)
    let out = if keep.wshown.len() != tops.len() { None } else {
        let mut l: Vec<[i32; 4]> = Vec::new();
        for x0 in (0..wn).step_by(64) {
            let x1 = (x0 + 64).min(wn);
            let mut bx: [Option<(i32, i32)>; 2] = [None, None];
            for x in x0 as usize..x1 as usize {
                if keep.wshown[x] == tops[x] && keep.wshown[x + 1] == tops[x + 1] { continue; }
                for (k, (y0, y1)) in spans(keep.wshown[x], keep.wshown[x + 1], tops[x], tops[x + 1]).into_iter().enumerate() {
                    if y1 > y0 { bx[k] = Some(bx[k].map_or((y0, y1), |b| (b.0.min(y0), b.1.max(y1)))); }
                }
            }
            for (y0, y1) in bx.into_iter().flatten() {
                let r = match q { 1 => [hn - y1, x0, hn - y0, x1], 2 => [wn - x1, hn - y1, wn - x0, hn - y0], 3 => [y0, wn - x1, y1, wn - x0], _ => [x0, y0, x1, y1] };
                let r = [(r[0] + ox).clamp(0, cw), (r[1] + oy).clamp(0, ch), (r[2] + ox).clamp(0, cw), (r[3] + oy).clamp(0, ch)];
                if r[2] > r[0] && r[3] > r[1] { l.push([r[0], r[1], r[2] - r[0], r[3] - r[1]]); }
            }
        }
        Some(l)
    };
    keep.wbufs.push((ptr, tops.clone()));
    if keep.wbufs.len() > 3 { keep.wbufs.remove(0); }
    keep.wshown = tops;
    out
}

/// a bar's outline as a shape (for one drawn turned)
fn pill_shape(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = crate::draw::corner_now(r, w, h).min(w / 2.0).min(h / 2.0);
    if r < 0.3 { return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?)); }
    let k = r * 0.447_715_25;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y); pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// A Visualiser widget turned by any angle (`rot` degrees about the middle of its buffer): each
/// bar, or the wave, drawn turned as a shape. It was drawn upright into a picture of its own, and
/// that picture resampled turned: 12 to 16 ms for a big one, most of it the resampling
#[allow(clippy::too_many_arguments)]
pub fn visualizer_turned(p: &Painter, pm: &mut PixmapMut, s: f32, o: &serde_json::Value, levels: &[f32], own: (f32, f32), rot: f32, opacity: f32, face: &str) {
    let continuous = face == "continuous";
    let v = vis_as(p, o, s, face);
    let (pw, ph) = (pm.width() as f32, pm.height() as f32);
    let t = Transform::from_translate((pw - own.0) / 2.0, (ph - own.1) / 2.0).post_concat(Transform::from_rotate_at(rot, pw / 2.0, ph / 2.0));
    if continuous { cava_wave(pm, 0.0, 0.0, own.0, own.1, levels, false, &v, opacity, None, t); return; }
    let cut = crate::draw::look().chamfer;
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (sin, cos) = rot.to_radians().sin_cos();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    for b in bars_of(0.0, 0.0, own.0, own.1, levels, false, &v, opacity) {
        if !cut {
            // (its middle through the turn; its own two directions in the buffer)
            let (dx, dy) = (b.x + b.w / 2.0 - own.0 / 2.0, b.y + b.h / 2.0 - own.1 / 2.0);
            bar_turned(pm.data_mut(), cw, ch, (pw / 2.0 + dx * cos - dy * sin, ph / 2.0 + dx * sin + dy * cos), (cos, sin), &b);
            continue;
        }
        paint.set_color(b.col);
        if let Some(path) = pill_shape(b.x, b.y, b.w, b.h, b.r) { pm.fill_path(&path, &paint, FillRule::Winding, t, None); }
    }
}

/// A bar turned by any angle, its middle at `mid` and its width running along `along` (a unit
/// direction): row by row, only the pixels of its soft edge worked out, what's between them filled.
/// (as a shape for the library to fill, 140 long bars took 9 ms; this way 1 to 2)
fn bar_turned(canvas: &mut [u8], cw: i32, ch: i32, mid: (f32, f32), along: (f32, f32), b: &Bar) {
    if !(b.w > 0.0 && b.h > 0.0) { return; }
    let cp = b.col.premultiply().to_color_u8();
    let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
    let sa = src[3] as u32;
    if sa == 0 { return; }
    let (hx, hy) = (b.w / 2.0, b.h / 2.0);
    let r = crate::draw::corner_now(b.r, b.w, b.h).min(hx).min(hy);
    let (ux, uy) = along;
    // (how far inside or outside its edge a point is: < 0 inside)
    let dist = |px: f32, py: f32| -> f32 {
        let (dx, dy) = (px - mid.0, py - mid.1);
        let (qx, qy) = ((dx * ux + dy * uy).abs() - (hx - r), (dy * ux - dx * uy).abs() - (hy - r));
        let (ox, oy) = (qx.max(0.0), qy.max(0.0));
        (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
    };
    let blend = |d: &mut [u8], cov: u32| {
        if cov >= 255 && d[3] == 0 { d.copy_from_slice(&src); return; }
        let a = sa * cov / 255;
        for k in 0..4 { d[k] = ((src[k] as u32 * cov / 255) + (d[k] as u32 * (255 - a) + 127) / 255).min(255) as u8; }
    };
    // its four corners, in turn
    let corners: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, c): (f32, f32)| (mid.0 + a * hx * ux - c * hy * uy, mid.1 + a * hx * uy + c * hy * ux));
    let (top, bottom) = (corners.iter().map(|c| c.1).fold(f32::MAX, f32::min), corners.iter().map(|c| c.1).fold(f32::MIN, f32::max));
    let stride = cw as usize * 4;
    for py in (top.floor() as i32).max(0)..(bottom.ceil() as i32).min(ch) {
        // how far left and right it reaches in this row of pixels (each side cut to the row)
        let (y0, y1) = (py as f32, py as f32 + 1.0);
        let (mut l, mut rr) = (f32::MAX, f32::MIN);
        for k in 0..4 {
            let (p, q) = (corners[k], corners[(k + 1) % 4]);
            if p.1.max(q.1) < y0 || p.1.min(q.1) > y1 { continue; }
            for y in [y0.max(p.1.min(q.1)), y1.min(p.1.max(q.1))] {
                let x = if (q.1 - p.1).abs() < 1e-6 { p.0 } else { p.0 + (q.0 - p.0) * (y - p.1) / (q.1 - p.1) };
                l = l.min(x.min(if (q.1 - p.1).abs() < 1e-6 { q.0 } else { x }));
                rr = rr.max(x.max(if (q.1 - p.1).abs() < 1e-6 { q.0 } else { x }));
            }
        }
        if l > rr { continue; }
        let (x0, x1) = ((l.floor() as i32 - 1).max(0), (rr.ceil() as i32 + 1).min(cw));
        if x0 >= x1 { continue; }
        let row = &mut canvas[py as usize * stride..(py as usize + 1) * stride];
        let yc = py as f32 + 0.5;
        // from the left until a pixel is wholly in, the same from the right; between them, solid
        let mut a = x0;
        while a < x1 {
            let d = dist(a as f32 + 0.5, yc);
            if d <= -0.5 { break; }
            let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            if cov > 0 { blend(&mut row[a as usize * 4..a as usize * 4 + 4], cov); }
            a += 1;
        }
        let mut z = x1 - 1;
        while z >= a {
            let d = dist(z as f32 + 0.5, yc);
            if d <= -0.5 { break; }
            let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            if cov > 0 { blend(&mut row[z as usize * 4..z as usize * 4 + 4], cov); }
            z -= 1;
        }
        if a <= z { for d in row[a as usize * 4..(z as usize + 1) * 4].chunks_exact_mut(4) { blend(d, 255); } }
    }
}

/// The Visualiser widget's bars straight into its buffer (`canvas`, pw × ph), turned by `quarter`
/// quarter turns clockwise about its middle (`own`: its size upright, px): only the bars that
/// changed are cleared and drawn again, and only they are said to have changed. Returns the boxes
/// that differ from what's on screen (None: all of it).
/// It was painted whole every time, then, when turned, the whole picture resampled to turn it:
/// 13 ms a frame for a big one, so 120 frames a second came out as 30, with the shell busy 40 %
/// of the time and the compositor given 4 MB to take in for every one.
#[allow(clippy::too_many_arguments)]
pub fn visualizer_bars(p: &Painter, canvas: &mut [u8], pw: u32, ph: u32, s: f32, o: &serde_json::Value, levels: &[f32], own: (f32, f32), quarter: u8, opacity: f32, keep: &mut VisKeep) -> Option<Vec<[i32; 4]>> {
    visualizer_bars_as(p, canvas, pw, ph, s, o, levels, own, quarter, opacity, keep, "bars")
}
/// as visualizer_bars, for any look made of bars or dots (`face`: "bars", "mirror", "dots")
#[allow(clippy::too_many_arguments)]
pub fn visualizer_bars_as(p: &Painter, canvas: &mut [u8], pw: u32, ph: u32, s: f32, o: &serde_json::Value, levels: &[f32], own: (f32, f32), quarter: u8, opacity: f32, keep: &mut VisKeep, face: &str) -> Option<Vec<[i32; 4]>> {
    let v = vis_as(p, o, s, face);
    let (cx, cy) = (pw as f32 / 2.0, ph as f32 / 2.0);
    let bars: Vec<Bar> = bars_of(0.0, 0.0, own.0, own.1, levels, false, &v, opacity).into_iter().map(|b| {
        // (its middle from the widget's middle, turned; its sides swapped by a quarter turn)
        // (upright: only moved to the box's middle, no sums that could shift it by a hair)
        if quarter % 4 == 0 { return Bar { x: b.x + (pw as f32 - own.0) / 2.0, y: b.y + (ph as f32 - own.1) / 2.0, ..b }; }
        let (dx, dy) = (b.x + b.w / 2.0 - own.0 / 2.0, b.y + b.h / 2.0 - own.1 / 2.0);
        let (mx, my, w, h) = match quarter % 4 { 1 => (-dy, dx, b.h, b.w), 2 => (-dx, -dy, b.w, b.h), 3 => (dy, -dx, b.h, b.w), _ => (dx, dy, b.w, b.h) };
        Bar { x: cx + mx - w / 2.0, y: cy + my - h / 2.0, w, h, ..b }
    }).collect();
    let (cw, ch) = (pw as i32, ph as i32);
    let n = bars.len();
    let key = format!("{pw}x{ph}/{quarter}/{n}/{face}");
    if keep.key != key { keep.forget(); keep.key = key; }
    // what this buffer holds (drawn into before: its bars then; else nothing, cleared)
    let ptr = canvas.as_ptr() as usize;
    let at = keep.bufs.iter().position(|b| b.0 == ptr && b.1.len() == n);
    let mut held: Vec<Bar> = match at { Some(k) => keep.bufs.remove(k).1, None => { keep.bufs.retain(|b| b.0 != ptr); canvas.fill(0); Vec::new() } };
    // (each bar keeps its lane, only its length changes; the lanes moved (a setting): from nothing)
    if !held.iter().zip(&bars).all(|(a, b)| (a.x == b.x && a.w == b.w) || (a.y == b.y && a.h == b.h)) { canvas.fill(0); held.clear(); }
    // bars a gap apart share no pixel: each one's own pixels are written whole (bar_write), what
    // it no longer covers cleared. With no gap two can meet in a pixel column, and are blended
    // in as before
    let apart = bars.windows(2).all(|p| !meet(p[0].px(cw, ch), p[1].px(cw, ch))) && !crate::draw::look().chamfer;
    if apart {
        let moved: Vec<usize> = (0..n).filter(|&i| held.get(i) != Some(&bars[i])).collect();
        for &i in &moved { if let Some(h) = held.get(i) { clear_outside(canvas, cw, h.px(cw, ch), bars[i].px(cw, ch)); } }
        for &i in &moved { bar_write(canvas, cw, ch, &bars[i]); }
    } else {
    // the bars to draw again: the changed ones, and any other a changed one's box reaches into
    // (bars with no gap between them share a pixel column: clearing one's would cut the next)
    let mut dirty: Vec<Option<[i32; 4]>> = (0..n).map(|i| match held.get(i) { Some(h) if *h == bars[i] => None, Some(h) => Some(join(h.px(cw, ch), bars[i].px(cw, ch))), None => Some(bars[i].px(cw, ch)) }).collect();
    if !held.is_empty() {
        loop {
            let mut more = false;
            for i in 0..n {
                if dirty[i].is_some() { continue; }
                let mine = bars[i].px(cw, ch);
                if [i.wrapping_sub(1), i + 1].iter().any(|&j| j < n && dirty[j].is_some_and(|d| meet(d, mine))) { dirty[i] = Some(mine); more = true; }
            }
            if !more { break; }
        }
        let stride = cw as usize * 4;
        for d in dirty.iter().flatten() { for y in d[1]..d[3] { canvas[y as usize * stride + d[0] as usize * 4..y as usize * stride + d[2] as usize * 4].fill(0); } }
    }
    if let Some(mut pm) = PixmapMut::from_bytes(canvas, pw, ph) {
        for (i, b) in bars.iter().enumerate() { if dirty[i].is_some() { Painter::pill_plain(&mut pm, b.x, b.y, b.w, b.h, b.r, b.col); } }
    }
    }
    // what differs from the picture on screen: the bars' boxes, eight bars to a box (a box a bar
    // would be 140 of them for the compositor to take in one by one)
    let out = if keep.shown.len() != n { None } else {
        let mut l: Vec<[i32; 4]> = Vec::new();
        // (dots: a few columns of them to a box, some twenty boxes at most)
        let per = if v.dots { (n / 20).max(8) } else { 8 };
        for (k, chunk) in bars.chunks(per).enumerate() {
            let mut bx: Option<[i32; 4]> = None;
            for (j, b) in chunk.iter().enumerate() {
                let was = keep.shown[k * per + j];
                if was != *b { let r = join(was.px(cw, ch), b.px(cw, ch)); bx = Some(bx.map_or(r, |x| join(x, r))); }
            }
            if let Some(r) = bx.filter(|r| r[2] > r[0] && r[3] > r[1]) { l.push([r[0], r[1], r[2] - r[0], r[3] - r[1]]); }
        }
        Some(l)
    };
    keep.bufs.push((ptr, bars.clone()));
    if keep.bufs.len() > 3 { keep.bufs.remove(0); }
    keep.shown = bars;
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cava_bars(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, levels: &[f32], still: bool, v: &Vis, opacity: f32, mask: Option<&tiny_skia::Mask>) {
    if !v.continuous {
        for b in bars_of(x, y, w, h, levels, still, v, opacity) {
            match mask {
                Some(m) => { if let Some(rect) = tiny_skia::Rect::from_xywh(b.x, b.y, b.w, b.h) { let mut paint = Paint::default(); paint.set_color(b.col); pm.fill_rect(rect, &paint, Transform::identity(), Some(m)); } }
                None => Painter::pill_plain(pm, b.x, b.y, b.w, b.h, b.r, b.col),
            }
        }
        return;
    }
    cava_wave(pm, x, y, w, h, levels, still, v, opacity, mask, Transform::identity());
}
/// the Wave look as one filled shape, through a transform (the widget turned)
#[allow(clippy::too_many_arguments)]
fn cava_wave(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, levels: &[f32], still: bool, v: &Vis, opacity: f32, mask: Option<&tiny_skia::Mask>, turn: Transform) {
    let count = if v.bars > 0 { v.bars } else { (((w + v.spacing) / (v.min_bar + v.spacing)).floor() as usize).clamp(4, 160) };
    let vals = levels_for(levels, count, still);
    let mix = |t: f32| Color::from_rgba(v.col.red() + (v.col2.red() - v.col.red()) * t, v.col.green() + (v.col2.green() - v.col.green()) * t, v.col.blue() + (v.col2.blue() - v.col.blue()) * t, 1.0).unwrap_or(v.col);
    let n = vals.len();
    if n < 2 { return; }
    let step = w / (n - 1) as f32;
    let mid = if v.mirror { y + h / 2.0 } else if v.flip { y } else { y + h };
    let amp = (if v.mirror { h / 2.0 * 0.95 } else { h * 0.92 }) * v.scale_y;
    let dir = if v.flip && !v.mirror { -1.0 } else { 1.0 };
    let top = |i: usize| mid - dir * (vals[i] * amp).max(v.min_len).min(if v.mirror { h / 2.0 } else { h });
    let mut pb = PathBuilder::new();
    pb.move_to(x, mid);
    pb.line_to(x, top(0));
    for i in 1..n { let mx = x + (i as f32 - 0.5) * step; pb.cubic_to(mx, top(i - 1), mx, top(i), x + i as f32 * step, top(i)); }
    if v.mirror {
        let low = |i: usize| mid + (mid - top(i));
        pb.line_to(x + w, low(n - 1));
        for i in (0..n - 1).rev() { let mx = x + (i as f32 + 0.5) * step; pb.cubic_to(mx, low(i + 1), mx, low(i), x + i as f32 * step, low(i)); }
    } else { pb.line_to(x + w, mid); }
    pb.close();
    let Some(path) = pb.finish() else { return };
    let edge_a = if v.fade { 0.25 } else { v.fill };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.shader = tiny_skia::LinearGradient::new((x, y).into(), (x + w, y).into(), vec![
        tiny_skia::GradientStop::new(0.0, alpha(v.col, edge_a * opacity)), tiny_skia::GradientStop::new(0.5, alpha(mix(0.5), v.fill * opacity)), tiny_skia::GradientStop::new(1.0, alpha(v.col2, edge_a * opacity))],
        tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(tiny_skia::Shader::SolidColor(v.col));
    pm.fill_path(&path, &paint, FillRule::Winding, turn, mask);
}

/// the sound as bars or as one flowing shape, with all its settings (the Visualiser widget)
pub fn visualizer(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, face: &str) {
    let v = vis_as(p, n.o, s, face);
    cava_bars(pm, 0.0, 0.0, w, h, n.levels, n.editing, &v, 1.0, None);
}
/// a Visualiser widget's look, from its settings
pub(crate) fn vis_of(p: &Painter, o: &serde_json::Value, s: f32, continuous: bool) -> Vis { vis_as(p, o, s, if continuous { "continuous" } else { "bars" }) }
/// where each look starts before any of its settings is touched: the bars' width, the gap between
/// them, whether they fade towards the edges, whether quiet ones are dimmer. Mirror: the Bars
/// growing from the middle, 6 wide and 6 apart; Dots: dots 7 across, one every 13
pub(crate) fn vis_start(face: &str) -> (f64, f64, bool, bool) {
    match face { "mirror" => (6.0, 6.0, true, true), "dots" => (7.0, 6.0, false, false), _ => (6.0, 4.0, true, true) }
}
/// as vis_of, for the look `face` ("bars", "continuous", "mirror", "dots")
pub(crate) fn vis_as(p: &Painter, o: &serde_json::Value, s: f32, face: &str) -> Vis {
    let continuous = face == "continuous";
    let (width0, gap0, fade0, dim0) = vis_start(face);
    let num = |k: &str, d: f64| opt_num(o, k, d) as f32;
    let anchor = match o["anchor"].as_str() { Some(a) => a, None => if face == "mirror" || opt_on(o, "mirror", false) { "middle" } else { "bottom" } };
    let col = opt_col(p, o, "barColor", p.colors.accent);
    let bars = num("barCount", if continuous { 64.0 } else { 0.0 }).max(0.0) as usize;
    Vis { continuous, mirror: anchor == "middle", flip: anchor == "top", bars: if continuous && bars == 0 { 64 } else { bars }, spacing: num("barSpacing", gap0) * s, min_bar: num("barWidth", width0).max(1.0) * s,
        min_len: num("restHeight", 3.0) * s, round: num("roundness", 1.0).clamp(0.0, 1.0), scale_y: num("heightScale", 1.0), fade: opt_on(o, "edgeFade", fade0), dynamic: opt_on(o, "dynamicOpacity", dim0),
        fill: num("fillOpacity", 0.9).clamp(0.0, 1.0), col, col2: opt_col(p, o, "barColor2", col), dots: face == "dots" }
}

/// the player as a card: the cover, the song, the line to seek on and the three keys (MusicFull)
pub fn music_full(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> crate::faces::Buttons {
    use crate::faces::{NEXT, PLAY, PREV};
    let mut out = Vec::new();
    let base = crate::draw::theme_corner(80.0, 14.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let corner = crate::faces::plate_r(n.o, base, w / s, h / s) * s;
    let m = n.media;
    let has = !m.title.is_empty();
    let band = |part: f32, lo: f32, hi: f32| (h * part).clamp(lo * s, hi * s);
    let (pad, gap, key, tpx, spx) = (band(0.12, 6.0, 24.0), band(0.08, 4.0, 20.0), band(0.24, 18.0, 56.0), band(0.14, 10.0, 24.0), band(0.1, 8.0, 16.0));
    let lh_ = h / s;
    let (room_artist, room_time) = (lh_ >= 62.0, lh_ >= 80.0);
    let room_cover = room_artist && w / s >= 175.0;
    let (text, subc, accent) = (p.colors.text, sub(p), p.colors.accent);
    // (the sound's bars behind it all, faint, cut to the card)
    if lh_ >= 52.0 && opt_on(n.o, "showBars", true) {
        if let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) {
            crate::faces::round_mask(&mut mask, 0.0, 0.0, w, h, corner.min(w / 2.0).min(h / 2.0));
            let bh = (h * 0.55).max(20.0 * s) * 0.55;
            let v = Vis { continuous: opt_on(n.o, "continuous", false), mirror: false, flip: false, bars: if opt_on(n.o, "continuous", false) { 48 } else { 0 }, spacing: 4.0 * s, min_bar: 6.0 * s, min_len: 3.0 * s, round: 1.0, scale_y: 1.0,
                fade: true, dynamic: true, fill: 0.9, col: accent, col2: accent, dots: false };
            cava_bars(pm, 0.0, h - bh, w, bh, if m.playing || crate::cava::sinking() { n.levels } else { &[] }, false, &v, 0.2, Some(&mask));
        }
    }
    // (square-ish or tall: stacked, the cover on top, the words, the bar and the keys under it,
    // all centred)
    if w / h < 1.6 { return music_full_tall(p, pm, w, h, s, n, out); }
    let (ix, iy, iw, ih) = (pad, pad, w - 2.0 * pad, h - 2.0 * pad);
    let mut x = ix;
    if room_cover {
        let c = ih.min(200.0 * s);
        let cy = iy + (ih - c) / 2.0;
        let r = crate::draw::theme_corner(c / s, 8.0) * s;
        match n.art.filter(|_| has) {
            Some(a) => cover(pm, a, x, cy, c, c, r, 1.0),
            None => { crate::draw::exact(|| Painter::pill(pm, x, cy, c, c, r, p.colors.soft)); icon(p, pm, "music_note", x + c / 2.0, cy + c / 2.0, c * 0.38, subc, false); }
        }
        x += c + gap;
    }
    let cw = ix + iw - x;
    let title = elide(p, if has { &m.title } else { "Nothing playing" }, tpx, 3, cw);
    let tl = lh(p, tpx, 3);
    p.text_k(pm, &title, x, iy + tl / 2.0, tpx, text, 3);
    let mut y = iy + tl;
    if has && room_artist {
        y += (gap / 5.0).max(s);
        let al = lh(p, spx, 0);
        let artist = elide(p, if m.artist.is_empty() { "Unknown artist" } else { &m.artist }, spx, 0, cw);
        p.text_k(pm, &artist, x, y + al / 2.0, spx, subc, 0);
        y += al;
    }
    let keys_top = iy + ih - key;
    if room_time && has { seek_row(p, pm, n, x, cw, (y + keys_top) / 2.0, spx, gap, s, &mut out); }
    let ksp = (gap / 2.0).max(2.0 * s);
    for (i, (glyph, id)) in [("skip_previous", PREV), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY), ("skip_next", NEXT)].into_iter().enumerate() {
        let kx = x + i as f32 * (key + ksp);
        let hov = n.hover == Some(id);
        Painter::pill(pm, kx, keys_top, key, key, rnd((key / 5.0).max(4.0 * s)), if hov { rgb(p, "surface_container_high", (40, 40, 40), 1.0) } else { p.colors.soft });
        icon(p, pm, glyph, kx + key / 2.0, keys_top + key / 2.0, (key / 2.0).max(12.0 * s), if id == PLAY { if hov { accent } else { text } } else if hov { text } else { subc }, true);
        out.push((kx / s, keys_top / s, key / s, key / s, id));
    }
    out
}

/// Music → Full when it's square or taller: the cover, the title and artist, the song's place and
/// the keys, one under the other
fn music_full_tall(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, mut out: crate::faces::Buttons) -> crate::faces::Buttons {
    use crate::faces::{NEXT, PLAY, PREV};
    let m = n.media;
    let has = !m.title.is_empty();
    let (text, subc, accent) = (p.colors.text, sub(p), p.colors.accent);
    let d = w.min(h * 1.2);
    let band = |part: f32, lo: f32, hi: f32| (d * part).clamp(lo * s, hi * s);
    let (pad, gap, key, tpx, spx) = (band(0.07, 8.0, 26.0), band(0.04, 4.0, 16.0), band(0.15, 20.0, 60.0), band(0.075, 11.0, 28.0), band(0.052, 9.0, 18.0));
    let (ix, iw) = (pad, w - 2.0 * pad);
    let (tl, al) = (lh(p, tpx, 3), lh(p, spx, 0));
    let time_h = (spx * 1.8).max(18.0 * s);
    // (from the bottom up: the keys, the bar, the artist, the title; the cover in what's left)
    let keys_top = h - pad - key;
    let time_mid = keys_top - gap - time_h / 2.0;
    let artist_mid = time_mid - time_h / 2.0 - gap * 0.5 - al / 2.0;
    let title_mid = artist_mid - al / 2.0 - (gap / 5.0).max(s) - tl / 2.0;
    let text_top = title_mid - tl / 2.0;
    let room = text_top - gap - pad;
    if room >= 40.0 * s {
        let c = room.min(iw);
        let (cx, cy) = ((w - c) / 2.0, pad);
        let r = crate::draw::theme_corner(c / s, 10.0) * s;
        match n.art.filter(|_| has) {
            Some(a) => cover(pm, a, cx, cy, c, c, r, 1.0),
            None => { crate::draw::exact(|| Painter::pill(pm, cx, cy, c, c, r, p.colors.soft)); icon(p, pm, "music_note", cx + c / 2.0, cy + c / 2.0, c * 0.38, subc, false); }
        }
    }
    let centred = |p: &mut Painter, pm: &mut PixmapMut, t: &str, mid: f32, px: f32, k: u8, col: Color| {
        let t = elide(p, t, px, k, iw);
        let tw = p.width_k(&t, px, k);
        p.text_k(pm, &t, (w - tw) / 2.0, mid, px, col, k);
    };
    centred(p, pm, if has { &m.title } else { "Nothing playing" }, title_mid, tpx, 3, text);
    if has { centred(p, pm, if m.artist.is_empty() { "Unknown artist" } else { &m.artist }, artist_mid, spx, 0, subc); }
    if has { seek_row(p, pm, n, ix, iw, time_mid, spx, gap, s, &mut out); }
    let ksp = (gap * 1.5).max(6.0 * s);
    let kx0 = (w - (3.0 * key + 2.0 * ksp)) / 2.0;
    for (i, (glyph, id)) in [("skip_previous", PREV), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY), ("skip_next", NEXT)].into_iter().enumerate() {
        let kx = kx0 + i as f32 * (key + ksp);
        let hov = n.hover == Some(id);
        Painter::pill(pm, kx, keys_top, key, key, rnd((key / 5.0).max(4.0 * s)), if hov { rgb(p, "surface_container_high", (40, 40, 40), 1.0) } else { p.colors.soft });
        icon(p, pm, glyph, kx + key / 2.0, keys_top + key / 2.0, (key / 2.0).max(12.0 * s), if id == PLAY { if hov { accent } else { text } } else if hov { text } else { subc }, true);
        out.push((kx / s, keys_top / s, key / s, key / s, id));
    }
    out
}

/// the song's place: its time, the bar (a wave while it plays) and its length, across `cw` from
/// `x` around `mid` (pressed or dragged: SEEK)
#[allow(clippy::too_many_arguments)]
fn seek_row(p: &mut Painter, pm: &mut PixmapMut, n: &Now, x: f32, cw: f32, mid: f32, spx: f32, gap: f32, s: f32, out: &mut crate::faces::Buttons) {
    use crate::faces::SEEK;
    let m = n.media;
    let (subc, accent) = (sub(p), p.colors.accent);
        let px = (spx * 0.85).max(7.0 * s);
        let (t1, t2) = (stamp2(m.pos), if m.len > 0.0 { stamp2(m.len) } else { "--:--".into() });
        let sp = (gap * 0.4).max(4.0 * s);
        let (w1, w2) = (p.width_k(&t1, px, 3), p.width_k(&t2, px, 3));
        p.text_k(pm, &t1, x, mid, px, subc, 3);
        p.text_k(pm, &t2, x + cw - w2, mid, px, subc, 3);
        let (sx0, sx1) = (x + w1 + sp, x + cw - w2 - sp);
        let sh = (spx * 1.2).round().max(14.0 * s);
        let frac = if m.len > 0.0 { (m.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let (sw, lwid) = (sx1 - sx0, (sh * 0.18).max(2.0 * s));
        let at = sx0 + sw * frac;
        let mut pb = PathBuilder::new();
        pb.move_to((at + lwid * 2.0).min(sx1 - lwid / 2.0), mid);
        pb.line_to(sx1 - lwid / 2.0, mid);
        if let Some(path) = pb.finish() { stroke(pm, &path, alpha(accent, 0.25), lwid); }
        // (the part played: the song's string (songline), a wave while it plays)
        crate::songline::played(pm, crate::songline::Of::Shell, sx0, mid, at - sx0, sh * 0.22, (sh * 0.6).max(4.0 * s), lwid, accent);
        let (hw, hh) = ((sh * 0.45).max(6.0 * s), (sh * 0.9).max(10.0 * s));
        Painter::pill(pm, at - hw / 2.0, mid - hh / 2.0, hw, hh, hw / 2.0, accent);
        if m.len > 0.0 { out.push((sx0 / s, (mid - sh / 2.0) / s - 4.0, sw / s, sh / s + 8.0, SEEK)); }
    }

/// the song's cover as the whole widget, its name over the bottom; a press plays or pauses (MusicCover)
pub fn music_cover(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> crate::faces::Buttons {
    let r = (crate::draw::theme_corner(80.0, 14.0) * s).min(w / 2.0).min(h / 2.0);
    let m = n.media;
    let has = !m.title.is_empty();
    let subc = sub(p);
    crate::draw::exact(|| Painter::pill(pm, 0.0, 0.0, w, h, r, rgb(p, "surface_container_high", (40, 40, 40), 1.0)));
    match n.art.filter(|_| has) {
        Some(a) => cover(pm, a, 0.0, 0.0, w, h, r, 1.0),
        None => icon(p, pm, "music_note", w / 2.0, h / 2.0, w.min(h) * 0.3, subc, false),
    }
    // (a dark fade up from the bottom, under the words)
    let gh = h * 0.36;
    if let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) {
        crate::faces::round_mask(&mut mask, 0.0, 0.0, w, h, r);
        let mut paint = Paint::default();
        paint.shader = tiny_skia::LinearGradient::new((0.0, h - gh).into(), (0.0, h).into(), vec![tiny_skia::GradientStop::new(0.0, c(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, c(0, 0, 0, 191))],
            tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(tiny_skia::Shader::SolidColor(c(0, 0, 0, 120)));
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, h - gh, w, gh) { pm.fill_rect(rect, &paint, Transform::identity(), Some(&mask)); }
    }
    let (px1, px2) = ((h * 0.075).max(11.0 * s), (h * 0.055).max(9.0 * s));
    let (l1, l2) = (lh(p, px1, 3), lh(p, px2, 0));
    let room = w - 24.0 * s;
    let t1 = elide(p, if has { &m.title } else { "Nothing playing" }, px1, 3, room);
    let t2 = elide(p, &m.artist, px2, 0, room);
    let bottom = h - 10.0 * s;
    p.text_k(pm, &t1, 12.0 * s, bottom - l2 - l1 / 2.0, px1, c(255, 255, 255, 255), 3);
    p.text_k(pm, &t2, 12.0 * s, bottom - l2 / 2.0, px2, c(255, 255, 255, 191), 0);
    vec![(0.0, 0.0, w / s, h / s, crate::faces::PLAY)]
}

/// The song's cover behind a lyrics widget, as its "Song cover behind the lyrics" says: "blur" a
/// wash of its colours (the cover drawn tiny, then stretched), "picture" the cover itself, filling
/// the widget; dimmed either way so the words read on it. Over the widget's card (`carded`) the
/// wash lets the card show through, as the Lyrics card always had it; with no card under it (Simple
/// lyrics, Karaoke) it is the whole background, solid. Made once per cover, size and kind, not
/// each frame the lyrics move (a few kept: one a lyrics widget)
pub fn lyric_cover(pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, mode: &str, carded: bool) {
    if !matches!(mode, "blur" | "picture") { return; }
    let Some(a) = n.art.filter(|_| !n.media.title.is_empty()) else { return };
    let r = (crate::faces::plate_r(n.o, crate::draw::theme_corner(80.0, 16.0), w / s, h / s) * s).min(w / 2.0).min(h / 2.0);
    type Key = (usize, u32, u32, u32, u32, u32, bool, bool);
    thread_local! { static BACK: std::cell::RefCell<Vec<(Key, Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) }; }
    let sharp = mode == "picture";
    let key: Key = (crate::draw::pic_key(a), a.width(), a.height(), pm.width(), pm.height(), (r * 4.0) as u32, sharp, carded);
    let kept = BACK.with(|b| b.borrow().iter().find(|b| b.0 == key).map(|b| b.1.clone()));
    let back = kept.or_else(|| {
        let mut out = Pixmap::new(pm.width(), pm.height())?;
        let mut om = out.as_mut();
        if sharp {
            cover(&mut om, a, 0.0, 0.0, w, h, r, 1.0);
            Painter::pill(&mut om, 0.0, 0.0, w, h, r, c(0, 0, 0, 122));
        } else {
            let mut tiny = Pixmap::new(12, 12)?;
            let k = 12.0 / a.width().min(a.height()) as f32;
            tiny.draw_pixmap(0, 0, a.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k), None);
            let mid = crate::wall::render_pixmap(&tiny, 48, 48)?;
            cover(&mut om, &mid, 0.0, 0.0, w, h, r, if carded { 0.6 } else { 1.0 });
            Painter::pill(&mut om, 0.0, 0.0, w, h, r, c(0, 0, 0, 102));
        }
        BACK.with(|b| { let mut b = b.borrow_mut(); if b.len() >= 4 { b.remove(0); } b.push((key, out.clone())); });
        Some(out)
    });
    if let Some(b) = back { crate::draw::blit_over(pm, &b, 0, 0, None); }
}

/// the song's words on a card, its cover blurred behind them (MusicLyrics)
#[allow(clippy::too_many_arguments)]
pub fn music_lyrics(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, ly: Option<(&crate::lyrics::Lyrics, Option<usize>)>) -> crate::faces::Buttons {
    let base = crate::draw::theme_corner(80.0, 16.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    lyric_cover(pm, w, h, s, n, opt_str(n.o, "lyricsCover", "blur"), true);
    crate::faces::lyric_lines(p, pm, w, h, s, n, ly, opt_str(n.o, "lyricsAlignment", "left"), opt_num(n.o, "lyricsLines", 2.0) as usize)
}

// ── wellbeing ──

fn full_at(n: &Now, d: &crate::faces::Well) -> u64 {
    match n.o["fullAt"].as_str().and_then(|v| v.parse::<u64>().ok()).or(n.o["fullAt"].as_u64()) { Some(hours) if hours > 0 => hours * 3600, _ => if d.goal > 0 { d.goal } else { 8 * 3600 } }
}

/// today's screen time as a ring that fills towards your goal (WellbeingRing)
pub fn wellbeing_ring(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now, icons: &mut dyn FnMut(&str, u32) -> Option<Pixmap>) {
    if opt_on(n.o, "ringCard", false) { plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0)); }
    let side = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let full = full_at(n, d).max(1);
    let over = d.total > full;
    let (main, accent, subc) = crate::faces::inks(p, n);
    let bad = danger(p);
    let track = rgb(p, "surface_container_highest", (42, 42, 42), 1.0);
    let dl = side / s;
    let app = (opt_on(n.o, "showTopApp", true) && !d.top.is_empty() && dl >= 110.0).then(|| icons(&d.top[0].1, (side * 0.15).round() as u32)).flatten();
    shadowed(pm, 1.5 * s, 6.0 * s, 0.55, |pm| {
        crate::faces::wave_ring_as(pm, cx, cy, side * 0.92, (d.total as f32 / full as f32).min(1.0), opt_num(n.o, "lineThickness", 8.0) as f32, if over { bad } else { accent }, track, opt_on(n.o, "sineWave", true));
        let gap = side * 0.01;
        let ipx = if app.is_some() || dl >= 90.0 { side * 0.15 } else { 0.0 };
        let (tpx, lpx) = (side * 0.18, if dl >= 100.0 { side * 0.075 } else { 0.0 });
        let (il, tl, ll) = (if ipx > 0.0 { ipx + gap } else { 0.0 }, lh(p, tpx, 3), if lpx > 0.0 { lh(p, lpx, 5) + gap } else { 0.0 });
        let mut y = cy - (il + tl + ll) / 2.0;
        if ipx > 0.0 {
            match &app { Some(pic) => crate::draw::blit_over(pm, pic, (cx - pic.width() as f32 / 2.0).round() as i32, y.round() as i32, None), None => icon(p, pm, "self_improvement", cx, y + ipx / 2.0, ipx, subc, false) }
            y += il;
        }
        let t = crate::faces::fmt_short(d.total);
        let tw = p.width_k(&t, tpx, 3);
        p.text_k(pm, &t, cx - tw / 2.0, y + tl / 2.0, tpx, main, 3);
        y += tl + gap;
        if lpx > 0.0 {
            let l = if over { format!("over by {}", crate::faces::fmt_short(d.total - full)) } else { format!("of {}", crate::faces::fmt_short(full)) };
            let lw = p.width_k(&l, lpx, 5);
            p.text_k(pm, &l, cx - lw / 2.0, y + (ll - gap) / 2.0, lpx, if over { bad } else { subc }, 5);
        }
    });
}

/// this week's screen time, a bar a day (WellbeingWeek)
pub fn wellbeing_week(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let z = (w / 360.0).min(h / 200.0).max(0.05);
    let (iw, ih) = (w / z - 36.0, h / z - 28.0);
    let (x0, y0) = (18.0, 14.0);
    let (main, accent, subc) = crate::faces::inks(p, n);
    icon(p, pm, "bar_chart", (x0 + 8.0) * z, (y0 + 9.0) * z, 16.0 * z, accent, false);
    p.text_k(pm, "This week", (x0 + 22.0) * z, (y0 + 9.0) * z, 12.0 * z, subc, 5);
    let total: u64 = d.week.iter().map(|x| x.secs).sum();
    // (every day gone by this week from the first one used, unused ones too: "a day" left them
    // out, and 2 h, nothing, 1 h came to 90 minutes a day (#335))
    let days = d.week.iter().skip_while(|x| x.secs == 0 && !x.today).filter(|x| !x.future).count().max(1) as u64;
    let peak = d.week.iter().map(|x| x.secs).max().unwrap_or(0).max(d.goal).max(1);
    let t = crate::faces::fmt_short(total);
    let l18 = lh(p, 18.0 * z, 3);
    let tw = p.width_k(&t, 18.0 * z, 3);
    p.text_k(pm, &t, (x0 + iw) * z - tw, y0 * z + l18 / 2.0, 18.0 * z, main, 3);
    if opt_on(n.o, "showAverage", true) {
        let a = format!("{} a day", crate::faces::fmt_short(total / days));
        let aw = p.width_k(&a, 10.0 * z, 0);
        p.text_k(pm, &a, (x0 + iw) * z - aw, y0 * z + l18 + lh(p, 10.0 * z, 0) / 2.0, 10.0 * z, subc, 0);
    }
    let (cy0, ch) = (y0 + 46.0, ih - 46.0);
    let bars_h = ch - 18.0;
    let sp = (iw - 7.0 * 26.0) / 6.0;
    let names = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    for (i, day) in d.week.iter().enumerate().take(7) {
        let cx = x0 + i as f32 * (26.0 + sp) + 13.0;
        let bh = (bars_h * day.secs as f32 / peak as f32).max(3.0);
        let col = if day.today { accent } else { alpha(main, if day.future { 0.07 } else if d.goal > 0 && day.secs > d.goal { 0.5 } else { 0.28 }) };
        Painter::pill(pm, (cx - 9.0) * z, (cy0 + bars_h - bh) * z, 18.0 * z, bh * z, rnd(9.0 * z).min(bh * z / 2.0), col);
        if opt_on(n.o, "showTimes", false) && day.secs > 0 {
            let tt = crate::faces::fmt_short(day.secs).replace(' ', "");
            let ww = p.width_k(&tt, 8.0 * z, 0);
            p.text_k(pm, &tt, cx * z - ww / 2.0, (cy0 + bars_h - bh - 8.0) * z, 8.0 * z, subc, 0);
        }
        let lw_ = p.width_k(names[i], 10.0 * z, if day.today { 3 } else { 0 });
        p.text_k(pm, names[i], cx * z - lw_ / 2.0, (cy0 + ch - 6.0) * z, 10.0 * z, if day.today { main } else { subc }, if day.today { 3 } else { 0 });
    }
    if opt_on(n.o, "goalLine", true) && d.goal > 0 {
        let gy = cy0 + bars_h - bars_h * d.goal as f32 / peak as f32 - 1.0;
        let mut gx = x0;
        while gx + 4.0 <= x0 + iw { Painter::pill_plain(pm, gx * z, gy * z, 4.0 * z, 1.5 * z, 0.0, alpha(accent, 0.7)); gx += 8.0; }
    }
}

/// today's busiest apps, a bar each (WellbeingApps)
pub fn wellbeing_apps(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now, icons: &mut dyn FnMut(&str, u32) -> Option<Pixmap>) {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let count = opt_num(n.o, "apps", 5.0).clamp(0.0, 5.0) as usize;
    let top: Vec<&(String, String, u64)> = d.top.iter().take(count).collect();
    let z = (w / 320.0).min(h / (60.0 + top.len().max(2) as f32 * 36.0)).max(0.05);
    let iw = w / z - 32.0;
    let (x0, mut y) = (16.0, 14.0);
    let (main, accent, subc) = crate::faces::inks(p, n);
    let text = p.colors.text;
    icon(p, pm, "apps", (x0 + 8.0) * z, (y + 11.0) * z, 16.0 * z, accent, false);
    p.text_k(pm, "Today's apps", (x0 + 22.0) * z, (y + 11.0) * z, 12.0 * z, subc, 5);
    let t = crate::faces::fmt_short(d.total);
    let tw = p.width_k(&t, 15.0 * z, 3);
    p.text_k(pm, &t, (x0 + iw) * z - tw, (y + 11.0) * z, 15.0 * z, main, 3);
    y += 22.0 + 8.0;
    if top.is_empty() { p.text_k(pm, "Nothing yet today", x0 * z, (y + 8.0) * z, 11.0 * z, subc, 0); return; }
    let show_icons = opt_on(n.o, "showIcons", true);
    let most = top[0].2.max(1);
    for (i, (name, ic, secs)) in top.iter().map(|t| (&t.0, &t.1, t.2)).enumerate() {
        let mut lx = x0;
        if show_icons {
            if let Some(pic) = icons(ic, (22.0 * z).round() as u32) { crate::draw::blit_over(pm, &pic, (x0 * z).round() as i32, ((y + 3.0) * z).round() as i32, None); }
            lx += 32.0;
        }
        let rw = x0 + iw - lx;
        let tt = crate::faces::fmt_short(secs);
        let ttw = p.width_k(&tt, 11.0 * z, 5);
        p.text_k(pm, &tt, (lx + rw) * z - ttw, (y + 8.0) * z, 11.0 * z, subc, 5);
        let nm = elide(p, name, 12.0 * z, 0, rw * z - ttw - 8.0 * z);
        p.text_k(pm, &nm, lx * z, (y + 8.0) * z, 12.0 * z, main, 0);
        let (part, col) = ((rw * secs as f32 / most as f32).max(5.0), if i == 0 { accent } else { alpha(accent, 0.55) });
        if crate::draw::look().wavy { crate::cc::wavy_line(pm, lx, y + 21.0 + 2.5, rw, part / rw.max(1.0), z, col, alpha(text, 0.18)); }
        else {
            Painter::pill(pm, lx * z, (y + 21.0) * z, rw * z, 5.0 * z, rnd(2.5 * z), alpha(text, 0.1));
            Painter::pill(pm, lx * z, (y + 21.0) * z, part * z, 5.0 * z, rnd(2.5 * z), col);
        }
        y += 28.0 + 8.0;
    }
}

/// the player as a card with its cover, five keys and a line under them (MusicControls)
pub fn music_card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> crate::faces::Buttons {
    use crate::faces::{NEXT, PLAY, PREV, SEEK};
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let z = (w / 380.0).min(h / 160.0).max(0.05);
    let lw = w / z;
    let m = n.media;
    let has = !m.title.is_empty();
    let (text, subc, accent, on) = (p.colors.text, sub(p), p.colors.accent, p.colors.ink);
    let mut out = Vec::new();
    let r = crate::draw::theme_corner(92.0, 8.0) * z;
    match n.art.filter(|_| has) {
        Some(a) => cover(pm, a, 14.0 * z, 14.0 * z, 92.0 * z, 92.0 * z, r, 1.0),
        None => { Painter::pill(pm, 14.0 * z, 14.0 * z, 92.0 * z, 92.0 * z, r, p.colors.soft); icon(p, pm, "music_note", 60.0 * z, 60.0 * z, 36.0 * z, subc, false); }
    }
    let (x, room) = (120.0, lw - 120.0 - 14.0);
    let (l1, l2) = (lh(p, 17.0 * z, 3), lh(p, 13.0 * z, 0));
    let t1 = elide(p, if has { &m.title } else { "Nothing playing" }, 17.0 * z, 3, room * z);
    p.text_k(pm, &t1, x * z, 16.0 * z + l1 / 2.0, 17.0 * z, text, 3);
    let t2 = elide(p, &m.artist, 13.0 * z, 0, room * z);
    p.text_k(pm, &t2, x * z, 16.0 * z + l1 + l2 / 2.0, 13.0 * z, subc, 0);
    let row_mid = 16.0 * z + l1 + l2 + 10.0 * z + 20.0 * z;
    let mut kx = x;
    for (glyph, id) in [("shuffle", None), ("skip_previous", Some(PREV)), (if has && m.playing { "pause" } else { "play_arrow" }, Some(PLAY)), ("skip_next", Some(NEXT)), ("repeat", None)] {
        let main = id == Some(PLAY);
        let (kw, kh) = if main { (46.0, 40.0) } else { (36.0, 36.0) };
        let hov = id.is_some() && n.hover == id;
        if main { Painter::pill(pm, kx * z, row_mid - kh * z / 2.0, kw * z, kh * z, kh * z / 2.0, accent); } else if hov { Painter::pill(pm, kx * z, row_mid - kh * z / 2.0, kw * z, kh * z, kh * z / 2.0, alpha(text, 0.1)); }
        icon(p, pm, glyph, (kx + kw / 2.0) * z, row_mid, if main { 24.0 } else { 20.0 } * z, if main { on } else { alpha(text, if id.is_some() { 1.0 } else { 0.4 }) }, true);
        if let Some(id) = id { out.push((kx * z / s, (row_mid - kh * z / 2.0) / s, kw * z / s, kh * z / s, id)); }
        kx += kw + 4.0;
    }
    // how far along: a line, the times under it
    let (bx, by, bw) = (14.0 * z, 124.0 * z, (lw - 28.0) * z);
    let frac = if has && m.len > 0.0 { (m.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    // (wavy lines on: the part played waves, as the shell's WavyBar)
    if crate::draw::look().wavy { crate::songline::line(pm, crate::songline::Of::Shell, 14.0, 124.0 + 2.5, lw - 28.0, frac, 5.0, z, accent, alpha(text, 0.2)); }
    else {
        Painter::pill(pm, bx, by, bw, 5.0 * z, rnd(2.5 * z), alpha(text, 0.15));
        if frac > 0.0 { Painter::pill(pm, bx, by, (bw * frac).max(5.0 * z), 5.0 * z, rnd(2.5 * z), accent); }
    }
    if has && m.len > 0.0 { out.push((bx / s, by / s - 6.0, bw / s, 5.0 * z / s + 12.0, SEEK)); }
    let stamp = |t: f64| { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) };
    let (a, b) = (if has { stamp(m.pos) } else { "0:00".into() }, if has && m.len > 0.0 { stamp(m.len) } else if has { "--:--".into() } else { "0:00".into() });
    // (no length, a live stream: "--:--" as the full card has it; it said 0:00, ended before it began)
    let ty = 133.0 * z + lh(p, 11.0 * z, 0) / 2.0;
    p.text_k(pm, &a, bx, ty, 11.0 * z, subc, 0);
    let bwid = p.width_k(&b, 11.0 * z, 0);
    p.text_k(pm, &b, bx + bw - bwid, ty, 11.0 * z, subc, 0);
    out
}

/// the fingerprint widget's moves, from the reader's state: how far it has turned into the tick
/// (springing a little past 1), the shake of a wrong finger (-1..1 of its reach, dying away),
/// the breath while it waits (0 → 1 → 0), and whether it's showing a wrong finger
pub(crate) fn fp_moves(n: &Now) -> (f32, f32, f32, bool) {
    let on = crate::draw::animations_on();
    let fp = n.fp;
    let ok = if fp.st == 3 {
        let t = if on { (fp.t / 0.46).min(1.0) } else { 1.0 };
        let (c1, c3) = (1.6f32, 2.6f32);
        1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
    } else { 0.0 };
    let shake = if fp.st == 2 && on && fp.t < 0.52 { let k = 1.0 - (1.0 - fp.t / 0.52).powi(3); (k * std::f32::consts::PI * 7.0).sin() * (1.0 - k) } else { 0.0 };
    let breath = if fp.st == 1 && on { (1.0 - (fp.t / 2.6 * std::f32::consts::TAU).cos()) / 2.0 } else { 0.0 };
    (ok, shake, breath, fp.st == 2)
}

/// the fingerprint reader's finger, Normal: a round badge, the fingerprint on it, a ring breathing
/// out while it waits; red and shaking for a wrong finger, a white tick on green for the right one
pub fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, _s: f32, n: &Now) {
    let (ok, shake, breath, wrong) = fp_moves(n);
    let side = w.min(h);
    let (cx, cy) = (w / 2.0 + shake * side * 0.09, h / 2.0);
    let (main, accent, _) = crate::faces::inks(p, n);
    let bad = danger(p);
    if n.fp.st == 1 {
        let r = side * 0.92 / 2.0 * (0.86 + 0.14 * breath);
        crate::faces::ring(pm, cx, cy, r, (side * 0.012).max(1.5), alpha(if wrong { bad } else { accent }, 0.5 * (1.0 - breath)));
    }
    let r = side * 0.78 / 2.0;
    let f = p.colors.frame;
    crate::faces::circle(pm, cx, cy, r, if ok > 0.5 { c(0x3e, 0xcf, 0x6e, 235) } else { c(f.0, f.1, f.2, 184) });
    let edge = if wrong { bad } else { alpha(main, if ok > 0.5 { 0.0 } else { 0.25 }) };
    crate::faces::ring(pm, cx, cy, r, (side * 0.01).max(1.0), edge);
    let okc = ok.clamp(0.0, 1.0);
    let print_a = (if n.fp.there || n.fp.st != 0 || n.editing { 1.0 } else { 0.35 }) * (1.0 - ok * 1.6).max(0.0);
    if print_a > 0.01 { icon(p, pm, "fingerprint", cx, cy, side * 0.46 * (1.0 - 0.45 * okc), alpha(if wrong { bad } else { main }, print_a), false); }
    let tick_a = (ok * 1.6 - 0.3).clamp(0.0, 1.0);
    if tick_a > 0.01 { icon(p, pm, "check", cx, cy, side * 0.5 * (0.3 + 0.7 * ok), c(255, 255, 255, (tick_a * 255.0) as u8), false); }
}

#[cfg(test)]
mod vis_tests {
    use super::*;

    fn levels(k: usize) -> Vec<f32> { (0..36).map(|b| (0.5 + 0.48 * ((k as f32) * 0.7 + b as f32 * 0.9).sin()).clamp(0.0, 1.0) * if k % 5 == 4 { 0.0 } else { 1.0 }).collect() }

    #[test]
    fn a_bar_written_is_the_bar_painted() {
        // (thin and upright, thin and lying down, fat, square-ended, off the pixel grid, tiny)
        for (x, y, w, h, r) in [(10.3f32, 4.6f32, 5.7f32, 180.2f32, 2.85f32), (3.0, 20.4, 190.5, 5.7, 2.85), (20.5, 20.5, 60.0, 90.0, 30.0), (8.0, 8.0, 40.0, 12.0, 0.0), (30.2, 50.7, 9.1, 2.6, 1.3), (100.0, 100.0, 24.0, 24.0, 12.0)] {
            for a in [1.0f32, 0.55] {
                let col = alpha(Color::from_rgba8(40, 200, 120, 255), a);
                let b = Bar { x, y, w, h, r, col };
                let (cw, ch) = (220u32, 220u32);
                let mut one = vec![0u8; (cw * ch * 4) as usize];
                { let mut pm = PixmapMut::from_bytes(&mut one, cw, ch).unwrap(); Painter::pill_plain(&mut pm, x, y, w, h, r, col); }
                let mut two = vec![0u8; (cw * ch * 4) as usize];
                assert!(bar_write(&mut two, cw as i32, ch as i32, &b));
                assert!(one == two, "bar {x} {y} {w} {h} r {r} a {a}: {} pixels differ", one.chunks(4).zip(two.chunks(4)).filter(|(p, q)| p != q).count());
            }
        }
    }

    #[test]
    fn frames_drawn_bit_by_bit_are_the_frames_drawn_whole() {
        let p = Painter::new();
        // (the usual gap, and none: bars that share a pixel column)
        for o in [serde_json::json!({}), serde_json::json!({ "barSpacing": "0", "barWidth": "7", "anchor": "middle" }), serde_json::json!({ "anchor": "top", "dynamicOpacity": false, "roundness": "0" })] {
          for (w, h) in [(403u32, 151u32), (1207, 420)] {
            let mut keep = VisKeep::default();
            // (two buffers handed back in turn, as a compositor does)
            let mut bufs = [vec![0u8; (w * h * 4) as usize], vec![0u8; (w * h * 4) as usize]];
            let mut shown = vec![0u8; (w * h * 4) as usize];
            for k in 0..14 {
                let lv = levels(k);
                let buf = &mut bufs[k % 2];
                let changed = visualizer_bars(&p, buf, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 0.8, &mut keep);
                let mut whole = vec![0u8; (w * h * 4) as usize];
                { let mut pm = PixmapMut::from_bytes(&mut whole, w, h).unwrap(); cava_bars(&mut pm, 0.0, 0.0, w as f32, h as f32, &lv, false, &vis_of(&p, &o, 1.0, false), 0.8, None); }
                assert!(*buf == whole, "frame {k} of {o}: {} pixels differ", buf.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count());
                // what the compositor has: only the boxes said to have changed are taken in
                match changed {
                    None => shown.copy_from_slice(buf),
                    Some(l) => for r in l { for y in r[1]..r[1] + r[3] { let (a, z) = ((y as usize * w as usize + r[0] as usize) * 4, (y as usize * w as usize + (r[0] + r[2]) as usize) * 4); shown[a..z].copy_from_slice(&buf[a..z]); } },
                }
                assert!(shown == whole, "frame {k} of {o}: the screen is {} pixels behind", shown.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count());
            }
          }
        }
    }

    #[test]
    fn the_wave_drawn_bit_by_bit_is_the_wave_drawn_whole_and_the_shape_it_was() {
        let p = Painter::new();
        for o in [serde_json::json!({}), serde_json::json!({ "anchor": "middle" }), serde_json::json!({ "anchor": "top", "edgeFade": false })] {
            let (w, h) = (403u32, 151u32);
            let mut keep = VisKeep::default();
            let mut bufs = [vec![0u8; (w * h * 4) as usize], vec![0u8; (w * h * 4) as usize]];
            let mut shown = vec![0u8; (w * h * 4) as usize];
            for k in 0..14 {
                let lv = levels(k);
                let buf = &mut bufs[k % 2];
                let changed = visualizer_wave(&p, buf, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 0.8, &mut keep);
                let mut whole = vec![0u8; (w * h * 4) as usize];
                visualizer_wave(&p, &mut whole, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 0.8, &mut VisKeep::default());
                assert!(*buf == whole, "frame {k} of {o}: {} pixels differ", buf.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count());
                match changed {
                    None => shown.copy_from_slice(buf),
                    Some(l) => for r in l { for y in r[1]..r[1] + r[3] { let (a, z) = ((y as usize * w as usize + r[0] as usize) * 4, (y as usize * w as usize + (r[0] + r[2]) as usize) * 4); shown[a..z].copy_from_slice(&buf[a..z]); } },
                }
                assert!(shown == whole, "frame {k} of {o}: the screen is {} pixels behind", shown.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count());
                // the shape tiny-skia fills (how it was drawn): the same but for the soft edge's shades
                let mut shape = vec![0u8; (w * h * 4) as usize];
                { let mut pm = PixmapMut::from_bytes(&mut shape, w, h).unwrap(); cava_bars(&mut pm, 0.0, 0.0, w as f32, h as f32, &lv, false, &vis_of(&p, &o, 1.0, true), 0.8, None); }
                let (mut far, mut sum) = (0, 0u64);
                for (a, b) in whole.chunks(4).zip(shape.chunks(4)) { let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap(); sum += d as u64; if d > 48 { far += 1; } }
                assert!(far == 0 && sum < (w * h) as u64 / 2, "frame {k} of {o}: {far} pixels far from the filled shape, {sum} shades apart in all");
            }
        }
    }

    #[test]
    fn the_wave_turned_by_quarters_is_the_same_wave_turned() {
        let p = Painter::new();
        let o = serde_json::json!({ "anchor": "middle" });
        let (w, h) = (300u32, 120u32);
        let lv = levels(3);
        let at = |v: &[u8], cw: u32, x: u32, y: u32| -> [u8; 4] { let i = ((y * cw + x) * 4) as usize; [v[i], v[i + 1], v[i + 2], v[i + 3]] };
        let mut up = vec![0u8; (w * h * 4) as usize];
        visualizer_wave(&p, &mut up, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 1.0, &mut VisKeep::default());
        assert!(up.iter().any(|b| *b != 0));
        for q in 1..4u8 {
            let (bw, bh) = if q % 2 == 1 { (h, w) } else { (w, h) };
            let mut keep = VisKeep::default();
            let mut t = vec![0u8; (bw * bh * 4) as usize];
            visualizer_wave(&p, &mut t, bw, bh, 1.0, &o, &levels(1), (w as f32, h as f32), q, 1.0, &mut keep);
            let changed = visualizer_wave(&p, &mut t, bw, bh, 1.0, &o, &lv, (w as f32, h as f32), q, 1.0, &mut keep).unwrap();
            assert!(!changed.is_empty() && changed.iter().all(|r| r[0] >= 0 && r[1] >= 0 && r[0] + r[2] <= bw as i32 && r[1] + r[3] <= bh as i32));
            for y in 0..h { for x in 0..w {
                let (tx, ty) = match q { 1 => (h - 1 - y, x), 2 => (w - 1 - x, h - 1 - y), _ => (y, w - 1 - x) };
                assert!(at(&up, w, x, y) == at(&t, bw, tx, ty), "quarter {q}: ({x},{y}) {:?} is {:?} at ({tx},{ty})", at(&up, w, x, y), at(&t, bw, tx, ty));
            } }
        }
    }

    #[test]
    fn bars_at_any_angle_are_the_shapes_the_library_fills() {
        let p = Painter::new();
        let o = serde_json::json!({});
        let (w, h) = (300.0f32, 120.0f32);
        let lv = levels(2);
        for rot in [30.0f32, 117.0, 200.5, 315.0] {
            let (bw, bh) = (340u32, 340u32);
            let mut mine = tiny_skia::Pixmap::new(bw, bh).unwrap();
            visualizer_turned(&p, &mut mine.as_mut(), 1.0, &o, &lv, (w, h), rot, 1.0, "bars");
            let mut lib = tiny_skia::Pixmap::new(bw, bh).unwrap();
            let t = Transform::from_translate((bw as f32 - w) / 2.0, (bh as f32 - h) / 2.0).post_concat(Transform::from_rotate_at(rot, bw as f32 / 2.0, bh as f32 / 2.0));
            let mut paint = Paint { anti_alias: true, ..Default::default() };
            for b in bars_of(0.0, 0.0, w, h, &lv, false, &vis_of(&p, &o, 1.0, false), 1.0) {
                paint.set_color(b.col);
                lib.as_mut().fill_path(&pill_shape(b.x, b.y, b.w, b.h, b.r).unwrap(), &paint, FillRule::Winding, t, None);
            }
            assert!(mine.data().iter().any(|b| *b != 0));
            let (mut far, mut sum) = (0, 0u64);
            for (a, b) in mine.data().chunks(4).zip(lib.data().chunks(4)) { let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap(); sum += d as u64; if d > 72 { far += 1; } }
            assert!(far == 0 && sum < (bw * bh) as u64, "at {rot}°: {far} pixels far from the library's, {sum} shades apart in all");
        }
    }

    /// as a turned widget was drawn before: its picture upright, then resampled turned
    #[test]
    fn turned_by_quarters_is_what_turning_the_picture_gave() {
        let p = Painter::new();
        let o = serde_json::json!({});
        let (w, h) = (300u32, 120u32);
        let lv = levels(2);
        let mut face = tiny_skia::Pixmap::new(w, h).unwrap();
        cava_bars(&mut face.as_mut(), 0.0, 0.0, w as f32, h as f32, &lv, false, &vis_of(&p, &o, 1.0, false), 1.0, None);
        for q in 1..4u8 {
            let (bw, bh) = if q % 2 == 1 { (h, w) } else { (w, h) };
            let mut old = tiny_skia::Pixmap::new(bw, bh).unwrap();
            old.as_mut().draw_pixmap((bw as i32 - w as i32) / 2, (bh as i32 - h as i32) / 2, face.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
                Transform::from_rotate_at(q as f32 * 90.0, bw as f32 / 2.0, bh as f32 / 2.0), None);
            let mut new = vec![0u8; (bw * bh * 4) as usize];
            visualizer_bars(&p, &mut new, bw, bh, 1.0, &o, &lv, (w as f32, h as f32), q, 1.0, &mut VisKeep::default());
            let far = old.data().chunks(4).zip(new.chunks(4)).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 6)).count();
            assert!(far == 0, "quarter {q}: {far} pixels far from the turned picture");
        }
    }

    #[test]
    fn turned_by_quarters_is_the_same_picture_turned() {
        let p = Painter::new();
        let o = serde_json::json!({});
        let (w, h) = (300u32, 120u32);
        let lv = levels(3);
        let at = |v: &[u8], cw: u32, x: u32, y: u32| -> [u8; 4] { let i = ((y * cw + x) * 4) as usize; [v[i], v[i + 1], v[i + 2], v[i + 3]] };
        let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(&b).all(|(x, y)| x.abs_diff(*y) <= 2);
        let mut up = vec![0u8; (w * h * 4) as usize];
        visualizer_bars(&p, &mut up, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 1.0, &mut VisKeep::default());
        assert!(up.iter().any(|b| *b != 0));
        for q in 1..4u8 {
            let (bw, bh) = if q % 2 == 1 { (h, w) } else { (w, h) };
            let mut t = vec![0u8; (bw * bh * 4) as usize];
            visualizer_bars(&p, &mut t, bw, bh, 1.0, &o, &lv, (w as f32, h as f32), q, 1.0, &mut VisKeep::default());
            for y in 0..h { for x in 0..w {
                // (clockwise: the top left goes to the top right, then the bottom right, then the bottom left)
                let (tx, ty) = match q { 1 => (h - 1 - y, x), 2 => (w - 1 - x, h - 1 - y), _ => (y, w - 1 - x) };
                assert!(near(at(&up, w, x, y), at(&t, bw, tx, ty)), "quarter {q}: ({x},{y}) {:?} is {:?} at ({tx},{ty})", at(&up, w, x, y), at(&t, bw, tx, ty));
            } }
        }
    }
}

#[cfg(test)]
mod room_test {
    // (the Material clock fills its widget: the minutes' new digits came up from below its foot, cut
    // off there)
    #[test]
    fn a_changing_digit_stays_in_the_widget() {
        if crate::digitfade::dur() <= 0.0 { return; }
        let mut p = crate::draw::Painter::new();
        let (w, h) = (300u32, 266u32);
        let media = crate::widgets::Media::default();
        let now = |hms| crate::faces::Now { hms, user: "u", notes: 0, media: &media, art: None, hover: None, avatar: None, volume: 0.5, levels: &[], hold: None, o: crate::faces::no_opts(), frost: false, sys: Default::default(), weather: None, feed: &[], editing: false, fp: Default::default() };
        let mut seen = 0;
        for (n, m) in [(0u32, 39u32), (1, 40)] {
            for _ in 0..if n == 0 { 1 } else { 6 } {
                let mut px = tiny_skia::Pixmap::new(w, h).unwrap();
                let mut pm = px.as_mut();
                crate::digitfade::scoped(Some(crate::digitfade::widget(900)), || super::clock_material(&mut p, &mut pm, w as f32, h as f32, 1.0, &now((0, m, 0))));
                let foot = (0..w).map(|x| px.pixel(x, h - 1).unwrap().alpha()).max().unwrap();
                // (its shadow, faint, is all that reaches there, as at rest)
                assert!(foot <= 40, "ink at the widget's foot: {foot}");
                if n == 1 { seen += crate::digitfade::moving() as u32; std::thread::sleep(std::time::Duration::from_millis(60)); }
            }
        }
        assert!(seen > 2, "the change was drawn on its way");
    }
}

#[cfg(test)]
mod dots_test {
    use super::*;

    fn vis(dots: bool) -> Vis {
        Vis { continuous: false, mirror: false, flip: false, bars: 0, spacing: 6.0, min_bar: 7.0, min_len: 3.0, round: 1.0, scale_y: 1.0, fade: false, dynamic: false, fill: 0.9, col: Color::WHITE, col2: Color::WHITE, dots }
    }

    #[test]
    fn a_column_lights_whole_dots_from_its_level() {
        assert_eq!(dots_lit(0.0, 9, 1), 1, "silent: the first row stays lit");
        assert_eq!(dots_lit(0.0, 9, 0), 0);
        assert_eq!(dots_lit(0.5, 9, 1), 5);
        assert_eq!(dots_lit(1.0, 9, 1), 9);
        assert_eq!(dots_lit(3.0, 9, 1), 9, "never more than there are");
    }

    #[test]
    fn the_dots_are_a_grid_as_big_as_the_widget_takes() {
        // (520 × 117 with dots 7 across every 13: 40 columns of 9, as drawn)
        let v = vis(true);
        let lv = vec![0.5; 40];
        let d = bars_of(0.0, 0.0, 520.0, 117.0, &lv, false, &v, 1.0);
        assert_eq!(d.len(), 40 * 9);
        assert!(d.iter().all(|b| b.w == 7.0 && b.h == 7.0 && b.x >= 0.0 && b.y >= 0.0 && b.x + b.w <= 520.0 && b.y + b.h <= 117.0));
        assert_eq!(d[9].x - d[0].x, 13.0, "a column every 13");
        assert_eq!(d[1].y - d[0].y, 13.0, "a row every 13");
        // (half way up: the lower five of each column lit, the rest dim)
        let lit = |b: &Bar| b.col.alpha() > 0.9;
        assert_eq!(d[..9].iter().map(lit).collect::<Vec<_>>(), [false, false, false, false, true, true, true, true, true]);
        // (every dot there every time, in the same place: only its colour says the level)
        let quiet = bars_of(0.0, 0.0, 520.0, 117.0, &vec![0.0; 40], false, &v, 1.0);
        assert_eq!(quiet.len(), d.len());
        assert!(quiet.iter().zip(&d).all(|(a, b)| (a.x, a.y, a.w, a.h) == (b.x, b.y, b.w, b.h)));
        assert_eq!(quiet[..9].iter().filter(|b| lit(b)).count(), 1);
    }

    #[test]
    fn dots_grow_from_where_they_are_told() {
        let lv = vec![0.34; 8];
        let lit = |v: &Vis| bars_of(0.0, 0.0, 104.0, 117.0, &lv, false, v, 1.0)[..9].iter().map(|b| b.col.alpha() > 0.9).collect::<Vec<_>>();
        assert_eq!(lit(&Vis { flip: true, ..vis(true) }), [true, true, true, false, false, false, false, false, false], "from the top");
        assert_eq!(lit(&Vis { mirror: true, ..vis(true) }), [false, false, false, true, true, true, false, false, false], "from the middle");
    }

    #[test]
    fn each_look_starts_as_drawn() {
        assert_eq!(vis_start("bars"), (6.0, 4.0, true, true), "the Bars as they always were");
        assert_eq!(vis_start("mirror").1, 6.0);
        assert_eq!(vis_start("dots"), (7.0, 6.0, false, false));
    }

    #[test]
    fn dots_are_drawn_touching_only_what_changed() {
        // (the same grid drawn in parts as the levels move is the picture drawn whole)
        let p = Painter::new();
        let o = serde_json::json!({});
        let (w, h) = (260u32, 117u32);
        let mut keep = VisKeep::default();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut last = None;
        for step in 0..6 {
            let lv: Vec<f32> = (0..20).map(|i| ((i + step * 3) % 10) as f32 / 10.0).collect();
            last = visualizer_bars_as(&p, &mut buf, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 1.0, &mut keep, "dots");
            let mut whole = vec![0u8; buf.len()];
            visualizer_bars_as(&p, &mut whole, w, h, 1.0, &o, &lv, (w as f32, h as f32), 0, 1.0, &mut VisKeep::default(), "dots");
            assert!(buf == whole, "step {step}");
        }
        // (and what changed is told in a few boxes, not one a dot)
        assert!(last.is_some_and(|l| l.len() <= 24));
    }
}
