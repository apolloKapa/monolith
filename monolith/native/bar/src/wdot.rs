//! The widgets' Dot looks (the Quickshell shell's wall/faces/*Dot.qml): a dark or light card, the
//! numbers and words written in dots, one accent dot.

use crate::draw::{c, Painter};
use crate::faces::{alpha, opt_num, opt_on, opt_str, Buttons, Now};
use tiny_skia::{Color, PixmapMut};

/// a character as 7 rows of dots (DotText's glyphs)
fn glyph(ch: char) -> Option<[&'static str; 7]> {
    Some(match ch.to_ascii_uppercase() {
        '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '3' => ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."],
        '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
        ':' => [".", ".", "#", ".", "#", ".", "."],
        '.' => [".", ".", ".", ".", ".", ".", "#"],
        '-' => ["...", "...", "...", "###", "...", "...", "..."],
        '°' => [".#.", "#.#", ".#.", "...", "...", "...", "..."],
        '%' => ["##...", "##..#", "...#.", "..#..", ".#...", "#..##", "...##"],
        '/' => ["....#", "....#", "...#.", "..#..", ".#...", "#....", "#...."],
        ' ' => ["..", "..", "..", "..", "..", "..", ".."],
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
        'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        'G' => [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".####"],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => ["###", ".#.", ".#.", ".#.", ".#.", ".#.", "###"],
        'J' => ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
        'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
        'N' => ["#...#", "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'V' => ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
        'W' => ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "#.#.#", ".#.#."],
        'X' => ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"],
        'Y' => ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
        'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
        _ => return None,
    })
}

/// how many columns of dots `t` takes (a column between its characters)
fn columns(t: &str) -> usize {
    let g: Vec<usize> = t.chars().filter_map(glyph).map(|g| g[0].len()).collect();
    g.iter().sum::<usize>() + g.len().saturating_sub(1)
}
/// the dot size at which `t` fits `w` x `h`
fn fit_cell(t: &str, w: f32, h: f32) -> f32 { (w / columns(t).max(1) as f32).min(h / 7.0).max(1.0) }
fn text_w(t: &str, cell: f32) -> f32 { (columns(t) as f32 * cell).ceil() }

/// `t` in dots, its top-left at (x, y); the dots not lit in `off` (none when it's see-through)
fn dots(pm: &mut PixmapMut, t: &str, x: f32, y: f32, cell: f32, col: Color, off: Color) { dots_as(pm, t, x, y, cell, col, off, None) }

/// the same, a clock's (`tag`: which part of it): a character that changes trades its dots, the
/// old ones dropping away, the new ones popping in from the top (digitfade::dot)
#[allow(clippy::too_many_arguments)]
fn dots_as(pm: &mut PixmapMut, t: &str, x: f32, y: f32, cell: f32, col: Color, off: Color, tag: Option<u32>) {
    let r = cell * 0.78 / 2.0;
    let mut x0 = 0usize;
    for (k, ch) in t.chars().enumerate() {
        let Some(g) = glyph(ch) else { continue };
        let going = tag.and_then(|tg| crate::digitfade::step(tg, k, ch)).and_then(|(was, u)| glyph(was).map(|w| (w, u)));
        for (row, line) in g.iter().enumerate() {
            for (cl, b) in line.bytes().enumerate() {
                let on = b == b'#';
                let (cx, cy) = (x + (x0 + cl) as f32 * cell + cell / 2.0, y + row as f32 * cell + cell / 2.0);
                let Some((old, u)) = going else {
                    if !on && off.alpha() <= 0.0 { continue; }
                    dot(pm, cx, cy, r, if on { col } else { off });
                    continue;
                };
                let was_on = old.get(row).and_then(|l| l.as_bytes().get(cl)).is_some_and(|b| *b == b'#');
                if off.alpha() > 0.0 && !(was_on && on) { dot(pm, cx, cy, r, off); }
                if let Some((size, drop, a)) = crate::digitfade::dot(was_on, on, row, cl, u) { dot(pm, cx, cy + drop * cell, r * size, crate::digitfade::alpha(col, a)); }
            }
        }
        x0 += g[0].len() + 1;
    }
}
fn dot(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, col: Color) { Painter::pill_plain(pm, cx - r, cy - r, 2.0 * r, 2.0 * r, r, col); }

