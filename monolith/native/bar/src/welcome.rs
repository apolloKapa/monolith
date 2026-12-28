//! Welcome to Monolith: shown the first time Monolith starts, with `monolith welcome`, or from
//! Settings → General → Updates & about.
//!
//! The whole screen, over your wallpaper (soft, under a deep veil). It opens on a monolith (one
//! flat block of the accent) rising out of a thin line in time with the chime, and the greeting
//! rises in under it; no glows, rings or colour fades (they looked made by a generator). After that, chapters down
//! the left (a line fills as you go; any of them can be clicked) and each chapter on a stage to
//! their right, its parts rising in one after the other:
//!
//!   Language (16, switched live: the welcome itself changes as you pick) · Your look (the styles
//!   as little windows in their own colours, dark or light, a wallpaper) · Your bar (your real bar,
//!   and its five styles) · The dock (each way of showing it drawn) · Feel (how it moves, how heavy
//!   it is: presets over Animations/Accessibility and Effects) · Keys (yours, from the compositor's
//!   config) · Ready (what you picked, and the way to Settings).
//!
//! Every choice applies at once and is written as the ordinary setting: Settings shows the same,
//! and running the welcome again changes only what's picked in it. Enter / → next, ← back, Esc
//! skips; a click or key during the intro skips the intro.
//!
//! Drawing: the backdrop is made once for a size and a look; a frame is only drawn while
//! something moves (the intro, a chapter turning, a hover easing, the finale, a sheen now and
//! then on the first page): otherwise nothing is drawn or sent at all.

use crate::i18n::Caps as _;
use std::time::Instant;

