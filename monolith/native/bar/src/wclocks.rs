//! More clock looks: Word clock (the time spelled out in a grid of letters), Flip (split-flap
//! cards that flip over), Orbit (hours, minutes and seconds circling as dots), Binary (columns of
//! dots) and Day (how much of the day has gone). Each takes the clock's Main and Accent colours.
use crate::i18n::Caps as _;
use crate::draw::{c, Painter};
use crate::faces::{alpha, circle, inks, opt_on, plate, stroke, Now};
use crate::wfaces::{lh, shadowed};
use tiny_skia::{Color, PathBuilder, PixmapMut};

/// a flip clock is turning a card: drawn every frame meanwhile
pub static MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn hours(n: &Now) -> u32 { n.hms.0 }

// ── word clock ──

/// the letters, a row each (the lit words are found in them by place)
const GRID: [&str; 10] = ["ITLISASAMPM", "ACQUARTERDC", "TWENTYFIVEX", "HALFSTENFTO", "PASTERUNINE", "ONESIXTHREE", "FOURFIVETWO", "EIGHTELEVEN", "SEVENTWELVE", "TENSEOCLOCK"];

/// where each word is: (row, first letter, length)
fn word_at(w: &str) -> Option<(usize, usize, usize)> {
    Some(match w {
        "IT" => (0, 0, 2), "IS" => (0, 3, 2),
        "A" => (1, 0, 1), "QUARTER" => (1, 2, 7), "TWENTY" => (2, 0, 6), "FIVE_M" => (2, 6, 4),
        "HALF" => (3, 0, 4), "TEN_M" => (3, 5, 3), "TO" => (3, 9, 2), "PAST" => (4, 0, 4),
        "NINE" => (4, 7, 4), "ONE" => (5, 0, 3), "SIX" => (5, 3, 3), "THREE" => (5, 6, 5),
        "FOUR" => (6, 0, 4), "FIVE" => (6, 4, 4), "TWO" => (6, 8, 3), "EIGHT" => (7, 0, 5),
        "ELEVEN" => (7, 5, 6), "SEVEN" => (8, 0, 5), "TWELVE" => (8, 5, 6), "TEN" => (9, 0, 3),
        "OCLOCK" => (9, 5, 6),
        _ => return None,
    })
}

/// the five minutes the time is in (10:04 is 10:00): the word clocks' rule, the bar's too, and the
/// minutes past it as the dots. Rounded to the nearest, 10:03 and 10:04 were "five past" with no
/// dot lit, and the bar (by the second) could say another time than the widget (#479, #480)
pub fn five_mark(m: u32) -> (u32, u32) { (m / 5 * 5 % 60, m % 5) }

/// the words that say the time, in five minutes (five_mark)
fn time_words(h: u32, m: u32) -> Vec<&'static str> {
    let m5 = five_mark(m).0;
    let hr = if m5 > 30 { (h + 1) % 12 } else { h % 12 };
    let mut v = vec!["IT", "IS"];
    match m5 {
        0 => {}
        5 => v.extend(["FIVE_M", "PAST"]), 10 => v.extend(["TEN_M", "PAST"]), 15 => v.extend(["A", "QUARTER", "PAST"]),
        20 => v.extend(["TWENTY", "PAST"]), 25 => v.extend(["TWENTY", "FIVE_M", "PAST"]), 30 => v.extend(["HALF", "PAST"]),
        35 => v.extend(["TWENTY", "FIVE_M", "TO"]), 40 => v.extend(["TWENTY", "TO"]), 45 => v.extend(["A", "QUARTER", "TO"]),
        50 => v.extend(["TEN_M", "TO"]), _ => v.extend(["FIVE_M", "TO"]),
    }
    v.push(["TWELVE", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE", "TEN", "ELEVEN"][hr as usize]);
    if m5 == 0 { v.push("OCLOCK"); }
    v
}

/// Word clock: the time spelled out, its letters lit in a grid of dim ones
pub fn words(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, _) = inks(p, n);
    let said = time_words(hours(n), n.hms.1);
    let lit: Vec<(usize, usize, usize)> = said.iter().filter_map(|w| word_at(w)).collect();
    // (the hour's word: in the accent colour when there is one)
    let hour_word = said.iter().rev().find(|w| **w != "OCLOCK").and_then(|w| word_at(w));
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(26.0));
    let (cols, rows) = (11.0, 10.0);
    let inset = w.min(h) * 0.07;
    let cell = ((w - 2.0 * inset) / cols).min((h - 2.0 * inset) / rows);
    let (x0, y0) = ((w - cell * cols) / 2.0, (h - cell * rows) / 2.0);
    let px = cell * 0.82;
    let dim = alpha(main, 0.2);
    let accent_on = n.o["accentColor"].as_str().is_some_and(|v| !v.is_empty());
    shadowed(pm, cell * 0.04, cell * 0.12, 0.45, |pm| {
        for (r, line) in GRID.iter().enumerate() {
            for (k, ch) in line.chars().enumerate() {
                let on = lit.iter().any(|(lr, a, l)| *lr == r && k >= *a && k < a + l);
                let col = if on { if accent_on && hour_word.is_some_and(|(hr, a, l)| hr == r && k >= a && k < a + l) { accent } else { main } } else { dim };
                let mut b = [0u8; 4];
                let t = ch.encode_utf8(&mut b);
                let tw = p.width_k(t, px, if on { 3 } else { 0 });
                p.text_k(pm, t, x0 + (k as f32 + 0.5) * cell - tw / 2.0, y0 + (r as f32 + 0.5) * cell, px, col, if on { 3 } else { 0 });
            }
        }
    });
    // (the minutes past the five: four dots in the corners, as word clocks have)
    let extra = five_mark(n.hms.1).1;
    let d = cell * 0.12;
    let e = inset * 0.5;
    for (i, (cx, cy)) in [(e, e), (w - e, e), (w - e, h - e), (e, h - e)].into_iter().enumerate() {
        circle(pm, cx, cy, d * 0.6, if (i as u32) < extra { accent } else { alpha(main, 0.12) });
    }
}

