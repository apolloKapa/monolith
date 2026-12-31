//! More ways the Settings window can be laid out (Appearance → Settings window), beside the list
//! (prefs.rs) and Islands (prefisl.rs): Index cards, Cross and Terminal (prefterm.rs). The same parts, pages and rows in each; only where they sit
//! and what's behind them differs. A look says where the page goes (`geo`), draws what stays the
//! same (`back`, kept) and what moves over it (`top`).

use tiny_skia::{Color, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::{lerp, mid as id, Painter, OUT_CUBIC};
use crate::palette::Colors;
use crate::prefs::{alpha, boxed, place, Cat, Hit, Prefs};

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Cross, Cards, Term }

pub fn named(l: &str) -> Option<Look> {
    match l { "cross" => Some(Look::Cross), "cards" => Some(Look::Cards), "terminal" => Some(Look::Term), _ => None }
}
/// this window's look, when it's one of these
pub fn of(st: &Prefs) -> Option<Look> { if st.guest.is_some() { None } else { named(crate::prefrail::look(&st.v)) } }
/// the ones with a picture of their own behind them: nothing of the window is glass
pub fn solid(st: &Prefs) -> bool { of(st) == Some(Look::Cross) && !glassy() || crate::prefisl::scenic(st) && !crate::prefisl::on(st) }

/// Liquid glass: Cross is a pane of it, as every other menu is, not your wallpaper. (It had its own
/// picture of the wallpaper there, so nothing really behind it showed)
fn glassy() -> bool { crate::draw::look().liquid }

thread_local! { static NOW: std::cell::Cell<Option<Look>> = const { std::cell::Cell::new(None) }; static UNDER: std::cell::RefCell<Option<Colors>> = const { std::cell::RefCell::new(None) }; }
/// the look being drawn
pub fn now() -> Option<Look> { NOW.with(|n| n.get()) }

/// how the painter is for a look while its window is drawn: Terminal's one font and square boxes,
/// the front card's own colours. Put back when this goes
pub struct As { was: Option<Look>, boxy: Option<crate::draw::Boxy>, colors: Option<Colors> }
/// (`faint`: the front card's hardly there over the forest: its words in the theme's own colours,
/// dark ones on dark trees couldn't be read)
pub fn begin(p: &mut Painter, l: Option<Look>, faint: bool) -> As {
    let mut a = As { was: NOW.with(|n| n.replace(l)), boxy: None, colors: None };
    match l {
        Some(Look::Term) => { a.boxy = Some(crate::draw::boxy()); p.one_font(true); }
        Some(Look::Cards) if !faint => {
            let c = raised(&p.colors);
            let old = std::mem::replace(&mut p.colors, c);
            UNDER.with(|u| *u.borrow_mut() = Some(old.clone()));
            a.colors = Some(old);
        }
        _ => {}
    }
    a
}
pub fn end(p: &mut Painter, a: As) {
    if a.boxy.is_some() { p.one_font(false); }
    if let Some(c) = a.colors { p.colors = c; }
    UNDER.with(|u| *u.borrow_mut() = None);
    NOW.with(|n| n.set(a.was));
}
/// Index cards: what's round the front card, in the theme's own colours
pub fn under<T>(p: &mut Painter, f: impl FnOnce(&mut Painter) -> T) -> T {
    let Some(c) = UNDER.with(|u| u.borrow_mut().take()) else { return f(p) };
    let card = std::mem::replace(&mut p.colors, c);
    let t = f(p);
    let c = std::mem::replace(&mut p.colors, card);
    UNDER.with(|u| *u.borrow_mut() = Some(c));
    t
}

fn bright(c: Color) -> f32 { 0.3 * c.red() + 0.59 * c.green() + 0.11 * c.blue() }
fn light(c: &Colors) -> bool { bright(c.m("surface", (19, 19, 19), 1.0)) > 0.5 }

/// the front card's colours: the theme's own, light in a light theme and dark in a dark one. In a
/// dark one it stands out by being a tone lighter than the tabs behind it
/// (it was the theme turned round: a white page with dark mode on)
pub fn raised(c: &Colors) -> Colors {
    let mut n = c.clone();
    n.see = 1.0;
    if light(c) { return n; }
    let (base, ink) = (c.m("surface", (19, 19, 19), 1.0), c.text);
    let step = |k: f32| -> (u8, u8, u8) { let m = lerp(base, ink, k); let b = |v: f32| (v * 255.0).round() as u8; (b(m.red()), b(m.green()), b(m.blue())) };
    for (names, k) in [(&["surface", "background", "surface_dim"][..], CARD_UP), (&["surface_container_lowest"], CARD_UP - 0.03), (&["surface_container_low"], CARD_UP + 0.025), (&["surface_container"], CARD_UP + 0.045),
        (&["surface_container_high"], CARD_UP + 0.07), (&["surface_container_highest", "surface_variant", "surface_bright"], CARD_UP + 0.11), (&["outline_variant"], CARD_UP + 0.16)] {
        for r in names { n.roles.insert(r.to_string(), step(k)); }
    }
    let pp = step(CARD_UP);
    n.panel = crate::draw::c(pp.0, pp.1, pp.2, 255); n.frame = pp; n.card = step(CARD_UP + 0.035);
    n
}
/// how far the front card is from the theme's surface to its ink (dark themes)
const CARD_UP: f32 = 0.085;
/// the line round it in a light theme
const EDGE_INK: f32 = 0.16;
/// the tabs behind it, the farthest row first
fn shades(c: &Colors) -> [Color; 3] {
    if light(c) { return [c.m("surface_container_low", (28, 28, 28), 1.0), c.m("surface_container_high", (38, 38, 38), 1.0), c.m("surface_container_highest", (51, 51, 51), 1.0)]; }
    let base = c.m("surface", (19, 19, 19), 1.0);
    [0.0, 0.02, 0.04].map(|k| lerp(base, c.text, k))
}

// ── the choice between them ──

use crate::prefs::Lit;
/// every way the window can be laid out
pub const LOOKS: &[(Lit, &str)] = &[(Lit::S("islands"), "Islands"), (Lit::S("cards"), "Index cards"), (Lit::S("list"), "List at the side"),
    (Lit::S("terminal"), "Terminal"), (Lit::S("cross"), "Cross")];

/// the control center's layouts (hublook.rs)
pub const HUBS: &[(Lit, &str)] = &[(Lit::S("classic"), "Classic"), (Lit::S("top"), "List on top"), (Lit::S("side"), "List at the side")];