/// the Dot looks' card and inks (DotCard): its tone dark or light, its Background
pub struct Card { pub light: bool, pub ink: Color, pub dim: Color, pub off: Color, pub accent: Color }

pub fn card(p: &Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Card {
    let tone = opt_str(n.o, "dotTone", "dark");
    let light = tone == "light";
    let bg = opt_str(n.o, "background", if tone == "glass" { "blur" } else if tone == "clear" { "clear" } else { "normal" });
    let r = w.min(h) * 0.16;
    let v = |a: f32| if light { c(0, 0, 0, (a * 255.0) as u8) } else { c(255, 255, 255, (a * 255.0) as u8) };
    match bg {
        "blur" => {
            let body = if light { c(0xec, 0xec, 0xea, 255) } else { p.colors.m("surface_container", (5, 5, 5), 1.0) };
            crate::faces::card_pub(pm, 0.0, 0.0, w, h, r, alpha(body, if n.frost { 0.38 } else { 0.85 }), Some((v(0.08), s)));
        }
        "normal" => {
            let k = (opt_num(n.o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0);
            let fade = (k * 4.0).min(1.0);
            let body = if light { c(0xec, 0xec, 0xea, 255) } else { c(0x0b, 0x0b, 0x0b, 255) };
            if fade > 0.001 {
                Painter::pill_plain(pm, 0.0, 0.0, w, h, r, alpha(v(0.08), fade));
                Painter::clear_box(pm, s, s, w - 2.0 * s, h - 2.0 * s, (r - s).max(0.0));
                Painter::pill_plain(pm, s, s, w - 2.0 * s, h - 2.0 * s, (r - s).max(0.0), alpha(body, k * fade));
            }
        }
        _ => {}
    }
    let own = opt_str(n.o, "accentColor", "");
    let accent = if own == "accent" { p.colors.accent } else if own.len() == 7 && own.starts_with('#') { crate::faces::opt_col(p, n.o, "accentColor", c(0xd7, 0x19, 0x21, 255)) } else { c(0xd7, 0x19, 0x21, 255) };
    Card { light, ink: if light { c(0x11, 0x11, 0x11, 255) } else { c(0xf4, 0xf4, 0xf4, 255) }, dim: v(0.42), off: v(0.07), accent }
}

/// the card's corner (for what's frosted behind it), logical px
pub fn radius(w: f32, h: f32) -> f32 { w.min(h) * 0.16 }

pub fn clock(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n);
    let pad = w.min(h) * 0.12;
    let show_date = opt_on(n.o, "showDate", true);
    let hm = if crate::faces::hour12(n.o) { format!("{}:{:02}", match n.hms.0 % 12 { 0 => 12, x => x }, n.hms.1) } else { format!("{:02}:{:02}", n.hms.0, n.hms.1) };
    let cell = fit_cell(&hm, w - 2.0 * pad, (h - 2.0 * pad) * if show_date { 0.66 } else { 1.0 });
    let (bw, bh) = (text_w(&hm, cell), (7.0 * cell).ceil());
    dots_as(pm, &hm, (w - bw) / 2.0, if show_date { pad } else { (h - bh) / 2.0 }, cell, cd.ink, if opt_on(n.o, "offDots", true) { cd.off } else { Color::TRANSPARENT }, Some(0));
    if show_date {
        let d = crate::wfaces::today();
        let day = format!("{} {} {}", &crate::wfaces::DAYS[d.wday][..3], d.mday, &crate::wfaces::MONTHS[d.mon][..3]).to_uppercase();
        let c2 = (cell * 0.42).min(fit_cell(&day, w - 2.0 * pad, h * 0.16));
        dots(pm, &day, (w - text_w(&day, c2)) / 2.0, h - pad * 0.9 - (7.0 * c2).ceil(), c2, cd.dim, Color::TRANSPARENT);
    }
    if opt_on(n.o, "showSeconds", true) {
        let d = (cell * 0.8).max(6.0 * s);
        dot(pm, w - pad * 0.55 - d / 2.0, pad * 0.55 + d / 2.0, d / 2.0, alpha(cd.accent, if n.hms.2 % 2 == 0 { 1.0 } else { 0.15 }));
    }
}

pub fn date(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n);
    let pad = w.min(h) * 0.14;
    let d = crate::wfaces::today();
    let (wd, num) = (crate::wfaces::DAYS[d.wday][..3].to_uppercase(), d.mday.to_string());
    let cell = fit_cell(&wd, (w - 2.0 * pad) * 0.6, (h - 2.0 * pad) * 0.62);
    let (w1, w2) = (text_w(&wd, cell), text_w(&num, cell));
    let x = (w - (w1 + cell * 2.0 + w2)) / 2.0;
    dots(pm, &wd, x, pad, cell, cd.ink, cd.off);
    dots(pm, &num, x + w1 + cell * 2.0, pad, cell, cd.accent, Color::TRANSPARENT);
    let my = format!("{} {}", crate::wfaces::MONTHS[d.mon], d.year).to_uppercase();
    let c2 = (cell * 0.4).min(fit_cell(&my, w - 2.0 * pad, h * 0.16));
    dots(pm, &my, (w - text_w(&my, c2)) / 2.0, h - pad * 0.8 - (7.0 * c2).ceil(), c2, cd.dim, Color::TRANSPARENT);
}

