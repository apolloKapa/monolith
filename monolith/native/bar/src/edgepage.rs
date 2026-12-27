//! Settings → Menus → Menus on the screen's edges: the screen in small, with the bar where it is,
//! and a strip on its sides for each menu that comes out of one (Open by hovering the edge). A
//! menu is dragged onto a side from the list under the screen (or clicked there: it goes where
//! there's room), slid along a side or over to another, made longer or shorter by its ends, and
//! dragged off the screen (or its ×) to take it away. The pointer on a strip shows the menu coming
//! out of that side, as big as it is on the screen.
//!
//! What it changes is the menus' own place (Where menus open: menus.barPlaces, "left", "right",
//! "bottom", "top") and, new with it, where along the side and how long its strip is
//! (menus.edgeAt, menus.edgeLen: parts of the side). main.rs writes them (Do::Write "edge:place")
//! and puts the hover strips on the screens (edge_sync).
//!
//! Its drags are the bar page's (barpage.rs ZDrag) in zones of their own: 40 + side for the menus
//! on a side (0 top, 1 bottom, 2 left, 3 right), 44 the ones on none, 50 + side and 54 + side a
//! strip's two ends; 47 is the screen (where things are dropped).

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::barpage::{alpha, edged, tones, wrap, ZBox, ZDrag};
use crate::cc::glyph_f;
use crate::draw::{self, Painter};
use crate::prefs::{Hit, Prefs};

/// the sides by number: 0 top, 1 bottom, 2 left, 3 right (as the menus' Grow has them)
const SIDES: [&str; 4] = ["top", "bottom", "left", "right"];
/// the zones
const ON: usize = 40;
const NONE: usize = 44;
const SCREEN: usize = 47;
const START: usize = 50;
const END: usize = 54;
/// a strip's shortest (a part of its side) and a new one's length
const SHORTEST: f32 = 0.08;
const NEW_LEN: f32 = 0.3;

/// the menus that can come out of a side (Capture takes a picture: not one to open by resting the pointer)
fn menus() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    crate::pages::MENUS.iter().filter(|m| m.0 != "capture")
}
fn menu(page: &str) -> (&'static str, &'static str, &'static str) {
    crate::pages::MENUS.iter().find(|m| m.0 == page).copied().unwrap_or(("", "?", "help"))
}

/// the sides a menu can come out of: all but the bar's own
fn open_sides(v: &Value) -> [bool; 4] {
    let bar = crate::island::Spec::of(v);
    let e = bar.edge();
    [e != "top", e != "bottom", e != "left", e != "right"]
}

/// the side a menu is on (one the bar isn't on)
fn side_of(v: &Value, page: &str) -> Option<usize> {
    let e = crate::screen_edge_of(v, page)? as usize;
    open_sides(v)[e].then_some(e)
}

/// a zone's menus (its chips, in order): on a side, its strips' ends, or on none
pub fn list(v: &Value, zi: usize) -> Vec<String> {
    let e = match zi { ON..=43 => Some(zi - ON), START..=53 => Some(zi - START), END..=57 => Some(zi - END), _ => None };
    match e {
        Some(e) => menus().filter(|m| side_of(v, m.0) == Some(e)).map(|m| m.0.to_string()).collect(),
        None => menus().filter(|m| side_of(v, m.0).is_none()).map(|m| m.0.to_string()).collect(),
    }
}

// ── where things are on the little screen ──

/// how long a side is on the little screen
fn side_len(scr: [f32; 4], e: usize) -> f32 { if e < 2 { scr[2] } else { scr[3] } }

/// how far along its side a point is (0 its top or left end, 1 the other)
fn along(scr: [f32; 4], e: usize, p: (f32, f32)) -> f32 {
    if e < 2 { (p.0 - scr[0]) / scr[2].max(1.0) } else { (p.1 - scr[1]) / scr[3].max(1.0) }
}

/// a strip's box on the little screen (`at` its middle, `len` how much of the side it takes)
fn strip_box(scr: [f32; 4], e: usize, at: f32, len: f32, thick: f32) -> [f32; 4] {
    let (l, a) = (side_len(scr, e) * len, side_len(scr, e) * (at - len / 2.0));
    match e {
        0 => [scr[0] + a, scr[1], l, thick],
        1 => [scr[0] + a, scr[1] + scr[3] - thick, l, thick],
        2 => [scr[0], scr[1] + a, thick, l],
        _ => [scr[0] + scr[2] - thick, scr[1] + a, thick, l],
    }
}