/// one of them drawn small on a card, its name under it
#[allow(clippy::too_many_arguments)]
pub fn mini(p: &mut Painter, pm: &mut PixmapMut, src: &str, k: usize, x: f32, y: f32, w: f32, h: f32, s: f32, picked: f32, hov: f32) {
    let hub = src == "hubwin";
    let Some((Lit::S(name), says)) = (if hub { HUBS } else { LOOKS }).get(k) else { return };
    let c = &p.colors.clone();
    let (text, sub, accent) = (c.text, crate::prefrail::dim(c), c.accent);
    let (well, high, highest) = (c.m("surface_container", (20, 20, 20), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0));
    let ground = lerp(c.m("surface", (19, 19, 19), 1.0), if light(c) { text } else { Color::BLACK }, if light(c) { 0.08 } else { 0.35 });
    // (`picked` and `hov`: how much of each, 0 to 1; the ring round the one picked is pick.rs')
    boxed(pm, x, y, w, h, 14.0, lerp(lerp(well, high, hov), c.m("primary_container", (60, 60, 80), 1.0), picked), 1.0, c.hair, s);
    let on = lerp(text, c.m("on_primary_container", (230, 230, 230), 1.0), picked);
    let picked = picked > 0.5;
    let t = p.fit(says, 12.0 * s, if picked { 5 } else { 0 }, (w - 16.0) * s);
    let tw = p.width_k(&t, 12.0 * s, if picked { 5 } else { 0 }) / s;
    p.text_k(pm, &t, (x + (w - tw) / 2.0) * s, (y + h - 15.0) * s, 12.0 * s, on, if picked { 5 } else { 0 });
    // the window, 100 by 62 or so
    let (bx, by, bw, bh) = (x + 9.0, y + 9.0, w - 18.0, h - 38.0);
    let r = 7.0;
    let line = lerp(highest, sub, 0.45);
    let mut b = |fx: f32, fy: f32, fw: f32, fh: f32, r: f32, c: Color| if fw > 0.0 && fh > 0.0 { let r = if crate::draw::look().square { 0.0 } else { r }; crate::draw::exact(|| Painter::pill_plain(pm, (bx + fx) * s, (by + fy) * s, fw * s, fh * s, r * s, c)) };
    b(0.0, 0.0, bw, bh, r, if *name == "terminal" { ground } else { lerp(ground, highest, 0.12) });
    if hub {
        // (the control center's: its list and its cards, tiles on it switched on)
        let (u, v) = (bw - 10.0, bh - 10.0);
        let mut tiles = |x: f32, y: f32, w: f32, n: usize| for i in 0..n { let t = (w - 4.0) / 3.0; b(x + (i % 3) as f32 * (t + 2.0), y + (i / 3) as f32 * 10.0, t, 8.0, 2.5, if i == 0 || i == 4 { accent } else { highest }); };
        match *name {
            "side" => {
                let (l, x) = (u * 0.24, 5.0 + u * 0.24 + 6.0);
                let w = u - l - 6.0;
                let half = w * 0.58;
                tiles(x, 5.0, half, 9);
                b(5.0, 5.0, 7.0, 7.0, 3.5, line); b(14.0, 7.0, l - 12.0, 3.0, 1.5, line);
                for q in 0..5 { let y = 16.0 + q as f32 * 9.0; if y + 7.0 < bh - 4.0 { b(5.0, y, l, 7.0, 2.5, if q == 0 { accent } else { high }); } }
                b(x, 36.0, half, v - 31.0, 3.0, high); b(x + 5.0, 41.0, half * 0.6, 2.5, 1.2, accent);
                let (rx, rw) = (x + half + 3.0, w - half - 3.0);
                b(rx, 5.0, rw, v - 14.0, 3.0, high); b(rx + (rw - 18.0) / 2.0, 9.0, 18.0, 18.0, 2.5, line);
                b(rx, v - 6.0, rw, 11.0, 3.0, high);
            }
            "top" => {
                let c = u * 0.72;
                let half = (u - 4.0) / 2.0;
                tiles(5.0, 20.0, half, 6);
                b(5.0 + (u - c) / 2.0, 5.0, c, 11.0, 3.5, high);
                for q in 0..6 { let w = c / 6.0; b(5.0 + (u - c) / 2.0 + q as f32 * w + 2.0, 7.0, w - 4.0, 7.0, 2.5, if q == 0 { accent } else { line }); }
                b(5.0, 41.0, half, v - 36.0, 3.0, high); b(9.0, 46.0, half * 0.5, 2.5, 1.2, accent);
                b(9.0 + half, 20.0, half, 22.0, 3.0, high); b(13.0 + half, 24.0, 14.0, 14.0, 2.5, line);
                b(9.0 + half, 45.0, half, v - 40.0, 3.0, high);
            }
            _ => {
                let half = u * 0.58;
                tiles(5.0, 17.0, half, 9);
                b(5.0, 5.0, 8.0, 8.0, 2.5, line); b(16.0, 7.5, 26.0, 3.0, 1.5, line);
                b(5.0 + u * 0.6, 5.0, u * 0.4, 8.0, 4.0, high); b(6.0 + u * 0.6, 6.0, u * 0.1, 6.0, 3.0, accent);
                b(5.0, 48.0, half, v - 43.0, 3.0, high); b(9.0, 52.0, half * 0.5, 2.5, 1.2, accent);
                b(9.0 + half, 17.0, u - half - 4.0, v - 12.0, 3.0, high); b(14.0 + half, 22.0, 18.0, 18.0, 3.0, line);
            }
        }
        return;
    }
    match *name {
        "islands" => {
            for (i, t) in [0.62f32, 0.42, 0.7, 0.5, 0.66, 0.4].into_iter().enumerate() { let tw = bw / 6.0; for q in 0..3 { let k = q as f32; b(i as f32 * tw + tw * (0.5 - 0.16 * (k + 1.0)), bh * (1.0 - t) + k * bh * t / 3.0, tw * 0.32 * (k + 1.0), (bh * t / 3.0 + 1.0).min(bh - (bh * (1.0 - t) + k * bh * t / 3.0) - 1.0), 0.0, lerp(ground, highest, 0.75)); } }
            b(5.0, 5.0, bw - 10.0, 14.0, 4.0, high); b(9.0, 9.5, 16.0, 5.0, 2.5, accent); b(29.0, 10.5, 12.0, 3.0, 1.5, line); b(45.0, 10.5, 12.0, 3.0, 1.5, line);
            let half = (bw - 14.0) / 2.0;
            b(5.0, 23.0, half, bh - 32.0, 4.0, high); b(9.0 + half, 23.0, half, bh - 40.0, 4.0, high);
            for q in 0..3 { let y = 29.0 + q as f32 * 8.0; b(10.0, y, half * 0.5, 3.0, 1.5, line); b(half - 5.0, y - 0.5, 7.0, 4.0, 2.0, accent); }
            for q in 0..2 { b(14.0 + half, 29.0 + q as f32 * 8.0, half * 0.6, 3.0, 1.5, line); }
        }
        "cross" => {
            b(6.0, 4.0, 12.0, 3.0, 1.5, text); b(14.0, 11.0, 17.0, 17.0, 5.0, accent); b(3.0, 16.5, 6.0, 6.0, 2.0, line);
            for q in 0..6 { b(40.0 + q as f32 * 15.0, 16.5, 6.0, 6.0, 2.0, if 46.0 + q as f32 * 15.0 < bw - 4.0 { line } else { Color::TRANSPARENT }); }
            b(8.0, 33.0, bw * 0.3, 8.0, 3.0, highest); for q in 0..3 { b(12.0, 35.5 + q as f32 * 11.0, bw * 0.2, 3.0, 1.5, if q == 0 { text } else { line }); }
            let x = 13.0 + bw * 0.3;
            b(x, 32.0, bw - x - 6.0, bh - 37.0, 4.0, high);
            for q in 0..3 { let y = 38.0 + q as f32 * 8.0; b(x + 5.0, y, 24.0, 3.0, 1.5, line); b(bw - 18.0, y - 0.5, 7.0, 4.0, 2.0, accent); }
        }
        "cards" => {
            let (paper, ink) = (raised(c).m("surface", (38, 38, 40), 1.0), text);
            let behind = shades(c);
            for z in 0..3 { let i = (2 - z) as f32 * 3.0; let (y, w) = (5.0 + z as f32 * 7.0, (bw - 12.0 - 2.0 * i) / 5.0); for q in 0..5 { b(6.0 + i + q as f32 * w, y, w - 1.5, 20.0, 3.0, if z == 2 && q == 0 { paper } else { lerp(behind[z], text, 0.03) }); } }
            b(6.0, 26.0, bw - 12.0, bh - 30.0, 3.0, paper);
            b(12.0, 31.0, 26.0, 4.0, 2.0, ink); b(12.0, 40.0, 22.0, 6.0, 2.0, ink); b(12.0, 50.0, 16.0, 3.0, 1.5, lerp(paper, ink, 0.4));
            for q in 0..3 { let y = 40.0 + q as f32 * 8.0; b(44.0, y, 34.0, 3.0, 1.5, lerp(paper, ink, 0.4)); b(bw - 20.0, y - 0.5, 8.0, 4.0, 2.0, ink); }
        }
        "terminal" => {
            let mut f = |x: f32, y: f32, w: f32, h: f32| { b(x, y, w, 1.0, 0.0, line); b(x, y + h, w + 1.0, 1.0, 0.0, line); b(x, y, 1.0, h, 0.0, line); b(x + w, y, 1.0, h, 0.0, line); };
            f(5.0, 12.0, bw * 0.26, bh - 22.0); f(10.0 + bw * 0.26, 12.0, bw * 0.74 - 16.0, bh - 38.0); f(10.0 + bw * 0.26, bh - 22.0, bw * 0.74 - 16.0, 12.0);
            b(5.0, 5.0, 20.0, 3.0, 0.0, text); b(28.0, 4.0, 3.0, 5.0, 0.0, accent);
            for q in 0..5 { b(9.0, 16.0 + q as f32 * 7.0, bw * 0.26 - 8.0, 4.0, 0.0, if q == 1 { accent } else { alpha(line, 0.7) }); }
            for q in 0..3 { let y = 17.0 + q as f32 * 7.0; b(15.0 + bw * 0.26, y, 24.0, 3.0, 0.0, line); b(48.0 + bw * 0.26, y - 0.5, [18.0, 26.0, 10.0][q], 4.0, 0.0, accent); }
            for q in 0..5 { b(5.0 + q as f32 * 16.0, bh - 6.0, 6.0, 3.0, 0.0, accent); }
        }
        _ => {
            b(4.0, 12.0, bw * 0.28, bh - 16.0, 4.0, high); b(5.0, 4.0, 18.0, 4.0, 2.0, text);
            for q in 0..5 { b(8.0, 17.0 + q as f32 * 8.0, bw * 0.28 - 9.0, 4.0, 2.0, if q == 1 { accent } else { line }); }
            for q in 0..4 { let y = 12.0 + q as f32 * 12.0; b(9.0 + bw * 0.28, y, bw * 0.72 - 14.0, 9.0, 3.0, high); b(14.0 + bw * 0.28, y + 3.0, 30.0, 3.0, 1.5, line); b(bw - 16.0, y + 2.5, 7.0, 4.0, 2.0, accent); }
        }
    }
}

