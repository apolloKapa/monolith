//! The desktop widgets' faces as the Quickshell shell draws them (wall/faces/*.qml), measure for
//! measure: the greeting (GreetingText), the stretched clock (ClockStretched: digits drawn as
//! strokes), Lumen (ClockLumen: the wavy dial that swells at the hours the hands point to), the
//! screen time card (WellbeingCard), your card (UserCard), and the media faces: the record
//! (MusicRound), the slim controls (MusicSlim) and the simple lyrics (MusicLyricsSimple).
//! The faces drawn at a design size are scaled to the widget like the shell's `Fit`.

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, Stroke, Transform};

use crate::draw::{c, Painter};
use crate::glyphs::icon;

/// what the faces show
/// the lumen clock's second hand sweeping (the desktop's, drawn every frame) or ticking (the
/// lock screen's and a preview's, drawn once a second)
pub static SWEEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the record's turn in degrees (f32 bits), set by the shell each frame it turns
pub static SPIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Now<'a> {
    pub hms: (u32, u32, u32),
    pub user: &'a str,
    pub notes: usize,
    pub media: &'a crate::widgets::Media,
    pub art: Option<&'a Pixmap>,
    pub hover: Option<u8>,
    pub avatar: Option<&'a Pixmap>,
    pub volume: f32,
    pub levels: &'a [f32],
    /// a power button held: which, how full (0..1), and the flash once it's full (1 → 0)
    pub hold: Option<(u8, f32, f32)>,
    /// the fingerprint reader, for its widget
    pub fp: crate::widgets::Fp,
    /// the widget's own settings (its opts)
    pub o: &'a serde_json::Value,
    /// the compositor frosts what's behind its card (else the card is the tinted one, 85 %)
    pub frost: bool,
    /// the computer's use, the weather, the notifications kept
    pub sys: crate::widgets::Sys,
    pub weather: Option<&'a crate::desk::Weather>,
    pub feed: &'a [crate::notify::Note],
    /// shown in the widget editor (a still picture of what it would show)
    pub editing: bool,
}

static NO_OPTS: serde_json::Value = serde_json::Value::Null;
/// no settings of its own
pub fn no_opts() -> &'static serde_json::Value { &NO_OPTS }

/// one of the widget's own colours (Main colour, Accent colour …): a theme colour by name or any
/// #rrggbb; unset, `d`
pub fn opt_col(p: &Painter, o: &serde_json::Value, key: &str, d: Color) -> Color {
    let v = o[key].as_str().unwrap_or("");
    match v {
        "" => d,
        "text" => p.colors.text,
        "accent" => p.colors.accent,
        "white" => crate::draw::c(255, 255, 255, 255),
        "black" => crate::draw::c(0, 0, 0, 255),
        "primary" => p.colors.m("primary", (208, 208, 208), 1.0),
        "secondary" => p.colors.m("secondary", (255, 255, 255), 1.0),
        "tertiary" => p.colors.m("tertiary", (192, 192, 192), 1.0),
        h if h.starts_with('#') && h.get(1..7).is_some_and(|x| x.bytes().all(|c| c.is_ascii_hexdigit())) => {
            let x = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
            crate::draw::c(x(1), x(3), x(5), 255)
        }
        _ => d,
    }
}
/// the widget's main and accent colours and the dimmer one beside the main (its own, else the theme's)
pub fn inks(p: &Painter, n: &Now) -> (Color, Color, Color) {
    let main = opt_col(p, n.o, "mainColor", p.colors.text);
    let sub = if n.o["mainColor"].as_str().is_some_and(|v| !v.is_empty()) { alpha(main, 0.72) } else { rgb(p, "on_surface_variant", (160, 160, 160), 1.0) };
    (main, opt_col(p, n.o, "accentColor", p.colors.accent), sub)
}
pub fn opt_on(o: &serde_json::Value, key: &str, d: bool) -> bool { o[key].as_bool().unwrap_or(d) }
/// a clock's 12-hour time: its own setting, else the shell's (Bar → Clock → 12-hour time: a lock
/// screen clock showed 24-hour while the bar showed 12)
pub fn hour12(o: &serde_json::Value) -> bool { o["hour12"].as_bool().unwrap_or_else(crate::clockfmt::h12) }
pub fn opt_num(o: &serde_json::Value, key: &str, d: f64) -> f64 { o[key].as_f64().or_else(|| o[key].as_str().and_then(|x| x.parse().ok())).unwrap_or(d) }
pub fn opt_str<'a>(o: &'a serde_json::Value, key: &str, d: &'a str) -> &'a str { o[key].as_str().unwrap_or(d) }

/// a card's corner as it's drawn: the widget's Rounding when set (exactly that), else `base`, the
/// look's own with Roundness already in it (Theme.corner, draw::themed) (logical px). Square
/// styles: square
pub fn plate_r(o: &serde_json::Value, base: f32, lw: f32, lh: f32) -> f32 {
    if crate::draw::look().square { return 0.0; }
    let r = opt_num(o, "radius", -1.0) as f32;
    (if r >= 0.0 { r } else { base }).max(0.0).min(lw.min(lh) / 2.0)
}
/// a widget's card as its Background says (the shell's faces/Glass.qml): "blur" the theme's
/// surface as a light tint over what the compositor frosts behind it (85 % where nothing does),
/// (solid with Transparency off), "normal" a card as see-through as its Background opacity, "clear" no card
pub fn plate(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, n: &Now, base: f32) {
    let mode = opt_str(n.o, "background", "blur");
    if mode == "clear" { return; }
    let r = plate_r(n.o, base, w / s, h / s) * s;
    let (a, edge_a) = if mode == "normal" { let k = (opt_num(n.o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0); (k, (k * 4.0).min(1.0)) } else { (if n.frost { 0.38 } else { 0.85 }, 1.0) };
    // (Blur with Transparency off: a solid card, as every other card then)
    let a = if mode == "normal" || crate::draw::see_through() { a } else { 1.0 };
    if a <= 0.001 && edge_a <= 0.001 { return; }
    // (exactly that corner: Roundness is in it already)
    crate::draw::exact(|| card_raw(pm, x, y, w, h, r, rgb(p, "surface_container", (5, 5, 5), a), Some((alpha(outline(p), edge_a), s)), mode == "normal"));
}

/// the card's colours as its Background says (its body, its edge), for a card that isn't a box; None: no card
pub(crate) fn plate_cols(p: &Painter, n: &Now) -> Option<(Color, Color)> {
    let mode = opt_str(n.o, "background", "blur");
    if mode == "clear" { return None; }
    let (a, edge_a) = if mode == "normal" { let k = (opt_num(n.o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0); (k, (k * 4.0).min(1.0)) } else { (if n.frost { 0.38 } else { 0.85 }, 1.0) };
    let a = if mode == "normal" || crate::draw::see_through() { a } else { 1.0 };
    Some((rgb(p, "surface_container", (5, 5, 5), a), alpha(outline(p), edge_a)))
}

pub type Buttons = Vec<(f32, f32, f32, f32, u8)>;

// buttons a face has (main.rs acts on them)
pub const PREV: u8 = 0;
pub const PLAY: u8 = 1;
pub const NEXT: u8 = 2;
pub const MUTE: u8 = 4;
/// the media controls' line: pressed or dragged, the song goes there
pub const SEEK: u8 = 10;
pub const LOCK: u8 = 5;
pub const SETTINGS: u8 = 6;
/// the user card's power row: held a second each (sleep, restart, off)
pub const SLEEP: u8 = 7;
pub const REBOOT: u8 = 8;
pub const OFF: u8 = 9;

pub(crate) fn rgb(p: &Painter, role: &str, d: (u8, u8, u8), a: f32) -> Color { p.colors.m(role, d, a) }
pub(crate) fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
pub(crate) fn fill(pm: &mut PixmapMut, path: &tiny_skia::Path, col: Color) {
    let mut paint = Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    pm.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}
pub(crate) fn stroke(pm: &mut PixmapMut, path: &tiny_skia::Path, col: Color, w: f32) {
    let mut paint = Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    let st = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    pm.stroke_path(path, &paint, &st, Transform::identity(), None);
}
pub(crate) fn circle(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, col: Color) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, r.max(0.1)) { fill(pm, &p, col); }
}
pub(crate) fn ring(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, col: Color) {
    if let Some(p) = PathBuilder::from_circle(cx, cy, (r - w / 2.0).max(0.1)) {
        let mut paint = Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&p, &paint, &Stroke { width: w, ..Default::default() }, Transform::identity(), None);
    }
}
/// the card, for other faces (github.rs)
pub fn card_pub(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, body: Color, edge: Option<(Color, f32)>) { card(pm, x, y, w, h, r, body, edge) }

/// a rounded box with a 1 px edge inside (the shell's cards: Glass, SmoothRect + border)
pub(crate) fn card(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, body: Color, edge: Option<(Color, f32)>) { card_raw(pm, x, y, w, h, r, body, edge, false) }
/// (`own`: the card's see-through is the widget's own setting, kept whatever Effects → Transparency says)
#[allow(clippy::too_many_arguments)]
fn card_raw(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, body: Color, edge: Option<(Color, f32)>, own: bool) {
    // (Effects → Transparency off: the widgets' cards are solid as the panels are)
    let body = if own || crate::draw::see_through() { body } else { Color::from_rgba(body.red(), body.green(), body.blue(), 1.0).unwrap_or(body) };
    // (Liquid glass: the card is glass bending the wallpaper, its colour a light tint over it)
    if crate::draw::look().liquid && w >= 40.0 && h >= 40.0 {
        let tint = Color::from_rgba(body.red(), body.green(), body.blue(), body.alpha().min(0.3)).unwrap_or(body);
        if crate::finish::glass_card(pm, x, y, w, h, r, 1.0, Some(tint)).is_some() { return; }
    }
    match edge {
        Some((e, ew)) => {
            // (edge and body in one go, the body's edge exactly `ew` in all round: cut out and
            // filled, the corners came out whiter and grainy)
            Painter::outlined(pm, x, y, w, h, r, body, ew, e);
        }
        None => Painter::pill(pm, x, y, w, h, r, body),
    }
}
pub(crate) fn shorten(p: &mut Painter, t: &str, px: f32, k: u8, room: f32) -> String {
    let mut t = t.to_string();
    if p.width_k(&t, px, k) <= room { return t; }
    while p.width_k(&format!("{t}…"), px, k) > room && t.chars().count() > 1 { t.pop(); }
    format!("{t}…")
}
/// the fjord style's edge: the accent at half
pub(crate) fn outline(p: &Painter) -> Color { alpha(p.colors.accent, 0.5) }

// ── the greeting ──

pub fn greeting(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, n: &Now) {
    let hr = n.hms.0;
    let part = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    // (each part in the language picked: the whole sentence was looked up, and never found)
    let t1 = format!("{}, {}", crate::i18n::tr(part), n.user);
    let t2 = if n.notes > 0 { crate::i18n::trf("{} notifications waiting", &[&n.notes]) } else { crate::i18n::tr("Nothing waiting").to_string() };
    // (its own font and colours when set: the first line in the Main colour, the second in the
    // Second line colour, else a softer Main colour)
    let k = crate::wfaces::font(p, n, 3);
    // (Text.Fit: as big as its line's height allows, smaller when it's too wide)
    let fit = |p: &mut Painter, t: &str, boxh: f32| { let px = boxh / 1.32; let tw = p.width_k(t, px, k); if tw > w { px * w / tw } else { px } };
    let (px1, px2) = (fit(p, &t1, h * 0.58), fit(p, &t2, h * 0.3));
    let (_, d1) = p.metrics(px1, k);
    let (a2, _) = p.metrics(px2, k);
    let (text, sub0, _) = inks(p, n);
    let sub = opt_col(p, n.o, "accentColor", sub0);
    let blur = (px1 * 0.18).max(3.0);
    p.text_shadow(pm, &t1, 0.0, h * 0.64 + d1, px1, text, k, 0.55, 2.0, blur);
    p.text_shadow(pm, &t2, 0.0, h * 0.64 + a2, px2, sub, k, 0.55, 2.0, blur);
}

// ── the stretched clock ──

/// an SVG arc (rx = ry = r, small) from `a` to `b`, as short lines
fn arc(pb: &mut PathBuilder, a: (f32, f32), b: (f32, f32), r: f32, ccw: bool) {
    let (mx, my) = ((a.0 - b.0) / 2.0, (a.1 - b.1) / 2.0);
    let d2 = mx * mx + my * my;
    let r = r.max(d2.sqrt());
    let f = ((r * r - d2) / d2.max(1e-6)).max(0.0).sqrt() * if !ccw { 1.0 } else { -1.0 };
    // (the centre, for sweep = !ccw and the small arc)
    let (cxp, cyp) = (f * my, -f * mx);
    let (cx, cy) = (cxp + (a.0 + b.0) / 2.0, cyp + (a.1 + b.1) / 2.0);
    let t0 = (a.1 - cy).atan2(a.0 - cx);
    let mut t1 = (b.1 - cy).atan2(b.0 - cx);
    if !ccw { while t1 < t0 { t1 += std::f32::consts::TAU; } } else { while t1 > t0 { t1 -= std::f32::consts::TAU; } }
    let n = 24;
    for i in 1..=n {
        let t = t0 + (t1 - t0) * i as f32 / n as f32;
        pb.line_to(cx + r * t.cos(), cy + r * t.sin());
    }
}

