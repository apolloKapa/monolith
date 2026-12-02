//! The bar's clock (the shell's island/BarClock.qml and IslandBar's clock module): the time drawn
//! in the theme picked (Settings → Bar → Clock): plain digits, pills, a seven-segment display,
//! flip cards, a dot matrix, a little dial, in words, or in binary; with its seconds, 12-hour
//! time, the hours over the minutes, and the date beside it or stacked after it, as set.

use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;

/// the clock's parts as set (bar.clock.*; unset, they follow the old presets of bar.clockStyle)
#[derive(Clone, PartialEq, Debug)]
pub struct Opts { pub theme: String, pub seconds: bool, pub date: bool, pub inline: bool, pub weekday: bool, pub stack: bool, pub h12: bool }

impl Opts {
    pub fn load(bar: &serde_json::Value) -> Opts {
        let style = bar["clockStyle"].as_str().unwrap_or("stacked");
        let c = &bar["clock"];
        let on = |k: &str, d: bool| c[k].as_bool().unwrap_or(d);
        let theme = c["theme"].as_str().filter(|t| ["digital", "pill", "segment", "flip", "dots", "analog", "words", "binary"].contains(t)).unwrap_or("digital").to_string();
        Opts { theme, seconds: on("seconds", style == "seconds"), date: on("date", style == "stacked" || style == "full"),
            inline: c["dateLayout"].as_str().unwrap_or(if style == "full" { "inline" } else { "stacked" }) == "inline", weekday: on("weekday", true), stack: on("stackTime", false), h12: on("hour12", false) }
    }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

const DOTS: &[(char, [&str; 7])] = &[
    ('0', [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."]), ('1', ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."]),
    ('2', [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"]), ('3', ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."]),
    ('4', ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."]), ('5', ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."]),
    ('6', ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."]), ('7', ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."]),
    ('8', [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."]), ('9', [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."]),
    (':', [".", ".", "#", ".", "#", ".", "."]),
];

