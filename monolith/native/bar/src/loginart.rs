//! The login screen's designs (sddm/themes/monolith/designs/), sketched: Settings' preview of the
//! login screen, and the little pictures one is picked by. The same places as the theme has them.

use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;
use crate::prefs::{Hit, Lit, Prefs};

pub const DESIGNS: &[(Lit, &str)] = &[(Lit::S("plain"), "Plain"), (Lit::S("orbit"), "Orbit"), (Lit::S("split"), "Split"), (Lit::S("poster"), "Poster"), (Lit::S("card"), "Card"), (Lit::S("terminal"), "Terminal"),
    (Lit::S("everyone"), "Everyone"), (Lit::S("whereto"), "Where to?"), (Lit::S("monolith"), "Monolith"), (Lit::S("panels"), "Three panels"), (Lit::S("ticket"), "Ticket"), (Lit::S("plan"), "Plan"), (Lit::S("slab"), "Slab"), (Lit::S("dunes"), "Dunes")];

/// a design's own parts, each with a switch in Settings: (the theme's name for it, its design)
pub const PARTS: &[(&str, &str)] = &[("Others", "everyone"), ("Hint", "everyone"), ("Title", "whereto"), ("Pictures", "whereto"), ("Says", "whereto"), ("SameKeys", "whereto"), ("Scene", "monolith"), ("Slab", "monolith"), ("Line", "monolith"), ("Ground", "panels"), ("Labels", "panels"), ("Stub", "ticket"), ("Barcode", "ticket"), ("Band", "ticket"), ("Fields", "ticket"), ("Sheet", "plan"), ("Grid", "plan"), ("Frame", "plan"), ("Measures", "plan"), ("Tiles", "slab"), ("Dust", "slab"), ("Sunset", "slab"), ("Grains", "dunes"), ("Wind", "dunes"), ("Stars", "dunes"), ("Logo", "dunes"), ("Sunset", "dunes"),
    // (the older designs' own)
    ("Rings", "orbit"), ("Seconds", "orbit"), ("Brand", "split"), ("Edge", "split"), ("TwoTone", "poster"), ("TopBar", "card"), ("Lines", "terminal"), ("Header", "terminal")];

/// the designs that draw everything themselves: their own clock, their own password box
fn own(design: &str) -> bool { matches!(design, "everyone" | "whereto" | "monolith" | "panels" | "ticket" | "plan" | "slab" | "dunes") }
fn user() -> String { std::env::var("USER").unwrap_or_else(|_| "you".into()) }
fn first(s: &str) -> String { s.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default() }
/// a password box's corners, as picked
fn corner(shape: &str, h: f32, k: f32) -> f32 { match shape { "square" => 6.0 * k, "rounded" => (18.0 * k).min(h / 2.0), _ => h / 2.0 } }
/// the slab: nine layers with light between them, the time and the date cut into it, what's typed near its foot
#[allow(clippy::too_many_arguments)]
fn slab_face(pm: &mut PixmapMut, p: &mut Painter, [sx, sy, sw, sh]: [f32; 4], (k, s): (f32, f32), hot: Color, clock: &str, date: &str, dk: &str) {
    Painter::pill(pm, sx, sy, sw, sh, 1.0, ink(8, 7, 14, 255));
    let edge = (2.2 * k).max(0.7 * s);
    for i in 0..=9 { Painter::pill(pm, sx, sy + sh * i as f32 / 9.0 - edge / 2.0, sw, edge, 0.0, fade(hot, 0.62)); }
    for x in [sx, sx + sw - edge] { Painter::pill(pm, x, sy, edge, sh, 0.0, fade(hot, 0.8)); }
    let lit = crate::draw::lerp(hot, ink(255, 255, 255, 255), 0.72);
    if clock != "off" {
        let px = sh * if clock == "small" { 0.19 } else { 0.27 };
        for (i, t) in ["12", "00"].into_iter().enumerate() { let w = p.width_k(t, px, 0); p.text_k(pm, t, sx + (sw - w) / 2.0, sy + sh * (0.24 + 0.27 * i as f32), px, lit, 0); }
    }
    if !date.is_empty() { let px = (15.0 * k).max(6.0 * s).min(sh * 0.07); let t = p.fit(date, px, 0, sw * 0.9); let w = p.width_k(&t, px, 0); p.text_k(pm, &t, sx + (sw - w) / 2.0, sy + sh * 0.72, px, lit, 0); }
    // what's typed: strokes, on its last layer but one
    let (dw, dh, step) = ((3.0 * k).max(0.8 * s), sh * 0.045, (13.0 * k).max(2.6 * s));
    for i in 0..5 { let x = sx + sw / 2.0 + (i as f32 - 2.0) * step; if dk == "dots" { Painter::pill(pm, x - dw / 2.0, sy + sh * 0.835 - dh / 2.0, dw, dh, dw / 2.0, lit); } else { let d = step * 0.6; typed(pm, dk, x - d / 2.0, sy + sh * 0.835 - d / 2.0, d, lit); } }
}
/// what a typed character shows as: a dot, a star (a small cross at this size), a square, or nothing
fn typed(pm: &mut PixmapMut, kind: &str, x: f32, y: f32, dot: f32, col: Color) {
    match kind {
        "none" => {}
        "squares" => Painter::pill(pm, x, y, dot, dot, dot * 0.16, col),
        "stars" => { let t = (dot * 0.34).max(1.0); Painter::pill(pm, x, y + (dot - t) / 2.0, dot, t, t / 2.0, col); Painter::pill(pm, x + (dot - t) / 2.0, y, t, dot, t / 2.0, col); }
        _ => Painter::pill(pm, x, y, dot, dot, dot / 2.0, col),
    }
}
/// a password box: five dots from `tx` on, and the button at its end
#[allow(clippy::too_many_arguments)]
fn pwbox(pm: &mut PixmapMut, kind: &str, x: f32, y: f32, w: f32, h: f32, shape: &str, k: f32, fill: Color, dots: Color, btn: Option<Color>, tx: f32) {
    let rad = corner(shape, h, k);
    Painter::pill(pm, x, y, w, h, rad, fill);
    let dot = (h * 0.16).max(1.5);
    for i in 0..5 { typed(pm, kind, x + tx + i as f32 * dot * 1.7, y + (h - dot) / 2.0, dot, dots); }
    let d = h * 0.69;
    if let Some(btn) = btn { Painter::pill(pm, x + w - h * 0.16 - d, y + (h - d) / 2.0, d, d, if shape == "pill" { d / 2.0 } else { rad * 0.7 }, btn); }
}

