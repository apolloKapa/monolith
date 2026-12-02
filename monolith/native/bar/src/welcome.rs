//! The welcome (the shell's apps/Welcome.qml): shown the first time Monolith starts, with
//! `monolith welcome`, or from Settings. Over your wallpaper, blurred and dimmed, a short tour that
//! makes the desktop yours as you go: hello, your look (a style, dark or light, a wallpaper), your
//! bar's style, the dock, the keys worth knowing (yours, from your keybinds), all set. Every choice
//! applies straight away. Enter / → next, ← back, Esc skips.

use std::time::Instant;

use serde_json::Value;
use tiny_skia::{Color, FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::{mid as id, Motion, Painter, OUT_CUBIC};

pub const STEPS: usize = 6;
/// the card: 980 by 660, less on a screen without the room (40 kept clear all round)
fn card_size(lw: f32, lh: f32) -> (f32, f32) { ((lw - 80.0).min(980.0).max(320.0), (lh - 80.0).min(660.0).max(320.0)) }
/// a page's room on the card: 36 in from its sides and top, 96 kept under it for the way through
const PAD: f32 = 36.0;
const FOOT: f32 = 96.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Skip, Back, Next, Dot(usize), Mode(&'static str), Style(String), Wallpaper, Bar(&'static str), DockOn, DockShow(&'static str), Settings, Done }

pub const BARS: &[(&str, &str, &str)] = &[("island", "Island", "One pill hanging from the top"), ("fill", "Fill", "A bar along the top edge"),
    ("frame", "Frame", "The bar and a border round the screen"), ("solid", "Solid", "One floating bar"), ("modular", "Modular", "Each section on its own pill")];
pub const DOCK: &[(&str, &str, &str)] = &[("dodge", "Dodge windows", "Up, and steps aside when a window is under it"), ("always", "Always", "Always there"),
    ("empty", "On empty workspaces", "When there's nothing open"), ("edge", "Only at the edge", "Touch the bottom of the screen")];
/// what each way of showing the dock is drawn with
const DOCK_ICONS: &[&str] = &["swap_vert", "dock_to_bottom", "crop_square", "south"];
/// things to try, under the keys
const TIPS: &[(&str, &str)] = &[("right_click", "Right-click the desktop: wallpaper, widgets, theme"), ("dashboard_customize", "Widgets: right-click → Edit widgets"),
    ("touch_app", "Hold a dock app to edit the dock"), ("view_carousel", "Every bar module opens its menu")];
const SHORTCUTS: &[(&str, &str, &str, &str)] = &[
    ("search", "The launcher", "launcher", "Apps, files (/), commands (>), emoji (:)"),
    ("page_info", "Control center", "system", "Wi-Fi, sound, Bluetooth, night light, power"),
    ("settings", "Settings", "settings", "Everything that can change"),
    ("wallpaper", "Wallpapers", "wallpaper", "Your wallpapers; the colours follow"),
    ("music_note", "Music", "music", "What's playing, the equaliser, lyrics"),
    ("content_paste", "Clipboard", "clipboard", "What you copied"),
    ("screenshot_region", "Screenshot", "screenshot", "Draw a box, or the whole screen"),
    ("deployed_code", "AppImages", "appimages", "Drop one and it's an app"),
    ("lock", "Lock", "lock", "The lock screen"),
    ("keyboard_command_key", "Every keybind", "cheatsheet", "All of them, searchable"),
];

/// the tour: where it is, the styles to pick from, your keys for the shortcuts, the backdrop; and
/// how it moves (the shell's timings): coming in and going, the intro, a page turning, the last
/// page's check, hovers and picks easing
pub struct Tour { pub step: usize, pub styles: Vec<(String, String, String)>, pub keys: Vec<(usize, String)>, pub back: Option<Pixmap>, pub who: String,
    pub opened: Instant, pub closing: Option<Instant>, intro: Option<Instant>, turn: Option<(usize, Instant)>, done_at: Option<Instant>,
    mo: Motion, bg: Option<(u32, u32, Vec<u8>)>,
    /// the bar page's preview and style cards are Settings' own (barpage.rs): what they keep
    bar: Option<Box<crate::prefs::Prefs>> }

impl Tour {
    pub fn new() -> Tour {
        let styles = crate::makepal::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().iter()
            .filter_map(|s| Some((s["id"].as_str()?.to_string(), s["name"].as_str().unwrap_or("").to_string(), s["desc"].as_str().unwrap_or("").to_string()))).collect();
        // (each shortcut's keys: the simplest bind whose action names it)
        let items: Vec<Value> = crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/keys.py")).arg("list").stderr(std::process::Stdio::null()).output().ok())
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
        let keys = SHORTCUTS.iter().enumerate().filter_map(|(i, (_, _, token, _))| {
            let mut found: Vec<&Value> = items.iter().filter(|it| { let a = it["action"].as_str().unwrap_or(""); a.split(|c: char| !c.is_alphanumeric()).any(|w| w == *token) }).collect();
            found.sort_by_key(|it| it["label"].as_str().unwrap_or("").matches('+').count());
            found.first().and_then(|it| it["label"].as_str()).map(|l| (i, l.to_string()))
        }).collect();
        let who = std::env::var("USER").unwrap_or_default();
        let who = { let mut c = who.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
        Tour { step: 0, styles, keys, back: None, who, opened: Instant::now(), closing: None, intro: None, turn: None, done_at: None, mo: Motion::default(), bg: None, bar: None }
    }
    /// the intro plays (from the first page, with animations on)
    pub fn play_intro(&mut self) { if crate::draw::anim_speed() > 0.0 { self.intro = Some(Instant::now()); self.step = 0; } }
    pub fn in_intro(&self) -> bool { self.clock() < INTRO }
    pub fn skip_intro(&mut self) { self.intro = None; }
    /// another page: it slides in, the one left slides out
    pub fn go_to(&mut self, step: usize) {
        let step = step.min(STEPS - 1);
        if step == self.step { return; }
        if crate::draw::anim_speed() > 0.0 { self.turn = Some((self.step, Instant::now())); }
        self.step = step;
        if step == STEPS - 1 { self.done_at = Some(Instant::now()); }
    }
    pub fn close(&mut self) { if self.closing.is_none() { self.closing = Some(Instant::now()); } }
    /// gone once it's faded out
    pub fn gone(&self) -> bool { self.closing.is_some_and(|c| c.elapsed().as_secs_f32() * 1000.0 >= ms(340.0)) || (self.closing.is_some() && crate::draw::anim_speed() <= 0.0) }
    /// the intro's clock (ms): everything in it keeps time with its sound
    fn clock(&self) -> f32 { self.intro.map_or(INTRO, |t| (t.elapsed().as_secs_f32() * 1000.0).min(INTRO)) }
}

const INTRO: f32 = 3800.0;
const HIT: f32 = 1250.0;
/// a length at the animation speed (ms)
fn ms(x: f32) -> f32 { let k = crate::draw::anim_speed(); if k > 0.0 { x / k } else { 0.0 } }
fn seg(c: f32, a: f32, b: f32) -> f32 { ((c - a) / (b - a)).clamp(0.0, 1.0) }
fn out_cubic(x: f32) -> f32 { 1.0 - (1.0 - x).powi(3) }
fn out_expo(x: f32) -> f32 { if x >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * x) } }
fn out_back(x: f32) -> f32 { let c = 1.70158; 1.0 + (c + 1.0) * (x - 1.0).powi(3) + c * (x - 1.0).powi(2) }
fn in_out_cubic(x: f32) -> f32 { if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 } }
fn in_out_sine(x: f32) -> f32 { 0.5 - 0.5 * (std::f32::consts::PI * x).cos() }
/// a steady "random" number (0 … 1) for mote i
fn rnd(i: usize, k: f32) -> f32 { let x = ((i as f32) * 127.1 + k * 311.7).sin() * 43758.547; x - x.floor() }
/// how far along `from` → `to` a moment `t` (s) since `at` is, at `len` ms
fn since(at: Option<Instant>, len: f32) -> f32 { at.map_or(1.0, |t| if ms(len) <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() * 1000.0 / ms(len)).min(1.0) }) }

