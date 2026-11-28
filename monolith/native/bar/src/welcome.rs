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
const CW: f32 = 820.0;
const CH: f32 = 560.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Skip, Back, Next, Dot(usize), Mode(&'static str), Style(String), Wallpaper, Bar(&'static str), DockOn, DockShow(&'static str), Settings, Done }

pub const BARS: &[(&str, &str, &str)] = &[("island", "Island", "One pill hanging from the top"), ("fill", "Fill", "A bar along the top edge"),
    ("frame", "Frame", "The bar and a border round the screen"), ("solid", "Solid", "One floating bar"), ("modular", "Modular", "Each section on its own pill")];
pub const DOCK: &[(&str, &str, &str)] = &[("dodge", "Dodge windows", "Up, and steps aside when a window is under it"), ("always", "Always", "Always there"),
    ("empty", "On empty workspaces", "When there's nothing open"), ("edge", "Only at the edge", "Touch the bottom of the screen")];
const SHORTCUTS: &[(&str, &str, &str, &str)] = &[
    ("search", "The launcher", "launcher", "Apps, files (/), commands (>), emoji (:)"),
    ("page_info", "Control center", "system", "Wi-Fi, sound, Bluetooth, night light, power"),
    ("settings", "Settings", "settings", "Everything that can change"),
    ("wallpaper", "Wallpapers", "wallpaper", "Your wallpapers; the colours follow"),
    ("content_paste", "Clipboard", "clipboard", "What you copied"),
    ("screenshot_region", "Screenshot", "screenshot", "Draw a box, or the whole screen"),
    ("deployed_code", "AppImages", "appimages", "Drop one and it's an app"),
    ("lock", "Lock", "lock", "The lock screen"),
    ("keyboard_command_key", "Every keybind", "cheatsheet", "All of them, searchable"),
];

/// the tour: where it is, the styles to pick from, your keys for the shortcuts, the backdrop; and
/// how it moves (the shell's timings): coming in and going, the intro, a page turning, the last
/// page's check, hovers and picks easing
pub struct Tour { pub step: usize, pub styles: Vec<(String, String)>, pub keys: Vec<(usize, String)>, pub back: Option<Pixmap>, pub who: String,
    pub opened: Instant, pub closing: Option<Instant>, intro: Option<Instant>, turn: Option<(usize, Instant)>, done_at: Option<Instant>,
    mo: Motion, bg: Option<(u32, u32, Vec<u8>)> }

impl Tour {
    pub fn new() -> Tour {
        let styles = crate::makepal::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().iter()
            .filter_map(|s| Some((s["id"].as_str()?.to_string(), s["name"].as_str().unwrap_or("").to_string()))).collect();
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
        Tour { step: 0, styles, keys, back: None, who, opened: Instant::now(), closing: None, intro: None, turn: None, done_at: None, mo: Motion::default(), bg: None }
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

fn lighter(c: Color, k: f32) -> Color { crate::draw::lerp(c, Color::from_rgba(1.0, 1.0, 1.0, c.alpha()).unwrap_or(c), k) }

/// the slab (the hello page's mark): accent, lighter at the top, a glow round it
fn slab(pm: &mut PixmapMut, x: f32, y: f32, s: f32, accent: Color, cont: Color, glow: f32, sheen: f32, sheen_y: f32, sheen_a: f32) {
    for (g, a) in [(22.0, 0.05), (14.0, 0.08), (7.0, 0.12)] {
        Painter::pill(pm, (x - g) * s, (y - g) * s, (84.0 + 2.0 * g) * s, (168.0 + 2.0 * g) * s, (18.0 + g) * s, alpha(accent, a * glow));
    }
    let r = crate::draw::theme_corner(84.0, 0.0).min(18.0);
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
            for (g, a) in [(14.0, 0.10), (7.0, 0.18), (3.0, 0.3)] { Painter::pill(&mut pm, (cx - lwid / 2.0) * s, (line_y - 1.0 - g) * s, lwid * s, (2.0 + 2.0 * g) * s, (1.0 + g) * s, alpha(accent, a * la)); }
            if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy((cx - lwid / 2.0) * s, 0.0), tiny_skia::Point::from_xy((cx + lwid / 2.0) * s, 0.0),
                vec![tiny_skia::GradientStop::new(0.0, alpha(Color::WHITE, 0.0)), tiny_skia::GradientStop::new(0.5, alpha(Color::WHITE, la)), tiny_skia::GradientStop::new(1.0, alpha(Color::WHITE, 0.0))], tiny_skia::SpreadMode::Pad, Transform::identity()) {
                let mut paint = tiny_skia::Paint::default(); paint.shader = sh;
                if let Some(r) = tiny_skia::Rect::from_xywh((cx - lwid / 2.0) * s, (line_y - 1.0) * s, lwid * s, 2.0 * s) { pm.fill_rect(r, &paint, Transform::identity(), None); }
            }
        }
    }

    // the card: unfolding out of the slab in the intro, rising a little as it comes in
    let unfold = if intro { out_expo(seg(clock, HIT, 2050.0)) } else { 1.0 };
    let (full_x, full_y) = (((lw - CW) / 2.0).round(), ((lh - CH) / 2.0).round() + 30.0 * (1.0 - fade));
    if clock >= HIT {
        let (cw, ch) = (84.0 + (CW - 84.0) * unfold, 168.0 + (CH - 168.0) * unfold);
        let r = 18.0 + 8.0 * unfold;
        Painter::pill(&mut pm, (cx - cw / 2.0) * s, (full_y + CH / 2.0 - ch / 2.0) * s, cw * s, ch * s, r * s, alpha(frame, fade));
    }
    let content = if intro { seg(clock, 1700.0, 2000.0) } else { 1.0 } * fade;

    // the pages, sliding sideways: each drawn on a card-sized layer, laid on cut to the pages' room
    let clip = (((full_x + 30.0) * s) as i32, ((full_y + 24.0) * s) as i32, ((full_x + CW - 30.0) * s) as i32, ((full_y + CH - 80.0) * s) as i32);
    if content > 0.0 {
        let (pw, ph) = ((CW * s).ceil() as u32, (CH * s).ceil() as u32);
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
            page(p, &mut layer.as_mut(), s, t, step, v, if step == t.step { hover } else { None }, &mut lhits, clock);
            over(&mut pm, &layer, ((full_x + dx) * s).round() as i32, (full_y * s).round() as i32, clip, a * content);
            if step == t.step && !intro { hits.extend(lhits.into_iter().map(|h| (h.0 + full_x, h.1 + full_y, h.2, h.3, h.4))); }
        }
    }

    // the way through: skip · the steps · back / next, rising in piece by piece at the end of the intro
    if content > 0.0 {
        let nav = |k: f32| if intro { out_back(seg(clock, 2950.0 + k * 110.0, 3450.0 + k * 110.0)) } else { 1.0 };
        let (x0, y0) = (full_x, full_y);
        let (px0, pw) = (x0 + 40.0, CW - 80.0);
        let last = t.step + 1 >= STEPS;
        let fy = y0 + CH - 58.0;
        let n0 = nav(0.0);
        let skip_a = t.mo.to(id("welskip", 0), (!last) as u8 as f32, 220.0, OUT_CUBIC);
        if skip_a > 0.01 {
            let hk = t.mo.to(id("welhov", 0), (hover == Some(&Hit::Skip)) as u8 as f32, 150.0, OUT_CUBIC);
            let ya = fy + 26.0 * (1.0 - n0);
            p.text_k(&mut pm, "Skip", (px0 + 4.0) * s, (ya + 18.0) * s, 13.0 * s, alpha(crate::draw::lerp(sub, text, hk), content * n0.min(1.0) * skip_a), 0);
            if !last { hits.push((px0 - 6.0, fy, 60.0, 36.0, Hit::Skip)); }
        }
        let n1 = nav(1.0);
        let dots_w = STEPS as f32 * 16.0 + 8.0;
        let mut dx = lw / 2.0 - dots_w / 2.0;
        for k in 0..STEPS {
            let on = t.mo.to(id("weldot", k), (k == t.step) as u8 as f32, 260.0, OUT_CUBIC);
            let passed = t.mo.to(id("welpass", k), (k <= t.step) as u8 as f32, 260.0, OUT_CUBIC);
            let dw = 6.0 + 8.0 * on;
            Painter::pill(&mut pm, dx * s, (fy + 15.0 + 26.0 * (1.0 - n1)) * s, dw * s, 6.0 * s, 3.0 * s, alpha(crate::draw::lerp(alpha(text, 0.3), accent, passed), content * n1.min(1.0)));
            hits.push((dx - 4.0, fy + 6.0, dw + 8.0, 24.0, Hit::Dot(k)));
            dx += dw + 10.0;
        }
        let n2 = nav(2.0);
        let ya = fy + 26.0 * (1.0 - n2);
        let na = content * n2.min(1.0);
        let next_a = t.mo.to(id("welnext", 0), (!last) as u8 as f32, 220.0, OUT_CUBIC);
        let nw = if t.step == 0 { 128.0 } else { 110.0 };
        let nx = px0 + pw - nw;
        if next_a > 0.01 {
            let hk = t.mo.to(id("welhov", 1), (hover == Some(&Hit::Next)) as u8 as f32, 150.0, OUT_CUBIC);
            let grow = 2.0 * hk;
            Painter::pill(&mut pm, (nx - grow) * s, (ya - grow / 2.0) * s, (nw + 2.0 * grow) * s, (38.0 + grow) * s, 12.0 * s, alpha(lighter(accent, 0.12 * hk), na * next_a));
            p.text_k(&mut pm, if t.step == 0 { "Let's go" } else { "Next" }, (nx + 22.0) * s, (ya + 19.0) * s, 13.0 * s, alpha(on_accent, na * next_a), 5);
            glyph_f(p, &mut pm, "arrow_forward", nx + nw - 22.0 + 3.0 * hk, ya + 19.0, 17.0, alpha(on_accent, na * next_a), s, true);
            if !last { hits.push((nx, fy, nw, 38.0, Hit::Next)); }
        }
        let back_a = t.mo.to(id("welback", 0), (t.step > 0 && !last) as u8 as f32, 220.0, OUT_CUBIC);
        if back_a > 0.01 {
            let bx = nx - 106.0 + 10.0 * (1.0 - back_a);
            let hk = t.mo.to(id("welhov", 2), (hover == Some(&Hit::Back)) as u8 as f32, 150.0, OUT_CUBIC);
            Painter::pill(&mut pm, bx * s, ya * s, 96.0 * s, 38.0 * s, 12.0 * s, alpha(crate::draw::lerp(high, highest, hk), na * back_a));
            glyph_f(p, &mut pm, "arrow_back", bx + 22.0 - 3.0 * hk, ya + 19.0, 17.0, alpha(text, na * back_a), s, false);
            p.text_k(&mut pm, "Back", (bx + 38.0) * s, (ya + 19.0) * s, 13.0 * s, alpha(text, na * back_a), 0);
            if t.step > 0 && !last { hits.push((bx, fy, 96.0, 38.0, Hit::Back)); }
        }
    }

    // the intro's slab: rising out of the line (cut off at it), a pop at the hit, then floating up
    // to its place on the hello page
    if intro && clock < 2350.0 {
        let rise = out_cubic(seg(clock, 300.0, 1200.0));
        let pop = (std::f32::consts::PI * seg(clock, HIT - 150.0, HIT + 450.0)).sin();
        let travel = out_cubic(seg(clock, 1650.0, 2350.0));
        let (to_x, to_y) = (full_x + CW / 2.0 - 42.0, full_y + 60.0);
        let (sx, sy) = (cx - 42.0 + (to_x - (cx - 42.0)) * travel, line_y - 168.0 * rise + (to_y - (line_y - 168.0)) * travel);
        let sheen = 0.25 * rise * (1.0 - seg(clock, HIT, 1900.0));
        if clock < HIT {
            // (cut at the line: drawn on a layer, only what's above it laid on)
            if let Some(mut layer) = Pixmap::new(w, h) {
                slab(&mut layer.as_mut(), sx, sy, s, accent, cont, 0.6 + 0.2 * pop, sheen, 0.0, 0.0);
                over(&mut pm, &layer, 0, 0, (0, 0, w as i32, (line_y * s) as i32), fade);
            }
        } else {
            let k = 1.0 + 0.03 * pop;
            slab(&mut pm, sx - 42.0 * (k - 1.0), sy - 84.0 * (k - 1.0), s * 1.0, accent, cont, 0.6 + 0.2 * pop, sheen, 0.0, 0.0);
        }
    }

    // (it all comes in and goes together)
    if fade < 0.999 {
        let k = (fade.clamp(0.0, 1.0) * 256.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k >> 8) as u8; }
    }
    hits
}

