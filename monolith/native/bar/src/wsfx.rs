//! Switching workspaces (Settings → Animations → Workspace switching), as the shell's
//! island/WorkspaceFade.qml and Look.applyWorkspaceSwitch. niri only slides workspaces up and down;
//! the rest is drawn here over the switch, on a surface that takes no input:
//! - Fade: niri switches at once, and the wallpaper covers the screen as it does, then fades away
//!   (the new workspace's windows fade in over it);
//! - Slide and fade: niri's slide, with the wallpaper coming over it and fading away;
//! - Slide sideways: niri switches at once, and the wallpaper over the new workspace is taken away
//!   from one side to the other with a soft edge;
//! - The effects (any of them, whatever the style; "The style's own" picks the style's): the
//!   slide with light over it going the same way. Glitch (a neon line split into the accent and
//!   the danger colour, scanlines behind it), Ripples (glass rings spreading from the middle),
//!   Frost (the edges icing over and clearing), Pencil (hatching sweeping across), Phosphor line
//!   (a CRT's line and scanlines), Fold (a paper crease passing), Dust (specks drifting the way it
//!   goes), Shutter (slats closing and opening), Sheen (a light across, corner to corner), Flow
//!   (Fluid's: soft blobs of colour drifting, a wave of light at their front) and Snowfall
//!   (Christmas's: snow falling the way it goes, a few flakes glinting).
//!
//! Every frame is a picture the size of the screen, so they're drawn smaller (a million pixels
//! at most; the compositor scales them up: soft light loses nothing) and one a frame, when the
//! compositor asks for the next (main.rs): a timer at 60 a second drew on a 240 Hz screen when it
//! liked, and a 2560 × 1440 picture took long enough that it looked like 30.
//! The wallpaper is kept at the screen's size (drawn as it is, no scaling, so a frame is quick),
//! and only while a style that uses it is picked.

use std::collections::HashMap;

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Fade, SlideFade, Wipe, Sweep, Ripples, Frost, Pencil, Phosphor, Fold, Dust, Shutter, Sheen, Flow, Snow }

impl Kind {
    /// light over the compositor's own slide (no wallpaper over the switch)
    pub fn light(self) -> bool { !matches!(self, Kind::Fade | Kind::SlideFade | Kind::Wipe) }
    /// an effect that is the switch itself, not light over a slide: Hyprland fades the workspaces
    /// under it; on niri the switch is at once and the wallpaper over the new workspace is taken
    /// away in the effect's shape (a growing ring, slats opening; the others fade it)
    pub fn reveal(self) -> bool { matches!(self, Kind::Ripples | Kind::Frost | Kind::Pencil | Kind::Dust | Kind::Shutter | Kind::Sheen | Kind::Flow | Kind::Snow) }
    /// it needs the wallpaper over the switch
    pub fn uses_cover(self, hyprland: bool) -> bool { !self.light() || (self.reveal() && !hyprland) }
}

/// the style as the compositor's told it: "The style's own" as the style's effect
pub fn resolved(style: &str) -> String {
    if style == "fx" { style_effect(crate::draw::style_now()["fx"].as_str().unwrap_or("")).to_string() } else { style.to_string() }
}

/// the effects anyone can pick (Settings → Animations → Workspace switching), with their names
pub const EFFECTS: &[(&str, &str)] = &[("ripples", "Ripples"), ("frost", "Frost"), ("pencil", "Pencil"), ("phosphor", "Phosphor line"), ("fold", "Fold"),
    ("dust", "Dust"), ("shutter", "Shutter"), ("sheen", "Sheen"), ("flow", "Flow"), ("snow", "Snowfall"), ("glitch", "Glitch")];

/// a style's own effect (its look's fx) as one of those
pub fn style_effect(fx: &str) -> &'static str {
    match fx { "liquid" => "ripples", "fjord" => "frost", "doodle" => "pencil", "terminal" => "phosphor", "paper" => "fold", "concrete" => "dust",
        "industrial" => "shutter", "luxe" => "sheen", "fluid" => "flow", "christmas" => "snow", "aero" => "ripples", "manga" => "pencil", _ => "glitch" }
}

/// the setting, with the shell's defaults
pub fn setting() -> (String, String, String) {
    let v = crate::prefs::load();
    let w = &v["animations"]["workspaceSwitch"];
    let s = |k: &str, d: &str| w[k].as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string();
    (s("style", "slidevert"), s("speed", "normal"), s("feel", "smooth"))
}

/// what's drawn over a switch for a style (on niri; Hyprland animates every style itself, but
/// Glitch and the style's effect are light over its slide there too)
pub fn kind_of(style: &str, hyprland: bool) -> Option<Kind> {
    // (Reduce motion: a fade at most)
    if crate::draw::reduced_motion() && style != "off" { return (!hyprland).then_some(Kind::Fade); }
    match style {
        "fx" => kind_of(style_effect(crate::draw::style_now()["fx"].as_str().unwrap_or("")), hyprland),
        "glitch" => Some(Kind::Sweep),
        "ripples" => Some(Kind::Ripples), "frost" => Some(Kind::Frost), "pencil" => Some(Kind::Pencil), "phosphor" => Some(Kind::Phosphor),
        "fold" => Some(Kind::Fold), "dust" => Some(Kind::Dust), "shutter" => Some(Kind::Shutter), "sheen" => Some(Kind::Sheen),
        "flow" => Some(Kind::Flow), "snow" => Some(Kind::Snow),
        "fade" if !hyprland => Some(Kind::Fade),
        "slidefadevert" if !hyprland => Some(Kind::SlideFade),
        "slide" if !hyprland => Some(Kind::Wipe),
        _ => None,
    }
}