/// small capitals, their letters spaced out (the Dot looks' captions)
fn caption(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, sp: f32, col: Color, room: f32) -> f32 {
    let up = t.to_uppercase();
    let mut cx = x;
    for ch in up.chars() {
        let mut b = [0u8; 4];
        let g = ch.encode_utf8(&mut b);
        if cx + p.width_k(g, px, 5) > x + room { break; }
        cx = p.text_k(pm, g, cx, mid, px, col, 5) + sp;
    }
    cx - sp
}
fn caption_w(p: &mut Painter, t: &str, px: f32, sp: f32) -> f32 { let up = t.to_uppercase(); p.width_k(&up, px, 5) + sp * up.chars().count().saturating_sub(1) as f32 }

pub fn weather(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n);
    let pad = w.min(h) * 0.13;
    let d = (h * 0.05).max(6.0 * s);
    dot(pm, pad + d / 2.0, pad + d / 2.0, d / 2.0, cd.accent);
    let (ic, temp, words) = match n.weather { Some(wt) => (crate::desk::weather_icon(wt.code, wt.day), format!("{}°", wt.temp.round()), crate::desk::describe(wt.code)), None => ("cloud", "--°".to_string(), "") };
    let isz = w.min(h) * 0.26;
    crate::wfaces::icon(p, pm, ic, w - pad * 0.8 - isz / 2.0, pad * 0.7 + isz / 2.0, isz, cd.ink, true);
    let cell = fit_cell(&temp, w * 0.72, (h - 2.0 * pad) * 0.5);
    dots(pm, &temp, pad, h / 2.0 + h * 0.04 - (7.0 * cell).ceil() / 2.0, cell, cd.ink, cd.off);
    let px = (h * 0.09).max(10.0 * s);
    let (a, de) = p.metrics(px, 5);
    caption(p, pm, words, pad, h - pad * 0.8 - (a - de) / 2.0, px, s, cd.dim, w - 2.0 * pad);
}