/// the open side nearest a point
fn nearest(scr: [f32; 4], open: [bool; 4], p: (f32, f32)) -> Option<usize> {
    let d = [p.1 - scr[1], scr[1] + scr[3] - p.1, p.0 - scr[0], scr[0] + scr[2] - p.0];
    (0..4).filter(|e| open[*e]).min_by(|a, b| d[*a].total_cmp(&d[*b]))
}

/// what a drag would do if let go now
#[derive(Clone, Debug, PartialEq)]
enum Out { Nothing, Put(String, usize, f32, f32), Off(String) }

fn screen_of(st: &Prefs) -> Option<[f32; 4]> { st.zgeo.iter().find(|b| b.zone == SCREEN).map(|b| b.rect) }

fn outcome(st: &Prefs, d: &ZDrag) -> Out {
    let Some(scr) = screen_of(st) else { return Out::Nothing };
    if !d.moved { return Out::Nothing; }
    let v = &st.v;
    let p = d.at;
    match d.from {
        // (a strip's end pulled: the other end stays)
        START..=57 => {
            let e = (d.from - START) % 4;
            let (at, len) = crate::edge_span(v, &d.key);
            let (mut a, mut b) = (at - len / 2.0, at + len / 2.0);
            let f = along(scr, e, p).clamp(0.0, 1.0);
            if d.from < END { a = f.min(b - SHORTEST); } else { b = f.max(a + SHORTEST); }
            Out::Put(d.key.clone(), e, (a + b) / 2.0, b - a)
        }
        // (a menu carried: onto the side nearest, or off the screen)
        _ => {
            let near = p.0 >= scr[0] - 24.0 && p.0 <= scr[0] + scr[2] + 24.0 && p.1 >= scr[1] - 24.0 && p.1 <= scr[1] + scr[3] + 24.0;
            match nearest(scr, open_sides(v), p).filter(|_| near) {
                Some(e) => {
                    let len = if side_of(v, &d.key).is_some() { crate::edge_span(v, &d.key).1 } else { NEW_LEN };
                    let at = along(scr, e, p).clamp(len / 2.0, 1.0 - len / 2.0);
                    Out::Put(d.key.clone(), e, at, len)
                }
                None if d.from < NONE => Out::Off(d.key.clone()),
                None => Out::Nothing,
            }
        }
    }
}

fn write(o: Out) -> crate::prefs::Do {
    use crate::prefs::Do;
    match o {
        Out::Put(page, e, at, len) => Do::Write("edge:place", serde_json::json!({ "page": page, "edge": SIDES[e], "at": at, "len": len })),
        Out::Off(page) => Do::Write("edge:place", serde_json::json!({ "page": page })),
        Out::Nothing => Do::Nothing,
    }
}

/// a menu clicked in the list: onto the side with the fewest, where it's furthest from the others
fn put_somewhere(v: &Value, page: &str) -> Out {
    let open = open_sides(v);
    let Some(e) = [3usize, 2, 1, 0].into_iter().filter(|e| open[*e]).min_by_key(|e| list(v, ON + e).len()) else { return Out::Nothing };
    let taken: Vec<f32> = list(v, ON + e).iter().map(|m| crate::edge_span(v, m).0).collect();
    // (the first of these furthest from the ones there: the middle of an empty side)
    let room = |x: f32| taken.iter().map(|t| (t - x).abs()).fold(1.0f32, f32::min);
    let mut at = 0.5f32;
    for c in [0.25f32, 0.75, 0.15, 0.85] { if room(c) > room(at) + 0.001 { at = c; } }
    Out::Put(page.to_string(), e, at, NEW_LEN)
}

/// let go
pub fn release(st: &mut Prefs, d: ZDrag) -> crate::prefs::Do {
    if !d.moved {
        return if d.from == NONE { write(put_somewhere(&st.v, &d.key)) } else { crate::prefs::Do::Nothing };
    }
    write(outcome(st, &d))
}

/// the menu carried, under the pointer, while it's off the little screen (on it, its strip shows where it goes)
pub fn drag_chip(p: &mut Painter, pm: &mut PixmapMut, s: f32, k: f32, st: &Prefs, d: &ZDrag) {
    if d.from >= START { return; }
    if let Some(scr) = screen_of(st) {
        if d.at.0 >= scr[0] - 24.0 && d.at.0 <= scr[0] + scr[2] + 24.0 && d.at.1 >= scr[1] - 24.0 && d.at.1 <= scr[1] + scr[3] + 24.0 { return; }
    }
    let t = tones(p);
    let (_, name, icon) = menu(&d.key);
    let z = (0.86 + 0.14 * k).max(0.5);
    let s = s * z;
    let w = p.width_k(name, 12.0 * s, 5) / s + 47.0;
    let (x, y) = (d.at.0 / z - w / 2.0, d.at.1 / z - 19.0);
    edged(pm, x, y, w, 38.0, 10.0, t.acc_box, 2.0, t.accent, s);
    glyph_f(p, pm, icon, x + 20.5, y + 19.0, 17.0, t.on_acc_box, s, true);
    p.text_k(pm, name, (x + 35.0) * s, (y + 19.0) * s, 12.0 * s, t.on_acc_box, 5);
}