/// how long it lasts at a speed (the shell's numbers)
pub fn ms_of(kind: Kind, speed: &str) -> u64 {
    let i = ["relaxed", "normal", "fast", "fastest"].iter().position(|s| *s == speed).unwrap_or(1);
    match kind { Kind::Wipe | Kind::SlideFade => [560, 400, 300, 220][i], Kind::Fade => [420, 300, 220, 150][i],
        Kind::Ripples | Kind::Frost | Kind::Dust | Kind::Flow | Kind::Snow => [760, 560, 440, 340][i], _ => [640, 470, 370, 290][i] }
}

/// the setting handed to the compositor: niri's workspace-switch (off where it's drawn here over
/// an instant switch, else a spring at that speed and feel), or Hyprland's animations file
pub fn apply() {
    let (style, speed, feel) = setting();
    let style = resolved(&style);
    let Some(dir) = crate::makepal::shell_dir() else { return };
    if crate::hypr::here() {
        let c = serde_json::json!({ "style": style, "speed": speed, "feel": feel }).to_string();
        crate::reap::bg(std::process::Command::new("python3").arg(dir.join("scripts/hypr_anims.py")).args(["apply", &c]).spawn());
        return;
    }
    // (DriftWM: a "workspace" is a place on its canvas, and it glides the view there itself)
    if crate::drift::here() { return; }
    // (Bedrock: niri's value, in its animations.toml as Settings → Animations writes it (its
    // workspace time). It went to Umbriel's settings before (Bedrock answers as Umbriel), and the
    // speed picked here changed nothing)
    if crate::umbriel::bedrock() {
        // (Fade (and Reduce motion): Bedrock's crossfade, as long as the shell's own fade)
        let fade = style == "fade" || (crate::draw::reduced_motion() && style != "off");
        let val = if fade { format!("{{ duration-ms {}; fade; }}", ms_of(Kind::Fade, &speed)) } else { niri_value(&style, &speed, &feel) };
        std::thread::spawn(move || { crate::prefs::bedrock_anim("workspace-switch", Some(&val)); });
        return;
    }
    // (Umbriel moves its workspaces itself: its slide at the speed and feel picked, a crossfade
    // for Fade and under the effects that are the switch, or not at all. Nothing was told to it
    // before, so what you picked here changed nothing there)
    if crate::umbriel::here() {
        let want = umbriel_want(&style, &speed, &feel);
        std::thread::spawn(move || { crate::prefs::umbriel_set(&umbriel_pairs(&want)); });
        return;
    }
    // (sway switches workspaces at once: nothing to set; the effects are over that switch)
    if crate::sway::here() { return; }
    // (mango slides its tags itself: how long, and which way (sideways for "Slide sideways", else
    // up and down, as niri's workspaces go); the effects are light over that slide)
    if crate::mango::here() {
        let ms = match speed.as_str() { "relaxed" => 450, "fast" => 230, "fastest" => 160, _ => 320 };
        let sideways = if style == "slide" { "1" } else { "0" };
        std::thread::spawn(move || { crate::prefs::mango_set(&[("animation_duration_tag", ms.to_string()), ("tag_animation_direction", sideways.to_string())]); });
        return;
    }
    let val = niri_value(&style, &speed, &feel);
    let nd = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
    let _ = std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).args(["set", &nd, "animations", "workspace-switch", &val]).status();
}

/// niri's workspace-switch for a setting: off where it's drawn here over an instant switch, else
/// a spring at that speed and feel
fn niri_value(style: &str, speed: &str, feel: &str) -> String {
    let stiff = match speed { "relaxed" => 450, "fast" => 1500, "fastest" => 2500, _ => 900 };
    let ratio = if feel == "bouncy" { 0.6 } else { 1.0 };
    let instant = ["off", "fade", "slide"].contains(&style) || kind_of(style, false).is_some_and(|k| k.reveal());
    if instant { "{ off; }".to_string() } else { format!("{{ spring damping-ratio={ratio:.1} stiffness={stiff} epsilon=0.0001; }}") }
}

/// Umbriel's workspace switch for a setting: "slide", "fade" or "off", the slide's spring
/// (damping, stiffness) and the fade's length
fn umbriel_want(style: &str, speed: &str, feel: &str) -> (&'static str, String, u64) {
    let i = ["relaxed", "normal", "fast", "fastest"].iter().position(|s| *s == speed).unwrap_or(1);
    let ratio = if feel == "bouncy" { "0.6" } else { "1" };
    // (Reduce motion: a fade at most, as everywhere)
    let kind = if style == "off" { "off" } else if style == "fade" || crate::draw::reduced_motion() || kind_of(style, true).is_some_and(|k| k.reveal()) { "fade" } else { "slide" };
    (kind, format!("spring:{ratio},{}", [450, 900, 1500, 2500][i]), [420, 300, 220, 150][i])
}

fn umbriel_pairs(want: &(&'static str, String, u64)) -> [(&'static str, serde_json::Value); 3] {
    [("monolith.ws.style", serde_json::Value::from(want.0)), ("monolith.ws.curve", serde_json::Value::from(want.1.clone())), ("monolith.ws.ms", serde_json::Value::from(want.2))]
}