/// the wallpaper soft as the backdrop (drawn small, then big)
pub fn backdrop(screen: &str) -> Option<Pixmap> {
    let src = crate::wall::decode(&crate::wall::path_for(screen)?)?;
    let mut px = crate::wall::render_pixmap(&src, 96, 54)?;
    for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
    Some(px)
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the words of `t` that fit in `room` at `px`, as lines
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in t.split_whitespace() {
        let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if p.width(&next, px) > room && !cur.is_empty() { out.push(std::mem::replace(&mut cur, w.to_string())); } else { cur = next; }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// the backdrop, made once for this size: your wallpaper soft, greyer and darker, shaded towards
/// the bottom, with three soft lights in the accent colours (the shell's drift slowly; these stay)
fn build_bg(p: &Painter, back: Option<&Pixmap>, w: u32, h: u32) -> Vec<u8> {
    let Some(mut pm) = Pixmap::new(w, h) else { return vec![0; (w * h * 4) as usize] };
    let c = &p.colors;
    let surface = c.m("surface", (17, 17, 17), 1.0);
    pm.fill(surface);
    if let Some(b) = back {
        let k = (w as f32 / b.width() as f32).max(h as f32 / b.height() as f32) * 1.1;
        pm.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, (w as f32 - b.width() as f32 * k) / 2.0, (h as f32 - b.height() as f32 * k) / 2.0), None);
        // (saturation 0.15, brightness −0.12)
        for px in pm.data_mut().chunks_exact_mut(4) {
            let g = 0.114 * px[0] as f32 + 0.587 * px[1] as f32 + 0.299 * px[2] as f32;
            for ch in px.iter_mut().take(3) { *ch = ((g + (*ch as f32 - g) * 0.15) * 0.88) as u8; }
        }
    }
    let (s0, s1) = (alpha(surface, 0.35), alpha(surface, 0.75));
    if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, 0.0), tiny_skia::Point::from_xy(0.0, h as f32), vec![tiny_skia::GradientStop::new(0.0, s0), tiny_skia::GradientStop::new(1.0, s1)], tiny_skia::SpreadMode::Pad, Transform::identity()) {
        let mut paint = tiny_skia::Paint::default(); paint.shader = sh;
        if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32) { pm.fill_rect(r, &paint, Transform::identity(), None); }
    }
    let tertiary = c.m("tertiary", (200, 170, 255), 1.0);
    for i in 0..3 {
        let a = i as f32 * 2.1;
        let r = w as f32 * (0.5 + 0.15 * i as f32) / 2.0;
        let (cx, cy) = (w as f32 * (0.5 + 0.3 * a.cos()), h as f32 * (0.5 + 0.25 * (a * 1.3).sin()));
        let col = if i == 1 { tertiary } else { c.accent };
        if let Some(sh) = tiny_skia::RadialGradient::new(tiny_skia::Point::from_xy(cx, cy), 0.0, tiny_skia::Point::from_xy(cx, cy), r,
            vec![tiny_skia::GradientStop::new(0.0, alpha(col, 0.09)), tiny_skia::GradientStop::new(0.55, alpha(col, 0.05)), tiny_skia::GradientStop::new(1.0, alpha(col, 0.0))], tiny_skia::SpreadMode::Pad, Transform::identity()) {
            let mut paint = tiny_skia::Paint::default(); paint.shader = sh;
            if let Some(path) = tiny_skia::PathBuilder::from_circle(cx, cy, r) { pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); }
        }
    }
    pm.take()
}

/// a picture laid over the canvas at `ox`,`oy` (pixels), at `k` (0..1), only inside `clip`
fn over(dst: &mut PixmapMut, src: &Pixmap, ox: i32, oy: i32, clip: (i32, i32, i32, i32), k: f32) {
    let (w, h) = (dst.width() as i32, dst.height() as i32);
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    if k == 0 { return; }
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (ox.max(clip.0).max(0), (ox + sw).min(clip.2).min(w));
    let (y0, y1) = (oy.max(clip.1).max(0), (oy + sh).min(clip.3).min(h));
    if x1 <= x0 || y1 <= y0 { return; }
    let sd = src.data();
    let dd = dst.data_mut();
    for y in y0..y1 {
        let srow = &sd[((y - oy) * sw + (x0 - ox)) as usize * 4..((y - oy) * sw + (x1 - ox)) as usize * 4];
        let drow = &mut dd[(y * w + x0) as usize * 4..(y * w + x1) as usize * 4];
        for (d, s) in drow.chunks_exact_mut(4).zip(srow.chunks_exact(4)) {
            let sa = s[3] as u32;
            if sa == 0 { continue; }
            if sa == 255 && k >= 256 { d.copy_from_slice(s); continue; }
            let a = sa * k >> 8;
            for c in 0..4 { d[c] = ((s[c] as u32 * k >> 8) + (d[c] as u32 * (255 - a) / 255)).min(255) as u8; }
        }
    }
}

/// `c` at the opacity `a` (whatever its own)
fn with_alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha(a.clamp(0.0, 1.0)); x }

/// A soft light round a rounded box, fading out over `spread` (the shell's RectShadow): many thin
/// layers, each a little further out and fainter, so it falls off smoothly (three thick ones
/// showed as rings).
#[allow(clippy::too_many_arguments)]
fn glow(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, spread: f32, col: Color, s: f32) {
    const N: usize = 22;
    if col.alpha() <= 0.004 || spread <= 0.0 { return; }
    for i in 0..N {
        let k = (i as f32 + 1.0) / N as f32;
        let g = spread * k;
        let a = col.alpha() * 1.2 * (1.0 - k).powi(2) / N as f32 * 3.0;
        Painter::pill(pm, (x - g) * s, (y - g) * s, (w + 2.0 * g) * s, (h + 2.0 * g) * s, (r + g) * s, with_alpha(col, a));
    }
}