// ── flip ──

thread_local! {
    /// each flip clock's digits as shown, and when each last changed (to turn it over), by its
    /// size and 12-hour setting (two clocks showing different hours don't turn each other)
    static FLIP: std::cell::RefCell<std::collections::HashMap<(u32, u32, bool), ([u32; 4], [Option<(u32, std::time::Instant)>; 4])>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Flip: the hours and minutes on split-flap cards; a digit that changes flips over
pub fn flip(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, _) = inks(p, n);
    let hr = hours(n);
    let digits = [hr / 10, hr % 10, n.hms.1 / 10, n.hms.1 % 10];
    let dur = if crate::draw::animations_on() { crate::draw::ms(520.0) } else { 0.0 };
    // (each digit's flip: from what it was, how far over 0..1)
    let flips: [(u32, f32); 4] = FLIP.with(|all| {
        let mut all = all.borrow_mut();
        let f = all.entry((w as u32, h as u32, crate::faces::hour12(n.o))).or_insert(([99; 4], [None; 4]));
        let mut out = [(0, 1.0); 4];
        for i in 0..4 {
            if f.0[i] != digits[i] {
                if f.0[i] != 99 && dur > 0.0 { f.1[i] = Some((f.0[i], std::time::Instant::now())); }
                f.0[i] = digits[i];
            }
            out[i] = match f.1[i] { Some((old, t0)) => { let k = (t0.elapsed().as_secs_f32() / dur).min(1.0); if k >= 1.0 { f.1[i] = None; } (old, k) } None => (digits[i], 1.0) };
        }
        out
    });
    let moving = flips.iter().any(|f| f.1 < 1.0);
    MOVING.store(moving, std::sync::atomic::Ordering::Relaxed);
    let gap = (w * 0.025).max(3.0 * s);
    let pair_gap = gap * 3.0;
    let cw = ((w - 2.0 * gap - pair_gap) / 4.0).min(h * 0.72);
    let ch = (cw * 1.42).min(h);
    let total = 4.0 * cw + 2.0 * gap + pair_gap;
    let (x0, y0) = ((w - total) / 2.0, (h - ch) / 2.0);
    let r = cw * 0.14;
    let card = p.colors.m("surface_container_high", (34, 34, 38), 1.0);
    let card_dark = p.colors.m("surface_container", (24, 24, 28), 1.0);
    let px = ch * 0.78;
    let mid = y0 + ch / 2.0;
    // a digit's half (top or bottom) on a card at (x, y0)
    let half = |p: &mut Painter, pm: &mut PixmapMut, x: f32, d: u32, top: bool, squash: f32| {
        // (squash: the flap's height, 1 flat open, 0 edge-on)
        let hh = ch / 2.0 * squash;
        if hh < 0.5 { return; }
        let y = if top { mid - hh } else { mid };
        let mut layer = match tiny_skia::Pixmap::new(cw.ceil().max(1.0) as u32, (ch / 2.0).ceil().max(1.0) as u32) { Some(l) => l, None => return };
        {
            let mut lm = layer.as_mut();
            // (the card's half: its round corners only on the outer side)
            Painter::pill(&mut lm, 0.0, if top { 0.0 } else { -r }, cw, ch / 2.0 + r, r, if top { card } else { card_dark });
            let t = d.to_string();
            let tw = p.width_k(&t, px, 3);
            p.text_k(&mut lm, &t, (cw - tw) / 2.0, if top { ch / 2.0 } else { 0.0 }, px, main, 3);
        }
        let sy = squash.max(0.001);
        pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(1.0, 0.0, 0.0, sy, x, y), None);
    };
    shadowed(pm, 3.0 * s, 8.0 * s, 0.5, |pm| {
        for (i, (old, k)) in flips.iter().enumerate() {
            let x = x0 + i as f32 * (cw + gap) + if i >= 2 { pair_gap - gap } else { 0.0 };
            let new = digits[i];
            if *k >= 1.0 {
                half(p, pm, x, new, true, 1.0);
                half(p, pm, x, new, false, 1.0);
            } else {
                // (behind: the new top and the old bottom; the flap: the old top folding down,
                // then the new bottom unfolding)
                half(p, pm, x, new, true, 1.0);
                half(p, pm, x, *old, false, 1.0);
                if *k < 0.5 { half(p, pm, x, *old, true, 1.0 - k * 2.0); } else { half(p, pm, x, new, false, (k - 0.5) * 2.0); }
            }
            // (the split across the middle)
            let mut pb = PathBuilder::new();
            pb.move_to(x, mid);
            pb.line_to(x + cw, mid);
            if let Some(path) = pb.finish() { stroke(pm, &path, c(0, 0, 0, 150), (1.5 * s).max(1.0)); }
        }
    });
    // (the colon between the pairs, in the accent)
    let cx = x0 + 2.0 * cw + gap + pair_gap / 2.0;
    for f in [-0.16, 0.16] { circle(pm, cx, mid + ch * f, (cw * 0.06).max(2.0 * s), accent); }
    let _ = lh;
}