/// at the shell's start on Umbriel: a setting Umbriel's config doesn't have yet (made on another
/// desktop, or before Umbriel was told at all) is handed over. Never changed from the default:
/// Umbriel's own is left as it is
pub fn umbriel_catch_up() {
    if !crate::umbriel::here() { return; }
    let (style, speed, feel) = setting();
    std::thread::spawn(move || {
        let conf = crate::prefs::umbriel_conf_now();
        let told = conf["monolith.ws.style"].as_str().unwrap_or("");
        if told.is_empty() && (style.as_str(), speed.as_str(), feel.as_str()) == ("slidevert", "normal", "smooth") { return; }
        let want = umbriel_want(&resolved(&style), &speed, &feel);
        if told != want.0 || conf["monolith.ws.curve"].as_str() != Some(want.1.as_str()) || conf["monolith.ws.ms"].as_u64() != Some(want.2) {
            crate::prefs::umbriel_set(&umbriel_pairs(&want));
        }
    });
}

/// at the shell's start on Hyprland: an effect that's the switch itself while Hyprland's file still
/// slides (set before this shell, or "The style's own" under another style) is told again
pub fn hypr_catch_up() {
    if !crate::hypr::here() { return; }
    let style = resolved(&setting().0);
    let Some(want) = kind_of(&style, true).map(|k| if k.reveal() { "\"fade\"" } else { "\"slidevert\"" }) else { return };
    let conf = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    let Ok(text) = std::fs::read_to_string(format!("{conf}/hypr/monolith/animations.lua")) else { return };
    let line = text.lines().find(|l| l.contains("leaf = \"workspaces\"")).unwrap_or("");
    if !line.is_empty() && !line.contains(&format!("style = {want}")) { apply(); }
}

/// a wallpaper at the screen's size (for Fade and the wipe), by screen: (its path, the picture)
/// Let go after two minutes without a switch (a whole screen's picture each, 33 MB at 4K) and made
/// again at the next one: read at the screen's size, that's a moment, not the whole photo
#[derive(Default)]
pub struct Covers { m: HashMap<String, (std::path::PathBuf, Pixmap)>, used: std::cell::Cell<Option<std::time::Instant>> }

/// how long the covers are kept with no workspace switch
const COVERS_KEPT: std::time::Duration = std::time::Duration::from_secs(120);

impl Covers {
    /// the screen's, made when it isn't there or the wallpaper changed (w × h: the screen's pixels)
    pub fn get(&mut self, screen: &str, w: u32, h: u32) -> Option<&Pixmap> {
        let path = crate::wall::path_for(screen)?;
        let fresh = self.m.get(screen).is_some_and(|c| c.0 == path && c.1.width() == w && c.1.height() == h);
        self.used.set(Some(std::time::Instant::now()));
        if !fresh {
            // (already B, G, R, A, the buffers' order; read only as big as the screen needs)
            let (w, h) = (w.max(1), h.max(1));
            let px = Pixmap::from_vec(crate::wall::render(&path, w, h)?, tiny_skia::IntSize::from_wh(w, h)?)?;
            self.m.insert(screen.to_string(), (path, px));
        }
        self.m.get(screen).map(|c| &c.1)
    }
    /// the one made already (drawing: no settings read per frame)
    pub fn peek(&self, screen: &str) -> Option<&Pixmap> {
        if self.m.contains_key(screen) { self.used.set(Some(std::time::Instant::now())); }
        self.m.get(screen).map(|c| &c.1)
    }
    pub fn clear(&mut self) { self.m.clear(); }
    /// (every second) let them go when no switch has used them for a while; true: something went
    pub fn drop_idle(&mut self) -> bool {
        if self.m.is_empty() || self.used.get().is_some_and(|t| t.elapsed() < COVERS_KEPT) { return false; }
        if self.used.get().is_none() { self.used.set(Some(std::time::Instant::now())); return false; }
        self.m.clear();
        self.used.set(None);
        true
    }
}

fn out_cubic(t: f32) -> f32 { 1.0 - (1.0 - t).powi(3) }
fn out_quad(t: f32) -> f32 { 1.0 - (1.0 - t) * (1.0 - t) }

