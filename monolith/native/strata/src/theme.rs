//! The window's colours, taken from the desktop: Monolith's palette when Monolith is there (the
//! wallpaper's colours or a colour theme, dark or light, its roundness and font), else what the
//! desktop's apps use (KDE's colour scheme, the GTK/libadwaita colours, pywal, the dark/light
//! preference and accent colour). Re-read whenever any of those change, so the window recolours
//! together with everything else.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, vec2};

use crate::util;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// behind the files
    pub bg: Color32,
    /// the side bar and the bars
    pub panel: Color32,
    /// what is raised or pointed at: fields, menus, hovered rows
    pub raised: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub outline: Color32,
    pub error: Color32,
    /// rows' and buttons' corners (0: square, as the Terminal and Concrete styles)
    pub radius: f32,
    /// the style's frame round cards, menus and dialogs (Terminal's thin accent line, Concrete's
    /// heavy ink): its width (0: none, a faint edge instead) and colour
    pub frame: f32,
    pub frame_colour: Color32,
    /// the style's hard shadow (Concrete, Doodle): how far it falls, solid ink (0: a soft one)
    pub hard_shadow: f32,
    /// a font family to use ("": the desktop's own sans)
    pub font: String,
    /// where these came from, as the menu says it
    pub from: &'static str,
    /// Monolith's colours: the shell's settings and style, to paint the window's background as the
    /// shell paints its menus (skin.rs). None for the other colour sources
    pub skin: Option<crate::skin::Source>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colours {
    Auto,
    Monolith,
    System,
    Dark,
    Light,
}

impl Colours {
    pub const ALL: [Colours; 5] = [Colours::Auto, Colours::Monolith, Colours::System, Colours::Dark, Colours::Light];
    pub fn name(self) -> &'static str {
        match self {
            Colours::Auto => "Follow the desktop",
            Colours::Monolith => "Monolith's colours",
            Colours::System => "The apps' colours",
            Colours::Dark => "Plain dark",
            Colours::Light => "Plain light",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Colours::Auto => "auto",
            Colours::Monolith => "monolith",
            Colours::System => "system",
            Colours::Dark => "dark",
            Colours::Light => "light",
        }
    }
    pub fn from_key(k: &str) -> Colours {
        Colours::ALL.into_iter().find(|c| c.key() == k).unwrap_or(Colours::Auto)
    }
}