#[allow(unused_assignments)]
fn digit_path(d: char, ox: f32, oy: f32, w: f32, h: f32, pen: f32) -> Option<tiny_skia::Path> {
    let (l, r, t, b) = (ox + pen / 2.0, ox + w - pen / 2.0, oy + pen / 2.0, oy + h - pen / 2.0);
    let m = oy + h / 2.0;
    let rad = (r - l) / 2.0;
    let mut pb = PathBuilder::new();
    let mut at = (0.0f32, 0.0f32);
    macro_rules! go { ($x:expr, $y:expr) => {{ let (x, y) = ($x, $y); pb.move_to(x, y); at = (x, y); }} }
    macro_rules! line { ($x:expr, $y:expr) => {{ let (x, y) = ($x, $y); pb.line_to(x, y); at = (x, y); }} }
    macro_rules! across { ($x:expr) => {{ let x = $x; pb.line_to(x, at.1); at = (x, at.1); }} }
    macro_rules! down { ($y:expr) => {{ let y = $y; pb.line_to(at.0, y); at = (at.0, y); }} }
    macro_rules! bend { ($x:expr, $y:expr, $ccw:expr) => {{ let (x, y) = ($x, $y); arc(&mut pb, at, (x, y), rad, $ccw); at = (x, y); }} }
    let belly = m + h * 0.04;
    let capsule = |pb: &mut PathBuilder, x0: f32, y0: f32, x1: f32, y1: f32| {
        pb.move_to(x0 + rad, y0); pb.line_to(x1 - rad, y0); arc(pb, (x1 - rad, y0), (x1, y0 + rad), rad, false);
        pb.line_to(x1, y1 - rad); arc(pb, (x1, y1 - rad), (x1 - rad, y1), rad, false);
        pb.line_to(x0 + rad, y1); arc(pb, (x0 + rad, y1), (x0, y1 - rad), rad, false);
        pb.line_to(x0, y0 + rad); arc(pb, (x0, y0 + rad), (x0 + rad, y0), rad, false); pb.close();
    };
    match d {
        '0' => capsule(&mut pb, l, t, r, b),
        '1' => { go!(l, t + rad); line!(r, t); down!(b); }
        '2' => { let pull = (b - t - rad) * 0.45; go!(l, t + rad); bend!(r, t + rad, false); pb.cubic_to(r, t + rad + pull, l, b - pull, l, b); at = (l, b); across!(r); }
        '3' => { go!(l, t + rad); bend!(r, t + rad, false); down!(m - rad); bend!(r - rad, m, false); across!(l + rad * 0.3); go!(r - rad, m); bend!(r, m + rad, false); down!(b - rad); bend!(l, b - rad, false); }
        '4' => { let stem = l + (r - l) * 0.68; go!(stem, b); down!(t); line!(l, t + (b - t) * 0.7); across!(r); }
        '5' => { go!(r, t); across!(l); down!(belly); across!(r - rad); bend!(r, belly + rad, false); down!(b - rad); bend!(r - rad, b, false); across!(l); }
        '6' | '9' => { go!(r, t); across!(l + rad); bend!(l, t + rad, true); down!(b - rad); bend!(l + rad, b, true); across!(r - rad);
                       bend!(r, b - rad, true); down!(belly + rad); bend!(r - rad, belly, true); across!(l); }
        '7' => { go!(l, t); across!(r); line!(l + (r - l) * 0.3, b - rad * 0.6); down!(b); }
        '8' => { capsule(&mut pb, l, t, r, m); capsule(&mut pb, l, m, r, b); }
        _ => return None,
    }
    let _ = at;
    pb.finish()
}

pub fn stretched(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, n: &Now, main: Color, accent: Color) {
    let tall = (h * 0.94).max(1.0);
    let dw = (tall * 0.32).min(w * 0.94 / 4.88).max(1.0);
    // (Line thickness: % of a digit's width, 24 as it always was)
    let pen = dw * (opt_num(n.o, "penWidth", 24.0).clamp(8.0, 40.0) as f32 / 100.0);
    let gap = dw * 0.12;
    let shown = format!("{:02}:{:02}", n.hms.0, n.hms.1);
    let total = 4.0 * dw + 0.4 * dw + 4.0 * gap;
    let (mut x, y) = ((w - total) / 2.0, (h - tall) / 2.0);
    // (as solid as its colour: Opacity is the widget's own setting. It was 85 % at most, see-through
    // at full Opacity)
    let solid = |c: Color| c;
    // (Colouring: one colour, each digit its own, or a gradient over it all (drawn white, tinted
    // after); the colon in the accent colour when one is picked)
    let mode = opt_str(n.o, "colorMode", "solid");
    let grad = mode == "gradient";
    let ink = if grad { solid(Color::WHITE) } else { solid(main) };
    let dots = if grad { ink } else if n.o["accentColor"].as_str().is_some_and(|v| !v.is_empty()) { solid(accent) } else { ink };
    let mut digit = 0;
    for (i, ch) in shown.chars().enumerate() {
        if i == 2 {
            let sw = dw * 0.4;
            for f in [0.35, 0.65] { circle(pm, x + sw / 2.0, y + tall * f, pen * 0.55, dots); }
            x += sw + gap;
            continue;
        }
        // (a 9 is a 6 upside down)
        let shape = |ch: char, dy: f32| -> Option<tiny_skia::Path> {
            let (d, flip) = if ch == '9' { ('6', true) } else { (ch, false) };
            let path = digit_path(d, x, y + dy, dw, tall, pen)?;
            Some(if flip { path.clone().transform(Transform::from_rotate_at(180.0, x + dw / 2.0, y + dy + tall / 2.0)).unwrap_or(path) } else { path })
        };
        digit += 1;
        let col = if mode == "digits" { solid(opt_col(p, n.o, &format!("digit{digit}"), main)) } else { ink };
        // (changing: the old digit fades out rising a little, the new one fades in)
        match crate::digitfade::step(0, i, ch) {
            None => if let Some(path) = shape(ch, 0.0) { stroke(pm, &path, col, pen); },
            Some((was, u)) => {
                let (oa, lift, na, drop) = crate::digitfade::fade(u);
                if oa > 0.0 { if let Some(path) = shape(was, -crate::digitfade::way(lift, tall * 0.35, y - 1.0)) { stroke(pm, &path, alpha(col, oa), pen); } }
                if na > 0.0 { if let Some(path) = shape(ch, crate::digitfade::way(drop, tall * 0.35, y - 1.0)) { stroke(pm, &path, alpha(col, na), pen); } }
            }
        }
        x += dw + gap;
    }
    if grad { crate::wfaces::tint(p, pm, n); }
}

// ── Lumen ──

fn lighter(col: (u8, u8, u8), k: f32) -> (f32, f32, f32) {
    // (Qt's lighter/darker: the HSV value times k)
    let (r, g, b) = (col.0 as f32 / 255.0, col.1 as f32 / 255.0, col.2 as f32 / 255.0);
    let v = r.max(g).max(b);
    if v <= 0.0 { return (0.0, 0.0, 0.0); }
    let nv = (v * k).min(1.0);
    (r / v * nv, g / v * nv, b / v * nv)
}

struct LumenPx { i: u32, dist: f32, hour: u8, shape: f32, col: (f32, f32, f32) }
/// one pixel of the lumen disc's edge, its hour lit `lit` (0 at rest), written whole when it shows
#[inline]
fn lumen_edge_px(data: &mut [u8], e: &LumenPx, base: f32, swell: f32, rim_w: f32, lit: f32) {
    let r = base + swell * (0.28 + 0.72 * lit) * e.shape;
    let fa = (r - e.dist + 0.5).clamp(0.0, 1.0);
    let ra = (rim_w * 0.5 - (e.dist - r).abs() + 0.5).clamp(0.0, 1.0) * 0.12;
    let oa = ra + fa * (1.0 - ra);
    if oa <= 0.0 { return; }
    let col = e.col;
    let pre = (ra + col.0 * fa * (1.0 - ra), ra + col.1 * fa * (1.0 - ra), ra + col.2 * fa * (1.0 - ra));
    let i = e.i as usize;
    // (the buffer is B, G, R, A)
    data[i] = (pre.2 * 255.0) as u8; data[i + 1] = (pre.1 * 255.0) as u8; data[i + 2] = (pre.0 * 255.0) as u8; data[i + 3] = (oa * 255.0) as u8;
}

/// (spans: each row's run of the inside, as (first byte, last byte), copied whole)
/// (inside: the disc with its edge at rest (no hand near any hour) already in; edge: its pixels by
/// hour, `by_hour[h]` the range of hour h's, so only the hours a hand lights are worked out again)
struct LumenCache { key: String, inside: Vec<u8>, spans: Vec<(usize, usize)>, edge: Vec<LumenPx>, by_hour: [(u32, u32); 12] }
thread_local! { static LUMEN: std::cell::RefCell<Option<LumenCache>> = const { std::cell::RefCell::new(None) }; }

/// the second hand's second, with its part gone: `ss` the clock's second (from time(), which can
/// still say the last second a few ms into the next), `now_s` and `part` the precise clock's. A
/// second ahead is taken as the new one going on (before, the part was dropped then and the hand
/// jumped back almost a whole second for a frame: a twitch every second or two)
fn sweep_sec(ss: u32, now_s: u32, part: f32) -> f32 {
    if now_s == ss { ss as f32 + part }
    else if now_s == (ss + 1) % 60 { ss as f32 + 1.0 + part }
    else { ss as f32 }
}

pub fn lumen(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, n: &Now) {
    let side = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (hh, mm, ss) = n.hms;
    // (the second hand sweeps: the part of the second gone, from the clock, when it's the same
    // second this was asked for; a test's fixed time has none)
    // (its Seconds hand off: no hand, no light from it, hands still between minutes (#478))
    let secs_on = opt_on(n.o, "showSeconds", true);
    let sec = if !secs_on { 0.0 } else if SWEEP.load(std::sync::atomic::Ordering::Relaxed) {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(ss as f32, |d| sweep_sec(ss, (d.as_secs() % 60) as u32, d.subsec_micros() as f32 / 1e6))
    } else { ss as f32 };
    let hour_deg = (hh % 12) as f32 * 30.0 + mm as f32 / 2.0 + sec / 120.0;
    let minute_deg = mm as f32 * 6.0 + sec / 10.0;
    let second_deg = sec * 6.0;
    let light = |hand: f32, mark: f32, reach: f32| { let off = ((hand - mark) % 360.0 + 360.0) % 360.0; let gap = off.min(360.0 - off); if gap >= reach { 0.0 } else { (gap / reach * std::f32::consts::FRAC_PI_2).cos().powi(2) } };
    let lights: Vec<(f32, f32, f32)> = (0..12).map(|k| { let m = k as f32 * 30.0; (light(hour_deg, m, 45.0), light(minute_deg, m, 40.0), if secs_on { light(second_deg, m, 32.0) * 0.85 } else { 0.0 }) }).collect();
    let lit: Vec<f32> = lights.iter().map(|l| l.0.max(l.1).max(l.2)).collect();
    // (its Main colour: the hour and minute hands and the dial's shade (a deep tone of it, blue
    // first as the dial's tones are kept); the
    // Accent: the seconds. Neither was used: the clock stayed the theme's whatever they were)
    let has = |key: &str| n.o[key].as_str().is_some_and(|v| !v.is_empty());
    let (main, accent, _) = inks(p, n);
    let dial = if has("mainColor") { let t = |v: f32| ((v * 0.34 + 0.04) * 255.0) as u8; (t(main.blue()), t(main.green()), t(main.red())) } else { p.colors.roles.get("primary_container").copied().unwrap_or((100, 100, 100)) };
    let (il, ik, id) = (lighter(dial, 1.16), lighter(dial, 1.0), lighter(dial, 1.0 / 1.1));
    // the disc (lumendial.frag, pixel for pixel)
    let base = side * 0.435;
    let swell = side * 0.042;
    let (lx, ly) = (-side * 0.16, -side * 0.2);
    let rim_w = (side * 0.0035).max(1.0);
    let big_r = base + swell;
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    // (what doesn't move is worked out once and kept: the disc's inside, the same every second,
    // and for each pixel of its edge, where the swells move, its distance, hour, swell shape and
    // shade. A second's drawing is the inside copied and the edge's few pixels: from 10 ms to under 1)
    let key = format!("{pw}x{ph} {side} {il:?} {ik:?} {id:?}");
    LUMEN.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|c| c.key != key) {
            let mut inside = vec![0u8; (pw * ph * 4) as usize];
            let mut edge = Vec::new();
            let (y0, y1) = (((cy - big_r - 2.0) as i32).max(0), ((cy + big_r + 2.0) as i32).min(ph));
            let (x0, x1) = (((cx - big_r - 2.0) as i32).max(0), ((cx + big_r + 2.0) as i32).min(pw));
            for py in y0..y1 {
                for px in x0..x1 {
                    let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist > big_r + 1.5 { continue; }
                    let mut deg = dx.atan2(-dy).to_degrees();
                    if deg < 0.0 { deg += 360.0; }
                    let hour = ((deg / 30.0 + 0.5).floor() as i32).rem_euclid(12) as u8;
                    let mut off = (deg - hour as f32 * 30.0).abs();
                    off = off.min(360.0 - off);
                    let shape = (1.0 + (off / 15.0 * std::f32::consts::PI).cos()) * 0.5;
                    let (ddx, ddy) = (dx - lx, dy - ly);
                    let a = lx * lx + ly * ly - big_r * big_r;
                    let b = 2.0 * (ddx * lx + ddy * ly);
                    let cc = ddx * ddx + ddy * ddy;
                    let disc = (b * b - 4.0 * a * cc).max(0.0);
                    let t = ((-b - disc.sqrt()) / (2.0 * a)).clamp(0.0, 1.0);
                    let mix = |p: (f32, f32, f32), q: (f32, f32, f32), k: f32| (p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k, p.2 + (q.2 - p.2) * k);
                    let col = if t < 0.6 { mix(il, ik, t / 0.6) } else { mix(ik, id, (t - 0.6) / 0.4) };
                    let i = ((py * pw + px) * 4) as usize;
                    // (the smallest the edge gets is base; anything a pixel and a rim inside is solid)
                    if dist < base - rim_w - 1.0 {
                        inside[i] = (col.2 * 255.0) as u8; inside[i + 1] = (col.1 * 255.0) as u8; inside[i + 2] = (col.0 * 255.0) as u8; inside[i + 3] = 255;
                    } else {
                        edge.push(LumenPx { i: i as u32, dist, hour, shape, col });
                    }
                }
            }
            // (the edge at rest baked in: a frame then works out only the hours a hand is near)
            edge.sort_by_key(|e| e.hour);
            let mut by_hour = [(0u32, 0u32); 12];
            for h in 0..12u8 {
                let a = edge.partition_point(|e| e.hour < h) as u32;
                let b = edge.partition_point(|e| e.hour <= h) as u32;
                by_hour[h as usize] = (a, b);
            }
            for e in &edge { lumen_edge_px(&mut inside, e, base, swell, rim_w, 0.0); }
            // (each row's inside is one run from its first opaque pixel to its last: the disc)
            let row = (pw * 4) as usize;
            let spans = inside.chunks_exact(row).enumerate().filter_map(|(y, r)| {
                let first = r.chunks_exact(4).position(|px| px[3] != 0)?;
                let last = r.chunks_exact(4).rposition(|px| px[3] != 0)?;
                Some((y * row + first * 4, y * row + last * 4 + 4))
            }).collect();
            *cache = Some(LumenCache { key: key.clone(), inside, spans, edge, by_hour });
        }
        let Some(c) = cache.as_ref() else { return };
        let data = pm.data_mut();
        if c.inside.len() == data.len() {
            // (laid over what's there: the inside is opaque, a run a row, copied whole (pixel by
            // pixel it was most of a frame's time))
            for &(a, b) in &c.spans { data[a..b].copy_from_slice(&c.inside[a..b]); }
        }
        // (a hand's swell only grows the edge out from rest: every pixel it covers is worked out
        // and written, and one it doesn't reach was clear at rest too)
        if c.inside.len() == data.len() {
            for (h, &(a, b)) in c.by_hour.iter().enumerate() {
                if lit[h] <= 0.0 { continue; }
                for e in &c.edge[a as usize..b as usize] { lumen_edge_px(data, e, base, swell, rim_w, lit[h]); }
            }
        }
    });
    let hour_ink = if has("mainColor") { main } else { rgb(p, "secondary", (255, 255, 255), 1.0) };
    let minute_ink = if has("mainColor") { crate::draw::lerp(main, c(255, 255, 255, 255), 0.25) } else { rgb(p, "primary", (208, 208, 208), 1.0) };
    let second_ink = if has("accentColor") { accent } else { rgb(p, "tertiary", (192, 192, 192), 1.0) };
    let figure = if has("mainColor") { crate::draw::lerp(main, c(255, 255, 255, 255), 0.5) } else { rgb(p, "on_primary_container", (0, 0, 0), 1.0) };
    // the hour marks: a dot, or (near a hand) a lit circle with the number
    for k in 0..12 {
        let hour = k + 1;
        let deg = (hour % 12) as f32 * 30.0;
        let (fh, fm, fs) = lights[hour % 12];
        let glow = fh.max(fm).max(fs);
        let hand = if fs >= fh && fs >= fm { second_ink } else if fm >= fh { minute_ink } else { hour_ink };
        let out = side * (0.382 + 0.028 * glow);
        let (mx, my) = (cx + out * deg.to_radians().sin(), cy - out * deg.to_radians().cos());
        let dot = side * if hour % 3 == 0 { 0.016 } else { 0.011 };
        circle(pm, mx, my, dot / 2.0, alpha(figure, (1.0 - glow) * 0.3));
        if glow > 0.001 {
            circle(pm, mx, my, side * 0.11 * 0.92 / 2.0, alpha(hand, glow * 0.24));
            let t = hour.to_string();
            let px = side * 0.054;
            // (the widget's Font when one's set, as the other clocks: it was always the look's own (#124))
            let fk = crate::wfaces::font(p, n, 3);
            let tw = p.width_k(&t, px, fk);
            let ink = if glow > 0.5 { figure } else { hand };
            p.text_k(pm, &t, mx - tw / 2.0, my, px, alpha(ink, glow), fk);
        }
    }
    // the hands
    let arm = |pm: &mut PixmapMut, deg: f32, reach: f32, thick: f32, back: f32, ink: Color| {
        let (sx, sy) = (deg.to_radians().sin(), -deg.to_radians().cos());
        let mut pb = PathBuilder::new();
        pb.move_to(cx - sx * (back - thick / 2.0).max(0.0), cy - sy * (back - thick / 2.0).max(0.0));
        pb.line_to(cx + sx * (reach - thick / 2.0), cy + sy * (reach - thick / 2.0));
        if let Some(path) = pb.finish() { stroke(pm, &path, ink, thick); }
    };
    arm(pm, hour_deg, side * 0.22, side * 0.06, side * 0.03, hour_ink);
    arm(pm, minute_deg, side * 0.32, side * 0.042, side * 0.021, minute_ink);
    if secs_on { arm(pm, second_deg, side * 0.37, (side * 0.014).max(2.0), side * 0.07, second_ink); }
    circle(pm, cx, cy, side * 0.085 / 2.0, second_ink);
    let (d0, d1, d2) = id;
    circle(pm, cx, cy, side * 0.085 * 0.4 / 2.0, c((d0 * 255.0) as u8, (d1 * 255.0) as u8, (d2 * 255.0) as u8, 255));
}