/// one frame `t` (0 … 1 through it, `elapsed_ms` in) of an effect, into a w × h buffer
#[allow(clippy::too_many_arguments)]
/// `holes`: the bars on this screen (x, y, w, h, corner; buffer pixels), left clear so they stay
/// on top, as the shell draws this under its bar
/// `k`: its pixels to the screen's logical ones (drawn smaller than the screen: under 1)
pub fn paint(canvas: &mut [u8], w: u32, h: u32, kind: Kind, t: f32, elapsed_ms: f32, dir: f32, seed: f32, cover: Option<&Pixmap>, colors: &crate::palette::Colors, holes: &[(f32, f32, f32, f32, f32)], k: f32) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    if kind.light() && kind != Kind::Sweep {
        // (niri: the wallpaper over the new workspace, taken away in the effect's shape)
        if let Some(c) = cover.filter(|c| c.width() == w && c.height() == h) { reveal(&mut pm, c, kind, t.clamp(0.0, 1.0), seed); }
        light(&mut pm, kind, t.clamp(0.0, 1.0), dir, seed, colors, k);
        for &(x, y, hw, hh, r) in holes { crate::notify::clear_inside(&mut pm, x, y, hw, hh, r); }
        return;
    }
    let t = t.clamp(0.0, 1.0);
    // (the cover is the buffer's size: copied, or blended at an opacity)
    let draw_cover = |pm: &mut PixmapMut, a: f32| {
        let Some(c) = cover else { return };
        if c.width() != w || c.height() != h { return; }
        let a = a.clamp(0.0, 1.0);
        if a >= 0.999 { pm.data_mut().copy_from_slice(c.data()); return; }
        if a <= 0.001 { return; }
        // (into a clear buffer: the picture's bytes, premultiplied, times the opacity)
        let k = (a * 256.0) as u16;
        for (d, s) in pm.data_mut().iter_mut().zip(c.data()) { *d = ((*s as u16 * k) >> 8) as u8; }
    };
    match kind {
        Kind::Fade => draw_cover(&mut pm, 1.0 - out_cubic(t)),
        Kind::SlideFade => {
            // (it comes over in 45 ms, so the slide's first frames don't cut to the wallpaper)
            let a = if elapsed_ms < 45.0 { 0.92 * elapsed_ms / 45.0 } else { 0.92 * (1.0 - out_quad(t)) };
            draw_cover(&mut pm, a);
        }
        Kind::Wipe => {
            // the cover taken away from one side to the other, its edge soft: each row copied
            // where it's still covered, faded across the edge, left clear where it's gone
            if let Some(c) = cover.filter(|c| c.width() == w && c.height() == h) {
            let p = out_cubic(t);
            let soft = 0.09;
            let edge = p * (1.0 + soft) - soft;
            // (per column: 0 wiped … 255 covered)
            let ks: Vec<u16> = (0..w).map(|x| { let u = x as f32 / w as f32; let u = if dir < 0.0 { 1.0 - u } else { u }; (((u - edge) / soft).clamp(0.0, 1.0) * 256.0) as u16 }).collect();
            let row = w as usize * 4;
            let src = c.data();
            let data = pm.data_mut();
            for y in 0..h as usize {
                let (d, s) = (&mut data[y * row..(y + 1) * row], &src[y * row..(y + 1) * row]);
                for (x, k) in ks.iter().enumerate() {
                    if *k == 0 { continue; }
                    let i = x * 4;
                    if *k >= 256 { d[i..i + 4].copy_from_slice(&s[i..i + 4]); }
                    else { for j in 0..4 { d[i + j] = ((s[i + j] as u16 * k) >> 8) as u8; } }
                }
            }
            }
        }
        _ => {
            // the light going the way the workspaces go: a line, its glow and scanlines behind it
            let (wf, hf) = (w as f32, h as f32);
            let span = hf + 260.0 * k;
            let t = out_quad(t);
            let y = if dir < 0.0 { hf + 130.0 * k - t * span } else { -130.0 * k + t * span };
            let fade = (1.0 - (2.0 * t - 1.0).powi(4)).clamp(0.0, 1.0);
            let al = |c: Color, a: f32| { let mut x = c; x.set_alpha((x.alpha() * a * fade).clamp(0.0, 1.0)); x };
            let (cyan, red) = (colors.accent, colors.m("error", (255, 90, 90), 1.0));
            // (behind it: where it has been)
            let behind = -dir.signum();
            for i in 0..30 {
                let yy = y + behind * (i as f32 * 4.0 + 6.0) * k;
                Painter::pill(&mut pm, 0.0, yy, wf, k.max(1.0), 0.0, al(cyan, 0.10 * (1.0 - i as f32 / 30.0)));
            }
            for i in 0..12 {
                let off = behind * i as f32 * 5.0 * k;
                Painter::pill(&mut pm, 0.0, y + off - 3.0 * k, wf, 6.0 * k, 0.0, al(cyan, 0.05 * (1.0 - i as f32 / 12.0)));
            }
            Painter::pill(&mut pm, 0.0, y + 3.0 * k * dir.signum(), wf, (2.0 * k).max(1.0), 0.0, al(red, 0.75));
            Painter::pill(&mut pm, 0.0, y - k, wf, (3.0 * k).max(1.0), 0.0, al(cyan, 0.95));
            // a few streaks of data around it
            for i in 0..9 {
                let r = rnd(seed, i as f32 * 12.9898);
                let r2 = rnd(seed, i as f32 * 78.233);
                let sx = r * wf;
                let sw = (40.0 + r2 * 260.0) * k;
                let sy = y + behind * (8.0 + r2 * 70.0) * k;
                Painter::pill(&mut pm, sx, sy, sw, (2.0 * k).max(1.0), 0.0, al(if i % 3 == 0 { red } else { cyan }, 0.45));
            }
        }
    }
    for &(x, y, hw, hh, r) in holes { crate::notify::clear_inside(&mut pm, x, y, hw, hh, r); }
}

/// a steady random number in 0..1 for a seed and an index
fn rnd(seed: f32, i: f32) -> f32 { ((seed * 1.618 + i).sin() * 43758.547).fract().abs() }

fn col(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn mix(a: Color, b: Color, k: f32) -> Color {
    Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(a)
}

fn fill_paint(c: Color) -> tiny_skia::Paint<'static> { let mut p = tiny_skia::Paint { anti_alias: true, ..Default::default() }; p.set_color(c); p }

fn stroke_w(w: f32) -> tiny_skia::Stroke { tiny_skia::Stroke { width: w.max(0.5), line_cap: tiny_skia::LineCap::Round, ..Default::default() } }

/// a gradient's paint (stops: place 0..1, colour) from one point to another
fn linear(a: (f32, f32), b: (f32, f32), stops: Vec<(f32, Color)>) -> Option<tiny_skia::Paint<'static>> {
    let st = stops.into_iter().map(|(p, c)| tiny_skia::GradientStop::new(p, c)).collect();
    let sh = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(a.0, a.1), tiny_skia::Point::from_xy(b.0, b.1), st, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity())?;
    Some(tiny_skia::Paint { shader: sh, anti_alias: true, ..Default::default() })
}

