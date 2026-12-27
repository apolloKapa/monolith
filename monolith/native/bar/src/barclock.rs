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

/// a clock was painted off the bar (a preview) since this was last cleared
pub static SAMPLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Settings' last picture had a clock in it: it follows the seconds while it does
pub static IN_SETTINGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the time's parts: hours as shown ("9" or "09"), two-digit hours, minutes, seconds, AM / PM
struct Time { hh: String, hh2: String, mm: String, ss: String, ap: &'static str, h: u32, m: u32, sec: u32 }

/// the clock module's inside, from `x` (drawn when `pm` is given); its width. `room`: the bar's
/// height less 14; `date`: the weekday's name and "28 Nov"
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, hms: (u32, u32, u32), date: (&str, &str), bar: Option<usize>) -> f32 {
    // (a clock shown in Settings, the preview's or a theme's card: Settings is drawn again each second)
    if pm.is_some() && bar.is_none() { SAMPLED.store(true, std::sync::atomic::Ordering::Relaxed); }
    // (its digits fade as they change; a preview's stay still. Each theme its own places: one
    // picked anew starts settled)
    crate::digitfade::scope(bar.filter(|_| pm.is_some()).map(|b| crate::digitfade::bar(b) ^ ((o.theme.len() as u64) << 32) ^ ((o.stack as u64) << 36)));
    let (text, sub, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let hr = if o.h12 { if hms.0 % 12 == 0 { 12 } else { hms.0 % 12 } } else { hms.0 };
    let t = Time { hh: if o.h12 { hr.to_string() } else { format!("{hr:02}") }, hh2: format!("{hr:02}"), mm: format!("{:02}", hms.1), ss: format!("{:02}", hms.2), ap: if hms.0 < 12 { "AM" } else { "PM" }, h: hms.0, m: hms.1, sec: hms.2 };
    let stacked_date = o.date && !o.inline;
    let mut cx = x;
    // the time
    cx += match o.theme.as_str() {
        "pill" => pills(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "segment" => segments(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "flip" => flips(p, pm.as_deref_mut(), cx, mid, s, room, o, &t, bar),
        "dots" => dots(p, pm.as_deref_mut(), cx, mid, s, room, o, &t),
        "analog" => analog(p, pm.as_deref_mut(), cx, mid, s, room, o, &t, bar),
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
                if let Some(pm) = pm.as_deref_mut() { for (i, l) in parts.iter().enumerate() { let lw = p.width_k(l, px, 3); crate::digitfade::text_k(p, pm, i as u32, l, cx + (w - lw) / 2.0, top + lh * (i as f32 + 0.5), px, text, 3); } }
                w
            } else {
                let mut line = parts.join(":");
                if o.h12 { line.push(' '); line.push_str(t.ap); }
                let px = if stacked_date { 16.0 } else { 14.0 } * s;
                if let Some(pm) = pm.as_deref_mut() { crate::digitfade::text_k(p, pm, 0, &line, cx, mid, px, text, 3); }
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
        let line = if o.weekday { format!("{} {}", short_day(date.0), date.1) } else { date.1.to_string() };
        if let Some(pm) = pm.as_deref_mut() { p.text(pm, &line, cx, mid, 11.0 * s, sub, false); }
        cx += p.width(&line, 11.0 * s);
    }
    let _ = accent;
    crate::digitfade::scope(None);
    cx - x
}

/// the weekday's short name in your language, from its long one. (Its first three letters were
/// "Paz" for both Sunday and Monday in Turkish, and the whole name in Japanese)
fn short_day(long: &str) -> String {
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    match DAYS.iter().find(|d| crate::i18n::tr(d) == long || **d == long) {
        Some(d) => crate::i18n::tr(&d[..3]).to_string(),
        None => long.chars().take(3).collect(),
    }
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
                    crate::digitfade::text_k(p, pm, (ri * 2 + i) as u32, label, cx + (pw - tw) / 2.0, y + h / 2.0, px, if *strong { on_accent } else { text }, 3);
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
            crate::digitfade::text_k(p, pm, i as u32, label, cx + (w - tw) / 2.0, mid, px, if *strong { on_accent } else { text }, 3);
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
    // (`was`: the digit it's changing from, and how far: segments going out fade down, coming in
    // fade up, in the middle of the change)
    let digit = |pm: &mut PixmapMut, x: f32, d: usize, was: Option<(usize, f32)>| {
        let on = ON[d.min(9)];
        let shade = |k: char| -> Color {
            let now = on.contains(k);
            match was {
                Some((w, u)) if ON[w.min(9)].contains(k) != now => {
                    let (oa, _, na, _) = crate::digitfade::fade(u);
                    crate::draw::lerp(unlit, lit, if now { na } else { oa })
                }
                _ => if now { lit } else { unlit },
            }
        };
        let seg = |pm: &mut PixmapMut, k: char, sx: f32, sy: f32, sw: f32, sh: f32| Painter::pill(pm, x + sx, top + sy, sw, sh, sw.min(sh) / 2.0, shade(k));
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
            if let Some(pm) = pm.as_deref_mut() {
                let was = crate::digitfade::step(i as u32, j, ch).map(|(w, u)| (w.to_digit(10).unwrap_or(0) as usize, u));
                digit(pm, cx, ch.to_digit(10).unwrap_or(0) as usize, was);
            }
            cx += w;
        }
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 3.0 * s);
    cx - x
}

thread_local! {
    /// the flip cards on their way, by bar and card: what it shows, what it showed, since when
    static FLIPS: std::cell::RefCell<std::collections::HashMap<(usize, usize), (char, char, std::time::Instant)>> = std::cell::RefCell::new(Default::default());
    /// the dial's hands on their way, by bar and hand: from, to (degrees), since when
    static HANDS: std::cell::RefCell<std::collections::HashMap<(usize, usize), (f32, f32, std::time::Instant)>> = std::cell::RefCell::new(Default::default());
}

/// how long a flap takes to fall (seconds; the shell's flipMs: 170 ms by the animation speed, at
/// least 120; 0 with animations off) and the whole flip: the fall, the landing, its little bounce
fn flip_s() -> (f32, f32) {
    let f = if crate::draw::animations_on() { (0.170 * crate::draw::anim_scale()).max(0.120) } else { 0.0 };
    (f, f * FLIP_WHOLE)
}
const FLIP_WHOLE: f32 = 1.0 + 0.8 + 0.28 + 0.28;
/// a hand's turn to its new place (the shell's shortMs)
fn hand_s() -> f32 { crate::draw::ms(260.0) }

/// a card flipping or a hand turning (not a digit fading)
pub fn moving_own() -> bool {
    let (_, whole) = flip_s();
    let hand = hand_s();
    FLIPS.with(|f| f.borrow().values().any(|c| c.2.elapsed().as_secs_f32() < whole)) || HANDS.with(|h| h.borrow().values().any(|c| c.2.elapsed().as_secs_f32() < hand))
}

/// a card flipping or a hand turning on some bar: another frame wanted
pub fn moving() -> bool {
    let (_, whole) = flip_s();
    let hand = hand_s();
    FLIPS.with(|f| f.borrow().values().any(|c| c.2.elapsed().as_secs_f32() < whole)) || HANDS.with(|h| h.borrow().values().any(|c| c.2.elapsed().as_secs_f32() < hand)) || crate::digitfade::moving()
}

/// where a flip is `u` flap-falls into it: the old top half's fall (Some: 0 standing … 90 edge on)
/// or the new bottom half's landing (90 edge on … 0 down, to 14 back up and down again)
fn flip_at(u: f32) -> (Option<f32>, f32) {
    if u < 1.0 { return (Some(90.0 * u * u), 90.0); }
    let u = u - 1.0;
    if u < 0.8 { let t = u / 0.8; return (None, 90.0 * (1.0 - t * t)); }
    let u = u - 0.8;
    if u < 0.28 { let t = u / 0.28; return (None, 14.0 * (1.0 - (1.0 - t) * (1.0 - t))); }
    let t = ((u - 0.28) / 0.28).min(1.0);
    (None, 14.0 * (1.0 - t * t))
}

/// a card standing still: two halves, the upper a little lighter, its digit
#[allow(clippy::too_many_arguments)]
fn flip_card(p: &mut Painter, pm: &mut PixmapMut, x: f32, top: f32, w: f32, h: f32, r: f32, px: f32, ch: char, s: f32, cols: (Color, Color, Color)) {
    let mid = top + h / 2.0;
    Painter::pill(pm, x, top, w, h, r, cols.0);
    Painter::pill(pm, x, top, w, h / 2.0 + r, r, cols.1);
    Painter::pill(pm, x, mid, w, r.min(h / 2.0), 0.0, cols.0);
    let c = ch.to_string();
    let tw = p.width_k(&c, px, 3);
    p.text_k(pm, &c, x + (w - tw) / 2.0, mid + 0.5 * s, px, cols.2, 3);
}

/// rows `from..to` of a picture darkened by `k` (a flap's shadow: the colour less, as solid as it was)
fn shade_rows(px: &mut [u8], w: usize, from: usize, to: usize, k: f32) {
    if k <= 0.004 { return; }
    let m = ((1.0 - k.clamp(0.0, 1.0)) * 256.0) as u32;
    for c in px[from * w * 4..to * w * 4].chunks_exact_mut(4) { for b in &mut c[..3] { *b = ((*b as u32 * m) >> 8) as u8; } }
}

/// half a card turned about the seam (row `hinge`): the rows of `src` on that side squeezed to
/// `cos` of their height towards the seam, darkened by `shade`, laid over `out`
#[allow(clippy::too_many_arguments)]
fn flap(out: &mut [u8], src: &[u8], w: usize, h: usize, hinge: usize, upper: bool, cos: f32, shade: f32) {
    if cos <= 0.02 { return; }
    let m = ((1.0 - shade.clamp(0.0, 1.0)) * 256.0) as u32;
    let rows = if upper { hinge } else { h - hinge };
    let shown = ((rows as f32 * cos).ceil() as usize).min(rows);
    for k in 0..shown {
        // (this far from the seam on the screen, that far on the card)
        let far = (k as f32 + 0.5) / cos - 0.5;
        if far > rows as f32 - 0.5 { break; }
        let (a, t) = (far.floor().max(0.0) as usize, (far - far.floor()).clamp(0.0, 1.0));
        let b = (a + 1).min(rows - 1);
        let row = |i: usize| if upper { hinge - 1 - i } else { hinge + i };
        let (ra, rb, y) = (row(a.min(rows - 1)), row(b), row(k));
        let (wa, wb) = (((1.0 - t) * 256.0) as u32, (t * 256.0) as u32);
        for x in 0..w {
            let (ia, ib, io) = ((ra * w + x) * 4, (rb * w + x) * 4, (y * w + x) * 4);
            let al = (src[ia + 3] as u32 * wa + src[ib + 3] as u32 * wb) >> 8;
            if al == 0 { continue; }
            for c in 0..3 {
                let v = (((src[ia + c] as u32 * wa + src[ib + c] as u32 * wb) >> 8) * m) >> 8;
                out[io + c] = (v + out[io + c] as u32 * (255 - al) / 255).min(255) as u8;
            }
            out[io + 3] = (al + out[io + 3] as u32 * (255 - al) / 255).min(255) as u8;
        }
    }
}

/// a split-flap display, a card for each digit. When a digit changes, the top half of the old card
/// falls forward (darkening as it turns away from the light) and the new card's bottom half lands
/// over the old one, shadowing it as it comes, with a little bounce (the shell's FlipCard). `bar`:
/// the bar it's on (None, a preview: no flipping)
#[allow(clippy::too_many_arguments)]
fn flips(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time, bar: Option<usize>) -> f32 {
    let text = p.colors.text;
    let frame = { let f = p.colors.frame(); Color::from_rgba(f.red(), f.green(), f.blue(), 1.0).unwrap_or(f) };
    let tint = |k: f32| crate::draw::lerp(frame, Color::from_rgba(text.red(), text.green(), text.blue(), 1.0).unwrap_or(text), k);
    let h = (room * 0.94).round() * s;
    let w = (h * 0.7).round();
    let r = (h * 0.14).max(1.5 * s);
    let px = (h * 0.72).round();
    let cols = (tint(0.18), tint(0.24), text);
    let (fall_s, whole_s) = flip_s();
    let mut cx = x;
    let mut n = 0usize;
    let pairs: Vec<&str> = [t.hh2.as_str(), t.mm.as_str()].into_iter().chain(o.seconds.then_some(t.ss.as_str())).collect();
    for (i, v) in pairs.iter().enumerate() {
        if i > 0 { cx += 4.0 * s; }
        for (j, ch) in v.chars().enumerate() {
            if j > 0 { cx += 1.5 * s; }
            if let Some(pm) = pm.as_deref_mut() {
                let top = mid - h / 2.0;
                // (its digit changed: the flip starts, from what it showed; one still on its way
                // starts again from there)
                let going = bar.filter(|_| fall_s > 0.0).and_then(|id| FLIPS.with(|f| {
                    let mut f = f.borrow_mut();
                    let now = std::time::Instant::now();
                    let e = f.entry((id, n)).or_insert((ch, ch, now - std::time::Duration::from_secs(60)));
                    if e.0 != ch { *e = (ch, e.0, now); }
                    let gone = e.2.elapsed().as_secs_f32();
                    (gone < whole_s).then_some((e.1, gone / fall_s))
                }));
                match going {
                    None => flip_card(p, pm, cx, top, w, h, r, px, ch, s, cols),
                    Some((was, u)) => {
                        // (both cards drawn where this one stands, to the same part of a pixel, then
                        // put together half by half)
                        let (ix, iy) = (cx.floor(), top.floor());
                        let (cw, chh) = ((cx - ix + w).ceil() as u32 + 1, (top - iy + h).ceil() as u32 + 1);
                        let (Some(mut new), Some(mut old)) = (tiny_skia::Pixmap::new(cw, chh), tiny_skia::Pixmap::new(cw, chh)) else { cx += w; n += 1; continue };
                        flip_card(p, &mut new.as_mut(), cx - ix, top - iy, w, h, r, px, ch, s, cols);
                        flip_card(p, &mut old.as_mut(), cx - ix, top - iy, w, h, r, px, was, s, cols);
                        let (wu, hu) = (cw as usize, chh as usize);
                        let hinge = ((mid - iy).round() as usize).clamp(1, hu - 1);
                        // behind: the new top half, and the old bottom half until the new one has landed
                        let mut out = new.data().to_vec();
                        out[hinge * wu * 4..].copy_from_slice(&old.data()[hinge * wu * 4..]);
                        let (fall, land) = flip_at(u);
                        match fall {
                            Some(fall) => {
                                // (the falling flap's shadow on the card underneath, lifting as it goes)
                                shade_rows(&mut out, wu, 0, hinge, 0.3 * (1.0 - fall / 90.0));
                                flap(&mut out, old.data(), wu, hu, hinge, true, fall.to_radians().cos(), 0.45 * fall.to_radians().sin());
                            }
                            None => {
                                shade_rows(&mut out, wu, hinge, hu, 0.28 * (1.0 - land.clamp(0.0, 90.0) / 90.0));
                                flap(&mut out, new.data(), wu, hu, hinge, false, land.to_radians().cos(), 0.4 * land.max(0.0).to_radians().sin());
                            }
                        }
                        new.data_mut().copy_from_slice(&out);
                        crate::draw::blit_over(pm, &new, ix as i32, iy as i32, None);
                    }
                }
                Painter::pill(pm, cx + s, mid - 0.5 * s, w - 2.0 * s, 1.0 * s, 0.0, Color::from_rgba8(0, 0, 0, 140));
            }
            cx += w;
            n += 1;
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
    // (`tag`: which part of the time; a digit that changes trades its dots, digitfade::dot)
    let word = |pm: Option<&mut PixmapMut>, x: f32, t: &str, col: Color, tag: u32| -> f32 {
        let mut pm = pm;
        let mut cx = x;
        for (k, ch) in t.chars().enumerate() {
            let Some((_, g)) = DOTS.iter().find(|g| g.0 == ch) else { continue };
            if k > 0 { cx += cell; }
            if let Some(pm) = pm.as_deref_mut() {
                let going = crate::digitfade::step(tag, k, ch).and_then(|(was, u)| DOTS.iter().find(|g| g.0 == was).map(|o| (o.1, u)));
                for (row, line) in g.iter().enumerate() { for (c, b) in line.chars().enumerate() {
                    let (dx, dy) = (cx + c as f32 * cell + cell / 2.0, top + row as f32 * cell + cell / 2.0);
                    match going {
                        None => if b == '#' { Painter::pill(pm, dx - d / 2.0, dy - d / 2.0, d, d, d / 2.0, col); },
                        Some((old, u)) => {
                            let was_on = old.get(row).and_then(|l| l.as_bytes().get(c)).is_some_and(|x| *x == b'#');
                            if let Some((size, drop, a)) = crate::digitfade::dot(was_on, b == '#', row, c, u) {
                                let dd = d * size;
                                Painter::pill(pm, dx - dd / 2.0, dy + drop * cell - dd / 2.0, dd, dd, dd / 2.0, alpha(col, a));
                            }
                        }
                    }
                } }
            }
            cx += g[0].len() as f32 * cell;
        }
        cx - x
    };
    let mut cx = x;
    cx += word(pm.as_deref_mut(), cx, &t.hh2, text, 0) + cell;
    cx += word(pm.as_deref_mut(), cx, ":", red, 9) + cell;
    cx += word(pm.as_deref_mut(), cx, &t.mm, text, 1);
    if o.seconds {
        cx += cell;
        cx += word(pm.as_deref_mut(), cx, ":", red, 9) + cell;
        cx += word(pm.as_deref_mut(), cx, &t.ss, text, 2);
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, cell);
    cx - x
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn analog(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, room: f32, o: &Opts, t: &Time, bar: Option<usize>) -> f32 {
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
        // (a hand turns to its new place the short way, a little past and back, as the shell's
        // did: Easing.OutBack over shortMs. A preview's stand still)
        let len = hand_s();
        let turn = |hand: usize, to: f32| -> f32 {
            let Some(id) = bar.filter(|_| len > 0.0) else { return to };
            HANDS.with(|hs| {
                let mut hs = hs.borrow_mut();
                let now = std::time::Instant::now();
                let e = hs.entry((id, hand)).or_insert((to, to, now - std::time::Duration::from_secs(60)));
                let at = |e: &(f32, f32, std::time::Instant)| {
                    let k = (e.2.elapsed().as_secs_f32() / len).min(1.0);
                    let (c1, c3, u) = (1.70158f32, 2.70158f32, k - 1.0);
                    e.0 + (e.1 - e.0) * (1.0 + c3 * u * u * u + c1 * u * u)
                };
                if (e.1 - to).abs() > 0.01 {
                    let from = at(e);
                    // (the short way round: 354° to 0° is 6° on, not 354° back)
                    let step = (to - from + 540.0).rem_euclid(360.0) - 180.0;
                    *e = (to - step, to, now);
                }
                at(e)
            })
        };
        line(pm, turn(0, ((t.h % 12) as f32 + mins / 60.0) * 30.0), 0.0, d * 0.25, 2.5 * s, text);
        line(pm, turn(1, mins * 6.0), 0.0, d * 0.37, 1.6 * s, accent);
        if o.seconds { line(pm, turn(2, t.sec as f32 * 6.0), 0.0, d * 0.4, 1.0 * s, danger); }
        Painter::pill(pm, cx - 1.5 * s, cy - 1.5 * s, 3.0 * s, 3.0 * s, 1.5 * s, text);
    }
    d
}

fn words(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, t: &Time) -> f32 {
    let (sub, accent) = (p.colors.dim, p.colors.accent);
    const NAMES: [&str; 12] = ["twelve", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven"];
    // (the word clock widget's rule: the five minutes it's in (#480))
    let m = crate::wclocks::five_mark(t.m).0;
    let mut h = t.h;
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
                // (a bit that changes fades between lit and unlit)
                let was = crate::digitfade::step(i as u32, j, ch).map(|(w, u)| (w.to_digit(10).unwrap_or(0), u));
                for row in 0..4u32 {
                    let bit = 3 - row;
                    if bit >= bits { continue; }
                    let now = (d >> bit) & 1 == 1;
                    let col = match was {
                        Some((w, u)) if ((w >> bit) & 1 == 1) != now => { let (oa, _, na, _) = crate::digitfade::fade(u); crate::draw::lerp(unlit, lit, if now { na } else { oa }) }
                        _ => if now { lit } else { unlit },
                    };
                    Painter::pill(pm, cx, top + row as f32 * (dot + 2.0 * s), dot, dot, dot / 2.0, col);
                }
            }
            cx += dot;
        }
    }
    cx += meridiem(p, pm, cx, mid, s, o, t, 5.0 * s);
    cx - x
}

#[cfg(test)]
mod flip_test {
    use super::*;
    /// a flip: the old top half falls from standing to edge on, the new bottom half lands from
    /// edge on, goes a little past and comes back down
    #[test]
    fn a_flap_falls_then_the_new_one_lands_with_a_bounce() {
        assert_eq!(flip_at(0.0), (Some(0.0), 90.0));
        let (f, _) = flip_at(0.5);
        assert!(f.is_some_and(|f| (f - 22.5).abs() < 0.01));
        assert!(flip_at(0.999).0.is_some_and(|f| f > 89.0));
        assert_eq!(flip_at(1.0), (None, 90.0));
        assert!(flip_at(1.79).1 < 3.0);
        let (_, top) = flip_at(1.8 + 0.28);
        assert!((top - 14.0).abs() < 0.01, "{top}");
        assert!(flip_at(FLIP_WHOLE).1.abs() < 0.01);
    }
    /// a flap edge on isn't drawn; lying flat it's the card's own half, row for row
    #[test]
    fn a_flap_lying_flat_is_the_half_itself() {
        let (w, h, hinge) = (3usize, 8usize, 4usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i / (w * 4) * 20) as u8 }).collect();
        let mut out = vec![0u8; w * h * 4];
        flap(&mut out, &src, w, h, hinge, false, 0.0, 0.0);
        assert!(out.iter().all(|b| *b == 0));
        flap(&mut out, &src, w, h, hinge, false, 1.0, 0.0);
        assert_eq!(&out[hinge * w * 4..], &src[hinge * w * 4..]);
        assert!(out[..hinge * w * 4].iter().all(|b| *b == 0));
        // (half way down: only the rows nearest the seam are covered)
        let mut out = vec![0u8; w * h * 4];
        flap(&mut out, &src, w, h, hinge, true, 0.5, 0.0);
        assert!(out[..(hinge - 2) * w * 4].iter().all(|b| *b == 0));
        assert!(out[(hinge - 1) * w * 4 + 3] == 255);
    }
}
