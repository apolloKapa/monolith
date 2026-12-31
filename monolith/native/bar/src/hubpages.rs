//! The pages of the newer control center (#120), each a set of cards: Controls, Overview, Monitor,
//! Network (netpage.rs draws its rows and forms), Media (mediapage.rs its Audio, Apps and Lyrics)
//! and Wellbeing. What moves by itself on them is put down as parts of hubart.rs.

use super::*;
use crate::draw::{lerp, mid as id, OUT_BACK, OUT_CUBIC, STANDARD};
use tiny_skia::{GradientStop, LinearGradient, Point, SpreadMode};

type Hits = Vec<(f32, f32, f32, f32, Hit)>;
type Box4 = (f32, f32, f32, f32);

/// where each disk is mounted, its filesystem, whether it's read-only (read with the disks)
static MOUNTS: std::sync::Mutex<Vec<(String, String, bool)>> = std::sync::Mutex::new(Vec::new());
pub fn mounts_read() {
    let l = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default().lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        Some((f.get(1)?.replace("\\040", " "), f.get(2)?.to_string(), f.get(3)?.split(',').any(|o| o == "ro")))
    }).collect();
    if let Ok(mut m) = MOUNTS.lock() { *m = l; }
}
fn mount(at: &str) -> Option<(String, bool)> { MOUNTS.lock().ok()?.iter().rev().find(|m| m.0 == at).map(|m| (m.1.clone(), m.2)) }

thread_local! {
    /// the clipboard entry just copied, and when
    static COPIED: std::cell::Cell<Option<(usize, std::time::Instant)>> = const { std::cell::Cell::new(None) };
    /// the month's public holidays (of which country and language, from which day)
    #[allow(clippy::type_complexity)]
    static HOLIDAYS: std::cell::RefCell<Option<((String, i64), std::collections::HashSet<i64>)>> = const { std::cell::RefCell::new(None) };
    /// the month's events (what said so, how many each day has)
    #[allow(clippy::type_complexity)]
    static EVENTS: std::cell::RefCell<Option<((u64, i64), std::collections::HashMap<i64, usize>)>> = const { std::cell::RefCell::new(None) };
}
pub fn copied(i: usize) { COPIED.set(Some((i, std::time::Instant::now()))); }

pub fn draw(p: &mut Painter, pm: &mut PixmapMut, v: &View, at: Box4, s: f32, hits: &mut Hits) {
    let k = inks(p);
    match v.tab {
        0 => controls(p, pm, v, at, s, &k, hits),
        1 => overview(p, pm, v, at, s, &k, hits),
        2 => monitor(p, pm, v, at, s, &k),
        5 => network(p, pm, v, at, s),
        6 => song_page(p, pm, v, at, s, &k),
        _ => wellbeing(p, pm, v, at, s, &k),
    }
}

// ── small parts ──

/// how round a card is (px)
fn round(w: f32, h: f32, s: f32) -> f32 { crate::draw::capped(card_r(w, h) * s, || crate::draw::corner_now(18.0 * s, w * s, h * s)) }
/// a card's wash: from one corner to the other
fn wash(pm: &mut PixmapMut, (x, y, w, h): Box4, s: f32, c0: Color, c1: Color) {
    let r = round(w, h, s);
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    let rgba = |c: Color| [c.red(), c.green(), c.blue(), c.alpha()];
    let key = ("hubwash", bits(&[x, y, w, h, s, r]), bits(&rgba(c0)), bits(&rgba(c1)));
    let area = ((x * s).floor() as i32, (y * s).floor() as i32, ((x + w) * s).ceil() as i32, ((y + h) * s).ceil() as i32);
    // (kept: a slope over a card this big takes longer than the rest of the page)
    crate::kept::over(pm, key, area, |pm| washed(pm, (x, y, w, h), s, r, c0, c1));
}
fn washed(pm: &mut PixmapMut, (x, y, w, h): Box4, s: f32, r: f32, c0: Color, c1: Color) {
    let Some(path) = rrect((x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, r) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let Some(sh) = LinearGradient::new(Point::from_xy(x * s, y * s), Point::from_xy((x + w * 0.62) * s, (y + h) * s), vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)], SpreadMode::Pad, Transform::identity()) else { return };
    paint.shader = sh;
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}
/// how round a smaller box on a card is, in proportion as well: never rounder than its card (its
/// words stood outside it at high Roundness)
fn inner_r(h: f32) -> f32 { crate::draw::theme_corner(h, 4.0).min(crate::draw::held_corner(11.0, h * 0.2)) }
/// how much further in a card's content goes only once Roundness is turned up
fn more_in(w: f32, h: f32, base: f32) -> f32 { if crate::draw::turned_up() { into(w, h, base) } else { 0.0 } }
/// a smaller box on a card
fn inner(pm: &mut PixmapMut, (x, y, w, h): Box4, s: f32, k: &Ink) { crate::draw::capped(inner_r(h) * s, || edged(pm, x, y, w, h, 11.0, s, alpha(k.high, 0.75), k.line)); }
/// a line of text that fits (smaller first, then cut); how wide it came out
#[allow(clippy::too_many_arguments)]
fn say(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, wt: u8, room: f32, col: Color, s: f32) -> f32 {
    if room <= 4.0 { return 0.0; }
    let z = fit_px_k(p, t, px, room, s, wt).max((px * 0.82).max(8.0));
    let t = p.fit(t, z * s, wt, room * s);
    p.text_k(pm, &t, x * s, mid * s, z * s, col, wt);
    p.width_k(&t, z * s, wt) / s
}
/// the same, ending at `x`
#[allow(clippy::too_many_arguments)]
fn say_end(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, wt: u8, room: f32, col: Color, s: f32) -> f32 {
    let t = p.fit(t, px * s, wt, room * s);
    let w = tnum_w(p, &t, px * s, wt) / s;
    tnum(p, pm, &t, (x - w) * s, mid * s, px * s, col, wt);
    w
}
/// a card's icon and its name in capitals
#[allow(clippy::too_many_arguments)]
fn title(p: &mut Painter, pm: &mut PixmapMut, ic: &str, t: &str, x: f32, mid: f32, room: f32, s: f32, k: &Ink) {
    glyph(p, pm, ic, x + 7.5, mid, 15.0, k.accent, s);
    caps_px(p, pm, t, x + 21.0, mid, room - 21.0, 11.0, s, k.text);
}
fn chip_w(p: &mut Painter, t: &str, s: f32) -> f32 { p.width_k(t, 9.5 * s, 5) / s + 16.0 }
/// a small label with a line round it (`lit`: filled)
#[allow(clippy::too_many_arguments)]
fn chip(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, lit: bool, s: f32, k: &Ink) -> f32 {
    let w = chip_w(p, t, s);
    let line = if k.line.alpha() > 0.05 { k.line } else { alpha(k.text, 0.18) };
    crate::draw::capped(crate::draw::theme_corner(18.0, 2.0) * s, || edged(pm, x, mid - 9.0, w, 18.0, 9.0, s, if lit { alpha(k.accent, 0.26) } else { alpha(k.high, 0.6) }, if lit { alpha(k.accent, 0.55) } else { line }));
    p.text_k(pm, t, (x + 8.0) * s, mid * s, 9.5 * s, if lit { k.text } else { k.quiet }, 5);
    w
}
/// a level: a flat line, what's of it lit, a knob
#[allow(clippy::too_many_arguments)]
fn level(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, val: f32, grow: f32, col: Color, s: f32, k: &Ink) {
    let v = val.clamp(0.0, 1.0);
    Painter::pill_plain(pm, x * s, (mid - 3.0) * s, w * s, 6.0 * s, 3.0 * s, k.control);
    if v > 0.0 { Painter::pill_plain(pm, x * s, (mid - 3.0) * s, (w * v).max(6.0) * s, 6.0 * s, 3.0 * s, col); }
    let d = 13.0 + 3.0 * grow;
    let cx = x + (w * v).clamp(d / 2.0, w - d / 2.0);
    if grow > 0.01 { Painter::pill_plain(pm, (cx - d / 2.0 - 4.0) * s, (mid - d / 2.0 - 4.0) * s, (d + 8.0) * s, (d + 8.0) * s, (d / 2.0 + 4.0) * s, alpha(col, 0.22 * grow)); }
    Painter::pill_plain(pm, (cx - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, lerp(col, k.text, 0.25));
}
/// how full something is
#[allow(clippy::too_many_arguments)]
fn meter(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, val: f32, col: Color, s: f32, k: &Ink) {
    Painter::pill_plain(pm, x * s, y * s, w * s, h * s, h / 2.0 * s, k.control);
    let v = val.clamp(0.0, 1.0);
    if v > 0.0 { Painter::pill_plain(pm, x * s, y * s, (w * v).max(h) * s, h * s, h / 2.0 * s, col); }
}
/// a round button with an icon
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, v: &View, n: usize, ic: &str, cx: f32, cy: f32, d: f32, lead: bool, usable: bool, hit: Hit, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    let hk = mo.to(id("hbt", n), (v.hover == Some(hit) && usable) as u8 as f32, 150.0, OUT_CUBIC);
    let dk = mo.to(id("hbd", n), (v.pressed == Some(hit) && usable) as u8 as f32, 160.0, OUT_CUBIC);
    let z = d * (1.0 - 0.06 * dk);
    let a = if usable { 1.0 } else { 0.4 };
    if lead { Painter::pill(pm, (cx - z / 2.0) * s, (cy - z / 2.0) * s, z * s, z * s, z / 2.0 * s, alpha(tint(k.accent, k.on_accent, 0.08 * hk), a)); }
    else if hk > 0.003 { Painter::pill(pm, (cx - z / 2.0) * s, (cy - z / 2.0) * s, z * s, z * s, z / 2.0 * s, alpha(k.text, 0.09 * hk)); }
    glyph_f(p, pm, ic, cx, cy, if lead { d * 0.52 } else { d * 0.56 }, alpha(if lead { k.on_accent } else { k.text }, a), s, lead);
    if usable { hits.push((cx - d / 2.0, cy - d / 2.0, d, d, hit)); }
}
fn mmss(t: f64) -> String { let t = t.max(0.0) as u64; if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) } }
fn pct(x: f32) -> String { format!("{}%", (x * 100.0).round()) }

// ── Controls ──

fn controls(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink, hits: &mut Hits) {
    let mo = &mut *v.motion.borrow_mut();
    you(p, pm, v, (x, y, w, 64.0), s, mo, k, hits);
    let (y, h) = (y + 64.0 + GAP, h - 64.0 - GAP);
    let half = (w - GAP) / 2.0;
    let (lx, rx) = if set().swap { (x + half + GAP, x) } else { (x, x + half + GAP) };
    tiles(p, pm, v, (lx, y, half, 212.0), s, mo, k, hits);
    let (by, bh) = (y + 212.0 + GAP, h - 212.0 - GAP);
    standing(p, pm, v, (lx, by, 250.0, bh), s, mo, k, hits);
    weather_tall(p, pm, v, (lx + 250.0 + GAP, by, half - 250.0 - GAP, bh), s, mo, k, hits);
    song_card(p, pm, v, (rx, y, half, h), s, mo, k, hits);
}

/// the nine tiles, three in a row: an icon, its name and how it is
#[allow(clippy::too_many_arguments)]
fn tiles(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    block(x, y, w, h);
    let (danger, on_danger) = (p.colors.m("error", (255, 180, 171), 1.0), p.colors.m("on_error", (255, 255, 255), 1.0));
    let (tw, th) = ((w - 2.0 * GAP) / 3.0, (h - 2.0 * GAP) / 3.0);
    for (i, (ic, name, st, on)) in tile_list(v).iter().enumerate() {
        let (tx, ty) = (x + (i % 3) as f32 * (tw + GAP), y + (i / 3) as f32 * (th + GAP));
        let rec = i == 8 && v.recording.is_some();
        let on = *on || (i == 6 && v.data.profile == "power-saver");
        let (hov, down) = (v.hover == Some(Hit::Tile(i)), v.pressed == Some(Hit::Tile(i)));
        let hk = mo.to(id("tileh", i), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("tiled", i), down as u8 as f32, 160.0, OUT_CUBIC);
        let ok = mo.to(id("tileo", i), (on && !rec) as u8 as f32, 280.0, STANDARD);
        let g = 2.0 * dk;
        let ground = tint(lerp(k.well, k.accent, 0.16 * ok), k.text, 0.05 * hk);
        crate::draw::capped(crate::draw::theme_corner(th, 4.0) * s, || edged(pm, tx + g, ty + g, tw - 2.0 * g, th - 2.0 * g, 14.0, s, ground, lerp(k.line, k.accent, 0.55 * ok)));
        let ink = if rec { on_danger } else { lerp(k.text, k.on_accent, ok) };
        let body = if rec { danger } else { tint(lerp(k.control, k.accent, ok), ink, 0.08 * hk) };
        let st = if st.is_empty() { crate::i18n::tr(if on { "On" } else { "Off" }).to_string() } else { crate::i18n::tr(st).to_string() };
        let grow = mo.to(id("tileb", i), if down { 0.92 } else if hov { 1.05 } else { 1.0 }, 300.0, OUT_BACK);
        let e = (crate::draw::pad_in(14.0, tw, th, 11.0) - 11.0).min(8.0);
        let d = 36.0f32.min(th - 18.0);
        let z = d * grow;
        let ix = tx + 11.0 + e;
        Painter::pill(pm, (ix + (d - z) / 2.0) * s, (ty + (th - z) / 2.0) * s, z * s, z * s, z * s * (0.5 - 0.18 * ok), body);
        glyph_f(p, pm, ic, ix + d / 2.0, ty + th / 2.0, 19.0, ink, s, on);
        let (wx, room) = (ix + d + 9.0, tx + tw - 8.0 - ix - d - 9.0);
        // (a long name on two rows, rather than cut)
        let l = crate::faces::wrap_pub(p, crate::i18n::tr(name), 12.5 * s, room * s, 5);
        let n = l.len().min(2) as f32;
        let mut wy = ty + th / 2.0 - (n * 15.0 + 14.0) / 2.0 + 7.5;
        for t in l.iter().take(2) { say(p, pm, t, wx, wy, 12.5, 5, room, k.text, s); wy += 15.0; }
        say(p, pm, &st, wx, wy, 10.5, 0, room, if rec { danger } else { lerp(k.sub, k.accent, ok) }, s);
        hits.push((tx, ty, tw, th, Hit::Tile(i)));
    }
}


/// the three levels standing side by side, filled from the bottom
#[allow(clippy::too_many_arguments)]
fn standing(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    block(x, y, w, h);
    let d = v.data;
    let bw = (w - 2.0 * GAP) / 3.0;
    let l = [(if d.muted { "volume_off" } else { "volume_up" }, d.volume.min(1.0), d.muted), (if d.mic_muted { "mic_off" } else { "mic" }, d.mic.min(1.0), d.mic_muted), ("light_mode", v.brightness, false)];
    for (i, (ic, val, muted)) in l.into_iter().enumerate() {
        let held = v.drag.filter(|t| t.0 == i).map(|t| t.1);
        let val = held.unwrap_or(val).clamp(0.0, 1.0);
        // (set from somewhere else, it glides there; under the hand it's where the hand is)
        let up = mo.to(id("hbstand", i), val, if held.is_some() { 1.0 } else { 180.0 }, OUT_CUBIC);
        let bx = x + i as f32 * (bw + GAP);
        let hk = mo.to(id("cclvk", i), (v.hover == Some(Hit::Level(i))) as u8 as f32, 150.0, OUT_CUBIC);
        let r = crate::draw::theme_corner(bw, 0.0).min(22.0);
        crate::draw::capped(r * s, || edged(pm, bx, y, bw, h, r, s, tint(k.well, k.text, 0.04 * hk), k.line));
        let fh = (h - 8.0) * up;
        let edge = y + h - 4.0 - fh;
        let col = if muted { alpha(k.text, 0.3) } else { tint(k.accent, k.on_accent, 0.06 * hk) };
        if fh > 1.0 { crate::draw::capped((r - 4.0).max(0.0) * s, || Painter::pill(pm, (bx + 4.0) * s, edge * s, (bw - 8.0) * s, fh * s, (r - 4.0).max(0.0).min(fh / 2.0) * s, col)); }
        // (where the level's edge would cut the number or the icon, they step aside: the number
        // into the level, the icon over it)
        let (num, pic) = (y + 22.0, y + h - 28.0);
        let num = y + mo.to(id("hbstandn", i), if edge > y + 8.0 && edge < num + 12.0 { edge + 16.0 } else { num } - y, 160.0, OUT_CUBIC);
        let pic = y + mo.to(id("hbstandi", i), if edge > pic - 15.0 && edge < y + h - 6.0 { edge - 18.0 } else { pic } - y, 160.0, OUT_CUBIC);
        let ink = |at: f32| if edge < at && !muted { k.on_accent } else { k.text };
        glyph_f(p, pm, ic, bx + bw / 2.0, pic, 22.0, ink(pic), s, true);
        let t = if muted { crate::i18n::tr("Muted").to_string() } else { pct(val) };
        let px = fit_px_k(p, &t, 13.0, bw - 12.0, s, 5);
        centered(p, pm, &t, bx + bw / 2.0, num, px, ink(num), 5, s);
        hits.push((bx, y, bw, h, Hit::Level(i)));
    }
}