/// the words of `t` on as many lines as they need in `room`, the lines about as long as each
/// other (ui/Balance): no last line of one word
fn balanced(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> {
    let lines = wrap(p, t, px, room);
    if lines.len() < 2 { return lines; }
    let (mut lo, mut hi) = (room * 0.35, room);
    for _ in 0..12 { let mid = (lo + hi) / 2.0; if wrap(p, t, px, mid).len() <= lines.len() { hi = mid; } else { lo = mid; } }
    wrap(p, t, px, hi)
}

/// `t` cut to `room` with … when it's longer
fn elided(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> String {
    if p.width_k(t, px, k) <= room { return t.to_string(); }
    let mut d: String = t.to_string();
    while d.chars().count() > 1 && p.width_k(&format!("{d}…"), px, k) > room { d.pop(); }
    format!("{}…", d.trim_end())
}

fn lighter(c: Color, k: f32) -> Color { crate::draw::lerp(c, Color::from_rgba(1.0, 1.0, 1.0, c.alpha()).unwrap_or(c), k) }

/// the slab (the hello page's mark): accent, lighter at the top, a glow round it
#[allow(clippy::too_many_arguments)]
fn slab(pm: &mut PixmapMut, x: f32, y: f32, s: f32, accent: Color, cont: Color, glow: f32, sheen: f32, sheen_y: f32, sheen_a: f32) {
    let r = if crate::draw::look().square { 0.0 } else { 18.0 };
    self::glow(pm, x, y, 84.0, 168.0, r, 34.0, with_alpha(accent, glow), s);
    let top = lighter(accent, 0.25);
    if let (Some(path), Some(sh)) = (rounded(x * s, y * s, 84.0 * s, 168.0 * s, r * s), tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, y * s), tiny_skia::Point::from_xy(0.0, (y + 168.0) * s),
        vec![tiny_skia::GradientStop::new(0.0, top), tiny_skia::GradientStop::new(1.0, cont)], tiny_skia::SpreadMode::Pad, Transform::identity())) {
        let mut paint = tiny_skia::Paint::default(); paint.shader = sh; paint.anti_alias = true;
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        if sheen > 0.0 {
            let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(alpha(Color::WHITE, sheen));
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        }
        // a sheen running down it
        if sheen_a > 0.0 {
            let band = (y + sheen_y).clamp(y, y + 168.0);
            let bh = (34.0f32).min(y + 168.0 - band);
            if bh > 1.0 {
                if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, band * s), tiny_skia::Point::from_xy(0.0, (band + bh) * s),
                    vec![tiny_skia::GradientStop::new(0.0, alpha(Color::WHITE, 0.0)), tiny_skia::GradientStop::new(0.5, alpha(Color::WHITE, sheen_a)), tiny_skia::GradientStop::new(1.0, alpha(Color::WHITE, 0.0))], tiny_skia::SpreadMode::Pad, Transform::identity()) {
                    let mut paint = tiny_skia::Paint::default(); paint.shader = sh;
                    if let Some(rr) = tiny_skia::Rect::from_xywh((x + 2.0) * s, band * s, 80.0 * s, bh * s) { pm.fill_rect(rr, &paint, Transform::identity(), None); }
                }
            }
        }
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r); pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, t: &mut Tour, v: &Value, hover: Option<&Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    t.mo.begin();
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    let clock = t.clock();
    let intro = clock < INTRO;
    // coming in (0.7 s) and going (0.34 s)
    let fade = match t.closing { Some(c) => 1.0 - out_cubic(if ms(340.0) <= 0.0 { 1.0 } else { (c.elapsed().as_secs_f32() * 1000.0 / ms(340.0)).min(1.0) }), None => out_cubic(since(Some(t.opened), 700.0)) };
    if t.bg.as_ref().is_none_or(|b| (b.0, b.1) != (w, h)) { t.bg = Some((w, h, build_bg(p, t.back.as_ref(), w, h))); }
    if let Some(bg) = &t.bg { if bg.2.len() == canvas.len() { canvas.copy_from_slice(&bg.2); } }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let frame = c.frame();
    let glint = lighter(accent, 0.45);
    let tertiary = c.m("tertiary", (200, 170, 255), 1.0);
    let cont = c.m("primary_container", (60, 60, 60), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let now = t.opened.elapsed().as_secs_f32() * 1000.0;
    let moving = crate::draw::anim_speed() > 0.0;

    // motes of light drifting up, once the intro is over
    let motes = if intro { seg(clock, 2400.0, 3800.0) } else { 1.0 };
    if moving && motes > 0.0 {
        for i in 0..28 {
            let r0 = rnd(i, 4.0);
            let q = (now / (16000.0 + 12000.0 * rnd(i, 5.0)) + r0) % 1.0;
            let size = 2.0 + 3.0 * rnd(i, 6.0);
            let x = lw * rnd(i, 7.0) + 40.0 * ((q * 3.0 + r0) * std::f32::consts::TAU).sin();
            let y = lh * (1.05 - 1.1 * q);
            let a = (0.18 + 0.22 * rnd(i, 8.0)) * (std::f32::consts::PI * q).sin() * (0.75 + 0.25 * (q * 40.0 + i as f32).sin()) * motes;
            Painter::pill(&mut pm, x * s, y * s, size * s, size * s, size / 2.0 * s, alpha(if i % 3 == 0 { tertiary } else { glint }, a.max(0.0)));
        }
    }

    // the intro's line of light, behind the card
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let line_y = cy + 84.0;
    if intro {
        let lwid = 560.0 * out_expo(seg(clock, 150.0, 800.0));
        let la = seg(clock, 150.0, 350.0) * (1.0 - seg(clock, HIT, HIT + 300.0));
        if la > 0.0 && lwid > 1.0 {
            glow(&mut pm, cx - lwid / 2.0, line_y - 1.0, lwid, 2.0, 1.0, 22.0, with_alpha(accent, 0.8 * la), s);
            if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy((cx - lwid / 2.0) * s, 0.0), tiny_skia::Point::from_xy((cx + lwid / 2.0) * s, 0.0),
                vec![tiny_skia::GradientStop::new(0.0, alpha(Color::WHITE, 0.0)), tiny_skia::GradientStop::new(0.5, alpha(Color::WHITE, la)), tiny_skia::GradientStop::new(1.0, alpha(Color::WHITE, 0.0))], tiny_skia::SpreadMode::Pad, Transform::identity()) {
                let mut paint = tiny_skia::Paint::default(); paint.shader = sh;
                if let Some(r) = tiny_skia::Rect::from_xywh((cx - lwid / 2.0) * s, (line_y - 1.0) * s, lwid * s, 2.0 * s) { pm.fill_rect(r, &paint, Transform::identity(), None); }
            }
        }
    }

    // the card: unfolding out of the slab in the intro, rising a little as it comes in; the frame's
    // fill with the style's outline and corners, a soft shadow under it
    let (kw, kh) = card_size(lw, lh);
    let control = highest;
    let unfold = if intro { out_expo(seg(clock, HIT, 2050.0)) } else { 1.0 };
    let (full_x, full_y) = (((lw - kw) / 2.0).round(), ((lh - kh) / 2.0).round() + 30.0 * (1.0 - fade));
    if clock >= HIT {
        let (cw, ch) = (84.0 + (kw - 84.0) * unfold, 168.0 + (kh - 168.0) * unfold);
        let lk = crate::draw::look();
        let rad = crate::draw::radius();
        let (r0, full_r) = if lk.square { (0.0, 0.0) } else { (18.0, (rad + rad.min(12.0)).max(28.0)) };
        let r = r0 + (full_r - r0) * unfold;
        let (bx, by) = (cx - cw / 2.0, full_y + kh / 2.0 - ch / 2.0);
        glow(&mut pm, bx, by + 10.0, cw, ch, r, 46.0, with_alpha(Color::BLACK, 0.34 * unfold), s);
        let (ow, oc) = crate::draw::outline(text, accent);
        let solid = with_alpha(frame, 1.0);
        if ow > 0.0 && oc.alpha() > 0.003 {
            Painter::pill(&mut pm, bx * s, by * s, cw * s, ch * s, r * s, with_alpha(oc, 1.0));
            Painter::pill(&mut pm, (bx + ow) * s, (by + ow) * s, (cw - 2.0 * ow) * s, (ch - 2.0 * ow) * s, (r - ow).max(0.0) * s, solid);
        } else { Painter::pill(&mut pm, bx * s, by * s, cw * s, ch * s, r * s, solid); }
        // (the style's finish on it: its material, Cyberpunk's cut corner, Christmas' knit)
        if unfold >= 1.0 { crate::finish::panel(&mut pm, (bx + 1.0) * s, (by + 1.0) * s, (cw - 2.0) * s, (ch - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent); }
    }
    let content = if intro { seg(clock, 1700.0, 2000.0) } else { 1.0 } * fade;

    // the pages, sliding sideways: each drawn on a card-sized layer, laid on cut to the pages' room
    let clip = (((full_x + PAD - 2.0) * s) as i32, ((full_y + PAD - 2.0) * s) as i32, ((full_x + kw - PAD + 2.0) * s) as i32, ((full_y + kh - FOOT) * s) as i32);
    if content > 0.0 {
        let (pw, ph) = ((kw * s).ceil() as u32, (kh * s).ceil() as u32);
        let mut pages: Vec<(usize, f32, f32)> = Vec::new();
        match t.turn {
            Some((from, at)) => {
                let k = since(Some(at), 560.0);
                let fa = since(Some(at), 300.0);
                if k >= 1.0 { t.turn = None; pages.push((t.step, 0.0, 1.0)); }
                else {
                    let dir = t.step as f32 - from as f32;
                    pages.push((from, -dir.signum() * 90.0 * out_expo(k), 1.0 - out_cubic(fa)));
                    pages.push((t.step, dir.signum() * 90.0 * (1.0 - out_expo(k)), out_cubic(fa)));
                }
            }
            None => pages.push((t.step, 0.0, 1.0)),
        }
        for (step, dx, a) in pages {
            if a <= 0.01 { continue; }
            let Some(mut layer) = Pixmap::new(pw.max(1), ph.max(1)) else { continue };
            let mut lhits = Vec::new();
            page(p, &mut layer.as_mut(), s, t, step, v, if step == t.step { hover } else { None }, &mut lhits, clock, kw, kh);
            over(&mut pm, &layer, ((full_x + dx) * s).round() as i32, (full_y * s).round() as i32, clip, a * content);
            if step == t.step && !intro { hits.extend(lhits.into_iter().map(|h| (h.0 + full_x, h.1 + full_y, h.2, h.3, h.4))); }
        }
    }

    // the way through: skip · the steps · back / next (the shell's buttons, 40 tall, in a row 48
    // tall 28 in from the card's edges), rising in piece by piece at the end of the intro
    if content > 0.0 {
        let nav = |k: f32| if intro { out_back(seg(clock, 2950.0 + k * 110.0, 3450.0 + k * 110.0)) } else { 1.0 };
        let (nx0, nx1) = (full_x + 28.0, full_x + kw - 28.0);
        let mid = full_y + kh - 28.0 - 24.0;
        let last = t.step + 1 >= STEPS;
        let n0 = nav(0.0);
        let skip_a = t.mo.to(id("welskip", 0), (!last) as u8 as f32, 220.0, OUT_CUBIC) * content * n0.min(1.0);
        if skip_a > 0.01 {
            let hk = t.mo.to(id("welhov", 0), (hover == Some(&Hit::Skip)) as u8 as f32, 150.0, OUT_CUBIC);
            let sw = crate::prefs::button_w(p, "Skip", "", s);
            crate::prefs::button(p, &mut pm, nx0, mid + 26.0 * (1.0 - n0), sw, "Skip", "", alpha(control, skip_a), alpha(text, skip_a), hk, 0.0, s);
            if !last { hits.push((nx0, mid - 20.0, sw, 40.0, Hit::Skip)); }
        }
        // (a dot a step: 9 tall, the one you're on 28 wide; the ones passed in the accent)
        let n1 = nav(1.0);
        let mut dx = full_x + kw / 2.0 - (28.0 + (STEPS - 1) as f32 * 9.0 + (STEPS - 1) as f32 * 8.0) / 2.0;
        let dot_r = if crate::draw::look().square { 0.0 } else { 4.5 };
        for k in 0..STEPS {
            let on = t.mo.to(id("weldot", k), (k == t.step) as u8 as f32, 260.0, OUT_CUBIC);
            let passed = t.mo.to(id("welpass", k), (k <= t.step) as u8 as f32, 260.0, OUT_CUBIC);
            let dw = 9.0 + 19.0 * on;
            Painter::pill(&mut pm, dx * s, (mid - 4.5 + 26.0 * (1.0 - n1)) * s, dw * s, 9.0 * s, dot_r * s, alpha(crate::draw::lerp(alpha(text, 0.2), accent, passed), content * n1.min(1.0)));
            hits.push((dx - 4.0, mid - 10.5, dw + 8.0, 21.0, Hit::Dot(k)));
            dx += dw + 8.0;
        }
        let n2 = nav(2.0);
        let ya = mid + 26.0 * (1.0 - n2);
        let na = content * n2.min(1.0);
        let next_a = t.mo.to(id("welnext", 0), (!last) as u8 as f32, 220.0, OUT_CUBIC) * na;
        let label = if t.step == 0 { "Let's go" } else { "Next" };
        let nw = crate::prefs::button_w(p, label, "arrow_forward", s);
        let nx = nx1 - nw;
        if next_a > 0.01 {
            let hk = t.mo.to(id("welhov", 1), (hover == Some(&Hit::Next)) as u8 as f32, 150.0, OUT_CUBIC);
            crate::prefs::button(p, &mut pm, nx, ya, nw, label, "arrow_forward", alpha(accent, next_a), alpha(on_accent, next_a), hk, 0.0, s);
            if !last { hits.push((nx, mid - 20.0, nw, 40.0, Hit::Next)); }
        }
        let back_a = t.mo.to(id("welback", 0), (t.step > 0 && !last) as u8 as f32, 220.0, OUT_CUBIC) * na;
        if back_a > 0.01 {
            let bw = crate::prefs::button_w(p, "Back", "arrow_back", s);
            let bx = nx - 8.0 - bw;
            let hk = t.mo.to(id("welhov", 2), (hover == Some(&Hit::Back)) as u8 as f32, 150.0, OUT_CUBIC);
            crate::prefs::button(p, &mut pm, bx, ya, bw, "Back", "arrow_back", alpha(control, back_a), alpha(text, back_a), hk, 0.0, s);
            if t.step > 0 && !last { hits.push((bx, mid - 20.0, bw, 40.0, Hit::Back)); }
        }
    }

    // the intro's slab: rising out of the line (cut off at it), a pop at the hit, then floating up
    // to its place on the hello page
    if intro && clock < 2350.0 {
        let rise = out_cubic(seg(clock, 300.0, 1200.0));
        let pop = (std::f32::consts::PI * seg(clock, HIT - 150.0, HIT + 450.0)).sin();
        let travel = out_cubic(seg(clock, 1650.0, 2350.0));
        // (to its place on the hello page: 8 % down the page's room)
        let (to_x, to_y) = (full_x + kw / 2.0 - 42.0, full_y + PAD + 0.08 * (kh - PAD - FOOT));
        let (sx, sy) = (cx - 42.0 + (to_x - (cx - 42.0)) * travel, line_y - 168.0 * rise + (to_y - (line_y - 168.0)) * travel);
        let sheen = 0.25 * rise * (1.0 - seg(clock, HIT, 1900.0));
        if clock < HIT {
            // (cut at the line: drawn on a layer, only what's above it laid on)
            if let Some(mut layer) = Pixmap::new(w, h) {
                slab(&mut layer.as_mut(), sx, sy, s, accent, cont, 0.5 + 0.2 * pop, sheen, 0.0, 0.0);
                over(&mut pm, &layer, 0, 0, (0, 0, w as i32, (line_y * s) as i32), fade);
            }
        } else {
            let k = 1.0 + 0.03 * pop;
            slab(&mut pm, sx - 42.0 * (k - 1.0), sy - 84.0 * (k - 1.0), s * 1.0, accent, cont, 0.5 + 0.2 * pop, sheen, 0.0, 0.0);
        }
    }

    // (it all comes in and goes together)
    if fade < 0.999 {
        let k = (fade.clamp(0.0, 1.0) * 256.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k >> 8) as u8; }
    }
    hits
}