use serde_json::Value;
use tiny_skia::{Color, FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::{mid as id, Motion, Painter, OUT_CUBIC};
use crate::i18n::{tr, trf};

pub const STEPS: usize = 9;
/// the chapters, as the rail lists them
const CHAPTERS: [(&str, &str); STEPS] = [("waving_hand", "Welcome"), ("language", "Language"), ("person_pin", "Profile"), ("palette", "Your look"), ("view_carousel", "Your bar"),
    ("dock_to_bottom", "The dock"), ("tune", "Feel"), ("keyboard", "Keys"), ("check_circle", "Ready")];

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Skip, Back, Next, Dot(usize), Mode(&'static str), Style(String), Wallpaper, Bar(&'static str), DockOn, DockShow(&'static str), Settings, Done,
    Lang(&'static str), Starter(&'static str), Moves(&'static str), Perf(&'static str) }

pub const BARS: &[(&str, &str, &str)] = &[("island", "Island", "One pill hanging from the top"), ("fill", "Fill", "A bar along the top edge"),
    ("frame", "Frame", "The bar and a border round the screen"), ("solid", "Solid", "One floating bar"), ("modular", "Modular", "Each section on its own pill")];
pub const DOCK: &[(&str, &str, &str)] = &[("dodge", "Dodge windows", "Up, and steps aside when a window is under it"), ("always", "Always", "Always there"),
    ("empty", "On empty workspaces", "When there's nothing open"), ("edge", "Only at the edge", "Touch the bottom of the screen")];
/// how it moves: (id, name, what it's like, icon)
pub const MOVES: &[(&str, &str, &str, &str)] = &[("lively", "Lively", "Springy menus and pop-ups, with a little bounce", "animation"),
    ("gentle", "Gentle", "Smooth and quick, hardly any bounce", "waves"), ("calm", "Calm", "Soft fades only: nothing zooms, slides far or bounces", "self_improvement")];
/// how heavy it is
pub const PERF: &[(&str, &str, &str, &str)] = &[("best", "Best looks", "Blur behind panels, see-through panels and shadows", "auto_awesome"),
    ("balanced", "Balanced", "See-through panels and shadows, no blur", "tune"), ("light", "Lightweight", "Solid panels, no blur or shadows: easiest on older PCs", "speed")];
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

pub struct Tour { pub step: usize, pub keys: Vec<(usize, String)>, pub back: Option<Pixmap>, pub who: String,
    pub opened: Instant, pub closing: Option<Instant>, intro: Option<Instant>, turn: Option<(usize, Instant)>, done_at: Option<Instant>,
    /// when the chapter shown now came in (its parts rise in after it)
    entered: Instant,
    mo: Motion, was_moving: bool,
    /// the backdrop for a size and a look, and the soft wallpaper under it
    bg: Option<(String, Vec<u8>)>, wall: Option<(u32, u32, Vec<u8>)>,
    /// the chapter going while another comes in, drawn once into this
    out_layer: Option<(usize, Pixmap)>,
    /// what the last frame was drawn for: when nothing differs and nothing moves, no frame
    sig: Option<String>, last_hits: Vec<(f32, f32, f32, f32, Hit)>,
    /// nothing drawn this time (the frame on screen is still right)
    pub skip: bool,
    /// what of the frame changed (None: all of it)
    pub damage: Option<Vec<(i32, i32, i32, i32)>>,
    /// the pointer on a "how it moves" card since: its little demo plays while it's there
    demo: Option<(&'static str, Instant)>,
    /// all the settings from before the first starting profile was picked here ("No profile" puts the
    /// look back), and the profile the last pick was kept as, when it wasn't there before
    pub before: Option<Value>, pub kept: Option<String>,
    /// the profiles' pictures at the size they're shown
    shots: Vec<(&'static str, Pixmap)>,
    /// the profile the settings were on, and which of the starting ones that is
    on: Option<(String, &'static str)>,
    /// the bar chapter's preview and style cards are Settings' own (barpage.rs): what they keep
    bar: Option<Box<crate::prefs::Prefs>> }

impl Tour {
    pub fn new() -> Tour {
        // (each shortcut's keys: the simplest bind whose action names it)
        let items: Vec<Value> = crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/keys.py")).arg("list").stderr(std::process::Stdio::null()).output().ok())
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
        let keys = SHORTCUTS.iter().enumerate().filter_map(|(i, (_, _, token, _))| {
            let mut found: Vec<&Value> = items.iter().filter(|it| it["off"].as_bool() != Some(true)).filter(|it| { let a = it["action"].as_str().unwrap_or(""); a.split(|c: char| !c.is_alphanumeric()).any(|w| w == *token) }).collect();
            found.sort_by_key(|it| it["label"].as_str().unwrap_or("").matches('+').count());
            found.first().and_then(|it| it["label"].as_str()).map(|l| (i, l.to_string()))
        }).collect();
        let who = std::env::var("USER").unwrap_or_default();
        let who = { let mut c = who.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
        Tour { step: 0, keys, back: None, who, opened: Instant::now(), closing: None, intro: None, turn: None, done_at: None, entered: Instant::now() - std::time::Duration::from_secs(5),
            mo: Motion::default(), was_moving: false, bg: None, wall: None, out_layer: None, sig: None, last_hits: Vec::new(), skip: false, damage: None, demo: None, before: None, kept: None, shots: Vec::new(), on: None, bar: None }
    }
    /// the intro plays (from the first page, with animations on)
    pub fn play_intro(&mut self) { if crate::draw::anim_speed() > 0.0 { self.intro = Some(Instant::now()); self.step = 0; self.entered = Instant::now(); } }
    pub fn in_intro(&self) -> bool { self.clock() < INTRO }
    pub fn skip_intro(&mut self) { self.intro = None; self.sig = None; }
    /// another chapter: the one shown drifts up and away, the new one's parts rise in
    pub fn go_to(&mut self, step: usize) {
        let step = step.min(STEPS - 1);
        if step == self.step { return; }
        if crate::draw::anim_speed() > 0.0 { self.turn = Some((self.step, Instant::now())); }
        self.out_layer = None;
        self.step = step;
        self.entered = Instant::now();
        self.demo = None;
        if step == STEPS - 1 { self.done_at = Some(Instant::now()); }
    }
    /// what's behind changed (another look, another wallpaper): drawn anew
    pub fn relook(&mut self, back: Option<Pixmap>) { self.back = back; self.bg = None; self.wall = None; self.sig = None; self.out_layer = None; }
    pub fn close(&mut self) { if self.closing.is_none() { self.closing = Some(Instant::now()); } }
    /// gone once it's faded out
    pub fn gone(&self) -> bool { self.closing.is_some_and(|c| c.elapsed().as_secs_f32() * 1000.0 >= ms(420.0)) || (self.closing.is_some() && crate::draw::anim_speed() <= 0.0) }
    /// the intro's clock (ms): everything in it keeps time with its sound
    fn clock(&self) -> f32 { self.intro.map_or(INTRO, |t| (t.elapsed().as_secs_f32() * 1000.0).min(INTRO)) }
}

/// the intro's length, and the moment the monolith lands (the chime's hit)
const INTRO: f32 = 3300.0;
const HIT: f32 = 1250.0;
/// a length at the animation speed (ms)
fn ms(x: f32) -> f32 { let k = crate::draw::anim_speed(); if k > 0.0 { x / k } else { 0.0 } }
fn seg(c: f32, a: f32, b: f32) -> f32 { if b <= a { return if c >= b { 1.0 } else { 0.0 }; } ((c - a) / (b - a)).clamp(0.0, 1.0) }
fn out_cubic(x: f32) -> f32 { 1.0 - (1.0 - x).powi(3) }
fn out_expo(x: f32) -> f32 { if x >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * x) } }
fn out_back(x: f32) -> f32 { crate::draw::out_back(x, 1.70158) }
fn in_out_sine(x: f32) -> f32 { 0.5 - 0.5 * (std::f32::consts::PI * x).cos() }
fn since(at: Option<Instant>, len: f32) -> f32 { at.map_or(1.0, |t| if ms(len) <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() * 1000.0 / ms(len)).min(1.0) }) }

/// the wallpaper soft as the backdrop (drawn small, then big)
pub fn backdrop(screen: &str) -> Option<Pixmap> {
    // (read at an eighth when it's a JPEG: a whole 33-megapixel photo was read for this 96 x 54)
    let src = crate::wall::decode_for(&crate::wall::path_for(screen)?, 96, 54)?;
    let mut px = crate::wall::render_pixmap(&src, 96, 54)?;
    for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
    Some(px)
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
fn with_alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha(a.clamp(0.0, 1.0)); x }
fn lighter(c: Color, k: f32) -> Color { crate::draw::lerp(c, Color::from_rgba(1.0, 1.0, 1.0, c.alpha()).unwrap_or(c), k) }
fn lum(c: Color) -> f32 { 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue() }

/// the words of `t` that fit in `room` at `px`, as lines (CJK broken between characters)
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> Vec<String> {
    let t = tr(t);
    let mut out = Vec::new();
    let mut cur = String::new();
    for (sp, w) in crate::i18n::units(t) {
        let next = crate::i18n::join(&cur, (sp, w));
        if p.width_k(&next, px, k) > room && !cur.is_empty() { out.push(std::mem::replace(&mut cur, w.to_string())); } else { cur = next; }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// lines about as long as each other: no last line of one word
fn balanced(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> Vec<String> {
    let t = tr(t);
    let lines = wrap(p, t, px, room, k);
    if lines.len() < 2 { return lines; }
    let (mut lo, mut hi) = (room * 0.35, room);
    for _ in 0..12 { let mid = (lo + hi) / 2.0; if wrap(p, t, px, mid, k).len() <= lines.len() { hi = mid; } else { lo = mid; } }
    wrap(p, t, px, hi, k)
}

/// `t` cut to `room` with … when it's longer
fn elided(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> String { p.fit(t, px, k, room) }

/// the soft wallpaper at the screen's size: greyer and a little darker
fn build_wall(back: &Pixmap, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut pm = Pixmap::new(w, h)?;
    let k = (w as f32 / back.width() as f32).max(h as f32 / back.height() as f32) * 1.1;
    pm.draw_pixmap(0, 0, back.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, (w as f32 - back.width() as f32 * k) / 2.0, (h as f32 - back.height() as f32 * k) / 2.0), None);
    for px in pm.data_mut().chunks_exact_mut(4) {
        let g = 0.114 * px[0] as f32 + 0.587 * px[1] as f32 + 0.299 * px[2] as f32;
        for ch in px.iter_mut().take(3) { *ch = ((g + (*ch as f32 - g) * 0.3) * 0.9) as u8; }
    }
    Some(pm.take())
}

/// The backdrop: the soft wallpaper under a deep veil of the surface colour (deeper towards the
/// bottom and the edges), the accent glowing up from below a horizon, a faint second light high
/// on the left. Worked out a pixel at a time, once for a size and a look.
fn build_bg(p: &Painter, wall: Option<&[u8]>, w: u32, h: u32) -> Vec<u8> {
    let c = &p.colors;
    let surface = c.m("surface", (17, 17, 17), 1.0).to_color_u8();
    let (acc, ter) = (c.accent.to_color_u8(), c.m("tertiary", (200, 170, 255), 1.0).to_color_u8());
    let light = lum(c.m("surface", (17, 17, 17), 1.0)) > 0.5;
    let mut px = match wall.filter(|x| x.len() == (w * h * 4) as usize) { Some(x) => x.to_vec(), None => [surface.red(), surface.green(), surface.blue(), 255].repeat((w * h) as usize) };
    let (wf, hf) = (w as f32, h as f32);
    let su = [surface.red() as f32, surface.green() as f32, surface.blue() as f32];
    let ac = [acc.red() as f32, acc.green() as f32, acc.blue() as f32];
    let te = [ter.red() as f32, ter.green() as f32, ter.blue() as f32];
    // (the shell's colours are kept blue first, as the buffer is (draw::c): turned round once more,
    // a teal desktop had an olive backdrop)
    let (hx, hy, hrx, hry) = (wf * 0.5, hf * 1.04, wf * 0.78, hf * 0.5);
    let (tx, ty, tr_) = (wf * 0.1, hf * 0.05, wf * 0.42);
    // (no light of the accent in it: the welcome is flat, no glows)
    let glow_k = 0.0;
    for (y, row) in px.chunks_exact_mut(w as usize * 4).enumerate() {
        let fy = y as f32 / hf;
        let veil = if light { 0.70 + 0.16 * fy } else { 0.74 + 0.18 * fy };
        let dyh = (y as f32 - hy) / hry;
        let dyt = (y as f32 - ty) / tr_;
        for (x, o) in row.chunks_exact_mut(4).enumerate() {
            let fx = x as f32 / wf;
            // (the edges a little deeper)
            let edge = ((fx - 0.5).abs() * 2.0).powi(3) * 0.12;
            let v = (veil + edge).min(0.97);
            let dxh = (x as f32 - hx) / hrx;
            let gh = (1.0 - (dxh * dxh + dyh * dyh)).max(0.0);
            let gh = gh * gh * glow_k;
            let dxt = (x as f32 - tx) / tr_;
            let gt = (1.0 - (dxt * dxt + dyt * dyt)).max(0.0);
            let gt = gt * gt * 0.0;
            for ch in 0..3 {
                let base = o[ch] as f32 * (1.0 - v) + su[ch] * v;
                let lit = base + (ac[ch] - base) * gh + (te[ch] - base) * gt;
                o[ch] = lit.clamp(0.0, 255.0) as u8;
            }
            o[3] = 255;
        }
    }
    px
}

/// a picture laid over the canvas at `ox`,`oy` (pixels), at `k` (0..1)
fn over(dst: &mut PixmapMut, src: &Pixmap, ox: i32, oy: i32, k: f32) {
    let (w, h) = (dst.width() as i32, dst.height() as i32);
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    if k == 0 { return; }
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (ox.max(0), (ox + sw).min(w));
    let (y0, y1) = (oy.max(0), (oy + sh).min(h));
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

/// A soft light round a rounded box, fading out over `spread`: only the ring that shows is gone
/// over, from `inner` inside the box's edge outwards
#[allow(clippy::too_many_arguments)]
#[allow(unused_variables)]
fn glow(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, spread: f32, inner: f32, col: Color, s: f32) {
    // (no glows any more: it looked made by a generator. Kept so its callers stay as they are)
    if !col.is_opaque() || col.is_opaque() { return; }
    if col.alpha() <= 0.004 || spread <= 0.0 || w <= 0.0 || h <= 0.0 { return; }
    let (x, y, w, h, sp, inn) = (x * s, y * s, w * s, h * s, spread * s, inner * s);
    let r = (r * s).min(w / 2.0).min(h / 2.0).max(0.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = (((x - sp).floor() as i32).max(0), ((y - sp).floor() as i32).max(0), ((x + w + sp).ceil() as i32).min(cw), ((y + h + sp).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    let (mx, my, hx, hy) = (x + w / 2.0, y + h / 2.0, w / 2.0 - r, h / 2.0 - r);
    let top = (1.2 * col.alpha()).min(1.0);
    let (cr, cg, cb) = (col.red() * 255.0, col.green() * 255.0, col.blue() * 255.0);
    let m = r.max(inn);
    let (lx, rx) = (((x + m).ceil() as i32).clamp(x0, x1), ((x + w - m).floor() as i32).clamp(x0, x1));
    let data = pm.data_mut();
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let qy = (fy - my).abs() - hy;
        let spans = if fy > y + m && fy < y + h - m && lx < rx { [(x0, lx), (rx, x1)] } else { [(x0, x1), (0, 0)] };
        for (a, b) in spans {
            for px in a..b {
                let qx = (px as f32 + 0.5 - mx).abs() - hx;
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                if d >= sp || d < -inn { continue; }
                let k = 1.0 - d.max(0.0) / sp;
                let al = top * k * k * k;
                if al < 0.004 { continue; }
                let i = ((py * cw + px) * 4) as usize;
                let ia = 1.0 - al;
                data[i] = (cb * al + data[i] as f32 * ia) as u8;
                data[i + 1] = (cg * al + data[i + 1] as f32 * ia) as u8;
                data[i + 2] = (cr * al + data[i + 2] as f32 * ia) as u8;
                data[i + 3] = (255.0 * al + data[i + 3] as f32 * ia) as u8;
            }
        }
    }
}

/// what the backdrop is made from: the size, the colours
fn look_key(p: &Painter, w: u32, h: u32, s: f32) -> String {
    let c = &p.colors;
    let u = |c: Color| { let c = c.to_color_u8(); format!("{:02x}{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue(), c.alpha()) };
    let lk = crate::draw::look();
    format!("{w}x{h}@{s} {} {} {} {} {} r{} {}{} {}", u(c.frame()), u(c.accent), u(c.text), u(c.m("surface", (17, 17, 17), 1.0)), u(c.m("tertiary", (200, 170, 255), 1.0)),
        crate::draw::radius(), lk.square as u8, lk.chamfer as u8, lk.fx)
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

/// a vertical gradient through a path (pixels)
fn fill_grad(pm: &mut PixmapMut, path: &tiny_skia::Path, y0: f32, y1: f32, stops: Vec<tiny_skia::GradientStop>) {
    if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, y0), tiny_skia::Point::from_xy(0.0, y1), stops, tiny_skia::SpreadMode::Pad, Transform::identity()) {
        let mut paint = tiny_skia::Paint::default(); paint.shader = sh; paint.anti_alias = true;
        pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}

/// the monolith (logical px): a tall block of the accent, lit from the top, a glow round it, and a
/// band of light that runs up it (`sheen` 0..1 along the way, none outside)
#[allow(clippy::too_many_arguments)]
fn monolith(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color, deep: Color, glow_a: f32, sheen: f32, a: f32) {
    if a <= 0.004 { return; }
    let r = if crate::draw::look().square { 0.0 } else { (w * 0.16).min(14.0) };
    let _ = (glow_a, deep);
    let Some(path) = rounded(x * s, y * s, w * s, h * s, r * s) else { return };
    // (one flat colour: no fade, no bright edge, no sheen running up it)
    let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(alpha(accent, a));
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    if false && sheen > 0.0 && sheen < 1.0 {
        let band = h * 0.35;
        let by = y + h - (h + band) * sheen;
        let (t0, t1) = (by.max(y), (by + band).min(y + h));
        if t1 > t0 {
            let mut mask_path = tiny_skia::PathBuilder::new();
            mask_path.push_rect(tiny_skia::Rect::from_xywh(x * s, t0 * s, w * s, (t1 - t0) * s).unwrap_or(tiny_skia::Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap()));
            if let (Some(_), Some(sh)) = (mask_path.finish(), tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, by * s), tiny_skia::Point::from_xy(0.0, (by + band) * s),
                vec![tiny_skia::GradientStop::new(0.0, alpha(Color::WHITE, 0.0)), tiny_skia::GradientStop::new(0.5, alpha(Color::WHITE, 0.45 * a)), tiny_skia::GradientStop::new(1.0, alpha(Color::WHITE, 0.0))], tiny_skia::SpreadMode::Pad, Transform::identity())) {
                let mut paint = tiny_skia::Paint::default(); paint.shader = sh; paint.anti_alias = true;
                // (inside the block only)
                let mut clip = tiny_skia::Mask::new(pm.width(), pm.height());
                if let Some(cl) = clip.as_mut() { cl.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                if let Some(rr) = tiny_skia::Rect::from_xywh(x * s, t0 * s, w * s, (t1 - t0) * s) { pm.fill_rect(rr, &paint, Transform::identity(), clip.as_ref()); }
            }
        }
    }
}

/// a line of light (logical): brightest in the middle, gone at its ends, a soft glow round it
fn light_line(pm: &mut PixmapMut, cx: f32, y: f32, half: f32, s: f32, accent: Color, a: f32) {
    if half < 1.0 || a <= 0.004 { return; }
    // (a plain thin line: no glow, no fade to its ends)
    let mut paint = tiny_skia::Paint::default(); paint.set_color(alpha(accent, 0.5 * a.min(1.0)));
    if let Some(r) = tiny_skia::Rect::from_xywh((cx - half) * s, (y - 0.5) * s, 2.0 * half * s, 1.0 * s) { pm.fill_rect(r, &paint, Transform::identity(), None); }
}

/// the colours the chapters are drawn in
#[derive(Clone, Copy)]
struct Pal { text: Color, sub: Color, faint: Color, accent: Color, on_accent: Color, card: Color, card_hi: Color, line: Color, acc_soft: Color, deep: Color, light: bool }

fn pal(p: &Painter) -> Pal {
    let c = &p.colors;
    let light = lum(c.m("surface", (17, 17, 17), 1.0)) > 0.5;
    let text = c.text;
    Pal { text, sub: c.m("on_surface_variant", (170, 170, 170), 1.0), faint: alpha(text, 0.45), accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0),
        card: if light { with_alpha(Color::WHITE, 0.55) } else { alpha(text, 0.055) }, card_hi: if light { with_alpha(Color::WHITE, 0.85) } else { alpha(text, 0.10) },
        line: alpha(text, if light { 0.14 } else { 0.10 }), acc_soft: alpha(c.accent, if light { 0.16 } else { 0.18 }), deep: c.m("primary_container", (40, 40, 60), 1.0), light }
}

/// a soft card (logical): the chapter's own surface, a hairline round it; picked (`ok`), lit with
/// the accent and a 2 px ring of it; under the pointer (`hk`), lighter
#[allow(clippy::too_many_arguments)]
fn tile(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, ok: f32, hk: f32, c: &Pal, a: f32, s: f32) {
    if a <= 0.004 { return; }
    let fill = crate::draw::lerp(crate::draw::lerp(c.card, c.card_hi, hk), c.acc_soft, ok);
    if ok > 0.01 { glow(pm, x, y, w, h, r, 18.0, 1.0, with_alpha(c.accent, 0.22 * ok * a), s); }
    crate::prefs::boxed(pm, x, y, w, h, r, alpha(fill, a), 1.0 + ok, alpha(crate::draw::lerp(c.line, c.accent, ok), a), s);
}

/// a button (logical; `mid` its middle): the primary one filled with the accent and a glow under the
/// pointer, the others a quiet outline. Returns its width
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, label: &str, icon: &str, after: bool, primary: bool, hk: f32, c: &Pal, a: f32, s: f32, big: bool) -> f32 {
    let (hgt, px) = if big { (50.0, 15.0) } else { (42.0, 13.0) };
    let tw = p.width_k(label, px * s, 5) / s;
    let iw = if icon.is_empty() { 0.0 } else { 18.0 + 8.0 };
    let w = tw + iw + if big { 52.0 } else { 36.0 };
    if a <= 0.004 { return w; }
    let r = crate::draw::theme_corner(hgt, 0.0);
    let y = mid - hgt / 2.0 - 2.0 * hk;
    if primary {
        glow(pm, x, y + 4.0, w, hgt, r, 22.0 + 10.0 * hk, 2.0, with_alpha(c.accent, (0.28 + 0.22 * hk) * a), s);
        Painter::pill(pm, x * s, y * s, w * s, hgt * s, r * s, alpha(lighter(c.accent, 0.12 * hk), a));
    } else {
        crate::prefs::boxed(pm, x, y, w, hgt, r, alpha(crate::draw::lerp(c.card, c.card_hi, hk), a), 1.0, alpha(c.line, a), s);
    }
    let ink = if primary { c.on_accent } else { c.text };
    let mut tx = x + if big { 26.0 } else { 18.0 };
    if !icon.is_empty() && !after { glyph_f(p, pm, icon, tx + 9.0, y + hgt / 2.0, 18.0, alpha(ink, a), s, false); tx += iw; }
    p.text_k(pm, label, tx * s, (y + hgt / 2.0) * s, px * s, alpha(ink, a), 5);
    if !icon.is_empty() && after { glyph_f(p, pm, icon, tx + tw + 8.0 + 9.0 + 3.0 * hk, y + hgt / 2.0, 18.0, alpha(ink, a), s, false); }
    w
}

/// where things go on a screen this size
struct Geo { wide: bool, m: f32, rail_x: f32, sx: f32, sw: f32, top: f32, foot: f32, k: f32 }
fn geo(lw: f32, lh: f32) -> Geo {
    let m = (lw.min(lh * 1.6) * 0.045).clamp(24.0, 84.0);
    let wide = lw >= 1100.0 && lh >= 600.0;
    let k = (lh / 1000.0).clamp(0.78, 1.15);
    let (sx, sw) = if wide {
        let x0 = m + 236.0 + (lw * 0.05).clamp(40.0, 110.0);
        let room = lw - m - x0;
        let sw = room.min(1100.0);
        (x0 + (room - sw) * 0.35, sw)
    } else { (m, lw - 2.0 * m) };
    Geo { wide, m, rail_x: m, sx, sw, top: if wide { (lh * 0.11).max(m) } else { m + 44.0 }, foot: lh - m - 26.0, k }
}

/// how far a chapter's part `i` has risen in (0..1), `ent` ms after the chapter came in
fn rise(ent: f32, i: usize) -> f32 {
    if ms(1.0) <= 0.0 { return 1.0; }
    let d = 70.0 + i as f32 * 55.0;
    out_cubic(seg(ent, ms(d), ms(d + 480.0)))
}
/// how far below its place a part still is
fn lift(a: f32) -> f32 { crate::draw::travel(22.0) * (1.0 - a) }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, t: &mut Tour, v: &Value, hover: Option<&Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    t.mo.begin();
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    let clock = t.clock();
    let intro = clock < INTRO;
    let moving = crate::draw::anim_speed() > 0.0;
    let now = t.opened.elapsed().as_secs_f32() * 1000.0;
    let fade = match t.closing { Some(c) => 1.0 - out_cubic(if ms(420.0) <= 0.0 { 1.0 } else { (c.elapsed().as_secs_f32() * 1000.0 / ms(420.0)).min(1.0) }), None => out_cubic(since(Some(t.opened), 600.0)) };
    // (a "how it moves" card under the pointer: its demo plays)
    match hover { Some(Hit::Moves(m)) => { if t.demo.is_none_or(|d| d.0 != *m) { t.demo = Some((m, Instant::now())); } } _ => t.demo = None }
    // (the first page's sheen: up the monolith every 6.5 s, for 1.3 s)
    let sheen_at = (now - INTRO) % 6500.0;
    // (no sheen any more: nothing to redraw for)
    let sheen_on = false && moving && t.step == 0 && !intro && now > INTRO + 1500.0 && sheen_at < 1300.0;
    let finale = t.step == STEPS - 1 && moving && since(t.done_at, 1700.0) < 1.0;
    let key = look_key(p, w, h, s);
    // (the intro in it too: its last frame keeps no places to click, and the first after it,
    // nothing else having moved, was the same picture, never drawn: Begin, the language and Skip
    // didn't answer a click at all)
    let sig = format!("{key}|{}|{}|{:?}|{:?}|{}|{}|{}|{sheen_on}|{finale}|{intro}", p.font_stamp(), t.step, hover, crate::settings::stamp(), crate::i18n::lang(), crate::pages::pictures_gen(),
        if t.step == 4 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) } else { 0 });
    let anim = intro || fade < 1.0 || t.closing.is_some() || t.turn.is_some() || t.was_moving || sheen_on || finale || t.demo.is_some()
        || since(Some(t.entered), 900.0) < 1.0 || crate::finish::lava_on()
        // (a font for some of its letters still being read: drawn again when it's there)
        || p.waiting();
    if !anim && t.sig.as_deref() == Some(sig.as_str()) && canvas.len() == (w * h * 4) as usize {
        t.skip = true;
        return t.last_hits.clone();
    }
    t.skip = false;
    let mut hits = Vec::new();
    if t.bg.as_ref().is_none_or(|b| b.0 != key) {
        if t.wall.as_ref().is_none_or(|x| (x.0, x.1) != (w, h)) { t.wall = t.back.as_ref().and_then(|b| build_wall(b, w, h)).map(|px| (w, h, px)); }
        t.bg = Some((key.clone(), build_bg(p, t.wall.as_ref().map(|x| &x.2[..]), w, h)));
    }
    if let Some(bg) = &t.bg { if bg.1.len() == canvas.len() { canvas.copy_from_slice(&bg.1); } }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = pal(p);
    let g = geo(lw, lh);

    // the chapter going (drawn once, then drifting up and away) and the one coming
    let turn_k = t.turn.map(|(_, at)| since(Some(at), 520.0));
    if let Some((from, _)) = t.turn {
        let k = turn_k.unwrap_or(1.0);
        if k >= 1.0 { t.turn = None; t.out_layer = None; }
        else {
            if t.out_layer.as_ref().is_none_or(|l| l.0 != from) {
                if let Some(mut layer) = Pixmap::new(w, h) {
                    let mut lh_ = Vec::new();
                    let ent = 1.0e9;
                    chapter(p, &mut layer.as_mut(), s, t, from, v, None, &mut lh_, &c, &g, lw, lh, ent, INTRO, true);
                    t.out_layer = Some((from, layer));
                }
            }
            if let Some((_, layer)) = &t.out_layer {
                let a = 1.0 - out_cubic(seg(k, 0.0, 0.55));
                let dy = -crate::draw::travel(26.0) * out_cubic(k);
                over(&mut pm, layer, 0, (dy * s).round() as i32, a);
            }
        }
    }
    let ent = t.entered.elapsed().as_secs_f32() * 1000.0 - if t.turn.is_some() { ms(120.0) } else { 0.0 };
    let step = t.step;
    chapter(p, &mut pm, s, t, step, v, hover, &mut hits, &c, &g, lw, lh, ent, clock, false);

    // the chapters down the left (once past the first page), or a line of steps at the top
    let rail_a = t.mo.to(id("welrail", 0), (t.step > 0) as u8 as f32, 520.0, OUT_CUBIC);
    if rail_a > 0.01 { rail(p, &mut pm, s, t, hover, &mut hits, &c, &g, lw, lh, rail_a); }

    // back / continue (the chapters between the first and the last)
    let nav_a = t.mo.to(id("welnav", 0), (t.step > 0 && t.step + 1 < STEPS) as u8 as f32, 360.0, OUT_CUBIC);
    if nav_a > 0.01 {
        let last_ch = t.step + 2 == STEPS;
        let label = if last_ch { "Finish" } else { "Continue" };
        let hk = t.mo.to(id("welhov", 1), (hover == Some(&Hit::Next)) as u8 as f32, 160.0, OUT_CUBIC);
        let nw = { let tw = p.width_k(label, 15.0 * s, 5) / s; tw + 26.0 + 52.0 };
        let nx = g.sx + g.sw - nw;
        let dy = lift(nav_a);
        button(p, &mut pm, nx, g.foot + dy, label, "arrow_forward", true, true, hk, &c, nav_a, s, true);
        hits.push((nx, g.foot - 25.0, nw, 50.0, Hit::Next));
        let hb = t.mo.to(id("welhov", 2), (hover == Some(&Hit::Back)) as u8 as f32, 160.0, OUT_CUBIC);
        let bw = { let tw = p.width_k("Back", 13.0 * s, 5) / s; tw + 26.0 + 36.0 };
        let bx = nx - 12.0 - bw;
        button(p, &mut pm, bx, g.foot + dy, "Back", "arrow_back", false, false, hb, &c, nav_a, s, false);
        hits.push((bx, g.foot - 21.0, bw, 42.0, Hit::Back));
        // (the keys, quietly, at the left of the stage)
        let hint = trf("{} next · {} back · {} skip", &[&"Enter", &"←", &"Esc"]);
        p.text_k(&mut pm, &hint, g.sx * s, (g.foot + dy) * s, 12.0 * s, alpha(c.faint, nav_a), 0);
    }

    // (it all comes in and goes together)
    if fade < 0.999 {
        let k = (fade.clamp(0.0, 1.0) * 256.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k >> 8) as u8; }
    }
    t.was_moving = t.mo.moving;
    t.sig = Some(sig);
    t.last_hits = if intro { Vec::new() } else { hits.clone() };
    t.damage = None;
    t.last_hits.clone()
}

/// the rail: the mark and Monolith's name at the top, the chapters (a line through their circles,
/// filled to where you are; passed ones ticked), skip at the bottom. Narrow screens: a line of
/// steps across the top instead
#[allow(clippy::too_many_arguments)]
fn rail(p: &mut Painter, pm: &mut PixmapMut, s: f32, t: &mut Tour, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, c: &Pal, g: &Geo, _lw: f32, lh: f32, a: f32) {
    let dx = -crate::draw::travel(30.0) * (1.0 - a);
    let x = g.rail_x + dx;
    if g.wide {
        // the mark and the name
        monolith(pm, x, g.m - 2.0, 12.0, 26.0, s, c.accent, c.deep, 0.25, 0.0, a);
        p.text_k(pm, "Monolith", (x + 24.0) * s, (g.m + 11.0) * s, 17.0 * s, alpha(c.text, a), 3);
        // the chapters, in the middle of the screen's height
        let row = 50.0;
        let top = (lh / 2.0 - row * STEPS as f32 / 2.0).max(g.m + 60.0);
        let cx = x + 15.0;
        let at = t.mo.to(id("welrailfill", 0), t.step as f32, 520.0, OUT_CUBIC);
        // the line, and its filled part
        Painter::pill(pm, (cx - 1.0) * s, (top + row / 2.0) * s, 2.0 * s, (row * (STEPS - 1) as f32) * s, 1.0 * s, alpha(c.line, a));
        if at > 0.0 { Painter::pill(pm, (cx - 1.0) * s, (top + row / 2.0) * s, 2.0 * s, (row * at) * s, 1.0 * s, alpha(c.accent, a)); }
        for (k, (icon, name)) in CHAPTERS.iter().enumerate() {
            let cy = top + row * k as f32 + row / 2.0;
            let cur = t.mo.to(id("welrailcur", k), (k == t.step) as u8 as f32, 300.0, OUT_CUBIC);
            let passed = t.mo.to(id("welrailpass", k), (k < t.step) as u8 as f32, 300.0, OUT_CUBIC);
            let h = Hit::Dot(k);
            let hk = t.mo.to(id("welrailhov", k), (hover == Some(&h)) as u8 as f32, 150.0, OUT_CUBIC);
            let rr = 13.0 + 2.0 * cur;
            let circle_r = if crate::draw::look().square { 3.0 } else { rr };
            // (the circle: hollow ahead, filled with the accent where you are, ticked once passed)
            let bg = crate::draw::lerp(crate::draw::lerp(with_alpha(p.colors.m("surface", (17, 17, 17), 1.0), 1.0), c.acc_soft, 0.0), c.accent, cur.max(passed));
            if cur > 0.01 { glow(pm, cx - rr, cy - rr, 2.0 * rr, 2.0 * rr, circle_r, 16.0, 1.0, with_alpha(c.accent, 0.35 * cur * a), s); }
            crate::prefs::boxed(pm, cx - rr, cy - rr, 2.0 * rr, 2.0 * rr, circle_r, alpha(bg, a), 1.5, alpha(crate::draw::lerp(c.line, c.accent, cur.max(passed)), a), s);
            let ink = crate::draw::lerp(c.sub, c.on_accent, cur.max(passed));
            if passed > 0.5 && cur < 0.5 { glyph_f(p, pm, "check", cx, cy, 15.0, alpha(ink, a), s, false); }
            else { glyph_f(p, pm, icon, cx, cy, 14.0 + 2.0 * cur, alpha(ink, a), s, false); }
            let tx = cx + 26.0 + 4.0 * cur + 3.0 * hk;
            let col = crate::draw::lerp(crate::draw::lerp(c.sub, c.text, hk.max(passed * 0.6)), c.text, cur);
            p.text_k(pm, name, tx * s, cy * s, (14.0 + 1.0 * cur) * s, alpha(col, a), if cur > 0.5 { 3 } else { 5 });
            hits.push((cx - 16.0, cy - row / 2.0, 200.0, row, h));
        }
        // skip, at the bottom
        if t.step + 1 < STEPS {
            let h = Hit::Skip;
            let hk = t.mo.to(id("welhov", 0), (hover == Some(&h)) as u8 as f32, 150.0, OUT_CUBIC);
            let label = "Skip the tour";
            let tw = p.width_k(label, 13.0 * s, 5) / s;
            let y = lh - g.m - 6.0;
            p.text_k(pm, label, x * s, y * s, 13.0 * s, alpha(crate::draw::lerp(c.faint, c.text, hk), a), 5);
            Painter::pill(pm, x * s, (y + 11.0) * s, (tw * hk) * s, 1.5 * s, 0.75 * s, alpha(c.text, a * hk));
            hits.push((x - 6.0, y - 14.0, tw + 12.0, 28.0, h));
        }
    } else {
        // a line of steps across the top of the stage
        let n = STEPS as f32;
        let gap = 6.0;
        let segw = (g.sw - gap * (n - 1.0)) / n;
        let y = g.m;
        for k in 0..STEPS {
            let f = t.mo.to(id("welseg", k), (k <= t.step) as u8 as f32, 360.0, OUT_CUBIC);
            let sx = g.sx + k as f32 * (segw + gap);
            Painter::pill(pm, sx * s, y * s, segw * s, 4.0 * s, 2.0 * s, alpha(c.line, a));
            if f > 0.0 { Painter::pill(pm, sx * s, y * s, (segw * f) * s, 4.0 * s, 2.0 * s, alpha(c.accent, a)); }
            hits.push((sx, y - 10.0, segw, 24.0, Hit::Dot(k)));
        }
        let name = CHAPTERS[t.step].1;
        p.text_k(pm, name, g.sx * s, (y + 22.0) * s, 13.0 * s, alpha(c.sub, a), 5);
        if t.step + 1 < STEPS {
            let label = "Skip the tour";
            let tw = p.width_k(label, 13.0 * s, 5) / s;
            let hk = t.mo.to(id("welhov", 0), (hover == Some(&Hit::Skip)) as u8 as f32, 150.0, OUT_CUBIC);
            p.text_k(pm, label, (g.sx + g.sw - tw) * s, (y + 22.0) * s, 13.0 * s, alpha(crate::draw::lerp(c.faint, c.text, hk), a), 5);
            hits.push((g.sx + g.sw - tw - 6.0, y + 8.0, tw + 12.0, 28.0, Hit::Skip));
        }
    }
}

/// A chapter's head: "Step n of 6" in the accent, its title, the words under it. Where what
/// follows starts
#[allow(clippy::too_many_arguments)]
fn head(p: &mut Painter, pm: &mut PixmapMut, c: &Pal, g: &Geo, step: usize, title: &str, line: &str, ent: f32, s: f32) -> f32 {
    let (x, mut y) = (g.sx, g.top);
    let a0 = rise(ent, 0);
    let eyebrow = trf("Step {} of {}", &[&step, &(STEPS - 2)]).caps();
    let mut ex = x;
    for ch in eyebrow.chars() {
        let cs = ch.to_string();
        p.text_k(pm, &cs, ex * s, (y + 8.0 + lift(a0)) * s, 12.0 * s, alpha(c.accent, a0), 3);
        ex += p.width_k(&cs, 12.0 * s, 3) / s + 1.6;
    }
    y += 30.0;
    let a1 = rise(ent, 1);
    let mut px = (44.0 * g.k).round();
    while px > 24.0 && p.width_k(title, px * s, 3) / s > g.sw { px -= 2.0; }
    p.text_k(pm, title, x * s, (y + px * 0.6 + lift(a1)) * s, px * s, alpha(c.text, a1), 3);
    y += px * 1.2 + 10.0;
    let a2 = rise(ent, 2);
    for l in wrap(p, line, 16.0 * s, g.sw.min(680.0) * s, 0) {
        p.text_k(pm, &l, x * s, (y + 11.0 + lift(a2)) * s, 16.0 * s, alpha(c.sub, a2), 0);
        y += 24.0;
    }
    y + 26.0
}

/// one chapter (`out`: the one going, drawn once with nothing under the pointer)
#[allow(clippy::too_many_arguments)]
fn chapter(p: &mut Painter, pm: &mut PixmapMut, s: f32, t: &mut Tour, step: usize, v: &Value, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, c: &Pal, g: &Geo, lw: f32, lh: f32, ent: f32, clock: f32, out: bool) {
    let get = |k: &str| { let mut cur = v; for part in k.split('.') { cur = &cur[part]; } cur.clone() };
    // (an eased value, kept per chapter part; the one going keeps its values as they were)
    macro_rules! ease { ($name:expr, $k:expr, $goal:expr, $len:expr) => { if out { $goal } else { t.mo.to(id($name, $k), $goal, $len, OUT_CUBIC) } } }
    let hov = |h: &Hit| hover == Some(h);
    let moving = crate::draw::anim_speed() > 0.0;
    let now = t.opened.elapsed().as_secs_f32() * 1000.0;
    let foot_top = g.foot - 44.0;
    match step {
        0 => {
            // the monolith on its horizon, the greeting under it
            let cx = lw / 2.0;
            let hy = lh * 0.44;
            let mw = (lh * 0.075).clamp(44.0, 80.0);
            let mh = mw * 2.4;
            let intro = clock < INTRO;
            let line_a = if intro { seg(clock, 80.0, 420.0) } else { 1.0 };
            let line_half = lw * 0.34 * if intro { out_expo(seg(clock, 80.0, 900.0)) } else { 1.0 };
            let rise_k = if intro { out_cubic(seg(clock, 320.0, HIT)) } else { 1.0 };
            let pulse = if intro { seg(clock, HIT, HIT + 900.0) } else { 1.0 };
            let land = (std::f32::consts::PI * seg(clock, HIT - 120.0, HIT + 520.0)).sin().max(0.0) * if intro { 1.0 } else { 0.0 };
            // (its reflection on the floor of light under the horizon)
            let ra = 0.0 * rise_k;
            if let Some(path) = rounded((cx - mw / 2.0) * s, (hy + 3.0) * s, mw * s, (mh * 0.55 * rise_k) * s, 4.0 * s) {
                fill_grad(pm, &path, (hy + 3.0) * s, (hy + 3.0 + mh * 0.55) * s, vec![tiny_skia::GradientStop::new(0.0, alpha(c.accent, ra)), tiny_skia::GradientStop::new(1.0, alpha(c.accent, 0.0))]);
            }
            // (rising out of the line: what's under it not drawn yet)
            let my = hy - mh * rise_k;
            let sheen = if intro { seg(clock, HIT + 200.0, HIT + 1500.0) } else if moving { seg((now - INTRO) % 6500.0, 0.0, 1300.0) } else { 0.0 };
            let sheen = if now > INTRO + 1500.0 || intro { sheen } else { 0.0 };
            if rise_k > 0.0 {
                let mut clip = tiny_skia::Mask::new(pm.width(), pm.height());
                if let Some(cl) = clip.as_mut() {
                    if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, pm.width() as f32, hy * s) { let path = tiny_skia::PathBuilder::from_rect(r); cl.fill_path(&path, tiny_skia::FillRule::Winding, false, Transform::identity()); }
                }
                let k = 1.0 + 0.04 * land;
                if rise_k < 1.0 {
                    // (drawn on a layer its size, laid on cut at the horizon)
                    let gpad = mw * 0.7;
                    if let Some(mut layer) = Pixmap::new(((mw + 2.0 * gpad) * s).ceil() as u32, ((mh + 2.0 * gpad) * s).ceil() as u32) {
                        monolith(&mut layer.as_mut(), gpad, gpad, mw, mh, s, c.accent, c.deep, 0.45, 0.0, 1.0);
                        let (ox, oy) = (((cx - mw / 2.0 - gpad) * s).round() as i32, ((my - gpad) * s).round() as i32);
                        let cut = ((hy * s) as i32 - oy).clamp(0, layer.height() as i32) as u32;
                        if cut > 0 {
                            if let Some(part) = layer.clone_rect(tiny_skia::IntRect::from_xywh(0, 0, layer.width(), cut).unwrap_or(tiny_skia::IntRect::from_xywh(0, 0, 1, 1).unwrap())) { over(pm, &part, ox, oy, 1.0); }
                        }
                    }
                } else {
                    monolith(pm, cx - mw * k / 2.0, hy - mh * k, mw * k, mh * k, s, c.accent, c.deep, 0.45 + 0.4 * land, sheen, 1.0);
                }
            }
            light_line(pm, cx, hy, line_half, s, c.accent, line_a * (1.0 + 0.6 * land).min(1.4));
            // (the ring of light that runs out along the horizon as it lands)
            if false && intro && pulse > 0.0 && pulse < 1.0 {
                let pr = out_cubic(pulse);
                let rx = lw * 0.5 * pr;
                let ry = 26.0 * pr + 4.0;
                let pa = (1.0 - pulse).powi(2) * 0.8;
                let mut pb = tiny_skia::PathBuilder::new();
                if let Some(oval) = tiny_skia::Rect::from_xywh((cx - rx) * s, (hy - ry) * s, 2.0 * rx * s, 2.0 * ry * s) { pb.push_oval(oval); }
                if let Some(path) = pb.finish() {
                    let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(alpha(lighter(c.accent, 0.4), pa));
                    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 2.0 * s, ..Default::default() }, Transform::identity(), None);
                }
            }
            // the greeting
            let ga = if intro { out_cubic(seg(clock, 1450.0, 1950.0)) } else { 1.0 };
            let greet = if t.who.is_empty() { tr("Hello").to_string() } else { trf("Hello, {}", &[&t.who]) };
            let gw = p.width_k(&greet, 16.0 * s, 5) / s;
            let mut y = hy + 56.0;
            p.text_k(pm, &greet, (cx - gw / 2.0) * s, (y + lift(ga)) * s, 16.0 * s, alpha(c.accent, ga), 5);
            y += 26.0;
            // the title, letter by letter
            let title = tr("Welcome to Monolith");
            let mut px = (58.0 * g.k).round();
            while px > 26.0 && p.width_k(title, px * s, 3) / s > lw - 2.0 * g.m { px -= 2.0; }
            let tw = p.width_k(title, px * s, 3) / s;
            let mut x = cx - tw / 2.0;
            let mut prefix = String::new();
            let ty = y + px * 0.62;
            for (i, ch) in title.chars().enumerate() {
                let pk = if intro { out_cubic(seg(clock, 1600.0 + i as f32 * 30.0, 2100.0 + i as f32 * 30.0)) } else { 1.0 };
                prefix.push(ch);
                let nx = cx - tw / 2.0 + p.width_k(&prefix, px * s, 3) / s;
                if pk > 0.0 { p.text_k(pm, &ch.to_string(), x * s, (ty + crate::draw::travel(30.0) * (1.0 - out_back(pk))) * s, px * s, alpha(c.text, pk), 3); }
                x = nx;
            }
            y += px * 1.25 + 8.0;
            // what it is
            let la = if intro { out_cubic(seg(clock, 2250.0, 2750.0)) } else { 1.0 };
            for l in balanced(p, "Your desktop, in one piece. A minute to make it yours: your language, a look, the bar and dock, how it feels, and the keys worth knowing. Everything can change later in Settings.", 17.0 * s, (lw - 2.0 * g.m).min(640.0) * s, 0) {
                let lw2 = p.width(&l, 17.0 * s) / s;
                p.text_k(pm, &l, (cx - lw2 / 2.0) * s, (y + 12.0 + lift(la)) * s, 17.0 * s, alpha(c.sub, la), 0);
                y += 26.0;
            }
            y += 34.0;
            // begin, and the language (picked here, or the system's)
            let ba = if intro { out_back(seg(clock, 2550.0, 3100.0)).clamp(0.0, 1.2) } else { 1.0 };
            let bav = ba.clamp(0.0, 1.0);
            let hb = ease!("welh begin", 0, hov(&Hit::Next) as u8 as f32, 160.0);
            let lang_code = crate::i18n::lang();
            let native = crate::i18n::LANGS.iter().find(|l| l.0 == lang_code).map_or("English", |l| l.2);
            let bw = { let tw = p.width_k("Begin", 15.0 * s, 5) / s; tw + 26.0 + 52.0 };
            let lwid = { let tw = p.width_k(native, 13.0 * s, 5) / s; tw + 26.0 + 36.0 };
            let total = bw + 14.0 + lwid;
            let bx = cx - total / 2.0;
            let by = y + 25.0 + crate::draw::travel(18.0) * (1.0 - ba);
            button(p, pm, bx, by, "Begin", "arrow_forward", true, true, hb, c, bav, s, true);
            hits.push((bx, by - 25.0, bw, 50.0, Hit::Next));
            let hl = ease!("welh langchip", 0, hov(&Hit::Dot(1)) as u8 as f32, 160.0);
            button(p, pm, bx + bw + 14.0, by, native, "language", false, false, hl, c, bav, s, false);
            hits.push((bx + bw + 14.0, by - 21.0, lwid, 42.0, Hit::Dot(1)));
            // skip, quietly, at the bottom
            let sa = if intro { seg(clock, 2900.0, 3250.0) } else { 1.0 };
            let hs = ease!("welhov", 0, hov(&Hit::Skip) as u8 as f32, 150.0);
            let label = "Skip the tour";
            let sw_ = p.width_k(label, 13.0 * s, 5) / s;
            let sy = lh - g.m - 6.0;
            p.text_k(pm, label, (cx - sw_ / 2.0) * s, sy * s, 13.0 * s, alpha(crate::draw::lerp(c.faint, c.text, hs), sa), 5);
            hits.push((cx - sw_ / 2.0 - 8.0, sy - 14.0, sw_ + 16.0, 28.0, Hit::Skip));
        }
        1 => {
            let y = head(p, pm, c, g, 1, "Language", "Monolith's words in yours. It changes as you pick: this page too.", ent, s);
            let cur = get("general.language").as_str().filter(|x| !x.is_empty()).unwrap_or("auto").to_string();
            let sys = crate::i18n::system();
            let sys_native = crate::i18n::LANGS.iter().find(|l| l.0 == sys).map_or("English", |l| l.2);
            let room = foot_top - y;
            let cols = if g.sw > 920.0 { 4 } else if g.sw > 620.0 { 3 } else { 2 };
            let rows = crate::i18n::LANGS.len().div_ceil(cols);
            let gap = 10.0;
            let th = ((room - 56.0 - gap - gap * (rows as f32 - 1.0)) / rows as f32).clamp(40.0, 66.0);
            let tw = (g.sw - gap * (cols as f32 - 1.0)) / cols as f32;
            let r = crate::draw::theme_corner(th, 0.0);
            // the system's own, as wide as all of them
            let a = rise(ent, 3);
            let h = Hit::Lang("auto");
            let hk = ease!("welh lang", 99, hov(&h) as u8 as f32, 150.0);
            let ok = ease!("welo lang", 99, (cur == "auto") as u8 as f32, 240.0);
            let yy = y + lift(a);
            tile(pm, g.sx, yy, g.sw, 50.0, crate::draw::theme_corner(50.0, 0.0), ok, hk, c, a, s);
            glyph_f(p, pm, "language", g.sx + 26.0, yy + 25.0, 20.0, alpha(c.accent, a), s, false);
            let label = trf("The system's language ({})", &[&sys_native]);
            p.text_k(pm, &label, (g.sx + 48.0) * s, (yy + 25.0) * s, 15.0 * s, alpha(c.text, a), 5);
            if ok > 0.01 { glyph_f(p, pm, "check_circle", g.sx + g.sw - 24.0, yy + 25.0, 20.0 * (0.6 + 0.4 * out_back(ok)), alpha(c.accent, ok * a), s, true); }
            hits.push((g.sx, y, g.sw, 50.0, h));
            let gy = y + 50.0 + gap + 6.0;
            for (k, (code, eng, native)) in crate::i18n::LANGS.iter().enumerate() {
                let (col, row) = (k % cols, k / cols);
                let a = rise(ent, 4 + row);
                let (x, yy) = (g.sx + col as f32 * (tw + gap), gy + row as f32 * (th + gap) + lift(a));
                let h = Hit::Lang(code);
                let hk = ease!("welh lang", k, hov(&h) as u8 as f32, 150.0);
                let ok = ease!("welo lang", k, (cur == *code) as u8 as f32, 240.0);
                tile(pm, x, yy, tw, th, r, ok, hk, c, a, s);
                let pad = 16.0 + (r - 14.0).max(0.0) * 0.3;
                let big = (th * 0.27).clamp(13.0, 17.0);
                if th >= 54.0 {
                    p.text_k(pm, native, (x + pad) * s, (yy + th * 0.38) * s, big * s, alpha(c.text, a), 5);
                    // (its name in the language picked now; the same words when that's it)
                    let en = tr(eng);
                    if en != *native { let e = elided(p, en, 12.0 * s, (tw - pad - 34.0) * s, 0); p.text_k(pm, &e, (x + pad) * s, (yy + th * 0.68) * s, 12.0 * s, alpha(c.sub, a), 0); }
                } else {
                    p.text_k(pm, native, (x + pad) * s, (yy + th / 2.0) * s, big * s, alpha(c.text, a), 5);
                }
                if ok > 0.01 { glyph_f(p, pm, "check_circle", x + tw - 20.0, yy + th / 2.0, 18.0 * (0.6 + 0.4 * out_back(ok)), alpha(c.accent, ok * a), s, true); }
                hits.push((x, gy + row as f32 * (th + gap), tw, th, h));
            }
        }
        2 => {
            // a whole look to start from, or none
            let y = head(p, pm, c, g, 2, "Start from a profile", "A whole look in one go: the bar, the dock, the widgets, colours and motion. Pick one and it's on. The next steps change it as you like.", ent, s);
            let list: Vec<(&'static str, &str, &str, Option<&'static crate::profiles::starter::Starter>)> = std::iter::once(("", "No profile", "Monolith as it comes, to make your own", None))
                .chain(crate::profiles::starter::ALL.iter().map(|x| (x.id, x.name, x.about, Some(x)))).collect();
            // (asked again only when the profile you're on changed: it reads the profiles)
            let named = v["profile"]["current"].as_str().unwrap_or("");
            if t.on.as_ref().is_none_or(|o| o.0 != named) { t.on = Some((named.into(), crate::profiles::starter::on(v).unwrap_or(""))); }
            let cur = t.on.as_ref().map_or("", |o| o.1);
            let cols = if g.sw > 620.0 { 3 } else { 2 };
            let rows = list.len().div_ceil(cols);
            let gap = 14.0;
            // (as big as fits both ways, the picture's shape kept: its name and a line or two under it)
            let words = if (foot_top - y) / rows as f32 > 190.0 { 62.0 } else { 34.0 };
            let ch = (foot_top - y - gap * (rows as f32 - 1.0)) / rows as f32;
            let cw = ((g.sw - gap * (cols as f32 - 1.0)) / cols as f32).min((ch - words - 12.0).max(40.0) * 16.0 / 9.0 + 12.0);
            let ph = (cw - 12.0) * 9.0 / 16.0;
            let ch = ph + 12.0 + words;
            let r = crate::draw::theme_corner(56.0, 0.0);
            let (iw, ih) = (((cw - 12.0) * s).round() as u32, (ph * s).round() as u32);
            for (k, (pid, name, about, st)) in list.into_iter().enumerate() {
                let (col, row) = (k % cols, k / cols);
                let a = rise(ent, 3 + k);
                let (x, y0) = (g.sx + col as f32 * (cw + gap), y + row as f32 * (ch + gap));
                let yy = y0 + lift(a);
                let h = Hit::Starter(pid);
                let hk = ease!("welh starter", k, hov(&h) as u8 as f32, 150.0);
                let ok = ease!("welo starter", k, (cur == pid) as u8 as f32, 240.0);
                tile(pm, x, yy, cw, ch, r, ok, hk, c, a, s);
                let pr = (r - 6.0).max(if crate::draw::look().square { 0.0 } else { 4.0 });
                match st {
                    Some(st) => {
                        if !t.shots.iter().any(|q| q.0 == pid && q.1.width() == iw && q.1.height() == ih) {
                            t.shots.retain(|q| q.0 != pid);
                            if let (Some(pic), Some(mut to)) = (crate::wall::jpeg_whole(st.picture), Pixmap::new(iw.max(1), ih.max(1))) {
                                to.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(iw as f32 / pic.width() as f32, ih as f32 / pic.height() as f32), None);
                                // (the screen's own order of the colours: blue first)
                                for px in to.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                                t.shots.push((pid, to));
                            }
                        }
                        if let Some(q) = t.shots.iter().find(|q| q.0 == pid) { crate::profshot::stamp_on(pm, &q.1, ((x + 6.0) * s).round(), ((yy + 6.0) * s).round(), pr * s, a); }
                    }
                    None => {
                        Painter::pill(pm, (x + 6.0) * s, (yy + 6.0) * s, (cw - 12.0) * s, ph * s, pr * s, alpha(c.acc_soft, a * 0.6));
                        glyph_f(p, pm, "desktop_windows", x + cw / 2.0, yy + 6.0 + ph / 2.0, (ph * 0.34).min(48.0), alpha(c.accent, a), s, false);
                    }
                }
                let tw = cw - 24.0 - 22.0 * ok;
                let nm = elided(p, name, 14.0 * s, tw * s, 5);
                p.text_k(pm, &nm, (x + 12.0) * s, (yy + ph + 23.0) * s, 14.0 * s, alpha(c.text, a), 5);
                if words > 40.0 {
                    let mut ly = yy + ph + 42.0;
                    for l in wrap(p, about, 12.0 * s, (cw - 24.0) * s, 0).into_iter().take(2) { p.text_k(pm, &l, (x + 12.0) * s, ly * s, 12.0 * s, alpha(c.sub, a), 0); ly += 16.0; }
                }
                if ok > 0.01 { glyph_f(p, pm, "check_circle", x + cw - 22.0, yy + ph + 23.0, 18.0 * (0.6 + 0.4 * out_back(ok)), alpha(c.accent, ok * a), s, true); }
                hits.push((x, y0, cw, ch, h));
            }
        }
        3 => {
            let y = head(p, pm, c, g, 3, "Your look", "A style changes everything at once: shapes, colours, motion. The colours can come from your wallpaper.", ent, s);
            // dark or light, and a wallpaper
            let a = rise(ent, 3);
            let yy = y + lift(a);
            let mode = get("theme.mode").as_str().unwrap_or("dark").to_string();
            let at = ease!("welmode", 0, if mode == "light" { 1.0 } else { 0.0 }, 300.0);
            let segw = 128.0;
            let r = crate::draw::theme_corner(44.0, 0.0);
            crate::prefs::boxed(pm, g.sx, yy, segw * 2.0 + 8.0, 44.0, r, alpha(c.card, a), 1.0, alpha(c.line, a), s);
            Painter::pill(pm, (g.sx + 4.0 + segw * at) * s, (yy + 4.0) * s, segw * s, 36.0 * s, crate::draw::theme_corner(36.0, 0.0) * s, alpha(c.accent, a));
            for (k, (mid_, label, icon)) in [("dark", "Dark", "dark_mode"), ("light", "Light", "light_mode")].into_iter().enumerate() {
                let on = 1.0 - (at - k as f32).abs().min(1.0);
                let ink = alpha(crate::draw::lerp(c.text, c.on_accent, on), a);
                let tw = p.width_k(label, 13.0 * s, 5) / s;
                let x0 = g.sx + 4.0 + k as f32 * segw + (segw - tw - 26.0) / 2.0;
                glyph_f(p, pm, icon, x0 + 9.0, yy + 22.0, 17.0, ink, s, false);
                p.text_k(pm, label, (x0 + 26.0) * s, (yy + 22.0) * s, 13.0 * s, ink, 5);
                hits.push((g.sx + 4.0 + k as f32 * segw, y, segw, 44.0, Hit::Mode(mid_)));
            }
            let hw = ease!("welh wall", 0, hov(&Hit::Wallpaper) as u8 as f32, 150.0);
            let ww = { let tw = p.width_k("Choose a wallpaper", 13.0 * s, 5) / s; tw + 26.0 + 36.0 };
            button(p, pm, g.sx + g.sw - ww, yy + 22.0, "Choose a wallpaper", "wallpaper", false, false, hw, c, a, s, false);
            hits.push((g.sx + g.sw - ww, y + 1.0, ww, 42.0, Hit::Wallpaper));
            // the styles, each a little window in its own colours and shapes (Settings' own cards)
            let cards = crate::prefs::gallery("styles");
            let ids = crate::prefs::dyn_opts("styles");
            let cur = get("theme.style").as_str().filter(|x| !x.is_empty()).unwrap_or("material").to_string();
            let gy = y + 44.0 + 20.0;
            let cols = if g.sw > 900.0 { 4 } else if g.sw > 560.0 { 3 } else { 2 };
            let rows = cards.len().div_ceil(cols).max(1);
            let gap = 12.0;
            let cw = (g.sw - gap * (cols as f32 - 1.0)) / cols as f32;
            let ch = ((foot_top - gy - gap * (rows as f32 - 1.0)) / rows as f32).min(cw * 0.6).max(54.0);
            let now_c = (p.colors.card(), p.colors.m("surface_container_high", (26, 26, 26), 1.0), c.text, c.sub, c.accent);
            for (k, card) in cards.iter().enumerate() {
                let Some(crate::prefs::Lit::S(sid)) = ids.get(k).map(|x| &x.0) else { continue };
                let (col, row) = (k % cols, k / cols);
                let a = rise(ent, 4 + row);
                let (x, yy) = (g.sx + col as f32 * (cw + gap), gy + row as f32 * (ch + gap));
                if yy + ch > foot_top + 4.0 { break; }
                let h = Hit::Style(sid.to_string());
                let hk = ease!(&format!("welh style {sid}"), 0, hov(&h) as u8 as f32, 150.0);
                let picked = cur == *sid;
                let ok = ease!(&format!("welo style {sid}"), 0, picked as u8 as f32, 240.0);
                // (drawn on its own layer: it rises in and fades with the rest)
                let m = 10.0;
                if let Some(mut layer) = Pixmap::new(((cw + 2.0 * m) * s).ceil() as u32, ((ch + 2.0 * m) * s).ceil() as u32) {
                    crate::prefs::gallery_card(p, &mut layer.as_mut(), card, m, m - 2.0 * hk, cw, ch, s, picked, hk > 0.5, now_c);
                    over(pm, &layer, ((x - m) * s).round() as i32, ((yy - m + lift(a)) * s).round() as i32, a);
                }
                if ok > 0.01 { glow(pm, x, yy + lift(a) - 2.0 * hk, cw, ch, crate::draw::theme_corner(ch, 0.0), 16.0, 0.0, with_alpha(c.accent, 0.3 * ok * a), s); }
                hits.push((x, yy, cw, ch, h));
            }
        }
        4 => {
            // your real bar on a little screen, and the five styles: Settings' own parts
            let y = head(p, pm, c, g, 4, "Your bar", "Five ways to wear it. This is your real bar, as it looks right now.", ent, s);
            let a = rise(ent, 3);
            let st = t.bar.get_or_insert_with(|| Box::new(crate::prefs::Prefs::new("bar")));
            st.v = v.clone();
            st.hover = match hover { Some(Hit::Bar(b)) => Some(crate::prefs::Hit::Set("bar.style", b)), _ => None };
            let ih = crate::island::Spec::of(v).height as f32;
            let styles_h = 156.0;
            let chrome = 18.0 + 14.0 + 19.0 + 14.0 + (ih + 40.0) + 6.0 + 14.0 + 12.0;
            let cap = (foot_top - y - 14.0 - styles_h - chrome).clamp(60.0, 260.0);
            let mut their: Vec<(f32, f32, f32, f32, crate::prefs::Hit)> = Vec::new();
            let (pw_, ph_) = (pm.width(), pm.height());
            if let Some(mut layer) = Pixmap::new(pw_, ph_) {
                // (a short screen: the styles alone, without the preview over them)
                let h1 = if foot_top - y >= chrome + 60.0 + 14.0 + styles_h {
                    crate::pages::preview_cap(Some(cap));
                    let h1 = crate::barpage::part(p, Some(&mut layer.as_mut()), "bar:preview", g.sx, y, g.sw, s, st, &mut their);
                    crate::pages::preview_cap(None);
                    h1
                } else { -14.0 };
                their.clear();
                crate::barpage::part(p, Some(&mut layer.as_mut()), "barstyles", g.sx, y + h1 + 14.0, g.sw, s, st, &mut their);
                over(pm, &layer, 0, (lift(a) * s).round() as i32, a);
            }
            for h in their { if let crate::prefs::Hit::Set("bar.style", b) = h.4 { hits.push((h.0, h.1, h.2, h.3, Hit::Bar(b))); } }
        }
        5 => {
            let y = head(p, pm, c, g, 5, "The dock", "Your apps along the bottom. Hold an app (or the dock) for a moment to move apps, add or remove them.", ent, s);
            let a = rise(ent, 3);
            let on = get("dock.enabled").as_bool() != Some(false);
            let ok = ease!("weldock", 0, on as u8 as f32, 240.0);
            let yy = y + lift(a);
            crate::cc::toggle(p, pm, g.sx, yy, on, s);
            let lt = "Use the dock";
            p.text_k(pm, lt, (g.sx + 64.0) * s, (yy + 16.0) * s, 15.0 * s, alpha(c.text, a), 5);
            hits.push((g.sx, y, 64.0 + p.width_k(lt, 15.0 * s, 5) / s, 32.0, Hit::DockOn));
            // each way of showing it, drawn: a little screen with its dock
            let cur = get("dock.show").as_str().unwrap_or("empty").to_string();
            let gy = y + 32.0 + 24.0;
            let cols = if g.sw > 860.0 { 4 } else { 2 };
            let rows = DOCK.len().div_ceil(cols);
            let gap = 14.0;
            let cw = (g.sw - gap * (cols as f32 - 1.0)) / cols as f32;
            let ch = ((foot_top - gy - gap * (rows as f32 - 1.0)) / rows as f32).min(cw * 0.95).max(120.0);
            let dim = 0.45 + 0.55 * ok;
            let r = crate::draw::theme_corner(ch.min(60.0), 0.0);
            for (k, (did, name, desc)) in DOCK.iter().enumerate() {
                let (col, row) = (k % cols, k / cols);
                let a = rise(ent, 4 + k) * dim;
                let (x, yy) = (g.sx + col as f32 * (cw + gap), gy + row as f32 * (ch + gap) + lift(rise(ent, 4 + k)));
                let h = Hit::DockShow(did);
                let hk = ease!(&format!("welh dock {did}"), 0, (hov(&h) && on) as u8 as f32, 150.0);
                let pk = ease!(&format!("welo dock {did}"), 0, (cur == *did) as u8 as f32, 240.0);
                tile(pm, x, yy, cw, ch, r, pk, hk, c, a, s);
                // (the little screen)
                let dh = (ch - 74.0).clamp(40.0, cw * 0.5);
                let dw = (dh * 1.6).min(cw - 32.0);
                let (sx0, sy0) = (x + (cw - dw) / 2.0, yy + 16.0);
                dock_diagram(pm, did, sx0, sy0, dw, dh, c, a, pk, s);
                let tw = cw - 28.0;
                let nm = elided(p, name, 14.0 * s, tw * s, 5);
                p.text_k(pm, &nm, (x + 14.0) * s, (sy0 + dh + 20.0) * s, 14.0 * s, alpha(c.text, a), 5);
                let mut ly = sy0 + dh + 39.0;
                for l in wrap(p, desc, 12.0 * s, tw * s, 0).into_iter().take(2) { p.text_k(pm, &l, (x + 14.0) * s, ly * s, 12.0 * s, alpha(c.sub, a), 0); ly += 16.0; }
                if on { hits.push((x, gy + row as f32 * (ch + gap), cw, ch, h)); }
            }
        }
        6 => {
            let y = head(p, pm, c, g, 6, "Feel", "How Monolith moves, and how much it asks of your PC. Both are presets: Settings has every detail.", ent, s);
            // the presets picked now, from the settings they set
            let th = &v["theme"];
            let mv = if th["a11y"]["motion"].as_bool() == Some(true) { "calm" } else if th["animIntensity"].as_f64().unwrap_or(1.0) >= 0.75 { "lively" } else { "gentle" };
            let (blur, see, shadow) = (th["blur"].as_bool() == Some(true), th["transparency"].as_bool() != Some(false), th["shadow"]["on"].as_bool() != Some(false));
            let pf = if blur && see { "best" } else if see && shadow { "balanced" } else if !see && !shadow && !blur { "light" } else { "" };
            let mut yy = y;
            for (gi, (heading, list, cur)) in [("How it moves", MOVES, mv), ("How heavy it is", PERF, pf)].into_iter().enumerate() {
                let a = rise(ent, 3 + gi * 2);
                p.text_k(pm, heading, g.sx * s, (yy + 8.0 + lift(a)) * s, 13.0 * s, alpha(c.sub, a), 5);
                yy += 24.0;
                let cols = if g.sw > 700.0 { 3 } else { 1 };
                let gap = 12.0;
                let cw = (g.sw - gap * (cols as f32 - 1.0)) / cols as f32;
                let ch = if cols == 3 { ((foot_top - y - 48.0 - 36.0) / 2.0).clamp(84.0, 132.0) } else { 62.0 };
                for (k, (pid, name, desc, icon)) in list.iter().enumerate() {
                    let a = rise(ent, 4 + gi * 2 + k);
                    let (x, ry) = if cols == 3 { (g.sx + k as f32 * (cw + gap), yy) } else { (g.sx, yy + k as f32 * (ch + 8.0)) };
                    let ty = ry + lift(a);
                    let h = if gi == 0 { Hit::Moves(pid) } else { Hit::Perf(pid) };
                    let hk = ease!(&format!("welh feel {gi}"), k, hov(&h) as u8 as f32, 150.0);
                    let ok = ease!(&format!("welo feel {gi}"), k, (cur == *pid) as u8 as f32, 240.0);
                    let r = crate::draw::theme_corner(ch.min(56.0), 0.0);
                    tile(pm, x, ty, cw, ch, r, ok, hk, c, a, s);
                    let pad = 18.0;
                    // (the icon in a soft circle; for how it moves, a dot shows the motion while the pointer's there)
                    let (ix, iy) = (x + pad + 18.0, if cols == 3 { ty + pad + 18.0 } else { ty + ch / 2.0 });
                    Painter::pill(pm, (ix - 18.0) * s, (iy - 18.0) * s, 36.0 * s, 36.0 * s, crate::draw::theme_corner(36.0, 0.0) * s, alpha(c.acc_soft, a));
                    glyph_f(p, pm, icon, ix, iy, 19.0, alpha(c.accent, a), s, false);
                    let (tx, tw) = if cols == 3 { (x + pad, cw - 2.0 * pad) } else { (ix + 30.0, cw - (ix + 30.0 - x) - 40.0) };
                    let ny = if cols == 3 { iy + 34.0 } else { ty + ch / 2.0 - 9.0 };
                    p.text_k(pm, name, tx * s, ny * s, 15.0 * s, alpha(c.text, a), 5);
                    let lines = wrap(p, desc, 12.0 * s, tw * s, 0);
                    let mut ly = ny + 19.0;
                    for l in lines.iter().take(if cols == 3 { 2 } else { 1 }) { p.text_k(pm, l, tx * s, ly * s, 12.0 * s, alpha(c.sub, a), 0); ly += 16.0; }
                    if ok > 0.01 { glyph_f(p, pm, "check_circle", x + cw - 22.0, ty + 22.0, 18.0 * (0.6 + 0.4 * out_back(ok)), alpha(c.accent, ok * a), s, true); }
                    // (the demo: a dot crossing a track the way menus would move)
                    if gi == 0 && cols == 3 && !out {
                        if let Some((m, at)) = t.demo.filter(|d| d.0 == *pid && !crate::draw::still()) {
                            let e = (at.elapsed().as_secs_f32() * 1000.0) % 1500.0;
                            let q = seg(e, 150.0, 750.0);
                            let (k_, fa) = match m { "lively" => (crate::draw::out_back(q, 2.2), 1.0), "gentle" => (out_cubic(q), 1.0), _ => (1.0, in_out_sine(q)) };
                            let (tx0, tx1) = (ix + 30.0, x + cw - 40.0);
                            let tyy = iy;
                            Painter::pill(pm, tx0 * s, (tyy - 1.0) * s, (tx1 - tx0) * s, 2.0 * s, 1.0 * s, alpha(c.line, a));
                            let px_ = if m == "calm" { (tx0 + tx1) / 2.0 } else { tx0 + (tx1 - tx0) * k_ };
                            let back = 1.0 - seg(e, 1100.0, 1400.0);
                            Painter::pill(pm, (px_ - 6.0) * s, (tyy - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, alpha(c.accent, a * fa * back));
                        }
                    }
                    hits.push((x, ry, cw, ch, h));
                }
                yy += if cols == 3 { ch + 22.0 } else { 3.0 * (ch + 8.0) + 14.0 };
            }
        }
        7 => {
            let comp = crate::prefs::wm_name().unwrap_or("niri");
            let y = head(p, pm, c, g, 7, "Keys", &trf("The keys worth knowing (yours, from {}'s config), and a few things to try.", &[&comp]), ent, s);
            let cols = if g.sw > 820.0 { 2 } else { 1 };
            let gap = 28.0;
            let cw = (g.sw - gap * (cols as f32 - 1.0)) / cols as f32;
            let rh = 50.0;
            let keys = t.keys.clone();
            let cap_r = if crate::draw::look().square { 0.0 } else { 7.0 };
            let rows = keys.len().div_ceil(cols);
            let max_rows = (((foot_top - y - 110.0) / rh).floor() as usize).max(1);
            for (k, (i, kk)) in keys.iter().enumerate() {
                let (col, row) = (k / rows.min(max_rows).max(1), k % rows.min(max_rows).max(1));
                if col >= cols { break; }
                let a = rise(ent, 3 + row);
                let (ic, name, _, desc) = SHORTCUTS[*i];
                let (x, ry) = (g.sx + col as f32 * (cw + gap), y + row as f32 * rh + lift(a));
                // (a hairline between rows)
                if row > 0 { Painter::pill(pm, x * s, ry * s, cw * s, 1.0 * s, 0.0, alpha(c.line, a)); }
                glyph_f(p, pm, ic, x + 12.0, ry + rh / 2.0, 20.0, alpha(c.accent, a), s, false);
                let mut kx = x + cw;
                for key in kk.split(" + ").collect::<Vec<_>>().iter().rev() {
                    let tw = p.width_k(key, 12.0 * s, 5) / s;
                    let kw_ = (tw + 16.0).max(30.0);
                    kx -= kw_;
                    // (a keycap: its face, and its side a little darker under it)
                    Painter::pill(pm, kx * s, (ry + 12.0 + 3.0) * s, kw_ * s, 26.0 * s, cap_r * s, alpha(Color::BLACK, 0.25 * a));
                    crate::prefs::boxed(pm, kx, ry + 12.0, kw_, 26.0, cap_r, alpha(c.card_hi, a), 1.0, alpha(c.line, a), s);
                    p.text_k(pm, key, (kx + (kw_ - tw) / 2.0) * s, (ry + 25.0) * s, 12.0 * s, alpha(c.text, a), 5);
                    kx -= 5.0;
                }
                let tx = x + 36.0;
                p.text_k(pm, name, tx * s, (ry + 17.0) * s, 14.0 * s, alpha(c.text, a), 5);
                let d = elided(p, desc, 12.0 * s, (kx - 8.0 - tx).max(20.0) * s, 0);
                p.text_k(pm, &d, tx * s, (ry + 35.0) * s, 12.0 * s, alpha(c.sub, a), 0);
            }
            let used = rows.min(max_rows) as f32;
            let mut ty = if keys.is_empty() {
                for l in wrap(p, "Monolith's keys weren't found in your config: Settings → Keyboard shortcuts lists them all.", 14.0 * s, g.sw * s, 0) { p.text_k(pm, &l, g.sx * s, (y + 10.0) * s, 14.0 * s, c.sub, 0); }
                y + 40.0
            } else { y + used * rh + 18.0 };
            // things to try: small cards in a row
            let tcols = if g.sw > 820.0 { 4 } else { 2 };
            let tgap = 12.0;
            let tw = (g.sw - tgap * (tcols as f32 - 1.0)) / tcols as f32;
            let th = 70.0;
            for (k, (ic, tip)) in TIPS.iter().enumerate() {
                let a = rise(ent, 9 + k);
                let (x, yy) = (g.sx + (k % tcols) as f32 * (tw + tgap), ty + (k / tcols) as f32 * (th + tgap) + lift(a));
                if yy + th > foot_top + 4.0 { break; }
                tile(pm, x, yy, tw, th, crate::draw::theme_corner(th.min(50.0), 0.0), 0.0, 0.0, c, a, s);
                glyph_f(p, pm, ic, x + 24.0, yy + th / 2.0, 20.0, alpha(c.accent, a), s, false);
                let mut ly = yy + th / 2.0 - 8.0;
                let lines = wrap(p, tip, 12.5 * s, (tw - 58.0) * s, 0);
                if lines.len() < 2 { ly += 8.0; }
                for l in lines.iter().take(2) { p.text_k(pm, l, (x + 46.0) * s, ly * s, 12.5 * s, alpha(c.text, a), 0); ly += 17.0; }
            }
            ty += th;
            let _ = ty;
        }
        _ => {
            // the finale: the monolith, rings of light going out from it once, what you picked
            let k = if moving { since(t.done_at, 1700.0) } else { 1.0 };
            let cx = g.sx + g.sw / 2.0;
            let mw = (lh * 0.05).clamp(34.0, 58.0);
            let mh = mw * 2.4;
            let top = g.top + 10.0;
            let ma = out_cubic(seg(k, 0.0, 0.3));
            let hy = top + mh;
            for i in 0..3 {
                let rk = seg(k, 0.12 + i as f32 * 0.12, 0.7 + i as f32 * 0.12);
                if rk <= 0.0 || rk >= 1.0 { continue; }
                let rr = 30.0 + g.sw * 0.35 * out_cubic(rk);
                let ry = rr * 0.22;
                let mut pb = tiny_skia::PathBuilder::new();
                if let Some(oval) = tiny_skia::Rect::from_xywh((cx - rr) * s, (hy - ry) * s, 2.0 * rr * s, 2.0 * ry * s) { pb.push_oval(oval); }
                if let Some(path) = pb.finish() {
                    let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(alpha(lighter(c.accent, 0.3), (1.0 - rk).powi(2) * 0.7));
                    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 2.0 * s, ..Default::default() }, Transform::identity(), None);
                }
            }
            light_line(pm, cx, hy, (g.sw * 0.3) * out_expo(seg(k, 0.05, 0.5)), s, c.accent, ma);
            let land = (std::f32::consts::PI * seg(k, 0.05, 0.4)).sin().max(0.0);
            monolith(pm, cx - mw / 2.0, hy - mh * out_back(seg(k, 0.0, 0.35)).min(1.05), mw, mh, s, c.accent, c.deep, 0.45 + 0.4 * land, seg(k, 0.3, 0.9), ma);
            let mut y = hy + 44.0;
            let ta = out_cubic(seg(k, 0.25, 0.55));
            let title = if t.who.is_empty() { tr("You're all set").to_string() } else { trf("You're all set, {}", &[&t.who]) };
            let mut px = (44.0 * g.k).round();
            while px > 24.0 && p.width_k(&title, px * s, 3) / s > g.sw { px -= 2.0; }
            let tw = p.width_k(&title, px * s, 3) / s;
            p.text_k(pm, &title, (cx - tw / 2.0) * s, (y + px * 0.6 + lift(ta)) * s, px * s, alpha(c.text, ta), 3);
            y += px * 1.25 + 6.0;
            let la = out_cubic(seg(k, 0.35, 0.65));
            for l in balanced(p, "Enjoy Monolith. Settings has everything else, and this tour is in Settings → Updates & system → Updates & about whenever you want it again.", 16.0 * s, g.sw.min(600.0) * s, 0) {
                let lw2 = p.width(&l, 16.0 * s) / s;
                p.text_k(pm, &l, (cx - lw2 / 2.0) * s, (y + 11.0 + lift(la)) * s, 16.0 * s, alpha(c.sub, la), 0);
                y += 24.0;
            }
            y += 22.0;
            // what you picked, as chips
            let lang = crate::i18n::lang();
            let lang_n = crate::i18n::LANGS.iter().find(|l| l.0 == lang).map_or("English", |l| l.2).to_string();
            let style_id = get("theme.style").as_str().filter(|x| !x.is_empty()).unwrap_or("material").to_string();
            let style_n = crate::prefs::dyn_opts("styles").iter().find(|o| matches!(o.0, crate::prefs::Lit::S(i) if i == style_id)).map_or(style_id.clone(), |o| tr(o.1).to_string());
            let bar_id = get("bar.style").as_str().unwrap_or("island").to_string();
            let bar_n = BARS.iter().find(|b| b.0 == bar_id).map_or(bar_id.clone(), |b| tr(b.1).to_string());
            let dock_n = if get("dock.enabled").as_bool() == Some(false) { tr("No dock").to_string() } else { let d = get("dock.show").as_str().unwrap_or("empty").to_string(); DOCK.iter().find(|x| x.0 == d).map_or(d.clone(), |x| tr(x.1).to_string()) };
            let chips = [("language", lang_n), ("palette", style_n), ("view_carousel", bar_n), ("dock_to_bottom", dock_n)];
            let ca = out_cubic(seg(k, 0.45, 0.75));
            let widths: Vec<f32> = chips.iter().map(|(_, l)| p.width_k(l, 13.0 * s, 5) / s + 18.0 + 8.0 + 28.0).collect();
            let total: f32 = widths.iter().sum::<f32>() + 8.0 * (chips.len() as f32 - 1.0);
            let mut x = cx - total.min(g.sw) / 2.0;
            let chip_r = crate::draw::theme_corner(34.0, 0.0);
            for (i, ((ic, l), cw)) in chips.iter().zip(&widths).enumerate() {
                let a = ca * out_cubic(seg(k, 0.45 + i as f32 * 0.05, 0.8 + i as f32 * 0.05));
                if x + cw > g.sx + g.sw + 1.0 { break; }
                crate::prefs::boxed(pm, x, y + lift(a), *cw, 34.0, chip_r, alpha(c.card, a), 1.0, alpha(c.line, a), s);
                glyph_f(p, pm, ic, x + 14.0 + 9.0, y + 17.0 + lift(a), 16.0, alpha(c.accent, a), s, false);
                p.text_k(pm, l, (x + 14.0 + 18.0 + 8.0) * s, (y + 17.0 + lift(a)) * s, 13.0 * s, alpha(c.text, a), 5);
                x += cw + 8.0;
            }
            y += 34.0 + 34.0;
            // open Settings, or start
            let ba = out_back(seg(k, 0.55, 0.9)).clamp(0.0, 1.2);
            let bav = ba.clamp(0.0, 1.0);
            let w1 = { let tw = p.width_k("Open Settings", 13.0 * s, 5) / s; tw + 26.0 + 36.0 };
            let w2 = { let tw = p.width_k("Start using Monolith", 15.0 * s, 5) / s; tw + 26.0 + 52.0 };
            let bx = cx - (w1 + 12.0 + w2) / 2.0;
            let by = y + 25.0 + crate::draw::travel(16.0) * (1.0 - ba);
            let h1 = ease!("welfin", 0, hov(&Hit::Settings) as u8 as f32, 150.0);
            let h2 = ease!("welfin", 1, hov(&Hit::Done) as u8 as f32, 150.0);
            button(p, pm, bx, by, "Open Settings", "settings", false, false, h1, c, bav, s, false);
            button(p, pm, bx + w1 + 12.0, by, "Start using Monolith", "rocket_launch", true, true, h2, c, bav, s, true);
            hits.push((bx, by - 21.0, w1, 42.0, Hit::Settings));
            hits.push((bx + w1 + 12.0, by - 25.0, w2, 50.0, Hit::Done));
            // back, quietly
            let hb = ease!("welhov", 2, hov(&Hit::Back) as u8 as f32, 150.0);
            let bl = "Back";
            let bw = p.width_k(bl, 13.0 * s, 5) / s;
            p.text_k(pm, bl, (g.sx + g.sw - bw) * s, g.foot * s, 13.0 * s, alpha(crate::draw::lerp(c.faint, c.text, hb), bav), 5);
            hits.push((g.sx + g.sw - bw - 8.0, g.foot - 14.0, bw + 16.0, 28.0, Hit::Back));
        }
    }
}