pub fn hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    match s.len() {
        6 | 8 => Some(Color32::from_rgb(v(0)?, v(2)?, v(4)?)),
        3 => {
            let d = |i: usize| u8::from_str_radix(s.get(i..i + 1)?, 16).ok().map(|x| x * 17);
            Some(Color32::from_rgb(d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round().clamp(0.0, 255.0) as u8)
}

pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let x = v as f32 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// black or white, whichever reads on `c`
fn ink_on(c: Color32) -> Color32 {
    if luminance(c) > 0.36 { Color32::from_rgb(16, 16, 18) } else { Color32::WHITE }
}

/// a whole theme from the few colours a desktop says: the rest is worked out from them
fn derive(bg: Color32, text: Color32, accent: Color32, from: &'static str) -> Theme {
    let dark = luminance(bg) < 0.4;
    Theme {
        dark,
        bg,
        panel: mix(bg, text, if dark { 0.035 } else { 0.045 }),
        raised: mix(bg, text, if dark { 0.09 } else { 0.08 }),
        text,
        dim: mix(text, bg, 0.38),
        accent,
        on_accent: ink_on(accent),
        outline: mix(bg, text, 0.15),
        error: if dark { Color32::from_rgb(255, 138, 128) } else { Color32::from_rgb(186, 26, 26) },
        radius: 14.0,
        frame: 0.0,
        frame_colour: mix(bg, text, 0.15),
        hard_shadow: 0.0,
        font: String::new(),
        from,
        skin: None,
    }
}

/// a Monolith style (the shell's core/styles.js: a JSON list in a JS file), by its id. The
/// shell's folder: yours, else the system's (a package, NixOS)
pub fn shell_style(id: &str) -> serde_json::Value {
    let mut dirs: Vec<PathBuf> = std::env::var("MONOLITH_DATA").ok().filter(|d| !d.is_empty()).map(PathBuf::from).into_iter().collect();
    dirs.extend(util::data_dirs().into_iter().map(|d| d.join("monolith/shell")));
    dirs.push(PathBuf::from("/run/current-system/sw/share/monolith/shell"));
    for d in dirs {
        let Ok(t) = std::fs::read_to_string(d.join("core/styles.js")) else { continue };
        let Some(start) = t.find("var list") else { continue };
        let (Some(i), Some(j)) = (t[start..].find('[').map(|i| i + start), t.rfind(']')) else { continue };
        let list: Vec<serde_json::Value> = serde_json::from_str(&t[i..=j]).unwrap_or_default();
        if let Some(s) = list.into_iter().find(|s| s["id"].as_str() == Some(id)) {
            return s;
        }
        break;
    }
    // (no styles file to read: the square ones are known)
    match id {
        "terminal" | "concrete" => serde_json::json!({ "square": true }),
        "cyberpunk" => serde_json::json!({ "chamfer": true }),
        _ => serde_json::Value::Null,
    }
}

/// the shape the shell's style and Roundness give: Strata's corners follow them as the shell's do
/// (the style's own scale of your Roundness; square for Terminal and Concrete, and for Cyberpunk's
/// cut corners, which are angular too), its frame lines, hard shadow and font
pub fn shape(t: &mut Theme, style: &serde_json::Value, setting: f32, font: &str) {
    let square = style["square"].as_bool() == Some(true) || style["chamfer"].as_bool() == Some(true) || setting <= 0.0;
    let scale = style["radiusScale"].as_f64().unwrap_or(1.0) as f32;
    // (as the shell's own Theme.radius (draw::radius): your Roundness times the style's scale.
    // Rows round to it, never further than half their height: the shell has no pill rows)
    t.radius = if square { 0.0 } else { (setting * scale).max(0.0) };
    t.frame = style["outline"][0].as_f64().unwrap_or(0.0) as f32;
    t.frame_colour = match style["outlineRole"].as_str().unwrap_or("rule") {
        "accent" => t.accent,
        "accentSoft" => alpha(t.accent, 0.5),
        "ink" | "text" => t.text,
        _ => alpha(t.text, 0.22),
    };
    t.hard_shadow = style["hardShadow"].as_f64().unwrap_or(0.0) as f32;
    t.font = if !font.is_empty() { font.to_string() } else { style["font"].as_str().unwrap_or("").to_string() };
}

pub fn plain(dark: bool) -> Theme {
    if dark {
        derive(Color32::from_rgb(24, 24, 27), Color32::from_rgb(232, 232, 236), Color32::from_rgb(120, 170, 255), "Plain dark")
    } else {
        derive(Color32::from_rgb(250, 250, 251), Color32::from_rgb(28, 28, 32), Color32::from_rgb(40, 100, 220), "Plain light")
    }
}

fn json(path: PathBuf) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn monolith_files() -> (PathBuf, PathBuf, PathBuf) {
    let st = util::state_dir().join("monolith");
    (st.join("shell-palette.json"), st.join("next-palette.json"), util::config_dir().join("monolith/next.json"))
}

/// Monolith's palette: the shell's own colours (the wallpaper's or a colour theme's), in the mode
/// the shell is in, with its roundness and font
pub fn monolith() -> Option<Theme> {
    let (shell, wall, conf) = monolith_files();
    let data = json(shell).or_else(|| json(wall))?;
    let conf = json(conf).unwrap_or_default();
    let th = &conf["theme"];
    let mode = data["mode"].as_str().filter(|m| ["dark", "light"].contains(m)).or(th["mode"].as_str()).unwrap_or("dark").to_string();
    let role = |name: &str| -> Option<Color32> {
        let v = &data["colors"][name];
        hex(v[mode.as_str()]["color"].as_str().or(v["default"]["color"].as_str())?)
    };
    let bg = role("surface").or_else(|| role("background"))?;
    let text = role("on_surface").or_else(|| role("on_background"))?;
    let accent = role("primary")?;
    let mut t = derive(bg, text, accent, "Monolith");
    t.dark = mode != "light";
    t.panel = role("surface_container_low").unwrap_or(t.panel);
    t.raised = role("surface_container_high").unwrap_or(t.raised);
    t.dim = role("on_surface_variant").unwrap_or(t.dim);
    t.on_accent = role("on_primary").unwrap_or(t.on_accent);
    t.outline = role("outline_variant").unwrap_or(t.outline);
    t.error = role("error").unwrap_or(t.error);
    // (the shell's style and Roundness: its corners, frames, shadow and font)
    let style = shell_style(th["style"].as_str().unwrap_or("material"));
    shape(&mut t, &style, th["radius"].as_f64().unwrap_or(12.0) as f32, th["font"].as_str().unwrap_or(""));
    // (the shell's own fills, as its palette has them: the window is its panels' (frame) colour,
    // at Panel opacity; the cards its cards'; what's raised its high container)
    let sh = &data["shell"];
    let fill = |k: &str| sh[k].as_str().and_then(hex);
    if let Some(c) = fill("frame") { t.panel = c; }
    if let Some(c) = fill("card") { t.bg = c; }
    if let Some(c) = fill("containerHigh") { t.raised = c; }
    let see = sh["see"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32;
    let accent = t.accent;
    t.skin = Some(crate::skin::Source { conf: std::sync::Arc::new(conf.clone()), style: std::sync::Arc::new(style.clone()), fill: t.panel.gamma_multiply(see), accent });
    Some(t)
}

/// "r,g,b" as KDE writes colours
fn kde_rgb(s: &str) -> Option<Color32> {
    let mut it = s.split(',').map(|p| p.trim().parse::<u8>());
    Some(Color32::from_rgb(it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?))
}

fn ini_get<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == format!("[{section}]");
        } else if inside {
            if let Some((k, v)) = l.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

/// KDE's colour scheme (~/.config/kdeglobals)
fn kde() -> Option<Theme> {
    let t = std::fs::read_to_string(util::config_dir().join("kdeglobals")).ok()?;
    let c = |sec: &str, key: &str| ini_get(&t, sec, key).and_then(kde_rgb);
    let bg = c("Colors:View", "BackgroundNormal")?;
    let text = c("Colors:View", "ForegroundNormal").or_else(|| c("Colors:Window", "ForegroundNormal"))?;
    let accent = c("General", "AccentColor").or_else(|| c("Colors:Selection", "BackgroundNormal"))?;
    let mut th = derive(bg, text, accent, "KDE");
    if let Some(p) = c("Colors:Window", "BackgroundNormal") {
        th.panel = p;
    }
    if let Some(d) = c("Colors:View", "ForegroundInactive") {
        th.dim = d;
    }
    if let Some(f) = ini_get(&t, "General", "font").and_then(|f| f.split(',').next()) {
        th.font = f.trim().to_string();
    }
    Some(th)
}

/// the colours a GTK css file names (`@define-color window_bg_color #…;`), one name looked up
fn css_colour(text: &str, name: &str, depth: u8) -> Option<Color32> {
    let needle = format!("@define-color {name} ");
    // (the last one wins, as in CSS)
    let at = text.rfind(&needle)?;
    let rest = &text[at + needle.len()..];
    let v = rest[..rest.find(';')?].trim();
    if let Some(other) = v.strip_prefix('@') {
        return if depth < 4 { css_colour(text, other.trim(), depth + 1) } else { None };
    }
    if v.starts_with('#') {
        return hex(v);
    }
    let inner = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let mut it = inner.split(',').map(|p| p.trim().parse::<f32>());
    Some(Color32::from_rgb(it.next()?.ok()? as u8, it.next()?.ok()? as u8, it.next()?.ok()? as u8))
}

/// what GTK 4 / libadwaita apps are told (~/.config/gtk-4.0/gtk.css), else GTK 3's
fn gtk() -> Option<Theme> {
    let conf = util::config_dir();
    if let Ok(t) = std::fs::read_to_string(conf.join("gtk-4.0/gtk.css")) {
        let c = |n: &str| css_colour(&t, n, 0);
        if let (Some(bg), Some(text), Some(accent)) = (c("view_bg_color").or_else(|| c("window_bg_color")), c("window_fg_color").or_else(|| c("view_fg_color")), c("accent_bg_color").or_else(|| c("accent_color"))) {
            let mut th = derive(bg, text, accent, "GTK");
            th.panel = c("sidebar_bg_color").or_else(|| c("headerbar_bg_color")).or_else(|| c("window_bg_color")).unwrap_or(th.panel);
            th.raised = c("card_bg_color").filter(|x| *x != bg).unwrap_or(th.raised);
            th.on_accent = c("accent_fg_color").unwrap_or(th.on_accent);
            return Some(th);
        }
    }
    let t = std::fs::read_to_string(conf.join("gtk-3.0/gtk.css")).ok()?;
    let c = |n: &str| css_colour(&t, n, 0);
    let mut th = derive(c("theme_base_color").or_else(|| c("theme_bg_color"))?, c("theme_fg_color").or_else(|| c("theme_text_color"))?, c("theme_selected_bg_color")?, "GTK");
    th.panel = c("theme_bg_color").unwrap_or(th.panel);
    Some(th)
}

/// pywal's colours (~/.cache/wal/colors.json)
fn wal() -> Option<Theme> {
    let j = json(util::cache_dir().join("wal/colors.json"))?;
    let bg = hex(j["special"]["background"].as_str()?)?;
    let text = hex(j["special"]["foreground"].as_str()?)?;
    let accent = hex(j["colors"]["color4"].as_str().or(j["colors"]["color2"].as_str())?)?;
    Some(derive(bg, text, accent, "pywal"))
}

pub fn gsetting(key: &str) -> Option<String> {
    let o = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", key]).stderr(std::process::Stdio::null()).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string();
    (o.status.success() && !s.is_empty()).then_some(s)
}

/// the desktop's dark/light preference and accent colour (GNOME and whatever follows it)
fn preference() -> Option<Theme> {
    let scheme = gsetting("color-scheme")?;
    let mut t = plain(scheme == "prefer-dark");
    let accent = match gsetting("accent-color").as_deref() {
        Some("teal") => Some("#2190a4"),
        Some("green") => Some("#3a944a"),
        Some("yellow") => Some("#c88800"),
        Some("orange") => Some("#ed5b00"),
        Some("red") => Some("#e62d42"),
        Some("pink") => Some("#d56199"),
        Some("purple") => Some("#9141ac"),
        Some("slate") => Some("#6f8396"),
        Some("blue") => Some("#3584e4"),
        _ => None,
    };
    if let Some(a) = accent.and_then(hex) {
        t.accent = if t.dark { mix(a, Color32::WHITE, 0.25) } else { a };
        t.on_accent = ink_on(t.accent);
    }
    t.from = "The desktop's preference";
    Some(t)
}

fn in_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"))
}

pub fn system() -> Theme {
    let order: [fn() -> Option<Theme>; 4] = if in_kde() { [kde, gtk, wal, preference] } else { [gtk, kde, wal, preference] };
    order.iter().find_map(|f| f()).unwrap_or_else(|| plain(true))
}

pub fn load(pref: Colours) -> Theme {
    match pref {
        Colours::Dark => plain(true),
        Colours::Light => plain(false),
        Colours::System => system(),
        Colours::Monolith => monolith().unwrap_or_else(system),
        Colours::Auto => monolith().unwrap_or_else(system),
    }
}

/// the icon set in use: the GTK setting (what Monolith and most desktops set), KDE's own in a
/// KDE session, else GTK's settings file, qt6ct's, and at last the plain one
pub fn icon_theme() -> String {
    let conf = util::config_dir();
    let kde = || std::fs::read_to_string(conf.join("kdeglobals")).ok().and_then(|t| ini_get(&t, "Icons", "Theme").map(String::from));
    let gtk_file = || std::fs::read_to_string(conf.join("gtk-3.0/settings.ini")).ok().and_then(|t| ini_get(&t, "Settings", "gtk-icon-theme-name").map(String::from));
    let qt = || std::fs::read_to_string(conf.join("qt6ct/qt6ct.conf")).ok().and_then(|t| ini_get(&t, "Appearance", "icon_theme").map(String::from));
    let gs = || gsetting("icon-theme");
    let found = if in_kde() { kde().or_else(gs).or_else(gtk_file).or_else(qt) } else { gs().or_else(gtk_file).or_else(kde).or_else(qt) };
    found.filter(|s| !s.is_empty()).unwrap_or_else(|| "hicolor".into())
}

static SETTING_CHANGED: AtomicBool = AtomicBool::new(false);

/// Watches what the colours and the icon set come from: the files by their dates, the desktop's
/// settings by listening to them. `changed` is asked every frame and looks about once a second.
pub struct Watch {
    files: Vec<(PathBuf, Option<SystemTime>)>,
    last: Instant,
}

impl Watch {
    pub fn new() -> Watch {
        let (a, b, c) = monolith_files();
        let conf = util::config_dir();
        let files = vec![a, b, c, conf.join("gtk-4.0/gtk.css"), conf.join("gtk-3.0/gtk.css"), conf.join("gtk-3.0/settings.ini"), conf.join("kdeglobals"), conf.join("qt6ct/qt6ct.conf"), util::cache_dir().join("wal/colors.json")];
        let files = files.into_iter().map(|p| { let m = stamp(&p); (p, m) }).collect();
        listen();
        Watch { files, last: Instant::now() }
    }

    pub fn changed(&mut self) -> bool {
        let mut any = SETTING_CHANGED.swap(false, Ordering::Relaxed);
        if self.last.elapsed().as_millis() >= 900 {
            self.last = Instant::now();
            for (p, m) in &mut self.files {
                let now = stamp(p);
                if now != *m {
                    *m = now;
                    any = true;
                }
            }
        }
        any
    }
}

fn stamp(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).ok().and_then(|m| m.modified().ok())
}

/// the desktop's settings listened to (`gsettings monitor`): a line for every change. The
/// listener ends with this window
fn listen() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if cfg!(test) || !util::has("gsettings") {
            return;
        }
        std::thread::spawn(|| {
            use std::io::BufRead;
            #[cfg(target_os = "linux")]
            use std::os::unix::process::CommandExt;
            let mut cmd = std::process::Command::new("gsettings");
            cmd.args(["monitor", "org.gnome.desktop.interface"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
            #[cfg(target_os = "linux")]
            unsafe {
                cmd.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            let Ok(mut child) = cmd.spawn() else { return };
            if let Some(out) = child.stdout.take() {
                for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    if ["icon-theme", "color-scheme", "accent-color", "gtk-theme", "font-name"].iter().any(|k| line.starts_with(k)) {
                        SETTING_CHANGED.store(true, Ordering::Relaxed);
                    }
                }
            }
            let _ = child.wait();
        });
    });
}