// ── screen time ──

pub struct Day { pub label: char, pub secs: u64, pub today: bool, pub future: bool }
pub struct Well { pub total: u64, pub yesterday: u64, pub top: Vec<(String, String, u64)>, pub week: Vec<Day>, pub goal: u64 }

pub fn fmt(s: u64) -> String { let (h, m) = (s / 3600, s % 3600 / 60); if h > 0 { format!("{h} h {m} min") } else if m > 0 || s == 0 { format!("{m} min") } else { "<1 min".into() } }
pub fn fmt_short(s: u64) -> String { let (h, m) = (s / 3600, s % 3600 / 60); if h > 0 { if m > 0 { format!("{h}h {m}m") } else { format!("{h}h") } } else { format!("{m}m") } }

#[allow(clippy::too_many_arguments)]
pub fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &Well, n: &Now, icons: &mut dyn FnMut(&str, u32) -> Option<Pixmap>) {
    let (main, accent, sub) = inks(p, n);
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(26.0));
    // (what it shows: so many of the busiest apps, against yesterday, the week's little bars)
    let apps = opt_num(n.o, "apps", 3.0).clamp(0.0, 5.0) as usize;
    let top: Vec<&(String, String, u64)> = d.top.iter().take(apps).collect();
    let (show_diff, show_week) = (opt_on(n.o, "showDiff", true), opt_on(n.o, "showWeek", true));
    let goal = d.goal > 0 && opt_on(n.o, "showGoal", true);
    let dh = 150.0 + (top.len().max(1) as f32) * 30.0 - 30.0 + if goal { 30.0 } else { 0.0 };
    let k = (w / 340.0).min(h / dh);
    let iw = w / k;
    let (x0, mut y) = (18.0, 16.0);
    let cw = iw - 36.0;
    // the heading
    p.text(pm, &icon("self_improvement").to_string(), x0 * k, (y + 8.0) * k, 16.0 * k, accent, true);
    p.text_k(pm, "Screen time today", (x0 + 22.0) * k, (y + 8.0) * k, 12.0 * k, sub, 5);
    y += 16.0 + 8.0;
    // the total, and how it compares with yesterday
    let tot = fmt(d.total);
    let (a34, _) = p.metrics(34.0 * k, 3);
    let line = 34.0 * 1.32;
    p.text_at(pm, &tot, x0 * k, y * k + a34, 34.0 * k, main, 3);
    if d.yesterday > 0 && show_diff {
        let diff = d.total as i64 - d.yesterday as i64;
        let dt = if diff.unsigned_abs() < 60 { "Same as yesterday".to_string() } else { format!("{}{} than yesterday", fmt_short(diff.unsigned_abs()), if diff > 0 { " more" } else { " less" }) };
        let tx = x0 + p.width_k(&tot, 34.0, 3) + 10.0;
        let mid = y + line - 6.0 - 7.0;
        p.text(pm, &icon(if diff > 0 { "trending_up" } else { "trending_down" }).to_string(), tx * k, mid * k, 13.0 * k, sub, true);
        // (shortened to fit: it ran off the card's right edge)
        let dt = p.fit(&dt, 10.0 * k, 0, (iw - x0 - tx - 16.0).max(0.0) * k);
        p.text(pm, &dt, (tx + 16.0) * k, mid * k, 10.0 * k, sub, false);
    }
    y += line + 8.0;
    // the goal: a bar to it (red past it), and how far off it is (WellbeingCard's; its room was
    // kept in the height, the bar itself wasn't drawn)
    if goal {
        let part = (d.total as f32 / d.goal as f32).min(1.0);
        let col = if d.total > d.goal { rgb(p, "error", (255, 120, 110), 1.0) } else { accent };
        if crate::draw::look().wavy { crate::cc::wavy_bar(pm, x0, y + 3.5, cw, part, k, 7.0, col, alpha(p.colors.text, 0.2)); }
        else {
            let r = if crate::draw::look().square { 0.0 } else { 3.5 * k };
            Painter::pill(pm, x0 * k, y * k, cw * k, 7.0 * k, r, alpha(p.colors.text, 0.12));
            Painter::pill(pm, x0 * k, y * k, (cw * part).max(7.0) * k, 7.0 * k, r, col);
        }
        let t = if d.total > d.goal { crate::i18n::trf("Over your {} goal by {}", &[&(fmt_short(d.goal)), &(fmt_short(d.total - d.goal))]) } else { format!("{} left of your {} goal", fmt_short(d.goal - d.total), fmt_short(d.goal)) };
        p.text(pm, &t, x0 * k, (y + 16.0) * k, 10.0 * k, sub, false);
        y += 22.0 + 8.0;
    }
    // the apps used most: icon, name, time, a line as long as their share
    for (name, ic, secs) in top.iter().copied() {
        let mid = y + 11.0;
        if let Some(px) = icons(ic, (16.0 * k).round() as u32) {
            crate::draw::blit_over(pm, &px, (x0 * k) as i32, ((mid - 8.0) * k) as i32, None);
        }
        let t = fmt_short(*secs);
        let tw = p.width_k(&t, 11.0, 3);
        p.text_k(pm, &t, (x0 + cw - tw) * k, mid * k, 11.0 * k, sub, 3);
        let nm = shorten(p, name, 12.0 * k, 0, (cw - 23.0 - tw - 8.0) * k);
        p.text(pm, &nm, (x0 + 23.0) * k, mid * k, 12.0 * k, main, false);
        let bw = (cw - 23.0) * *secs as f32 / d.total.max(1) as f32;
        Painter::pill(pm, (x0 + 23.0) * k, (y + 20.0) * k, (bw * k).max(1.0), 2.0 * k, k, alpha(accent, 0.6));
        y += 22.0 + 8.0;
    }
    if top.is_empty() && apps > 0 { p.text(pm, "Nothing yet today", x0 * k, (y + 8.0) * k, 11.0 * k, sub, false); }
    if !show_week { return; }
    // the week: a bar a day
    let wmax = d.week.iter().map(|x| x.secs).max().unwrap_or(0).max(d.goal).max(1);
    let mut bx = iw - 18.0 - (7.0 * 9.0 + 6.0 * 4.0);
    for day in &d.week {
        let bh = (24.0 * day.secs as f32 / wmax as f32).max(2.0);
        let col = if day.today { accent } else { alpha(main, if day.future { 0.08 } else { 0.3 }) };
        Painter::pill(pm, bx * k, (14.0 + 24.0 - bh) * k, 9.0 * k, bh * k, (4.5 * k).min(bh * k / 2.0), col);
        let t = day.label.to_string();
        let tw = p.width_k(&t, 8.0 * k, 3);
        p.text_k(pm, &t, bx * k + (9.0 * k - tw) / 2.0, (14.0 + 24.0 + 2.0 + 5.5) * k, 8.0 * k, if day.today { main } else { sub }, 3);
        bx += 9.0 + 4.0;
    }
}

// ── your card ──

pub fn user(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    let mut out = Vec::new();
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed(24.0));
    let k = (w / 280.0).min(h / 150.0);
    let (iw, ih) = (w / k, h / k);
    let control = rgb(p, "surface_container_highest", (42, 42, 42), 0.85);
    let high = rgb(p, "surface_container_high", (26, 26, 26), 0.85);
    let (text, accent) = (p.colors.text, p.colors.accent);
    let sub = rgb(p, "on_surface_variant", (160, 160, 160), 1.0);
    let small = 8.0;
    // the top row: your picture, then two buttons (you → settings, Lock)
    let row_h = ih - 20.0 - 8.0 - 36.0;
    let ay = 10.0 + (row_h - 70.0) / 2.0;
    match n.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, PathBuilder::from_circle((10.0 + 35.0) * k, (ay + 35.0) * k, 35.0 * k)) { m.fill_path(&path, FillRule::Winding, true, Transform::identity()); }
            let sc = 70.0 * k / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(sc, 0.0, 0.0, sc, 10.0 * k, ay * k), mask.as_ref());
        }
        None => {
            circle(pm, 45.0 * k, (ay + 35.0) * k, 35.0 * k, control);
            p.text(pm, &icon("person").to_string(), (45.0 - 17.0) * k, (ay + 35.0) * k, 34.0 * k, text, true);
        }
    }
    let bx = 10.0 + 70.0 + 10.0;
    let bw = iw - 10.0 - bx;
    let by0 = 10.0 + (row_h - 70.0) / 2.0;
    for (i, (ic, label, ink, id)) in [("person", n.user, text, SETTINGS), ("lock", "Lock", accent, LOCK)].into_iter().enumerate() {
        let by = by0 + i as f32 * 38.0;
        let hov = n.hover == Some(id);
        Painter::pill(pm, bx * k, by * k, bw * k, 32.0 * k, small * k, if hov { high } else { control });
        p.text_k(pm, &icon(ic).to_string(), (bx + 10.0) * k, (by + 16.0) * k, 15.0 * k, ink, 6);
        let t = shorten(p, label, 12.0 * k, 3, (bw - 43.0) * k);
        p.text_k(pm, &t, (bx + 33.0) * k, (by + 16.0) * k, 12.0 * k, ink, 3);
        out.push((bx * k / s, by * k / s, bw * k / s, 32.0 * k / s, id));
    }
    // the power row (sleep, restart, off: hold to do it in the shell; shown here)
    let ry = ih - 10.0 - 36.0;
    let room = iw - 20.0 - 12.0;
    let mut x = 10.0;
    // (held a whole second it happens: it fills from the left in its colour, flashes, and the
    // goodbye plays; let go sooner, it drains and nothing happens)
    for (ic, part, id, fillc) in [("bedtime", 1.0, SLEEP, (0x89, 0xb4, 0xfa)), ("restart_alt", 2.0, REBOOT, (0xfa, 0xb3, 0x87)), ("power_settings_new", 3.0, OFF, (0xf3, 0x8b, 0xa8))] {
        let bw = room * part / 6.0;
        let hov = n.hover == Some(id);
        let (level, flash) = n.hold.filter(|h| h.0 == id).map_or((0.0, 0.0), |h| (h.1, h.2));
        // (pointed at a little bigger, pressed a little smaller)
        let sc = if level > 0.0 && flash == 0.0 { 0.98 - 0.01 * part } else if hov { 1.02 } else { 1.0 };
        let (bx, byy, bww, bhh) = (x + bw * (1.0 - sc) / 2.0, ry + 36.0 * (1.0 - sc) / 2.0, bw * sc, 36.0 * sc);
        Painter::pill(pm, bx * k, byy * k, bww * k, bhh * k, small * k, alpha(if hov { high } else { control }, 0.85));
        let iw_ = 16.0;
        p.text(pm, &icon(ic).to_string(), (x + bw / 2.0 - iw_ / 2.0) * k, (ry + 18.0) * k, iw_ * k, if hov { text } else { sub }, true);
        if level > 0.001 {
            // (the fill, and the icon dark where it's filled: drawn on a layer cut to the fill)
            if let Some(mut layer) = tiny_skia::Pixmap::new(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                Painter::pill(&mut lm, bx * k, byy * k, bww * k, bhh * k, small * k, crate::draw::c(fillc.0, fillc.1, fillc.2, 255));
                p.text(&mut lm, &icon(ic).to_string(), (x + bw / 2.0 - iw_ / 2.0) * k, (ry + 18.0) * k, iw_ * k, crate::draw::c(0x15, 0x16, 0x1a, 255), true);
                crate::draw::blit_clip(pm, &layer, bx * k, byy * k, (bww * level).max(0.5) * k, bhh * k);
            }
        }
        if flash > 0.0 { Painter::pill(pm, bx * k, byy * k, bww * k, bhh * k, small * k, alpha(Color::WHITE, 0.6 * flash)); }
        out.push((x * k / s, ry * k / s, bw * k / s, 36.0 * k / s, id));
        x += bw + 6.0;
    }
    out
}