// ── where things are ──

/// where the page is: its column, where it scrolls, and how far down it starts
#[derive(Clone, Copy, Debug)]
pub struct Geo { pub x: f32, pub w: f32, pub top: f32, pub bottom: f32, pub lead: f32 }

/// Cross: the open part's tile, the pages under it, the page's card (left, top), the line of words
/// at its foot
const TILE: (f32, f32, f32) = (98.0, 92.0, 88.0);
const PAGES: (f32, f32, f32) = (84.0, 252.0, 288.0);
const CARD: (f32, f32) = (388.0, 212.0);
/// from one part's icon to the next, and how far the one before the open one is from its middle
const STEP: (f32, f32) = (104.0, 100.0);
const SAYS: f32 = 50.0;
/// Index cards: the first row of tabs, how far from one row to the next, their height, how much
/// narrower one behind is, the front card's top
const TABS: (f32, f32, f32, f32) = (66.0, 48.0, 52.0, 14.0);
const SHEET: f32 = TABS.0 + 2.0 * TABS.1 + 44.0;
const EDGE: f32 = 28.0;

fn pages(st: &Prefs) -> usize { place(st.tab).map_or(1, |(c, _)| c.tabs.len()) }

pub fn geo(l: Look, st: &Prefs, wl: f32, hl: f32) -> Geo {
    match l {
        Look::Cross => { let (x, w, b) = cross_card(st, wl, hl); Geo { x: x + 22.0, w: w - 44.0, top: card_top(st) + 6.0, bottom: b - SAYS, lead: 6.0 } }
        Look::Cards => { let x = if pages(st) > 1 { 300.0 } else { EDGE + 34.0 }; Geo { x, w: wl - EDGE - 34.0 - x, top: SHEET + 72.0, bottom: hl - 20.0 - 10.0, lead: 4.0 } }
        Look::Term => crate::prefterm::geo(st, wl, hl),
    }
}
/// the narrowest its page still reads in: how wide the window is then
pub fn least(l: Look) -> f32 {
    540.0 + match l { Look::Cross => CARD.0 + 28.0 + 44.0, Look::Cards => 300.0 + EDGE + 34.0, Look::Term => 1220.0 - crate::prefterm::geo_w(1160.0) }
}
/// (a part of one page has its card under the part's name: lower)
fn card_top(st: &Prefs) -> f32 { if pages(st) > 1 { CARD.1 } else { CARD.1 + 28.0 } }
/// Cross: the page's card: its left, width and foot. (A part of one page has no column of pages)
fn cross_card(st: &Prefs, wl: f32, hl: f32) -> (f32, f32, f32) {
    if pages(st) > 1 { (CARD.0, wl - CARD.0 - 28.0, hl - 24.0) } else { (PAGES.0, wl - PAGES.0 - 28.0, hl - 78.0) }
}

/// Cross: its foot now: a short page's card is only as tall as the page (`cross_h`: what the page
/// took when it was last drawn)
fn cross_foot(st: &mut Prefs, wl: f32, hl: f32) -> f32 {
    let (_, _, b) = cross_card(st, wl, hl);
    if st.cross_h <= 0.0 { return b; }
    let to = (card_top(st) + 6.0 + st.cross_h.max(60.0) + 14.0 + SAYS).min(b);
    st.motion.to(id("crfoot", 0), to, 260.0, OUT_CUBIC)
}
/// … and the card itself, under the page
pub fn cross_under(p: &Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs) {
    let (x, w, _) = cross_card(st, wl, hl);
    let b = cross_foot(st, wl, hl);
    let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent);
    let top = card_top(st);
    let fill = p.colors.m("surface_container", (20, 20, 20), 1.0);
    if crate::prefisl::behind() {
        crate::prefisl::pane(pm, x, top, w, b - top, 20.0, fill, s);
        if ow > 0.0 { boxed(pm, x, top, w, b - top, 20.0, Color::TRANSPARENT, ow, oc, s); }
    } else { boxed(pm, x, top, w, b - top, 20.0, alpha(fill, 0.94), ow, oc, s); }
    if !st.says.is_empty() || st.max_scroll > 1.0 { Painter::pill_plain(pm, (x + 22.0) * s, (b - SAYS + 3.0) * s, (w - 44.0) * s, s.max(1.0), 0.0, p.colors.hair); }
}