/// one page, on a card-sized layer (card coordinates); its buttons into `hits`
#[allow(clippy::too_many_arguments)]
fn page(p: &mut Painter, pm: &mut PixmapMut, s: f32, t: &mut Tour, step: usize, v: &Value, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, clock: f32) {
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let frame = c.frame();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let acc_cont = c.m("primary_container", (60, 60, 60), 1.0);
    let glint = lighter(accent, 0.45);
    let (x0, y0, lw) = (0.0f32, 0.0f32, CW);
    let (px0, pw) = (x0 + 40.0, CW - 80.0);
    let now = t.opened.elapsed().as_secs_f32() * 1000.0;
    let moving = crate::draw::anim_speed() > 0.0;
    let hov = |h: &Hit| hover == Some(h);
    let head = |p: &mut Painter, pm: &mut PixmapMut, title: &str, line: &str| -> f32 {
        p.text_k(pm, title, px0 * s, (y0 + 62.0) * s, 30.0 * s, text, 3);
        let mut y = y0 + 98.0;
        for l in wrap(p, line, 13.0 * s, pw * s) { p.text_k(pm, &l, px0 * s, y * s, 13.0 * s, sub, 0); y += 19.0; }
        y + 12.0
    };
    // a choice card: its name, a line; hover and being picked ease in
    let choice = |p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, key: &str, x: f32, y: f32, cw: f32, ch: f32, name: &str, desc: &str, on: bool, hot: bool| {
        let hk = mo.to(id(&format!("welh {key}"), 0), hot as u8 as f32, 150.0, OUT_CUBIC);
        let ok = mo.to(id(&format!("welo {key}"), 0), on as u8 as f32, 240.0, OUT_CUBIC);
        let lift = 1.5 * hk;
        let (x, y, cw, ch) = (x - lift, y - lift, cw + 2.0 * lift, ch + 2.0 * lift);
        Painter::pill(pm, x * s, y * s, cw * s, ch * s, 14.0 * s, crate::draw::lerp(crate::draw::lerp(high, highest, hk), accent, ok));
        if ok > 0.01 { Painter::pill(pm, (x + 2.0) * s, (y + 2.0) * s, (cw - 4.0) * s, (ch - 4.0) * s, 12.0 * s, alpha(acc_cont, ok)); }
        p.text_k(pm, name, (x + 14.0) * s, (y + ch / 2.0 - (if desc.is_empty() { 0.0 } else { 9.0 })) * s, 13.5 * s, text, 5);
        if !desc.is_empty() {
            let mut d = desc.to_string();
            while p.width(&d, 11.0 * s) / s > cw - 40.0 && d.chars().count() > 1 { d.pop(); }
            if d != desc { d.push('…'); }
            p.text_k(pm, &d, (x + 14.0) * s, (y + ch / 2.0 + 10.0) * s, 11.0 * s, sub, 0);
        }
        if ok > 0.01 { glyph_f(p, pm, "check_circle", x + cw - 18.0, y + 18.0, 18.0 * (0.6 + 0.4 * out_back(ok)), alpha(accent, ok), s, true); }
    };
    let get = |k: &str| { let mut cur = v; for part in k.split('.') { cur = &cur[part]; } cur.clone() };
    match step {
        0 => {
            // the mark: the slab, floating gently, a shadow under it (the intro's slab lands here)
            if clock >= 2350.0 {
                let bob = if moving { in_out_sine(((now / 2600.0) % 2.0).min(2.0 - (now / 2600.0) % 2.0)) } else { 0.0 };
                let (sx, sy) = (lw / 2.0 - 42.0, y0 + 60.0);
                let sw = 96.0 - 16.0 * bob;
                Painter::pill(pm, (lw / 2.0 - sw / 2.0) * s, (sy + 174.0) * s, sw * s, 10.0 * s, 5.0 * s, alpha(Color::BLACK, 0.25 - 0.08 * bob));
                slab(pm, sx, sy - 10.0 * bob, s, accent, acc_cont, 0.7 + 0.35 * bob, 0.0, (168.0 + 40.0) * bob - 40.0, 0.18);
            }
            // the title, letter by letter, each rising in after the one before; a shine runs
            // across it in the intro, then now and then
            let title = if t.who.is_empty() { "Welcome to Monolith".to_string() } else { format!("Welcome to Monolith, {}", t.who) };
            let tw = p.width_k(&title, 34.0 * s, 3) / s;
            let n = title.chars().count() as f32;
            let shine = if clock < INTRO { seg(clock, 2900.0, 3600.0) } else if moving { let c7 = (now % 7100.0) - 6000.0; if c7 > 0.0 { in_out_sine(c7 / 1100.0) } else { 0.0 } } else { 0.0 };
            let mut x = lw / 2.0 - tw / 2.0;
            let mut prefix = String::new();
            for (i, ch) in title.chars().enumerate() {
                let pk = if clock < INTRO { out_cubic(seg(clock, 2050.0 + i as f32 * 32.0, 2550.0 + i as f32 * 32.0)) } else { 1.0 };
                let g = (1.0 - (i as f32 - shine * (n + 8.0) + 4.0).abs() / 3.5).max(0.0) * if shine > 0.0 && shine < 1.0 { 1.0 } else { 0.0 };
                let cs = ch.to_string();
                prefix.push(ch);
                let nx = lw / 2.0 - tw / 2.0 + p.width_k(&prefix, 34.0 * s, 3) / s;
                if pk > 0.0 { p.text_k(pm, &cs, x * s, (y0 + 300.0 + 28.0 * (1.0 - out_back(pk))) * s, 34.0 * s, alpha(crate::draw::lerp(text, glint, 0.9 * g), pk), 3); }
                x = nx;
            }
            let sp = if clock < INTRO { out_cubic(seg(clock, 2650.0, 3200.0)) } else { 1.0 };
            let mut y = y0 + 344.0 + 16.0 * (1.0 - sp);
            for l in wrap(p, "Your desktop, in one piece. A minute to make it yours: a look, a bar, a dock, and the few keys worth knowing. You can change all of it later in Settings.", 14.0 * s, 560.0 * s) {
                let lw2 = p.width(&l, 14.0 * s) / s;
                p.text_k(pm, &l, (lw / 2.0 - lw2 / 2.0) * s, y * s, 14.0 * s, alpha(sub, sp), 0);
                y += 22.0;
            }
        }
        1 => {
            let y = head(p, pm, "Your look", "Pick a style: it changes everything at once, right behind this card. The colours come from your wallpaper.");
            let mode = get("theme.mode").as_str().unwrap_or("dark").to_string();
            // dark or light: the picked one's highlight slides across
            let at = t.mo.to(id("welmode", 0), if mode == "light" { 1.0 } else { 0.0 }, 260.0, OUT_CUBIC);
            Painter::pill(pm, px0 * s, y * s, 186.0 * s, 34.0 * s, 10.0 * s, high);
            Painter::pill(pm, (px0 + 96.0 * at) * s, y * s, 90.0 * s, 34.0 * s, 10.0 * s, accent);
            let mut x = px0;
            for (k, (idm, label)) in [("dark", "Dark"), ("light", "Light")].into_iter().enumerate() {
                let on = 1.0 - (at - k as f32).abs().min(1.0);
                let tw = p.width(label, 12.5 * s) / s;
                p.text_k(pm, label, (x + 45.0 - tw / 2.0) * s, (y + 17.0) * s, 12.5 * s, crate::draw::lerp(text, on_accent, on), 5);
                hits.push((x, y, 90.0, 34.0, Hit::Mode(idm)));
                x += 96.0;
            }
            let bx = px0 + pw - 190.0;
            let h = Hit::Wallpaper;
            let hk = t.mo.to(id("welh wall", 0), hov(&h) as u8 as f32, 150.0, OUT_CUBIC);
            Painter::pill(pm, bx * s, y * s, 190.0 * s, 34.0 * s, 10.0 * s, crate::draw::lerp(high, highest, hk));
            glyph_f(p, pm, "wallpaper", bx + 20.0, y + 17.0, 17.0, text, s, false);
            p.text_k(pm, "Choose a wallpaper", (bx + 36.0) * s, (y + 17.0) * s, 12.5 * s, text, 0);
            hits.push((bx, y, 190.0, 34.0, h));
            let cur = get("theme.style").as_str().unwrap_or("").to_string();
            let (cols, gw, gh) = (4usize, (pw - 30.0) / 4.0, 46.0);
            let gy = y + 50.0;
            let styles = t.styles.clone();
            for (k, (sid, name)) in styles.iter().enumerate().take(24) {
                let (cx, cy) = (px0 + (k % cols) as f32 * (gw + 10.0), gy + (k / cols) as f32 * (gh + 8.0));
                let h = Hit::Style(sid.clone());
                choice(p, pm, &mut t.mo, &format!("style {sid}"), cx, cy, gw, gh, name, "", cur == *sid, hov(&h));
                hits.push((cx, cy, gw, gh, h));
            }
        }
        2 => {
            let y = head(p, pm, "Your bar", "Five ways to wear it. It changes as you pick:");
            let cur = get("bar.style").as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if get("bar.shape").as_str() == Some("full") { "fill".into() } else { "island".into() });
            let (gw, gh) = ((pw - 10.0) / 2.0, 66.0);
            for (k, (bid, name, desc)) in BARS.iter().enumerate() {
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + (k / 2) as f32 * (gh + 10.0));
                let h = Hit::Bar(bid);
                choice(p, pm, &mut t.mo, &format!("bar {bid}"), cx, cy, gw, gh, name, desc, cur == *bid, hov(&h));
                hits.push((cx, cy, gw, gh, h));
            }
        }
        3 => {
            let y = head(p, pm, "The dock", "Your apps along the bottom. Hold an app for a moment to rearrange them, add or remove apps.");
            let on = get("dock.enabled").as_bool() != Some(false);
            let ok = t.mo.to(id("weldock", 0), on as u8 as f32, 220.0, OUT_CUBIC);
            Painter::pill(pm, px0 * s, y * s, pw * s, 52.0 * s, 14.0 * s, high);
            p.text_k(pm, "Use the dock", (px0 + 16.0) * s, (y + 26.0) * s, 13.5 * s, text, 5);
            let tx = px0 + pw - 70.0;
            Painter::pill(pm, tx * s, (y + 11.0) * s, 52.0 * s, 30.0 * s, 15.0 * s, crate::draw::lerp(highest, accent, ok));
            let kx = tx + 6.0 + 20.0 * ok;
            Painter::pill(pm, kx * s, (y + 15.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, crate::draw::lerp(sub, on_accent, ok));
            hits.push((px0, y, pw, 52.0, Hit::DockOn));
            p.text_k(pm, "When it shows", px0 * s, (y + 76.0) * s, 11.5 * s, sub, 0);
            let cur = get("dock.show").as_str().unwrap_or("empty").to_string();
            let (gw, gh) = ((pw - 10.0) / 2.0, 70.0);
            for (k, (did, name, desc)) in DOCK.iter().enumerate() {
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + 92.0 + (k / 2) as f32 * (gh + 10.0));
                let h = Hit::DockShow(did);
                choice(p, pm, &mut t.mo, &format!("dock {did}"), cx, cy, gw, gh, name, desc, cur == *did, hov(&h) && on);
                if on { hits.push((cx, cy, gw, gh, h)); }
            }
            if ok < 0.99 { Painter::pill(pm, px0 * s, (y + 88.0) * s, pw * s, 168.0 * s, 14.0 * s, alpha(frame, 0.6 * (1.0 - ok))); }
        }
        4 => {
            let y = head(p, pm, "Getting around", &format!("The keys worth knowing (yours, from {}'s config), and a few things to try.", if crate::hypr::here() { "Hyprland" } else { "niri" }));
            let (gw, gh) = ((pw - 10.0) / 2.0, 46.0);
            let keys = t.keys.clone();
            for (k, (i, keys)) in keys.iter().enumerate().take(10) {
                let (ic, name, _, desc) = SHORTCUTS[*i];
                // (each row arriving a little after the one before)
                let a = t.mo.arrive(id("welkey", k), 0.0, 1.0, 40.0 * k as f32, 320.0, OUT_CUBIC);
                let (cx, cy) = (px0 + (k % 2) as f32 * (gw + 10.0), y + (k / 2) as f32 * (gh + 8.0) + 10.0 * (1.0 - a));
                Painter::pill(pm, cx * s, cy * s, gw * s, gh * s, 12.0 * s, alpha(high, a));
                glyph_f(p, pm, ic, cx + 22.0, cy + gh / 2.0, 19.0, alpha(accent, a), s, false);
                p.text_k(pm, name, (cx + 42.0) * s, (cy + 16.0) * s, 12.5 * s, alpha(text, a), 5);
                let mut d = desc.to_string();
                while p.width(&d, 10.5 * s) / s > gw - 190.0 && d.chars().count() > 1 { d.pop(); }
                p.text_k(pm, &d, (cx + 42.0) * s, (cy + 32.0) * s, 10.5 * s, alpha(sub, a), 0);
                let mut kx = cx + gw - 10.0;
                for key in keys.split(" + ").collect::<Vec<_>>().iter().rev() {
                    let kw = (p.width(key, 10.5 * s) / s + 14.0).max(26.0);
                    kx -= kw;
                    Painter::pill(pm, kx * s, (cy + 10.0) * s, kw * s, 26.0 * s, 7.0 * s, alpha(highest, a));
                    let tw = p.width(key, 10.5 * s) / s;
                    p.text_k(pm, key, (kx + (kw - tw) / 2.0) * s, (cy + 22.0) * s, 10.5 * s, alpha(text, a), 5);
                    kx -= 4.0;
                }
            }
            if t.keys.is_empty() { p.text_k(pm, "Monolith's keys weren't found in your config: Settings → Keyboard shortcuts lists them all.", px0 * s, (y + 20.0) * s, 12.5 * s, sub, 0); }
        }
        _ => {
            // the moment it's reached: the check spins in fast, then zooms in and back out
            let k = if moving { since(t.done_at, 1300.0) } else { 1.0 };
            let sg = |a: f32, b: f32| seg(k, a, b);
            let zoom = 0.28 * out_cubic(sg(0.6, 0.72)) - 0.28 * in_out_cubic(sg(0.72, 0.95));
            let sc = 0.6 + 0.4 * out_cubic(sg(0.0, 0.2)) + zoom;
            let (ccx, ccy) = (lw / 2.0, y0 + 154.0);
            let r = 44.0 * sc;
            for (g, a) in [(26.0, 0.06), (16.0, 0.1), (8.0, 0.16)] { let gg = g * (1.0 + 2.0 * zoom); Painter::pill(pm, (ccx - r - gg) * s, (ccy - r - gg) * s, (2.0 * (r + gg)) * s, (2.0 * (r + gg)) * s, (r + gg) * s, alpha(accent, a)); }
            Painter::pill(pm, (ccx - r) * s, (ccy - r) * s, 2.0 * r * s, 2.0 * r * s, r * s, accent);
            // three fast turns, slowing to a stop (the tick drawn as two strokes, turned)
            let rot = (-1080.0 * (1.0 - out_cubic(sg(0.0, 0.6)))).to_radians();
            let ck = 52.0 * (0.4 + 0.6 * out_cubic(sg(0.0, 0.3))) / 52.0 * sc;
            let pts = [(-16.0f32, 1.0f32), (-5.0, 12.0), (17.0, -11.0)].map(|(x, y)| { let (sn, cs) = rot.sin_cos(); (ccx + (x * cs - y * sn) * ck, ccy + (x * sn + y * cs) * ck) });
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(pts[0].0 * s, pts[0].1 * s); pb.line_to(pts[1].0 * s, pts[1].1 * s); pb.line_to(pts[2].0 * s, pts[2].1 * s);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(on_accent);
                pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 7.0 * ck * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None);
            }
            let title = "You're all set";
            let ta = out_cubic(sg(0.15, 0.45));
            let tw = p.width_k(title, 38.0 * s, 3) / s;
            p.text_k(pm, title, (lw / 2.0 - tw / 2.0) * s, (y0 + 262.0 + 14.0 * (1.0 - ta)) * s, 38.0 * s, alpha(text, ta), 3);
            let la = out_cubic(sg(0.25, 0.55));
            let mut y = y0 + 304.0 + 12.0 * (1.0 - la);
            for l in wrap(p, "Enjoy Monolith. Settings has everything else: themes, fonts, widgets, the lock screen, displays, keyboard and more. This tour is in Settings → About.", 13.5 * s, 560.0 * s) {
                let lw2 = p.width(&l, 13.5 * s) / s;
                p.text_k(pm, &l, (lw / 2.0 - lw2 / 2.0) * s, y * s, 13.5 * s, alpha(sub, la), 0);
                y += 21.0;
            }
            let ba = out_back(sg(0.35, 0.7));
            let by = y0 + CH - 120.0 + 16.0 * (1.0 - ba);
            for (kk, (label, ic, h, prim)) in [("Open Settings", "settings", Hit::Settings, false), ("Start using Monolith", "rocket_launch", Hit::Done, true)].into_iter().enumerate() {
                let bw = p.width(label, 13.0 * s) / s + 56.0;
                let bx = if kk == 0 { lw / 2.0 - bw - 6.0 } else { lw / 2.0 + 6.0 };
                let hk = t.mo.to(id("welfin", kk), hov(&h) as u8 as f32, 150.0, OUT_CUBIC);
                let a = ba.clamp(0.0, 1.0);
                Painter::pill(pm, bx * s, by * s, bw * s, 42.0 * s, 12.0 * s, alpha(if prim { lighter(accent, 0.12 * hk) } else { crate::draw::lerp(high, highest, hk) }, a));
                glyph_f(p, pm, ic, bx + 24.0, by + 21.0, 18.0, alpha(if prim { on_accent } else { text }, a), s, prim);
                p.text_k(pm, label, (bx + 40.0) * s, (by + 21.0) * s, 13.0 * s, alpha(if prim { on_accent } else { text }, a), 5);
                hits.push((bx, by, bw, 42.0, h));
            }
        }
    }
}