/// the colours a page is drawn in (the shell's Theme: container, containerHigh, control, selected …)
#[derive(Clone, Copy)]
struct Pal { text: Color, sub: Color, accent: Color, on_accent: Color, container: Color, high: Color, control: Color, selected: Color, acc_cont: Color, on_acc_cont: Color }

fn pal(p: &Painter) -> Pal {
    let c = &p.colors;
    Pal { text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0),
        container: c.m("surface_container", (20, 20, 20), 1.0), high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0),
        selected: c.m("secondary_container", (79, 79, 79), 1.0), acc_cont: c.m("primary_container", (60, 60, 60), 1.0), on_acc_cont: c.m("on_primary_container", (230, 230, 230), 1.0) }
}

/// a step's title (32, black) and the line under it (15); where what follows starts (14 under it)
#[allow(clippy::too_many_arguments)]
fn head(p: &mut Painter, pm: &mut PixmapMut, c: &Pal, title: &str, line: &str, ox: f32, oy: f32, pw: f32, s: f32) -> f32 {
    p.text_k(pm, title, ox * s, (oy + 20.0) * s, 32.0 * s, c.text, 3);
    let mut y = oy + 40.0 + 6.0;
    for l in wrap(p, line, 15.0 * s, pw * s) { p.text_k(pm, &l, ox * s, (y + 10.0) * s, 15.0 * s, c.sub, 0); y += 20.0; }
    y + 14.0
}