/// (a colour for this buffer: red and blue swapped)
fn ink(r: u8, g: u8, b: u8, a: u8) -> Color { Color::from_rgba8(b, g, r, a) }
fn fade(mut c: Color, k: f32) -> Color { c.set_alpha((c.alpha() * k).clamp(0.0, 1.0)); c }

/// A sketch kept as a picture: made once for what it shows (`key`), laid from then on. The Login
/// page made its seven again on every frame, 15 to 23 ms each time anything on it moved
pub fn kept(pm: &mut PixmapMut, key: String, x: i32, y: i32, w: u32, h: u32, draw: impl FnOnce(&mut PixmapMut)) {
    thread_local! { static KEPT: std::cell::RefCell<Vec<(String, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) }; }
    fn rest() { KEPT.with(|c| c.borrow_mut().clear()); }
    crate::pages::rests(rest);
    KEPT.with(|c| {
        let mut c = c.borrow_mut();
        let at = match c.iter().position(|k| k.0 == key) {
            Some(i) => i,
            None => {
                let Some(mut px) = tiny_skia::Pixmap::new(w.max(1), h.max(1)) else { return };
                // (a picture of another screen, not a part of this one: no glass in it, no bubbles. Liquid
                // glass left its dark ground out, and white clocks stood on light glass)
                { let _plain = crate::draw::plain(); draw(&mut px.as_mut()); }
                // (the seven there are, and the ones before a change for a moment)
                if c.len() >= 16 { c.remove(0); }
                c.push((key, px));
                c.len() - 1
            }
        };
        crate::draw::blit_over(pm, &c[at].1, x, y, None);
    });
}
/// what else a sketch's look hangs on: the colours and the font
pub fn looks(p: &Painter, v: &Value) -> String {
    let c = |x: Color| { let u = x.to_color_u8(); format!("{:02x}{:02x}{:02x}{:02x}", u.red(), u.green(), u.blue(), u.alpha()) };
    format!("{} {} {} {}", c(p.colors.accent), c(p.colors.text), v["theme"]["font"], v["theme"]["mode"])
}