/// the effects that are light over the slide: one frame `t` (0..1) of `kind`, `dir` the way the
/// workspaces go (1: to the one below), sizes times `k`
fn light(pm: &mut PixmapMut, kind: Kind, t: f32, dir: f32, seed: f32, colors: &crate::palette::Colors, k: f32) {
    use tiny_skia::{FillRule, PathBuilder, Rect, Transform};
    let (wf, hf) = (pm.width() as f32, pm.height() as f32);
    let id = Transform::identity();
    // (how strong it is: in quickly, held, out softly)
    let env = (t / 0.18).min(1.0).min(((1.0 - t) / 0.45).max(0.0)).clamp(0.0, 1.0);
    let env = env * env * (3.0 - 2.0 * env);
    let white = Color::from_rgba8(255, 255, 255, 255);
    let accent = colors.accent;
    let text = colors.text;
    // (along the way the workspaces go: 0 at the edge it leaves, 1 at the one it goes to)
    let along = |u: f32| if dir < 0.0 { hf * (1.0 - u) } else { hf * u };
    let band = |pm: &mut PixmapMut, y: f32, half: f32, stops: Vec<(f32, Color)>| {
        if let (Some(p), Some(r)) = (linear((0.0, y - half), (0.0, y + half), stops), Rect::from_xywh(0.0, y - half, wf, 2.0 * half)) { pm.fill_rect(r, &p, id, None); }
    };
    match kind {
        Kind::Ripples => {
            // glass rings spreading from the middle, one after another: a bright rim with a darker
            // line just inside it (the bend of the glass), fading as they spread
            let (cx, cy) = (wf / 2.0, hf / 2.0 + dir * hf * 0.06);
            let far = (wf * wf + hf * hf).sqrt() * 0.62;
            let glass = mix(white, accent, 0.25);
            for i in 0..4 {
                let u = ((t - i as f32 * 0.11) / 0.72).clamp(0.0, 1.0);
                if u <= 0.0 || u >= 1.0 { continue; }
                let e = 1.0 - (1.0 - u).powi(3);
                let r = (e * far).max(2.0);
                let a = (1.0 - u).powf(1.4) * (u / 0.08).min(1.0) * (1.0 - i as f32 * 0.18);
                let Some(path) = PathBuilder::from_circle(cx, cy, r) else { continue };
                let wide = (70.0 * (1.0 - 0.6 * u)) * k;
                pm.stroke_path(&path, &fill_paint(col(glass, 0.10 * a)), &stroke_w(wide), id, None);
                pm.stroke_path(&path, &fill_paint(col(glass, 0.08 * a)), &stroke_w(wide * 0.45), id, None);
                pm.stroke_path(&path, &fill_paint(col(white, 0.55 * a)), &stroke_w(2.2 * k), id, None);
                if let Some(inner) = PathBuilder::from_circle(cx, cy, (r - 7.0 * k).max(1.0)) {
                    pm.stroke_path(&inner, &fill_paint(col(Color::from_rgba8(0, 0, 0, 255), 0.22 * a)), &stroke_w(3.0 * k), id, None);
                }
            }
        }
        Kind::Flow => {
            // Fluid: big soft blobs of the accent and its partner colour drifting the way the
            // workspaces go, swelling and merging as they pass
            let pink = colors.m("pink", (214, 155, 219), 1.0);
            let teal = colors.m("teal", (143, 211, 197), 1.0);
            let far = wf.max(hf);
            for i in 0..5 {
                let (r1, r2, r3) = (rnd(seed, i as f32 * 3.1), rnd(seed, i as f32 * 3.1 + 0.5), rnd(seed, i as f32 * 3.1 + 0.9));
                let c = match i % 3 { 0 => accent, 1 => pink, _ => teal };
                let u = (t * (0.9 + 0.5 * r2) - 0.25 * r3).clamp(-0.4, 1.4);
                let x = r1 * wf + (t * 6.0 + i as f32).sin() * 40.0 * k;
                let y = along(u * 1.3 - 0.15);
                let rr = far * (0.13 + 0.12 * r2) * (0.8 + 0.4 * env);
                let a = env * (0.11 + 0.07 * r3);
                let Some(sh) = tiny_skia::RadialGradient::new(tiny_skia::Point::from_xy(x, y), 0.0, tiny_skia::Point::from_xy(x, y), rr,
                    vec![tiny_skia::GradientStop::new(0.0, col(c, a)), tiny_skia::GradientStop::new(0.55, col(c, a * 0.55)), tiny_skia::GradientStop::new(1.0, col(c, 0.0))],
                    tiny_skia::SpreadMode::Pad, id) else { continue };
                let mut pt = tiny_skia::Paint::default(); pt.shader = sh; pt.anti_alias = true;
                if let Some(path) = PathBuilder::from_circle(x, y, rr) { pm.fill_path(&path, &pt, FillRule::Winding, id, None); }
            }
            // a wave of light along the front
            let y = along(out_quad(t));
            let mut pb = PathBuilder::new();
            let steps = 48;
            for j in 0..=steps {
                let x = wf * j as f32 / steps as f32;
                let yy = y + ((x / wf) * 9.0 + t * 7.0).sin() * 26.0 * k;
                if j == 0 { pb.move_to(x, yy) } else { pb.line_to(x, yy) }
            }
            if let Some(pth) = pb.finish() {
                pm.stroke_path(&pth, &fill_paint(col(mix(white, accent, 0.4), 0.10 * env)), &stroke_w(40.0 * k), id, None);
                pm.stroke_path(&pth, &fill_paint(col(white, 0.40 * env)), &stroke_w(2.4 * k), id, None);
            }
        }
        Kind::Snow => {
            // Christmas: snow falling the way the workspaces go, big flakes near, small ones far,
            // swaying as they fall; a few six-armed flakes glinting among them
            let fall = if dir < 0.0 { -1.0 } else { 1.0 };
            let snow = mix(white, accent, 0.06);
            let mut stars = PathBuilder::new();
            for i in 0..260 {
                let (r1, r2, r3, r4) = (rnd(seed, i as f32), rnd(seed, i as f32 + 0.31), rnd(seed, i as f32 + 0.67), rnd(seed, i as f32 + 0.13));
                let near = r3 * r3;
                let speed = 0.55 + 1.1 * near;
                let y0 = r2 * hf;
                let y = (y0 + fall * t * speed * hf * 0.9).rem_euclid(hf * 1.1) - hf * 0.05;
                let x = r1 * wf + (t * 5.0 * (0.6 + r4) + i as f32).sin() * (10.0 + 30.0 * near) * k;
                let s = (1.6 + 5.5 * near) * k;
                let a = env * (0.35 + 0.6 * near);
                if i % 23 == 0 {
                    let arm = s * 2.4;
                    for j in 0..3 {
                        let ang = j as f32 * std::f32::consts::PI / 3.0 + t * 1.5;
                        let (dx, dy) = (ang.cos() * arm, ang.sin() * arm);
                        stars.move_to(x - dx, y - dy); stars.line_to(x + dx, y + dy);
                    }
                    Painter::pill(pm, x - s * 0.5, y - s * 0.5, s, s, s / 2.0, col(white, a));
                } else {
                    Painter::pill(pm, x - s / 2.0, y - s / 2.0, s, s, s / 2.0, col(snow, a));
                }
            }
            if let Some(pth) = stars.finish() { pm.stroke_path(&pth, &fill_paint(col(white, 0.85 * env)), &stroke_w(1.3 * k), id, None); }
            // a soft drift of light at the edge it falls to
            let edge = if fall > 0.0 { hf } else { 0.0 };
            let half = hf * 0.16;
            band(pm, edge - fall * half / 2.0, half / 2.0, if fall > 0.0 { vec![(0.0, col(white, 0.0)), (1.0, col(white, 0.12 * env))] } else { vec![(0.0, col(white, 0.12 * env)), (1.0, col(white, 0.0))] });
        }
        Kind::Frost => {
            // the edges ice over from every side and clear again: a frosted rim, deepest at the corners
            let depth = (0.12 + 0.16 * env) * wf.min(hf);
            let ice = mix(white, accent, 0.18);
            let a = 0.42 * env;
            for (x0, y0, x1, y1, r) in [(0.0, 0.0, 0.0, depth, (0.0, 0.0, wf, depth)), (0.0, hf, 0.0, hf - depth, (0.0, hf - depth, wf, depth)),
                (0.0, 0.0, depth, 0.0, (0.0, 0.0, depth, hf)), (wf, 0.0, wf - depth, 0.0, (wf - depth, 0.0, depth, hf))] {
                if let (Some(p), Some(rr)) = (linear((x0, y0), (x1, y1), vec![(0.0, col(ice, a)), (0.45, col(ice, a * 0.35)), (1.0, col(ice, 0.0))]), Rect::from_xywh(r.0, r.1, r.2, r.3)) { pm.fill_rect(rr, &p, id, None); }
            }
            // crystals scattered along the rim
            for i in 0..90 {
                let (r1, r2, r3) = (rnd(seed, i as f32), rnd(seed, i as f32 + 0.5), rnd(seed, i as f32 + 0.25));
                let inset = r2 * depth * 0.8;
                let (x, y) = match i % 4 { 0 => (r1 * wf, inset), 1 => (r1 * wf, hf - inset), 2 => (inset, r1 * hf), _ => (wf - inset, r1 * hf) };
                let s = (1.5 + r3 * 3.5) * k;
                Painter::pill(pm, x - s / 2.0, y - s / 2.0, s, s, s / 2.0, col(white, a * (0.4 + 0.6 * r3) * (1.0 - r2 * 0.7)));
            }
        }
        Kind::Pencil => {
            // a band of hatching sweeping the way it goes: short strokes at an angle, some crossed
            let y = along(t);
            let ink = mix(text, accent, 0.3);
            let half = 130.0 * k;
            let mut pb = PathBuilder::new();
            let mut cross = PathBuilder::new();
            let n = (wf / (9.0 * k)) as usize;
            for i in 0..n {
                let (r1, r2) = (rnd(seed, i as f32), rnd(seed, i as f32 + 0.37));
                let x = i as f32 * 9.0 * k + r1 * 4.0 * k;
                let len = (40.0 + r2 * 90.0) * k;
                let yy = y + (r1 - 0.5) * half * 1.4;
                pb.move_to(x - len * 0.35, yy + len / 2.0);
                pb.line_to(x + len * 0.35, yy - len / 2.0);
                if i % 3 == 0 { cross.move_to(x - len * 0.35, yy - len / 2.0); cross.line_to(x + len * 0.35, yy + len / 2.0); }
            }
            if let Some(p) = pb.finish() { pm.stroke_path(&p, &fill_paint(col(ink, 0.42 * env)), &stroke_w(1.6 * k), id, None); }
            if let Some(p) = cross.finish() { pm.stroke_path(&p, &fill_paint(col(ink, 0.25 * env)), &stroke_w(1.2 * k), id, None); }
        }
        Kind::Phosphor => {
            // a CRT's beam: a bright line with its glow, the screen's lines faint everywhere
            let y = along(out_quad(t));
            let green = mix(accent, Color::from_rgba8(120, 255, 170, 255), 0.35);
            let step = (3.0 * k).max(2.0);
            let mut yy = 0.0;
            let mut pb = PathBuilder::new();
            while yy < hf { if let Some(r) = Rect::from_xywh(0.0, yy, wf, (k * 0.9).max(0.7)) { pb.push_rect(r); } yy += step; }
            if let Some(p) = pb.finish() { pm.fill_path(&p, &fill_paint(col(green, 0.07 * env)), FillRule::Winding, id, None); }
            band(pm, y, 90.0 * k, vec![(0.0, col(green, 0.0)), (0.5, col(green, 0.30 * env)), (1.0, col(green, 0.0))]);
            band(pm, y, 14.0 * k, vec![(0.0, col(green, 0.0)), (0.5, col(green, 0.6 * env)), (1.0, col(green, 0.0))]);
            Painter::pill(pm, 0.0, y - k, wf, (2.0 * k).max(1.0), 0.0, col(mix(green, white, 0.6), 0.95 * env));
        }
        Kind::Fold => {
            // a crease passing over like a page turned: shade on one side of it, light on the other
            let y = along(1.0 - (1.0 - t).powi(2));
            let dark = Color::from_rgba8(0, 0, 0, 255);
            let lead = dir.signum();
            let (a, b) = (col(dark, 0.42 * env), col(white, 0.16 * env));
            let (first, second) = if lead > 0.0 { (b, a) } else { (a, b) };
            band(pm, y, 150.0 * k, vec![(0.0, col(dark, 0.0)), (0.42, first), (0.5, col(white, 0.30 * env)), (0.58, second), (1.0, col(dark, 0.0))]);
        }
        Kind::Dust => {
            // specks drifting the way it goes, some quicker than others
            let ink = mix(text, accent, 0.4);
            for i in 0..280 {
                let (r1, r2, r3, r4) = (rnd(seed, i as f32), rnd(seed, i as f32 + 0.31), rnd(seed, i as f32 + 0.67), rnd(seed, i as f32 + 0.11));
                let speed = 0.35 + r3 * 0.9;
                let y0 = r2 * hf;
                let y = y0 - dir * t * speed * hf * 0.5;
                let x = r1 * wf + (t * 6.0 + r4 * 6.28).sin() * 14.0 * k;
                let s = (2.0 + r4 * 4.0) * k;
                Painter::pill(pm, x - s / 2.0, y - s / 2.0, s, s, s / 2.0, col(ink, env * (0.35 + 0.5 * r3)));
            }
        }
        Kind::Shutter => {
            // slats across the screen that close half way and open again, each a moment after the last
            let n = 10;
            let sh = hf / n as f32;
            let dark = Color::from_rgba8(0, 0, 0, 255);
            for i in 0..n {
                let order = if dir < 0.0 { (n - 1 - i) as f32 } else { i as f32 } / n as f32;
                let u = ((t - order * 0.3) / 0.7).clamp(0.0, 1.0);
                let c = (u * std::f32::consts::PI).sin();
                if c <= 0.003 { continue; }
                let y0 = i as f32 * sh;
                let hh = sh * 0.62 * c;
                if let (Some(p), Some(r)) = (linear((0.0, y0), (0.0, y0 + hh), vec![(0.0, col(dark, 0.30 * c)), (1.0, col(dark, 0.14 * c))]), Rect::from_xywh(0.0, y0, wf, hh)) { pm.fill_rect(r, &p, id, None); }
                Painter::pill(pm, 0.0, y0 + hh - k, wf, (1.5 * k).max(1.0), 0.0, col(white, 0.14 * c));
            }
        }
        Kind::Sheen => {
            // a soft light across the screen, corner to corner
            let diag = wf + hf;
            let u = -0.25 + 1.5 * out_quad(t);
            let c = if dir < 0.0 { diag * (1.0 - u) } else { diag * u };
            let half = diag * 0.16;
            let glow = mix(white, accent, 0.2);
            // (along x + y = c: a gradient across that line)
            let (ax, ay) = ((c - half) / 2.0, (c - half) / 2.0);
            let (bx, by) = ((c + half) / 2.0, (c + half) / 2.0);
            if let (Some(p), Some(r)) = (linear((ax, ay), (bx, by), vec![(0.0, col(glow, 0.0)), (0.45, col(glow, 0.20 * env)), (0.5, col(white, 0.34 * env)), (0.55, col(glow, 0.20 * env)), (1.0, col(glow, 0.0))]), Rect::from_xywh(0.0, 0.0, wf, hf)) {
                pm.fill_rect(r, &p, id, None);
            }
        }
        _ => {}
    }
}