// ── orbit ──

/// Orbit: three rings, the hours, minutes and seconds each a dot going round its own; the time
/// in the middle
pub fn orbit(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, subc) = inks(p, n);
    let side = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    plate(p, pm, cx - side / 2.0, cy - side / 2.0, side, side, s, n, side / s / 2.0);
    let side = side * 0.9;
    let (hh, mm, ss) = n.hms;
    let secs = opt_on(n.o, "showSeconds", true);
    let rings: Vec<(f32, f32, f32, Color)> = {
        let mut v = vec![(side * 0.46, (hh % 12) as f32 / 12.0 + mm as f32 / 720.0, side * 0.035, accent), (side * 0.36, mm as f32 / 60.0 + ss as f32 / 3600.0, side * 0.028, main)];
        if secs { v.push((side * 0.27, ss as f32 / 60.0, side * 0.02, alpha(main, 0.8))); }
        v
    };
    let line = (side * 0.006).max(1.0 * s);
    shadowed(pm, 1.5 * s, 6.0 * s, 0.5, |pm| {
        for (r, frac, dot, col) in &rings {
            let mut pb = PathBuilder::new();
            pb.push_circle(cx, cy, *r);
            if let Some(path) = pb.finish() { stroke(pm, &path, alpha(main, 0.18), line); }
            // (the part gone round: a trail)
            let a0 = -std::f32::consts::FRAC_PI_2;
            let a1 = a0 + frac * std::f32::consts::TAU;
            let mut pb = PathBuilder::new();
            let steps = ((frac * 120.0).ceil() as usize).max(1);
            for i in 0..=steps { let a = a0 + (a1 - a0) * i as f32 / steps as f32; let (x, y) = (cx + r * a.cos(), cy + r * a.sin()); if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); } }
            if *frac > 0.002 { if let Some(path) = pb.finish() { stroke(pm, &path, alpha(*col, 0.45), line * 1.6); } }
            circle(pm, cx + r * a1.cos(), cy + r * a1.sin(), *dot, *col);
        }
        let t = format!("{:02}:{:02}", hh, mm);
        let px = side * 0.16;
        let tw = p.width_k(&t, px, 3);
        crate::digitfade::text_k(p, pm, 0, &t, cx - tw / 2.0, cy, px, main, 3);
        if side / s >= 150.0 {
            let d = crate::stats::date();
            let dpx = side * 0.055;
            let dw = p.width_k(&d, dpx, 0);
            p.text_k(pm, &d, cx - dw / 2.0, cy + px * 0.75, dpx, subc, 0);
        }
    });
}