/// the search box
pub fn find_at(l: Look, wl: f32) -> (f32, f32, f32, f32) {
    match l {
        Look::Cross => (wl - 28.0 - 262.0, 28.0, 262.0, 38.0),
        Look::Cards => (wl - EDGE - 280.0, 16.0, 280.0, 38.0),
        Look::Term => crate::prefterm::find_at(),
    }
}
/// the found settings' card: its left and right (the wheel over it is its own)
pub fn found_span(l: Look, wl: f32) -> (f32, f32) { let r = found_right(l, wl); (r - crate::prefrail::FOUND_W, r) }
fn found_right(l: Look, wl: f32) -> f32 { let f = find_at(l, wl); (f.0 + f.2).max(f.0 + crate::prefrail::FOUND_W) .min(wl - 12.0) }

/// what's behind changes with these: part of what the kept background is known by
pub fn stamp(l: Look, st: &Prefs, w: u32, h: u32) -> String {
    let wall = if l == Look::Cross && !crate::prefisl::behind() && !glassy() { { let path = crate::wall::still_of(st.v["wallpaper"]["path"].as_str().unwrap_or("")); format!("{path} {}", ours(&path, w, h).is_some()) } } else { String::new() };
    format!(" {l:?} {wall}")
}

// ── what stays the same ──

/// the wallpaper as big as the window, kept while Settings is open: the page's own small pictures
/// don't push it out, and one of them coming in doesn't have it all drawn again
fn ours(path: &str, w: u32, h: u32) -> Option<std::sync::Arc<tiny_skia::Pixmap>> {
    type Kept = Option<((String, u32, u32), std::sync::Arc<tiny_skia::Pixmap>)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(None);
    fn rest() { *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None; }
    if path.is_empty() { return None; }
    crate::pages::rests(rest);
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, pic)) = &*k { if at.0 == path && (at.1, at.2) == (w, h) { return Some(pic.clone()); } }
    // (another size on its way, or the window being dragged bigger: the one there is, over the new
    // size. It went to a plain grey and back at every step)
    let over = |k: &Kept| {
        let (_, pic) = k.as_ref().filter(|k| k.0.0 == path)?;
        let mut to = tiny_skia::Pixmap::new(w, h)?;
        let (pw, ph) = (pic.width() as f32, pic.height() as f32);
        let z = (w as f32 / pw).max(h as f32 / ph);
        crate::resize::laid(pic, &mut to.as_mut(), z, ((w as f32 - pw * z) / 2.0, (h as f32 - ph * z) / 2.0));
        Some(std::sync::Arc::new(to))
    };
    if crate::resize::HELD.load(std::sync::atomic::Ordering::Relaxed) { if let Some(o) = over(&k) { return Some(o); } }
    let Some(pic) = crate::pages::picture(path, w, h) else { return over(&k) };
    *k = Some(((path.to_string(), w, h), pic.clone()));
    Some(pic)
}
/// the wallpaper over the window, or the drawn desert while there's none
fn wall(p: &Painter, pm: &mut PixmapMut, st: &Prefs, at: (f32, f32, f32, f32), r: f32) {
    let path = crate::wall::still_of(st.v["wallpaper"]["path"].as_str().unwrap_or(""));
    let (w, h) = (pm.width(), pm.height());
    let pic = ours(&path, w, h);
    match pic {
        Some(pic) => {
            let mut m = pic.as_ref().clone();
            cut(&mut m, at, r);
            crate::draw::blit_over(pm, &m, 0, 0, None);
        }
        // (still being read: only its shade, not another picture for a moment)
        None if !path.is_empty() => Painter::pill_plain(pm, at.0, at.1, at.2, at.3, r, lerp(p.colors.m("surface", (19, 19, 19), 1.0), p.colors.text, 0.12)),
        None => crate::prefisl::sands(p, pm, at, r),
    }
}
/// a picture cut to a box's shape
pub fn cut(m: &mut tiny_skia::Pixmap, at: (f32, f32, f32, f32), r: f32) {
    // (the shape between its corners is the same row over and over: made without most of those, and
    // only the few pixels at its sides looked at there)
    let (w, h) = (m.width() as usize, m.height() as usize);
    let band = (crate::draw::corner_now(r, at.2, at.3) * 2.0 + at.1.abs() + 6.0).ceil() as usize;
    let less = h.saturating_sub(2 * band + 2);
    let Some(mut shape) = tiny_skia::Pixmap::new(w as u32, (h - less) as u32) else { return };
    Painter::pill_plain(&mut shape.as_mut(), at.0, at.1, at.2, at.3 - less as f32, r, Color::WHITE);
    let shape = shape.data();
    let one = |o: &mut [u8], k: u8| if k < 255 { for b in o { *b = (*b as u16 * k as u16 / 255) as u8; } };
    let mid = &shape[band.min(h - less - 1) * w * 4..][..w * 4];
    let sides: Vec<usize> = (0..w).filter(|x| mid[x * 4 + 3] < 255).collect();
    for (y, row) in m.data_mut().chunks_exact_mut(w * 4).enumerate() {
        if less > 0 && (band..band + less).contains(&y) { for x in &sides { one(&mut row[x * 4..x * 4 + 4], mid[x * 4 + 3]); } continue; }
        let sy = if y < band { y } else { y - less };
        for (o, k) in row.chunks_exact_mut(4).zip(shape[sy * w * 4..][..w * 4].chunks_exact(4)) { one(o, k[3]); }
    }
}
/// a layer over what's there already in a box, more of it to the right
fn veil(pm: &mut PixmapMut, at: (f32, f32, f32, f32), r: f32, c: Color, a: f32, b: f32) {
    use tiny_skia::*;
    let Some(mut m) = Pixmap::new(pm.width(), pm.height()) else { return };
    let stops = vec![GradientStop::new(0.0, alpha(c, a)), GradientStop::new(0.58, alpha(c, b)), GradientStop::new(1.0, alpha(c, b))];
    let (Some(shader), Some(rect)) = (LinearGradient::new(Point::from_xy(at.0, 0.0), Point::from_xy(at.0 + at.2, 0.0), stops, SpreadMode::Pad, Transform::identity()), Rect::from_xywh(at.0, at.1, at.2, at.3)) else { return };
    // (each of its rows is the same: one drawn, the others copied)
    let paint = Paint { shader, ..Default::default() };
    let (w, y0, y1) = (m.width() as usize * 4, at.1.ceil().max(0.0) as usize, ((at.1 + at.3).floor().max(0.0) as usize).min(m.height() as usize));
    match Pixmap::new(m.width(), 1) {
        Some(mut one) if y1 > y0 + 4 && at.1.fract() == 0.0 && at.3.fract() == 0.0 => {
            if let Some(line) = Rect::from_xywh(rect.x(), 0.0, rect.width(), 1.0) { one.fill_rect(line, &paint, Transform::identity(), None); }
            for row in m.data_mut()[y0 * w..y1 * w].chunks_exact_mut(w) { row.copy_from_slice(one.data()); }
        }
        _ => m.fill_rect(rect, &paint, Transform::identity(), None),
    }
    cut(&mut m, at, r);
    crate::draw::blit_over(pm, &m, 0, 0, None);
}