/// a card to pick (ui/Pressable): the container's fill, lighter under the pointer (`hk`); picked
/// (`ok`) the accent's box with a 2 px line of the accent round it. `dim`: all of it fainter
#[allow(clippy::too_many_arguments)]
fn pick_box(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, ok: f32, hk: f32, c: &Pal, frame: Color, dim: f32, s: f32) {
    let fill = alpha(crate::draw::lerp(crate::draw::lerp(c.container, c.high, hk), c.acc_cont, ok), dim);
    if ok > 0.01 {
        // (the line: the accent's box with the frame's colour laid back inside it, then the fill)
        Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, alpha(c.accent, ok * dim));
        Painter::pill(pm, (x + 2.0) * s, (y + 2.0) * s, (w - 4.0) * s, (h - 4.0) * s, (r - 2.0).max(0.0) * s, with_alpha(frame, 1.0));
        Painter::pill(pm, (x + 2.0) * s, (y + 2.0) * s, (w - 4.0) * s, (h - 4.0) * s, (r - 2.0).max(0.0) * s, fill);
    } else { Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, fill); }
}

/// One page, on a card-sized layer (card coordinates); its buttons into `hits`. Laid out as the
/// shell's apps/Welcome.qml lays its pages: in the card's room (36 in, 96 kept at the bottom),
/// with its sizes and its parts (Head, Segmented, Button, Pressable, Bubble, BarPreview, BarStyles).
#[allow(clippy::too_many_arguments)]
fn page(p: &mut Painter, pm: &mut PixmapMut, s: f32, t: &mut Tour, step: usize, v: &Value, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, clock: f32, kw: f32, kh: f32) {
    let c = pal(p);
    let frame = p.colors.frame();
    let (ox, oy, pw, ph) = (PAD, PAD, kw - 2.0 * PAD, kh - PAD - FOOT);
    let mid_x = kw / 2.0;
    let glint = lighter(c.accent, 0.45);
    let now = t.opened.elapsed().as_secs_f32() * 1000.0;
    let moving = crate::draw::anim_speed() > 0.0;
    let hov = |h: &Hit| hover == Some(h);
    let get = |k: &str| { let mut cur = v; for part in k.split('.') { cur = &cur[part]; } cur.clone() };
    match step {
        0 => {
            // the mark: the slab, glowing, floating gently, its shadow on the ground (the intro's
            // slab lands here)
            let my = oy + ph * 0.08;
            if clock >= 2350.0 {
                let bob = if moving { in_out_sine(((now / 2600.0) % 2.0).min(2.0 - (now / 2600.0) % 2.0)) } else { 0.0 };
                let sw = 96.0 - 16.0 * bob;
                Painter::pill(pm, (mid_x - sw / 2.0) * s, (my + 182.0) * s, sw * s, 10.0 * s, 5.0 * s, alpha(Color::BLACK, 0.25 - 0.08 * bob));
                slab(pm, mid_x - 42.0, my - 10.0 * bob, s, c.accent, c.acc_cont, 0.45 + 0.25 * bob, 0.0, (168.0 + 40.0) * bob - 40.0, 0.18);
            }
            // the title (40, black), letter by letter, each rising in after the one before; a shine
            // runs across it in the intro, then now and then
            let title = if t.who.is_empty() { "Welcome to Monolith".to_string() } else { format!("Welcome to Monolith, {}", t.who) };
            let mut px = 40.0;
            while px > 22.0 && p.width_k(&title, px * s, 3) / s > pw { px -= 2.0; }
            let tw = p.width_k(&title, px * s, 3) / s;
            let n = title.chars().count() as f32;
            let top = my + 190.0 + 34.0;
            let shine = if clock < INTRO { seg(clock, 2900.0, 3600.0) } else if moving { let c7 = (now % 7100.0) - 6000.0; if c7 > 0.0 { in_out_sine(c7 / 1100.0) } else { 0.0 } } else { 0.0 };
            let mut x = mid_x - tw / 2.0;
            let mut prefix = String::new();
            for (i, ch) in title.chars().enumerate() {
                let pk = if clock < INTRO { out_cubic(seg(clock, 2050.0 + i as f32 * 32.0, 2550.0 + i as f32 * 32.0)) } else { 1.0 };
                let g = (1.0 - (i as f32 - shine * (n + 8.0) + 4.0).abs() / 3.5).max(0.0) * if shine > 0.0 && shine < 1.0 { 1.0 } else { 0.0 };
                let cs = ch.to_string();
                prefix.push(ch);
                let nx = mid_x - tw / 2.0 + p.width_k(&prefix, px * s, 3) / s;
                if pk > 0.0 { p.text_k(pm, &cs, x * s, (top + 24.0 + 28.0 * (1.0 - out_back(pk))) * s, px * s, alpha(crate::draw::lerp(c.text, glint, 0.9 * g), pk), 3); }
                x = nx;
            }
            // (16, on lines of about the same length, 620 wide at most)
            let sp = if clock < INTRO { out_cubic(seg(clock, 2650.0, 3200.0)) } else { 1.0 };
            let mut y = top + 48.0 + 10.0 + 16.0 * (1.0 - sp);
            for l in balanced(p, "Your desktop, in one piece. A minute to make it yours: a look, a bar, a dock, and the few keys worth knowing. You can change all of it later in Settings.", 16.0 * s, pw.min(620.0) * s) {
                let lw2 = p.width(&l, 16.0 * s) / s;
                p.text_k(pm, &l, (mid_x - lw2 / 2.0) * s, (y + 11.0) * s, 16.0 * s, alpha(c.sub, sp), 0);
                y += 22.0;
            }
        }
        1 => {
            let y = head(p, pm, &c, "Your look", "Pick a style: it changes everything at once, right behind this card. The colours come from your wallpaper.", ox, oy, pw, s);
            // dark or light (ui/Segmented, 220 by 40): the picked one's highlight slides across
            let mode = get("theme.mode").as_str().unwrap_or("dark").to_string();
            let at = t.mo.to(id("welmode", 0), if mode == "light" { 1.0 } else { 0.0 }, 260.0, OUT_CUBIC);
            let (ow, oc) = crate::draw::outline(c.text, c.accent);
            crate::prefs::boxed(pm, ox, y, 220.0, 40.0, crate::draw::theme_corner(40.0, 0.0), c.container, ow, oc, s);
            let cell = (220.0 - 8.0) / 2.0;
            Painter::pill(pm, (ox + 4.0 + cell * at) * s, (y + 4.0) * s, cell * s, 32.0 * s, crate::draw::theme_corner(32.0, 0.0) * s, c.selected);
            for (k, (idm, label)) in [("dark", "Dark"), ("light", "Light")].into_iter().enumerate() {
                let kk = if (at - k as f32).abs() < 0.5 { 5 } else { 0 };
                let tw = p.width_k(label, 11.0 * s, kk) / s;
                let x = ox + 4.0 + k as f32 * cell;
                p.text_k(pm, label, (x + (cell - tw) / 2.0) * s, (y + 20.0) * s, 11.0 * s, c.text, kk);
                hits.push((x, y, cell, 40.0, Hit::Mode(idm)));
            }
            let h = Hit::Wallpaper;
            let bw = crate::prefs::button_w(p, "Choose a wallpaper", "wallpaper", s);
            let hk = t.mo.to(id("welh wall", 0), hov(&h) as u8 as f32, 150.0, OUT_CUBIC);
            crate::prefs::button(p, pm, ox + pw - bw, y + 20.0, bw, "Choose a wallpaper", "wallpaper", c.control, c.text, hk, 0.0, s);
            hits.push((ox + pw - bw, y, bw, 40.0, h));
            // the styles, four across: each its name and what it's like, the one you have ticked
            let cur = get("theme.style").as_str().filter(|x| !x.is_empty()).unwrap_or("material").to_string();
            let (cols, gw, gh) = (4usize, (pw - 3.0 * 8.0) / 4.0, 72.0);
            let gy = y + 40.0 + 14.0;
            let r = crate::draw::theme_corner(gh, 0.0);
            let styles = t.styles.clone();
            for (k, (sid, name, desc)) in styles.iter().enumerate() {
                let (cx, cy) = (ox + (k % cols) as f32 * (gw + 8.0), gy + (k / cols) as f32 * (gh + 8.0));
                if cy > oy + ph { break; }
                let h = Hit::Style(sid.clone());
                let hk = t.mo.to(id(&format!("welh style {sid}"), 0), hov(&h) as u8 as f32, 150.0, OUT_CUBIC);
                let ok = t.mo.to(id(&format!("welo style {sid}"), 0), (cur == *sid) as u8 as f32, 240.0, OUT_CUBIC);
                pick_box(pm, cx, cy, gw, gh, r, ok, hk, &c, frame, 1.0, s);
                let tx = cx + 14.0 + (r - 16.0).max(0.0) * 0.3;
                p.text_k(pm, name, tx * s, (cy + if desc.is_empty() { 36.0 } else { 27.0 }) * s, 15.0 * s, crate::draw::lerp(c.text, c.on_acc_cont, ok), 5);
                if !desc.is_empty() {
                    let d = elided(p, desc, 11.0 * s, (cx + gw - 14.0 - tx) * s, 0);
                    p.text_k(pm, &d, tx * s, (cy + 47.0) * s, 11.0 * s, crate::draw::lerp(c.sub, c.on_acc_cont, ok), 0);
                }
                if ok > 0.01 { glyph_f(p, pm, "check_circle", cx + gw - 17.0, cy + 17.0, 18.0 * (0.6 + 0.4 * out_back(ok)), alpha(c.accent, ok), s, true); }
                hits.push((cx, cy, gw, gh, h));
            }
        }
        2 => {
            // your real bar on a little screen (as tall as the room left lets it be), and the five
            // styles as cards with the bar drawn in each: Settings' own parts (barpage.rs, pages.rs)
            let y = head(p, pm, &c, "Your bar", "Five ways to wear it. This is your real bar, as it looks now:", ox, oy, pw, s);
            let st = t.bar.get_or_insert_with(|| Box::new(crate::prefs::Prefs::new("bar")));
            st.v = v.clone();
            st.hover = match hover { Some(Hit::Bar(b)) => Some(crate::prefs::Hit::Set("bar.style", b)), _ => None };
            let ih = crate::island::Spec::of(v).height as f32;
            let styles_h = 156.0;
            // (what the preview is besides its screen: its box's padding, the stand, the bar at its real size, its note)
            let chrome = 18.0 + 14.0 + 19.0 + 14.0 + (ih + 40.0) + 6.0 + 14.0 + 12.0;
            let cap = (oy + ph - y - 14.0 - styles_h - chrome).clamp(80.0, 250.0);
            let mut their: Vec<(f32, f32, f32, f32, crate::prefs::Hit)> = Vec::new();
            crate::pages::preview_cap(Some(cap));
            let h1 = crate::barpage::part(p, Some(pm), "bar:preview", ox, y, pw, s, st, &mut their);
            crate::pages::preview_cap(None);
            their.clear();
            crate::barpage::part(p, Some(pm), "barstyles", ox, y + h1 + 14.0, pw, s, st, &mut their);
            for h in their { if let crate::prefs::Hit::Set("bar.style", b) = h.4 { hits.push((h.0, h.1, h.2, h.3, Hit::Bar(b))); } }
        }
        3 => {
            let y = head(p, pm, &c, "The dock", "Your apps along the bottom. Hold an app (or the dock) for a moment to rearrange it, add or remove apps.", ox, oy, pw, s);
            let on = get("dock.enabled").as_bool() != Some(false);
            let ok = t.mo.to(id("weldock", 0), on as u8 as f32, 220.0, OUT_CUBIC);
            crate::cc::toggle(p, pm, ox, y, on, s);
            p.text_k(pm, "Use the dock", (ox + 52.0 + 10.0) * s, (y + 16.0) * s, 13.0 * s, c.text, 5);
            hits.push((ox, y, 62.0 + p.width_k("Use the dock", 13.0 * s, 5) / s, 32.0, Hit::DockOn));
            let y2 = y + 32.0 + 14.0;
            p.text_k(pm, "When it shows", ox * s, (y2 + 7.0) * s, 11.0 * s, c.sub, 0);
            // the four ways, two across: an icon in its bubble, the name, a line; fainter with the dock off
            let cur = get("dock.show").as_str().unwrap_or("empty").to_string();
            let (gw, gh) = ((pw - 10.0) / 2.0, 76.0);
            let gy = y2 + 14.0 + 14.0;
            let dim = 0.4 + 0.6 * ok;
            let r = crate::draw::theme_corner(gh, 0.0);
            for (k, (did, name, desc)) in DOCK.iter().enumerate() {
                let (cx, cy) = (ox + (k % 2) as f32 * (gw + 10.0), gy + (k / 2) as f32 * (gh + 10.0));
                let h = Hit::DockShow(did);
                let hk = t.mo.to(id(&format!("welh dock {did}"), 0), (hov(&h) && on) as u8 as f32, 150.0, OUT_CUBIC);
                let pk = t.mo.to(id(&format!("welo dock {did}"), 0), (cur == *did) as u8 as f32, 240.0, OUT_CUBIC);
                pick_box(pm, cx, cy, gw, gh, r, pk, hk, &c, frame, dim, s);
                crate::prefs::bubble(p, pm, DOCK_ICONS[k], cx + 16.0 + 21.0, cy + gh / 2.0, 42.0, crate::draw::theme_corner(42.0, 4.0), alpha(c.control, dim), alpha(c.text, dim), s, 0.0, 1.0);
                let tx = cx + 16.0 + 42.0 + 14.0;
                p.text_k(pm, name, tx * s, (cy + 29.0) * s, 15.0 * s, alpha(crate::draw::lerp(c.text, c.on_acc_cont, pk), dim), 5);
                let d = elided(p, desc, 12.0 * s, (cx + gw - 14.0 - tx) * s, 0);
                p.text_k(pm, &d, tx * s, (cy + 49.0) * s, 12.0 * s, alpha(crate::draw::lerp(c.sub, c.on_acc_cont, pk), dim), 0);
                if on { hits.push((cx, cy, gw, gh, h)); }
            }
        }
        4 => {
            let y = head(p, pm, &c, "Getting around", &format!("The keys worth knowing (yours, from {}'s config), and a few things to try.", if crate::hypr::here() { "Hyprland" } else { "niri" }), ox, oy, pw, s);
            // your keys, two across: what it is, a line, and the keys as keycaps
            let (gw, gh) = ((pw - 10.0) / 2.0, 50.0);
            let r = crate::draw::theme_corner(gh, 6.0);
            let cap_r = if crate::draw::look().square { 0.0 } else { 7.0 };
            let keys = t.keys.clone();
            for (k, (i, keys)) in keys.iter().enumerate() {
                let (ic, name, _, desc) = SHORTCUTS[*i];
                // (each row arriving a little after the one before)
                let a = t.mo.arrive(id("welkey", k), 0.0, 1.0, 40.0 * k as f32, 320.0, OUT_CUBIC);
                let (cx, cy) = (ox + (k % 2) as f32 * (gw + 10.0), y + (k / 2) as f32 * (gh + 8.0) + 10.0 * (1.0 - a));
                Painter::pill(pm, cx * s, cy * s, gw * s, gh * s, r * s, alpha(c.container, a));
                glyph_f(p, pm, ic, cx + 12.0 + 10.0, cy + gh / 2.0, 20.0, alpha(c.accent, a), s, false);
                let mut kx = cx + gw - 10.0;
                for key in keys.split(" + ").collect::<Vec<_>>().iter().rev() {
                    let tw = p.width_k(key, 11.0 * s, 5) / s;
                    let kw_ = (tw + 14.0).max(26.0);
                    kx -= kw_;
                    crate::prefs::boxed(pm, kx, cy + 12.0, kw_, 26.0, cap_r, alpha(c.control, a), 1.0, alpha(c.text, 0.15 * a), s);
                    Painter::pill(pm, (kx + 1.0) * s, (cy + 12.0 + 22.0) * s, (kw_ - 2.0) * s, 3.0 * s, 1.5 * s, alpha(Color::BLACK, 0.25 * a));
                    p.text_k(pm, key, (kx + (kw_ - tw) / 2.0) * s, (cy + 12.0 + 12.0) * s, 11.0 * s, alpha(c.text, a), 5);
                    kx -= 4.0;
                }
                let tx = cx + 12.0 + 20.0 + 12.0;
                p.text_k(pm, name, tx * s, (cy + 17.0) * s, 13.0 * s, alpha(c.text, a), 5);
                let d = elided(p, desc, 11.0 * s, (kx - 6.0 - tx).max(20.0) * s, 0);
                p.text_k(pm, &d, tx * s, (cy + 34.0) * s, 11.0 * s, alpha(c.sub, a), 0);
            }
            let rows = t.keys.len().div_ceil(2) as f32;
            let mut ty = if t.keys.is_empty() {
                p.text_k(pm, "Monolith's keys weren't found in your config: Settings → Keyboard shortcuts lists them all.", ox * s, (y + 8.0) * s, 13.0 * s, c.sub, 0);
                y + 16.0 + 14.0
            } else { y + rows * (gh + 8.0) - 8.0 + 14.0 };
            // a few things to try, as chips
            let mut tx = ox;
            let chip_r = if crate::draw::look().square { 0.0 } else { 17.0 };
            for (ic, tip) in TIPS {
                let w = p.width(tip, 12.0 * s) / s + 24.0 + 16.0 + 8.0;
                if tx + w > ox + pw + 0.5 && tx > ox { tx = ox; ty += 34.0 + 8.0; }
                Painter::pill(pm, tx * s, ty * s, w * s, 34.0 * s, chip_r * s, alpha(c.accent, 0.12));
                glyph_f(p, pm, ic, tx + 12.0 + 8.0, ty + 17.0, 16.0, c.accent, s, false);
                p.text_k(pm, tip, (tx + 12.0 + 16.0 + 8.0) * s, (ty + 17.0) * s, 12.0 * s, c.text, 0);
                tx += w + 8.0;
            }
        }
        _ => {
            // all of it in the middle of the page: the check, the words, the two buttons
            let lines = balanced(p, "Enjoy Monolith. Settings has everything else: themes, fonts, widgets, the lock screen, displays, keyboard and more. This tour is in Settings → General → Updates & about whenever you want it again.", 15.0 * s, pw.min(560.0) * s);
            let total = 96.0 + 18.0 + 46.0 + 18.0 + lines.len() as f32 * 20.0 + 18.0 + 40.0;
            let top = oy + ((ph - total) / 2.0).max(0.0);
            // the moment it's reached: the check spins in fast, then zooms in and back out
            let k = if moving { since(t.done_at, 1300.0) } else { 1.0 };
            let sg = |a: f32, b: f32| seg(k, a, b);
            let zoom = 0.28 * out_cubic(sg(0.6, 0.72)) - 0.28 * in_out_cubic(sg(0.72, 0.95));
            let sc = 0.6 + 0.4 * out_cubic(sg(0.0, 0.2)) + zoom;
            let (ccx, ccy) = (mid_x, top + 48.0);
            let r = 48.0 * sc;
            let rr = if crate::draw::look().square { 0.0 } else { r };
            glow(pm, ccx - r, ccy - r, 2.0 * r, 2.0 * r, rr, 40.0 + 30.0 * (zoom / 0.28), with_alpha(c.accent, 0.6), s);
            Painter::pill(pm, (ccx - r) * s, (ccy - r) * s, 2.0 * r * s, 2.0 * r * s, rr * s, c.accent);
            // three fast turns, slowing to a stop (the tick drawn as two strokes, turned)
            let rot = (-1080.0 * (1.0 - out_cubic(sg(0.0, 0.6)))).to_radians();
            let ck = (0.4 + 0.6 * out_cubic(sg(0.0, 0.3))) * sc * 48.0 / 44.0;
            let pts = [(-16.0f32, 1.0f32), (-5.0, 12.0), (17.0, -11.0)].map(|(x, y)| { let (sn, cs) = rot.sin_cos(); (ccx + (x * cs - y * sn) * ck, ccy + (x * sn + y * cs) * ck) });
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(pts[0].0 * s, pts[0].1 * s); pb.line_to(pts[1].0 * s, pts[1].1 * s); pb.line_to(pts[2].0 * s, pts[2].1 * s);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(c.on_accent);
                pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 7.0 * ck * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None);
            }
            let title = "You're all set";
            let ta = out_cubic(sg(0.15, 0.45));
            let tw = p.width_k(title, 38.0 * s, 3) / s;
            let ty = top + 96.0 + 18.0;
            p.text_k(pm, title, (mid_x - tw / 2.0) * s, (ty + 23.0 + 14.0 * (1.0 - ta)) * s, 38.0 * s, alpha(c.text, ta), 3);
            let la = out_cubic(sg(0.25, 0.55));
            let mut y = ty + 46.0 + 18.0 + 12.0 * (1.0 - la);
            for l in &lines {
                let lw2 = p.width(l, 15.0 * s) / s;
                p.text_k(pm, l, (mid_x - lw2 / 2.0) * s, (y + 10.0) * s, 15.0 * s, alpha(c.sub, la), 0);
                y += 20.0;
            }
            let ba = out_back(sg(0.35, 0.7));
            let a = ba.clamp(0.0, 1.0);
            let by = top + total - 40.0 + 16.0 * (1.0 - ba);
            let ws = [crate::prefs::button_w(p, "Open Settings", "settings", s), crate::prefs::button_w(p, "Start using Monolith", "rocket_launch", s)];
            let mut bx = mid_x - (ws[0] + 10.0 + ws[1]) / 2.0;
            for (kk, (label, ic, h, prim)) in [("Open Settings", "settings", Hit::Settings, false), ("Start using Monolith", "rocket_launch", Hit::Done, true)].into_iter().enumerate() {
                let hk = t.mo.to(id("welfin", kk), hov(&h) as u8 as f32, 150.0, OUT_CUBIC);
                crate::prefs::button(p, pm, bx, by + 20.0, ws[kk], label, ic, alpha(if prim { c.accent } else { c.control }, a), alpha(if prim { c.on_accent } else { c.text }, a), hk, 0.0, s);
                hits.push((bx, by, ws[kk], 40.0, h));
                bx += ws[kk] + 10.0;
            }
        }
    }
}