// ---- the theme given to egui --------------------------------------------------------------

fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn apply(ctx: &egui::Context, t: &Theme) {
    let which = if t.dark { egui::Theme::Dark } else { egui::Theme::Light };
    let mut style = (*ctx.style_of(which)).clone();
    let mut v = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    // (buttons and fields are pills at most; menus and windows rounder, around what is in them)
    let r = t.radius.round().clamp(0.0, 13.0) as u8;
    let square = t.radius < 1.0;
    v.panel_fill = t.bg;
    v.window_fill = t.panel;
    v.extreme_bg_color = t.raised;
    v.text_edit_bg_color = Some(t.raised);
    v.faint_bg_color = t.panel;
    v.code_bg_color = t.raised;
    v.window_stroke = if t.frame > 0.0 { Stroke::new(t.frame, t.frame_colour) } else { Stroke::new(1.0, t.outline) };
    v.window_corner_radius = CornerRadius::same(if square { 0 } else { r.saturating_add(10).min(26) });
    v.menu_corner_radius = CornerRadius::same(if square { 0 } else { r.saturating_add(6).min(20) });
    v.hyperlink_color = t.accent;
    v.weak_text_color = Some(t.dim);
    v.override_text_color = Some(t.text);
    v.selection.bg_fill = alpha(t.accent, 0.38);
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.window_shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.dark { 90 } else { 40 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 70 } else { 30 }) };
    // (the style's hard shadow: solid ink, down and to the right, as the shell's menus have)
    if t.hard_shadow > 0.0 {
        let h = t.hard_shadow.round().clamp(1.0, 12.0) as i8;
        v.window_shadow = egui::Shadow { offset: [h, h], blur: 0, spread: 0, color: t.text };
        v.popup_shadow = egui::Shadow { offset: [h / 2 + 1, h / 2 + 1], blur: 0, spread: 0, color: t.text };
    }
    let w = &mut v.widgets;
    for (wv, fill, stroke) in [
        (&mut w.noninteractive, t.panel, t.outline),
        (&mut w.inactive, t.raised, Color32::TRANSPARENT),
        (&mut w.hovered, mix(t.raised, t.text, 0.08), Color32::TRANSPARENT),
        (&mut w.active, mix(t.raised, t.accent, 0.3), t.accent),
        (&mut w.open, mix(t.raised, t.text, 0.08), Color32::TRANSPARENT),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, stroke);
        wv.fg_stroke = Stroke::new(1.2, t.text);
        wv.corner_radius = CornerRadius::same(r);
        wv.expansion = 0.0;
    }
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    // (a style with frame lines frames its buttons and fields too)
    if t.frame > 0.0 {
        let line = Stroke::new(t.frame.min(2.0), t.frame_colour);
        w.inactive.bg_stroke = line;
        w.hovered.bg_stroke = line;
        w.open.bg_stroke = line;
    }
    style.visuals = v;
    style.spacing.item_spacing = vec2(6.0, 6.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style.spacing.interact_size = vec2(32.0, 26.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.combo_width = 180.0;
    // (menus open, checkboxes tick and panels slide a little slower than egui's snap)
    style.animation_time = 0.16;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(egui::TextStyle::Body, body(13.5));
    style.text_styles.insert(egui::TextStyle::Button, body(13.5));
    style.text_styles.insert(egui::TextStyle::Small, body(11.5));
    style.text_styles.insert(egui::TextStyle::Heading, body(16.0));
    style.text_styles.insert(egui::TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    style.interaction.tooltip_delay = 0.6;
    style.interaction.selectable_labels = false;
    ctx.set_theme(if t.dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    ctx.set_style_of(which, style);
}

/// what fontconfig picks for a pattern: (its family names, lower case; the file; the face in it)
fn fc_query(pattern: &str) -> Option<(String, String, u32)> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{family}|%{file}|%{index}", pattern]).stderr(std::process::Stdio::null()).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let mut it = s.splitn(3, '|');
    let (family, file, index) = (it.next()?, it.next()?, it.next()?);
    std::fs::metadata(file).is_ok_and(|m| m.is_file()).then(|| (family.to_lowercase(), file.to_string(), index.trim().parse().unwrap_or(0)))
}

/// The fonts: the theme's own family (Monolith's font, KDE's) when it is installed, else the
/// desktop's sans; behind it, fonts for other scripts so file names in any language show.
pub fn install_fonts(ctx: &egui::Context, family: &str) {
    let mut fonts = egui::FontDefinitions::default();
    let mut seen: Vec<String> = Vec::new();
    let mut add = |fonts: &mut egui::FontDefinitions, key: &str, found: Option<(String, u32)>, cap: u64| -> bool {
        let Some((file, index)) = found else { return false };
        if seen.contains(&file) || std::fs::metadata(&file).map(|m| m.len()).unwrap_or(u64::MAX) > cap {
            return false;
        }
        // (mapped, not read: only the parts of a font drawn with are ever loaded. The CJK fallback
        // alone is 20 MB, read whole at every start before; fonts are replaced by a new file on
        // updates, so the mapping stays good)
        let Ok(f) = std::fs::File::open(&file) else { return false };
        let blob: egui::epaint::text::Blob = match unsafe { memmap2::Mmap::map(&f) } {
            Ok(m) => std::sync::Arc::new(m),
            Err(_) => match std::fs::read(&file) {
                Ok(bytes) => std::sync::Arc::new(bytes),
                Err(_) => return false,
            },
        };
        seen.push(file);
        fonts.font_data.insert(key.to_string(), std::sync::Arc::new(egui::FontData::from_blob(blob, index)));
        true
    };
    let mut prop = Vec::new();
    // (every font asked of fontconfig at once: one fc-match after another was a dozen programs
    // run in a row, ~80 ms of Strata's start before its window showed anything)
    let langs = [("sym", "sans-serif:charset=2713"), ("ja", "sans-serif:lang=ja"), ("ko", "sans-serif:lang=ko"), ("zh", "sans-serif:lang=zh-cn"), ("ar", "sans-serif:lang=ar"), ("he", "sans-serif:lang=he"), ("th", "sans-serif:lang=th")];
    let mut pats: Vec<&str> = vec![family, "sans-serif", "monospace"];
    pats.extend(langs.iter().map(|(_, p)| *p));
    let found: Vec<Option<(String, String, u32)>> = std::thread::scope(|sc| {
        let jobs: Vec<_> = pats.iter().map(|p| sc.spawn(move || if p.is_empty() { None } else { fc_query(p) })).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let file = |i: usize| found[i].as_ref().map(|(_, f, n)| (f.clone(), *n));
    // (fc-match always answers with something: the theme's family only when that is what came back)
    if found[0].as_ref().is_some_and(|(fam, _, _)| fam.split(',').any(|f| f.trim() == family.to_lowercase())) && add(&mut fonts, "theme", file(0), 16 << 20) {
        prop.push("theme".to_string());
    }
    if add(&mut fonts, "sans", file(1), 16 << 20) {
        prop.push("sans".into());
    }
    for (k, (key, _)) in langs.iter().enumerate() {
        if add(&mut fonts, key, file(3 + k), 40 << 20) {
            prop.push(key.to_string());
        }
    }
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    prop.extend(defaults);
    let mut mono = Vec::new();
    if add(&mut fonts, "mono", file(2), 16 << 20) {
        mono.push("mono".to_string());
    }
    mono.extend(fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse() {
        assert_eq!(hex("#ff8000"), Some(Color32::from_rgb(255, 128, 0)));
        assert_eq!(hex("fff"), Some(Color32::WHITE));
        assert_eq!(hex("nope"), None);
        assert_eq!(kde_rgb("27, 30,32"), Some(Color32::from_rgb(27, 30, 32)));
    }

    #[test]
    fn gtk_css_names() {
        let css = "@define-color accent_bg_color #f0b3e8;\n@define-color window_bg_color rgba(23, 18, 22, 1.0);\n@define-color view_bg_color @window_bg_color;\n@define-color accent_bg_color #112233;\n";
        assert_eq!(css_colour(css, "accent_bg_color", 0), Some(Color32::from_rgb(0x11, 0x22, 0x33)));
        assert_eq!(css_colour(css, "view_bg_color", 0), Some(Color32::from_rgb(23, 18, 22)));
        assert_eq!(css_colour(css, "missing", 0), None);
    }

    #[test]
    fn kde_ini() {
        let t = "[Colors:View]\nBackgroundNormal=27,30,32\nForegroundNormal=252,252,252\n[Colors:Selection]\nBackgroundNormal=61,174,233\n[Icons]\nTheme=breeze-dark\n";
        assert_eq!(ini_get(t, "Colors:View", "BackgroundNormal"), Some("27,30,32"));
        assert_eq!(ini_get(t, "Icons", "Theme"), Some("breeze-dark"));
        assert_eq!(ini_get(t, "Icons", "Missing"), None);
    }

    #[test]
    fn the_shells_style_shapes_it() {
        let j = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
        let mut t = plain(true);
        shape(&mut t, &j(r#"{"font":"Google Sans Flex","pill":true,"radiusScale":1.8}"#), 7.0, "");
        assert!((t.radius - 12.6).abs() < 0.01 && t.frame == 0.0 && t.font == "Google Sans Flex", "Material: Roundness 7 × 1.8, as the shell");
        shape(&mut t, &j(r#"{"font":"JetBrains Mono","outline":[1,1],"outlineRole":"accent","square":true}"#), 7.0, "Inter");
        assert!(t.radius == 0.0 && t.frame == 1.0 && t.frame_colour == t.accent && t.font == "Inter", "Terminal: square, accent frames, your own font first");
        shape(&mut t, &j(r#"{"outline":[3,2],"outlineRole":"ink","hardShadow":6,"square":true}"#), 7.0, "");
        assert!(t.radius == 0.0 && t.frame == 3.0 && t.frame_colour == t.text && t.hard_shadow == 6.0, "Concrete: heavy ink and a hard shadow");
        shape(&mut t, &j(r#"{"chamfer":true,"radiusScale":1.5}"#), 7.0, "");
        assert_eq!(t.radius, 0.0, "Cyberpunk's cut corners: angular");
        shape(&mut t, &j(r#"{"radiusScale":0.35}"#), 7.0, "");
        assert!(t.radius > 2.0 && t.radius < 3.5, "Paper: barely rounded");
        shape(&mut t, &j(r#"{"pill":true,"radiusScale":1.8}"#), 0.0, "");
        assert_eq!(t.radius, 0.0, "Roundness at 0: square whatever the style");
    }

    #[test]
    fn a_light_background_gives_a_light_theme() {
        let t = derive(Color32::from_rgb(250, 250, 250), Color32::from_rgb(20, 20, 20), Color32::from_rgb(30, 90, 200), "x");
        assert!(!t.dark);
        assert_eq!(t.on_accent, Color32::WHITE);
        let d = derive(Color32::from_rgb(20, 20, 20), Color32::from_rgb(240, 240, 240), Color32::from_rgb(240, 180, 230), "x");
        assert!(d.dark);
        assert_ne!(d.on_accent, Color32::WHITE);
    }
}