/// about how big each menu is on a 1920-wide screen (its picture when the pointer's on its strip)
fn menu_size(page: &str) -> (f32, f32) {
    match page {
        "quick" => (1060.0, 640.0), "notifications" => (440.0, 620.0), "network" => (520.0, 600.0), "windows" => (900.0, 520.0),
        "keys" => (1020.0, 680.0), "settings" => (1160.0, 760.0), "search" | "clipboard" => (680.0, 560.0), _ => (760.0, 560.0),
    }
}

const INTRO: &str = "Drag a menu onto a side of this screen: resting the pointer there opens it. Slide it along a side or over to another, pull the ends of its strip to make it longer or shorter, and drag it off the screen to take it away. Point at a strip to see its menu come out.";

/// the editor; how tall it is
#[allow(clippy::too_many_arguments)]
pub fn editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let v = st.v.clone();
    let on = v["menus"]["edgeHover"].as_bool() == Some(true);
    let open = open_sides(&v);
    let mut cy = y;
    // (what to do with it)
    let lines = wrap(p, INTRO, 11.0 * s, (w - 12.0) * s);
    if let Some(pm) = pm.as_deref_mut() { for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + 6.0) * s, (cy + 8.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0); } }
    cy += lines.len() as f32 * 15.0 + 10.0;
    // (switched off, or only for Desktop mode while that's on: said so, with a way to switch it on here)
    let desk = on && crate::prefs::desk_on(&v) && v["menus"]["edgeHoverDesk"].as_bool() != Some(true);
    if !on || desk {
        let bh = 44.0;
        let hit = Hit::Set(if desk { "edge:desk" } else { "edge:on" }, "1");
        let bw = p.width_k("Switch on", 12.0 * s, 5) / s + 28.0;
        if let Some(pm) = pm.as_deref_mut() {
            edged(pm, x, cy, w, bh, 14.0, t.container, 1.0, t.ring, s);
            glyph_f(p, pm, "info", x + 20.0, cy + bh / 2.0, 18.0, t.sub, s, false);
            let msg = p.fit(if desk { "Desktop mode is on: the sides open nothing in it" } else { "Off: resting the pointer on a side does nothing yet" }, 11.0 * s, 0, (w - bw - 60.0) * s);
            p.text_k(pm, &msg, (x + 38.0) * s, (cy + bh / 2.0) * s, 11.0 * s, t.text, 0);
            let hov = st.hover.as_ref() == Some(&hit);
            let bx = x + w - bw - 8.0;
            Painter::pill(pm, bx * s, (cy + 8.0) * s, bw * s, (bh - 16.0) * s, 14.0 * s, if hov { draw::lerp(t.accent, t.text, 0.15) } else { t.accent });
            p.text_k(pm, "Switch on", (bx + 14.0) * s, (cy + bh / 2.0) * s, 12.0 * s, t.on_accent, 5);
        }
        hits.push((x + w - bw - 8.0, cy + 8.0, bw, bh - 16.0, hit));
        cy += bh + 12.0;
    }

    // ── the little screen ──
    let sw = (w - 48.0).clamp(200.0, 640.0);
    let sh = (sw * 9.0 / 16.0).round();
    let scr = [x + (w - sw) / 2.0, cy + 10.0, sw, sh];
    let k_scale = sw / 1920.0;
    let dragging = st.zdrag.as_ref().filter(|d| d.moved && d.from >= ON).cloned();
    let carried = dragging.as_ref().map(|d| (d.clone(), outcome(st, d)));
    // (the pointer on one of a menu's parts: that menu)
    let hovered: Option<String> = match &st.hover {
        Some(Hit::Chip(z, i)) if (ON..NONE).contains(z) || (START..=57).contains(z) => list(&v, *z).get(*i).cloned(),
        Some(Hit::Set("edge:off", page)) => Some(page.to_string()),
        _ => None,
    }.filter(|_| dragging.is_none());
    if let Some(pm) = pm.as_deref_mut() {
        edged(pm, scr[0] - 7.0, scr[1] - 7.0, sw + 14.0, sh + 14.0, 18.0, t.low, 1.0, t.ring, s);
        Painter::pill(pm, scr[0] * s, scr[1] * s, sw * s, sh * s, 11.0 * s, t.container);
        crate::pages::wall_thumb(pm, &v, scr[0], scr[1], sw, sh, 11.0, s);
        // the bar where it is (the Frame style: its border round the screen too)
        let spec = crate::island::Spec::of(&v);
        let frame = crate::prefs::get(&v, "bar.style").as_str() == Some("frame");
        let bt = (spec.height as f32 * k_scale * 1.6).clamp(7.0, 14.0);
        if frame { Painter::outlined(pm, (scr[0] + 1.0) * s, (scr[1] + 1.0) * s, (sw - 2.0) * s, (sh - 2.0) * s, 10.0 * s, alpha(t.frame, 0.0), 3.0 * s, t.frame); }
        let (inset, solid) = if frame || spec.style == "fill" { (0.0, true) } else { (5.0, false) };
        let bar = match spec.edge() {
            "bottom" => [scr[0] + inset, scr[1] + sh - bt - inset, sw - 2.0 * inset, bt],
            "left" => [scr[0] + inset, scr[1] + inset, bt, sh - 2.0 * inset],
            "right" => [scr[0] + sw - bt - inset, scr[1] + inset, bt, sh - 2.0 * inset],
            _ => [scr[0] + inset, scr[1] + inset, sw - 2.0 * inset, bt],
        };
        let body = draw::lerp(t.high, t.text, 0.12);
        Painter::outlined(pm, bar[0] * s, bar[1] * s, bar[2] * s, bar[3] * s, if solid { 3.0 } else { bt / 2.0 } * s, body, s, alpha(t.text, 0.25));
        // (its marks: a dot, the clock, and a few at the far end)
        let vert = bar[2] < bar[3];
        let mark = |pm: &mut PixmapMut, f: f32, l: f32, c: tiny_skia::Color| {
            let (along, across) = if vert { (bar[1] + bar[3] * f, bar[0] + bt / 2.0) } else { (bar[0] + bar[2] * f, bar[1] + bt / 2.0) };
            let (mw, mh) = if vert { (bt * 0.4, l) } else { (l, bt * 0.4) };
            let (cx, cy2) = if vert { (across, along) } else { (along, across) };
            Painter::pill(pm, (cx - mw / 2.0) * s, (cy2 - mh / 2.0) * s, mw * s, mh * s, mw.min(mh) / 2.0 * s, c);
        };
        mark(pm, 0.03, bt * 0.4, t.accent);
        mark(pm, 0.09, bt * 1.6, alpha(t.text, 0.6));
        for k in 0..3 { mark(pm, 0.92 + k as f32 * 0.025, bt * 0.4, alpha(t.text, 0.6)); }
        // Quick access's sides: dotted
        let q = crate::quick::Spec::load();
        if q.enabled {
            for (e, name) in SIDES.iter().enumerate() {
                if !open[e] || !q.edges.iter().any(|x| x == name) { continue; }
                let n = (side_len(scr, e) / 9.0) as usize;
                for i in 1..n {
                    let f = i as f32 / n as f32;
                    let b = strip_box(scr, e, f, 0.0, 3.0);
                    let (cx, cy2) = if e < 2 { (b[0], b[1] + 1.5) } else { (b[0] + 1.5, b[1]) };
                    Painter::pill(pm, (cx - 1.2) * s, (cy2 - 1.2) * s, 2.4 * s, 2.4 * s, 1.2 * s, alpha(t.text, 0.5));
                }
            }
        }
        // (a menu carried over the screen: the sides it can go to, the one it would lit)
        if let Some((_, o)) = &carried {
            let target = if let Out::Put(_, e, ..) = o { Some(*e) } else { None };
            for e in 0..4 {
                if !open[e] { continue; }
                let hot = st.motion.to(draw::mid("edgelane", e), (target == Some(e)) as u8 as f32, 140.0, draw::OUT_CUBIC);
                let b = strip_box(scr, e, 0.5, 1.0, 16.0);
                Painter::pill(pm, b[0] * s, b[1] * s, b[2] * s, b[3] * s, 6.0 * s, alpha(t.accent, 0.07 + 0.16 * hot));
            }
        }
    }

    // (a menu carried in from the list: its strip where it would go)
    if let (Some((d, Out::Put(_, e, at, len))), Some(pm)) = (&carried, pm.as_deref_mut()) {
        if d.from == NONE {
            let sb = strip_box(scr, *e, *at, *len, 6.0);
            Painter::pill(pm, sb[0] * s, sb[1] * s, sb[2] * s, sb[3] * s, 3.0 * s, t.accent);
            let (_, name, icon) = menu(&d.key);
            // (an upright screen's picture is narrow: no wider than it, or there's no place for it and the shell ended)
            let lw = (p.width_k(name, 11.0 * s, 5) / s + 40.0).ceil().min(sw * 0.7);
            let mid = if *e < 2 { sb[0] + sb[2] / 2.0 } else { sb[1] + sb[3] / 2.0 };
            let (lx, ly) = match *e { 0 => (mid - lw / 2.0, scr[1] + 12.0), 1 => (mid - lw / 2.0, scr[1] + sh - 36.0), 2 => (scr[0] + 13.0, mid - 12.0), _ => (scr[0] + sw - 13.0 - lw, mid - 12.0) };
            let (lx, ly) = (lx.clamp(scr[0] + 4.0, scr[0] + sw - lw - 4.0), ly.clamp(scr[1] + 4.0, scr[1] + sh - 28.0));
            edged(pm, lx, ly, lw, 24.0, 8.0, t.acc_box, 1.0, t.accent, s);
            glyph_f(p, pm, icon, lx + 13.0, ly + 12.0, 14.0, t.on_acc_box, s, false);
            p.text_k(pm, name, (lx + 25.0) * s, (ly + 12.0) * s, 11.0 * s, t.on_acc_box, 5);
        }
    }
    // ── each menu on a side: its menu coming out (the pointer on it), its strip, its name ──
    let lift = |e: usize| -> (f32, f32) { match e { 0 => (0.0, 1.0), 1 => (0.0, -1.0), 2 => (1.0, 0.0), _ => (-1.0, 0.0) } };
    for e in 0..4 {
        if !open[e] { continue; }
        for (i, page) in list(&v, ON + e).iter().enumerate() {
            let (pg, name, icon) = menu(page);
            let n = crate::pages::MENUS.iter().position(|m| m.0 == pg).unwrap_or(0);
            let (mut at, mut len) = crate::edge_span(&v, pg);
            let mut side = e;
            let mut ghost = false;
            if let Some((d, o)) = &carried {
                if d.key == pg {
                    match o { Out::Put(_, e2, a2, l2) => { side = *e2; at = *a2; len = *l2; } _ => { ghost = true; } }
                }
            }
            let hot = hovered.as_deref() == Some(pg);
            let sb = strip_box(scr, side, at, len, 6.0);
            let mid = if side < 2 { sb[0] + sb[2] / 2.0 } else { sb[1] + sb[3] / 2.0 };
            // (its name: a chip just inside the screen, in line with the strip)
            let lw = (p.width_k(name, 11.0 * s, 5) / s + 40.0 + if hot { 18.0 } else { 0.0 }).ceil().min(sw * 0.45);
            let lh = 24.0;
            let (lx, ly) = match side {
                0 => (mid - lw / 2.0, scr[1] + 12.0),
                1 => (mid - lw / 2.0, scr[1] + sh - 12.0 - lh),
                2 => (scr[0] + 13.0, mid - lh / 2.0),
                _ => (scr[0] + sw - 13.0 - lw, mid - lh / 2.0),
            };
            let (lx, ly) = (lx.clamp(scr[0] + 4.0, scr[0] + sw - lw - 4.0), ly.clamp(scr[1] + 4.0, scr[1] + sh - lh - 4.0));
            if let Some(pm) = pm.as_deref_mut() {
                // the menu coming out of its side (the pointer on it)
                let k = st.motion.to(draw::mid("edgepv", n), hot as u8 as f32, 240.0, draw::OUT_CUBIC);
                if k > 0.01 {
                    let (mw, mh) = menu_size(pg);
                    let (mw, mh) = ((mw * k_scale).min(sw - 16.0), (mh * k_scale).min(sh - 16.0));
                    let gap = 4.0;
                    let c = |n: f32, size: f32, lo: f32| (n - size / 2.0).min(lo + (if side < 2 { sw } else { sh }) - size - gap).max(lo + gap);
                    let full = match side {
                        0 => [c(mid, mw, scr[0]), scr[1] + gap, mw, mh],
                        1 => [c(mid, mw, scr[0]), scr[1] + sh - gap - mh, mw, mh],
                        2 => [scr[0] + gap, c(mid, mh, scr[1]), mw, mh],
                        _ => [scr[0] + sw - gap - mw, c(mid, mh, scr[1]), mw, mh],
                    };
                    // (unrolled from its side as far as it's come)
                    let b = match side {
                        0 => [full[0], full[1], full[2], full[3] * k],
                        1 => [full[0], full[1] + full[3] * (1.0 - k), full[2], full[3] * k],
                        2 => [full[0], full[1], full[2] * k, full[3]],
                        _ => [full[0] + full[2] * (1.0 - k), full[1], full[2] * k, full[3]],
                    };
                    let panel = alpha(p.colors.panel, k.min(1.0));
                    Painter::outlined(pm, b[0] * s, b[1] * s, b[2] * s, b[3] * s, 7.0 * s, panel, s, alpha(draw::rim(p.colors.edge, p.colors.panel), k));
                    if b[2] > 70.0 && b[3] > 40.0 {
                        let a = ((k - 0.5) * 2.0).clamp(0.0, 1.0);
                        glyph_f(p, pm, icon, b[0] + 12.0, b[1] + 12.0, 11.0, alpha(t.accent, a), s, false);
                        let label = p.fit(name, 9.0 * s, 5, (b[2] - 30.0) * s);
                        p.text_k(pm, &label, (b[0] + 22.0) * s, (b[1] + 12.0) * s, 9.0 * s, alpha(t.text, a), 5);
                        // (a few lines of what's in it)
                        for r in 0..((b[3] - 30.0) / 11.0).max(0.0).min(6.0) as usize {
                            let lwid = (b[2] - 20.0) * if r % 3 == 1 { 0.55 } else { 0.8 };
                            Painter::pill(pm, (b[0] + 10.0) * s, (b[1] + 26.0 + r as f32 * 11.0) * s, lwid * s, 5.0 * s, 2.5 * s, alpha(t.text, 0.08 * a));
                        }
                    }
                }
                let a = if ghost { 0.35 } else { 1.0 };
                // the strip, flush with its side; lit with the pointer on it
                let hk = st.motion.to(draw::mid("edgehot", n), hot as u8 as f32, 160.0, draw::OUT_CUBIC);
                Painter::pill(pm, sb[0] * s, sb[1] * s, sb[2] * s, sb[3] * s, 3.0 * s, alpha(draw::lerp(t.accent, t.text, 0.25 * hk), a));
                // its name
                let (dx, dy) = lift(side);
                let (lx2, ly2) = (lx + dx * 2.0 * hk, ly + dy * 2.0 * hk);
                edged(pm, lx2, ly2, lw, lh, 8.0, alpha(draw::lerp(t.control, t.acc_box, hk), a * 0.96), 1.0, alpha(draw::lerp(t.ring, t.accent, hk), a), s);
                glyph_f(p, pm, icon, lx2 + 13.0, ly2 + lh / 2.0, 14.0, alpha(t.accent, a), s, false);
                let room = lw - 34.0 - if hot { 18.0 } else { 0.0 };
                let label = p.fit(name, 11.0 * s, 5, room * s);
                p.text_k(pm, &label, (lx2 + 25.0) * s, (ly2 + lh / 2.0) * s, 11.0 * s, alpha(draw::lerp(t.text, t.on_acc_box, hk), a), 5);
                if hot {
                    // (its × and the strip's two ends to pull)
                    let xh = Hit::Set("edge:off", pg);
                    let on_x = st.hover.as_ref() == Some(&xh);
                    glyph_f(p, pm, "close", lx2 + lw - 12.0, ly2 + lh / 2.0, 13.0, if on_x { p.colors.m("error", (255, 110, 110), 1.0) } else { t.sub }, s, false);
                    for (ex, ey) in ends(sb, side) {
                        Painter::pill(pm, (ex - 5.5) * s, (ey - 5.5) * s, 11.0 * s, 11.0 * s, 5.5 * s, t.on_accent);
                        Painter::pill(pm, (ex - 3.5) * s, (ey - 3.5) * s, 7.0 * s, 7.0 * s, 3.5 * s, t.accent);
                    }
                }
            }
            // what the pointer can take (first match wins: the ends, the ×, then the name and the strip)
            if !ghost {
                let [a, b] = ends(sb, side);
                hits.push((a.0 - 8.0, a.1 - 8.0, 16.0, 16.0, Hit::Chip(START + side, i)));
                hits.push((b.0 - 8.0, b.1 - 8.0, 16.0, 16.0, Hit::Chip(END + side, i)));
                if hot { hits.push((lx + lw - 22.0, ly, 22.0, lh, Hit::Set("edge:off", pg))); }
                hits.push((lx, ly, lw, lh, Hit::Chip(ON + side, i)));
                let grab = strip_box(scr, side, at, len, 14.0);
                hits.push((grab[0], grab[1], grab[2], grab[3], Hit::Chip(ON + side, i)));
            }
        }
    }
    cy = scr[1] + sh + 18.0;

    // ── under the screen: what the dots are, and Quick access sharing a side ──
    let q = crate::quick::Spec::load();
    let shared: Vec<usize> = (0..4).filter(|e| open[*e] && q.enabled && q.edges.iter().any(|x| x == SIDES[*e]) && !list(&v, ON + e).is_empty()).collect();
    if q.enabled && (0..4).any(|e| open[e] && q.edges.iter().any(|x| x == SIDES[e])) {
        if let Some(pm) = pm.as_deref_mut() {
            for k in 0..3 { Painter::pill(pm, (x + 8.0 + k as f32 * 5.0) * s, (cy + 6.0) * s, 2.4 * s, 2.4 * s, 1.2 * s, alpha(t.text, 0.5)); }
            p.text_k(pm, "Quick access comes out of the dotted sides", (x + 28.0) * s, (cy + 7.0) * s, 10.0 * s, t.sub, 0);
        }
        cy += 20.0;
    }
    for e in shared {
        let label = crate::i18n::trf("Quick access comes out of the {} side too; where they meet, either may come out", &[&SIDES[e] as &dyn std::fmt::Display]);
        let btn = crate::i18n::trf("Take Quick access off the {} side", &[&SIDES[e] as &dyn std::fmt::Display]);
        let hit = Hit::Set("edge:quickoff", SIDES[e]);
        let bw = p.width_k(&btn, 11.0 * s, 5) / s + 24.0;
        if let Some(pm) = pm.as_deref_mut() {
            glyph_f(p, pm, "warning", x + 14.0, cy + 15.0, 15.0, p.colors.m("warning", (240, 190, 90), 1.0), s, false);
            let msg = p.fit(&label, 11.0 * s, 0, (w - bw - 50.0) * s);
            p.text_k(pm, &msg, (x + 30.0) * s, (cy + 15.0) * s, 11.0 * s, t.text, 0);
            let hov = st.hover.as_ref() == Some(&hit);
            edged(pm, x + w - bw, cy + 2.0, bw, 26.0, 13.0, if hov { t.high } else { t.control }, 1.0, t.ring, s);
            p.text_k(pm, &btn, (x + w - bw + 12.0) * s, (cy + 15.0) * s, 11.0 * s, t.text, 5);
        }
        hits.push((x + w - bw, cy + 2.0, bw, 26.0, hit));
        cy += 32.0;
    }
    cy += 6.0;

    // ── the menus on no side: to drag onto one (or click) ──
    let rest = list(&v, NONE);
    let ws: Vec<f32> = rest.iter().map(|m| (p.width_k(menu(m).1, 12.0 * s, 0) / s + 50.0).ceil().min(w - 16.0)).collect();
    let (mut xx, mut yy, mut chips) = (0.0f32, 0.0f32, Vec::new());
    for cw in &ws {
        if xx > 0.0 && xx + cw > w - 16.0 { xx = 0.0; yy += 42.0; }
        chips.push([x + 8.0 + xx, cy + 30.0 + yy, *cw, 36.0]);
        xx += cw + 6.0;
    }
    let th = if rest.is_empty() { 44.0 } else { yy + 36.0 + 40.0 };
    let tray = [x, cy, w, th];
    let taking_off = matches!(&carried, Some((d, Out::Off(_))) if d.from < NONE);
    if let Some(pm) = pm.as_deref_mut() {
        let hk = st.motion.to(draw::mid("edgetray", 0), taking_off as u8 as f32, 160.0, draw::OUT_CUBIC);
        edged(pm, tray[0], tray[1], tray[2], tray[3], 14.0, draw::lerp(t.container, draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, draw::lerp(t.ring, t.accent, hk), s);
        let label = if dragging.as_ref().is_some_and(|d| d.from < NONE) { "Drop it here (or anywhere off the screen) to take it off its side" }
            else if rest.is_empty() { "Every menu is on a side" } else { "On no side: drag one onto the screen, or click it to put it where there's room" };
        p.text_k(pm, label, (tray[0] + 12.0) * s, (tray[1] + 16.0) * s, 10.0 * s, t.sub, 0);
    }
    for (k, (c, page)) in chips.iter().zip(&rest).enumerate() {
        let hit = Hit::Chip(NONE, k);
        let moving = dragging.as_ref().is_some_and(|d| d.from == NONE && d.index == k);
        if let Some(pm) = pm.as_deref_mut() {
            let (_, name, icon) = menu(page);
            let n = crate::pages::MENUS.iter().position(|m| m.0 == page).unwrap_or(0);
            let hov = st.hover.as_ref() == Some(&hit) && dragging.is_none();
            let hk = st.motion.to(draw::mid("edgechip", n), hov as u8 as f32, 160.0, draw::OUT_CUBIC);
            let a = if moving { 0.3 } else { 1.0 };
            edged(pm, c[0], c[1], c[2], c[3], 10.0, alpha(draw::lerp(t.control, draw::lerp(t.high, t.text, 0.08), hk), a), 1.0, alpha(t.ring, a), s);
            glyph_f(p, pm, icon, c[0] + 20.5, c[1] + 18.0, 17.0, alpha(t.accent, a), s, false);
            let label = p.fit(name, 12.0 * s, 0, (c[2] - 45.0) * s);
            p.text_k(pm, &label, (c[0] + 35.0) * s, (c[1] + 18.0) * s, 12.0 * s, alpha(t.text, a), 0);
        }
        hits.push((c[0], c[1], c[2], c[3], hit));
    }
    st.zgeo = vec![ZBox { zone: SCREEN, rect: scr, chips: Vec::new() }, ZBox { zone: NONE, rect: tray, chips }];
    cy + th - y + 4.0
}