/// the time's parts: hours as shown ("9" or "09"), two-digit hours, minutes, seconds, AM / PM
struct Time { hh: String, hh2: String, mm: String, ss: String, ap: &'static str, h: u32, m: u32, sec: u32 }

/// the clock module's inside, from `x` (drawn when `pm` is given); its width. `room`: the bar's
/// height less 14; `date`: the weekday's name and "28 Nov"
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, hms: (u32, u32, u32), date: (&str, &str)) -> f32 {
    let (text, sub, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let hr = if o.h12 { if hms.0 % 12 == 0 { 12 } else { hms.0 % 12 } } else { hms.0 };
    let t = Time { hh: if o.h12 { hr.to_string() } else { format!("{hr:02}") }, hh2: format!("{hr:02}"), mm: format!("{:02}", hms.1), ss: format!("{:02}", hms.2), ap: if hms.0 < 12 { "AM" } else { "PM" }, h: hms.0, m: hms.1, sec: hms.2 };
    let stacked_date = o.date && !o.inline;
    let mut cx = x;
    // the time
    cx += match o.theme.as_str() {
        "pill" => pills(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "segment" => segments(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "flip" => flips(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "dots" => dots(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "analog" => analog(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "words" => words(p, pm.as_deref_mut(), cx, mid, s, &t),
        "binary" => binary(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        _ => {
            // plain digits: on one line, or the hours over the minutes
            let mut parts = vec![t.hh.clone(), t.mm.clone()];
            if o.seconds { parts.push(t.ss.clone()); }
            if o.stack {
                if o.h12 { parts.push(t.ap.to_string()); }
                let px = if o.seconds || o.h12 { 9.0 } else { 12.0 } * s;
                let lh = px * 0.82 * 1.25;
                let w = parts.iter().map(|l| p.width_k(l, px, 3)).fold(0.0f32, f32::max);
                let top = mid - lh * parts.len() as f32 / 2.0;
                if let Some(pm) = pm.as_deref_mut() { for (i, l) in parts.iter().enumerate() { let lw = p.width_k(l, px, 3); p.text_k(pm, l, cx + (w - lw) / 2.0, top + lh * (i as f32 + 0.5), px, text, 3); } }
                w
            } else {
                let mut line = parts.join(":");
                if o.h12 { line.push(' '); line.push_str(t.ap); }
                let px = if stacked_date { 16.0 } else { 14.0 } * s;
                if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &line, cx, mid, px, text, 3); }
                p.width_k(&line, px, 3)
            }
        }
    };
    // the date: the weekday over the day, or all of it after the time
    if stacked_date {
        cx += 6.0 * s;
        let px = 10.0 * s;
        let w = if o.weekday { p.width_k(date.0, px, 5) } else { 0.0 }.max(p.width(date.1, px));
        if let Some(pm) = pm.as_deref_mut() {
            if o.weekday { p.text_k(pm, date.0, cx, mid - 6.0 * s, px, sub, 5); p.text(pm, date.1, cx, mid + 6.0 * s, px, sub, false); }
            else { p.text(pm, date.1, cx, mid, px, sub, false); }
        }
        cx += w;
    } else if o.date {
        cx += 6.0 * s;
        let line = if o.weekday { format!("{} {}", date.0.chars().take(3).collect::<String>(), date.1) } else { date.1.to_string() };
        if let Some(pm) = pm.as_deref_mut() { p.text(pm, &line, cx, mid, 11.0 * s, sub, false); }
        cx += p.width(&line, 11.0 * s);
    }
    let _ = accent;
    cx - x
}

/// AM or PM after the time, small
fn meridiem(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, o: &Opts, t: &Time, gap: f32) -> f32 {
    if !o.h12 { return 0.0; }
    let sub = p.colors.dim;
    if let Some(pm) = pm { p.text_k(pm, t.ap, x + gap, mid, 9.0 * s, sub, 3); }
    gap + p.width_k(t.ap, 9.0 * s, 3)
}

#[allow(clippy::too_many_arguments)]
fn pills(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let (text, accent) = (p.colors.text, p.colors.accent);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let parts: Vec<(&str, bool)> = [(t.hh.as_str(), true), (t.mm.as_str(), false)].into_iter().chain(o.seconds.then_some((t.ss.as_str(), false))).collect();
    // (Hours over minutes: the pills in a column, each half as tall, the seconds' beside the minutes')
    if o.stack {
        // (two rows in the bar's whole height: `room` is it less 14)
        let h = ((room + 10.0 - 2.0) / 2.0).round().max(9.0) * s;
        let px = (h * 0.66).round();
        let digit = "0123456789".chars().map(|c| p.width_k(&c.to_string(), px, 3)).fold(0.0f32, f32::max);
        let pw = (h * 1.5).max((digit * 2.0).ceil() + h * 0.5);
        let rows: [Vec<(&str, bool)>; 2] = [parts[..1].to_vec(), parts[1..].to_vec()];
        let mut widest = 0.0f32;
        for (ri, row) in rows.iter().enumerate() {
            let y = mid - h - 1.0 * s + ri as f32 * (h + 2.0 * s);
            let mut cx = x;
            for (i, (label, strong)) in row.iter().enumerate() {
                if i > 0 { cx += 2.0 * s; }
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, cx, y, pw, h, h / 2.0, if *strong { accent } else { alpha(text, 0.11) });
                    let tw = p.width_k(label, px, 3);
                    p.text_k(pm, label, cx + (pw - tw) / 2.0, y + h / 2.0, px, if *strong { on_accent } else { text }, 3);
                }
                cx += pw;
            }
            widest = widest.max(cx - x);
        }
        // (the first row's pill centred over the second row's when that has more)
        return widest + meridiem(p, pm, x + widest, mid, s, o, t, 3.0 * s);
    }
    let h = (room * 0.78).round() * s;
    let px = (h * 0.6).round();
    let digit = "0123456789".chars().map(|c| p.width_k(&c.to_string(), px, 3)).fold(0.0f32, f32::max);
    let mut cx = x;
    for (i, (label, strong)) in parts.iter().enumerate() {
        let w = (h * 1.25).max((digit * label.len().max(2) as f32).ceil() + h * 0.6);
        if i > 0 { cx += 3.0 * s; }
        if let Some(pm) = pm.as_deref_mut() {
            Painter::pill(pm, cx, mid - h / 2.0, w, h, h / 2.0, if *strong { accent } else { alpha(text, 0.11) });
            let tw = p.width_k(label, px, 3);
            p.text_k(pm, label, cx + (w - tw) / 2.0, mid, px, if *strong { on_accent } else { text }, 3);
        }
        cx += w;
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 3.0 * s);
    cx - x
}

#[allow(clippy::too_many_arguments)]
fn segments(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let (lit, unlit) = (p.colors.accent, alpha(p.colors.text, 0.12));
    let h = (room * 0.72).round() * s;
    let w = (h * 0.55).round();
    let th = (h * 0.13).round().max(2.0 * s);
    let top = mid - h / 2.0;
    const ON: [&str; 10] = ["abcdef", "bc", "abdeg", "abcdg", "bcfg", "acdfg", "acdefg", "abc", "abcdefg", "abcdfg"];
    let digit = |pm: &mut PixmapMut, x: f32, d: usize| {
        let on = ON[d.min(9)];
        let seg = |pm: &mut PixmapMut, k: char, sx: f32, sy: f32, sw: f32, sh: f32| Painter::pill(pm, x + sx, top + sy, sw, sh, sw.min(sh) / 2.0, if on.contains(k) { lit } else { unlit });
        seg(pm, 'a', th * 0.6, 0.0, w - th * 1.2, th);
        seg(pm, 'g', th * 0.6, (h - th) / 2.0, w - th * 1.2, th);
        seg(pm, 'd', th * 0.6, h - th, w - th * 1.2, th);
        seg(pm, 'f', 0.0, th * 0.6, th, h / 2.0 - th * 0.9);
        seg(pm, 'b', w - th, th * 0.6, th, h / 2.0 - th * 0.9);
        seg(pm, 'e', 0.0, h / 2.0 + th * 0.3, th, h / 2.0 - th * 0.9);
        seg(pm, 'c', w - th, h / 2.0 + th * 0.3, th, h / 2.0 - th * 0.9);
    };
    let mut cx = x;
    let pairs: Vec<&str> = [t.hh2.as_str(), t.mm.as_str()].into_iter().chain(o.seconds.then_some(t.ss.as_str())).collect();
    for (i, v) in pairs.iter().enumerate() {
        if i > 0 {
            // the colon: two dots
            cx += 3.0 * s;
            if let Some(pm) = pm.as_deref_mut() { for k in [0.3, 0.7] { Painter::pill(pm, cx, top + h * k - th / 2.0, th, th, th / 2.0, lit); } }
            cx += th + 3.0 * s;
        }
        for (j, ch) in v.chars().enumerate() {
            if j > 0 { cx += 2.0 * s; }
            if let Some(pm) = pm.as_deref_mut() { digit(pm, cx, ch.to_digit(10).unwrap_or(0) as usize); }
            cx += w;
        }
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 3.0 * s);
    cx - x
}

#[allow(clippy::too_many_arguments)]
fn flips(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let text = p.colors.text;
    let frame = { let f = p.colors.frame(); Color::from_rgba(f.red(), f.green(), f.blue(), 1.0).unwrap_or(f) };
    let tint = |k: f32| crate::draw::lerp(frame, Color::from_rgba(text.red(), text.green(), text.blue(), 1.0).unwrap_or(text), k);
    let h = (room * 0.94).round() * s;
    let w = (h * 0.7).round();
    let r = (h * 0.14).max(1.5 * s);
    let px = (h * 0.72).round();
    let mut cx = x;
    let pairs: Vec<&str> = [t.hh2.as_str(), t.mm.as_str()].into_iter().chain(o.seconds.then_some(t.ss.as_str())).collect();
    for (i, v) in pairs.iter().enumerate() {
        if i > 0 { cx += 4.0 * s; }
        for (j, ch) in v.chars().enumerate() {
            if j > 0 { cx += 1.5 * s; }
            if let Some(pm) = pm.as_deref_mut() {
                // (a card in two halves, the upper a little lighter, a dark line where they meet)
                Painter::pill(pm, cx, mid - h / 2.0, w, h, r, tint(0.18));
                Painter::pill(pm, cx, mid - h / 2.0, w, h / 2.0 + r, r, tint(0.24));
                Painter::pill(pm, cx, mid, w, r.min(h / 2.0), 0.0, tint(0.18));
                let c = ch.to_string();
                let tw = p.width_k(&c, px, 3);
                p.text_k(pm, &c, cx + (w - tw) / 2.0, mid + 0.5 * s, px, text, 3);
                Painter::pill(pm, cx + s, mid - 0.5 * s, w - 2.0 * s, 1.0 * s, 0.0, Color::from_rgba8(0, 0, 0, 140));
            }
            cx += w;
        }
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 4.0 * s);
    cx - x
}

#[allow(clippy::too_many_arguments)]
fn dots(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let text = p.colors.text;
    let red = p.colors.m("error", (215, 25, 33), 1.0);
    let cell = (room * 0.92 / 7.0).floor().max(2.0) * s;
    let d = cell * 0.86;
    let top = mid - cell * 3.5;
    let word = |pm: Option<&mut PixmapMut>, x: f32, t: &str, col: Color| -> f32 {
        let mut pm = pm;
        let mut cx = x;
        for (k, ch) in t.chars().enumerate() {
            let Some((_, g)) = DOTS.iter().find(|g| g.0 == ch) else { continue };
            if k > 0 { cx += cell; }
            if let Some(pm) = pm.as_deref_mut() {
                for (row, line) in g.iter().enumerate() { for (c, b) in line.chars().enumerate() { if b == '#' { Painter::pill(pm, cx + c as f32 * cell + (cell - d) / 2.0, top + row as f32 * cell + (cell - d) / 2.0, d, d, d / 2.0, col); } } }
            }
            cx += g[0].len() as f32 * cell;
        }
        cx - x
    };
    let mut cx = x;
    cx += word(pm.as_deref_mut(), cx, &t.hh2, text) + cell;
    cx += word(pm.as_deref_mut(), cx, ":", red) + cell;
    cx += word(pm.as_deref_mut(), cx, &t.mm, text);
    if o.seconds {
        cx += cell;
        cx += word(pm.as_deref_mut(), cx, ":", red) + cell;
        cx += word(pm.as_deref_mut(), cx, &t.ss, text);
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, cell);
    cx - x
}

#[allow(clippy::too_many_arguments)]
fn analog(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let (text, sub, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let d = room.round() * s;
    if let Some(pm) = pm {
        let (cx, cy) = (x + d / 2.0, mid);
        let (ow, oc) = crate::draw::outline(text, accent);
        Painter::pill(pm, x, mid - d / 2.0, d, d, d / 2.0, alpha(text, 0.11));
        if ow > 0.0 {
            // (the style's outline round the face)
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_circle(cx, cy, d / 2.0 - ow * s / 2.0);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(oc);
                paint.anti_alias = true;
                pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: ow * s, ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        }
        let line = |pm: &mut PixmapMut, a0: f32, r0: f32, r1: f32, w: f32, col: Color| {
            let a = (a0 - 90.0).to_radians();
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(cx + a.cos() * r0, cy + a.sin() * r0);
            pb.line_to(cx + a.cos() * r1, cy + a.sin() * r1);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(col);
                paint.anti_alias = true;
                pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: w, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        };
        // four marks, then the hands: hours, minutes in the accent, seconds in red
        for k in 0..4 { line(pm, k as f32 * 90.0, d * 0.42 - (d * 0.12).max(2.0 * s), d * 0.42, 1.5 * s, sub); }
        let mins = t.m as f32 + if o.seconds { t.sec as f32 / 60.0 } else { 0.0 };
        line(pm, ((t.h % 12) as f32 + mins / 60.0) * 30.0, 0.0, d * 0.25, 2.5 * s, text);
        line(pm, mins * 6.0, 0.0, d * 0.37, 1.6 * s, accent);
        if o.seconds { line(pm, t.sec as f32 * 6.0, 0.0, d * 0.4, 1.0 * s, danger); }
        Painter::pill(pm, cx - 1.5 * s, cy - 1.5 * s, 3.0 * s, 3.0 * s, 1.5 * s, text);
    }
    d
}

fn words(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, t: &Time) -> f32 {
    let (sub, accent) = (p.colors.dim, p.colors.accent);
    const NAMES: [&str; 12] = ["twelve", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven"];
    let mut m = ((t.m as f32 + t.sec as f32 / 60.0) / 5.0).round() as u32 * 5;
    let mut h = t.h;
    if m == 60 { m = 0; h += 1; }
    let lead = match m { 5 => "five past", 10 => "ten past", 15 => "quarter past", 20 => "twenty past", 25 => "twenty-five past", 30 => "half past", 35 => "twenty-five to", 40 => "twenty to", 45 => "quarter to", 50 => "ten to", 55 => "five to", _ => "" };
    if m > 30 { h += 1; }
    let name = NAMES[(h % 12) as usize];
    let parts: [(&str, bool); 3] = if m == 0 { [("", false), (name, true), ("o'clock", false)] } else { [(lead, false), (name, true), ("", false)] };
    let mut cx = x;
    let mut first = true;
    for (w, strong) in parts {
        if w.is_empty() { continue; }
        if !first { cx += 4.0 * s; }
        first = false;
        let (px, k) = if strong { (14.0 * s, 3) } else { (13.0 * s, 5) };
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, w, cx, mid, px, if strong { accent } else { sub }, k); }
        cx += p.width_k(w, px, k);
    }
    cx - x
}

#[allow(clippy::too_many_arguments)]
fn binary(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time) -> f32 {
    let (lit, unlit) = (p.colors.accent, alpha(p.colors.text, 0.12));
    let dot = ((room * 0.86 - 6.0) / 4.0).floor().max(3.0) * s;
    let top = mid - (4.0 * dot + 3.0 * 2.0 * s) / 2.0;
    let mut cx = x;
    let pairs: Vec<(&str, u32)> = [(t.hh2.as_str(), if o.h12 { 1 } else { 2 }), (t.mm.as_str(), 3)].into_iter().chain(o.seconds.then_some((t.ss.as_str(), 3))).collect();
    for (i, (v, tens_bits)) in pairs.iter().enumerate() {
        if i > 0 { cx += 5.0 * s; }
        for (j, ch) in v.chars().enumerate() {
            if j > 0 { cx += 2.0 * s; }
            let (d, bits) = (ch.to_digit(10).unwrap_or(0), if j == 0 { *tens_bits } else { 4 });
            if let Some(pm) = pm.as_deref_mut() {
                for row in 0..4u32 {
                    let bit = 3 - row;
                    if bit >= bits { continue; }
                    Painter::pill(pm, cx, top + row as f32 * (dot + 2.0 * s), dot, dot, dot / 2.0, if (d >> bit) & 1 == 1 { lit } else { unlit });
                }
            }
            cx += dot;
        }
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 5.0 * s);
    cx - x
}