// ── binary ──

/// Binary: each digit of the time a column of dots (8, 4, 2, 1 from the top), lit for its value
pub fn binary(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, subc) = inks(p, n);
    let secs = opt_on(n.o, "showSeconds", true);
    let (hh, mm, ss) = n.hms;
    let mut digits = vec![hh / 10, hh % 10, mm / 10, mm % 10];
    if secs { digits.extend([ss / 10, ss % 10]); }
    let label = opt_on(n.o, "showDigits", true);
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(26.0));
    let inset = (w.min(h) * 0.12).max(8.0 * s);
    let (w0, h0) = (w, h);
    let (w, h) = (w - 2.0 * inset, h - 2.0 * inset);
    let cols = digits.len() as f32;
    let groups = (digits.len() / 2) as f32;
    let foot = if label { 0.22 } else { 0.0 };
    let cell = (w / (cols + (groups - 1.0) * 0.6)).min(h / (4.0 + foot * 4.0));
    let gw = cell * (cols + (groups - 1.0) * 0.6);
    let (x0, y0) = ((w0 - gw) / 2.0, (h0 - cell * (4.0 + foot * 4.0)) / 2.0);
    shadowed(pm, 1.5 * s, 6.0 * s, 0.5, |pm| {
        for (i, d) in digits.iter().enumerate() {
            let x = x0 + (i as f32 + (i / 2) as f32 * 0.6 + 0.5) * cell;
            // (a digit changing: each dot that turns on or off fades over)
            let ch = char::from_digit(*d, 10).unwrap_or('0');
            let was = crate::digitfade::step(0, i, ch).map(|(w, u)| (w.to_digit(10).unwrap_or(0), u));
            let lit = if i / 2 == 0 { accent } else { main };
            for b in 0..4u32 {
                let on = d & (8 >> b) != 0;
                let y = y0 + (b as f32 + 0.5) * cell;
                let k = match was {
                    Some((w, u)) if (w & (8 >> b) != 0) != on => { let (oa, _, na, _) = crate::digitfade::fade(u); if on { na } else { oa } }
                    _ => if on { 1.0 } else { 0.0 },
                };
                circle(pm, x, y, cell * 0.34, crate::draw::lerp(alpha(main, 0.16), lit, k));
            }
            if label {
                let t = d.to_string();
                let px = cell * 0.5;
                let tw = p.width_k(&t, px, 3);
                crate::digitfade::text_k(p, pm, 1 + i as u32, &t, x - tw / 2.0, y0 + cell * 4.0 + cell * foot * 2.0, px, subc, 3);
            }
        }
    });
}

// ── day ──