/// a strip's two ends (the middle of each, on the screen's edge)
fn ends(sb: [f32; 4], side: usize) -> [(f32, f32); 2] {
    if side < 2 { let cy = sb[1] + sb[3] / 2.0; [(sb[0], cy), (sb[0] + sb[2], cy)] } else { let cx = sb[0] + sb[2] / 2.0; [(cx, sb[1]), (cx, sb[1] + sb[3])] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st_with(v: Value) -> Prefs {
        let mut st = Prefs::new("menus");
        st.v = v;
        st.zgeo = vec![ZBox { zone: SCREEN, rect: [100.0, 100.0, 640.0, 360.0], chips: Vec::new() }];
        st
    }
    fn drag(key: &str, from: usize, at: (f32, f32)) -> ZDrag { ZDrag { key: key.into(), from, index: 0, at, start: (0.0, 0.0), moved: true } }

    /// carried onto the screen, a menu goes to the side nearest the pointer, where along it the pointer is
    #[test]
    fn dropped_on_the_nearest_side() {
        let st = st_with(serde_json::json!({ "bar": { "position": "top" } }));
        // (near the left side, a quarter of the way down)
        match outcome(&st, &drag("media", NONE, (105.0, 190.0))) { Out::Put(p, e, at, len) => { assert_eq!((p.as_str(), e), ("media", 2)); assert!((at - 0.25).abs() < 0.01); assert_eq!(len, NEW_LEN); } o => panic!("{o:?}") }
        // (near the top, where the bar is: the side nearest it that the bar isn't on)
        match outcome(&st, &drag("media", NONE, (420.0, 102.0))) { Out::Put(_, e, ..) => assert_ne!(e, 0), o => panic!("{o:?}") }
        // (off the screen: nothing for one on no side, off its side for one on a side)
        assert_eq!(outcome(&st, &drag("media", NONE, (900.0, 900.0))), Out::Nothing);
        assert_eq!(outcome(&st, &drag("media", ON + 2, (900.0, 900.0))), Out::Off("media".into()));
    }

    /// a strip's end pulled: the other end stays, and it's never shorter than the shortest
    #[test]
    fn ends_pulled() {
        let st = st_with(serde_json::json!({ "bar": { "position": "top" }, "menus": { "barPlaces": { "media": "left" }, "edgeAt": { "media": 0.5 }, "edgeLen": { "media": 0.4 } } }));
        // (its top end pulled up to a tenth of the way down: 0.1 … 0.7)
        match outcome(&st, &drag("media", START + 2, (100.0, 136.0))) { Out::Put(_, 2, at, len) => { assert!((at - 0.4).abs() < 0.01 && (len - 0.6).abs() < 0.01, "{at} {len}"); } o => panic!("{o:?}") }
        // (its bottom end pulled past its top: as short as it goes)
        match outcome(&st, &drag("media", END + 2, (100.0, 110.0))) { Out::Put(_, 2, _, len) => assert!((len - SHORTEST).abs() < 0.001), o => panic!("{o:?}") }
    }

    /// clicked in the list: onto the side with the fewest, away from the ones there
    #[test]
    fn clicked_goes_where_theres_room() {
        let v = serde_json::json!({ "bar": { "position": "top" }, "menus": { "barPlaces": { "media": "right", "network": "left" }, "edgeAt": { "media": 0.5, "network": 0.5 } } });
        match put_somewhere(&v, "search") { Out::Put(_, e, at, _) => { assert_eq!(e, 1); assert_eq!(at, 0.5); } o => panic!("{o:?}") }
        let v = serde_json::json!({ "bar": { "position": "bottom" }, "menus": { "barPlaces": { "media": "right", "network": "left", "quick": "top" }, "edgeAt": { "media": 0.5 } } });
        match put_somewhere(&v, "search") { Out::Put(_, e, at, _) => { assert_eq!(e, 3); assert_ne!(at, 0.5); } o => panic!("{o:?}") }
    }
}