// ── media: the record ──

pub fn record(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    let o = n.o;
    let half = w.min(h) / 2.0;
    let disc_r = half * (opt_num(o, "discSize", 78.0) as f32 / 100.0).clamp(0.4, 0.95);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let text = p.colors.text;
    let accent = p.colors.accent;
    let on_air = !n.media.title.is_empty();
    let has_art = n.art.is_some() && on_air && opt_on(o, "showCover", true);
    // (how far it's turned: the shell's own turning (15° a second while a song plays) at this
    // record's speed, the way it goes)
    let turn = {
        let base = f64::from_bits(SPIN.load(std::sync::atomic::Ordering::Relaxed));
        let way = if opt_str(o, "spinDir", "cw") == "ccw" { -1.0 } else { 1.0 };
        let k = opt_num(o, "spinSpeed", 1.0).clamp(0.0, 40.0) * way;
        // (the song started over: wound back, a turn whatever its speed; one set to stand stands)
        let back = if k == 0.0 { 0.0 } else { crate::songline::wound(crate::songline::Of::Shell) * 360.0 * way };
        (base * k - back).rem_euclid(360.0) as f32
    };
    // ── the sound around it: its levels as bars, dots or a wave (short at rest) ──
    let style = opt_str(o, "ringStyle", "bars");
    let bands = n.levels;
    if style != "none" {
        let count = (opt_num(o, "ringBars", 64.0) as usize).clamp(8, 256);
        let r_in = disc_r + opt_num(o, "ringGap", 0.0) as f32 * s;
        let reach = (half - r_in).max(1.0);
        let room = (reach * 0.92 * opt_num(o, "heightScale", 1.0) as f32).min(reach);
        let rest = (opt_num(o, "restHeight", 3.0) as f32 * s).min(reach);
        let mirror = opt_on(o, "ringMirror", true);
        let live = !bands.is_empty() && (n.media.playing || opt_on(o, "ringAlways", false) || crate::cava::sinking());
        let start = match opt_str(o, "ringStart", "top") { "right" => 90.0, "bottom" => 180.0, "left" => 270.0, _ => 0.0 } + if opt_on(o, "ringTurns", false) { turn } else { 0.0 };
        let dim = opt_on(o, "dynamicOpacity", true);
        // (its colours: its own, the loud parts blending into the second; unset, from the text's to the accent)
        let own = o["barColor"].as_str().is_some_and(|v| !v.is_empty());
        let (c1, c2) = (opt_col(p, o, "barColor", text), opt_col(p, o, "barColor2", if own { opt_col(p, o, "barColor", text) } else { accent }));
        let ink = |level: f32| {
            let k = if own { level } else { 0.45 + 0.4 * level };
            Color::from_rgba(c1.red() + (c2.red() - c1.red()) * k, c1.green() + (c2.green() - c1.green()) * k, c1.blue() + (c2.blue() - c1.blue()) * k, if dim { 0.4 + 0.6 * level } else { 1.0 }).unwrap_or(c1)
        };
        let level_at = |i: usize| -> f32 {
            if !live { return 0.0; }
            // (folded so both halves mirror, or once all the way round)
            let f = if mirror { i.min(count - 1 - i) as f32 / (count as f32 / 2.0) } else { i as f32 / count as f32 };
            bands[((f * bands.len() as f32) as usize).min(bands.len() - 1)].clamp(0.0, 1.0)
        };
        let dir = |i: f32| { let a = (start + i * 360.0 / count as f32).to_radians(); (a.sin(), -a.cos()) };
        let tip = |level: f32| r_in + (level.powf(1.08) * room).max(rest);
        if style == "wave" {
            // (one line through every level's tip, closed and smooth; what's inside it filled, the
            // room between it and the record left clear)
            let pts: Vec<(f32, f32)> = (0..count).map(|i| { let (sx, sy) = dir(i as f32); let r = tip(level_at(i)); (cx + sx * r, cy + sy * r) }).collect();
            let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let mut pb = PathBuilder::new();
            let m0 = mid(pts[count - 1], pts[0]);
            pb.move_to(m0.0, m0.1);
            for i in 0..count { let m = mid(pts[i], pts[(i + 1) % count]); pb.quad_to(pts[i].0, pts[i].1, m.0, m.1); }
            pb.close();
            let loud = if live { bands.iter().sum::<f32>() / bands.len().max(1) as f32 } else { 0.0 };
            let col = ink(loud.clamp(0.0, 1.0));
            if let Some(line) = pb.clone().finish() {
                let fill = opt_num(o, "fillOpacity", 0.6) as f32;
                if fill > 0.003 {
                    pb.push_circle(cx, cy, r_in);
                    if let Some(path) = pb.finish() {
                        let mut paint = Paint::default();
                        paint.set_color(alpha(col, fill.clamp(0.0, 1.0)));
                        paint.anti_alias = true;
                        pm.fill_path(&path, &paint, FillRule::EvenOdd, Transform::identity(), None);
                    }
                }
                let mut paint = Paint::default();
                paint.set_color(col);
                paint.anti_alias = true;
                pm.stroke_path(&line, &paint, &Stroke { width: 1.6 * s, ..Default::default() }, Transform::identity(), None);
            }
        } else {
            let bw = (std::f32::consts::TAU * r_in / count as f32 * opt_num(o, "ringWidth", 0.6) as f32).max(1.2);
            let dots = style == "dots";
            let cap = if opt_on(o, "ringRound", false) { LineCap::Round } else { LineCap::Butt };
            // (the ones of the same height-shade go in one path: 16 shades, so a frame draws a few
            // paths, not one for each)
            let mut shades: Vec<Option<PathBuilder>> = (0..17).map(|_| None).collect();
            for i in 0..count {
                let level = level_at(i);
                let (sx, sy) = dir(i as f32);
                let r1 = tip(level);
                let pb = shades[((level * 16.0).round() as usize).min(16)].get_or_insert_with(PathBuilder::new);
                if dots { pb.push_circle(cx + sx * r1, cy + sy * r1, (bw / 2.0).max(1.0)); }
                else { pb.move_to(cx + sx * r_in, cy + sy * r_in); pb.line_to(cx + sx * r1, cy + sy * r1); }
            }
            for (q, pb) in shades.into_iter().enumerate() {
                let Some(path) = pb.and_then(|pb| pb.finish()) else { continue };
                let mut paint = Paint::default();
                paint.set_color(ink(q as f32 / 16.0));
                paint.anti_alias = true;
                if dots { pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None); }
                else { pm.stroke_path(&path, &paint, &Stroke { width: bw, line_cap: cap, ..Default::default() }, Transform::identity(), None); }
            }
        }
    }
    let d = disc_r * 2.0;
    // the disc (its cover, round) and what lies on it (grooves, label) are drawn once and kept: a
    // frame of the turning record is the bars, the disc turned, the rest laid over
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    let (x0, y0) = ((cx - disc_r).round() as i32, (cy - disc_r).round() as i32);
    let layers = record_layers(p, n, disc_r, has_art, opt_on(o, "showGrooves", true), opt_on(o, "showLabel", true));
    if let (Some(cv), Some(tp)) = &*layers {
        // (turned only when it's moved half a degree, and kept whole, what lies on it laid in: most
        // frames only copy it. A song without a cover has only the note on it, which stays upright;
        // with the cover left off by choice the plain record turns all the same)
        let q = if n.art.is_some() && on_air && turn != 0.0 { ((turn * 2.0).round() / 2.0) % 360.0 } else { 0.0 };
        let stamp = std::rc::Rc::as_ptr(&layers) as usize;
        let whole = TURNED.with(|t| t.borrow().as_ref().filter(|k| k.0 == q && k.2 == stamp).map(|k| k.1.clone()));
        let whole = whole.or_else(|| {
            let mut out = Pixmap::new(cv.width(), cv.height())?;
            let r = cv.width() as f32 / 2.0;
            if q == 0.0 { out.data_mut().copy_from_slice(cv.data()); }
            else { out.draw_pixmap(0, 0, cv.as_ref(), &paint, Transform::from_rotate_at(q, r, r), None); }
            blit_over(&mut out.as_mut(), tp, 0, 0);
            let out = std::rc::Rc::new(out);
            TURNED.with(|t| *t.borrow_mut() = Some((q, out.clone(), stamp)));
            Some(out)
        });
        if let Some(v) = &whole { blit_over(pm, v, x0, y0); }
    }
    vec![((cx - disc_r) / s, (cy - disc_r) / s, d / s, d / s, PLAY)]
}

// ── media: the slim controls ──

pub(crate) fn stamp(sec: f64) -> String { let t = sec.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }

pub fn controls(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    let mut out = Vec::new();
    let (lw, lh) = (w / s, h / s);
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::themed((26.0f32).min(lh.min(120.0) / 2.0)));
    let gutter = (lh * 0.12).clamp(8.0, 20.0);
    let button = (lh * 0.4).clamp(24.0, 64.0);
    let time_px = (lh * 0.14).clamp(9.0, 18.0);
    let (main, accent, sub) = inks(p, n);
    // (on its own accent: black or white, whichever reads)
    let on_accent = if n.o["accentColor"].as_str().is_some_and(|v| !v.is_empty()) { if accent.blue() * 0.299 + accent.green() * 0.587 + accent.red() * 0.114 > 0.55 { crate::draw::c(0, 0, 0, 255) } else { crate::draw::c(255, 255, 255, 255) } } else { rgb(p, "on_primary", (0, 0, 0), 1.0) };
    let m = n.media;
    let has = !m.title.is_empty();
    let (l, r, t, b) = (gutter * 1.3, lw - gutter * 1.3, gutter * 0.8, lh - gutter * 0.6);
    let spacing = (gutter * 0.3).max(2.0);
    let tl_h = (time_px * 1.4).max(16.0);
    let tmid = t + tl_h / 2.0;
    let gone = if has { stamp(m.pos) } else { "-:--".into() };
    let to_go = if has && m.len > 0.0 { format!("-{}", stamp(m.len - m.pos)) } else { "-:--".into() };
    let gw = p.width_k(&gone, time_px * s, 3) / s;
    let tw = p.width_k(&to_go, time_px * s, 3) / s;
    p.text_k(pm, &gone, l * s, tmid * s, time_px * s, sub, 3);
    p.text_k(pm, &to_go, (r - tw) * s, tmid * s, time_px * s, sub, 3);
    // the seek line (flat when nothing plays) and its handle
    let ts = (time_px * 0.6).max(6.0);
    let (sx0, sx1) = (l + gw + ts, r - tw - ts);
    let sw = sx1 - sx0;
    let frac = if has && m.len > 0.0 { (m.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let lwid = (tl_h * 0.18).max(2.0);
    // (a song whose length the player doesn't tell, a stream, a video in a browser: no telling how
    // far along it is. The whole line runs as a wave while it plays, no knob; it stood at the
    // start with its knob before, as if nothing played)
    let endless = has && m.len <= 0.0;
    let x = if endless { sx1 } else { sx0 + sw * frac };
    // (how much of the string's way to rest is left: 1 while it plays)
    let slack = crate::songline::slack(crate::songline::Of::Shell);
    if !endless || slack < 1.0 {
        let mut pb = PathBuilder::new();
        pb.move_to(if endless { sx0 + lwid / 2.0 } else { (x + lwid * 2.0).min(sx1 - lwid / 2.0) } * s, tmid * s);
        pb.line_to((sx1 - lwid / 2.0) * s, tmid * s);
        if let Some(path) = pb.finish() { stroke(pm, &path, alpha(accent, 0.25), lwid * s); }
    }
    if x > sx0 + 1.0 && (!endless || slack > 0.0) {
        // (the part played: the song's string (songline), a wave while it plays)
        let len = x - sx0 - if endless { lwid / 2.0 } else { 0.0 };
        crate::songline::played(pm, crate::songline::Of::Shell, sx0 * s, tmid * s, len * s, tl_h * 0.22 * s, (tl_h * 0.6).max(4.0) * s, lwid * s, if endless { alpha(accent, 0.7 * slack) } else { accent });
    }
    if !endless {
        let (hw, hh) = ((tl_h * 0.45).max(6.0), (tl_h * 0.9).max(10.0));
        Painter::pill(pm, (x - hw / 2.0) * s, (tmid - hh / 2.0) * s, hw * s, hh * s, hw / 2.0 * s, accent);
        // (the line and a little round it: press or drag to go there, as the shell's WavySeek)
        if has && m.len > 0.0 { out.push((sx0, tmid - tl_h / 2.0 - 4.0, sw, tl_h + 8.0, SEEK)); }
    }
    // the buttons: repeat (left), previous / play / next (middle), the sound (right)
    let row_top = t + tl_h + spacing;
    let mid = (row_top + b) / 2.0;
    let disc = |p: &mut Painter, pm: &mut PixmapMut, x: f32, dw: f32, dh: f32, glyph: &str, part: f32, lead: bool, hov: bool, dim: f32| {
        let solid = !matches!(glyph, "repeat" | "repeat_one" | "volume_off" | "volume_down" | "volume_up");
        let col = if lead { accent } else if hov { alpha(main, 0.1) } else { Color::TRANSPARENT };
        if col.alpha() > 0.0 { Painter::pill(pm, x * s, (mid - dh / 2.0) * s, dw * s, dh * s, dh / 2.0 * s, col); }
        let gs = (button * part).round();
        p.text_k(pm, &icon(glyph).to_string(), (x + (dw - gs) / 2.0) * s, mid * s, gs * s, alpha(if lead { on_accent } else { main }, dim), if solid { 6 } else { 1 });
    };
    disc(p, pm, l, button * 0.8, button * 0.8, "repeat", 0.36, false, false, 0.4);
    let sp = (gutter * 0.5).max(4.0);
    let total = button * 0.9 * 2.0 + button * 1.25 + 2.0 * sp;
    let mut bx = (l + r - total) / 2.0;
    for (glyph, id, dw, dh, part, lead) in [("skip_previous", PREV, button * 0.9, button * 0.9, 0.42, false),
        (if m.playing { "pause" } else { "play_arrow" }, PLAY, button * 1.25, button, 0.5, true),
        ("skip_next", NEXT, button * 0.9, button * 0.9, 0.42, false)] {
        disc(p, pm, bx, dw, dh, glyph, part, lead, n.hover == Some(id), 1.0);
        out.push((bx, mid - dh / 2.0, dw, dh, id));
        bx += dw + sp;
    }
    let vol = if n.volume < 0.001 { "volume_off" } else if n.volume < 0.5 { "volume_down" } else { "volume_up" };
    disc(p, pm, r - button * 0.8, button * 0.8, button * 0.8, vol, 0.36, false, n.hover == Some(MUTE), 1.0);
    out.push((r - button * 0.8, mid - button * 0.4, button * 0.8, button * 0.8, MUTE));
    out
}

// ── system use: three wavy rings (UsageRings) ──

pub(crate) fn lighter_col(col: Color, k: f32) -> Color {
    let (r, g, b) = (col.red(), col.green(), col.blue());
    let v = r.max(g).max(b);
    if v <= 0.0 { return col; }
    let nv = (v * k).min(1.0);
    Color::from_rgba(r / v * nv, g / v * nv, b / v * nv, col.alpha()).unwrap_or(col)
}

/// a wavy ring (WaveRing): the track all round, the value from the top clockwise
fn wave_ring(pm: &mut PixmapMut, cx: f32, cy: f32, size: f32, value: f32, thickness: f32, col: Color, track: Color) { wave_ring_as(pm, cx, cy, size, value, thickness, col, track, true) }
/// (`wavy` off: a plain ring)
#[allow(clippy::too_many_arguments)]
pub(crate) fn wave_ring_as(pm: &mut PixmapMut, cx: f32, cy: f32, size: f32, value: f32, thickness: f32, col: Color, track: Color, wavy: bool) {
    let stroke_w = size * thickness.clamp(3.0, 16.0) / 130.0;
    let edge = size / 2.0 - 1.0;
    let line = stroke_w.min(edge * 0.4);
    let ripple0 = if wavy { (line * 0.35).min(edge * 0.05) } else { 0.0 };
    let radius = edge - ripple0 - line / 2.0;
    let ripple = ripple0.min(radius * 0.05);
    let trace = |upto: f32| {
        let n = ((240.0 * upto / std::f32::consts::TAU).round() as usize).max(8);
        let mut pb = PathBuilder::new();
        for i in 0..=n {
            let t = upto * i as f32 / n as f32;
            let r = radius + ripple * (12.0 * t).sin();
            let (x, y) = (cx + r * t.sin(), cy - r * t.cos());
            if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
        }
        pb
    };
    let mut pb = trace(std::f32::consts::TAU);
    pb.close();
    if let Some(p) = pb.finish() { stroke(pm, &p, track, line); }
    let v = value.clamp(0.0, 1.0);
    if v > 0.001 { if let Some(p) = trace(v * std::f32::consts::TAU).finish() { stroke(pm, &p, col, line); } }
}

/// the frosted card the lock screen's widgets sit on (Glass with no live backdrop: 85 % tint)
fn lock_glass(p: &Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32) {
    card(pm, 0.0, 0.0, w, h, (26.0 * s).min(h / 2.0), rgb(p, "surface_container", (5, 5, 5), 0.85), Some((outline(p), s)));
}

pub fn usage(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, cpu: f32, mem: f32, mem_used: u64, temp: f32, glass: bool) {
    if glass { lock_glass(p, pm, w, h, s); }
    let d = (h * 0.82).min((w - w * 0.12) / 3.0);
    let gap = w * 0.04;
    let x0 = (w - (3.0 * d + 2.0 * gap)) / 2.0;
    let accent = p.colors.accent;
    let track = rgb(p, "surface_container_highest", (42, 42, 42), 1.0);
    let sub = rgb(p, "on_surface_variant", (160, 160, 160), 1.0);
    let items = [(cpu, format!("{}%", (cpu * 100.0).round()), "CPU", lighter_col(accent, 1.3)),
                 (mem, format!("{:.1}G", mem_used as f64 / 1073741824.0), "Memory", lighter_col(accent, 1.1)),
                 ((temp / 100.0).min(1.0), crate::stats::temp_text(temp, "°"), "Temp", rgb(p, "tertiary", (192, 192, 192), 1.0))];
    for (i, (v, t, title, col)) in items.iter().enumerate() {
        let cx = x0 + i as f32 * (d + gap) + d / 2.0;
        let cy = h / 2.0;
        wave_ring(pm, cx, cy, d, *v, 9.0, *col, track);
        let (px1, px2) = (d * 0.22, d * 0.11);
        let tw = p.width_k(t, px1, 3);
        let (a1, d1) = p.metrics(px1, 3);
        let (a2, d2) = p.metrics(px2, 0);
        let (l1, l2) = (a1 - d1, a2 - d2);
        let top = cy - (l1 + l2) / 2.0;
        p.text_at(pm, t, cx - tw / 2.0, top + a1, px1, p.colors.text, 3);
        let sw = p.width_k(title, px2, 0);
        p.text_at(pm, title, cx - sw / 2.0, top + l1 + a2, px2, sub, 0);
    }
}

// ── the weather card (WeatherFull) ──

pub(crate) fn tone(code: u32) -> Color {
    let (r, g, b) = match code {
        0 => (0xf6, 0xc3, 0x5b),
        1 | 2 => (0xf2, 0xb7, 0x66),
        3 => (0xa8, 0xb6, 0xcc),
        45 | 48 => (0xb6, 0xbe, 0xc9),
        c if c >= 95 => (0xb7, 0x9c, 0xe8),
        71..=77 | 85 | 86 => (0xe4, 0xed, 0xf8),
        _ => (0x71, 0xa7, 0xe6),
    };
    c(r, g, b, 255)
}

pub fn weather_full(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, wt: Option<&crate::desk::Weather>, hour: u32, glass: bool) {
    if glass { lock_glass(p, pm, w, h, s); }
    let sub = rgb(p, "on_surface_variant", (160, 160, 160), 1.0);
    let text = p.colors.text;
    let basis = h.min(w * 0.6);
    let pad = (basis * 0.09).max(12.0 * s);
    let gutter = (basis * 0.05).max(8.0 * s);
    let room = (h - 2.0 * pad).max(0.0);
    let sized = |part: f32, lo: f32, hi: f32| (room * part).clamp(lo * s, hi * s);
    let Some(wt) = wt else {
        let t = if crate::net::off() { crate::net::OFF } else { "Getting the weather…" };
        let px = (room * 0.09).max(11.0 * s);
        let tw = p.width(t, px);
        p.text(pm, t, (w - tw) / 2.0, h / 2.0, px, sub, false);
        return;
    };
    let inner_w = w - 2.0 * pad - gutter;
    let left_w = inner_w / 2.3;
    let (lx, rx) = (pad, pad + left_w + gutter);
    let right_w = inner_w - left_w;
    // the left: the sky's icon at the top, the temperature and how it feels at the bottom
    let isz = sized(0.36, 28.0, 78.0);
    let g = icon(weather_icon_name(wt.code, wt.day)).to_string();
    p.text_k(pm, &g, lx, pad + isz / 2.0, isz, tone(wt.code), 6);
    let fpx = sized(0.085, 10.0, 14.0);
    let (_, fd) = p.metrics(fpx, 0);
    let feels_base = h - pad + fd;
    p.text_at(pm, &crate::i18n::trf("Feels like {}°", &[&(wt.feels.round())]), lx, feels_base, fpx, sub, 0);
    let tpx = sized(0.3, 24.0, 64.0);
    let (fa, _) = p.metrics(fpx, 0);
    let (_, td) = p.metrics(tpx, 3);
    p.text_at(pm, &format!("{}°", wt.temp.round()), lx, feels_base - fa + td, tpx, text, 3);
    // the right: the place and the sky in words, the next hours under
    let cpx = sized(0.105, 13.0, 20.0);
    let city = if wt.city.is_empty() { "Weather".to_string() } else { shorten(p, &wt.city, cpx, 3, right_w) };
    let (ca, cd) = p.metrics(cpx, 3);
    let cw = p.width_k(&city, cpx, 3);
    p.text_at(pm, &city, rx + right_w - cw, pad + ca, cpx, text, 3);
    let wpx = sized(0.085, 11.0, 16.0);
    let words = crate::desk::describe(wt.code);
    let (wa, _) = p.metrics(wpx, 0);
    let ww = p.width_k(words, wpx, 0);
    p.text_at(pm, words, rx + right_w - ww, pad + ca - cd + 2.0 * s + wa, wpx, sub, 0);
    let from = wt.hours.iter().position(|hh| hh.0.get(0..2).and_then(|x| x.parse::<u32>().ok()).is_some_and(|x| x >= hour)).unwrap_or(0);
    let shown: Vec<&(String, f32, u32)> = wt.hours.iter().skip(from).take(if w / s >= 360.0 { 4 } else { 3 }).collect();
    let (hpx, ipx, tpx2) = (sized(0.085, 11.0, 18.0), sized(0.15, 20.0, 32.0), sized(0.065, 9.0, 13.0));
    let sp = (gutter * 0.9).max(6.0 * s);
    // (12-hour when the clock is (#72))
    let said: Vec<String> = shown.iter().map(|hh| crate::clockfmt::kept_hour(&hh.0)).collect();
    let col_w: Vec<f32> = shown.iter().zip(&said).map(|(hh, t)| p.width_k(t, tpx2, 0).max(p.width_k(&format!("{}°", hh.1.round()), hpx, 0)).max(ipx)).collect();
    let total: f32 = col_w.iter().sum::<f32>() + sp * (shown.len().saturating_sub(1)) as f32;
    let mut x = rx + right_w - total;
    let (ha, hd) = p.metrics(hpx, 0);
    let (ta, td2) = p.metrics(tpx2, 0);
    let line_h = (ha - hd) + 4.0 * s + ipx + 4.0 * s + (ta - td2);
    let top = h - pad - line_h;
    for (k, hh) in shown.iter().enumerate() {
        let cwid = col_w[k];
        let at: u32 = hh.0.get(0..2).and_then(|x| x.parse().ok()).unwrap_or(12);
        let t = format!("{}°", hh.1.round());
        let tw = p.width_k(&t, hpx, 0);
        p.text_at(pm, &t, x + (cwid - tw) / 2.0, top + ha, hpx, sub, 0);
        let g = icon(weather_icon_name(hh.2, (6..20).contains(&at))).to_string();
        let gw = p.width_k(&g, ipx, 6);
        p.text_k(pm, &g, x + (cwid - gw) / 2.0, top + (ha - hd) + 4.0 * s + ipx / 2.0, ipx, tone(hh.2), 6);
        let lw = p.width_k(&said[k], tpx2, 0);
        p.text_at(pm, &said[k], x + (cwid - lw) / 2.0, top + (ha - hd) + 8.0 * s + ipx + ta, tpx2, sub, 0);
        x += cwid + sp;
    }
}

pub(crate) fn weather_icon_name(code: u32, day: bool) -> &'static str { crate::desk::weather_icon(code, day) }

/// a rounded box into a mask (pictures cut to a tile)
pub fn round_mask(m: &mut tiny_skia::Mask, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    if let Some(path) = pb.finish() { m.fill_path(&path, FillRule::Winding, true, Transform::identity()); }
}

// ── media: the lyrics (MusicLyricsSimple + LyricLines, "scroll") ──

pub const PICK: u8 = 11;

/// lines of `t` that fit `room`
pub(crate) fn wrap_words(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (sp, w) in crate::i18n::units(t) {
        let next = crate::i18n::join(&cur, (sp, w));
        if p.width_k(&next, px, k) <= room || cur.is_empty() { cur = next; } else { out.push(std::mem::take(&mut cur)); cur = w.to_string(); }
    }
    if !cur.is_empty() { out.push(cur); }
    if out.is_empty() { out.push(String::new()); }
    out
}

/// the lines around the one playing (it on the accent, `lines` either side smaller and fainter),
/// on a soft shadow; or "Looking for lyrics…" / "No lyrics for this song" and "Pick a lyrics file"
#[allow(clippy::too_many_arguments)]
/// `a` to `b` by `k` (0..1)
pub(crate) fn mix_col(a: Color, b: Color, k: f32) -> Color {
    let l = |x: f32, y: f32| x + (y - x) * k;
    Color::from_rgba(l(a.red(), b.red()), l(a.green(), b.green()), l(a.blue(), b.blue()), l(a.alpha(), b.alpha())).unwrap_or(b)
}

/// the lyrics scrolling: where they're shown now (a line's index, between two while gliding), and
/// whether they're still on their way (the widget is drawn every frame meanwhile)
pub static LYRIC_MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! {
    /// (glided from, to, since)
    static LYRIC_POS: std::cell::Cell<Option<(f32, usize, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}

/// the line shown in the middle now, gliding to `cur` (the shell's "scroll" lyrics: 450 ms, eased);
/// a jump of more than a few lines (a seek, another song) goes at once
fn lyric_pos(cur: usize) -> f32 {
    let now = std::time::Instant::now();
    let dur = crate::draw::ms(450.0);
    let at = |st: Option<(f32, usize, std::time::Instant)>| st.map_or(cur as f32, |(from, to, t0)| {
        let k = if dur <= 0.0 { 1.0 } else { (t0.elapsed().as_secs_f32() / dur).min(1.0) };
        let e = 1.0 - (1.0 - k).powi(3);
        from + (to as f32 - from) * e
    });
    LYRIC_POS.with(|c| {
        let st = c.get();
        if st.is_none_or(|(_, to, _)| to != cur) {
            let here = at(st);
            c.set(Some(if st.is_none() || (here - cur as f32).abs() > 3.5 { (cur as f32, cur, now) } else { (here, cur, now) }));
        }
        let p = at(c.get());
        let moving = c.get().is_some_and(|(_, _, t0)| dur > 0.0 && t0.elapsed().as_secs_f32() < dur);
        LYRIC_MOVING.store(moving, std::sync::atomic::Ordering::Relaxed);
        p
    })
}

thread_local! {
    /// the one-line lyrics (pop, slide, words): the song and line shown, when it came, and the
    /// line before it on its way out
    static POP: std::cell::RefCell<(String, Option<usize>, std::time::Instant, String)> = std::cell::RefCell::new((String::new(), None, std::time::Instant::now(), String::new()));
}

/// cubic out, and "back" out (past 1, then back: `over` how far) for 0..1
fn out_cubic(k: f32) -> f32 { 1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3) }
fn out_back(k: f32, over: f32) -> f32 { crate::draw::out_back(k, over) }
fn in_cubic(k: f32) -> f32 { k.clamp(0.0, 1.0).powi(3) }

thread_local! {
    /// the lyrics' words and lines as pictures, newest last: (what, picture, the pen in it)
    static WORDS: std::cell::RefCell<Vec<(String, std::rc::Rc<tiny_skia::Pixmap>)>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// `text` with its shadow, its pen resting at (x, y): scaled by `sc` about `about`, moved by `by`, `op`
/// seen. Moved and scaled as one picture. It was written anew at each size on its way in, and every
/// letter went to the nearest whole pixel by itself: the letters of a word shook against each other
#[allow(clippy::too_many_arguments)]
fn moving_text(p: &mut Painter, pm: &mut PixmapMut, text: &str, (x, y): (f32, f32), px: f32, s: f32, ink: Color, about: (f32, f32), sc: f32, by: (f32, f32), op: f32) {
    if op <= 0.003 || text.is_empty() { return; }
    let waits = p.waits_for(text);
    let shade = !crate::draw::TEXT_SHADOW_OFF.with(|c| c.get());
    let (asc, desc) = p.metrics(px, 3);
    let pad = (px * 0.4 + 6.0 * s).ceil();
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let key = format!("{text}\u{1}{px} {fx:.3} {fy:.3} {s} {shade} {:?} {}", ink.to_color_u8(), p.font_stamp());
    let had = WORDS.with(|c| { let mut c = c.borrow_mut(); c.iter().position(|e| e.0 == key).map(|i| { let e = c.remove(i); let pic = e.1.clone(); c.push(e); pic }) });
    let pic = match had {
        Some(pic) => pic,
        None => {
            let w = (p.width_k(text, px, 3) + 2.0 * pad).ceil().max(1.0) as u32 + 1;
            let h = (asc - desc + 2.0 * pad).ceil().max(1.0) as u32 + 1;
            let Some(mut pic) = tiny_skia::Pixmap::new(w.min(8192), h.min(4096)) else { return };
            p.text_shadow(&mut pic.as_mut(), text, pad + fx, pad + asc.ceil() + fy, px, ink, 3, 0.55, 1.5 * s, 2.0 * s);
            let pic = std::rc::Rc::new(pic);
            // (a letter's font still being read: not kept without it)
            if !waits && !p.waits_for(text) { WORDS.with(|c| { let mut c = c.borrow_mut(); if c.len() >= 40 { c.remove(0); } c.push((key, pic.clone())); }); }
            pic
        }
    };
    let (ox, oy) = (x.floor() - pad, y.floor() - pad - asc.ceil());
    let t = tiny_skia::Transform::from_row(sc, 0.0, 0.0, sc, about.0 + by.0 + sc * (ox - about.0), about.1 + by.1 + sc * (oy - about.1));
    let still = sc == 1.0 && by == (0.0, 0.0);
    let paint = tiny_skia::PixmapPaint { opacity: op.clamp(0.0, 1.0), quality: if still { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear }, ..Default::default() };
    pm.draw_pixmap(0, 0, (*pic).as_ref(), &paint, t, None);
}

/// Lyrics, one line at a time (the shell's LyricPop): the line being sung alone in the middle in
/// the accent colour; when the next comes
///   pop    it pops in with a little bounce, the last one floating up and away
///   slide  it slides in from the side, the last one sliding off the other way
///   words  its words rise in one by one as they're sung (the file's word times, else spread
///          over the line's time), the last line floating up and away
#[allow(clippy::too_many_arguments)]
fn lyric_pop(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, l: &crate::lyrics::Lyrics, cur: Option<usize>, mode: &str, align: &str) {
    let k = (((w / s / 320.0) * (h / s / 100.0)).sqrt().max(0.3)).powf(0.38);
    let tr = crate::lyrtrans::under(n.o, l);
    let size = (h / s * if tr.is_some() { 0.24 } else { 0.3 }).min(17.0 * k).max(11.0);
    let side = (w / s * 0.05).max(12.0);
    let (lw, lh) = (w / s, h / s);
    let ink = opt_col(p, n.o, "lyricsSungColor", p.colors.accent);
    let anim = crate::draw::animations_on();
    let ms = |v: f32| if anim { crate::draw::ms(v) } else { 0.0 };
    let text_of = |i: Option<usize>| i.and_then(|i| l.lines.get(i)).map(|x| if x.1.is_empty() { "\u{266a}".to_string() } else { x.1.clone() }).unwrap_or_default();
    // (the line changed: the old one leaves, the new comes)
    let (since, leaving) = POP.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != l.key || c.1 != cur {
            let quiet = c.0 != l.key;
            let old = if quiet { String::new() } else { text_of(c.1) };
            *c = (l.key.clone(), cur, std::time::Instant::now(), old);
        }
        (c.2.elapsed().as_secs_f32(), c.3.clone())
    });
    let t = |d: f32| if d <= 0.0 { 1.0 } else { since / d };
    let room = (lw - 2.0 * side) * s;
    let px = size * s;
    let row_h = size * 1.3 * s;
    // a line's rows, its block's height
    let rows_of = |p: &mut Painter, text: &str| wrap_words(p, text, px, room, 3);
    // the translation: smaller, right under the line; both together in the middle (its room kept while it's on its way)
    let tpx = (size * 0.72).max(10.0) * s;
    let t_h = tpx * 1.3;
    let t_rows = |p: &mut Painter, i: Option<usize>| tr.and_then(|set| crate::lyrtrans::line(set, l, i?)).map(|x| wrap_words(p, x, tpx, room, 5)).unwrap_or_default();
    let tr_rows = t_rows(p, cur);
    let lift = if tr.is_some() { tr_rows.len().max(1) as f32 * t_h + size * 0.15 * s } else { 0.0 };
    // draw a block of rows at scale `sc`, moved (dx, dy), at `op`
    let draw_block = |p: &mut Painter, pm: &mut PixmapMut, rows: &[String], sc: f32, dx: f32, dy: f32, op: f32| {
        if op <= 0.003 { return; }
        let mut y = (lh * s - lift - rows.len() as f32 * row_h) / 2.0;
        let (a, d) = p.metrics(px, 3);
        let mid = match align { "center" => lw * s / 2.0, "right" => lw * s - side * s, _ => side * s };
        for r in rows {
            let tw = p.width_k(r, px, 3);
            let x = match align { "center" => (lw * s - tw) / 2.0, "right" => lw * s - side * s - tw, _ => side * s };
            moving_text(p, pm, r, (x, y + (row_h - (a - d)) / 2.0 + a), px, s, ink, (mid, lh * s / 2.0), sc, (dx, dy), op);
            y += row_h;
        }
    };
    let mut moving = false;
    // the last line, on its way out: up and away (pop, words) or off to the left (slide)
    if !leaving.is_empty() {
        let slide = mode == "slide";
        let op = 1.0 - out_cubic(t(ms(if slide { 320.0 } else { 280.0 })));
        if op > 0.003 {
            moving = true;
            let rows = rows_of(p, &leaving);
            let sc = if slide { 1.0 } else { 1.0 + 0.05 * out_cubic(t(ms(320.0))) };
            let dx = if slide { -size * 3.0 * s * in_cubic(t(ms(360.0))) } else { 0.0 };
            let dy = if slide { 0.0 } else { -size * 0.9 * s * out_cubic(t(ms(340.0))) };
            draw_block(p, pm, &rows, sc, dx, dy, op);
        }
    }
    let text = text_of(cur);
    if !tr_rows.is_empty() {
        let op = out_cubic(t(ms(260.0)));
        if since < ms(260.0) { moving = true; }
        let above = rows_of(p, &text).len().max(1) as f32 * row_h;
        let mut y = (lh * s - lift - above) / 2.0 + above + size * 0.15 * s;
        let (a, d) = p.metrics(tpx, 5);
        let col = alpha(opt_col(p, n.o, "lyricsColor", c(255, 255, 255, 255)), 0.85 * op);
        for r in &tr_rows {
            let tw = p.width_k(r, tpx, 5);
            let x = match align { "center" => (lw * s - tw) / 2.0, "right" => lw * s - side * s - tw, _ => side * s };
            p.text_shadow(pm, r, x, y + (t_h - (a - d)) / 2.0 + a, tpx, col, 5, 0.55 * op, 1.5 * s, 2.0 * s);
            y += t_h;
        }
    }
    if text.is_empty() { crate::faces::LYRIC_MOVING.store(moving, std::sync::atomic::Ordering::Relaxed); return; }
    if mode == "typewriter" {
        // (typed out: each word's letters in from the moment it's sung, as fast as someone types
        // (70 ms a letter, quicker when the next word comes sooner), the caret waiting where the
        // singer does. It was the whole line at one even speed from its first word to its last:
        // a word held, or a breath mid-line, and the letters were a word or two ahead or behind)
        let at = n.media.pos as f32 - opt_num(n.o, "lyricsOffset", 0.0) as f32;
        let words = cur.map(|i| crate::lyrics::words_of(l, i)).unwrap_or_default();
        let total = text.chars().count();
        let shown = if anim { typed_letters(&words, at, total) } else { total };
        if shown < total { moving = true; }
        let rows = rows_of(p, &text);
        let (a, d) = p.metrics(px, 3);
        let top = (lh * s - lift - rows.len() as f32 * row_h) / 2.0;
        let mut left = shown;
        for (r, row) in rows.iter().enumerate() {
            let n_ch = row.chars().count();
            let part: String = row.chars().take(left).collect();
            let full_w = p.width_k(row, px, 3);
            let x = match align { "center" => (lw * s - full_w) / 2.0, "right" => lw * s - side * s - full_w, _ => side * s };
            let base = top + r as f32 * row_h + (row_h - (a - d)) / 2.0 + a;
            p.text_shadow(pm, &part, x, base, px, ink, 3, 0.55, 1.5 * s, 2.0 * s);
            let typing_here = left <= n_ch && shown < total;
            if typing_here {
                let cx = x + p.width_k(&part, px, 3) + 2.0 * s;
                Painter::pill(pm, cx, base - a * 0.95, (2.0 * s).max(1.0), a * 1.15, s, opt_col(p, n.o, "lyricsColor", c(255, 255, 255, 255)));
                break;
            }
            left = left.saturating_sub(n_ch + 1);
        }
    } else if mode != "words" {
        // (pop and slide: all of it at once)
        let op = out_cubic(t(ms(260.0)));
        let sc = if mode == "pop" { 0.8 + 0.2 * out_back(t(ms(460.0)), 1.8) } else { 1.0 };
        let dx = if mode == "slide" { size * 3.0 * s * (1.0 - out_cubic(t(ms(420.0)))) } else { 0.0 };
        let dy = if mode == "pop" { size * 0.5 * s * (1.0 - out_cubic(t(ms(420.0)))) } else { 0.0 };
        if since < ms(460.0) { moving = true; }
        let rows = rows_of(p, &text);
        draw_block(p, pm, &rows, sc, dx, dy, op);
    } else if let Some(i) = cur {
        // word by word: laid out as the line would be (wrapped, aligned), each rising in as it's sung
        let at = n.media.pos as f32 - opt_num(n.o, "lyricsOffset", 0.0) as f32;
        let words = crate::lyrics::words_of(l, i);
        let space = p.width_k(" ", px, 3);
        let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
        let mut x = 0.0;
        for (k, wd) in words.iter().enumerate() {
            let ww = p.width_k(&wd.text, px, 3);
            if x > 0.0 && x + ww > room { rows.push(Vec::new()); x = 0.0; }
            rows.last_mut().unwrap().push((k, ww));
            x += ww + if wd.space { space } else { 0.0 };
        }
        let (a, d) = p.metrics(px, 3);
        let top = (lh * s - lift - rows.len() as f32 * row_h) / 2.0;
        for (r, row) in rows.iter().enumerate() {
            let used: f32 = row.iter().enumerate().map(|(j, (k, ww))| ww + if j + 1 < row.len() && words[*k].space { space } else { 0.0 }).sum();
            let mut x = match align { "center" => (lw * s - used) / 2.0, "right" => lw * s - side * s - used, _ => side * s };
            let base = top + r as f32 * row_h + (row_h - (a - d)) / 2.0 + a;
            for (k, ww) in row {
                let wd = &words[*k];
                // (how long since its moment: in over 240-380 ms)
                let e = at - wd.t;
                if e >= 0.0 {
                    let tt = |dd: f32| if dd <= 0.0 { 1.0 } else { e / dd };
                    let op = out_cubic(tt(ms(240.0)));
                    let sc = 0.85 + 0.15 * out_back(tt(ms(380.0)), 1.70158);
                    let dy = size * 0.55 * s * (1.0 - out_back(tt(ms(380.0)), 1.6));
                    if e < ms(380.0) { moving = true; }
                    // (scaled about the word's middle)
                    // (in: exactly where it stays, no hundredths of its way left)
                    let (sc, dy, op) = if e >= ms(380.0) { (1.0, 0.0, 1.0) } else { (sc, dy, op) };
                    moving_text(p, pm, &wd.text, (x, base), px, s, ink, (x + ww / 2.0, base), sc, (0.0, dy), op);
                }
                x += ww + if wd.space { space } else { 0.0 };
            }
        }
    }
    crate::faces::LYRIC_MOVING.store(moving, std::sync::atomic::Ordering::Relaxed);
}