/// what's behind it all, kept with the window's background. `at`: the window's box, `r` its corner
pub fn back(l: Look, p: &mut Painter, pm: &mut PixmapMut, st: &Prefs, wl: f32, hl: f32, at: (f32, f32, f32, f32), r: f32, s: f32) {
    let surface = p.colors.m("surface", (19, 19, 19), 1.0);
    match l {
        // (Liquid glass: the window's own pane is there already)
        Look::Cross if glassy() => {}
        Look::Cross => {
            wall(p, pm, st, at, r);
            veil(pm, at, r, surface, 0.52, 0.93);
        }
        // (the box the cards stand in, in the theme's own colours. Its tabs move: drawn over it)
        // (out of the bar: in its colour, and no outline of its own across where they meet)
        Look::Cards if crate::joined::on() => { crate::joined::lay(pm); }
        Look::Cards => under(p, |p| {
            let c = &p.colors;
            let (ow, oc) = crate::draw::outline(c.text, c.accent);
            crate::notify::clear_inside(pm, 0.0, 0.0, wl * s, hl * s, r);
            let line = if ow > 0.0 { oc } else { c.hair };
            let mut back = c.m("surface", (19, 19, 19), 1.0); back.set_alpha(back.alpha() * (0.7 + 0.3 * c.see));
            boxed(pm, 0.0, 0.0, wl, hl, 22.0, back, ow.max(1.0), line, s);
        }),
        Look::Term => crate::prefterm::back(p, pm, wl, hl, s),
    }
}

/// over the forest or the desert, under what moves: what makes it this layout's window
pub fn over(l: Look, p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, at: (f32, f32, f32, f32), r: f32, s: f32) {
    let k = crate::prefisl::solid(p);
    let surface = p.colors.m("surface", (19, 19, 19), 1.0);
    match l {
        Look::Cross => veil(pm, at, r, surface, 0.45 * k, 0.7 * k),
        // (its tabs and its card move: cards())
        Look::Cards => {}
        Look::Term => {
            crate::prefterm::back(p, pm, wl, hl, s);
            crate::prefisl::pane(pm, at.0 / s, at.1 / s, at.2 / s, at.3 / s, r / s, surface, s);
        }
    }
}

// ── what moves ──

/// what's round the page and over it. Its hits come before every other
#[allow(clippy::too_many_arguments)]
pub fn top(l: Look, p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat]) -> Hits {
    let (mut hits, mut over): (Hits, Hits) = (Vec::new(), Vec::new());
    let ci = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab)).unwrap_or(0);
    if st.rail_cat != Some(ci) { st.rail_cat = Some(ci); st.motion.moving = true; }
    st.max_side = 0.0;
    let f = find_at(l, wl);
    match l {
        Look::Cross => cross(p, pm, wl, hl, s, st, cats, ci, &mut hits),
        Look::Cards => card_words(p, pm, wl, s, st, cats, ci, &mut hits),
        Look::Term => crate::prefterm::top(p, pm, wl, hl, s, st, cats, ci, &mut hits),
    }
    let box_fill = |p: &Painter| p.colors.m("surface_container_high", (26, 26, 26), 0.92);
    match l {
        Look::Term => {}
        Look::Cards => under(p, |p| { let c = box_fill(p); crate::prefrail::find_box(p, pm, s, st, f, c, &mut hits) }),
        _ => { let c = box_fill(p); crate::prefrail::find_box(p, pm, s, st, f, c, &mut hits) }
    }
    crate::prefrail::found(p, pm, s, st, cats, (found_right(l, wl), f.1 + f.3, hl), &mut over);
    over.extend(hits);
    over
}

/// the time now, as the shell writes it
fn clock() -> String {
    let t = unsafe { let n = libc::time(std::ptr::null_mut()); let mut t: libc::tm = std::mem::zeroed(); libc::localtime_r(&n, &mut t); t };
    crate::clockfmt::hm(t.tm_hour as u32, t.tm_min as u32)
}
/// the wheel at `x` moves the list of parts, not the page
pub fn over_parts(l: Look, x: f32) -> bool { x < match l { Look::Term => crate::prefterm::PARTS.0 + crate::prefterm::PARTS.1, _ => 0.0 } }

/// Cross: the wheel at `y` opens the part beside the open one
pub fn over_row(l: Look, y: f32) -> bool { l == Look::Cross && (TILE.1 - 20.0..TILE.1 + TILE.2 + 8.0).contains(&y) }
/// where a part's icon is, `d` parts from the open one (between two while it changes)
fn part_x(d: f32) -> f32 {
    let (big, first) = (TILE.0 + TILE.2 / 2.0, TILE.0 + TILE.2 + 74.0);
    if d <= -1.0 { big - STEP.1 + STEP.0 * (d + 1.0) } else if d < 0.0 { big + STEP.1 * d } else if d < 1.0 { big + (first - big) * d } else { first + STEP.0 * (d - 1.0) }
}

/// a word on a key, and what the key does: gives back where the next one starts
fn cap(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, key: &str, does: &str, s: f32) -> f32 {
    let (text, sub) = (p.colors.text, crate::prefrail::dim(&p.colors));
    let kw = (p.width_k(key, 12.0 * s, 0) / s + 14.0).max(26.0);
    Painter::pill(pm, x * s, (y - 13.0) * s, kw * s, 26.0 * s, 7.0 * s, alpha(text, 0.16));
    let tw = p.width_k(key, 12.0 * s, 0) / s;
    p.text_k(pm, key, (x + (kw - tw) / 2.0) * s, y * s, 12.0 * s, text, 0);
    p.text_k(pm, does, (x + kw + 9.0) * s, y * s, 13.0 * s, lerp(sub, text, 0.5), 0) / s + 24.0
}