/// a way of showing the dock, drawn: a little screen, a window where there'd be one, the dock
#[allow(clippy::too_many_arguments)]
fn dock_diagram(pm: &mut PixmapMut, kind: &str, x: f32, y: f32, w: f32, h: f32, c: &Pal, a: f32, picked: f32, s: f32) {
    let r = if crate::draw::look().square { 0.0 } else { 7.0 };
    let screen = crate::draw::lerp(alpha(c.text, 0.06), c.acc_soft, 0.5 * picked);
    crate::prefs::boxed(pm, x, y, w, h, r, alpha(screen, a), 1.0, alpha(c.line, a), s);
    // (a bar at its top)
    Painter::pill(pm, (x + w * 0.35) * s, (y + 4.0) * s, (w * 0.3) * s, 4.0 * s, 2.0 * s, alpha(c.text, 0.35 * a));
    let window = |pm: &mut PixmapMut, wx: f32, wy: f32, ww: f32, wh: f32| {
        crate::prefs::boxed(pm, wx, wy, ww, wh, r * 0.6, alpha(c.card_hi, a), 1.0, alpha(c.line, a), s);
        Painter::pill(pm, (wx + 4.0) * s, (wy + 4.0) * s, (ww * 0.3) * s, 3.0 * s, 1.5 * s, alpha(c.text, 0.3 * a));
    };
    let (dw, dh) = (w * 0.42, (h * 0.11).max(5.0));
    let dock = |pm: &mut PixmapMut, dx: f32, dy: f32, k: f32| {
        Painter::pill(pm, dx * s, dy * s, dw * s, dh * s, (dh / 2.0) * s, alpha(c.accent, a * k));
        for i in 0..4 { let ix = dx + dw * (0.16 + 0.23 * i as f32); Painter::pill(pm, (ix - dh * 0.28) * s, (dy + dh * 0.22) * s, (dh * 0.56) * s, (dh * 0.56) * s, (dh * 0.28) * s, alpha(c.on_accent, 0.8 * a * k)); }
    };
    let bottom = y + h - dh - 5.0;
    match kind {
        "dodge" => { window(pm, x + w * 0.12, y + h * 0.2, w * 0.45, h * 0.62); dock(pm, x + w * 0.52, bottom, 1.0); }
        "always" => { window(pm, x + w * 0.18, y + h * 0.18, w * 0.64, h * 0.56); dock(pm, x + (w - dw) / 2.0, bottom, 1.0); }
        "empty" => { dock(pm, x + (w - dw) / 2.0, bottom, 1.0); }
        _ => {
            window(pm, x + w * 0.1, y + h * 0.18, w * 0.8, h * 0.72);
            // (only a hint of it at the edge, and the pointer going there)
            Painter::pill(pm, (x + (w - dw) / 2.0) * s, (y + h - 4.0) * s, dw * s, 2.5 * s, 1.25 * s, alpha(c.accent, a));
            let mut pb = tiny_skia::PathBuilder::new();
            let (px_, py_) = (x + w / 2.0, y + h - 12.0);
            pb.move_to(px_ * s, (py_ - 9.0) * s); pb.line_to(px_ * s, py_ * s); pb.move_to((px_ - 4.0) * s, (py_ - 4.0) * s); pb.line_to(px_ * s, py_ * s); pb.line_to((px_ + 4.0) * s, (py_ - 4.0) * s);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(alpha(c.accent, a));
                pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 1.8 * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None);
            }
        }
    }
}