/// how many of a line's `total` letters the Typed style has in at `at` (seconds into the song):
/// each word from its own moment, 70 ms a letter and done before the next word starts
pub(crate) fn typed_letters(words: &[crate::lyrics::Word], at: f32, total: usize) -> usize {
    if words.is_empty() { return total; }
    let lens: Vec<f32> = words.iter().map(|w| (w.text.chars().count() + w.space as usize) as f32).collect();
    let all: f32 = lens.iter().sum::<f32>().max(1.0);
    let mut inn = 0.0;
    for (k, w) in words.iter().enumerate() {
        if at < w.t { break; }
        let gap = words.get(k + 1).map_or(f32::MAX, |x| x.t - w.t);
        let d = (lens[k] * 0.07).min(gap).max(0.001);
        inn += lens[k] * ((at - w.t) / d).min(1.0);
    }
    // (the line's own count of letters: its words' may differ by a space)
    (((inn / all) * total as f32).ceil() as usize).min(total)
}

/// Lyrics, karaoke: two lines, the one being sung and the next; the words light up in the accent
/// as they're sung (the file's word times, else spread over the line). The lines take turns on
/// top and bottom, as karaoke screens do, so the one being read never jumps
#[allow(clippy::too_many_arguments)]
pub fn lyric_karaoke(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, l: &crate::lyrics::Lyrics, cur: Option<usize>, align: &str) {
    let k = (((w / s / 320.0) * (h / s / 120.0)).sqrt().max(0.3)).powf(0.38);
    let tr = crate::lyrtrans::under(n.o, l);
    let px = (h / s * if tr.is_some() { 0.155 } else { 0.2 }).min(18.0 * k).max(11.0) * s;
    let tpx = (px * 0.7).max(10.0 * s);
    let t_h = tpx * 1.3;
    let side = (w * 0.05).max(12.0 * s);
    let room = w - 2.0 * side;
    let at = n.media.pos as f32 - opt_num(n.o, "lyricsOffset", 0.0) as f32;
    let accent = opt_col(p, n.o, "lyricsSungColor", p.colors.accent);
    let white = opt_col(p, n.o, "lyricsColor", c(255, 255, 255, 255));
    let anim = crate::draw::animations_on();
    let fade = if anim { crate::draw::ms(180.0) } else { 0.0 };
    let mut moving = false;
    // (before the first line: the first one waits on top)
    let i = cur.unwrap_or(0);
    let started = cur.is_some();
    let (top_i, bottom_i) = if i % 2 == 0 { (i, i + 1) } else { (i + 1, i) };
    let row_h = px * 1.35;
    let (a, d) = p.metrics(px, 3);
    // each of the two: its words, laid out on as many rows as they take (two at most)
    let block = |p: &mut Painter, idx: usize| -> Vec<Vec<(usize, f32, f32)>> {
        let words = crate::lyrics::words_of(l, idx);
        let space = p.width_k(" ", px, 3);
        let mut rows: Vec<Vec<(usize, f32, f32)>> = vec![Vec::new()];
        let mut x = 0.0;
        for (k, wd) in words.iter().enumerate() {
            let ww = p.width_k(&wd.text, px, 3);
            if x > 0.0 && x + ww > room { rows.push(Vec::new()); x = 0.0; }
            rows.last_mut().unwrap().push((k, x, ww));
            x += ww + if wd.space { space } else { 0.0 };
        }
        rows
    };
    let blocks: Vec<(usize, Vec<Vec<(usize, f32, f32)>>)> = [top_i, bottom_i].into_iter().map(|idx| (idx, if idx < l.lines.len() { block(p, idx) } else { Vec::new() })).collect();
    let total_rows: usize = blocks.iter().map(|b| b.1.len().max(1)).sum();
    let gap = row_h * 0.35;
    // (each line's translation under it: a row kept for it while it's on its way)
    let under: Vec<Vec<String>> = blocks.iter().map(|b| tr.and_then(|set| crate::lyrtrans::line(set, l, b.0)).map(|x| wrap_words(p, x, tpx, room, 5)).unwrap_or_default()).collect();
    let t_all: f32 = if tr.is_some() { under.iter().map(|u| u.len().max(1) as f32 * t_h).sum() } else { 0.0 };
    let mut y = (h - (total_rows as f32 * row_h + gap + t_all)) / 2.0;
    for ((idx, rows), tr_rows) in blocks.iter().zip(&under) {
        let words = if *idx < l.lines.len() { crate::lyrics::words_of(l, *idx) } else { Vec::new() };
        let singing = started && *idx == i;
        let sung_line = started && *idx < i;
        for row in rows {
            let used = row.last().map_or(0.0, |r| r.1 + r.2);
            let x0 = match align { "center" => (w - used) / 2.0, "right" => w - side - used, _ => side };
            let base = y + (row_h - (a - d)) / 2.0 + a;
            for (k, x, _) in row {
                let wd = &words[*k];
                // (lit: sung already, fading to the accent over 180 ms as it comes)
                let lit = if sung_line { 1.0 } else if singing { let e = at - wd.t; if e < 0.0 { 0.0 } else if fade <= 0.0 { 1.0 } else { (e / fade).min(1.0) } } else { 0.0 };
                if lit > 0.0 && lit < 1.0 { moving = true; }
                let base_col = if singing || !started { white } else { alpha(white, 0.55) };
                let col = mix_col(base_col, accent, lit);
                p.text_shadow(pm, &wd.text, x0 + x, base, px, col, 3, 0.55, 1.5 * s, 2.0 * s);
            }
            y += row_h;
        }
        if rows.is_empty() { y += row_h; }
        if tr.is_some() {
            let (a, d) = p.metrics(tpx, 5);
            let col = alpha(white, if singing || !started { 0.85 } else { 0.5 });
            for (j, r) in tr_rows.iter().enumerate() {
                let tw = p.width_k(r, tpx, 5);
                let x = match align { "center" => (w - tw) / 2.0, "right" => w - side - tw, _ => side };
                p.text_shadow(pm, r, x, y + j as f32 * t_h + (t_h - (a - d)) / 2.0 + a, tpx, col, 5, 0.55, 1.5 * s, 2.0 * s);
            }
            y += tr_rows.len().max(1) as f32 * t_h;
        }
        y += gap;
    }
    crate::faces::LYRIC_MOVING.store(moving, std::sync::atomic::Ordering::Relaxed);
}