/// the wallpaper `c` (the buffer's size) over what's switched to, as much as is still covered at `t`:
/// Ripples a circle opening from the middle, Shutter slats opening from their middles, the others
/// fading away
fn reveal(pm: &mut PixmapMut, c: &Pixmap, kind: Kind, t: f32, seed: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let p = out_cubic(t);
    let (src, data) = (c.data(), pm.data_mut());
    // covered (0 … 256) at a pixel
    let lay = |d: &mut [u8], s: &[u8], k: u16| { if k >= 256 { d.copy_from_slice(s); } else if k > 0 { for j in 0..4 { d[j] = ((s[j] as u16 * k) >> 8) as u8; } } };
    match kind {
        Kind::Ripples => {
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let far = (cx * cx + cy * cy).sqrt();
            let soft = 0.14 * far;
            let r = p * (far + soft);
            for y in 0..h {
                let dy = y as f32 + 0.5 - cy;
                for x in 0..w {
                    let dx = x as f32 + 0.5 - cx;
                    let d = (dx * dx + dy * dy).sqrt();
                    let k = (((d - r + soft) / soft).clamp(0.0, 1.0) * 256.0) as u16;
                    let i = (y * w + x) * 4;
                    lay(&mut data[i..i + 4], &src[i..i + 4], k);
                }
            }
        }
        Kind::Flow => {
            // a soft blob opening from the middle, its edge swaying like a drop of ink
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let far = (cx * cx + cy * cy).sqrt() * 1.18;
            let soft = 0.16 * far;
            let r = p * (far + soft);
            let ph = seed * 0.7 + t * 5.0;
            for y in 0..h {
                let dy = y as f32 + 0.5 - cy;
                for x in 0..w {
                    let dx = x as f32 + 0.5 - cx;
                    let a = dy.atan2(dx);
                    let wob = 1.0 + 0.11 * (3.0 * a + ph).sin() + 0.06 * (5.0 * a - ph * 1.3).sin();
                    let d = (dx * dx + dy * dy).sqrt() / wob;
                    let k = (((d - r + soft) / soft).clamp(0.0, 1.0) * 256.0) as u16;
                    let i = (y * w + x) * 4;
                    lay(&mut data[i..i + 4], &src[i..i + 4], k);
                }
            }
        }
        Kind::Shutter => {
            let n = 9usize;
            let band = h as f32 / n as f32;
            for y in 0..h {
                let b = (y as f32 / band).floor();
                // (each slat a little after the one before)
                let lag = rnd(seed, b) * 0.08 + b / n as f32 * 0.12;
                let q = out_cubic(((t - lag) / (1.0 - 0.2)).clamp(0.0, 1.0));
                let from_mid = ((y as f32 - (b + 0.5) * band).abs() / (band / 2.0)).min(1.0);
                let k = (((from_mid - q) / 0.12 + 1.0).clamp(0.0, 1.0) * 256.0) as u16;
                let k = if q >= 0.999 { 0 } else { k };
                let row = y * w * 4;
                for x in 0..w { let i = row + x * 4; lay(&mut data[i..i + 4], &src[i..i + 4], k); }
            }
        }
        _ => {
            let k = ((1.0 - p) * 256.0) as u16;
            for (d, s) in data.chunks_exact_mut(4).zip(src.chunks_exact(4)) { lay(d, s, k); }
        }
    }
}

