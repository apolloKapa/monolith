//! The login screen's designs (sddm/themes/monolith/designs/), sketched: Settings' preview of the
//! login screen, and the little pictures one is picked by. The same places as the theme has them.

use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;
use crate::prefs::{Hit, Lit, Prefs};

pub const DESIGNS: &[(Lit, &str)] = &[(Lit::S("plain"), "Plain"), (Lit::S("orbit"), "Orbit"), (Lit::S("split"), "Split"), (Lit::S("poster"), "Poster"), (Lit::S("card"), "Card"), (Lit::S("terminal"), "Terminal")];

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
    let k = (fw / 1920.0).min(fh / 1080.0);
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
    let today = crate::i18n::tr("Wednesday 16 December");
    // what's the design's own
    match design {
        "orbit" => {
            let (cx, cy) = (x0 + along(0.0), y0 + fh * 0.40);
            for r in [210.0, 270.0] { crate::faces::ring(pm, cx, cy, r * k, (1.5 * k).max(0.7 * s), fade(white, 0.22)); }
            for i in 0..60 {
                let a = (i as f32 * 6.0 - 90.0).to_radians();
                let (len, w) = (if i % 5 == 0 { 20.0 } else { 12.0 } * k, (3.0 * k).max(0.8 * s));
                let r = 330.0 * k - len / 2.0;
                let (px, py) = (cx + a.cos() * r, cy + a.sin() * r);
                Painter::pill(pm, px - w / 2.0, py - w / 2.0, w, w, w / 2.0, if i <= 25 { acc } else { fade(white, 0.3) });
            }
            for (r, a) in [(210.0f32, -40.0f32), (270.0, 200.0)] { let a = a.to_radians(); let d = (14.0 * k).max(2.0 * s); Painter::pill(pm, cx + a.cos() * r * k - d / 2.0, cy + a.sin() * r * k - d / 2.0, d, d, d / 2.0, acc); }
        }
        "split" => {
            let sx = if layout == "right" { x0 + fw - side } else { x0 };
            let r = 12.0 * s;
            Painter::pill(pm, sx, y0, side, fh, r, dark);
            // (square on the picture's side)
            Painter::pill(pm, if layout == "right" { sx } else { sx + side - r }, y0, r, fh, 0.0, dark);
            let w = (3.0 * k).max(1.0);
            Painter::pill(pm, if layout == "right" { sx } else { sx + side - w }, y0, w, fh, 0.0, acc);
        }
        "poster" if clock != "off" => {
            let px = if clock == "small" { 260.0 } else { 390.0 } * k;
            for (i, t) in ["12", "00"].into_iter().enumerate() {
                let tw = p.width_k(t, px, 5);
                p.text_k(pm, t, x0 + along(tw), y0 + fh * 0.375 + (i as f32 - 0.5) * px * 0.84, px, if i == 0 { white } else { acc }, 5);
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
            if !t.is_empty() {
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
            for (t, c) in [(format!("Monolith {}  (tty1)", crate::pages::version()), white), (if clock != "off" { "12:00:00".into() } else { String::new() }, soft), (line.clone(), soft), (format!("login: {user}"), white), ("Password: •••••".to_string(), acc)] {
                if t.is_empty() { continue; }
                p.text_k(pm, &t, x0 + 80.0 * k, ly, px, c, 0);
                ly += px * 1.75;
            }
        }
        _ => {}
    }
    // the clock, the date and your line, stacked round their middle
    if !matches!(design, "terminal" | "card") {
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
    if design != "terminal" {
        let (bw, bh) = ((420.0 * k).max(44.0 * s), (64.0 * k).max(8.0 * s));
        let shape = lv["shape"].as_str().unwrap_or("pill");
        let rad = match shape { "square" => 6.0 * k, "rounded" => (18.0 * k).min(bh / 2.0), _ => bh / 2.0 };
        let mid = match design { "orbit" => fh * 0.80, "split" => fh * 0.60, "poster" => fh * 0.84, "card" => fh * 0.5 + if face { 110.0 } else { 60.0 } * k, _ => fh * 0.62 };
        let (bx, by) = (x0 + along(bw), y0 + mid - bh / 2.0);
        Painter::pill(pm, bx, by, bw, bh, rad, fade(if matches!(design, "split" | "card") { ink(48, 48, 54, 255) } else { ink(30, 30, 34, 255) }, 0.82));
        let d = bh * 0.69;
        let mut tx = bx + bh * 0.35;
        if face && design != "card" { Painter::pill(pm, bx + bh * 0.16, by + (bh - d) / 2.0, d, d, d / 2.0, acc); tx = bx + bh * 0.16 + d + bh * 0.25; }
        let dot = (bh * 0.16).max(1.5);
        for i in 0..5 { Painter::pill(pm, tx + i as f32 * dot * 1.7, by + (bh - dot) / 2.0, dot, dot, dot / 2.0, soft); }
        Painter::pill(pm, bx + bw - bh * 0.16 - d, by + (bh - d) / 2.0, d, d, if shape == "pill" { d / 2.0 } else { rad * 0.7 }, acc);
    }
    // the corners: the session bottom left, the power buttons bottom right
    let cs = (44.0 * k).max(6.0 * s);
    let m = 28.0 * k;
    if lv["session"].as_bool() != Some(false) { Painter::pill(pm, x0 + m, y0 + fh - m - cs, cs * if lv["sessionName"].as_bool() == Some(false) { 1.7 } else { 3.2 }, cs, cs / 2.0, fade(ink(50, 50, 56, 255), 0.6)); }
    if lv["power"].as_bool() != Some(false) { for i in 0..3 { let ic = cs * 0.42; Painter::pill(pm, x0 + fw - m - cs / 2.0 - ic / 2.0 - i as f32 * (cs + 6.0 * k), y0 + fh - m - cs / 2.0 - ic / 2.0, ic, ic, ic / 2.0, soft); } }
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
    for (i, (k, label)) in DESIGNS.iter().enumerate() {
        let Lit::S(k) = *k else { continue };
        let (cx, cy) = (x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (th + gap));
        let hit = Hit::Set("login.design", k);
        if let Some(pm) = pm.as_deref_mut() {
            let (on, hov) = (now == k, st.hover.as_ref() == Some(&hit));
            let edge = if on { 2.5 } else { 1.0 };
            crate::prefs::boxed(pm, cx, cy, tw, ph, 12.0, if hov { highest } else { high }, edge, if on { accent } else { crate::draw::rim(fade(text, 0.12), high) }, s);
            let inset = 3.0;
            let (iw, ih) = ((tw - inset * 2.0) * s, (ph - inset * 2.0) * s);
            kept(pm, format!("design {k} {iw}x{ih} {lvs}"), ((cx + inset) * s).round() as i32, ((cy + inset) * s).round() as i32, iw.ceil() as u32, ih.ceil() as u32, |q| {
                Painter::pill(q, 0.0, 0.0, iw, ih, 9.0 * s, ink(44, 44, 52, 255));
                sketch(p, q, 0.0, 0.0, iw, ih, &lv, k, accent, s * 0.5);
            });
            let px = 12.5 * s;
            let lw = p.width_k(label, px, 5);
            p.text_k(pm, label, cx * s + (tw * s - lw) / 2.0, (cy + ph + 14.0) * s, px, if on { text } else { sub }, 5);
        }
        hits.push((cx, cy, tw, th, hit));
    }
    DESIGNS.len().div_ceil(cols) as f32 * (th + gap)
}