pub fn music(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV};
    let cd = card(p, pm, w, h, s, n);
    let pad = w.min(h) * 0.14;
    let m = n.media;
    let has = !m.title.is_empty();
    let mut out = Vec::new();
    // the keys, top right
    let sp = h * 0.04;
    let sizes = [h * 0.24, h * 0.3, h * 0.24];
    let ctl_w: f32 = sizes.iter().sum::<f32>() + 2.0 * sp;
    let mut kx = w - pad - ctl_w;
    let ky = pad * 0.8 + sizes[1] / 2.0;
    for (i, (glyph, id)) in [("skip_previous", PREV), (if m.playing && has { "pause" } else { "play_arrow" }, PLAY), ("skip_next", NEXT)].into_iter().enumerate() {
        let d = sizes[i];
        let main = i == 1;
        dot(pm, kx + d / 2.0, ky, d / 2.0, if main { cd.ink } else { cd.off });
        crate::wfaces::icon(p, pm, glyph, kx + d / 2.0, ky, d * 0.55, if main { if cd.light { c(0xec, 0xec, 0xea, 255) } else { c(0x0b, 0x0b, 0x0b, 255) } } else { cd.ink }, true);
        out.push((kx / s, (ky - d / 2.0) / s, d / s, d / s, id));
        kx += d + sp;
    }
    // the song
    let room = w - 2.0 * pad - ctl_w - pad * 0.5;
    let (px1, px2) = ((h * 0.13).max(12.0 * s), (h * 0.075).max(9.0 * s));
    let (a1, d1) = p.metrics(px1, 3);
    let (a2, d2) = p.metrics(px2, 5);
    let mut title = if has { m.title.clone() } else { "Nothing playing".to_string() };
    while !title.is_empty() && p.width_k(&title, px1, 3) > room { title.pop(); }
    p.text_k(pm, &title, pad, pad + (a1 - d1) / 2.0, px1, cd.ink, 3);
    if has { caption(p, pm, &m.artist, pad, pad + (a1 - d1) + 2.0 * s + (a2 - d2) / 2.0, px2, s, cd.dim, room); }
    // how far along, in dots
    let count = (((w - 2.0 * pad) / (h * 0.07).max(6.0 * s)).floor() as usize).max(8);
    let d = (w - 2.0 * pad) / count as f32;
    let frac = if m.len > 0.0 { (m.pos / m.len).min(1.0) as f32 } else { 0.0 };
    let head = (frac * (count - 1) as f32).round() as usize;
    for i in 0..count {
        let r = d * if i == head { 0.4 } else { 0.25 };
        dot(pm, pad + i as f32 * d + d / 2.0, h - pad - d / 2.0, r, if i == head { cd.accent } else if i < head { cd.ink } else { cd.off });
    }
    out
}

/// a reading as a ring of dots round its number (MetricDot): the CPU, memory, temperature, disk
/// or the battery
pub fn metric(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, kind: &str) {
    let cd = card(p, pm, w, h, s, n);
    let b = (kind == "battery").then(crate::wfaces::battery);
    let value = match (kind, &b) { (_, Some(b)) => b.level, ("ram", _) => n.sys.mem, ("temp", _) => (n.sys.temp / 100.0).min(1.0), ("disk", _) => { let (u, a) = crate::wfaces::disk(); if a > 0 { u as f32 / a as f32 } else { 0.0 } } _ => n.sys.cpu };
    let number = if kind == "temp" { format!("{}°", n.sys.temp.round()) } else { format!("{}", (value * 100.0).round()) };
    let name = match (kind, &b) { (_, Some(b)) => if b.charging { "CHARGING" } else { "BATTERY" }, ("ram", _) => "RAM", ("temp", _) => "TEMP", ("disk", _) => "DISK", _ => "CPU" };
    let side = w.min(h);
    let lit = (value.clamp(0.0, 1.0) * 32.0).round() as usize;
    for i in 0..32 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 32.0 * std::f32::consts::TAU;
        dot(pm, w / 2.0 + a.cos() * side * 0.39, h / 2.0 + a.sin() * side * 0.39, side * 0.0225, if i < lit { if i + 1 == lit { cd.accent } else { cd.ink } } else { cd.off });
    }
    let cell = fit_cell(&number, side * 0.52, side * 0.3);
    let (nw, nh) = (text_w(&number, cell), (7.0 * cell).ceil());
    let ny = h / 2.0 - side * 0.04 - nh / 2.0;
    dots(pm, &number, (w - nw) / 2.0, ny, cell, cd.ink, Color::TRANSPARENT);
    let px = (side * 0.07).max(9.0 * s);
    let (a, de) = p.metrics(px, 5);
    let cw = caption_w(p, name, px, 1.5 * s);
    caption(p, pm, name, (w - cw) / 2.0, ny + nh + side * 0.04 + (a - de) / 2.0, px, 1.5 * s, cd.dim, w);
}