/// how much smaller than the screen an effect is drawn (1: as big) for its pixels (logical × scale);
/// `covered`: the wallpaper's drawn with it (kept sharper)
pub fn shrink(kind: Kind, w: u32, h: u32, covered: bool) -> f32 {
    // (soft light all over the screen: fewer still; lines and specks a little sharper)
    let budget = match kind { _ if covered => 1.8e6, Kind::Flow => 0.25e6, Kind::Frost | Kind::Sheen | Kind::Fold | Kind::Shutter => 0.4e6, k if k.light() => 0.9e6, _ => 1.8e6 };
    ((budget / (w.max(1) as f32 * h.max(1) as f32)).sqrt()).min(1.0)
}

#[cfg(test)]
mod light_test {
    use super::*;
    /// every effect draws something half way, and nothing in the bar's hole
    #[test]
    fn each_effect_shows_and_keeps_the_bar_clear() {
        let colors = crate::palette::load();
        for (key, _) in EFFECTS {
            let kind = kind_of(key, false).unwrap();
            let (w, h) = (320u32, 180u32);
            let mut buf = vec![0u8; (w * h * 4) as usize];
            paint(&mut buf, w, h, kind, 0.4, 200.0, 1.0, 3.0, None, &colors, &[(0.0, 0.0, 40.0, 20.0, 0.0)], 0.25);
            assert!(buf.chunks_exact(4).any(|p| p[3] > 0), "{key} drew nothing");
            for y in 2..18 { for x in 2..38 { assert_eq!(buf[((y * w + x) * 4 + 3) as usize], 0, "{key} over the bar"); } }
        }
        assert!(shrink(Kind::Ripples, 2560, 1440, false) < 0.6 && shrink(Kind::Fade, 1280, 720, true) == 1.0);
    }

