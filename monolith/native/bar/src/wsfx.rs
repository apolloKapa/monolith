//! Switching workspaces (Settings → Animations → Workspace switching), as the shell's
//! island/WorkspaceFade.qml and Look.applyWorkspaceSwitch. niri only slides workspaces up and down;
//! the rest is drawn here over the switch, on a surface that takes no input:
//! - Fade: niri switches at once, and the wallpaper covers the screen as it does, then fades away
//!   (the new workspace's windows fade in over it);
//! - Slide and fade: niri's slide, with the wallpaper coming over it and fading away;
//! - Slide sideways: niri switches at once, and the wallpaper over the new workspace is taken away
//!   from one side to the other with a soft edge;
//! - Glitch, and the style's own effect: niri's slide with light over it going the same way (a
//!   neon line split into the accent and the danger colour, a glow and scanlines behind it).
//! The wallpaper is kept at the screen's size (drawn as it is, no scaling, so a frame is quick),
//! and only while a style that uses it is picked.

use std::collections::HashMap;

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Fade, SlideFade, Wipe, Sweep }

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
    match style {
        "glitch" | "fx" => Some(Kind::Sweep),
        "fade" if !hyprland => Some(Kind::Fade),
        "slidefadevert" if !hyprland => Some(Kind::SlideFade),
        "slide" if !hyprland => Some(Kind::Wipe),
        _ => None,
    }
}

/// how long it lasts at a speed (the shell's numbers)
pub fn ms_of(kind: Kind, speed: &str) -> u64 {
    let i = ["relaxed", "normal", "fast", "fastest"].iter().position(|s| *s == speed).unwrap_or(1);
    match kind { Kind::Sweep => [640, 470, 370, 290][i], Kind::Wipe | Kind::SlideFade => [560, 400, 300, 220][i], Kind::Fade => [420, 300, 220, 150][i] }
}

/// the setting handed to the compositor: niri's workspace-switch (off where it's drawn here over
/// an instant switch, else a spring at that speed and feel), or Hyprland's animations file
pub fn apply() {
    let (style, speed, feel) = setting();
    let Some(dir) = crate::makepal::shell_dir() else { return };
    if crate::hypr::here() {
        let c = serde_json::json!({ "style": style, "speed": speed, "feel": feel }).to_string();
        let _ = std::process::Command::new("python3").arg(dir.join("scripts/hypr_anims.py")).args(["apply", &c]).spawn();
        return;
    }
    let stiff = match speed.as_str() { "relaxed" => 450, "fast" => 1500, "fastest" => 2500, _ => 900 };
    let ratio = if feel == "bouncy" { 0.6 } else { 1.0 };
    let val = if ["off", "fade", "slide"].contains(&style.as_str()) { "{ off; }".to_string() } else { format!("{{ spring damping-ratio={ratio:.1} stiffness={stiff} epsilon=0.0001; }}") };
    let nd = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
    let _ = std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).args(["set", &nd, "animations", "workspace-switch", &val]).status();
}

/// a wallpaper at the screen's size (for Fade and the wipe), by screen: (its path, the picture)
#[derive(Default)]
pub struct Covers { m: HashMap<String, (std::path::PathBuf, Pixmap)> }

impl Covers {
    /// the screen's, made when it isn't there or the wallpaper changed (w × h: the screen's pixels)
    pub fn get(&mut self, screen: &str, w: u32, h: u32) -> Option<&Pixmap> {
        let path = crate::wall::path_for(screen)?;
        let fresh = self.m.get(screen).is_some_and(|c| c.0 == path && c.1.width() == w && c.1.height() == h);
        if !fresh {
            let src = crate::wall::decode(&path)?;
            let mut px = crate::wall::render_pixmap(&src, w.max(1), h.max(1))?;
            // (the buffers are B, G, R, A)
            for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
            self.m.insert(screen.to_string(), (path, px));
        }
        self.m.get(screen).map(|c| &c.1)
    }
    /// the one made already (drawing: no settings read per frame)
    pub fn peek(&self, screen: &str) -> Option<&Pixmap> { self.m.get(screen).map(|c| &c.1) }
    pub fn clear(&mut self) { self.m.clear(); }
}

fn out_cubic(t: f32) -> f32 { 1.0 - (1.0 - t).powi(3) }
fn out_quad(t: f32) -> f32 { 1.0 - (1.0 - t) * (1.0 - t) }

/// one frame `t` (0 … 1 through it, `elapsed_ms` in) of an effect, into a w × h buffer
#[allow(clippy::too_many_arguments)]
/// `holes`: the bars on this screen (x, y, w, h, corner; buffer pixels), left clear so they stay
/// on top, as the shell draws this under its bar
pub fn paint(canvas: &mut [u8], w: u32, h: u32, kind: Kind, t: f32, elapsed_ms: f32, dir: f32, seed: f32, cover: Option<&Pixmap>, colors: &crate::palette::Colors, holes: &[(f32, f32, f32, f32, f32)]) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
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
        Kind::Sweep => {
            // the light going the way the workspaces go: a line, its glow and scanlines behind it
            let (wf, hf) = (w as f32, h as f32);
            let span = hf + 260.0;
            let y = if dir < 0.0 { hf + 130.0 - t * span } else { -130.0 + t * span };
            let fade = (1.0 - (2.0 * t - 1.0).powi(4)).clamp(0.0, 1.0);
            let al = |c: Color, a: f32| { let mut x = c; x.set_alpha((x.alpha() * a * fade).clamp(0.0, 1.0)); x };
            let (cyan, red) = (colors.accent, colors.m("error", (255, 90, 90), 1.0));
            // (behind it: where it has been)
            let behind = -dir.signum();
            for k in 0..30 {
                let yy = y + behind * (k as f32 * 4.0 + 6.0);
                Painter::pill(&mut pm, 0.0, yy, wf, 1.0, 0.0, al(cyan, 0.10 * (1.0 - k as f32 / 30.0)));
            }
            for k in 0..12 {
                let off = behind * k as f32 * 5.0;
                Painter::pill(&mut pm, 0.0, y + off - 3.0, wf, 6.0, 0.0, al(cyan, 0.05 * (1.0 - k as f32 / 12.0)));
            }
            Painter::pill(&mut pm, 0.0, y + 3.0 * dir.signum(), wf, 2.0, 0.0, al(red, 0.75));
            Painter::pill(&mut pm, 0.0, y - 1.0, wf, 3.0, 0.0, al(cyan, 0.95));
            // a few streaks of data around it
            for k in 0..9 {
                let r = ((seed + k as f32 * 12.9898).sin() * 43758.547).fract().abs();
                let r2 = ((seed + k as f32 * 78.233).sin() * 12345.678).fract().abs();
                let sx = r * wf;
                let sw = 40.0 + r2 * 260.0;
                let sy = y + behind * (8.0 + r2 * 70.0);
                Painter::pill(&mut pm, sx, sy, sw, 2.0, 0.0, al(if k % 3 == 0 { red } else { cyan }, 0.45));
            }
        }
    }
    for &(x, y, hw, hh, r) in holes { crate::notify::clear_inside(&mut pm, x, y, hw, hh, r); }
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