pub fn lyric_lines(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, ly: Option<(&crate::lyrics::Lyrics, Option<usize>)>, align: &str, lines: usize) -> Buttons {
    let mut out = Vec::new();
    // (nothing playing: nothing, as the shell does)
    if n.media.title.is_empty() { return out; }
    let k = (((w / s / 320.0) * (h / s / 100.0)).sqrt().max(0.3)).powf(0.38);
    let size = (h / s * 0.24).min(15.0 * k).max(11.0);
    let side = (w / s * 0.05).max(12.0);
    let (lw, lh) = (w / s, h / s);
    let accent = p.colors.accent;
    let sub = rgb(p, "on_surface_variant", (160, 160, 160), 1.0);
    // (the lines' colour, and the one being sung: white and the accent unless picked)
    let white = opt_col(p, n.o, "lyricsColor", c(255, 255, 255, 255));
    let sung = opt_col(p, n.o, "lyricsSungColor", accent);
    let have = ly.is_some_and(|(l, _)| !l.lines.is_empty());
    // ("Say when there are no lyrics" off: nothing then)
    if !have && !opt_on(n.o, "showNoLyrics", true) { return out; }
    // (How lines come in: one line at a time, popping, sliding or word by word)
    let style = opt_str(n.o, "lyricsStyle", "scroll");
    if have && style == "mask" {
        let moving = crate::lyrmask::widget(p, pm, w, h, s, n, ly.unwrap().0);
        LYRIC_MOVING.store(moving, std::sync::atomic::Ordering::Relaxed);
        return out;
    }
    if have && matches!(style, "pop" | "slide" | "words" | "typewriter") {
        let (l, cur) = ly.unwrap();
        lyric_pop(p, pm, w, h, s, n, l, cur, style, align);
        return out;
    }
    if !have {
        let loading = ly.is_none_or(|(l, _)| l.state == crate::lyrics::State::Loading);
        let t = if loading { "Looking for lyrics…" } else if crate::net::off() { "No lyrics: internet lookups are off" } else { "No lyrics for this song" };
        let px = (size * 0.8).clamp(11.0, 14.0);
        let show_pick = !loading && lh > 70.0;
        let total = 19.0 + if show_pick { 8.0 + 28.0 } else { 0.0 };
        let top = (lh - total) / 2.0;
        let tw = p.width_k(t, px * s, 5) / s;
        p.text_shadow(pm, t, (lw - tw) / 2.0 * s, (top + 14.0) * s, px * s, sub, 5, 0.55, 1.5 * s, 2.0 * s);
        if show_pick {
            let l = "Pick a lyrics file";
            let bw = 15.0 + 6.0 + p.width_k(l, 12.0 * s, 3) / s + 20.0;
            let (bx, by) = ((lw - bw) / 2.0, top + 19.0 + 8.0);
            let col = rgb(p, if n.hover == Some(PICK) { "surface_container_high" } else { "surface_container_highest" }, (42, 42, 42), 0.85);
            Painter::pill(pm, bx * s, by * s, bw * s, 28.0 * s, 14.0 * s, col);
            p.text_k(pm, &icon("folder_open").to_string(), (bx + 10.0) * s, (by + 14.0) * s, 15.0 * s, accent, 1);
            p.text_k(pm, l, (bx + 10.0 + 21.0) * s, (by + 14.0) * s, 12.0 * s, p.colors.text, 3);
            out.push((bx, by, bw, 28.0, PICK));
        }
        return out;
    }
    let (l, cur) = ly.unwrap();
    let line_h = (size * 1.4).max(18.0);
    let gap = (size * 0.25).max(2.0);
    let cur_i = cur.unwrap_or(0).min(l.lines.len().saturating_sub(1));
    // (where the lines are shown: gliding to the line playing)
    let pos = lyric_pos(cur_i);
    let room = lw - 2.0 * side;
    // each line's wrapped rows and height (the ones the glide passes too)
    let lo = (pos.floor() as usize).min(cur_i).saturating_sub(lines + 1);
    let hi = ((pos.ceil() as usize).max(cur_i) + lines + 2).min(l.lines.len());
    let tr = crate::lyrtrans::under(n.o, l);
    let t_h = size * 0.72 * 1.32;
    let rows: Vec<(usize, Vec<String>, f32, Vec<String>)> = (lo..hi).map(|i| {
        // (a gap between lines: a note, drawn from the icon font below)
        let t = if l.lines[i].1.is_empty() { "\u{0}".to_string() } else { l.lines[i].1.clone() };
        let r = wrap_words(p, &t, size * s, room * s, 3);
        let under = tr.and_then(|set| crate::lyrtrans::line(set, l, i)).map(|x| wrap_words(p, x, size * 0.72 * s, room * s, 5)).unwrap_or_default();
        let hgt = (r.len() as f32 * size * 1.32 + under.len() as f32 * t_h).max(line_h);
        (i, r, hgt, under)
    }).collect();
    // (the line playing centred at 44 % of the height)
    let mut y_of = std::collections::HashMap::new();
    let mut y = 0.0;
    for (i, _, hgt, _) in &rows { y_of.insert(*i, (y, *hgt)); y += hgt + gap; }
    // (the middle between the two lines the glide is between)
    let centre = |i: usize| y_of.get(&i).map(|(y, hh)| y + hh / 2.0);
    let (f0, fr) = (pos.floor() as usize, pos.fract());
    let mid = match (centre(f0), centre(f0 + 1)) { (Some(a), Some(b)) => a + (b - a) * fr, (Some(a), None) => a, _ => centre(cur_i).unwrap_or(line_h / 2.0) };
    let shift = lh * 0.44 - mid;
    for (i, r, hgt, under) in &rows {
        // (how far from the middle, in lines: size, brightness and colour follow it as it glides)
        let d = (*i as f32 - pos).abs();
        let fade = if cur.is_some() { (lines as f32 + 1.0 - d).clamp(0.0, 1.0) } else { 1.0 };
        if fade <= 0.0 { continue; }
        let on_k = (1.0 - d).clamp(0.0, 1.0);
        let (yy, _) = y_of[i];
        let top = yy + shift;
        if top + hgt < 0.0 || top > lh { continue; }
        let sc = if d <= 1.0 { 1.0 - 0.12 * d } else { (0.88 - 0.08 * (d - 1.0)).max(0.8) };
        let op = fade * if d <= 1.0 { 1.0 - 0.3 * d } else { (0.7 - 0.315 * (d - 1.0)).max(0.385) };
        let px = size * sc;
        let row_h = size * 1.32;
        let block = (r.len() as f32 * row_h + under.len() as f32 * t_h) * sc;
        let mut ry = top + (hgt - block) / 2.0;
        for line in r {
            if line == "\u{0}" {
                let g = icon("music_note").to_string();
                let gw = p.width_k(&g, px * s, 6) / s;
                let x = match align { "center" => (lw - gw) / 2.0, "right" => lw - side - gw, _ => side };
                p.text_k(pm, &g, x * s, (ry + row_h * sc / 2.0) * s, px * s, alpha(mix_col(white, sung, on_k), op), 6);
                ry += row_h * sc;
                continue;
            }
            let tw = p.width_k(line, px * s, 3) / s;
            let x = match align { "center" => (lw - tw) / 2.0, "right" => lw - side - tw, _ => side };
            let (a, _) = p.metrics(px * s, 3);
            let col = alpha(mix_col(white, sung, on_k), op);
            p.text_shadow(pm, line, x * s, ry * s + a, px * s, col, 3, 0.55 * op, 1.5 * s, 2.0 * s);
            ry += row_h * sc;
        }
        // (its translation, smaller, moving with it)
        for line in under {
            let tpx = px * 0.72;
            let tw = p.width_k(line, tpx * s, 5) / s;
            let x = match align { "center" => (lw - tw) / 2.0, "right" => lw - side - tw, _ => side };
            let (a, _) = p.metrics(tpx * s, 5);
            p.text_shadow(pm, line, x * s, ry * s + a, tpx * s, alpha(white, 0.8 * op), 5, 0.55 * op, 1.5 * s, 2.0 * s);
            ry += t_h * sc;
        }
    }
    out
}