    /// on niri a ring opens in the wallpaper: covered at the edge, clear in the middle half way
    #[test]
    fn ripples_open_from_the_middle() {
        let colors = crate::palette::load();
        let (w, h) = (200u32, 100u32);
        let mut c = Pixmap::new(w, h).unwrap();
        c.fill(Color::from_rgba8(10, 200, 30, 255));
        let mut buf = vec![0u8; (w * h * 4) as usize];
        paint(&mut buf, w, h, Kind::Ripples, 0.35, 200.0, 1.0, 3.0, Some(&c), &colors, &[], 0.25);
        let at = |x: u32, y: u32| buf[((y * w + x) * 4 + 1) as usize];
        assert!(at(2, 2) > 150 && at(100, 50) < 60, "{} {}", at(2, 2), at(100, 50));
    }
}

/// each screen's active workspace (id, its place), to tell a switch from the first one seen
#[derive(Default)]
pub struct Seen { m: HashMap<String, (u64, u64)> }

impl Seen {
    /// the screens whose workspace changed, and which way (-1: to one above)
    pub fn changed(&mut self, ws: &[crate::niri::Workspace]) -> Vec<(String, f32)> {
        let mut out = Vec::new();
        for w in ws.iter().filter(|w| w.active) {
            let Some(o) = &w.output else { continue };
            match self.m.insert(o.clone(), (w.id, w.idx)) {
                Some((id, idx)) if id != w.id => out.push((o.clone(), if w.idx < idx { -1.0 } else { 1.0 })),
                _ => {}
            }
        }
        out
    }
}