/// the login screen as it's set, on the picture at (`x0`, `y0`), `fw` × `fh` pixels
#[allow(clippy::too_many_arguments)]
pub fn sketch(p: &mut Painter, pm: &mut PixmapMut, x0: f32, y0: f32, fw: f32, fh: f32, lv: &Value, design: &str, acc: Color, s: f32) {
    // (Size: everything on it bigger or smaller)
    let k = (fw / 1920.0).min(fh / 1080.0) * (lv["size"].as_f64().unwrap_or(100.0).clamp(60.0, 140.0) / 100.0) as f32;
    let white = ink(255, 255, 255, 240);
    let soft = ink(225, 225, 230, 200);
    let dark = ink(18, 18, 22, 255);
    let layout = lv["layout"].as_str().unwrap_or("center");
    let side = (560.0 * k).max(fw * 0.34);
    let along = |w: f32| match (design, layout) {
        ("split", "right") => fw - side + (side - w) / 2.0,
        ("split", _) => (side - w) / 2.0,
        (_, "left") => fw * 0.27 - w / 2.0,
        (_, "right") => fw * 0.73 - w / 2.0,
        _ => (fw - w) / 2.0,
    };
    let clock = lv["clock"].as_str().unwrap_or("big");
    let (date, face) = (lv["date"].as_bool() != Some(false), lv["face"].as_bool() != Some(false));
    let line = lv["greeting"].as_str().unwrap_or("").trim().to_string();
    let small = |px: f32| (px * k).max(6.0 * s);
    let today = match lv["dateStyle"].as_str() { Some("short") => crate::i18n::tr("Wed 16 Dec"), Some("numbers") => "16/12/2026", _ => crate::i18n::tr("Wednesday 16 December") };
    let dk = lv["dots"].as_str().unwrap_or("dots");
    let shape = lv["shape"].as_str().unwrap_or("pill");
    // (the power buttons: how many of the three are switched on)
    let pn = ["powerSleep", "powerRestart", "powerOff"].iter().filter(|n| lv[**n].as_bool() != Some(false)).count();
    let (session, power) = (lv["session"].as_bool() != Some(false), lv["power"].as_bool() != Some(false) && pn > 0);
    // (a full design's own parts, PARTS: there unless switched off)
    let part = |n: &str| lv["part"][n].as_bool() != Some(false);
    // what's the design's own
    match design {
        "orbit" => {
            let (cx, cy) = (x0 + along(0.0), y0 + fh * 0.40);
            for r in [210.0, 270.0].into_iter().filter(|_| part("Rings")) { crate::faces::ring(pm, cx, cy, r * k, (1.5 * k).max(0.7 * s), fade(white, 0.22)); }
            for i in (0..60).filter(|_| part("Seconds")) {
                let a = (i as f32 * 6.0 - 90.0).to_radians();
                let (len, w) = (if i % 5 == 0 { 20.0 } else { 12.0 } * k, (3.0 * k).max(0.8 * s));
                let r = 330.0 * k - len / 2.0;
                let (px, py) = (cx + a.cos() * r, cy + a.sin() * r);
                Painter::pill(pm, px - w / 2.0, py - w / 2.0, w, w, w / 2.0, if i <= 25 { acc } else { fade(white, 0.3) });
            }
            for (r, a) in [(210.0f32, -40.0f32), (270.0, 200.0)].into_iter().filter(|_| part("Rings")) { let a = a.to_radians(); let d = (14.0 * k).max(2.0 * s); Painter::pill(pm, cx + a.cos() * r * k - d / 2.0, cy + a.sin() * r * k - d / 2.0, d, d, d / 2.0, acc); }
        }
        "split" => {
            let sx = if layout == "right" { x0 + fw - side } else { x0 };
            let r = 12.0 * s;
            Painter::pill(pm, sx, y0, side, fh, r, dark);
            // (square on the picture's side)
            Painter::pill(pm, if layout == "right" { sx } else { sx + side - r }, y0, r, fh, 0.0, dark);
            let w = (3.0 * k).max(1.0);
            if part("Edge") { Painter::pill(pm, if layout == "right" { sx } else { sx + side - w }, y0, w, fh, 0.0, acc); }
        }
        "poster" if clock != "off" => {
            // (never taller than the screen has room for, whatever Size is set to: as the theme has it)
            let px = (if clock == "small" { 260.0 } else { 390.0 } * k).min(fh * 0.362);
            for (i, t) in ["12", "00"].into_iter().enumerate() {
                let tw = p.width_k(t, px, 5);
                p.text_k(pm, t, x0 + along(tw), y0 + fh * 0.375 + (i as f32 - 0.5) * px * 0.84, px, if i == 0 || !part("TwoTone") { white } else { acc }, 5);
            }
        }
        "card" => {
            let (cw, ch) = (520.0 * k, 440.0 * k);
            let (cx, cy) = (x0 + along(cw), y0 + (fh - ch) / 2.0);
            Painter::pill(pm, cx, cy, cw, ch, 32.0 * k, fade(dark, 0.88));
            if face { let d = 132.0 * k; Painter::pill(pm, cx + (cw - d) / 2.0, cy + 48.0 * k, d, d, d / 2.0, acc); }
            let w = 150.0 * k;
            Painter::pill(pm, cx + (cw - w) / 2.0, cy + if face { 212.0 } else { 126.0 } * k, w, 18.0 * k, 9.0 * k, white);
            let t = [if date { today } else { "" }, if clock != "off" { "12:00" } else { "" }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   ");
            if !t.is_empty() && part("TopBar") {
                let (bh, px) = (44.0 * k, small(18.0));
                Painter::pill(pm, x0 + 6.0 * s, y0, fw - 12.0 * s, bh.max(px * 1.5), 0.0, fade(dark, 0.7));
                let tw = p.width_k(&t, px, 5);
                p.text_k(pm, &t, x0 + (fw - tw) / 2.0, y0 + bh.max(px * 1.5) / 2.0, px, white, 5);
            }
        }
        "terminal" => {
            Painter::pill(pm, x0, y0, fw, fh, 12.0 * s, ink(9, 9, 11, 255));
            let px = small(24.0);
            let user = std::env::var("USER").unwrap_or_else(|_| "you".into());
            let mut ly = y0 + 80.0 * k + px / 2.0;
            for (t, c) in [(if part("Header") { format!("Monolith {}  (tty1)", crate::pages::version()) } else { String::new() }, white), (if clock != "off" { "12:00:00".into() } else { String::new() }, soft), (line.clone(), soft), (format!("login: {user}"), white), ("Password: •••••".to_string(), acc)] {
                if t.is_empty() { continue; }
                p.text_k(pm, &t, x0 + 80.0 * k, ly, px, c, 0);
                ly += px * 1.75;
            }
        }
        "everyone" => {
            let user = user();
            // the time and the date along the top
            let mut top: Vec<(String, f32, Color, u8)> = Vec::new();
            if clock != "off" { top.push(("12:00".into(), small(if clock == "small" { 30.0 } else { 44.0 }), white, 5)); }
            if date { top.push((today.into(), small(18.0), soft, 0)); }
            if !line.is_empty() { top.push((line.clone(), small(18.0), white, 0)); }
            let tw: f32 = top.iter().map(|t| p.width_k(&t.0, t.1, t.3)).sum::<f32>() + 18.0 * k * top.len().saturating_sub(1) as f32;
            let mut tx = x0 + (fw - tw) / 2.0;
            for (t, px, c, wt) in &top { p.text_k(pm, t, tx, y0 + fh * 0.09, *px, *c, *wt); tx += p.width_k(t, *px, *wt) + 18.0 * k; }
            // who can log in: you in the middle, the others beside
            let (cw, ch) = (fw * 0.28, fh * 0.58);
            let (cx, cy) = (x0 + along(cw), y0 + fh * 0.18);
            for (dx, letter) in [(-1.0f32, "S"), (1.0, "M")] {
                if !part("Others") { break; }
                let (sw, sh) = (fw * 0.17, fh * 0.46);
                let (sx, sy) = (cx + cw / 2.0 + dx * (cw / 2.0 + 14.0 * k + sw / 2.0) - sw / 2.0, cy + (ch - sh) / 2.0 + fh * 0.02);
                Painter::pill(pm, sx, sy, sw, sh, 22.0 * k, fade(dark, 0.78));
                if face { let px = sh * 0.42; let lw = p.width_k(letter, px, 5); p.text_k(pm, letter, sx + (sw - lw) / 2.0, sy + sh * 0.44, px, fade(white, 0.45), 5); }
                let w = sw * 0.3;
                if part("Hint") { Painter::pill(pm, sx + (sw - w) / 2.0, sy + sh * 0.86, w, (8.0 * k).max(1.5), 4.0 * k, fade(white, 0.4)); }
            }
            Painter::pill(pm, cx, cy, cw, ch, 30.0 * k, white);
            if face { let (l, px) = (first(&user), ch * 0.44); let lw = p.width_k(&l, px, 5); p.text_k(pm, &l, cx + (cw - lw) / 2.0, cy + ch * 0.30, px, dark, 5); }
            let npx = small(26.0);
            let name = p.fit(&user, npx, 5, cw * 0.9);
            let nw = p.width_k(&name, npx, 5);
            p.text_k(pm, &name, cx + (cw - nw) / 2.0, cy + ch * 0.64, npx, dark, 5);
            let (bw, bh) = (cw * 0.86, (64.0 * k).max(8.0 * s));
            pwbox(pm, dk, cx + (cw - bw) / 2.0, cy + ch - bh - cw * 0.07, bw, bh, shape, k, dark, white, Some(white), bh * 0.4);
        }
        "whereto" => {
            let user = user();
            let title = if line.is_empty() { crate::i18n::trf("Where to, {}?", &[&user]) } else { line.clone() };
            let px = small(44.0);
            let t = p.fit(&title, px, 5, fw * 0.8);
            let tw = p.width_k(&t, px, 5);
            if part("Title") { p.text_k(pm, &t, x0 + (fw - tw) / 2.0, y0 + fh * 0.13, px, white, 5); }
            // the desktops, each with its way of laying windows out
            let (tw1, th1, gap) = (fw * 0.185, fh * 0.28, fw * 0.014);
            let left = x0 + (fw - (tw1 * 4.0 + gap * 3.0)) / 2.0;
            for i in 0..4 {
                let (tx, ty) = (left + i as f32 * (tw1 + gap), y0 + fh * 0.28);
                if i == 0 { Painter::pill(pm, tx - 3.0 * k, ty - 3.0 * k, tw1 + 6.0 * k, th1 + 6.0 * k, 21.0 * k, white); }
                Painter::pill(pm, tx, ty, tw1, th1, 18.0 * k, ink(24, 24, 28, 255));
                let (ix, iy, iw, ih) = (tx + tw1 * 0.07, ty + th1 * 0.1, tw1 * 0.86, th1 * 0.55);
                let blocks: &[(f32, f32, f32, f32, bool)] = match i {
                    0 => &[(0.0, 0.0, 1.0, 1.0, false), (0.28, 0.25, 0.46, 0.5, true)],
                    1 => &[(0.0, 0.0, 0.14, 1.0, false), (0.17, 0.0, 0.5, 1.0, true), (0.7, 0.0, 0.3, 1.0, false)],
                    2 => &[(0.0, 0.0, 0.5, 1.0, true), (0.53, 0.0, 0.47, 0.48, false), (0.53, 0.52, 0.47, 0.48, false)],
                    _ => &[(0.0, 0.0, 1.0, 0.12, false), (0.0, 0.17, 1.0, 0.83, true)],
                };
                for (bx, by, bw, bh, lit) in blocks.iter().filter(|_| part("Pictures")) { Painter::pill(pm, ix + iw * bx, iy + ih * by, iw * bw, ih * bh, 5.0 * k, fade(white, if *lit { 0.9 } else { 0.28 })); }
                Painter::pill(pm, ix, ty + th1 * 0.78, tw1 * 0.36, (9.0 * k).max(1.5), 4.5 * k, white);
            }
            // the box: your picture, the password, the button that starts it
            let (bw, bh) = (fw * 0.33, (64.0 * k).max(8.0 * s));
            let (bx, by) = (x0 + (fw - bw) / 2.0, y0 + fh * 0.74 - bh / 2.0);
            let d = bh * 0.69;
            pwbox(pm, dk, bx, by, bw, bh, shape, k, fade(dark, 0.9), soft, None, if face { bh * 0.16 + d + bh * 0.25 } else { bh * 0.4 });
            if face { Painter::pill(pm, bx + bh * 0.16, by + (bh - d) / 2.0, d, d, d / 2.0, fade(white, 0.3)); }
            let sw = bw * 0.4;
            Painter::pill(pm, bx + bw - bh * 0.14 - sw, by + bh * 0.14, sw, bh * 0.72, corner(shape, bh * 0.72, k), white);
            // the time, bottom left
            let mut tx = x0 + 28.0 * k;
            if clock != "off" { let px = small(30.0); p.text_k(pm, "12:00", tx, y0 + fh - 50.0 * k, px, white, 5); tx += p.width_k("12:00", px, 5) + 14.0 * k; }
            if date { p.text_k(pm, today, tx, y0 + fh - 50.0 * k, small(16.0), soft, 0); }
        }
        "monolith" => {
            let (sw, sh) = (fw * 0.225, fh * 0.76);
            let (sx, sy) = (x0 + along(sw), y0 + fh * 0.115);
            // the light behind it, and the slab
            let r = fw * 0.115;
            if part("Scene") { Painter::pill(pm, sx + sw * 0.42 - r, sy - r * 0.18, 2.0 * r, 2.0 * r, r, fade(white, 0.95)); }
            if part("Slab") { Painter::pill(pm, sx, sy, sw, sh, 2.0 * k, ink(12, 12, 14, 255)); }
            let mut ly = sy + sh * 0.07;
            if clock != "off" {
                let px = sh * if clock == "small" { 0.11 } else { 0.16 };
                for t in ["12", "00"] { let w = p.width_k(t, px, 0); p.text_k(pm, t, sx + (sw - w) / 2.0, ly + px / 2.0, px, white, 0); ly += px * 0.98; }
            }
            if date { let px = small(15.0); let t = p.fit(today, px, 0, sw * 0.9); let w = p.width_k(&t, px, 0); ly += px; p.text_k(pm, &t, sx + (sw - w) / 2.0, ly, px, soft, 0); }
            let user = user();
            let npx = small(19.0);
            let name = p.fit(&user, npx, 5, sw * 0.9);
            let nw = p.width_k(&name, npx, 5);
            p.text_k(pm, &name, sx + (sw - nw) / 2.0, sy + sh * 0.68, npx, white, 5);
            // the password on a line, the desktop under it
            let (lw, lx, by) = (sw * 0.66, sx + sw * 0.17, sy + sh * 0.745);
            let dot = (7.0 * k).max(1.5);
            for i in 0..5 { typed(pm, dk, lx + i as f32 * dot * 1.9, by - dot / 2.0, dot, white); }
            if part("Line") { Painter::pill(pm, lx, by + 13.0 * k, lw, (1.5 * k).max(1.0), 0.0, white); }
            if session { let w = sw * 0.26; Painter::pill(pm, sx + (sw - w) / 2.0, sy + sh * 0.84, w, (7.0 * k).max(1.5), 3.5 * k, fade(white, 0.5)); }
        }
        "slab" => {
            // the night: an odd sunset, or your accent, or greys; the sea's line, the light behind, the slab
            let grey = lv["background"].as_str() == Some("mono");
            let own = !grey && !part("Sunset");
            // (`acc` has red and blue swapped already, as all here)
            let tint = |r: u8, g: u8, b: u8, l: f32| if grey { let v = (l * 255.0) as u8; ink(v, v, v, 255) } else if own { let n = 1.0 / acc.red().max(acc.green()).max(acc.blue()).max(0.05); Color::from_rgba((acc.red() * l * n).min(1.0), (acc.green() * l * n).min(1.0), (acc.blue() * l * n).min(1.0), 1.0).unwrap_or(acc) } else { ink(r, g, b, 255) };
            let (top, low, sea, hot) = (tint(13, 10, 44, 0.07), tint(122, 38, 150, 0.45), tint(30, 14, 70, 0.14), tint(255, 120, 190, 0.95));
            let mix = |a: Color, b: Color, t: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * t, a.green() + (b.green() - a.green()) * t, a.blue() + (b.blue() - a.blue()) * t, 1.0).unwrap_or(a);
            let line = y0 + fh * 0.66;
            Painter::pill(pm, x0, y0, fw, fh, 9.0 * s, top);
            let n = ((fh - 18.0 * s).max(4.0) / 2.0).ceil() as i32;
            for i in 0..n {
                let (y, h) = (y0 + 9.0 * s + i as f32 * 2.0, 2.0f32);
                if y + h > y0 + fh - 9.0 * s { break; }
                let c = if y < line { mix(top, low, ((y - y0) / (line - y0)).powi(3)) } else { mix(low, sea, ((y - line) / (y0 + fh - line)).powf(0.45)) };
                Painter::pill(pm, x0, y, fw, h, 0.0, c);
            }
            Painter::pill(pm, x0, y0 + fh - 18.0 * s, fw, 18.0 * s, 9.0 * s, sea);
            for i in 0..46 {
                let f = |q: f32| { let v = (q.sin() * 43758.5).abs(); v - v.floor() };
                let d = (2.4 * k).max(0.7 * s);
                Painter::pill(pm, x0 + fw * f(i as f32 * 12.9), y0 + fh * 0.5 * f(i as f32 * 78.2), d, d, d / 2.0, fade(white, 0.25 + 0.6 * f(i as f32 * 3.7)));
            }
            // (Size: as far as the theme lets it grow)
            let z = (lv["size"].as_f64().unwrap_or(100.0).clamp(60.0, 115.0) / 100.0) as f32;
            let (sw, sh) = ((fw * 0.17).min(fh * 0.302) * z, fh * 0.75 * z);
            let (sx, sy) = (x0 + along(sw), y0 + fh * (0.465 - 0.375 * z));
            for i in 0..5 { let r = fw * (0.035 + 0.013 * i as f32); Painter::pill(pm, sx - r * 0.55, sy + sh * 0.22 - r, 2.0 * r, 2.0 * r, r, fade(mix(hot, white, 0.5), 0.17)); }
            // (its light on the water)
            for i in 0..5 { let w = sw * (1.9 - 0.3 * i as f32); let h = (5.0 * k).max(1.0); Painter::pill(pm, sx + (sw - w) / 2.0, sy + sh + (4.0 - i as f32) * 15.0 * k, w, h, h / 2.0, fade(hot, 0.34)); }
            slab_face(pm, p, [sx, sy, sw, sh], (k, s), hot, clock, if date { today } else { "" }, dk);
            // you and the desktop, bottom left
            let (cs, m) = ((44.0 * k).max(6.0 * s), 40.0 * k);
            let (cy, pad) = (y0 + fh - m - cs, ink(15, 12, 44, 200));
            let mut cx = x0 + m;
            if face { Painter::pill(pm, cx, cy, cs, cs, cs / 2.0, mix(hot, ink(255, 255, 255, 255), 0.4)); cx += cs * 1.25; }
            let (user, npx) = (user(), small(16.0));
            let name = p.fit(&user, npx, 5, fw * 0.11);
            p.text_k(pm, &name, cx, cy + cs / 2.0, npx, white, 5);
            cx += p.width_k(&name, npx, 5) + cs * 0.35;
            if session { Painter::pill(pm, cx, cy, cs * if lv["sessionName"].as_bool() == Some(false) { 1.5 } else { 2.5 }, cs, corner(shape, cs, k), if grey { ink(20, 20, 20, 200) } else { pad }); }
        }
        "dunes" => {
            // the desert as the lock screen has it without a graphics card, the time in it, its date in the sand
            let grey = lv["background"].as_str() == Some("mono");
            let un = |v: f32| (v * 255.0) as u8;
            // (`acc` has red and blue swapped already, as all here)
            let c = if grey { crate::slab::colours(false, (200, 200, 200)) } else { crate::slab::colours(part("Sunset"), (un(acc.blue()), un(acc.green()), un(acc.red()))) };
            // (Size: as far as the theme lets it grow; on a narrow screen it's seen from further off)
            let z = (lv["size"].as_f64().unwrap_or(100.0).clamp(60.0, 115.0) / 100.0) as f32 * fh / 810.0 / (1.42 * fh / fw).max(1.0);
            let (mono, big) = (lv["dunes"].as_str() == Some("monolith"), (lv["size"].as_f64().unwrap_or(100.0).clamp(60.0, 115.0) / 100.0) as f32);
            let wide = if mono { fh * 0.31 * big } else { 760.0 * z };
            let cx = x0 + along(wide) + wide / 2.0;
            let (bw, bh) = (fw.round().max(1.0) as u32, fh.round().max(1.0) as u32);
            // (made once for as long as nothing of it changes: it's a lot of points)
            thread_local!(static MADE: std::cell::RefCell<(String, Option<tiny_skia::Pixmap>)> = const { std::cell::RefCell::new((String::new(), None)) });
            let key = format!("{bw}x{bh} {c:?} {} {} {}", part("Stars"), part("Logo") && !mono, ((cx - x0) / fw * 1000.0) as i32);
            MADE.with_borrow_mut(|m| {
                if m.0 != key {
                    m.1 = tiny_skia::Pixmap::new(bw, bh).map(|mut b| {
                        crate::lockdesign::desert(b.data_mut(), bw as usize, bh as usize, c, part("Stars"), (part("Logo") && !mono).then_some((cx - x0) / fw));
                        // (round corners, as the other sketches have)
                        let mut round = tiny_skia::Mask::new(bw, bh).unwrap();
                        crate::draw::pill_mask(&mut round, 0.0, 0.0, bw as f32, bh as f32, 9.0 * s);
                        b.apply_mask(&round); b
                    });
                    m.0 = key;
                }
                if let Some(b) = &m.1 { pm.draw_pixmap(x0.round() as i32, y0.round() as i32, b.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None); }
            });
            let hot = { let k = c[0].map(|v| v.powf(1.0 / 2.2)); Color::from_rgba(k[2].min(1.0), k[1].min(1.0), k[0].min(1.0), 1.0).unwrap_or(acc) };
            let lit = crate::draw::lerp(hot, ink(255, 255, 255, 255), 0.72);
            let mid = y0 + fh / 2.0 + 32.0 * z;
            if mono {
                let (sh, sw) = (fh * 0.69 * big, (fh * 0.69 * big) / 2.25);
                slab_face(pm, p, [cx - sw / 2.0, y0 + fh * 0.82 - sh, sw, sh], (k, s), hot, clock, if date { today } else { "" }, dk);
            } else if clock != "off" {
                crate::lockdesign::tall_time(pm, p, ['1', '2', '0', '0'], (cx, mid, z), clock == "small", lit);
                let d = (28.0 * z).max(1.0);
                for y in [-44.0, 52.0] { Painter::pill(pm, cx - d / 2.0, mid + y * z - d / 2.0, d, d, d / 2.0, lit); }
            }
            if date && !mono { let px = small(21.0).min(fh * 0.06); let t = p.fit(today, px, 5, wide); let w = p.width_k(&t, px, 5); p.text_k(pm, &t, cx - w / 2.0, mid + 173.0 * z, px, lit, 5); }
            // what's typed: where the stars struck
            let (d, step) = ((11.0 * z).max(1.6 * s), (25.0 * z).max(3.6 * s));
            for i in 0..if mono { 0 } else { 5 } { typed(pm, dk, cx + (i as f32 - 2.0) * step - d / 2.0, mid + 215.0 * z - d / 2.0, d, ink(255, 255, 255, 255)); }
            // you and the desktop, bottom left
            let (cs, m) = ((44.0 * k).max(6.0 * s), 40.0 * k);
            let cy = y0 + fh - m - cs;
            let mut at = x0 + m;
            if face { Painter::pill(pm, at, cy, cs, cs, cs / 2.0, crate::draw::lerp(hot, ink(255, 255, 255, 255), 0.4)); at += cs * 1.25; }
            let (user, npx) = (user(), small(16.0));
            let name = p.fit(&user, npx, 5, fw * 0.11);
            p.text_k(pm, &name, at, cy + cs / 2.0, npx, white, 5);
            at += p.width_k(&name, npx, 5) + cs * 0.35;
            if session { Painter::pill(pm, at, cy, cs * if lv["sessionName"].as_bool() == Some(false) { 1.5 } else { 2.5 }, cs, corner(shape, cs, k), if grey { ink(20, 20, 20, 200) } else { ink(15, 12, 44, 200) }); }
        }
        "panels" => {
            let (pad, gap) = (fw * 0.014, fw * 0.008);
            let pw = (fw - 2.0 * pad - 2.0 * gap) / 3.0;
            let (py, ph) = (y0 + fh * 0.045, fh * 0.91);
            let xs = [x0 + pad, x0 + pad + pw + gap, x0 + pad + 2.0 * (pw + gap)];
            if part("Ground") { Painter::pill(pm, x0, y0, fw, fh, 9.0 * s, ink(8, 8, 10, 255)); }
            for (i, x) in xs.iter().enumerate() { Painter::pill(pm, *x, py, pw, ph, 20.0 * k, if i == 1 { fade(white, 0.10) } else { fade(dark, 0.86) }); }
            // the time, as tall as its panel lets it
            if clock != "off" {
                let px = ph * if clock == "small" { 0.2 } else { 0.3 };
                for (i, t) in ["12", "00"].into_iter().enumerate() { p.text_k(pm, t, xs[0] + pw * 0.1, py + ph * 0.06 + px * (0.5 + i as f32 * 0.92), px, white, 5); }
            }
            if date { let px = small(17.0); let t = p.fit(today, px, 0, pw * 0.86); p.text_k(pm, &t, xs[0] + pw * 0.08, py + ph * 0.72, px, soft, 0); }
            // you and the password
            let user = user();
            let (bw, bh) = (pw * 0.84, (58.0 * k).max(7.0 * s));
            let (bx, by) = (xs[1] + (pw - bw) / 2.0, py + ph * 0.83);
            let npx = small(22.0);
            if face { let d = 54.0 * k; Painter::pill(pm, bx, by - bh * 0.75 - d - npx, d, d, d / 2.0, white); }
            let name = p.fit(&user, npx, 5, bw);
            p.text_k(pm, &name, bx, by - bh * 0.45, npx, white, 5);
            pwbox(pm, dk, bx, by, bw, bh, shape, k, fade(dark, 0.85), soft, Some(white), bh * 0.4);
            // the desktops, and the three power buttons along the foot
            if session {
                for i in 0..4 {
                    let (rx, ry, rw, rh) = (xs[2] + pw * 0.05, py + ph * 0.035 + i as f32 * (ph * 0.09), pw * 0.9, ph * 0.075);
                    Painter::pill(pm, rx, ry, rw, rh, 10.0 * k, if i == 0 { white } else { fade(white, 0.08) });
                    Painter::pill(pm, rx + rw * 0.06, ry + rh / 2.0 - 3.5 * k, rw * 0.22, (7.0 * k).max(1.5), 3.5 * k, if i == 0 { dark } else { soft });
                }
            }
            if power { let w = (pw * 0.9 - 16.0 * k) / 3.0; for i in 0..pn { Painter::pill(pm, xs[2] + pw * 0.05 + i as f32 * (w + 8.0 * k), py + ph * 0.9, w, ph * 0.065, 10.0 * k, fade(white, 0.1)); } }
        }
        "ticket" => {
            let (tw, th) = (fw * 0.79, fh * 0.58);
            let (tx, ty) = (x0 + (fw - tw) / 2.0, y0 + (fh - th) / 2.0 + fh * 0.02);
            let paper = ink(236, 236, 232, 255);
            let head = th * 0.135;
            Painter::pill(pm, tx, ty, tw, th, 22.0 * k, paper);
            let band = part("Band");
            if band {
                Painter::pill(pm, tx, ty, tw, head + 22.0 * k, 22.0 * k, dark);
                Painter::pill(pm, tx, ty + head, tw, 23.0 * k, 0.0, paper);
            }
            p.text_k(pm, "Monolith", tx + tw * 0.03, ty + head / 2.0, small(18.0), if band { white } else { dark }, 5);
            // the tear line, and the stub past it
            let stub = tx + tw * 0.73;
            let mut dy = ty;
            let has_stub = part("Stub");
            while has_stub && dy < ty + th { Painter::pill(pm, stub, dy, (2.0 * k).max(1.0), 5.0 * k, 0.0, if band && dy < ty + head { white } else { dark }); dy += 10.0 * k; }
            let px = th * 0.14;
            p.text_k(pm, crate::i18n::tr("Login"), tx + tw * 0.03, ty + th * 0.31, px, dark, 5);
            if session { let w = p.width_k("Bedrock", px, 5); p.text_k(pm, "Bedrock", stub - tw * 0.04 - w, ty + th * 0.31, px, dark, 5); }
            // the small print: who, the day, the time
            let user = user();
            let mut fx = tx + tw * 0.03;
            for t in [Some(user.clone()), date.then(|| today.to_string()), (clock != "off").then(|| "12:00".to_string())].into_iter().flatten().filter(|_| part("Fields")) {
                let px = small(17.0);
                p.text_k(pm, &t, fx, ty + th * 0.58, px, dark, 5);
                fx += p.width_k(&t, px, 5) + tw * 0.035;
            }
            // the password, outlined, and the button beside it
            let (bw, bh) = (tw * 0.53, (58.0 * k).max(7.0 * s));
            let (bx, by) = (tx + tw * 0.03, ty + th * 0.8);
            let e = (2.0 * k).max(1.0);
            Painter::pill(pm, bx, by, bw, bh, corner(shape, bh, k), dark);
            pwbox(pm, dk, bx + e, by + e, bw - 2.0 * e, bh - 2.0 * e, shape, k, paper, dark, None, bh * 0.4);
            Painter::pill(pm, bx + bw + tw * 0.012, by, tw * 0.115, bh, corner(shape, bh, k), dark);
            let scx = (stub + tx + tw) / 2.0;
            if face && has_stub {
                let d = th * 0.24;
                Painter::pill(pm, scx - d / 2.0, ty + th * 0.22, d, d, d / 2.0, dark);
                let (l, lpx) = (first(&user), d * 0.46);
                let lw = p.width_k(&l, lpx, 5);
                p.text_k(pm, &l, scx - lw / 2.0, ty + th * 0.22 + d / 2.0, lpx, white, 5);
            }
            let npx = small(20.0);
            let name = p.fit(&user, npx, 5, tw * 0.24);
            let nw = p.width_k(&name, npx, 5);
            if has_stub { p.text_k(pm, &name, scx - nw / 2.0, ty + th * 0.58, npx, dark, 5); }
            let (cw, unit) = (tw * 0.2, (1.3 * k).max(0.6));
            let (mut bar, mut i) = (scx - cw / 2.0, 0u32);
            while has_stub && part("Barcode") && bar < scx + cw / 2.0 { let w = (1 + (i * 7 + 3) % 3) as f32 * unit; Painter::pill(pm, bar, ty + th * 0.76, w, th * 0.16, 0.0, dark); bar += w + (1 + (i * 5 + 1) % 2) as f32 * unit * 1.2; i += 1; }
        }
        "plan" => {
            if part("Sheet") { Painter::pill(pm, x0, y0, fw, fh, 9.0 * s, ink(16, 16, 18, 255)); }
            let thin = (1.5 * k).max(0.8);
            let (grid, measures) = (part("Grid"), part("Measures"));
            // the paper's squares, and its frame
            let step = fw / 24.0;
            let mut gx = x0 + step;
            while grid && gx < x0 + fw - 1.0 { Painter::pill(pm, gx, y0, thin * 0.6, fh, 0.0, fade(white, 0.07)); gx += step; }
            let mut gy = y0 + step;
            while grid && gy < y0 + fh - 1.0 { Painter::pill(pm, x0, gy, fw, thin * 0.6, 0.0, fade(white, 0.07)); gy += step; }
            let frame = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, c: Color| { for (a, b, cw, ch) in [(x, y, w, thin), (x, y + h - thin, w, thin), (x, y, thin, h), (x + w - thin, y, thin, h)] { Painter::pill(pm, a, b, cw, ch, 0.0, c); } };
            if part("Frame") { frame(pm, x0 + fw * 0.017, y0 + fh * 0.03, fw * 0.966, fh * 0.94, fade(white, 0.7)); }
            // the time as outlines, measured above and under
            if clock != "off" {
                let px = fh * if clock == "small" { 0.2 } else { 0.3 };
                let w = p.width_k("12:00", px, 5);
                let (lx, ly) = (x0 + along(w), y0 + fh * 0.15);
                if let Some(mut side) = tiny_skia::Pixmap::new((w + 8.0).ceil() as u32, (px * 1.1).ceil() as u32) {
                    p.text_k(&mut side.as_mut(), "12:00", 4.0, px * 0.55, px, white, 5);
                    crate::lockdesign::hollow(&mut side, (thin * 1.2).max(1.0));
                    crate::draw::blit_over(pm, &side, (lx - 4.0).round() as i32, ly.round() as i32, None);
                }
                for yy in [ly, ly + px * 1.1].into_iter().filter(|_| measures) { Painter::pill(pm, lx - fw * 0.02, yy, w + fw * 0.04, thin * 0.7, 0.0, fade(white, 0.35)); }
            }
            let user = user();
            let (bw, bh) = (fw * 0.44, (64.0 * k).max(8.0 * s));
            let (bx, by) = (x0 + along(bw), y0 + fh * 0.63);
            p.text_k(pm, &user, bx - fw * 0.04, by - bh * 0.5, small(17.0), white, 5);
            frame(pm, bx, by, bw, bh, white);
            Painter::pill(pm, bx + bw - bh, by, thin, bh, 0.0, white);
            let dot = (bh * 0.16).max(1.5);
            for i in 0..7 { Painter::pill(pm, bx + bh * 0.4 + i as f32 * dot * 2.0, by + (bh - dot) / 2.0, dot, dot, dot / 2.0, white); }
            if measures { Painter::pill(pm, bx, by + bh + 14.0 * k, bw, thin * 0.7, 0.0, fade(white, 0.5)); }
            // the title block, bottom right: the day, the desktop, the power buttons
            let (tw, th) = (fw * 0.5, fh * 0.075);
            let (tx, ty) = (x0 + fw * 0.983 - tw, y0 + fh * 0.97 - th);
            frame(pm, tx, ty, tw, th, fade(white, 0.7));
            for at in [0.27, 0.54, 0.8] { Painter::pill(pm, tx + tw * at, ty, thin, th, 0.0, fade(white, 0.7)); }
            let bar = (6.0 * k).max(1.5);
            if date { Painter::pill(pm, tx + tw * 0.03, ty + th * 0.55, tw * 0.18, bar, bar / 2.0, soft); }
            if session { Painter::pill(pm, tx + tw * 0.30, ty + th * 0.55, tw * 0.14, bar, bar / 2.0, soft); }
            if power { let d = th * 0.3; for i in 0..pn { Painter::pill(pm, tx + tw * 0.84 + i as f32 * tw * 0.05, ty + (th - d) / 2.0, d, d, d / 2.0, soft); } }
        }
        _ => {}
    }
    // the clock, the date and your line, stacked round their middle
    if !matches!(design, "terminal" | "card") && !own(design) {
        let cpx = if clock == "small" { 76.0 } else { match design { "orbit" => 112.0, "split" => 120.0, _ => 132.0 } } * k;
        let mut lines: Vec<(String, f32, Color, u8)> = Vec::new();
        if clock != "off" && design != "poster" { lines.push(("12:00".into(), cpx, white, 5)); }
        if date { lines.push((today.into(), small(22.0), soft, 0)); }
        if !line.is_empty() { lines.push((line, small(18.0), white, 0)); }
        let total: f32 = lines.iter().map(|l| l.1 * 1.15).sum();
        let mut ly = y0 + fh * match design { "orbit" => 0.40, "split" => 0.34, "poster" => 0.745, _ => 0.36 } - total / 2.0;
        for (t, px, col, wt) in &lines {
            let t = p.fit(t, *px, *wt, if design == "split" { side * 0.9 } else { fw * 0.6 });
            let tw = p.width_k(&t, *px, *wt);
            ly += px * 1.15;
            p.text_k(pm, &t, x0 + along(tw), ly - px * 0.575, *px, *col, *wt);
        }
    }
    // the password box: its corners as picked, your picture in it or not
    if design != "terminal" && !own(design) {
        let (bw, bh) = ((420.0 * k).max(44.0 * s), (64.0 * k).max(8.0 * s));
        let rad = match shape { "square" => 6.0 * k, "rounded" => (18.0 * k).min(bh / 2.0), _ => bh / 2.0 };
        let mid = match design { "orbit" => fh * 0.80, "split" => fh * 0.60, "poster" => fh * 0.84, "card" => fh * 0.5 + if face { 110.0 } else { 60.0 } * k, _ => fh * 0.62 };
        let (bx, by) = (x0 + along(bw), y0 + mid - bh / 2.0);
        Painter::pill(pm, bx, by, bw, bh, rad, fade(if matches!(design, "split" | "card") { ink(48, 48, 54, 255) } else { ink(30, 30, 34, 255) }, 0.82));
        let d = bh * 0.69;
        let mut tx = bx + bh * 0.35;
        if face && design != "card" { Painter::pill(pm, bx + bh * 0.16, by + (bh - d) / 2.0, d, d, d / 2.0, acc); tx = bx + bh * 0.16 + d + bh * 0.25; }
        let dot = (bh * 0.16).max(1.5);
        for i in 0..5 { typed(pm, dk, tx + i as f32 * dot * 1.7, by + (bh - dot) / 2.0, dot, soft); }
        Painter::pill(pm, bx + bw - bh * 0.16 - d, by + (bh - d) / 2.0, d, d, if shape == "pill" { d / 2.0 } else { rad * 0.7 }, acc);
    }
    // the corners: the session bottom left, the power buttons bottom right
    let cs = (44.0 * k).max(6.0 * s);
    let m = 28.0 * k;
    // (where the design shows the desktop, or the power buttons, in a place of its own: not here too)
    if session && !matches!(design, "whereto" | "monolith" | "panels" | "ticket" | "plan" | "slab" | "dunes") { Painter::pill(pm, x0 + m, y0 + fh - m - cs, cs * if lv["sessionName"].as_bool() == Some(false) { 1.7 } else { 3.2 }, cs, cs / 2.0, fade(ink(50, 50, 56, 255), 0.6)); }
    if power && !matches!(design, "panels" | "plan") { // (at the right, or in the middle along the bottom (#109))
        let right = if lv["powerPlace"].as_str() == Some("center") { fw / 2.0 + (pn as f32 * cs + pn.saturating_sub(1) as f32 * 6.0 * k) / 2.0 } else { fw - m };
        for i in 0..pn { let ic = cs * 0.42; Painter::pill(pm, x0 + right - cs / 2.0 - ic / 2.0 - i as f32 * (cs + 6.0 * k), y0 + fh - m - cs / 2.0 - ic / 2.0, ic, ic, ic / 2.0, soft); } }
}