/// lines of `t` that fit `room` (for other modules)
pub fn wrap_pub(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> Vec<String> { wrap_words(p, t, px, room, k) }

fn blit_over(pm: &mut PixmapMut, src: &Pixmap, x: i32, y: i32) { crate::draw::blit_over(pm, src, x, y, None); }

thread_local! {
    /// the cover turned last: (its angle, the picture)
    static TURNED: std::cell::RefCell<Option<(f32, std::rc::Rc<Pixmap>, usize)>> = const { std::cell::RefCell::new(None) };
    /// the record's kept layers: (what they were made for, the disc, what's on it)
    static RECORD: std::cell::RefCell<Option<(String, std::rc::Rc<RecordLayers>)>> = const { std::cell::RefCell::new(None) };
}

type RecordLayers = (Option<Pixmap>, Option<Pixmap>);
/// the record's disc (the cover cut round, or the empty one) and its grooves and label, each a
/// picture the disc's size, made again only when the cover, size or colours change
fn record_layers(p: &mut Painter, n: &Now, disc_r: f32, has_art: bool, grooves: bool, label: bool) -> std::rc::Rc<RecordLayers> {
    let key = format!("{has_art} {grooves} {label} {} {:?} {:?} {:?}", disc_r, n.art.map(|a| (crate::draw::pic_key(a), a.width(), a.height())).unwrap_or_default(), p.colors.accent, p.colors.text);
    if let Some(hit) = RECORD.with(|r| r.borrow().as_ref().filter(|k| k.0 == key).map(|k| k.1.clone())) { return hit; }
    let size = (disc_r * 2.0).ceil().max(1.0) as u32;
    let d = disc_r * 2.0;
    let (cx, cy) = (disc_r, disc_r);
    let accent = p.colors.accent;
    let mut cover = Pixmap::new(size, size);
    if let Some(cv) = &mut cover {
        let mut pm = cv.as_mut();
        let pm = &mut pm;
        circle(pm, cx, cy, disc_r, rgb(p, "surface_container_highest", (42, 42, 42), 1.0));
        if has_art {
            let a = n.art.unwrap();
            let mut mask = tiny_skia::Mask::new(size, size);
            if let (Some(m), Some(path)) = (&mut mask, PathBuilder::from_circle(cx, cy, disc_r)) { m.fill_path(&path, FillRule::Winding, true, Transform::identity()); }
            let sc = d / a.width().min(a.height()) as f32;
            let (aw, ah) = (a.width() as f32 * sc, a.height() as f32 * sc);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(sc, 0.0, 0.0, sc, cx - aw / 2.0, cy - ah / 2.0), mask.as_ref());
            circle(pm, cx, cy, disc_r, alpha(accent, 0.08));
        } else {
            circle(pm, cx, cy, disc_r, c(16, 16, 20, 255));
            let isz = d * 0.16;
            let sub = rgb(p, "on_surface_variant", (160, 160, 160), 1.0);
            p.text(pm, &icon("music_note").to_string(), cx - isz / 2.0, cy - d * 0.24, isz, sub, true);
        }
    }
    let mut top = Pixmap::new(size, size);
    if let Some(tp) = &mut top {
        let mut pm = tp.as_mut();
        let pm = &mut pm;
        // the grooves
        for i in 0..if grooves { 7 } else { 0 } {
            let light = i % 2 == 0;
            let rr = d * (0.92 - i as f32 * 0.08) / 2.0;
            ring(pm, cx, cy, rr, 1.0, if light { c(255, 255, 255, (0.035 * 255.0) as u8) } else { c(0, 0, 0, (0.06 * 255.0) as u8) });
        }
        // the label (without it: only the hole in the middle)
        let lr = d * 0.28 / 2.0;
        if !label { circle(pm, cx, cy, lr * 0.68 * 0.38, c(13, 14, 21, 255)); }
        if label {
        circle(pm, cx, cy, lr, c(17, 17, 27, 245));
        ring(pm, cx, cy, lr, 1.5, alpha(accent, 0.45));
        let ir = lr * 0.68;
        circle(pm, cx, cy, ir, rgb(p, "surface_container_highest", (42, 42, 42), 1.0));
        ring(pm, cx, cy, ir, 1.0, c(255, 255, 255, 46));
        circle(pm, cx, cy, ir * 0.38, c(13, 14, 21, 255));
        }
    }
    let made = std::rc::Rc::new((cover, top));
    // (what was turned was made from the ones before: their place in memory may be this one's now)
    TURNED.with(|t| *t.borrow_mut() = None);
    RECORD.with(|r| *r.borrow_mut() = Some((key, made.clone())));
    made
}

#[cfg(test)]
mod bench {
    // cargo test --release record_frame -- --nocapture: what one frame of the turning record costs
    #[test]
    fn lumen_second_never_jumps_back() {
        // (the clock still on second 41 while the precise clock is 2 ms into 42)
        assert!((super::sweep_sec(41, 41, 0.998) - 41.998).abs() < 1e-3);
        assert!((super::sweep_sec(41, 42, 0.002) - 42.002).abs() < 1e-3);
        // (the minute's turn)
        assert!((super::sweep_sec(59, 0, 0.003) - 60.003).abs() < 1e-3);
        assert!((super::sweep_sec(10, 30, 0.5) - 10.0).abs() < 1e-3);
    }
    /// how long a lumen frame takes (cargo test --release lumen_timing -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn lumen_timing() {
        let mut p = crate::draw::Painter::new();
        let media = crate::widgets::Media::default();
        let now = super::Now { hms: (10, 9, 30), user: "u", notes: 0, media: &media, art: None, hover: None, avatar: None, volume: 0.5, levels: &[], hold: None, o: super::no_opts(), frost: false, sys: Default::default(), weather: None, feed: &[], editing: false, fp: Default::default() };
        let mut px = tiny_skia::Pixmap::new(512, 512).unwrap();
        super::SWEEP.store(true, std::sync::atomic::Ordering::Relaxed);
        for round in 0..2 {
            let t = std::time::Instant::now();
            for _ in 0..300 { px.fill(tiny_skia::Color::TRANSPARENT); let mut pm = px.as_mut(); super::lumen(&mut p, &mut pm, 512.0, 512.0, &now); }
            eprintln!("round {round}: lumen 512: {:.3} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 300.0);
        }
        let t = std::time::Instant::now();
        for _ in 0..300 { px.fill(tiny_skia::Color::TRANSPARENT); }
        eprintln!("clear alone: {:.3} ms", t.elapsed().as_secs_f64() * 1000.0 / 300.0);
    }
    #[test]
    fn record_frame() {
        let mut p = crate::draw::Painter::new();
        let mut art = tiny_skia::Pixmap::new(640, 640).unwrap();
        art.fill(tiny_skia::Color::from_rgba8(120, 60, 200, 255));
        let media = crate::widgets::Media { playing: true, title: "x".into(), artist: String::new(), art: None, ..Default::default() };
        let levels: Vec<f32> = (0..36).map(|i| (i as f32 / 36.0).sin().abs()).collect();
        let now = super::Now { hms: (1, 2, 3), user: "u", notes: 0, media: &media, art: Some(&art), hover: None, avatar: None, volume: 0.5, levels: &levels, hold: None, o: super::no_opts(), frost: false, sys: Default::default(), weather: None, feed: &[], editing: false, fp: Default::default() };
        let mut px = tiny_skia::Pixmap::new(360, 360).unwrap();
        let t = std::time::Instant::now();
        for i in 0..200 {
            super::SPIN.store((i as f64 * 0.06).to_bits(), std::sync::atomic::Ordering::Relaxed);
            px.fill(tiny_skia::Color::TRANSPARENT);
            let mut pm = px.as_mut();
            super::record(&mut p, &mut pm, 360.0, 360.0, 1.0, &now);
        }
        eprintln!("record frame: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0);
        let mut lp = tiny_skia::Pixmap::new(512, 512).unwrap();
        let t = std::time::Instant::now();
        for i in 0..60u32 {
            lp.fill(tiny_skia::Color::TRANSPARENT);
            let mut pm = lp.as_mut();
            let n2 = super::Now { hms: (1, 2, i), ..now };
            super::lumen(&mut p, &mut pm, 512.0, 512.0, &n2);
        }
        eprintln!("lumen second: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 60.0);
        let quiet = vec![0.0f32; 36];
        let now2 = super::Now { levels: &quiet, ..now };
        let t = std::time::Instant::now();
        for _ in 0..200 { px.fill(tiny_skia::Color::TRANSPARENT); let mut pm = px.as_mut(); super::record(&mut p, &mut pm, 360.0, 360.0, 1.0, &now2); }
        eprintln!("record frame, bars at rest: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0);
        let now3 = super::Now { art: None, ..now };
        let t = std::time::Instant::now();
        for _ in 0..200 { px.fill(tiny_skia::Color::TRANSPARENT); let mut pm = px.as_mut(); super::record(&mut p, &mut pm, 360.0, 360.0, 1.0, &now3); }
        eprintln!("record frame, no cover: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0);

        // ── the record's own settings (Music → Round): each changes the picture as it says ──
        // (a cover with a mark on one side, so a turn shows)
        let mut art = tiny_skia::Pixmap::new(640, 640).unwrap();
        art.fill(tiny_skia::Color::from_rgba8(120, 60, 200, 255));
        { let mut pm = art.as_mut(); crate::draw::Painter::pill(&mut pm, 60.0, 280.0, 200.0, 80.0, 10.0, tiny_skia::Color::from_rgba8(255, 230, 80, 255)); }
        let now = super::Now { art: Some(&art), ..now };
        super::SPIN.store(40f64.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let out = std::env::var("MONOLITH_TEST_OUT").ok();
        let mut shot = |name: &str, o: serde_json::Value, n: &super::Now| {
            let mut px = tiny_skia::Pixmap::new(360, 360).unwrap();
            { let mut pm = px.as_mut(); super::record(&mut p, &mut pm, 360.0, 360.0, 1.0, &super::Now { o: &o, ..*n }); }
            if let Some(dir) = &out { let _ = px.save_png(format!("{dir}/record-{name}.png")); }
            px
        };
        let lit = |px: &tiny_skia::Pixmap, x: u32, y: u32| px.pixel(x, y).is_some_and(|c| c.alpha() > 20);
        let base = shot("default", serde_json::json!({}), &now);
        // (turning: the other way is another picture, still is the cover as it is, twice as fast is twice as far)
        let ccw = shot("ccw", serde_json::json!({ "spinDir": "ccw" }), &now);
        assert!(base.data() != ccw.data());
        let still = shot("still", serde_json::json!({ "spinSpeed": "0" }), &now);
        super::SPIN.store(0f64.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let at0 = shot("at0", serde_json::json!({}), &now);
        assert!(still.data() == at0.data());
        super::SPIN.store(20f64.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let fast = shot("fast", serde_json::json!({ "spinSpeed": "2" }), &now);
        assert!(fast.data() == base.data());
        super::SPIN.store(40f64.to_bits(), std::sync::atomic::Ordering::Relaxed);
        // (the record's size, what's on it)
        let small = shot("small", serde_json::json!({ "discSize": 50 }), &now);
        assert!(lit(&base, 180 - 130, 180) && !lit(&small, 180 - 130, 180));
        for (name, o) in [("nocover", serde_json::json!({ "showCover": false })), ("nogrooves", serde_json::json!({ "showGrooves": false })), ("nolabel", serde_json::json!({ "showLabel": false }))] {
            assert!(shot(name, o, &now).data() != base.data(), "{name}");
        }
        // (the sound around it: every shape its own picture, nothing leaves only the record)
        let none = shot("none", serde_json::json!({ "ringStyle": "none" }), &now);
        assert!((0..360).all(|x| (0..360).all(|y| { let (dx, dy) = (x as f32 - 179.5, y as f32 - 179.5); (dx * dx + dy * dy).sqrt() < 142.5 || !lit(&none, x, y) })));
        let mut seen = vec![base.data().to_vec(), none.data().to_vec()];
        for (name, o) in [("dots", serde_json::json!({ "ringStyle": "dots" })), ("wave", serde_json::json!({ "ringStyle": "wave" })), ("wave-line", serde_json::json!({ "ringStyle": "wave", "fillOpacity": "0" })),
            ("few", serde_json::json!({ "ringBars": "16" })), ("many", serde_json::json!({ "ringBars": "180", "ringWidth": "0.3" })), ("round", serde_json::json!({ "ringRound": true, "ringWidth": "0.85" })),
            ("tall", serde_json::json!({ "heightScale": "0.4" })), ("gap", serde_json::json!({ "ringGap": "8" })), ("whole", serde_json::json!({ "ringMirror": false })),
            ("bottom", serde_json::json!({ "ringStart": "bottom" })), ("turns", serde_json::json!({ "ringTurns": true })), ("solid", serde_json::json!({ "dynamicOpacity": false })),
            ("colours", serde_json::json!({ "barColor": "#ff4060", "barColor2": "#40c0ff" })), ("small-wave", serde_json::json!({ "discSize": 55, "ringStyle": "wave", "barColor": "accent" }))] {
            let px = shot(name, o, &now);
            assert!(!seen.iter().any(|s| s == px.data()), "{name} changes nothing");
            seen.push(px.data().to_vec());
        }
        // (paused: at rest, unless it moves to any sound)
        let paused = crate::widgets::Media { playing: false, ..media.clone() };
        let np = super::Now { media: &paused, ..now };
        let rest = shot("paused", serde_json::json!({}), &np);
        let always = shot("paused-always", serde_json::json!({ "ringAlways": true }), &np);
        assert!(rest.data() != always.data());
        // (straight down, where the loudest band is: 160 from the middle, past a bar at rest)
        assert!(!lit(&rest, 180, 340) && lit(&always, 180, 340));
    }
}

#[cfg(test)]
mod typed_tests {
    use crate::lyrics::Word;
    fn w(t: f32, text: &str, space: bool) -> Word { Word { t, text: text.into(), space } }
    /// the Typed style follows each word: nothing of a word before it's sung, all of the ones
    /// before it however long the singer waited, and the last one typed out at a typist's speed
    #[test]
    fn typed_follows_each_word() {
        // "I don't know" (12 letters): I at 10.0, don't at 10.5, know at 13.0 (held, then a breath)
        let ws = [w(10.0, "I", true), w(10.5, "don't", true), w(13.0, "know", false)];
        let n = |at: f32| super::typed_letters(&ws, at, 12);
        assert_eq!(n(9.9), 0);
        // (the first word and its space, then the caret waits for the second)
        assert_eq!(n(10.2), 2);
        assert_eq!(n(10.49), 2);
        // (the second being typed: 6 letters over 0.42 s)
        assert!((3..=5).contains(&n(10.6)), "{}", n(10.6));
        // (typed, and the singer holds it for two seconds: no letter of the third word yet. One
        // even speed over the line had "kn" in by now)
        assert_eq!(n(11.0), 8);
        assert_eq!(n(12.9), 8);
        assert!(n(13.05) > 8 && n(13.05) < 12);
        assert_eq!(n(13.4), 12);
        // (words closer together than typing takes: each done as the next starts)
        let fast = [w(1.0, "ab", true), w(1.05, "cd", true), w(1.1, "ef", false)];
        assert_eq!(super::typed_letters(&fast, 1.05, 8), 3);
        assert_eq!(super::typed_letters(&fast, 1.1, 8), 6);
        // (a line with no words to time: all of it)
        assert_eq!(super::typed_letters(&[], 5.0, 7), 7);
    }
}