/// the weather in a narrow card: the sky over the words
#[allow(clippy::too_many_arguments)]
fn weather_tall(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    panel(pm, x, y, w, h, s, k);
    let Some(n) = v.extra.weather else {
        let t = if crate::net::off() { crate::net::OFF } else { "Getting the weather…" };
        let px = fit_px(p, t, 12.5, w - 28.0, s).max(9.0);
        centered(p, pm, t, x + w / 2.0, y + h / 2.0, px, k.sub, 0, s);
        return;
    };
    wash(pm, (x, y, w, h), s, alpha(k.accent, 0.20), alpha(k.accent, 0.0));
    let e = into(w, h, 14.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    art::sky((x + w * 0.42, y + 6.0 + e * 0.5, w * 0.58 - 10.0 - e, 84.0), n.code, n.day, k.accent, k.text);
    say(p, pm, &format!("{}°", n.temp.round()), ix, y + 42.0 + e * 0.5, 38.0, 5, x + w * 0.42 - ix, k.text, s);
    // (where you are is hidden: the button shows it for a moment, where the date is)
    let since = super::place();
    let seen = mo.to(id("hbplace", 0), since.is_some() as u8 as f32, 320.0, STANDARD);
    let d = 26.0;
    let room = if n.city.is_empty() { iw } else { iw - d - 8.0 };
    say(p, pm, crate::desk::describe(n.code), ix, y + 98.0, 13.0, 5, room, k.text, s);
    if seen < 0.996 { say(p, pm, v.date, ix + 8.0 * seen, y + 116.0, 11.5, 0, room, alpha(k.sub, 1.0 - seen), s); }
    if !n.city.is_empty() {
        if seen > 0.004 { say(p, pm, &n.city, ix - 8.0 * (1.0 - seen), y + 116.0, 11.5, 0, room, alpha(k.text, seen), s); }
        let (px, py) = (ix + iw - d / 2.0, y + 107.0);
        let hk = mo.to(id("hbplaceh", 0), (v.hover == Some(Hit::Place)) as u8 as f32, 150.0, OUT_CUBIC);
        crate::draw::capped(crate::draw::theme_corner(d, 2.0).max(6.0) * s, || edged(pm, px - d / 2.0, py - d / 2.0, d, d, d / 2.0, s, tint(alpha(k.text, 0.06), k.text, 0.10 * hk), alpha(k.text, if seen > 0.01 { 0.0 } else { 0.22 })));
        glyph_f(p, pm, "location_on", px, py, 15.0, lerp(k.quiet, k.accent, seen.max(hk)), s, seen > 0.5);
        if let Some(t) = since { art::countdown((px, py), d / 2.0 - 0.5, t, super::PLACE_S, k.accent); }
        hits.push((px - d / 2.0 - 3.0, py - d / 2.0 - 3.0, d + 6.0, d + 6.0, Hit::Place));
    }
    // (the next days: each one's lowest to its highest, on the same scale)
    let top = y + 132.0;
    let row = (y + h - 12.0 - top) / 5.0;
    let (lo, hi) = n.days.iter().skip(1).take(5).fold((f32::MAX, f32::MIN), |a, d| (a.0.min(d.2 as f32), a.1.max(d.1 as f32)));
    for (i, (date, dh, dl, code)) in n.days.iter().skip(1).take(5).enumerate() {
        let mid = top + (i as f32 + 0.5) * row;
        say(p, pm, short_day(date), ix, mid, 11.0, 0, 34.0, k.sub, s);
        glyph(p, pm, crate::desk::weather_icon(*code, true), ix + 48.0, mid, 17.0, k.accent, s);
        say_end(p, pm, &format!("{}°", dl.round()), ix + 92.0, mid, 11.0, 0, 30.0, k.sub, s);
        let (bx, bw) = (ix + 100.0, iw - 134.0);
        let f = |t: f32| ((t - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
        Painter::pill_plain(pm, bx * s, (mid - 2.0) * s, bw * s, 4.0 * s, 2.0 * s, k.control);
        let (a, b) = (f(*dl as f32), f(*dh as f32));
        Painter::pill_plain(pm, (bx + bw * a) * s, (mid - 2.0) * s, (bw * (b - a)).max(4.0) * s, 4.0 * s, 2.0 * s, k.accent);
        say_end(p, pm, &format!("{}°", dh.round()), ix + iw, mid, 11.0, 5, 30.0, k.text, s);
    }
}

/// the sound as bars, in a box
#[allow(clippy::too_many_arguments)]
fn sound_box(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): Box4, has: bool, playing: bool, s: f32, k: &Ink) {
    inner(pm, (x, y, w, h), s, k);
    let g = crate::draw::clear_of(inner_r(h), 11.0) - 11.0;
    let ty = y + 17.0 + 0.5 * g;
    title(p, pm, "graphic_eq", "Sound", x + 11.0 + g, ty, w * 0.5, s, k);
    say_end(p, pm, crate::i18n::tr(if playing { "Playing" } else if has { "Paused" } else { "Quiet" }), x + w - 12.0 - g, ty, 10.0, 0, w * 0.4, k.sub, s);
    art::capsules((x + 12.0 + g, y + 32.0 + 0.5 * g, w - 24.0 - 2.0 * g, h - 44.0 - g), 36, playing, k.accent);
}

/// you, the date and how long the PC's been on; settings, power and close at the end. Power puts
/// the five buttons there, each held to do (Lock at a click)
#[allow(clippy::too_many_arguments)]
fn you(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    panel(pm, x, y, w, h, s, k);
    let e = into(w, h, 12.0);
    let d = 40.0;
    face(p, pm, v, x + 12.0 + e, y + 12.0, d, s, k);
    hits.push((x + 12.0 + e, y + 12.0, d, d, Hit::Avatar));
    let mut end = x + w - 14.0 - e;
    for (n, (ic, hit)) in [("close", Hit::Close), (if POWERS.get() { "arrow_forward" } else { "power_settings_new" }, Hit::PowerMenu), ("settings", Hit::Settings)].into_iter().enumerate() {
        button(p, pm, v, n, ic, end - 17.0, y + h / 2.0, 34.0, false, true, hit, s, mo, k, hits);
        end -= 38.0;
    }
    // the power buttons, in from the right
    let open = mo.to(id("hbpow", 0), POWERS.get() as u8 as f32, 260.0, STANDARD);
    if open > 0.003 {
        let bw = 118.0;
        let all = 5.0 * bw + 4.0 * 8.0;
        let from = end - 8.0 - all;
        if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
            let mut theirs = Vec::new();
            for i in 0..5 { power(p, &mut layer.as_mut(), v, i, (from + i as f32 * (bw + 8.0), y + 13.0, bw, h - 26.0), s, mo, k, &mut theirs); }
            crate::draw::blit_shift(pm, &layer, ((from - 40.0) * s, y * s, (end + 2.0) * s, (y + h) * s), 34.0 * (1.0 - open) * s, open);
            if POWERS.get() { hits.extend(theirs); }
        }
        end = from + (1.0 - open) * all;
    }
    let tx = x + 12.0 + e + d + 13.0;
    let room = end - 14.0 - tx;
    say(p, pm, &greeting(v), tx, y + 23.0, 15.5, 5, room, k.text, s);
    let up = up(v);
    let date = format!("{}{}{up}", v.date, if up.is_empty() { "" } else { "  ·  " });
    let hk = mo.to(id("hbdate", 0), (v.hover == Some(Hit::Calendar)) as u8 as f32, 150.0, OUT_CUBIC);
    let tw = say(p, pm, &date, tx, y + 43.0, 12.0, 0, room, lerp(k.sub, k.text, hk), s);
    hits.push((tx - 4.0, y + 33.0, tw + 8.0, 20.0, Hit::Calendar));
}

/// a power button (all but Lock are held to do): an icon and its word
#[allow(clippy::too_many_arguments)]
fn power(p: &mut Painter, pm: &mut PixmapMut, v: &View, i: usize, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    let (danger, on_danger) = (p.colors.m("error", (255, 180, 171), 1.0), p.colors.m("on_error", (255, 255, 255), 1.0));
    let hk = mo.to(id("hlpw", i), (v.hover == Some(Hit::Power(i))) as u8 as f32, 150.0, OUT_CUBIC);
    let dk = mo.to(id("hlpd", i), (v.pressed == Some(Hit::Power(i))) as u8 as f32, 160.0, OUT_CUBIC);
    let body = if i == 4 { lerp(k.high, danger, 0.16 + 0.1 * hk) } else { tint(k.high, k.text, 0.08 * hk + 0.04 * dk) };
    fill(pm, x, y, w, h, 12.0, s, body);
    let level = v.hold.filter(|t| t.0 == i).map_or(0.0, |t| t.1);
    let word = if i > 0 && (level > 0.0 || v.hint == Some(i)) && level < 1.0 { "Hold…" } else { POWER[i].1 };
    let face = |p: &mut Painter, pm: &mut PixmapMut, ink: Color, sub: Color, full: bool| {
        let room = w - 18.0 - 8.0 - 20.0;
        let px = fit_px(p, word, 12.0, room, s).max(8.5);
        let t = p.fit(word, px * s, 0, room * s);
        let tw = p.width_k(&t, px * s, 0) / s;
        let gx = x + (w - tw - 26.0) / 2.0;
        glyph_f(p, pm, POWER[i].0, gx + 9.0, y + h / 2.0, 18.0, ink, s, full);
        p.text_k(pm, &t, (gx + 26.0) * s, (y + h / 2.0) * s, px * s, sub, 0);
    };
    let ink = if i == 4 { danger } else { k.text };
    face(p, pm, ink, ink, hk > 0.5);
    if level > 0.0 {
        if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
            let mut lm = layer.as_mut();
            fill(&mut lm, x, y, w, h, 12.0, s, danger);
            face(p, &mut lm, on_danger, on_danger, true);
            crate::draw::blit_clip(pm, &layer, x * s, y * s, (w * level).max(0.5) * s, h * s);
        }
    }
    hits.push((x, y, w, h, Hit::Power(i)));
}