/// Day: the time, and how much of the day has gone as a bar from midnight to midnight (the hours
/// marked, now a dot), with the part of the day it's in
pub fn day(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, subc) = inks(p, n);
    let (hh, mm, ss) = n.hms;
    let frac = (hh as f32 * 3600.0 + mm as f32 * 60.0 + ss as f32) / 86400.0;
    let h12 = crate::faces::hour12(n.o);
    let t = crate::clockfmt::hm_as(h12, hh, mm);
    let part = match hh { 5..=11 => "Morning", 12..=16 => "Afternoon", 17..=20 => "Evening", _ => "Night" };
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(26.0));
    let pad = (h * 0.16).max(10.0 * s);
    let tpx = (h * 0.38).min(w * 0.15);
    let bar_h = (h * 0.09).max(4.0 * s);
    let bar_y = h - pad - bar_h * 2.2;
    shadowed(pm, 1.5 * s, 6.0 * s, 0.5, |pm| {
        let tl = lh(p, tpx, 3);
        crate::digitfade::text_k(p, pm, 0, &t, pad, pad + tl / 2.0, tpx, main, 3);
        // (the part of the day and how much has gone, right of the time: as much as fits)
        let tw = p.width_k(&t, tpx, 3);
        let ipx = (tpx * 0.32).max(9.0 * s);
        let pct = format!("{}%", (frac * 100.0).round() as u32);
        let room = w - 2.0 * pad - tw - pad;
        for (top, bottom) in [(part.to_string(), format!("{pct} of the day")), (part.to_string(), pct.clone()), (String::new(), pct.clone())] {
            let iw = p.width_k(&top, ipx, 5).max(p.width_k(&bottom, ipx, 0));
            if iw > room { continue; }
            let il = lh(p, ipx, 5);
            let (tw2, bw) = (p.width_k(&top, ipx, 5), p.width_k(&bottom, ipx, 0));
            if top.is_empty() { p.text_k(pm, &bottom, w - pad - bw, pad + tl / 2.0, ipx, subc, 0); }
            else {
                p.text_k(pm, &top, w - pad - tw2, pad + tl / 2.0 - il * 0.75, ipx, main, 5);
                p.text_k(pm, &bottom, w - pad - bw, pad + tl / 2.0 + il * 0.75, ipx, subc, 0);
            }
            break;
        }
        let (bx, bw) = (pad, w - 2.0 * pad);
        Painter::pill(pm, bx, bar_y, bw, bar_h, bar_h / 2.0, alpha(main, 0.14));
        Painter::pill(pm, bx, bar_y, (bw * frac).max(bar_h), bar_h, bar_h / 2.0, accent);
        // (the hours: a tick every three, the noon one longer)
        for k in 1..8 {
            let x = bx + bw * k as f32 / 8.0;
            let tall = if k == 4 { bar_h * 1.1 } else { bar_h * 0.6 };
            Painter::pill(pm, x - 0.75 * s, bar_y + bar_h + bar_h * 0.35, 1.5 * s, tall, 0.75 * s, alpha(main, 0.35));
        }
        circle(pm, bx + bw * frac, bar_y + bar_h / 2.0, bar_h * 0.95, main);
    });
}

// ── tuner ──

/// where a time `mins` (minutes since midnight) sits on the dial, the time now under the needle at
/// `cx`: `hour` px to the hour. The nearest of its days: 23:50 is just left of 00:10
pub(crate) fn dial_x(cx: f32, hour: f32, now: f32, mins: f32) -> f32 {
    let mut d = mins - now;
    if d > 720.0 { d -= 1440.0; } else if d < -720.0 { d += 1440.0; }
    cx + d * hour / 60.0
}