/// the settings a "how it moves" preset stands for
pub fn moves_settings(id: &str) -> Vec<(&'static str, Value)> {
    // (picked: something is to move)
    let mut set: Vec<(&'static str, Value)> = match id {
        "calm" => vec![("theme.animations", true.into()), ("theme.a11y.motion", true.into())],
        "gentle" => vec![("theme.animations", true.into()), ("theme.a11y.motion", false.into()), ("theme.animIntensity", 0.4.into())],
        _ => vec![("theme.animations", true.into()), ("theme.a11y.motion", false.into()), ("theme.animIntensity", 1.0.into())],
    };
    set.push(("theme.still", false.into()));
    set
}

/// the settings a "how heavy it is" preset stands for
pub fn perf_settings(id: &str) -> Vec<(&'static str, Value)> {
    match id {
        "best" => vec![("theme.blur", true.into()), ("theme.transparency", true.into()), ("theme.shadow.on", true.into())],
        "light" => vec![("theme.blur", false.into()), ("theme.transparency", false.into()), ("theme.shadow.on", false.into()), ("theme.effects.grain", false.into())],
        _ => vec![("theme.blur", false.into()), ("theme.transparency", true.into()), ("theme.shadow.on", true.into())],
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// every page draws at the sizes screens come in (small laptop, 1080p, 1440p, ultrawide,
    /// portrait), in English and in Japanese, without a panic; nothing outside the screen to click
    #[test]
    fn pages_draw_at_every_size() {
        // (side by side: each waits for what eases on every page)
        std::thread::scope(|sc| for size in [(1280u32, 720u32), (1366, 768), (1920, 1080), (2560, 1440), (3440, 1440), (1080, 1920), (800, 600)] { sc.spawn(move || pages_at(size)); });
    }
    fn pages_at((w, h): (u32, u32)) {
        let mut p = Painter::new();
        let v = crate::prefs::load();
        {
            let mut t = Tour::new();
            // (open 12 s: between the first page's sheens, which move)
            t.opened = Instant::now() - std::time::Duration::from_secs(12);
            t.keys = vec![(0, "Super + Space".into()), (2, "Super + S".into()), (8, "Super + L".into())];
            let mut canvas = vec![0u8; (w * h * 4) as usize];
            for step in 0..STEPS {
                t.step = step; t.turn = None; t.sig = None;
                t.entered = Instant::now() - std::time::Duration::from_secs(5);
                if step + 1 == STEPS { t.done_at = Some(Instant::now() - std::time::Duration::from_secs(5)); }
                let hits = paint(&mut p, &mut canvas, w, h, 1.0, &mut t, &v, None);
                assert!(!hits.is_empty(), "{w}x{h} page {step}: nothing to click");
                for hb in &hits { assert!(hb.0 >= -1.0 && hb.1 >= -1.0 && hb.0 + hb.2 <= w as f32 + 1.0 && hb.1 + hb.3 <= h as f32 + 1.0, "{w}x{h} page {step}: {:?} off the screen", hb); }
                // (a frame with nothing changed and nothing moving isn't drawn again)
                // (once what eases has come to rest: the rail sliding in, the dots)
                let at = Instant::now();
                while !t.skip && at.elapsed().as_millis() < 2500 { std::thread::sleep(std::time::Duration::from_millis(8)); let _ = paint(&mut p, &mut canvas, w, h, 1.0, &mut t, &v, None); }
                // (a test has no thread finding fonts for letters its font lacks: drawn while it waits)
                assert!(t.skip || p.waiting(), "{w}x{h} page {step}: still drawn with nothing changed");
            }
        }
    }

    #[test]
    fn presets_are_recognised_back() {
        // (what a preset writes is what the page reads as that preset)
        for (id, _, _, _) in MOVES {
            let mut v = serde_json::json!({"theme": {"a11y": {}}});
            for (k, x) in moves_settings(id) { let parts: Vec<&str> = k.split('.').collect(); let mut at = &mut v; for p_ in &parts[..parts.len() - 1] { at = at.as_object_mut().unwrap().entry(*p_).or_insert(serde_json::json!({})); } at[parts[parts.len() - 1]] = x; }
            let th = &v["theme"];
            let mv = if th["a11y"]["motion"].as_bool() == Some(true) { "calm" } else if th["animIntensity"].as_f64().unwrap_or(1.0) >= 0.75 { "lively" } else { "gentle" };
            assert_eq!(mv, *id);
        }
        for (id, _, _, _) in PERF {
            let mut v = serde_json::json!({"theme": {"shadow": {}, "effects": {}}});
            for (k, x) in perf_settings(id) { let parts: Vec<&str> = k.split('.').collect(); let mut at = &mut v; for p_ in &parts[..parts.len() - 1] { at = at.as_object_mut().unwrap().entry(*p_).or_insert(serde_json::json!({})); } at[parts[parts.len() - 1]] = x; }
            let th = &v["theme"];
            let (blur, see, shadow) = (th["blur"].as_bool() == Some(true), th["transparency"].as_bool() != Some(false), th["shadow"]["on"].as_bool() != Some(false));
            let pf = if blur && see { "best" } else if see && shadow { "balanced" } else if !see && !shadow && !blur { "light" } else { "" };
            assert_eq!(pf, *id);
        }
    }

    /// how long a frame of each page takes on a 2560 by 1440 screen:
    /// cargo test --release --offline tour_frame_times -- --ignored --nocapture
    #[test]
    #[ignore]
    fn tour_frame_times() {
        let (w, h) = (2560u32, 1440u32);
        let mut p = Painter::new();
        let v = crate::prefs::load();
        let mut t = Tour::new();
        t.opened = Instant::now() - std::time::Duration::from_secs(10);
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        let at = Instant::now();
        let _ = build_bg(&p, None, w, h);
        println!("backdrop: {:.1} ms", at.elapsed().as_secs_f64() * 1000.0);
        for step in 0..STEPS {
            t.step = step; t.turn = None; t.sig = None;
            t.entered = Instant::now();
            let at = Instant::now();
            let mut n = 0;
            while t.entered.elapsed().as_millis() < 900 { t.sig = None; paint(&mut p, &mut canvas, w, h, 1.0, &mut t, &v, None); n += 1; }
            println!("page {step}: {:.2} ms a frame while it comes in", at.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
    }
}