/// the song: the cover with the record half out of it, what it is, the buttons, where it is; the
/// sound as bars, the volume, and the line being sung with its translation
#[allow(clippy::too_many_arguments)]
fn song_card(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    panel(pm, x, y, w, h, s, k);
    let m = v.data.media.as_ref();
    let (has, playing) = (m.is_some(), m.is_some_and(|m| m.0));
    let e = into(w, h, 14.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    let cv = 172.0;
    let cy = y + 14.0 + e;
    art::sleeve(ix, cy, cv, m.map_or("", |m| if m.1.is_empty() { "?" } else { &m.1 }), playing, k.control, k.text, k.accent);
    // what it is, in the room beside the record; the buttons under it
    let tx = ix + cv * 1.47 + 16.0;
    let room = ix + iw - tx;
    let name = m.map_or_else(|| crate::i18n::tr("Nothing playing").to_string(), |m| if m.1.is_empty() { crate::i18n::tr("Unknown").to_string() } else { m.1.clone() });
    let lines = crate::faces::wrap_pub(p, &crate::i18n::theirs(&name), 19.0 * s, room * s, 5);
    let two = lines.len() > 1;
    let mut ty = cy + if two { 24.0 } else { 38.0 };
    // (no song: the words in the middle of what's beside the cover, level with its middle, and the
    // buttons in the middle under them; with a song both start beside the record)
    let (left, right) = (ix + cv, ix + iw);
    let mid = (left + right) / 2.0;
    if !has {
        let px = fit_px_k(p, &name, 19.0, right - left - 24.0, s, 5);
        centered(p, pm, &name, mid, cy + cv / 2.0, px, k.text, 5, s);
    }
    let aside = mo.to(id("hbnone", 0), if has { 0.0 } else { mid - (tx + 60.0) }, 320.0, OUT_CUBIC);
    for (i, t) in lines.iter().take(if has { 2 } else { 0 }).enumerate() {
        let t = if i == 1 && lines.len() > 2 { format!("{t}…") } else { t.clone() };
        say(p, pm, &t, tx, ty, 19.0, 5, room, k.text, s);
        ty += 24.0;
    }
    let album = told(|t| t.album.clone());
    let by = m.map_or_else(String::new, |m| [m.2.clone(), album].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "));
    // (no song: its name line alone says so)
    if !by.is_empty() { for t in crate::faces::wrap_pub(p, &by, 12.0 * s, room * s, 0).iter().take(2) { say(p, pm, t, tx, ty, 12.0, 0, room, k.sub, s); ty += 16.0; } }
    let row = cy + cv - 28.0;
    for (n, (ic, bx, d, lead, hit)) in [("skip_previous", 18.0, 34.0, false, Hit::Prev), (if playing { "pause" } else { "play_arrow" }, 64.0, 44.0, true, Hit::Play), ("skip_next", 110.0, 34.0, false, Hit::Next), ("open_in_full", 152.0, 32.0, false, Hit::Expand)].into_iter().enumerate() {
        button(p, pm, v, 10 + n, ic, tx - 4.0 + bx + aside, row, d, lead, has || hit == Hit::Expand, hit, s, mo, k, hits);
    }
    // where it is
    let (pos, len) = song();
    let live = has && len > 0.0;
    let sy = cy + cv + 26.0;
    let (a, b) = if live { (mmss(pos), format!("-{}", mmss(len - pos))) } else { ("—".into(), "—".into()) };
    let widest = tnum_w(p, &format!("-{}", mmss(len)), 10.5 * s, 0) / s + 10.0;
    tnum(p, pm, &a, ix * s, sy * s, 10.5 * s, k.sub, 0);
    say_end(p, pm, &b, ix + iw, sy, 10.5, 0, widest, k.sub, s);
    let grab = mo.to(id("hbseek", 0), if song_held().is_some() { 1.0 } else if v.hover == Some(Hit::Song) { 0.5 } else { 0.0 }, 150.0, OUT_CUBIC);
    art::seek(ix + widest, sy, iw - 2.0 * widest, live, grab, k.accent, k.control, k.text);
    if live { hits.push((ix + widest, sy - 14.0, iw - 2.0 * widest, 28.0, Hit::Song)); }
    // the sound
    let top = sy + 22.0;
    let words_h = 88.0;
    let bh = y + h - 14.0 - e - words_h - GAP - top;
    sound_box(p, pm, (ix, top, iw, bh), has, playing, s, k);
    sung(p, pm, v, (ix, top + bh + GAP, iw, words_h), has, playing, s, mo, k, hits);
}
/// the line being sung, and its translation
#[allow(clippy::too_many_arguments)]
fn sung(p: &mut Painter, pm: &mut PixmapMut, v: &View, (ix, ly, iw, words_h): Box4, has: bool, playing: bool, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    inner(pm, (ix, ly, iw, words_h), s, k);
    let t = told(|t| t.clone());
    let dim = if playing { 1.0 } else { 0.55 };
    // (the line at its left stands inside the corners, however round they are, the words after it)
    let c = inner_r(words_h);
    let g = (crate::draw::curve_in(c, words_h / 2.0, 14.0) - 0.5).max(0.0);
    Painter::pill_plain(pm, (ix + 1.0 + g) * s, (ly + 14.0) * s, 3.0 * s, (words_h - 28.0) * s, 1.5 * s, alpha(k.accent, dim));
    let can = has && t.words == Words::Timed;
    let mut end = ix + iw - 14.0 - g;
    if can {
        // (the translation on or off: the language's letters)
        let lang = if t.lang.is_empty() { "—".to_string() } else { t.lang.split(['-', '_']).next().unwrap_or(&t.lang).to_uppercase() };
        let lw = (p.width_k(&lang, 10.5 * s, 5) / s + 22.0).max(38.0);
        let hk = mo.to(id("hbtr", 0), (v.hover == Some(Hit::Translate)) as u8 as f32, 150.0, OUT_CUBIC);
        let ok = mo.to(id("hbtro", 0), t.tr_on as u8 as f32, 200.0, OUT_CUBIC);
        Painter::pill(pm, (end - lw) * s, (ly + words_h / 2.0 - 13.0) * s, lw * s, 26.0 * s, 13.0 * s, tint(lerp(k.control, k.accent, ok), k.text, 0.1 * hk));
        centered(p, pm, &lang, end - lw / 2.0, ly + words_h / 2.0, 10.5, lerp(k.text, k.on_accent, ok), 5, s);
        hits.push((end - lw - 3.0, ly + words_h / 2.0 - 17.0, lw + 6.0, 34.0, Hit::Translate));
        end -= lw + 14.0;
    }
    let (lx, lr) = (ix + 17.0 + g, end - ix - 17.0 - g);
    let quiet = |w: Words| match w { Words::Looking => "Looking for lyrics…", Words::Off => "No lyrics: internet lookups are off", Words::Plain => "These lyrics have no times: they're on the Media page", _ => "No lyrics found for this song" };
    match (has, t.words) {
        (false, _) => { say(p, pm, "The words show here as they're sung", lx, ly + words_h / 2.0, 12.5, 0, lr, k.sub, s); }
        (_, Words::Timed) => {
            let line = t.line.clone().filter(|l| !l.trim().is_empty()).unwrap_or_default();
            let tr = t.tr.clone().filter(|x| t.tr_on && !x.trim().is_empty() && *x != line).unwrap_or_default();
            art::verse((lx - 4.0, ly + 1.5, lr + 6.0, words_h - 3.0), art::Verse { at: t.at, line, tr, sung: t.sung.clone() }, playing, k.text, k.sub);
        }
        (_, w) => { say(p, pm, quiet(w), lx, ly + words_h / 2.0, 12.5, 0, lr, k.sub, s); }
    }
}

// ── the weather ──

fn weather(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, named: bool, hits: &mut Hits) {
    panel(pm, x, y, w, h, s, k);
    let Some(n) = v.extra.weather else {
        if named { title(p, pm, "partly_cloudy_day", "Weather", x + 14.0, y + 21.0, w - 28.0, s, k); }
        let t = if crate::net::off() { crate::net::OFF } else { "Getting the weather…" };
        let px = fit_px(p, t, 12.5, w - 40.0, s).max(10.0);
        centered(p, pm, t, x + w / 2.0, y + h / 2.0, px, k.sub, 0, s);
        return;
    };
    wash(pm, (x, y, w, h), s, alpha(k.accent, 0.20), alpha(k.accent, 0.0));
    let e = into(w, h, 14.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    let mut ty = y + if named { 34.0 } else { 10.0 + e * 0.5 };
    // (the sky at the right, off the words)
    // (where you are is hidden: the button at the corner shows it for a moment)
    let since = super::place();
    let seen = mo.to(id("hbplace", 0), since.is_some() as u8 as f32, 320.0, STANDARD);
    let d = 26.0;
    let (px, py) = (ix + iw - d / 2.0, y + if named { 21.0 } else { 23.0 + e * 0.5 });
    let city = if n.city.is_empty() { String::new() } else { format!("{} · ", n.city) };
    let city_w = p.width_k(&city, 11.5 * s, 0) / s;
    // (it begins where the longest line ends: clouds went over the date)
    let sx = (ix + 50.0 + city_w + p.width_k(v.date, 11.5 * s, 0) / s - 4.0).clamp(x + w * 0.46, x + w * 0.60);
    let right = if city.is_empty() { ix + iw } else { px - d / 2.0 - 6.0 };
    art::sky((sx, y + 5.0 + e * 0.5, right - sx, ty + 74.0 - y - 5.0), n.code, n.day, k.accent, k.text);
    if named { title(p, pm, "partly_cloudy_day", "Weather", ix, y + 21.0, iw * 0.4, s, k); }
    if !city.is_empty() {
        let hk = mo.to(id("hbplaceh", 0), (v.hover == Some(Hit::Place)) as u8 as f32, 150.0, OUT_CUBIC);
        crate::draw::capped(crate::draw::theme_corner(d, 2.0).max(6.0) * s, || edged(pm, px - d / 2.0, py - d / 2.0, d, d, d / 2.0, s, tint(alpha(k.text, 0.06), k.text, 0.10 * hk), alpha(k.text, if seen > 0.01 { 0.0 } else { 0.22 })));
        glyph_f(p, pm, "location_on", px, py, 15.0, lerp(k.quiet, k.accent, seen.max(hk)), s, seen > 0.5);
        if let Some(t) = since { art::countdown((px, py), d / 2.0 - 0.5, t, super::PLACE_S, k.accent); }
        hits.push((px - d / 2.0 - 3.0, py - d / 2.0 - 3.0, d + 6.0, d + 6.0, Hit::Place));
    }
    Painter::pill(pm, ix * s, (ty + 8.0) * s, 38.0 * s, 38.0 * s, 19.0 * s, alpha(k.accent, 0.22));
    glyph_f(p, pm, weather_glyph(n), ix + 19.0, ty + 27.0, 22.0, k.accent, s, true);
    let (tx, room) = (ix + 50.0, sx - ix - 50.0);
    // (the date makes room for the place)
    let far = (sx + 6.0 - tx).max(w * 0.42);
    if seen > 0.004 { say(p, pm, &city, tx - 8.0 * (1.0 - seen), ty + 12.0, 11.5, 0, far, alpha(k.text, seen), s); }
    say(p, pm, v.date, tx + city_w * seen, ty + 12.0, 11.5, 0, far - city_w * seen, k.text, s);
    let t = format!("{}°", n.temp.round());
    say(p, pm, &t, tx, ty + 38.0, 31.0, 5, room, k.text, s);
    say(p, pm, crate::desk::describe(n.code), tx, ty + 63.0, 12.5, 5, room, k.text, s);
    ty += 84.0;
    // the day's lowest and highest, and now between them
    let (hi, lo) = n.days.first().map_or((n.temp, n.temp), |d| (d.1.max(n.temp), d.2.min(n.temp)));
    let f = if hi - lo > 0.1 { ((n.temp - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
    let r = 2.5 * s;
    if let (Some(path), Some(sh)) = (rrect(ix * s, (ty - 2.5) * s, iw * s, 5.0 * s, r), LinearGradient::new(Point::from_xy(ix * s, 0.0), Point::from_xy((ix + iw) * s, 0.0), vec![GradientStop::new(0.0, alpha(k.accent, 0.35)), GradientStop::new(1.0, k.accent)], SpreadMode::Pad, Transform::identity())) {
        let paint = Paint { anti_alias: true, shader: sh, ..Default::default() };
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    let kx = ix + iw * f;
    Painter::pill_plain(pm, (kx - 6.5) * s, (ty - 6.5) * s, 13.0 * s, 13.0 * s, 6.5 * s, k.well);
    Painter::pill_plain(pm, (kx - 4.5) * s, (ty - 4.5) * s, 9.0 * s, 9.0 * s, 4.5 * s, k.text);
    let lw = say(p, pm, &crate::i18n::trf("Low {}°", &[&lo.round()]), ix, ty + 16.0, 10.0, 0, iw * 0.3, k.sub, s);
    let rw = say_end(p, pm, &crate::i18n::trf("High {}°", &[&hi.round()]), ix + iw, ty + 16.0, 10.0, 0, iw * 0.3, k.sub, s);
    let now = crate::i18n::trf("Now {}°", &[&n.temp.round()]);
    let nw = p.width_k(&now, 10.0 * s, 0) / s;
    let at = (kx - nw / 2.0).clamp(ix + lw + 10.0, (ix + iw - rw - 10.0 - nw).max(ix + lw + 10.0));
    p.text_k(pm, &now, at * s, (ty + 16.0) * s, 10.0 * s, k.text, 0);
    // the next days
    let extra = n.humid.is_some() || n.wind.is_some() || n.uv.is_some();
    let (dy, foot) = (ty + 29.0, y + h - 13.0 - e * 0.5 - if extra { 21.0 } else { 0.0 });
    let days: Vec<_> = n.days.iter().skip(1).take(5).collect();
    let c = days.len().max(1) as f32;
    let dw = (iw - 6.0 * (c - 1.0)) / c;
    let mid = (dy + foot) / 2.0;
    for (i, (date, hi, lo, code)) in days.into_iter().enumerate() {
        let bx = ix + i as f32 * (dw + 6.0);
        inner(pm, (bx, dy, dw, foot - dy), s, k);
        let gap = ((foot - dy) / 4.2).min(25.0);
        centered(p, pm, short_day(date), bx + dw / 2.0, mid - 1.45 * gap, 11.0, k.sub, 0, s);
        glyph(p, pm, crate::desk::weather_icon(*code, true), bx + dw / 2.0, mid - 0.45 * gap, 20.0, k.accent, s);
        centered(p, pm, &format!("{}°", hi.round()), bx + dw / 2.0, mid + 0.62 * gap, 13.0, k.text, 5, s);
        centered(p, pm, &format!("{}°", lo.round()), bx + dw / 2.0, mid + 1.45 * gap, 10.5, k.sub, 0, s);
    }
    if !extra { return; }
    let mut fx = ix;
    let unit = if crate::desk::unit() == "°F" { "mph" } else { "km/h" };
    let l = [n.humid.map(|x| ("water_drop", crate::i18n::trf("Humidity {}%", &[&x]))), n.wind.map(|x| ("waves", crate::i18n::trf("Wind {}", &[&format!("{} {unit}", x.round())]))), n.uv.map(|x| ("sunny", format!("UV {}", x.round()))),
        n.rain.first().map(|r| ("umbrella", crate::i18n::trf("Rain {}%", &[r])))];
    for (ic, t) in l.into_iter().flatten() {
        let tw = p.width_k(&t, 11.0 * s, 0) / s;
        if fx + 18.0 + tw > ix + iw { break; }
        glyph(p, pm, ic, fx + 7.0, foot + 14.0, 14.0, k.accent, s);
        p.text_k(pm, &t, (fx + 18.0) * s, (foot + 14.0) * s, 11.0 * s, k.quiet, 0);
        fx += 18.0 + tw + 14.0;
    }
}

// ── Overview ──

fn overview(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink, hits: &mut Hits) {
    let (cw, ch) = ((w - GAP) / 2.0, (h - GAP) / 2.0);
    let mo = &mut *v.motion.borrow_mut();
    weather(p, pm, v, (x, y, cw, ch), s, mo, k, true, hits);
    month(p, pm, v, (x + cw + GAP, y, cw, ch), s, mo, k, hits);
    clipboard(p, pm, v, (x, y + ch + GAP, cw, ch), s, mo, k, hits);
    this_pc(p, pm, v, (x + cw + GAP, y + ch + GAP, cw, ch), s, k);
}

/// how many things each day of these has
fn events(from: i64) -> std::collections::HashMap<i64, usize> {
    let key = (crate::ics::GEN.load(std::sync::atomic::Ordering::Relaxed), from);
    EVENTS.with(|e| {
        let mut e = e.borrow_mut();
        if e.as_ref().is_none_or(|e| e.0 != key) { *e = Some((key, crate::ics::book().map(|b| crate::ics::days(&b.events, from, from + 41, &crate::ics::here)).unwrap_or_default().into_iter().map(|(d, l)| (d, l.len())).collect())); }
        e.as_ref().map(|e| e.1.clone()).unwrap_or_default()
    })
}

/// which of these days are public holidays (#124: the Overview's month left them out)
fn holidays(from: i64) -> std::collections::HashSet<i64> {
    let key = (crate::holidays::stamp(), from);
    HOLIDAYS.with(|h| {
        let mut h = h.borrow_mut();
        if h.as_ref().is_none_or(|h| h.0 != key) { *h = Some((key, crate::holidays::days(from, from + 41).into_keys().collect())); }
        h.as_ref().map(|h| h.1.clone()).unwrap_or_default()
    })
}

/// the month, its weeks' numbers, a dot for each thing on a day, public holidays in their own colour
#[allow(clippy::too_many_arguments)]
fn month(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    use crate::ics::{civil, day_of, iso_week, month_len, weekday};
    panel(pm, x, y, w, h, s, k);
    let e = into(w, h, 14.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    title(p, pm, "calendar_month", "Calendar", ix, y + 21.0, iw * 0.6, s, k);
    let tm = crate::wellpage::local_day(0);
    let (yr, m, d) = (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32);
    let (first, today, len) = (day_of(yr, m, 1), day_of(yr, m, d), month_len(yr, m));
    let from = first - weekday(first) as i64;
    let weeks = ((first - from + len as i64) as f32 / 7.0).ceil() as usize;
    let on = events(from);
    let (off, hink) = (holidays(from), crate::holidays::ink(&p.colors));
    let hk = mo.to(id("hbcal", 0), (v.hover == Some(Hit::Calendar)) as u8 as f32, 150.0, OUT_CUBIC);
    glyph(p, pm, "open_in_full", ix + iw - 8.0, y + 21.0, 14.0, lerp(k.sub, k.text, hk), s);
    let wk = 30.0;
    let col = (iw - wk) / 7.0;
    let top = y + 54.0;
    let row = (y + h - 40.0 - top) / weeks as f32;
    for (i, t) in day_heads().iter().enumerate() { centered(p, pm, t, ix + wk + (i as f32 + 0.5) * col, y + 43.0, 10.0, k.sub, 5, s); }
    let mut count = 0;
    for r in 0..weeks {
        let ry = top + r as f32 * row;
        centered(p, pm, &iso_week(from + r as i64 * 7).to_string(), ix + 10.0, ry + row / 2.0 - 1.0, 9.5, alpha(k.sub, 0.75), 0, s);
        for c in 0..7 {
            let day = from + (r * 7 + c) as i64;
            let (_, dm, dd) = civil(day);
            let (bx, mine) = (ix + wk + c as f32 * col, dm == m);
            let (cw, ch) = (col - 4.0, row - 4.0);
            let n = on.get(&day).copied().unwrap_or(0);
            if mine { count += n; }
            if day == today { crate::draw::capped(crate::draw::theme_corner(ch, 2.0) * s, || { Painter::pill(pm, (bx + 2.0) * s, ry * s, cw * s, ch * s, 8.0 * s, alpha(k.accent, 0.16)); Painter::edge_only(pm, (bx + 2.0) * s, ry * s, cw * s, ch * s, 8.0 * s, 1.6 * s, k.accent); }); }
            else if mine { crate::draw::capped(crate::draw::theme_corner(ch, 2.0) * s, || Painter::pill(pm, (bx + 2.0) * s, ry * s, cw * s, ch * s, 8.0 * s, alpha(k.high, 0.6))); }
            // (a holiday: its colour round the day and in its number, as the big calendar has it; another
            // month's dimmer. Today keeps its own colours inside that ring)
            let hol = off.contains(&day);
            if hol {
                let (a, o) = (if mine { 0.8 } else { 0.4 }, if day == today { 3.0 } else { 0.0 });
                crate::draw::capped(crate::draw::theme_corner(ch, 2.0) * s, || Painter::edge_only(pm, (bx + 2.0 + o) * s, (ry + o) * s, (cw - 2.0 * o) * s, (ch - 2.0 * o) * s, (8.0 - o) * s, 1.5 * s, alpha(hink, a)));
            }
            let ink = if day == today { k.accent } else if hol { alpha(hink, if mine { 1.0 } else { 0.6 }) } else if mine { k.text } else { alpha(k.sub, 0.5) };
            centered(p, pm, &dd.to_string(), bx + col / 2.0, ry + ch / 2.0 - if n > 0 { 2.0 } else { 0.0 }, 12.0, ink, if day == today || hol { 5 } else { 0 }, s);
            for i in 0..n.min(3) { Painter::pill_plain(pm, (bx + col / 2.0 - (n.min(3) as f32 * 5.0 - 2.0) / 2.0 + i as f32 * 5.0) * s, (ry + ch - 7.0) * s, 3.0 * s, 3.0 * s, 1.5 * s, if mine { k.accent } else { k.sub }); }
        }
    }
    let fy = y + h - 21.0;
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let t = format!("{} {yr}  ·  {}", crate::i18n::tr(M[(m - 1) as usize]), if count == 1 { crate::i18n::tr("1 event").to_string() } else { crate::i18n::trf("{} events", &[&count]) });
    let part = d as f32 / len as f32;
    let end = crate::i18n::trf("{}% of the month", &[&(part * 100.0).round()]);
    let ew = p.width_k(&end, 11.0 * s, 0) / s;
    let tw = say(p, pm, &t, ix, fy, 11.0, 0, iw - ew - 90.0, k.quiet, s);
    say_end(p, pm, &end, ix + iw, fy, 11.0, 0, ew + 4.0, k.quiet, s);
    meter(pm, ix + tw + 12.0, fy - 3.0, iw - tw - ew - 24.0, 6.0, part, k.accent, s, k);
    hits.push((x, y, w, h, Hit::Calendar));
}

/// what you copied last: a click copies it again
#[allow(clippy::too_many_arguments)]
fn clipboard(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Hits) {
    panel(pm, x, y, w, h, s, k);
    let e = into(w, h, 14.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    title(p, pm, "content_paste", "Clipboard", ix, y + 21.0, iw * 0.6, s, k);
    let all = crate::i18n::tr("Show all").to_string();
    let aw = p.width_k(&all, 11.0 * s, 0) / s + 20.0;
    let hk = mo.to(id("hbclip", 9), (v.hover == Some(Hit::ClipAll)) as u8 as f32, 150.0, OUT_CUBIC);
    if hk > 0.003 { fill(pm, ix + iw - aw, y + 9.0, aw, 24.0, 9.0, s, alpha(k.text, 0.09 * hk)); }
    p.text_k(pm, &all, (ix + iw - aw + 10.0) * s, (y + 21.0) * s, 11.0 * s, lerp(k.sub, k.text, hk), 0);
    hits.push((ix + iw - aw, y + 8.0, aw, 26.0, Hit::ClipAll));
    let (list, read) = told(|t| (t.clips.clone(), t.clips_read));
    let top = y + 39.0;
    let room = y + h - 13.0 - e * 0.5 - top;
    if list.is_empty() {
        dashed(pm, (ix, top, iw, room), s, alpha(k.text, 0.24));
        let mid = top + room / 2.0;
        Painter::pill(pm, (ix + iw / 2.0 - 27.0) * s, (mid - 42.0) * s, 54.0 * s, 54.0 * s, 27.0 * s, alpha(k.accent, 0.13));
        glyph(p, pm, "content_paste", ix + iw / 2.0, mid - 15.0, 25.0, k.accent, s);
        centered(p, pm, if read { "Nothing copied yet" } else { "Looking…" }, ix + iw / 2.0, mid + 32.0, 13.0, k.sub, 5, s);
        return;
    }
    // (one that's new: they come in one after another)
    let first = list[0].line.clone();
    if CLIP_FIRST.with(|c| c.replace(first.clone())) != first { mo.set(id("hbclipin", 0), 0.0); }
    let came = mo.to(id("hbclipin", 0), 1.0, 560.0, [0.3, 0.3, 0.7, 0.7]) * 560.0;
    let l: Vec<_> = list.iter().take(5).collect();
    for (i, (c, (bx, by, bw, bh))) in l.iter().zip(places(l.len(), (ix, top, iw, room), 8.0)).enumerate() {
        let hk = mo.to(id("hbclip", i), matches!(v.hover, Some(Hit::Clip(j) | Hit::ClipX(j)) if j == i) as u8 as f32, 180.0, OUT_CUBIC);
        let xk = mo.to(id("hbclipx", i), (v.hover == Some(Hit::ClipX(i))) as u8 as f32, 150.0, OUT_CUBIC);
        // (its X first: the first box under the pointer counts)
        let pad = if i == 0 { 14.0 } else { 11.0 };
        hits.push((bx + bw - pad - 24.0, by + pad - 8.0, 28.0, 28.0, Hit::ClipX(i)));
        let done = COPIED.get().is_some_and(|(j, t)| j == i && t.elapsed().as_millis() < 1400);
        let dk = mo.to(id("hbclipd", i), done as u8 as f32, 220.0, OUT_CUBIC);
        let inn = crate::draw::curve(OUT_CUBIC, ((came - 60.0 * i as f32) / 320.0).clamp(0.0, 1.0));
        hits.push((bx, by, bw, bh, Hit::Clip(i)));
        if inn >= 0.999 { tile(p, pm, c, (bx, by, bw, bh), i == 0, (hk, xk), dk, s, k); continue; }
        if inn <= 0.001 { continue; }
        let Some(mut lay) = crate::draw::scratch(pm.width(), pm.height()) else { continue };
        tile(p, &mut lay.as_mut(), c, (bx, by + 14.0 * (1.0 - inn), bw, bh), i == 0, (hk, xk), dk, s, k);
        crate::draw::blit_shift(pm, &lay, ((bx - 1.0) * s, (by - 1.0) * s, (bx + bw + 1.0) * s, (by + bh + 15.0) * s), 0.0, inn);
    }
}
thread_local! { static CLIP_FIRST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
/// where each of `n` tiles goes: the first one big at the left, the rest in the room beside it
fn places(n: usize, (x, y, w, h): Box4, g: f32) -> Vec<Box4> {
    if n <= 1 { return vec![(x, y, w, h)]; }
    let a = ((w - g) * if n == 2 { 0.56 } else { 0.44 }).round();
    let (rx, rw) = (x + a + g, w - a - g);
    let (hw, hh) = ((rw - g) / 2.0, (h - g) / 2.0);
    let mut l = vec![(x, y, a, h)];
    match n {
        2 => l.push((rx, y, rw, h)),
        3 => { l.push((rx, y, rw, hh)); l.push((rx, y + hh + g, rw, hh)); }
        4 => { l.push((rx, y, hw, hh)); l.push((rx + hw + g, y, hw, hh)); l.push((rx, y + hh + g, rw, hh)); }
        _ => for i in 0..4 { l.push((rx + (i % 2) as f32 * (hw + g), y + (i / 2) as f32 * (hh + g), hw, hh)); },
    }
    l
}
/// one thing you copied as a tile that looks like what it is: a picture fills it, a colour is it, a
/// link says its site, words are there to read. `hk` under the pointer, `xk` its X is, `dk` just copied (0..1)
#[allow(clippy::too_many_arguments)]
fn tile(p: &mut Painter, pm: &mut PixmapMut, c: &crate::launcher::Clip, (x, y, w, h): Box4, big: bool, (hk, xk): (f32, f32), dk: f32, s: f32, k: &Ink) {
    let r = crate::draw::capped(crate::draw::theme_corner(h, 4.0) * s, || crate::draw::corner_now(12.0 * s, w * s, h * s));
    let own = |f: &mut dyn FnMut()| crate::draw::capped(r, f);
    let line = lerp(alpha(k.text, 0.20), k.accent, (hk * 0.8).max(dk));
    let pad = if big { 14.0 } else { 11.0 };
    let shot = c.icon == "image" && crate::launcher::with_shot(c, |a| { if let Some(a) = a { crate::wfaces::cover(pm, a, x * s, y * s, w * s, h * s, r, 1.0); } a.is_some() });
    let mut ink = (k.text, k.sub);
    if let (true, Some(path)) = (shot, rrect(x * s, y * s, w * s, h * s, r)) {
        // (dark at its foot, for the words there)
        if let Some(g) = LinearGradient::new(Point::from_xy(0.0, (y + h - 62.0) * s), Point::from_xy(0.0, (y + h) * s), vec![GradientStop::new(0.0, crate::draw::c(0, 0, 0, 0)), GradientStop::new(1.0, crate::draw::c(0, 0, 0, 205))], SpreadMode::Pad, Transform::identity()) {
            pm.fill_path(&path, &Paint { anti_alias: true, shader: g, ..Default::default() }, tiny_skia::FillRule::Winding, Transform::identity(), None);
        }
        ink = (Color::WHITE, crate::draw::c(255, 255, 255, 190));
    } else if let Some((cr, cg, cb)) = c.colour {
        own(&mut || Painter::pill_plain(pm, x * s, y * s, w * s, h * s, r, crate::draw::c(cr, cg, cb, 255)));
        let lum = 0.299 * cr as f32 + 0.587 * cg as f32 + 0.114 * cb as f32;
        ink = if lum > 150.0 { (crate::draw::c(12, 12, 14, 255), crate::draw::c(12, 12, 14, 170)) } else { (Color::WHITE, crate::draw::c(255, 255, 255, 185)) };
    } else {
        inner(pm, (x, y, w, h), s, k);
        washed(pm, (x, y, w, h), s, r, alpha(k.accent, if big { 0.20 } else { 0.10 }), alpha(k.accent, 0.0));
        // (what it is, big and faint in its corner)
        let z = if big { 104.0 } else { (h * 0.62).min(64.0) };
        crate::prefs::glyph_turn(p, pm, c.icon, x + w - z * 0.52, y + h - z * 0.52, z, alpha(k.text, 0.055 + 0.03 * hk), s, false, -10.0 + 6.0 * hk, 1.0);
    }
    if hk > 0.003 && (shot || c.colour.is_some()) { own(&mut || Painter::pill_plain(pm, x * s, y * s, w * s, h * s, r, alpha(Color::WHITE, 0.07 * hk))); }
    own(&mut || Painter::ring_plain(pm, x * s, y * s, w * s, h * s, r, (1.0 + 0.6 * hk.max(dk)) * s, line));
    let (tx, tw) = (x + pad, w - 2.0 * pad);
    let whole = crate::i18n::theirs(&crate::secure::cap(c.name.clone(), 400));
    // (its kind at the top; what a click does at the other end, told as it's under the pointer)
    let ky = y + pad + 6.0;
    let plate = |pm: &mut PixmapMut, cx: f32, a: f32| { let d = 24.0; Painter::pill_plain(pm, (cx - d / 2.0) * s, (ky - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if shot { crate::draw::c(0, 0, 0, (125.0 * a) as u8) } else { alpha(ink.0, 0.12 * a) }); };
    plate(pm, tx + 10.0, 1.0);
    glyph(p, pm, c.icon, tx + 10.0, ky, 14.0, if shot || c.colour.is_some() { ink.0 } else { k.accent }, s);
    let act = hk.max(dk);
    // (the X that takes it out: on a picture always, else under the pointer)
    let there = if shot { 1.0 } else { hk };
    if there > 0.01 {
        let red = p.colors.m("error", (255, 180, 171), 1.0);
        plate(pm, x + w - pad - 10.0, there);
        if xk > 0.01 { Painter::pill_plain(pm, (x + w - pad - 22.0) * s, (ky - 12.0) * s, 24.0 * s, 24.0 * s, 12.0 * s, alpha(red, xk)); }
        glyph(p, pm, "close", x + w - pad - 10.0, ky, 14.0, alpha(lerp(ink.0, p.colors.m("on_error", (105, 0, 5), 1.0), xk), there), s);
    }
    if act > 0.01 && tw > 76.0 { plate(pm, x + w - pad - 38.0, act); glyph(p, pm, if dk > 0.02 { "check" } else { "content_copy" }, x + w - pad - 38.0, ky, 14.0, alpha(ink.0, act), s); }
    if !shot && tw > 90.0 { caps_px(p, pm, if dk > 0.5 { "Copied" } else { c.kind }, tx + 28.0, ky, tw - 28.0 - 54.0 * act, 9.0, s, ink.1); }
    // (its foot: how much of it there is)
    let fy = y + h - pad - 3.0;
    if c.colour.is_some() || shot {
        let px = if big { 20.0 } else { 13.0 };
        if shot { say(p, pm, &whole, tx, fy - 14.0, if big { 13.0 } else { 11.0 }, 5, tw, ink.0, s); say(p, pm, &c.sub, tx, fy, 10.0, 0, tw, ink.1, s); }
        else { let t = whole.to_uppercase(); let px = fit_px_k(p, &t, px, tw, s, 5); p.text_k(pm, &t, tx * s, (fy - 2.0) * s, px * s, ink.0, 5); }
        return;
    }
    let foot = big || h > 84.0;
    if foot { say(p, pm, &c.sub, tx, fy, 10.0, 0, tw, ink.1, s); }
    let (from, to) = (ky + 20.0, if foot { fy - 10.0 } else { y + h - pad + 4.0 });
    // (a link: its site first, then the whole of it)
    let mut at = from;
    let mut body = whole.clone();
    if c.icon == "link" {
        let bare = whole.split("://").last().unwrap_or(&whole).trim_start_matches("www.").to_string();
        let host = bare.split(['/', '?', '#']).next().unwrap_or("").to_string();
        let px = fit_px_k(p, &host, if big { 18.0 } else { 13.0 }, tw, s, 5).max(9.0);
        let host = p.fit(&host, px * s, 5, tw * s);
        p.text_k(pm, &host, tx * s, (at + px * 0.55) * s, px * s, ink.0, 5);
        at += px + 8.0;
        body = bare[bare.find(['/', '?', '#']).unwrap_or(bare.len())..].trim_start_matches('/').to_string();
        if body.is_empty() { return; }
    }
    let quiet = c.icon == "link";
    let px = if quiet { if big { 11.5 } else { 10.0 } } else if big { if body.chars().count() < 60 { 16.0 } else { 13.0 } } else { 11.0 };
    let step = px * 1.42;
    let fits = (((to - at) / step).floor() as usize).max(1);
    let lines = crate::faces::wrap_pub(p, &body, px * s, tw * s, if quiet { 0 } else { 5 });
    for (i, l) in lines.iter().take(fits).enumerate() {
        let l = if i + 1 == fits && lines.len() > fits { p.fit(&format!("{l}…"), px * s, if quiet { 0 } else { 5 }, tw * s) } else { p.fit(l, px * s, if quiet { 0 } else { 5 }, tw * s) };
        p.text_k(pm, &l, tx * s, (at + (i as f32 + 0.5) * step) * s, px * s, if quiet { ink.1 } else { ink.0 }, if quiet { 0 } else { 5 });
    }
}
fn dashed(pm: &mut PixmapMut, (x, y, w, h): Box4, s: f32, c: Color) {
    let r = crate::draw::theme_corner(h, 4.0).min(11.0) * s;
    let Some(path) = rrect((x + 0.5) * s, (y + 0.5) * s, (w - 1.0) * s, (h - 1.0) * s, r) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(c);
    pm.stroke_path(&path, &paint, &Stroke { width: 1.1 * s, dash: tiny_skia::StrokeDash::new(vec![4.0 * s, 3.5 * s], 0.0), ..Default::default() }, Transform::identity(), None);
}

/// the desktop that runs (its own name for itself)
fn desktop() -> String {
    let t = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let t = t.split(':').next().unwrap_or("").trim();
    let mut c = t.chars();
    c.next().map_or("—".into(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
fn of(v: &View, key: &str) -> String { v.extra.info.iter().find(|(k, _)| k == key).map(|(_, t)| t.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "—".into()) }
/// a minute of readings (0..1), the newest last
fn minute(v: &View, i: usize) -> Vec<f32> { v.extra.stats.map(|t| t.hist[i].iter().copied().collect()).unwrap_or_default() }

/// this computer: its CPU and memory as two pillars, what it is, the last minute, two of its disks
fn this_pc(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink) {
    panel(pm, x, y, w, h, s, k);
    let e = into(w, h, 14.0).min(8.0);
    let (ix, iw) = (x + 14.0 + e, w - 28.0 - 2.0 * e);
    title(p, pm, "computer", "This PC", ix, y + 21.0, iw * 0.6, s, k);
    let up = up(v);
    if !up.is_empty() { let cw = chip_w(p, &up, s); chip(p, pm, &up, ix + iw - cw, y + 21.0, false, s, k); }
    let st = v.extra.stats;
    let (cpu, mem) = (st.map(|t| t.cpu as f32 / 100.0), st.filter(|t| t.mem_total > 0).map(|t| t.mem_used as f32 / t.mem_total as f32));
    let dy = y + h - 12.0 - e * 0.5 - 101.0;
    // (the tanks: as tall as there's room for, what each holds under it)
    let top = y + 38.0;
    let (tw, th) = (74.0, dy - 10.0 - 32.0 - top);
    // (memory as a share too, as the processor beside it; how much that is goes under it, by its name (#122))
    let ram = st.filter(|t| t.mem_used > 0).map_or("RAM".to_string(), |t| format!("RAM · {}", bytes(t.mem_used)));
    for (i, (val, big, small)) in [(cpu, cpu.map_or("—".into(), pct), "CPU"), (mem, mem.filter(|_| st.is_some_and(|t| t.mem_used > 0)).map_or("—".into(), pct), ram.as_str())].into_iter().enumerate() {
        let bx = ix + 4.0 + i as f32 * (tw + 18.0);
        art::pillar(i, (bx, top, tw, th), val, k.accent, k.text, set().pillars);
        let mid = bx + tw * if set().pillars { 0.44 } else { 0.5 };
        centered(p, pm, &big, mid, top + th + 15.0, 13.0, k.text, 5, s);
        centered(p, pm, small, mid, top + th + 28.0, 9.0, k.sub, 0, s);
    }
    let bx0 = ix + 2.0 * tw + 18.0 + 24.0;
    let bw = (ix + iw - bx0 - 8.0) / 2.0;
    for (i, (label, val)) in [("Host", of(v, "host")), ("Kernel", of(v, "kernel")), ("Session", desktop()), ("User", v.user.to_string())].into_iter().enumerate() {
        let (bx, by) = (bx0 + (i % 2) as f32 * (bw + 8.0), top + 2.0 + (i / 2) as f32 * 39.0);
        inner(pm, (bx, by, bw, 35.0), s, k);
        say(p, pm, label, bx + 10.0, by + 11.0, 9.5, 0, bw - 20.0, k.sub, s);
        say(p, pm, &crate::i18n::theirs(&val), bx + 10.0, by + 24.0, 11.5, 5, bw - 20.0, k.text, s);
    }
    let gy = top + 2.0 + 74.0 + 11.0;
    say(p, pm, &format!("CPU · {}", crate::i18n::tr("last 60 s")), bx0, gy, 10.0, 0, (ix + iw - bx0) * 0.7, k.sub, s);
    say_end(p, pm, &cpu.map_or("—".into(), pct), ix + iw, gy, 10.0, 0, 60.0, k.sub, s);
    art::graph(pm, &minute(v, 0), (bx0, gy + 9.0, ix + iw - bx0, (dy - 9.0 - gy - 9.0).max(16.0)), s, k.accent);
    let l: Vec<_> = v.extra.disks.iter().take(2).collect();
    if l.is_empty() { inner(pm, (ix, dy, iw, 48.0), s, k); say(p, pm, "Reading the disks…", ix + 12.0, dy + 24.0, 12.0, 0, iw - 24.0, k.sub, s); }
    for (i, d) in l.into_iter().enumerate() { disk(p, pm, d, (ix, dy + i as f32 * 53.0, iw, 48.0), s, k); }
}

/// a disk: where it is, its filesystem, how full
fn disk(p: &mut Painter, pm: &mut PixmapMut, (at, size, used): &(String, u64, u64), (x, y, w, h): Box4, s: f32, k: &Ink) {
    inner(pm, (x, y, w, h), s, k);
    // (its words and its bar clear of its corners)
    let g = crate::draw::clear_of(inner_r(h), 10.0) - 10.0;
    let (x, w) = (x + g, w - 2.0 * g);
    let f = *used as f32 / (*size).max(1) as f32;
    let (a, m, b) = (y + h * 0.26, y + h * 0.53, y + h * 0.79);
    let amount = format!("{} / {} · {}", bytes(*used), bytes(*size), pct(f));
    let aw = say_end(p, pm, &amount, x + w - 10.0, a, 11.0, 5, w * 0.6, k.text, s);
    let (kind, ro) = mount(at).unwrap_or_default();
    let kw = if kind.is_empty() { 0.0 } else { chip_w(p, &kind.to_uppercase(), s) + 8.0 };
    let nw = say(p, pm, &crate::i18n::theirs(at), x + 10.0, a, 11.5, 5, w - 20.0 - aw - kw - 12.0, k.text, s);
    if !kind.is_empty() {
        // (a chip lower than usual, to fit its row)
        let t = kind.to_uppercase();
        let tw = p.width_k(&t, 8.5 * s, 5) / s;
        crate::draw::capped(crate::draw::theme_corner(14.0, 2.0) * s, || edged(pm, x + 10.0 + nw + 7.0, a - 7.0, tw + 12.0, 14.0, 7.0, s, alpha(k.high, 0.6), if k.line.alpha() > 0.05 { k.line } else { alpha(k.text, 0.18) }));
        p.text_k(pm, &t, (x + 10.0 + nw + 13.0) * s, a * s, 8.5 * s, k.quiet, 5);
    }
    let full = f > 0.92;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    meter(pm, x + 10.0, m - 2.5, w - 20.0, 5.0, f, if full { danger } else { k.accent }, s, k);
    say(p, pm, &crate::i18n::trf("{} free", &[&bytes(size.saturating_sub(*used))]), x + 10.0, b, 10.0, 0, w * 0.5, k.sub, s);
    say_end(p, pm, crate::i18n::tr(if ro { "read-only" } else { "writable" }), x + w - 10.0, b, 10.0, 0, w * 0.45, k.sub, s);
}

// ── Monitor ──

fn monitor(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink) {
    let mon = MON.lock().ok().and_then(|m| m.clone()).unwrap_or_default();
    let known = !mon.cores.is_empty();
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let top_h = 270.0;
    panel(pm, x, y, w, top_h, s, k);
    // (more threads than there's room for: two or four to a column, the average)
    let n = mon.cores.len();
    let by = n.div_ceil(16).max(1);
    let cols: Vec<f32> = mon.cores.chunks(by).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let st = v.extra.stats;
    let (cpu, gpu, mem) = (st.map_or(0.0, |t| t.cpu as f32 / 100.0), st.filter(|t| t.gpu_seen).map(|t| t.gpu as f32 / 100.0), st.filter(|t| t.mem_total > 0).map_or(0.0, |t| t.mem_used as f32 / t.mem_total as f32));
    let temp = st.map(|t| t.temp).filter(|t| *t > 0.0);
    let cw = 366.0;
    if set().chip { art::chip((x + 6.0, y + 3.0, cw + 6.0, top_h - 6.0), cols.clone(), [cpu, gpu.unwrap_or(0.0), mem, temp.map_or(0.0, |t| t / 100.0)], known, k.accent, k.text, k.well); }
    else {
        // (without its depth: a column a thread, plain)
        let bw = (cw - 40.0) / cols.len().max(1) as f32;
        for (i, c) in cols.iter().enumerate() {
            let bx = x + 30.0 + i as f32 * bw;
            for b in 0..10 { let lit = (c * 10.0 - b as f32).clamp(0.0, 1.0); Painter::pill_plain(pm, (bx + 1.5) * s, (y + 218.0 - b as f32 * 20.0) * s, (bw - 3.0) * s, 15.0 * s, 2.5 * s, lerp(alpha(k.text, 0.08), k.accent, lit)); }
        }
    }
    // the four gauges
    let gx0 = x + cw + 20.0;
    let (gw, gh) = ((x + w - 13.0 - gx0 - GAP) / 2.0, (top_h - 26.0 - GAP) / 2.0);
    let cell = |i: usize| (gx0 + (i % 2) as f32 * (gw + GAP), y + 13.0 + (i / 2) as f32 * (gh + GAP), gw, gh);
    let fives = |l: Vec<f32>| -> Vec<f32> { l.chunks(5).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect() };
    let cpu_name = short_cpu(&of(v, "cpu"));
    let ghz = if mon.mhz > 0.0 { format!("{:.1} GHz", mon.mhz / 1000.0) } else { String::new() };
    let join = |l: Vec<String>| l.into_iter().filter(|t| !t.is_empty() && t != "—").collect::<Vec<_>>().join(" · ");
    gauge(p, pm, 0, cell(0), ("CPU", pct(cpu), pct(cpu), cpu), minute(v, 0), Bars::Up(cols, crate::i18n::trf("{} threads", &[&n])), join(vec![cpu_name, ghz]), false, s, k);
    let g = st.filter(|t| t.gpu_seen);
    let note = g.map_or(crate::i18n::tr("No graphics card says how busy it is").to_string(), |t| join(vec![if t.vram_total > 0 && !t.gpu_inside { crate::i18n::trf("{} of {} video memory", &[&bytes(t.vram_used), &bytes(t.vram_total)]) } else { String::new() }, if t.gpu_watts > 0.5 { format!("{} W", t.gpu_watts.round()) } else { String::new() }]));
    let t = gpu.map_or("—".into(), pct);
    gauge(p, pm, 1, cell(1), ("GPU", t.clone(), t, gpu.unwrap_or(0.0)), minute(v, 1), Bars::Up(fives(minute(v, 1)), crate::i18n::tr("last 60 s").to_string()), note, false, s, k);
    let (used, all) = st.map_or((0, 0), |t| (t.mem_used, t.mem_total));
    let free = mon.mem[2] as f32 / all.max(1) as f32;
    let swap = mon.mem[3].saturating_sub(mon.mem[4]);
    // (its dial says a share, as the two beside it; the amount is at the right (#122))
    gauge(p, pm, 2, cell(2), ("Memory", if used > 0 && all > 0 { pct(mem) } else if used > 0 { bytes(used) } else { "—".into() }, if all > 0 { format!("{:.1} / {}", used as f64 / 1073741824.0, bytes(all)) } else { "—".into() }, mem), minute(v, 2),
        Bars::Parts(vec![(mem, 1.0), ((1.0 - mem - free).max(0.0), 0.45)]), join(vec![crate::i18n::trf("cache {}", &[&bytes((mon.mem[1].saturating_sub(mon.mem[2])).min(all))]), if mon.mem[3] > 0 { crate::i18n::trf("swap {}", &[&bytes(swap)]) } else { String::new() }]), false, s, k);
    const HOT: f32 = 85.0;
    let warm = temp.is_some_and(|t| t >= HOT);
    let (tv, tn) = temp.map_or(("—".to_string(), crate::i18n::tr("No sensor says how warm it is").to_string()), |t| (deg(t), crate::i18n::tr(if warm { "Hot" } else { "Normal" }).to_string()));
    let gt = st.filter(|t| t.gpu_temp > 0.0).map_or(String::new(), |t| format!("GPU {}", deg(t.gpu_temp)));
    gauge(p, pm, 3, cell(3), ("Temperature", tv.clone(), tv, temp.unwrap_or(0.0) / 100.0), minute(v, 3), Bars::Up(fives(minute(v, 3)), crate::i18n::tr("last 60 s").to_string()), join(vec![tn, gt, format!("≥ {}", deg(HOT))]), warm, s, k);
    // the disks
    let (dy, dh) = (y + top_h + GAP, h - top_h - GAP);
    let dw = 662.0;
    panel(pm, x, dy, dw, dh, s, k);
    title(p, pm, "hard_drive", "Disks", x + 14.0 + more_in(dw, dh, 14.0), dy + 21.0, dw * 0.5, s, k);
    let l = v.extra.disks;
    let c = l.len().max(1) as f32;
    let row = ((dh - 38.0 - 12.0 - 7.0 * (c - 1.0)) / c).min(56.0);
    if l.is_empty() { say(p, pm, "Reading the disks…", x + 16.0, dy + 60.0, 12.5, 0, dw - 32.0, k.sub, s); }
    for (i, d) in l.iter().enumerate() { disk(p, pm, d, (x + 13.0, dy + 38.0 + i as f32 * (row + 7.0), dw - 26.0, row), s, k); }
    // the internet
    let nx = x + dw + GAP;
    let nw = w - dw - GAP;
    panel(pm, nx, dy, nw, dh, s, k);
    let e = more_in(nw, dh, 14.0);
    let (ix, iw) = (nx + 14.0 + e, nw - 28.0 - 2.0 * e);
    title(p, pm, "language", "Internet", ix, dy + 21.0, iw * 0.6, s, k);
    let every = crate::i18n::tr("every 3 s").to_string();
    let ew = chip_w(p, &every, s);
    chip(p, pm, &every, ix + iw - ew, dy + 21.0, false, s, k);
    let pings = v.extra.pings;
    let last = pings.last().copied();
    let there: Vec<f32> = pings.iter().copied().filter(|t| *t >= 0.0).collect();
    let big = match last { None => "…".to_string(), Some(t) if t < 0.0 => crate::i18n::tr("Offline").to_string(), Some(t) => format!("{} ms", if t < 10.0 { (t * 10.0).round() / 10.0 } else { t.round() }) };
    say(p, pm, &big, ix, dy + 54.0, 29.0, 0, iw * 0.6, if last.is_some_and(|t| t < 0.0) { danger } else { k.text }, s);
    let speed = mon.rate.map_or(String::new(), |r| format!("↓ {}  ↑ {}", rate(r.0), rate(r.1)));
    say_end(p, pm, &speed, ix + iw, dy + 48.0, 10.5, 0, iw * 0.5, k.sub, s);
    say_end(p, pm, &crate::i18n::trf("to {}", &[&"1.1.1.1"]), ix + iw, dy + 63.0, 10.0, 0, iw * 0.4, k.sub, s);
    let most = there.iter().copied().fold(1.0f32, f32::max) * 1.25;
    let line: Vec<f32> = pings.iter().map(|t| if *t < 0.0 { 0.0 } else { t / most }).collect();
    art::graph(pm, &line, (ix, dy + 78.0, iw, 60.0), s, k.accent);
    let bw = iw / 60.0;
    let avg = there.iter().sum::<f32>() / there.len().max(1) as f32;
    for i in 0..60usize {
        let val = (i + pings.len()).checked_sub(60).and_then(|j| pings.get(j)).copied();
        let c = match val { None => alpha(k.text, 0.08), Some(t) if t < 0.0 => danger, Some(t) if t > avg * 1.4 => k.accent, _ => alpha(k.accent, 0.42) };
        Painter::pill_plain(pm, (ix + i as f32 * bw + 0.6) * s, (dy + 148.0) * s, (bw - 1.2) * s, 6.0 * s, 1.2 * s, c);
    }
    let ms = |t: Option<f32>| t.map_or("—".to_string(), |t| format!("{} ms", t.round()));
    let lost = if pings.is_empty() { "—".into() } else { pct((pings.len() - there.len()) as f32 / pings.len() as f32) };
    let bw = (iw - 18.0) / 4.0;
    for (i, (label, val)) in [("Lowest", ms(there.iter().copied().reduce(f32::min))), ("Highest", ms(there.iter().copied().reduce(f32::max))), ("Average", ms((!there.is_empty()).then_some(avg))), ("Lost", lost)].into_iter().enumerate() {
        let bx = ix + i as f32 * (bw + 6.0);
        inner(pm, (bx, dy + 166.0, bw, 42.0), s, k);
        say(p, pm, label, bx + 9.0, dy + 179.0, 9.0, 0, bw - 16.0, k.sub, s);
        say(p, pm, &val, bx + 9.0, dy + 195.0, 12.0, 5, bw - 16.0, k.text, s);
    }
    say(p, pm, &mon.iface_note(), ix, dy + dh - 20.0, 10.5, 0, iw, k.sub, s);
}
/// a temperature in the unit picked (readings are °C)
fn deg(t: f32) -> String { if crate::desk::unit() == "°F" { format!("{}°F", (t * 1.8 + 32.0).round()) } else { format!("{}°C", t.round()) } }

/// under a gauge's graph: bars, or parts of one line (how much, how lit)
enum Bars { Up(Vec<f32>, String), Parts(Vec<(f32, f32)>) }
/// one of Monitor's four: a ring with the value in it, the last minute, bars, a word on it
#[allow(clippy::too_many_arguments)]
fn gauge(p: &mut Painter, pm: &mut PixmapMut, i: usize, (x, y, w, h): Box4, (name, mid, end, val): (&str, String, String, f32), hist: Vec<f32>, bars: Bars, note: String, warm: bool, s: f32, k: &Ink) {
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let col = if warm { danger } else { k.accent };
    inner(pm, (x, y, w, h), s, k);
    let d = 74.0;
    let (cx, cy) = (x + 14.0 + d / 2.0, y + h / 2.0);
    art::gauge(pm, id("hubgauge", i), (cx, cy, d, 6.0), s, val, col, k.control);
    let px = fit_px_k(p, &mid, 14.0, d - 20.0, s, 5);
    centered(p, pm, &mid, cx, cy, px, k.text, 5, s);
    let (tx, tw) = (x + d + 28.0, w - d - 41.0);
    let ew = say_end(p, pm, &end, x + w - 13.0, y + 17.0, 11.0, 0, tw * 0.62, k.quiet, s);
    say(p, pm, name, tx, y + 17.0, 12.5, 5, tw - ew - 8.0, k.text, s);
    art::graph(pm, &hist, (tx, y + 29.0, tw, 32.0), s, col);
    match bars {
        Bars::Up(l, what) => {
            let ww = p.width_k(&what, 9.0 * s, 0) / s + 8.0;
            let n = l.len().max(1) as f32;
            let bw = (tw - ww) / n;
            for (j, b) in l.iter().enumerate() { let bh = (b.clamp(0.0, 1.0) * 19.0).max(1.5); crate::draw::capped(1.5 * s, || Painter::pill_plain(pm, (tx + j as f32 * bw) * s, (y + 86.0 - bh) * s, (bw - 2.0).max(1.0) * s, bh * s, 1.5 * s, alpha(col, 0.75))); }
            say_end(p, pm, &what, x + w - 13.0, y + 80.0, 9.0, 0, ww, k.sub, s);
        }
        Bars::Parts(l) => {
            Painter::pill_plain(pm, tx * s, (y + 72.0) * s, tw * s, 10.0 * s, 5.0 * s, k.control);
            let all: f32 = l.iter().map(|t| t.0).sum::<f32>().min(1.0);
            let first = l.first().map_or(0.0, |t| t.0);
            if all > 0.01 { Painter::pill_plain(pm, tx * s, (y + 72.0) * s, (tw * all).max(10.0) * s, 10.0 * s, 5.0 * s, alpha(col, 0.42)); }
            if first > 0.01 { Painter::pill_plain(pm, tx * s, (y + 72.0) * s, (tw * first).max(10.0) * s, 10.0 * s, 5.0 * s, col); }
        }
    }
    say(p, pm, &note, tx, y + h - 15.0, 10.0, 0, tw, if warm { danger } else { k.sub }, s);
}

// ── Network ──

fn network(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32) {
    let Some((d, st, nh, over)) = v.net else { return };
    block(x, y, w, h);
    let mut hh = nh.borrow_mut();
    hh.clear();
    let pos = v.motion.borrow_mut().to(id("nettab", 0), st.tab as f32, 260.0, OUT_CUBIC);
    let _new = crate::netpage::card_look(x);
    // (the tabs stay; under them the page scrolls)
    let view = (y + 54.0, h - 54.0);
    let mut lay = |p: &mut Painter, hh: &mut Vec<_>, sc: f32| -> Option<(crate::draw::Scratch, f32)> {
        let mut l = crate::draw::scratch(pm.width(), pm.height())?;
        super::net::begin();
        let full = crate::netpage::draw(p, &mut l.as_mut(), y - sc, s, w, d, st, over, hh, true, pos);
        Some((l, full))
    };
    let sc = st.scroll.get().clamp(0.0, st.max_scroll.get());
    let Some((mut layer, full)) = lay(p, &mut hh, sc) else { return };
    st.max_scroll.set((full - h).max(0.0));
    let mut now = sc.min(st.max_scroll.get());
    let mut want = now;
    if *st.open_seen.borrow() != st.open {
        *st.open_seen.borrow_mut() = st.open.clone();
        let (a, b) = st.open_span.get();
        if st.open.is_some() { want = if b - now > h - 8.0 { b - h + 8.0 } else if a - now < 60.0 { a - 60.0 } else { now }; }
    }
    if !st.focus_seen.replace(true) {
        let at = st.focus.as_ref().and_then(|f| hh.iter().find(|t| &t.4 == f).map(|t| (t.1 - y + sc, t.1 - y + sc + t.3)));
        if let Some((a, b)) = at { want = if b + 10.0 - now > h { b + 10.0 - h } else if a - 64.0 < now { a - 64.0 } else { now }; }
    }
    want = want.clamp(0.0, st.max_scroll.get());
    if (want - sc).abs() > 0.5 {
        now = want;
        st.scroll.set(now);
        hh.clear();
        match lay(p, &mut hh, now) { Some((l, _)) => layer = l, None => return }
    }
    *st.spots.borrow_mut() = hh.iter().map(|t| (t.0, t.1 - y + now, t.2, t.3, t.4.clone())).collect();
    crate::netpage::ring(p, &mut layer.as_mut(), st, y - now, w, s);
    // (another tab: its page slides in from that side)
    let off = pos - st.tab as f32;
    if off.abs() > 0.004 { super::net::forget(); crate::draw::blit_shift(pm, &layer, ((x - 2.0) * s, view.0 * s, (x + w + 2.0) * s, (view.0 + view.1) * s), -off * 30.0 * s, 1.0 - off.abs().min(1.0)); }
    else if super::net::show(p, pm, layer, crate::netpage::said(d, st, (now * s) as i32, (x * s) as i32, (y * s) as i32), (x, view.0, w, view.1), s) { v.motion.borrow_mut().moving = true; }
    // (the tabs: drawn where they are, whatever's scrolled)
    hh.retain(|t| !matches!(t.4, crate::netpage::Hit::Tab(_)) && t.1 + t.3 > view.0 + 2.0 && t.1 < view.0 + view.1 - 2.0);
    for t in hh.iter_mut() { let (a, b) = (t.1.max(view.0), (t.1 + t.3).min(view.0 + view.1)); (t.1, t.3) = (a, b - a); }
    crate::netpage::tabs(p, pm, y, s, w, d, st, over, &mut hh, pos);
}

// ── Media ──

#[allow(clippy::too_many_lines)]
fn song_page(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink) {
    use crate::mediapage::{Hit as M, PRESETS, TABS};
    let Some((m, cell)) = &v.media else { return };
    let mut hits = cell.borrow_mut();
    hits.clear();
    let (has, playing) = (!m.media.title.is_empty(), m.media.playing && !m.media.title.is_empty());
    let tone = m.tone;
    let on_tone = if 0.3 * tone.red() + 0.59 * tone.green() + 0.11 * tone.blue() > 0.55 { crate::draw::c(0x15, 0x16, 0x1a, 255) } else { crate::draw::c(255, 255, 255, 255) };
    let (top_h, deck_h) = (224.0, 58.0);
    let dy = y + top_h + GAP;
    let by = dy + deck_h + GAP;
    let bh = y + h - by;
    // the song
    panel(pm, x, y, w, top_h, s, k);
    if has { wash(pm, (x, y, w, top_h), s, alpha(tone, 0.34), alpha(tone, 0.03)); }
    let mut clock = v.motion.borrow_mut();
    let mo = &mut *clock;
    let e = into(w, top_h, 16.0);
    let cv = 118.0;
    art::sleeve(x + 18.0 + e, y + (top_h - cv) / 2.0, cv, &m.media.title, playing, k.control, k.text, k.accent);
    let tx = x + 18.0 + e + cv * 1.47 + 20.0;
    let wide = 236.0;
    let sx = x + w - 14.0 - e - wide;
    if set().waves { let from = sx - 6.0; art::sheet((from, y + 1.0, x + w - 1.0 - from, top_h - 2.0), (round(w, top_h, s) - s).max(0.0), playing, k.accent, k.well); }
    else { art::capsules((sx + 14.0, y + 52.0, wide - 28.0, top_h - 104.0), 32, playing, tone); }
    let room = sx - 10.0 - tx;
    let over = |h: &M| m.hover == Some(h);
    if !has {
        // (these words alone, in the middle of the room between the record and the waves)
        let t = crate::i18n::tr("Nothing is playing");
        let px = fit_px_k(p, t, 20.0, room, s, 5);
        centered(p, pm, t, tx + room / 2.0, y + top_h / 2.0, px, k.text, 5, s);
    } else {
        caps_px(p, pm, if playing { "Playing" } else { "Paused" }, tx, y + 32.0, room, 10.0, s, k.sub);
        let t = crate::i18n::theirs(&m.media.title);
        let lines = crate::faces::wrap_pub(p, &t, 20.0 * s, room * s, 5);
        let mut ty = y + 56.0;
        if lines.len() > 1 { for (i, l) in lines.iter().take(2).enumerate() { let l = if i == 1 && lines.len() > 2 { format!("{l}…") } else { l.clone() }; say(p, pm, &l, tx, ty - 3.0, 17.0, 5, room, k.text, s); ty += 20.0; } } else { say(p, pm, &t, tx, ty, 20.0, 5, room, k.text, s); ty += 22.0; }
        let who = [m.media.artist.clone(), m.media.album.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        say(p, pm, if who.is_empty() { "Unknown artist" } else { &who }, tx, ty, 12.5, 0, room, k.quiet, s);
        // what it's heard from, and what plays it
        let mut cy = y + 122.0;
        let out = m.sound.current().map(|d| crate::i18n::theirs(&d.desc)).unwrap_or_else(|| crate::i18n::tr("No output").to_string());
        for (n, (ic, t, more, hit)) in [("speaker", out, false, M::Output), ("graphic_eq", if m.player.name.is_empty() { crate::i18n::tr("A player").to_string() } else { crate::i18n::theirs(&m.player.name) }, m.player.count > 1, M::Player)].into_iter().enumerate() {
            let t = p.fit(&t, 10.5 * s, 0, (room - 48.0) * s);
            let cw = p.width_k(&t, 10.5 * s, 0) / s + 32.0 + if more { 14.0 } else { 0.0 };
            let hk = mo.to(id("mchip", n), over(&hit) as u8 as f32, 150.0, OUT_CUBIC);
            crate::draw::capped(crate::draw::theme_corner(20.0, 2.0) * s, || edged(pm, tx, cy - 10.0, cw, 20.0, 10.0, s, alpha(k.text, 0.05 + 0.07 * hk), alpha(k.text, 0.16)));
            glyph(p, pm, ic, tx + 13.0, cy, 12.0, k.quiet, s);
            p.text_k(pm, &t, (tx + 23.0) * s, cy * s, 10.5 * s, k.text, 0);
            if more { glyph(p, pm, "unfold_more", tx + cw - 11.0, cy, 12.0, k.sub, s); }
            hits.push((tx, cy - 11.0, cw, 22.0, hit));
            cy += 24.0;
        }
        // the buttons
        let row = y + top_h - 36.0;
        let pop = mo.to(id("mpop", 0), 1.0, 510.0, OUT_BACK);
        let mut bx = tx - 6.0;
        for (i, (ic, d, hit)) in [("shuffle", 30.0, M::Shuffle), ("skip_previous", 34.0, M::Prev), (if playing { "pause" } else { "play_arrow" }, 44.0, M::Play), ("skip_next", 34.0, M::Next), (if m.player.looping.as_deref() == Some("Track") { "repeat_one" } else { "repeat" }, 30.0, M::Repeat)].into_iter().enumerate() {
            let hk = mo.to(id("mptr", i), over(&hit) as u8 as f32, 150.0, OUT_CUBIC);
            let pk = mo.to(id("mprs", i), (m.pressed == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
            let lead = hit == M::Play;
            let on = match hit { M::Shuffle => m.player.shuffle == Some(true), M::Repeat => m.player.looping.as_deref().is_some_and(|l| l != "None"), _ => false };
            let usable = match hit { M::Shuffle => m.player.shuffle.is_some(), M::Repeat => m.player.looping.is_some(), _ => true };
            let z = d * (1.0 - 0.06 * pk) * if lead { pop } else { 1.0 };
            let cx = bx + d / 2.0;
            if lead { Painter::pill(pm, (cx - z / 2.0) * s, (row - z / 2.0) * s, z * s, z * s, z / 2.0 * s, tint(tone, on_tone, 0.08 * hk)); }
            else if hk > 0.003 { Painter::pill(pm, (cx - z / 2.0) * s, (row - z / 2.0) * s, z * s, z * s, z / 2.0 * s, alpha(k.text, 0.10 * hk)); }
            glyph_f(p, pm, ic, cx, row, d * 0.54, if lead { on_tone } else if on { tone } else if usable { k.text } else { alpha(k.text, 0.35) }, s, lead);
            if on { Painter::pill_plain(pm, (cx - 2.0) * s, (row + d / 2.0 - 3.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, tone); }
            if usable { hits.push((bx, row - d / 2.0, d, d, hit)); }
            bx += d + 6.0;
        }
    }
    // the deck: what's under it, where the song is, the volume, the sound
    panel(pm, x, dy, w, deck_h, s, k);
    let mid = dy + deck_h / 2.0;
    let mut bx = x + 10.0;
    for (i, (ic, name)) in TABS.iter().enumerate() {
        let hit = M::Tab(i);
        let ok = mo.to(id("mdtab", i), (i == m.tab) as u8 as f32, 260.0, STANDARD);
        let hk = mo.to(id("mtab", i), (over(&hit) && i != m.tab) as u8 as f32, 150.0, OUT_CUBIC);
        let nw = (p.width_k(name, 12.0 * s, 5) / s).min(96.0);
        let bw = 34.0 + (nw + 12.0) * ok;
        crate::draw::capped(crate::draw::theme_corner(34.0, 2.0) * s, || Painter::pill(pm, bx * s, (mid - 17.0) * s, bw * s, 34.0 * s, 11.0 * s, lerp(alpha(k.text, 0.08 * hk), tone, ok)));
        let ink = lerp(k.quiet, on_tone, ok);
        glyph_f(p, pm, ic, bx + 17.0, mid, 17.0, ink, s, i == m.tab);
        if ok > 0.05 { let t = p.fit(name, 12.0 * s, 5, (nw * ok + 2.0) * s); if ok > 0.7 { p.text_k(pm, &t, (bx + 32.0) * s, mid * s, 12.0 * s, alpha(ink, (ok - 0.7) / 0.3), 5); } }
        hits.push((bx, mid - 18.0, bw, 36.0, hit));
        bx += bw + 3.0;
    }
    let cave = 92.0;
    let cx0 = x + w - 11.0 - cave;
    inner(pm, (cx0, dy + 9.0, cave, deck_h - 18.0), s, k);
    art::capsules((cx0 + 8.0, dy + 15.0, cave - 16.0, deck_h - 30.0), 20, playing, tone);
    // (the output the page shows: its own level)
    let (vol, muted) = m.sound.current().map_or((v.data.volume, v.data.muted), |d| (d.vol, d.muted));
    let vt = if muted { "—".to_string() } else { pct(vol) };
    say_end(p, pm, &vt, cx0 - 9.0, mid, 10.5, 0, 34.0, k.sub, s);
    let (vx, vw) = (cx0 - 9.0 - 32.0 - 62.0, 58.0);
    let grow = mo.to(id("mknob", 1), (m.pressed == Some(&M::Volume) || over(&M::Volume)) as u8 as f32, 150.0, OUT_BACK);
    level(pm, vx, mid, vw, vol, grow, if muted { alpha(k.text, 0.4) } else { tone }, s, k);
    let ik = mo.to(id("micon", 0), over(&M::VolIcon) as u8 as f32, 150.0, OUT_CUBIC);
    if ik > 0.003 { fill(pm, vx - 27.0, mid - 12.0, 24.0, 24.0, 8.0, s, alpha(k.text, 0.09 * ik)); }
    glyph(p, pm, if muted { "volume_off" } else { "volume_up" }, vx - 15.0, mid, 16.0, k.quiet, s);
    if m.tab != 1 { hits.push((vx, mid - 14.0, vw, 28.0, M::Volume)); hits.push((vx - 28.0, mid - 14.0, 26.0, 28.0, M::VolIcon)); }
    let live = has && m.media.len > 0.0;
    let end = vx - 34.0;
    let both = if live { { let at = song_held().map_or(m.pos, |f| f as f64 * m.media.len); format!("{} / -{}", mmss(at), mmss(m.media.len - at)) } } else { "—".into() };
    let widest = tnum_w(p, &format!("{} / -{}", mmss(m.media.len), mmss(m.media.len)), 10.0 * s, 0) / s + 8.0;
    let (qx, qw) = (bx + 12.0, end - widest - bx - 12.0);
    if qw > 40.0 {
        let grab = mo.to(id("mseek", 0), if song_held().is_some() { 1.0 } else if over(&M::Seek) { 0.5 } else { 0.0 }, 150.0, OUT_CUBIC);
        art::seek(qx, mid, qw, live, grab, tone, k.control, k.text);
        say_end(p, pm, &both, end, mid, 10.0, 0, widest, k.sub, s);
        if live { hits.push((qx, mid - 12.0, qw, 24.0, M::Seek)); }
    }
    if m.tab != 0 {
        panel(pm, x, by, w, bh, s, k);
        let slide = mo.to(id("mediatab", 0), m.tab as f32, 260.0, OUT_CUBIC);
        // (Audio, Apps and Lyrics as the classic page has them: they ask for the clock themselves)
        drop(clock);
        crate::mediapage::body(p, pm, s, [x + 14.0, by + 14.0, w - 28.0, bh - 28.0], m, &mut hits, slide);
        return;
    }
    mo.to(id("mediatab", 0), 0.0, 260.0, OUT_CUBIC);
    faders(p, pm, m, (x, by, w, bh), s, (tone, on_tone), mo, k, &mut hits, PRESETS);
}
/// the equaliser: its switch and presets, then ten faders
#[allow(clippy::too_many_arguments)]
fn faders(p: &mut Painter, pm: &mut PixmapMut, m: &crate::mediapage::View, (x, y, w, h): Box4, s: f32, (tone, on_tone): (Color, Color), mo: &mut crate::draw::Motion, k: &Ink, hits: &mut Vec<(f32, f32, f32, f32, crate::mediapage::Hit)>, presets: [(&str, [f32; 10]); 6]) {
    use crate::mediapage::{eq_reach, Hit as M};
    let e = m.eq;
    let can = e.missing.is_empty();
    let over = |h: &M| m.hover == Some(h);
    let mut top = y;
    block(x, y, w, 40.0);
    if !can {
        let danger = p.colors.m("error", (255, 180, 171), 1.0);
        let (t1, t2) = if e.missing == "old" { ("The equalizer needs a newer WirePlumber", "Version 0.5 or newer. It comes with your system's updates.") } else { ("The equalizer needs PipeWire", "Your sound doesn't run on it. The volume and everything else work as they are.") };
        crate::draw::capped(crate::draw::theme_corner(46.0, 4.0) * s, || edged(pm, x, top, w, 46.0, 14.0, s, lerp(k.well, danger, 0.22), alpha(danger, 0.5)));
        glyph(p, pm, "warning", x + 21.0, top + 23.0, 18.0, danger, s);
        say(p, pm, t1, x + 40.0, top + 16.0, 12.5, 5, w - 54.0, k.text, s);
        say(p, pm, t2, x + 40.0, top + 32.0, 11.0, 0, w - 54.0, k.quiet, s);
        top += 46.0 + 8.0;
    }
    // the switch and the presets
    let a = if can { 1.0 } else { 0.45 };
    let mut bx = x;
    let on = crate::i18n::tr(if e.enabled { "On" } else { "Off" }).to_string();
    for i in 0..presets.len() + 1 {
        let (name, lit, hit) = if i == 0 { (on.as_str(), e.enabled, M::EqToggle) } else { (presets[i - 1].0, e.preset == presets[i - 1].0, M::Preset(i - 1)) };
        let icon = if i == 0 { 20.0 } else { 0.0 };
        let bw = p.width_k(name, 12.0 * s, 5) / s + 26.0 + icon;
        if bx + bw > x + w { break; }
        let hk = mo.to(id("mpre", i + 20), (over(&hit) && can) as u8 as f32, 150.0, OUT_CUBIC);
        let ok = mo.to(id("mpreo", i), lit as u8 as f32, 220.0, OUT_CUBIC);
        crate::draw::capped(crate::draw::theme_corner(30.0, 6.0) * s, || edged(pm, bx, top, bw, 30.0, 15.0, s, alpha(tint(lerp(k.high, tone, ok), k.text, 0.08 * hk), a), k.line));
        let ink = alpha(lerp(k.text, on_tone, ok), a);
        if i == 0 { glyph_f(p, pm, "power_settings_new", bx + 19.0, top + 15.0, 15.0, ink, s, lit); }
        p.text_k(pm, name, (bx + 13.0 + icon) * s, (top + 15.0) * s, 12.0 * s, ink, 5);
        if can { hits.push((bx, top, bw, 30.0, hit)); }
        bx += bw + 6.0;
        if i == 0 { Painter::pill_plain(pm, (bx + 1.0) * s, (top + 6.0) * s, s, 18.0 * s, 0.0, alpha(k.text, 0.16)); bx += 9.0; }
    }
    if e.preset == "Custom" { let t = crate::i18n::tr("Custom").to_string(); let cw = chip_w(p, &t, s); if bx + cw + 4.0 < x + w { chip(p, pm, &t, bx + 4.0, top + 15.0, false, s, k); } }
    top += 40.0;
    // the faders
    let fh = y + h - top;
    panel(pm, x, top, w, fh, s, k);
    let op = if e.enabled && can { 1.0 } else { 0.42 };
    let col = (w - 40.0) / 10.0;
    let (ty, th) = (top + 36.0, fh - 36.0 - 34.0);
    let mid = ty + th / 2.0;
    let reach = eq_reach(th);
    for i in 0..10 {
        let cx = x + 20.0 + (i as f32 + 0.5) * col;
        let (set, g) = (e.gains[i], m.eq_shown[i]);
        let at = mid - (g / 12.0).clamp(-1.0, 1.0) * reach;
        // (the track, and marks at its sides every 6 dB)
        crate::draw::capped(6.0 * s, || edged(pm, cx - 6.0, ty, 12.0, th, 6.0, s, alpha(k.control, 0.55), alpha(k.text, 0.12)));
        for m in [-12.0f32, -6.0, 6.0, 12.0] { let yy = mid - m / 12.0 * reach; for sx in [-15.0, 9.0] { Painter::pill_plain(pm, (cx + sx) * s, (yy - 0.5) * s, 6.0 * s, s, 0.0, alpha(k.text, 0.22 * op)); } }
        Painter::pill_plain(pm, (cx - 14.0) * s, (mid - 0.75) * s, 28.0 * s, 1.5 * s, 0.0, alpha(k.text, 0.5 * op));
        // (from the middle to the knob, in the tone)
        let (a, b) = (at.min(mid), at.max(mid));
        if b - a > 0.5 {
            if let (Some(path), Some(sh)) = (rrect((cx - 4.0) * s, a * s, 8.0 * s, (b - a) * s, 0.0), LinearGradient::new(Point::from_xy(0.0, mid * s), Point::from_xy(0.0, at * s), vec![GradientStop::new(0.0, alpha(tone, 0.22 * op)), GradientStop::new(1.0, alpha(tone, op))], SpreadMode::Pad, Transform::identity())) {
                let paint = Paint { anti_alias: true, shader: sh, ..Default::default() };
                pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
        }
        let hot = over(&M::Band(i)) || m.pressed == Some(&M::Band(i));
        let hk = mo.to(id("mband", i), (hot && can) as u8 as f32, 150.0, OUT_BACK);
        let d = 18.0 + 4.0 * hk;
        Painter::pill_plain(pm, (cx - d / 2.0 - 3.0) * s, (at - d / 2.0 - 3.0) * s, (d + 6.0) * s, (d + 6.0) * s, (d / 2.0 + 3.0) * s, alpha(tone, (0.16 + 0.14 * hk.max(0.0)) * op));
        Painter::pill_plain(pm, (cx - d / 2.0) * s, (at - d / 2.0) * s, d * s, d * s, d / 2.0 * s, lerp(k.control, tone, op));
        Painter::pill_plain(pm, (cx - 2.5) * s, (at - 2.5) * s, 5.0 * s, 5.0 * s, 2.5 * s, alpha(on_tone, 0.7));
        let t = format!("{}{} dB", if set > 0.0 { "+" } else { "" }, if set.fract() == 0.0 { format!("{}", set as i32) } else { format!("{set:.1}") });
        let px = fit_px_k(p, &t, 11.0, col - 4.0, s, 5);
        centered(p, pm, &t, cx, top + 20.0, px, alpha(k.text, op), 5, s);
        let f = crate::eq::FREQS[i];
        centered(p, pm, &if f >= 1000 { format!("{} kHz", f / 1000) } else { format!("{f} Hz") }, cx, top + fh - 18.0, 10.0, alpha(k.sub, op), 0, s);
        if can { hits.push((cx - col / 2.0, ty, col, th, M::Band(i))); }
    }
}

// ── Wellbeing ──

/// a day's hours still to come, as they usually go: the average of the same hour on the days before
/// (two weeks of them, those the PC was used on; three at least)
pub fn usual(d: &serde_json::Value, back: i64) -> Option<[f32; 24]> {
    let mut sum = [0.0f32; 24];
    let mut n = 0;
    for b in back + 1..=back + 14 {
        let key = crate::wellpage::day(b).0;
        let l: Vec<f32> = (0..24).map(|h| d["hours"][&key][h].as_u64().unwrap_or(0) as f32).collect();
        if l.iter().all(|x| *x < 1.0) { continue; }
        for (s, x) in sum.iter_mut().zip(&l) { *s += x; }
        n += 1;
    }
    (n >= 3).then(|| sum.map(|x| x / n as f32))
}

thread_local! {
    /// the week whose hours are on the page (its Monday, days back): another one comes in anew
    static HEAT: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}
fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, v: &View, (x, y, w, h): Box4, s: f32, k: &Ink) {
    use crate::wellpage::{average, day, fmt, total, Hit as B};
    let Some((d, back, week, names, over, cell)) = &v.well else { return };
    let (back, week, over) = (*back, *week, *over);
    let mut out = cell.borrow_mut();
    out.clear();
    let mo = &mut *v.motion.borrow_mut();
    let (key, said) = day(back);
    let days = crate::wellpage::week_of(back);
    let span = format!("{} – {}", crate::wellpage::date(days[0]), crate::wellpage::date(days[6]));
    // the day or its week
    block(x, y, w, 32.0);
    let names2 = [crate::i18n::tr("Day").to_string(), crate::i18n::tr("Week").to_string()];
    let sw = names2.iter().map(|t| p.width_k(t, 12.0 * s, 5) / s + 26.0).fold(58.0f32, f32::max);
    crate::draw::capped(crate::draw::theme_corner(32.0, 2.0) * s, || edged(pm, x, y, 2.0 * sw + 6.0, 32.0, 10.0, s, k.high, k.line));
    let on = mo.to(id("hbmode", 0), week as u8 as f32, 260.0, STANDARD);
    crate::draw::capped(crate::draw::theme_corner(26.0, 2.0) * s, || Painter::pill(pm, (x + 3.0 + sw * on) * s, (y + 3.0) * s, sw * s, 26.0 * s, 8.0 * s, k.accent));
    for (i, t) in names2.iter().enumerate() {
        let near = if i == 0 { 1.0 - on } else { on };
        let hk = mo.to(id("hbmodeh", i), (over == Some(B::Week(i == 1))) as u8 as f32, 150.0, OUT_CUBIC);
        centered(p, pm, t, x + 3.0 + sw * (i as f32 + 0.5), y + 16.0, 12.0, lerp(lerp(k.quiet, k.text, hk), k.on_accent, near), 5, s);
        out.push((x + 3.0 + sw * i as f32, y, sw, 32.0, B::Week(i == 1)));
    }
    say(p, pm, if week { &span } else { &said }, x + 2.0 * sw + 22.0, y + 16.0, 16.0, 5, w * 0.4, k.text, s);
    // and those beside it
    let today = crate::i18n::tr("Today").to_string();
    let tw = p.width_k(&today, 12.0 * s, 5) / s + 26.0;
    let mut bx = x + w - 32.0;
    let ahead = if week { days[6] > 0 } else { back > 0 };
    for (n, (ic, hit, usable, bw)) in [("chevron_right", B::Next, ahead, 32.0), ("", B::Today, ahead, tw), ("chevron_left", B::Prev, back < 41, 32.0)].into_iter().enumerate() {
        if n > 0 { bx -= bw + 6.0; }
        let hk = mo.to(id("hbwell", n), (over == Some(hit) && usable) as u8 as f32, 150.0, OUT_CUBIC);
        let a = if usable { 1.0 } else { 0.4 };
        crate::draw::capped(crate::draw::theme_corner(32.0, 2.0) * s, || edged(pm, bx, y, bw, 32.0, 10.0, s, tint(k.high, k.text, 0.08 * hk), k.line));
        if ic.is_empty() { centered(p, pm, &today, bx + bw / 2.0, y + 16.0, 12.0, alpha(k.text, a), 5, s); } else { glyph(p, pm, ic, bx + bw / 2.0, y + 16.0, 18.0, alpha(k.text, a), s); }
        if usable { out.push((bx, y, bw, 32.0, hit)); }
    }
    // three figures
    let hour = |h: usize| crate::clockfmt::hour(h as u32 % 24);
    let totals = days.map(|b| if b < 0 { 0 } else { total(d, &day(b).0) });
    let whole: u64 = totals.iter().sum();
    let hours: Vec<u64> = (0..24).map(|h| d["hours"][&key][h].as_u64().unwrap_or(0)).collect();
    let peak = hours.iter().enumerate().max_by_key(|t| (t.1, 23 - t.0)).filter(|t| *t.1 > 0).map(|t| t.0);
    let all = if week { whole } else { total(d, &key) };
    let figures = if week {
        // (this week so far: beside the same days of the one before, not beside a whole week)
        let before: u64 = days.iter().filter(|b| **b >= 0).map(|b| total(d, &day(b + 7).0)).sum();
        let cmp = if before == 0 { crate::i18n::tr("Nothing the week before to compare with").to_string() } else if all >= before { crate::i18n::trf("{} more than the week before", &[&fmt(all - before)]) } else { crate::i18n::trf("{} less than the week before", &[&fmt(before - all)]) };
        let most = (0..7).filter(|i| totals[*i] > 0).max_by_key(|i| (totals[*i], 7 - i));
        let avg = average(d, &days.iter().filter(|b| **b >= 0).map(|b| day(*b).0).collect::<Vec<_>>());
        [(fmt(all), "Screen time", cmp), (most.map_or("—".into(), |i| crate::i18n::tr(LONG[i]).to_string()), "Busiest day", most.map_or(String::new(), |i| fmt(totals[i]))), (fmt(avg), "Daily average", crate::i18n::tr("Over the days of this week").to_string())]
    } else {
        let before = total(d, &day(back + 1).0);
        let avg = average(d, &(back..back + 7).map(|b| day(b).0).collect::<Vec<_>>());
        let cmp = if before == 0 { crate::i18n::tr("Nothing the day before to compare with").to_string() } else if all >= before { crate::i18n::trf("{} more than the day before", &[&fmt(all - before)]) } else { crate::i18n::trf("{} less than the day before", &[&fmt(before - all)]) };
        [(fmt(all), "Screen time", cmp), (peak.map_or("—".into(), |h| format!("{} – {}", hour(h), hour(h + 1))), "Busiest hour", crate::i18n::tr("When you were at the screen most").to_string()), (fmt(avg), "Daily average", crate::i18n::tr("Over the last 7 days").to_string())]
    };
    let cw = (w - 2.0 * GAP) / 3.0;
    let cy = y + 42.0;
    for (i, (big, label, small)) in figures.into_iter().enumerate() {
        let cx = x + i as f32 * (cw + GAP);
        panel(pm, cx, cy, cw, 88.0, s, k);
        glow(pm, (cx, cy, cw, 88.0), s, k.accent);
        let e = 14.0 + into(cw, 88.0, 14.0);
        say(p, pm, label, cx + e, cy + 50.0, 12.0, 0, cw - 2.0 * e, k.quiet, s);
        say(p, pm, &big, cx + e, cy + 25.0, 23.0, 5, cw - 2.0 * e, k.text, s);
        say(p, pm, &small, cx + e, cy + 70.0, 10.5, 0, cw - 2.0 * e, k.sub, s);
    }
    // the day hour by hour, or the week's days by their hours
    let (hy, hh) = (cy + 98.0, 254.0);
    panel(pm, x, hy, w, hh, s, k);
    if week { heat(p, pm, d, &days, over, (x, hy, w, hh), s, mo, k, &mut out); } else { HEAT.set(None); one_day(p, pm, d, (back, all, peak), &hours, (x, hy, w, hh), s, k); }
    // by app, and the week a bar a day
    let ay = hy + hh + GAP;
    let ah = y + h - ay;
    let ww = (w * 0.43).round();
    week_bars(p, pm, (&days, &totals, whole, &span), (!week).then_some(back), over, (x + w - ww, ay, ww, ah), s, mo, k, &mut out);
    let w = w - ww - GAP;
    panel(pm, x, ay, w, ah, s, k);
    let mut sum: std::collections::BTreeMap<String, u64> = Default::default();
    for b in if week { &days[..] } else { std::slice::from_ref(&back) } {
        if *b < 0 { continue; }
        if let Some(o) = d["days"][&day(*b).0].as_object() { for (a, t) in o { *sum.entry(a.clone()).or_default() += t.as_u64().unwrap_or(0); } }
    }
    let mut apps: Vec<(String, u64)> = sum.into_iter().filter(|t| t.1 > 0).collect();
    apps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // (as the page had them before: a line an app, its share as a bar)
    let e = 18.0 + into(w, ah, 18.0);
    say(p, pm, &format!("{} {}", apps.len(), crate::i18n::tr(if apps.len() == 1 { "app" } else { "apps" })), x + e, ay + e, 12.0, 0, w * 0.5, k.sub, s);
    if apps.is_empty() { say(p, pm, if week { "Nothing tracked this week" } else { "Nothing tracked on this day" }, x + e, ay + e + 32.0, 13.0, 0, w - 2.0 * e, k.sub, s); return; }
    let name = |t: &str| names.iter().find(|(k, _)| k.eq_ignore_ascii_case(&crate::appmatch::home(t))).map(|(_, n)| n.clone()).unwrap_or_else(|| pretty_id(t));
    let room = ah - 2.0 * e - 14.0;
    let rows = (room / 30.0).floor().max(1.0) as usize;
    let row = (room / rows.min(apps.len()).max(3) as f32).min(34.0);
    let tw = apps.iter().take(rows).map(|r| p.width_k(&fmt(r.1), 12.5 * s, 5) / s).fold(48.0f32, f32::max).min(120.0) + 2.0;
    let (lx, lr) = (x + e + (w * 0.29), x + w - e - tw - 56.0);
    for (i, (app, secs)) in apps.iter().take(rows).enumerate() {
        let mid = ay + e + 16.0 + (i as f32 + 0.5) * row;
        let share = *secs as f32 / all.max(1) as f32;
        say(p, pm, &crate::i18n::theirs(&crate::secure::cap(name(app), 28)), x + e, mid, 13.0, 5, w * 0.29 - 12.0, k.text, s);
        let grown = mo.to(id("hbapp", i), share, 420.0, OUT_CUBIC);
        Painter::pill(pm, lx * s, (mid - 3.0) * s, (lr - lx) * s, 6.0 * s, 3.0 * s, alpha(k.sub, 0.18));
        Painter::pill(pm, lx * s, (mid - 3.0) * s, ((lr - lx) * grown).max(6.0) * s, 6.0 * s, 3.0 * s, k.accent);
        say_end(p, pm, &pct(share), x + w - e - tw - 10.0, mid, 12.0, 0, 44.0, k.sub, s);
        say_end(p, pm, &fmt(*secs), x + w - e, mid, 12.5, 5, tw, k.text, s);
    }
}
const LONG: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// a day's hours as a line, and how the rest of today usually goes
#[allow(clippy::too_many_arguments)]
fn one_day(p: &mut Painter, pm: &mut PixmapMut, d: &serde_json::Value, (back, all, peak): (i64, u64, Option<usize>), hours: &[u64], (x, hy, w, hh): Box4, s: f32, k: &Ink) {
    use crate::wellpage::fmt;
    let hour = |h: usize| crate::clockfmt::hour(h as u32 % 24);
    let e = more_in(w, hh, 14.0);
    title(p, pm, "monitoring", "Hour by hour", x + 14.0 + e, hy + 21.0, w * 0.4, s, k);
    let used = hours.iter().filter(|t| **t > 0).count().max(1) as u64;
    let mean = crate::i18n::trf("average {}", &[&fmt(hours.iter().sum::<u64>() / used)]);
    let mut ex = x + w - 14.0 - e;
    if all > 0 {
        let mw = chip_w(p, &mean, s);
        chip(p, pm, &mean, ex - mw, hy + 21.0, false, s, k);
        ex -= mw + 6.0;
        if let Some(h) = peak { let t = crate::i18n::trf("peak {}", &[&format!("{} · {}", hour(h), fmt(hours[h]))]); let pw = chip_w(p, &t, s); chip(p, pm, &t, ex - pw, hy + 21.0, true, s, k); }
    }
    let now = if back == 0 { crate::stats::clock_parts().0.0 as usize } else { 23 };
    let guess = if back == 0 && now < 23 { usual(d, back) } else { None };
    let (gx, gw, gy, gh) = (x + 50.0, w - 50.0 - 26.0, hy + 52.0, hh - 52.0 - if guess.is_some() { 74.0 } else { 38.0 });
    for (n, t) in [(60, 0.0f32), (30, 0.5), (0, 1.0)] {
        let yy = gy + gh * t;
        Painter::pill_plain(pm, gx * s, (yy - 0.5) * s, gw * s, s, 0.0, alpha(k.text, if n == 0 { 0.16 } else { 0.08 }));
        say_end(p, pm, &n.to_string(), gx - 10.0, yy, 9.5, 0, 26.0, k.sub, s);
    }
    for h in [0usize, 6, 12, 18, 23] { centered(p, pm, &if crate::clockfmt::h12() { hour(h) } else { format!("{h:02}") }, gx + gw * h as f32 / 23.0, gy + gh + 14.0, 10.0, k.sub, 0, s); }
    let at = move |h: usize, secs: f32| (gx + gw * h as f32 / 23.0, gy + gh * (1.0 - (secs / 3600.0).clamp(0.0, 1.0)));
    let line: Vec<(f32, f32)> = (0..=now.min(23)).map(|h| at(h, hours[h] as f32)).collect();
    let ahead: Vec<(f32, f32)> = guess.map(|g| (now + 1..24).map(|h| at(h, g[h])).collect()).unwrap_or_default();
    let top = peak.map(|h| (at(h, hours[h] as f32), format!("{} · {}", hour(h), fmt(hours[h]))));
    art::day_line(id("hubday", back.unsigned_abs() as usize), (gx - 8.0, hy + 36.0, gw + 16.0, gy + gh - hy - 34.0), line, ahead.clone(), gy + gh, top, k.accent, k.text, k.well);
    if let Some(g) = guess {
        let by = hy + hh - 44.0;
        dashed(pm, (x + 13.0, by, w - 26.0, 32.0), s, alpha(k.text, 0.28));
        let t = crate::i18n::tr("Forecast").to_string();
        let cw = chip(p, pm, &t, x + 22.0, by + 16.0, true, s, k);
        let rest: f32 = g[now + 1..].iter().sum();
        let t = crate::i18n::trf("about {} more today, going by your last days at these hours", &[&fmt(rest as u64)]);
        say(p, pm, &t, x + 22.0 + cw + 10.0, by + 16.0, 11.5, 0, w - 60.0 - cw, k.quiet, s);
    }
}

/// a week's days by their hours: a square an hour, the fuller the more of it you were at the screen
#[allow(clippy::too_many_arguments)]
fn heat(p: &mut Painter, pm: &mut PixmapMut, d: &serde_json::Value, days: &[i64; 7], over: Option<crate::wellpage::Hit>, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, out: &mut Vec<(f32, f32, f32, f32, crate::wellpage::Hit)>) {
    use crate::wellpage::{day, fmt, Hit as B};
    if HEAT.replace(Some(days[0])) != Some(days[0]) { for c in 0..24 { mo.forget(id("hbheat", c)); } }
    let hour = |h: usize| crate::clockfmt::hour(h as u32 % 24);
    let e = crate::draw::pad_in(14.0, w, h, 16.0).min(26.0);
    title(p, pm, "monitoring", "When you were at the screen", x + e, y + 21.0, w * 0.5, s, k);
    let secs: Vec<[u64; 24]> = days.iter().map(|b| { let l = if *b < 0 { serde_json::Value::Null } else { d["hours"][&day(*b).0].clone() }; std::array::from_fn(|h| l[h].as_u64().unwrap_or(0)) }).collect();
    // (the one under the pointer; without one, the fullest)
    let at = match over { Some(B::Hour(b, h)) => days.iter().position(|t| *t == b).map(|i| (i, h)), _ => None };
    let most = (0..7 * 24).map(|n| (n / 24, n % 24)).filter(|(i, h)| secs[*i][*h] > 0).max_by_key(|(i, h)| (secs[*i][*h], 7 - i, 24 - h));
    if let Some((i, c)) = at.or(most) {
        let t = format!("{} {} · {}", crate::i18n::tr(SHORT[i]), hour(c), fmt(secs[i][c]));
        let t = if at.is_some() { t } else { crate::i18n::trf("peak {}", &[&t]) };
        let cw = chip_w(p, &t, s);
        chip(p, pm, &t, x + w - e - cw, y + 21.0, true, s, k);
    }
    let gx = x + e + 38.0;
    let (cw, rh) = ((x + w - e - gx + 3.0) / 24.0, (h - 42.0 - 46.0) / 7.0);
    let r = crate::draw::corner_now(5.0 * s, (cw - 3.0) * s, (rh - 4.0) * s);
    for c in 0..24 {
        let come = mo.arrive(id("hbheat", c), 0.0, 1.0, c as f32 * 14.0, 320.0, OUT_CUBIC);
        for i in 0..7 {
            let (bx, by) = (gx + c as f32 * cw, y + 42.0 + i as f32 * rh);
            let v = (secs[i][c] as f32 / 3600.0).clamp(0.0, 1.0);
            let to_come = days[i] < 0;
            // (a square with nothing in it stays: it's the grid)
            Painter::pill_plain(pm, bx * s, by * s, (cw - 3.0) * s, (rh - 4.0) * s, r, alpha(k.control, if to_come { 0.35 } else { 1.0 }));
            if v > 0.0 { Painter::pill_plain(pm, bx * s, by * s, (cw - 3.0) * s, (rh - 4.0) * s, r, alpha(k.accent, (0.18 + 0.82 * v) * come)); }
            if to_come { continue; }
            if at == Some((i, c)) { if let Some(path) = rrect((bx - 1.0) * s, (by - 1.0) * s, (cw - 1.0) * s, (rh - 2.0) * s, r + s) { let mut paint = Paint { anti_alias: true, ..Default::default() }; paint.set_color(k.text); pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 1.4 * s, ..Default::default() }, Transform::identity(), None); } }
            out.push((bx - 1.5, by - 2.0, cw, rh, B::Hour(days[i], c)));
        }
    }
    for i in 0..7 { say(p, pm, SHORT[i], x + e, y + 42.0 + i as f32 * rh + (rh - 4.0) / 2.0, 10.5, if days[i] == 0 { 5 } else { 0 }, 36.0, if days[i] == 0 { k.text } else { k.sub }, s); }
    let foot = y + 42.0 + 7.0 * rh + 7.0;
    for c in [0usize, 6, 12, 18, 23] { centered(p, pm, &if crate::clockfmt::h12() { hour(c) } else { format!("{c:02}") }, gx + c as f32 * cw + (cw - 3.0) / 2.0, foot, 10.0, k.sub, 0, s); }
    // the scale: how much of the hour
    let mid = foot + 20.0;
    let mut ex = x + w - e;
    ex -= say_end(p, pm, "60 min", ex, mid, 10.0, 0, 60.0, k.sub, s) + 7.0;
    for n in (0..5).rev() {
        ex -= 14.0;
        let r = crate::draw::corner_now(4.0 * s, 14.0 * s, 14.0 * s);
        Painter::pill_plain(pm, ex * s, (mid - 7.0) * s, 14.0 * s, 14.0 * s, r, k.control);
        if n > 0 { Painter::pill_plain(pm, ex * s, (mid - 7.0) * s, 14.0 * s, 14.0 * s, r, alpha(k.accent, 0.18 + 0.82 * n as f32 / 4.0)); }
        ex -= 4.0;
    }
    say_end(p, pm, "0 min", ex - 3.0, mid, 10.0, 0, 50.0, k.sub, s);
}

/// the week, a bar a day with its hours over it (a press opens the day), and lines to measure them by
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn week_bars(p: &mut Painter, pm: &mut PixmapMut, (days, totals, whole, span): (&[i64; 7], &[u64; 7], u64, &str), picked: Option<i64>, over: Option<crate::wellpage::Hit>, (x, y, w, h): Box4, s: f32, mo: &mut crate::draw::Motion, k: &Ink, out: &mut Vec<(f32, f32, f32, f32, crate::wellpage::Hit)>) {
    use crate::wellpage::{fmt, Hit as B};
    panel(pm, x, y, w, h, s, k);
    let e = crate::draw::pad_in(14.0, w, h, 16.0).min(26.0);
    let t = crate::i18n::trf("Total {}", &[&fmt(whole)]);
    let cw = chip_w(p, &t, s);
    chip(p, pm, &t, x + w - e - cw, y + 21.0, false, s, k);
    title(p, pm, "calendar_month", span, x + e, y + 21.0, w - 2.0 * e - cw - 8.0, s, k);
    let (step, top) = crate::wellpage::lines(totals.iter().copied().max().unwrap_or(0));
    let (gx, gr, gy, base) = (x + e + 28.0, x + w - e, y + 58.0, y + h - 32.0);
    for n in 0..=top / step {
        let yy = base - (base - gy) * (n * step) as f32 / top as f32;
        Painter::pill_plain(pm, gx * s, (yy - 0.5) * s, (gr - gx) * s, s, 0.0, alpha(k.text, if n == 0 { 0.16 } else { 0.08 }));
        say_end(p, pm, &if n == 0 { "0".to_string() } else { crate::faces::fmt_short(n * step) }, gx - 6.0, yy, 9.5, 0, e + 20.0, k.sub, s);
    }
    let col = (gr - gx) / 7.0;
    for i in 0..7 {
        let cx = gx + (i as f32 + 0.5) * col;
        let hot = picked.is_none_or(|b| b == days[i]);
        let lit = mo.to(id("hbwkon", i), hot as u8 as f32, 220.0, OUT_CUBIC);
        let hk = mo.to(id("hbwkh", i), (over == Some(B::Day(days[i]))) as u8 as f32, 150.0, OUT_CUBIC);
        let grown = mo.to(id("hbwk", i), totals[i] as f32 / top as f32, 450.0, OUT_CUBIC);
        let bh = (base - gy) * grown.min(1.0);
        let bw = (col - 12.0).min(26.0);
        if totals[i] > 0 {
            Painter::pill(pm, (cx - bw / 2.0) * s, (base - bh.max(3.0)) * s, bw * s, bh.max(3.0) * s, 5.0 * s, alpha(k.accent, 0.38 + 0.62 * lit.max(0.4 * hk)));
            centered(p, pm, &crate::faces::fmt_short(totals[i]), cx, base - bh.max(3.0) - 9.0, 8.5, lerp(k.sub, k.text, lit.max(hk)), 5, s);
        }
        let now = days[i] == picked.unwrap_or(0);
        centered(p, pm, crate::i18n::tr(SHORT[i]), cx, base + 15.0, 10.5, if now { k.text } else if days[i] < 0 { alpha(k.sub, 0.5) } else { lerp(k.sub, k.text, hk) }, if now { 5 } else { 0 }, s);
        if days[i] >= 0 { out.push((gx + i as f32 * col, y + 40.0, col, h - 44.0, B::Day(days[i]))); }
    }
}
/// a soft light in a card's far corner
fn glow(pm: &mut PixmapMut, (x, y, w, h): Box4, s: f32, c: Color) {
    let Some(path) = rrect((x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, round(w, h, s)) else { return };
    let at = Point::from_xy((x + w - 8.0) * s, (y + h) * s);
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let Some(sh) = tiny_skia::RadialGradient::new(at, 0.0, at, 74.0 * s, vec![GradientStop::new(0.0, alpha(c, 0.24)), GradientStop::new(1.0, alpha(c, 0.0))], SpreadMode::Pad, Transform::identity()) else { return };
    paint.shader = sh;
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}