/// Tuner: the time and the date over a dial that slides under a fixed needle, a tick every ten
/// minutes and a number at each hour; the dial fades out towards both ends
pub fn tuner(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let base = crate::draw::themed(26.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let (main, accent, subc) = inks(p, n);
    let z = (w / 360.0).min(h / 130.0).max(0.05);
    let side = crate::draw::pad_in(crate::faces::plate_r(n.o, base, w / s, h / s), w / s, h / s, 16.0 * z / s) * s;
    let top = 14.0 * z;
    let h12 = crate::faces::hour12(n.o);
    let t = crate::clockfmt::hm_as(h12, n.hms.0, n.hms.1);
    let tpx = 38.0 * z;
    let tl = lh(p, tpx, 3);
    crate::digitfade::text_k(p, pm, 0, &t, side, top + tl / 2.0, tpx, main, 3);
    let d = crate::wfaces::today();
    let date = format!("{} {} {}", crate::wfaces::day(d.wday).chars().take(3).collect::<String>(), d.mday, crate::wfaces::month3(d.mon));
    let dpx = 13.0 * z;
    let dw = p.width_k(&date, dpx, 0);
    if dw < w - 2.0 * side - p.width_k(&t, tpx, 3) - 10.0 * z { p.text_k(pm, &date, w - side - dw, top + tl * 0.62, dpx, subc, 0); }
    // the dial, on a layer of its own (it fades towards its ends)
    let (x0, x1) = (side, w - side);
    let (cx, hour) = ((x0 + x1) / 2.0, 36.0 * z);
    let ty = h - 14.0 * z - 42.0 * z;
    let now = (n.hms.0 * 60 + n.hms.1) as f32;
    let Some(mut layer) = tiny_skia::Pixmap::new(pm.width(), pm.height()) else { return };
    {
        let mut lm = layer.as_mut();
        let reach = ((x1 - x0) / 2.0 / hour * 6.0).ceil() as i32 + 1;
        let near = (now / 10.0).round() as i32;
        let npx = 11.0 * z;
        for k in near - reach..=near + reach {
            let mins = (k * 10).rem_euclid(1440);
            let x = dial_x(cx, hour, now, mins as f32);
            if x < x0 - hour || x > x1 + hour { continue; }
            if mins % 60 == 0 {
                Painter::pill_plain(&mut lm, x - z, ty, 2.0 * z, 14.0 * z, z, subc);
                let hr = mins as u32 / 60;
                let label = if h12 { (if hr % 12 == 0 { 12 } else { hr % 12 }).to_string() } else { format!("{hr:02}") };
                let lw = p.width_k(&label, npx, 0);
                p.text_k(&mut lm, &label, x - lw / 2.0, ty + 14.0 * z + 5.0 * z + lh(p, npx, 0) / 2.0, npx, subc, 0);
            } else {
                Painter::pill_plain(&mut lm, x - 0.5 * z, ty, z.max(1.0), 8.0 * z, 0.5 * z, alpha(main, 0.3));
            }
        }
    }
    // (its outer 16 % at each end: fading to nothing; past the dial's ends, nothing)
    let (pw, ph) = (layer.width() as usize, layer.height() as usize);
    let fade = ((x1 - x0) * 0.16).max(1.0);
    let rows = (ty.floor().max(0.0) as usize).min(ph)..ph;
    let data = layer.data_mut();
    for x in 0..pw {
        let xc = x as f32 + 0.5;
        let k = ((xc - x0) / fade).min((x1 - xc) / fade).clamp(0.0, 1.0);
        if k >= 1.0 { continue; }
        let k = (k * 256.0) as u32;
        for y in rows.clone() { let i = (y * pw + x) * 4; for c in &mut data[i..i + 4] { *c = ((*c as u32 * k) >> 8) as u8; } }
    }
    crate::draw::blit_over(pm, &layer, 0, 0, None);
    // the needle: it never moves, the time now is under it
    Painter::pill_plain(pm, cx - z, ty - 6.0 * z, 2.0 * z, 40.0 * z, z, accent);
}

// ── outline ──

/// what's left of a picture's coverage `a` (w × h) `t` pixels in from its edge: each pixel the
/// least of those within `t` of it
fn worn(a: &[u8], w: usize, h: usize, t: f32) -> Vec<u8> {
    let r = t.ceil().max(1.0) as i32;
    let reach: Vec<(i32, i32)> = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| ((dx * dx + dy * dy) as f32).sqrt() <= t + 0.25).collect();
    let mut out = vec![0u8; a.len()];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = y as usize * w + x as usize;
            if a[i] == 0 { continue; }
            let mut least = a[i];
            for (dx, dy) in &reach {
                let (nx, ny) = (x + dx, y + dy);
                let v = if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 { 0 } else { a[ny as usize * w + nx as usize] };
                if v < least { least = v; if v == 0 { break; } }
            }
            out[i] = least;
        }
    }
    out
}
/// the edge of what's drawn in `layer`, `t` pixels thick and nothing inside, in place of it
pub(crate) fn hollow(layer: &mut tiny_skia::Pixmap, t: f32) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let a: Vec<u8> = layer.data().chunks_exact(4).map(|px| px[3]).collect();
    let inner = worn(&a, w, h, t);
    for (i, px) in layer.data_mut().chunks_exact_mut(4).enumerate() {
        if a[i] == 0 { continue; }
        // (premultiplied: every channel by what's kept of its alpha)
        let keep = (a[i] - inner[i]) as u32;
        for c in px.iter_mut() { *c = (*c as u32 * keep / a[i] as u32) as u8; }
    }
}