pub fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now) {
    let cd = card(p, pm, w, h, s, n);
    let full = match n.o["fullAt"].as_str().and_then(|v| v.parse::<u64>().ok()).or(n.o["fullAt"].as_u64()) { Some(hours) if hours > 0 => hours * 3600, _ => if d.goal > 0 { d.goal } else { 8 * 3600 } }.max(1);
    let lit = ((d.total as f32 / full as f32 * 16.0).round() as usize).min(16);
    let over = d.total > full;
    let t = format!("{}:{:02}", d.total / 3600, d.total % 3600 / 60);
    let cell = fit_cell(&t, w * 0.74, h * 0.36);
    let nh = (7.0 * cell).ceil();
    dots(pm, &t, (w - text_w(&t, cell)) / 2.0, h * 0.16, cell, cd.ink, Color::TRANSPARENT);
    let unit = w * 0.74 / 16.0;
    let (dd, sp) = (unit * 0.65, unit * 0.35);
    let mx = (w - (16.0 * dd + 15.0 * sp)) / 2.0;
    let my = h * 0.16 + nh + h * 0.09;
    for i in 0..16 { dot(pm, mx + i as f32 * (dd + sp) + dd / 2.0, my + dd / 2.0, dd / 2.0, if i < lit { if over || i + 1 == lit { cd.accent } else { cd.ink } } else { cd.off }); }
    let px = (h * 0.075).max(9.0 * s);
    let (a, de) = p.metrics(px, 5);
    let cw = caption_w(p, "SCREEN TIME", px, 1.5 * s);
    caption(p, pm, "SCREEN TIME", (w - cw) / 2.0, my + dd + h * 0.07 + (a - de) / 2.0, px, 1.5 * s, cd.dim, w);
}

/// the fingerprint reader's finger in a grid of dots, each fading over to its place in the tick
pub fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n);
    let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
    let side = w.min(h);
    let size = side * 0.8;
    let (x0, y0) = ((w - size) / 2.0 + shake * side * 0.09, (h - size) / 2.0);
    const N: usize = 15;
    let cmid = (N - 1) as f32 / 2.0;
    // (part of the fingerprint: ridges two dots apart, arched over the top half and running
    // straight down the lower one, inside a finger's outline)
    let ridge = |i: usize, j: usize| {
        let (dx, dy) = (i as f32 - cmid, j as f32 - cmid * 0.86);
        if dx.abs() > cmid * 0.9 || dy > cmid * 1.12 { return false; }
        let r = if dy <= 0.0 { dx.hypot(dy * 1.05) } else { dx.abs() };
        r <= cmid * 0.92 && (r.round() as i32) % 2 == 0
    };
    // (… or of the tick)
    let tick = |i: usize, j: usize| {
        let (u, v) = (i as f32 / (N - 1) as f32, j as f32 / (N - 1) as f32);
        let d = |ax: f32, ay: f32, bx: f32, by: f32| {
            let (px, py) = (bx - ax, by - ay);
            let t = (((u - ax) * px + (v - ay) * py) / (px * px + py * py)).clamp(0.0, 1.0);
            (u - ax - px * t).hypot(v - ay - py * t)
        };
        d(0.2, 0.54, 0.42, 0.76).min(d(0.42, 0.76, 0.82, 0.28)) < 0.062
    };
    let k = ok.clamp(0.0, 1.0);
    let ink = if wrong { c(0xff, 0x4d, 0x5e, 255) } else { cd.ink };
    let faint = !(n.fp.there || n.fp.st != 0 || n.editing);
    let (cell, rad) = (size / N as f32, size / N as f32 * 0.36);
    for j in 0..N { for i in 0..N {
        let on = if ridge(i, j) { 1.0 - k } else { 0.0 } + if tick(i, j) { k } else { 0.0 };
        let (cx, cy) = (x0 + (i as f32 + 0.5) * cell, y0 + (j as f32 + 0.5) * cell);
        if on > 0.02 {
            // (waiting: a band of brighter dots drifts down it, like a scan)
            let scan = if n.fp.st == 1 && k < 0.05 { 0.25 * (1.0 - (j as f32 / (N - 1) as f32 - breath).abs() * 5.0).max(0.0) } else { 0.0 };
            let a = ((if faint { 0.35 } else { 0.78 + scan }) * on + if k > 0.5 { 0.2 * on } else { 0.0 }).min(1.0);
            dot(pm, cx, cy, rad, cd.off);
            dot(pm, cx, cy, rad, alpha(if k > 0.5 { c(255, 255, 255, 255) } else { ink }, a));
        } else { dot(pm, cx, cy, rad, cd.off); }
    } }
}