#[allow(clippy::too_many_arguments)]
fn cross(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], ci: usize, hits: &mut Hits) {
    let c = &p.colors;
    let (text, sub, accent) = (c.text, crate::prefrail::dim(c), c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let cat = &cats[ci];
    // the time and you, in the corner
    let e = p.text_k(pm, &clock(), 28.0 * s, 36.0 * s, 20.0 * s, text, 3) / s;
    let me = crate::lock::user();
    let e2 = p.text_k(pm, &me, (e + 14.0) * s, 37.0 * s, 13.0 * s, lerp(sub, text, 0.5), 0) / s;
    hits.push((20.0, 16.0, e2 - 20.0 + 8.0, 40.0, Hit::Me));
    // the parts: the open one's tile stays, the row slides under it
    let mid = TILE.1 + TILE.2 / 2.0;
    let now = st.motion.to(id("crx", 0), ci as f32, 340.0, OUT_CUBIC);
    let at = part_x;
    // (Liquid glass: a tile of colour all the same, or its dark icon hardly showed)
    if glassy() { Painter::pill_plain(pm, TILE.0 * s, TILE.1 * s, TILE.2 * s, TILE.2 * s, 22.0 * s, accent); }
    else { Painter::pill(pm, TILE.0 * s, TILE.1 * s, TILE.2 * s, TILE.2 * s, 22.0 * s, accent); }
    for (k, cat) in cats.iter().enumerate() {
        let d = k as f32 - now;
        let x = at(d);
        if x < -30.0 || x > wl + 30.0 { continue; }
        let near = (1.0 - d.abs()).clamp(0.0, 1.0);
        // (running out at both sides)
        let side = if k == ci { 1.0 } else { ((x - 14.0) / 28.0).clamp(0.0, 1.0) * ((wl - 14.0 - x) / 60.0).clamp(0.0, 1.0) };
        let hit = Hit::Cat(k);
        let hk = st.motion.to(id("crh", k), (k != ci && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, (x - 30.0) * s, (mid - 30.0) * s, 60.0 * s, 60.0 * s, 18.0 * s, alpha(text, 0.12 * hk * side)); }
        glyph_f(p, pm, cat.icon, x, mid, 30.0 + 16.0 * near + 2.0 * hk, alpha(lerp(lerp(sub, text, 0.6 + 0.4 * hk), on_accent, near), side), s, k == ci);
        if k != ci && side > 0.2 { hits.push((x - 42.0, mid - 42.0, 84.0, 84.0, hit)); }
    }
    // (another one's name, under it while it's pointed at)
    if let Some(Hit::Cat(k)) = st.hover.clone().filter(|h| *h != Hit::Cat(ci)) {
        if let Some(o) = cats.get(k) { let x = at(k as f32 - now); let w = p.width_k(o.title, 12.0 * s, 0) / s; p.text_k(pm, o.title, (x - w / 2.0).clamp(12.0, (wl - 12.0 - w).max(12.0)) * s, (mid + 48.0) * s, 12.0 * s, text, 0); }
    }
    let pop = st.motion.arrive(id("crcat", ci), 0.0, 1.0, 0.0, 300.0, OUT_CUBIC);
    let named = st.hover.as_ref().is_some_and(|h| matches!(h, Hit::Cat(k) if *k != ci && at(*k as f32 - now) < 360.0));
    let t = p.fit(cat.title, 22.0 * s, 3, (CARD.0 - TILE.0 - 20.0) * s);
    p.text_k(pm, &t, (TILE.0 + 2.0) * s, (TILE.1 + TILE.2 + 28.0) * s, 22.0 * s, alpha(text, pop * if named { 0.35 } else { 1.0 }), 3);

    // its pages
    let n = cat.tabs.len();
    let foot = hl - 96.0;
    if n > 1 {
        let step = ((foot - PAGES.1) / n as f32).min(58.0);
        let h = (step - 6.0).min(52.0);
        let open = cat.tabs.iter().position(|t| t.0 == st.tab).unwrap_or(0);
        let y = PAGES.1 + st.motion.to(id("crpg", ci), open as f32 * step, 300.0, OUT_CUBIC);
        Painter::pill(pm, PAGES.0 * s, y * s, PAGES.2 * s, h * s, 14.0 * s, alpha(text, if st.nav { 0.16 } else { 0.10 }));
        for (k, tab) in cat.tabs.iter().enumerate() {
            let y = PAGES.1 + k as f32 * step;
            let is = k == open;
            let hit = Hit::Tab(tab.0);
            let hk = st.motion.to(id("crph", ci * 64 + k), (!is && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
            if hk > 0.003 { Painter::pill(pm, PAGES.0 * s, y * s, PAGES.2 * s, h * s, 14.0 * s, alpha(text, 0.07 * hk)); }
            let ck = st.motion.to(id("crpc", ci * 64 + k), is as u8 as f32, 220.0, OUT_CUBIC);
            let px = 15.0 + 2.5 * ck;
            let t = p.fit(tab.1, px * s, if is { 3 } else { 0 }, (PAGES.2 - 54.0) * s);
            p.text_k(pm, &t, (PAGES.0 + 16.0) * s, (y + h / 2.0) * s, px * s, lerp(lerp(sub, text, 0.55 + 0.45 * hk), text, ck), if is { 3 } else { 0 });
            if is { glyph_f(p, pm, "chevron_right", PAGES.0 + PAGES.2 - 22.0, y + h / 2.0, 20.0, alpha(text, ck), s, false); }
            hits.push((PAGES.0, y, PAGES.2, step, hit));
        }
    }
    // what the keys do now
    let keys: [(&str, &str); 4] = if st.nav { [("← →", "Part"), ("↑ ↓", "Page"), ("Enter", "Open"), ("Esc", "Close")] } else { [("↑ ↓", "Setting"), ("← →", "Change"), ("Enter", "Use"), ("Esc", "Back")] };
    if n > 1 {
        for (k, (a, b)) in keys.into_iter().enumerate() { cap(p, pm, PAGES.0 + (k % 2) as f32 * 156.0, hl - 74.0 + (k / 2) as f32 * 34.0, a, b, s); }
    } else {
        let mut x = PAGES.0;
        for (a, b) in keys { x = cap(p, pm, x, hl - 40.0, a, b, s); }
    }
    // what the setting pointed at is for, at the card's foot (its row says only its name)
    let (x, w, _) = cross_card(st, wl, hl);
    let b = cross_foot(st, wl, hl);
    if let Some(t) = says(st) {
        let l = crate::prefs::wrap(p, &t, 12.0 * s, (w - 44.0) * s, 2);
        let y0 = b - SAYS / 2.0 + 2.0 - (l.len() as f32 - 1.0) * 8.0;
        for (k, line) in l.iter().enumerate() { p.text_k(pm, line, (x + 22.0) * s, (y0 + k as f32 * 16.0) * s, 12.0 * s, lerp(sub, text, 0.3), 0); }
    }
}

/// what the setting pointed at (or the keys are on) is for
pub fn says(st: &Prefs) -> Option<String> {
    let i = st.hover.as_ref().and_then(Hit::row)?;
    st.says.iter().find(|x| x.0 == i).map(|x| x.1.clone()).filter(|t| !t.is_empty())
}

/// a part's name where there's little room (a tab)
fn short(t: &'static str) -> &'static str {
    match t { "Menus & launcher" => "Menus", "Keyboard shortcuts" => "Shortcuts", "System monitor" => "Monitor", "Apps & startup" => "Apps", "Updates & system" => "Updates", "Lock & login" => "Lock", t => t }
}

/// Index cards: which parts are in which row
fn rows_of(n: usize) -> [std::ops::Range<usize>; 3] {
    let a = n.div_ceil(3);
    let b = a + (n - a).div_ceil(2);
    [0..a, a..b, b..n]
}

/// Index cards: the rows of tabs and the front card, under the page
#[allow(clippy::too_many_arguments)]
pub fn cards(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], ci: usize, hits: &mut Hits) {
    // (over the forest: the cards are one picture, laid on as solid as you set them, their words
    // after. Each see-through by itself, the ones behind showed through the front one)
    let mut words = Words::new();
    let mut all = if crate::prefisl::behind() { tiny_skia::Pixmap::new(pm.width(), pm.height()) } else { None };
    match &mut all { Some(a) => cards_put(p, &mut a.as_mut(), wl, hl, s, st, cats, ci, hits, Some(&mut words)), None => { p_settings(p, pm, s); cards_put(p, pm, wl, hl, s, st, cats, ci, hits, None); return; } }
    if let Some(a) = &mut all {
        if crate::prefisl::blurs() { crate::prefisl::soft_under(pm, a); }
        let k = (crate::prefisl::solid(p) * 256.0) as u16;
        if k < 256 { for v in a.data_mut() { *v = ((*v as u16 * k) >> 8) as u8; } }
        crate::draw::blit_over(pm, a, 0, 0, None);
    }
    p_settings(p, pm, s);
    under(p, |p| {
        for (bx, ym, px, word, icon, col, is) in words {
            glyph_f(p, pm, icon, bx + 8.0, ym, 17.0, col, s, is);
            p.text_k(pm, &word, (bx + 24.0) * s, ym * s, px * s, col, if is { 3 } else { 0 });
        }
    });
}
/// a tab's words, drawn after the cards: left, middle, size, what it says, its icon, colour, open
type Words = Vec<(f32, f32, f32, String, &'static str, Color, bool)>;
fn p_settings(p: &mut Painter, pm: &mut PixmapMut, s: f32) { under(p, |p| { let text = p.colors.text; p.text_k(pm, "Settings", (EDGE + 4.0) * s, 35.0 * s, 20.0 * s, text, 3); }); }
#[allow(clippy::too_many_arguments)]
fn cards_put(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], ci: usize, hits: &mut Hits, mut words: Option<&mut Words>) {
    let rows = rows_of(cats.len());
    let mine = rows.iter().position(|r| r.contains(&ci)).unwrap_or(0);
    // (the open part's row comes to the front, the one that was there goes where it was)
    if let Some(at) = st.card_rows.iter().position(|r| *r as usize == mine) { st.card_rows.swap(at, 2); }
    let paper = p.colors.m("surface", (19, 19, 19), 1.0);
    let ink = p.colors.text;
    // (Liquid glass: the front card is glass, so the tab that runs into it is glass too. Filled
    // with the card's own colour it was a solid block standing on a see-through card (#118))
    let glass = words.is_none() && crate::draw::glassy() && crate::finish::glass_live();
    // the tabs, those at the back first
    under(p, |p| {
        let c = &p.colors;
        let (text, sub) = (c.text, crate::prefrail::dim(c));
        let (shades, day) = (shades(c), light(c));
        for z in 0..3usize {
            let row = st.card_rows[z] as usize;
            let zz = st.motion.to(id("cdz", row), z as f32, 320.0, OUT_CUBIC);
            let y = TABS.0 + zz * TABS.1;
            let inset = (2.0 - zz) * TABS.3;
            let (x0, w) = (EDGE + inset, wl - 2.0 * EDGE - 2.0 * inset);
            let shade = { let a = zz.floor() as usize; lerp(shades[a.min(2)], shades[(a + 1).min(2)], zz.fract()) };
            // (the card its tabs stand on, behind the ones before it)
            let list = rows[row].clone();
            let n = list.len().max(1) as f32;
            let tw = w / n;
            boxed(pm, x0, y + 34.0, w, SHEET - y + 10.0, 16.0, shade, 0.0, shade, s);
            for (k, i) in list.enumerate() {
                let hit = Hit::Cat(i);
                let is = i == ci;
                let hk = st.motion.to(id("cdh", i), (!is && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
                let ck = st.motion.to(id("cdc", i), is as u8 as f32, 240.0, OUT_CUBIC);
                let up = 6.0 * ck + 3.0 * hk;
                let (x, tw1) = (x0 + k as f32 * tw, tw - if k + 1 < n as usize { 6.0 } else { 0.0 });
                let fill = lerp(lerp(shade, text, 0.07 * hk), paper, ck);
                let r = crate::draw::corner_now(14.0, tw1, 60.0);
                // (the line along a tab's top that parts it from the row behind)
                if is && glass {
                    // (a card of glass reaching well under the front card's top, which is laid
                    // over its foot: what shows is a tab, round at its top, ending on the card)
                    boxed(pm, x, y - up, tw1, SHEET - y + up + 40.0, 14.0, paper, 0.0, paper, s);
                } else {
                    // (a tab is two filled shapes, the same ones at every picture of a page that's
                    // scrolled: kept, and used again where what's under them is the very same)
                    let edge = lerp(lerp(fill, text, 0.2), if day { lerp(fill, text, EDGE_INK) } else { fill }, ck);
                    let (ty, th) = (y - up, SHEET - y + up + 4.0);
                    let bits = |c: Color| [c.red().to_bits(), c.green().to_bits(), c.blue().to_bits(), c.alpha().to_bits()];
                    let key = ("cards tab", [x.to_bits(), ty.to_bits(), tw1.to_bits(), th.to_bits(), r.to_bits(), s.to_bits()], bits(edge), bits(fill));
                    let area = ((x * s).floor() as i32 - 1, (ty * s).floor() as i32 - 1, ((x + tw1) * s).ceil() as i32 + 1, ((ty + th) * s).ceil() as i32 + 1);
                    crate::kept::over_page(pm, key, area, |pm| {
                        lid(pm, x, y - up, tw1, SHEET - y + up + 4.0, r, edge, s);
                        lid(pm, x, y - up + 1.0, tw1, SHEET - y + up + 3.0, r, fill, s);
                    });
                }
                let col = lerp(lerp(sub, text, 0.6 + 0.4 * hk), ink, ck);
                let (px, wt) = (13.0, if is { 3 } else { 0 });
                let room = (tw1 - 14.0 - 24.0) * s;
                let word = if p.width_k(cats[i].title, px * s, wt) <= room { cats[i].title } else { short(cats[i].title) };
                let word = p.fit(word, px * s, wt, room);
                let ww = p.width_k(&word, px * s, wt) / s;
                let bx = x + (tw1 - ww - 24.0) / 2.0;
                let ym = y - up / 2.0 + 24.0;
                if words.is_none() {
                    glyph_f(p, pm, cats[i].icon, bx + 8.0, ym, 17.0, col, s, is);
                    p.text_k(pm, &word, (bx + 24.0) * s, ym * s, px * s, col, wt);
                } else if let Some(words) = &mut words { words.push((bx, ym, px, word.to_string(), cats[i].icon, col, is)); }
                hits.insert(0, (x, y - 4.0, tw1, TABS.1 + 4.0, hit));
            }
        }
    });
    // the front card, and the open tab running into it
    sheet(p, pm, wl, hl, s);
    let row = &rows[mine];
    let tw = (wl - 2.0 * EDGE) / row.len().max(1) as f32;
    let k = ci - row.start;
    if glass { return; }
    if st.card_rows[2] as usize == mine { let i = if light(&p.colors) { 1.0 } else { 0.0 }; Painter::pill_plain(pm, (EDGE + k as f32 * tw + i) * s, (SHEET - 1.0) * s, (tw - 2.0 * i - if k + 1 < row.len() { 6.0 } else { 0.0 }) * s, 22.0 * s, 0.0, paper); }
}

/// what's on the front card besides the page: the part's name and its pages
#[allow(clippy::too_many_arguments)]
fn card_words(p: &mut Painter, pm: &mut PixmapMut, wl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], ci: usize, hits: &mut Hits) {
    let cat = &cats[ci];
    let (text, sub) = (p.colors.text, crate::prefrail::dim(&p.colors));
    let x = EDGE + 34.0;
    let on = p.colors.m("on_primary", (255, 255, 255), 1.0);
    let e = p.text_k(pm, cat.title, x * s, (SHEET + 38.0) * s, 26.0 * s, text, 3) / s;
    let t = p.fit(cat.desc, 13.0 * s, 0, (wl - EDGE - 34.0 - e - 18.0) * s);
    p.text_k(pm, &t, (e + 18.0) * s, (SHEET + 42.0) * s, 13.0 * s, sub, 0);
    if cat.tabs.len() > 1 {
        let y0 = SHEET + 80.0;
        let open = cat.tabs.iter().position(|t| t.0 == st.tab).unwrap_or(0);
        let y = y0 + st.motion.to(id("cdpg", ci), open as f32 * 40.0, 280.0, OUT_CUBIC);
        Painter::pill(pm, x * s, y * s, 210.0 * s, 38.0 * s, 10.0 * s, p.colors.accent);
        for (k, tab) in cat.tabs.iter().enumerate() {
            let y = y0 + k as f32 * 40.0;
            let is = k == open;
            let hit = Hit::Tab(tab.0);
            let hk = st.motion.to(id("cdph", ci * 64 + k), (!is && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
            let ck = st.motion.to(id("cdpc", ci * 64 + k), is as u8 as f32, 220.0, OUT_CUBIC);
            if hk > 0.003 { Painter::pill(pm, x * s, y * s, 210.0 * s, 38.0 * s, 10.0 * s, alpha(text, 0.08 * hk)); }
            let t = p.fit(tab.1, 13.0 * s, if is { 3 } else { 0 }, 182.0 * s);
            p.text_k(pm, &t, (x + 14.0) * s, (y + 19.0) * s, 13.0 * s, lerp(lerp(sub, text, 0.6), on, ck), if is { 3 } else { 0 });
            hits.push((x, y, 210.0, 40.0, hit));
        }
    }
}
/// a tab: round at its top, straight at its foot
fn lid(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, s: f32) {
    let (x, y, w, h, r) = (x * s, y * s, w * s, h * s, r.min(h / 2.0).max(0.0) * s);
    let mut b = tiny_skia::PathBuilder::new();
    let k = r * 0.4477;
    b.move_to(x, y + h); b.line_to(x, y + r); b.cubic_to(x, y + k, x + k, y, x + r, y); b.line_to(x + w - r, y);
    b.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r); b.line_to(x + w, y + h); b.close();
    if let Some(path) = b.finish() { crate::faces::fill(pm, &path, c); }
}
fn sheet(p: &Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32) {
    let c = p.colors.m("surface", (19, 19, 19), 1.0);
    // (on a light theme it's as white as the window: a line round it)
    let (w, line) = if light(&p.colors) { (1.0, lerp(c, p.colors.text, EDGE_INK)) } else { (0.0, c) };
    boxed(pm, EDGE, SHEET, wl - 2.0 * EDGE, hl - 20.0 - SHEET, 18.0, c, w, line, s);
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_leaves_its_page_room() {
        for l in [Look::Cross, Look::Cards, Look::Term] {
            for tab in ["general", "wallpaper", "nightlight", "keys"] {
                let st = Prefs::new(tab);
                for hl in [600.0, 875.0] {
                    let g = geo(l, &st, crate::prefs::W as f32, hl);
                    assert!(g.w >= 540.0 && g.x > 0.0 && g.x + g.w <= crate::prefs::W as f32 - 12.0, "{l:?} {tab} {g:?}");
                    assert!(g.bottom - g.top > 150.0 && g.bottom < hl, "{l:?} {tab} {hl} {g:?}");
                }
                let (a, b) = found_span(l, crate::prefs::W as f32);
                assert!(a >= 0.0 && b <= crate::prefs::W as f32);
            }
        }
    }

    #[test]
    fn the_row_of_parts_runs_one_way() {
        // (one step after another, never back)
        let xs: Vec<f32> = (-40..=40).map(|k| part_x(k as f32 / 8.0)).collect();
        assert!(xs.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn the_wheel_over_the_row_opens_the_part_beside_it() {
        let mut st = Prefs::new("general");
        // (opening a part reads the settings again: the look is said before each turn)
        let turn = |st: &mut Prefs, at: (f32, f32), d: (f32, f32), notch: bool| {
            st.v = serde_json::json!({ "menus": { "settingsLook": "cross" } });
            st.max_scroll = 500.0;
            st.wheel(at, d, notch);
        };
        let cats = crate::prefs::cats_now();
        let part = |st: &Prefs| cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab)).unwrap();
        let (y, one) = (TILE.1 + 30.0, crate::draw::notch_px());
        assert_eq!(part(&st), 0);
        // (a notch is one part, whatever the scroll speed; the page stays where it is)
        turn(&mut st, (600.0, y), (0.0, one), true);
        assert_eq!((part(&st), st.scroll), (1, 0.0));
        turn(&mut st, (600.0, y), (0.0, one * 2.0), true);
        assert_eq!(part(&st), 3);
        turn(&mut st, (600.0, y), (0.0, -one), true);
        assert_eq!(part(&st), 2);
        // (a wheel with finer steps, a touchpad sideways: when enough has come together)
        turn(&mut st, (600.0, y), (0.0, one / 2.0), true);
        assert_eq!(part(&st), 2);
        turn(&mut st, (600.0, y), (0.0, one / 2.0), true);
        assert_eq!(part(&st), 3);
        for _ in 0..4 { turn(&mut st, (600.0, y), (-20.0, 3.0), false); }
        assert_eq!(part(&st), 2);
        // (never past its ends, and back from there at once)
        turn(&mut st, (600.0, y), (0.0, -one * 40.0), true);
        assert_eq!(part(&st), 0);
        turn(&mut st, (600.0, y), (0.0, one), true);
        assert_eq!(part(&st), 1);
        turn(&mut st, (600.0, CARD.1 + 60.0), (0.0, 90.0), false);
        assert_eq!((part(&st), st.scroll), (1, 90.0));
        // (no other look has that row)
        st.v = serde_json::json!({ "menus": { "settingsLook": "cards" } });
        st.max_scroll = 500.0;
        st.wheel((600.0, y), (0.0, 40.0), false);
        assert_eq!((part(&st), st.scroll), (1, 130.0));
    }

    #[test]
    fn the_cards_rows_hold_every_part_once() {
        for n in 3..40 {
            let r = rows_of(n);
            assert_eq!((r[0].start, r[0].end, r[1].end, r[2].end), (0, r[1].start, r[2].start, n));
            assert!(r.iter().all(|r| !r.is_empty()) && r[0].len() - r[2].len() <= 1, "{n}: {r:?}");
        }
    }

    #[test]
    fn a_picture_is_cut_to_the_same_shape_as_before() {
        for (w, h, at, r) in [(400u32, 300u32, (0.0, 0.0, 400.0, 300.0), 22.0f32), (400, 300, (1.0, 1.0, 398.0, 298.0), 21.0), (500, 90, (0.0, 0.0, 500.0, 90.0), 40.0), (300, 700, (0.0, 0.0, 300.0, 700.0), 60.0)] {
            let mut a = tiny_skia::Pixmap::new(w, h).unwrap();
            a.fill(Color::from_rgba8(200, 90, 40, 255));
            let mut b = a.clone();
            cut(&mut a, at, r);
            let mut shape = tiny_skia::Pixmap::new(w, h).unwrap();
            Painter::pill_plain(&mut shape.as_mut(), at.0, at.1, at.2, at.3, r, Color::WHITE);
            for (o, k) in b.data_mut().chunks_exact_mut(4).zip(shape.data().chunks_exact(4)) { if k[3] < 255 { for b in o { *b = (*b as u16 * k[3] as u16 / 255) as u8; } } }
            assert!(a.data().iter().zip(b.data()).all(|(a, b)| a.abs_diff(*b) <= 1), "{w} {h} {at:?} {r}");
        }
    }

    #[test]
    fn the_front_card_is_as_light_or_dark_as_the_theme() {
        let mut c = crate::palette::load();
        for (surface, ink, day) in [((18u8, 18u8, 20u8), (235u8, 235u8, 238u8), false), ((240, 240, 244), (24, 24, 26), true)] {
            c.roles.insert("surface".into(), surface);
            c.text = crate::draw::c(ink.0, ink.1, ink.2, 255);
            let t = raised(&c);
            let paper = bright(t.m("surface", (0, 0, 0), 1.0));
            assert_eq!(paper > 0.5, day);
            assert!((paper - bright(t.text)).abs() > 0.6, "{paper}");
            // (a dark one stands out from every tab behind it)
            if !day { assert!(shades(&c).iter().all(|b| bright(*b) + 0.03 < paper)); }
        }
    }
}