/// Outline: the hours filled, the minutes only their outline, the day and the date in spaced
/// capitals under them. No card: straight on the wallpaper, over a soft shadow
pub fn outline(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (main, accent, subc) = inks(p, n);
    // (no Accent colour picked: the outline in the ink too, as drawn)
    let line = if crate::faces::opt_str(n.o, "accentColor", "").is_empty() { main } else { accent };
    let z = (w / 300.0).min(h / 150.0).max(0.05);
    let show_date = opt_on(n.o, "showDate", true);
    let k = crate::wfaces::font(p, n, 3);
    let (hh, mm) = (format!("{:02}", n.hms.0), format!("{:02}", n.hms.1));
    let room_h = if show_date { h * 0.74 } else { h * 0.94 };
    let mut px = room_h / (lh(p, 100.0, k) / 100.0).max(0.5) * 1.16;
    let tw = p.width_k(&hh, px, k) + p.width_k(&mm, px, k);
    if tw > w * 0.94 { px *= w * 0.94 / tw; }
    let (wh, wm) = (p.width_k(&hh, px, k), p.width_k(&mm, px, k));
    let x0 = (w - wh - wm) / 2.0;
    let mid = if show_date { h * 0.42 } else { h * 0.5 };
    let thick = (px * 0.02).max(1.0);
    shadowed(pm, 2.0 * s, 8.0 * s, 0.45, |pm| {
        crate::digitfade::text_k(p, pm, 0, &hh, x0, mid, px, main, k);
        // (the minutes drawn whole on a layer, then all but their edge taken out)
        if let Some(mut layer) = tiny_skia::Pixmap::new(pm.width(), pm.height()) {
            crate::digitfade::text_k(p, &mut layer.as_mut(), 1, &mm, x0 + wh, mid, px, line, k);
            hollow(&mut layer, thick);
            crate::draw::blit_over(pm, &layer, 0, 0, None);
        }
        if show_date {
            let d = crate::wfaces::today();
            let t = format!("{} · {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon)).caps();
            let (mut cpx, mut gap) = (12.0 * z, 3.0 * z);
            let count = t.chars().count().saturating_sub(1) as f32;
            let full = p.width_k(&t, cpx, 0) + gap * count;
            if full > w * 0.94 { let f = w * 0.94 / full; cpx *= f; gap *= f; }
            let mut x = (w - p.width_k(&t, cpx, 0) - gap * count) / 2.0;
            let y = (mid + px * 0.5 + (h - mid - px * 0.5) * 0.5).min(h - lh(p, cpx, 0) * 0.6);
            for ch in t.chars() { let mut b = [0u8; 4]; x = p.text_k(pm, ch.encode_utf8(&mut b), x, y, cpx, subc, 0) + gap; }
        }
    });
}

#[cfg(test)]
mod looks_test {
    #[test]
    fn the_dial_has_now_under_its_needle() {
        // (16:42 now: 17:00 is 18 minutes on, 36 px an hour: 10.8 px right of the needle)
        let now = (16 * 60 + 42) as f32;
        assert_eq!(super::dial_x(180.0, 36.0, now, now), 180.0);
        assert!((super::dial_x(180.0, 36.0, now, 17.0 * 60.0) - 190.8).abs() < 0.01);
        // (around midnight the nearest one: 00:10 is twenty minutes after 23:50, not a day before)
        assert!((super::dial_x(180.0, 36.0, 23.0 * 60.0 + 50.0, 10.0) - 192.0).abs() < 0.01);
        assert!((super::dial_x(180.0, 36.0, 10.0, 23.0 * 60.0 + 50.0) - 168.0).abs() < 0.01);
    }

    #[test]
    fn an_outline_keeps_the_edge_and_empties_the_middle() {
        // (a filled square 20 across: its edge stays 2 thick, its middle goes)
        let mut l = tiny_skia::Pixmap::new(40, 40).unwrap();
        for y in 10..30 { for x in 10..30 { let i = (y * 40 + x) * 4; l.data_mut()[i..i + 4].copy_from_slice(&[255, 255, 255, 255]); } }
        super::hollow(&mut l, 2.0);
        let a = |x: usize, y: usize| l.data()[(y * 40 + x) * 4 + 3];
        assert_eq!(a(20, 20), 0, "the middle is empty");
        assert_eq!((a(10, 20), a(11, 20)), (255, 255), "the edge stays");
        assert_eq!(a(13, 20), 0, "three in it's empty already");
        assert_eq!(a(5, 5), 0, "nothing where nothing was");
    }
}

#[cfg(test)]
mod words_test {
    #[test]
    fn the_five_minutes_and_the_dots() {
        // (10:03 and 10:04: ten o'clock and three, four dots; 10:05 five past with none (#479))
        assert_eq!(super::five_mark(3), (0, 3));
        assert_eq!(super::five_mark(4), (0, 4));
        assert_eq!(super::five_mark(5), (5, 0));
        assert_eq!(super::five_mark(59), (55, 4));
        assert!(super::time_words(10, 4).contains(&"OCLOCK"));
        assert!(super::time_words(10, 35).contains(&"ELEVEN"));
        assert!(super::time_words(10, 34).contains(&"TEN"));
    }
}