/// the designs as little login screens, three to a row; a press picks one. How tall it is
#[allow(clippy::too_many_arguments)]
pub fn gallery(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let cols = if w < 420.0 { 2 } else { 3 };
    let gap = 10.0;
    let tw = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
    let ph = (tw * 9.0 / 16.0).floor();
    let th = ph + 30.0;
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let now = st.v["login"]["design"].as_str().unwrap_or("plain").to_string();
    let now = if DESIGNS.iter().any(|d| matches!(d.0, Lit::S(k) if k == now)) { now } else { "plain".into() };
    let lv = st.v["login"].clone();
    let lvs = format!("{lv} {}", looks(p, &st.v));
    let mut picked = None;
    for (i, (k, label)) in DESIGNS.iter().enumerate() {
        let Lit::S(k) = *k else { continue };
        let (cx, cy) = (x + crate::pick::across(i, DESIGNS.len(), cols) * (tw + gap), y + (i / cols) as f32 * (th + gap));
        let hit = Hit::Set("login.design", k);
        if now == k { picked = Some((cx, cy, tw, ph)); }
        if let Some(pm) = pm.as_deref_mut() {
            let t = crate::pick::tile("login design", i, now == k, st.hover.as_ref() == Some(&hit));
            t.draw(pm, (cx, cy, tw, th), s, |pm| {
            crate::prefs::boxed(pm, cx, cy, tw, ph, 12.0, t.fill(high, highest, high), 1.0, crate::draw::rim(fade(text, 0.12), high), s);
            let inset = 3.0;
            let (iw, ih) = ((tw - inset * 2.0) * s, (ph - inset * 2.0) * s);
            kept(pm, format!("design {k} {iw}x{ih} {lvs}"), ((cx + inset) * s).round() as i32, ((cy + inset) * s).round() as i32, iw.ceil() as u32, ih.ceil() as u32, |q| {
                Painter::pill(q, 0.0, 0.0, iw, ih, 9.0 * s, ink(44, 44, 52, 255));
                sketch(p, q, 0.0, 0.0, iw, ih, &lv, k, accent, s * 0.5);
            });
            let px = 12.5 * s;
            let lw = p.width_k(label, px, 5);
            p.text_k(pm, label, cx * s + (tw * s - lw) / 2.0, (cy + ph + 14.0) * s, px, crate::draw::lerp(sub, text, t.k), 5);
            });
        }
        hits.push((cx, cy, tw, th, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "login design", picked, (x, y), 12.0, 2.5, accent, s); }
    DESIGNS.len().div_ceil(cols) as f32 * (th + gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LOGIN_PNG=dir: every design's sketch as a picture there (to look at)
    #[test]
    #[ignore]
    fn login_sketch_pictures() {
        let Ok(dir) = std::env::var("LOGIN_PNG") else { return };
        let mut p = Painter::new();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let acc = p.colors.accent;
        for (opts, tag) in [(serde_json::json!({}), ""), (serde_json::json!({"clock": "small", "date": false, "face": false, "shape": "square", "power": false, "session": false, "layout": "left", "greeting": "Hello there"}), "-other"),
            (serde_json::json!({"part": {"Others": false, "Title": false, "Pictures": false, "Scene": false, "Line": false, "Ground": false, "Stub": false, "Band": false, "Fields": false, "Grid": false, "Measures": false, "Frame": false}}), "-bare"),
            (serde_json::json!({"size": 120, "dots": "stars", "dateStyle": "short", "powerSleep": false, "powerRestart": false, "part": {"Rings": false, "Edge": false, "TwoTone": false, "TopBar": false, "Header": false}}), "-more"),
            (serde_json::json!({"size": 70, "dots": "squares", "dateStyle": "numbers", "powerOff": false, "powerPlace": "center", "part": {"Seconds": false}}), "-small")] {
            for (k, _) in DESIGNS {
                let Lit::S(k) = *k else { continue };
                let (w, h) = (960u32, 540u32);
                let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
                { let mut q = pm.as_mut(); Painter::pill(&mut q, 0.0, 0.0, w as f32, h as f32, 0.0, ink(44, 44, 52, 255)); sketch(&mut p, &mut q, 0.0, 0.0, w as f32, h as f32, &opts, k, acc, 1.0); }
                let mut data = pm.data().to_vec();
                for px in data.chunks_exact_mut(4) { px.swap(0, 2); }
                tiny_skia::PixmapRef::from_bytes(&data, w, h).unwrap().to_owned().save_png(format!("{dir}/{k}{tag}.png")).unwrap();
            }
        }
    }

    #[test]
    fn every_design_is_sketched() {
        // (one the sketch doesn't know would be drawn as Plain: the six of 8.2.5 each have their own)
        for k in ["everyone", "whereto", "monolith", "panels", "ticket", "plan", "slab", "dunes"] { assert!(own(k)); assert!(DESIGNS.iter().any(|d| matches!(d.0, Lit::S(n) if n == k))); }
    }
}
