//! Monolith's look, where Monolith is: its palette (the wallpaper's colours or a colour theme, dark
//! or light), its style (Material, Terminal, Concrete, Cyberpunk, Aero…: the corners, frame lines,
//! hard shadow, the painted background), its Roundness and its font. Read from the shell's own
//! files and looked at again about once a second, so Vessel changes with the rest of the desktop.
//! Without Monolith none of this is found and Vessel looks as it always has.
//!
//! (Taken from Strata, Monolith's file manager: monolith/native/strata/src/theme.rs. Keep in step
//! with it.)

use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use egui::Color32;

use super::Theme;
use crate::store::Settings;
use crate::util;

/// the shell's Roundness: the number in its Settings, what its style makes of it, the style's name
#[derive(Clone, Debug, PartialEq)]
pub struct ShellRound {
    pub setting: f32,
    pub radius: f32,
    pub style: String,
}

/// Vessel's own Roundness: where its slider ends, and where it starts (as Vessel has always been)
pub const ROUND_MAX: f32 = 28.0;
pub const ROUND_OWN: f32 = 12.0;

/// what the window is drawn with: the colours and corners, the font's family ("": the desktop's
/// own sans), the shell's style to paint the background with (None: a plain fill), and the
/// shell's Roundness when Monolith is here (for Settings)
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub theme: Theme,
    pub font: String,
    pub skin: Option<crate::skin::Source>,
    pub round: Option<ShellRound>,
    /// whether Monolith's colours were found at all (Settings offers to follow them then)
    pub monolith: bool,
    /// Monolith's No animations is on: nothing moves here either, whatever theme is picked
    pub still: bool,
    /// Monolith's Desktop mode is on and gives Vessel no title bar: it has its own minimise and close
    pub bare: bool,
}

static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// nothing moves (Monolith's Settings → Animations → No animations)
pub fn still() -> bool { STILL.load(std::sync::atomic::Ordering::Relaxed) }

fn hex(s: &str) -> Option<Color32> {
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

pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let x = v as f32 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// black or white, whichever reads on `c`
pub fn ink_on(c: Color32) -> Color32 {
    if luminance(c) > 0.36 { Color32::from_rgb(16, 16, 18) } else { Color32::WHITE }
}

fn home_dir(var: &str, fallback: &str) -> PathBuf {
    PathBuf::from(util::xdg(var, fallback))
}

/// a Monolith style (the shell's core/styles.js: a JSON list in a JS file), by its id. The
/// shell's folder: yours, else the system's (a package, NixOS)
pub fn shell_style(id: &str) -> serde_json::Value {
    let mut dirs: Vec<PathBuf> = std::env::var("MONOLITH_DATA").ok().filter(|d| !d.is_empty()).map(PathBuf::from).into_iter().collect();
    dirs.push(PathBuf::from(util::data_home()).join("monolith/shell"));
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(sys.split(':').filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("monolith/shell")));
    // (where the shell itself looks: beside the programs (a prefix, a package), and in your home
    // whatever the data folder is set to)
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| Some(e.parent()?.parent()?.join("share/monolith/shell"))) {
        dirs.push(d);
    }
    dirs.push(PathBuf::from(util::home()).join(".local/share/monolith/shell"));
    dirs.push(PathBuf::from("/run/current-system/sw/share/monolith/shell"));
    for d in dirs {
        let Ok(t) = std::fs::read_to_string(d.join("core/styles.js")) else { continue };
        let Some(start) = t.find("var list") else { continue };
        let (Some(i), Some(j)) = (t[start..].find('[').map(|i| i + start), t.rfind(']')) else { continue };
        // (cut off in the middle)
        if j < i { continue; }
        let list: Vec<serde_json::Value> = serde_json::from_str(&t[i..=j]).unwrap_or_default();
        if let Some(s) = list.into_iter().find(|s| s["id"].as_str() == Some(id)) {
            return s;
        }
        break;
    }
    // (no styles file to read: the square ones are known, and what each makes of Roundness)
    match id {
        "terminal" | "concrete" => serde_json::json!({ "square": true }),
        "cyberpunk" => serde_json::json!({ "chamfer": true, "radiusScale": 1.5 }),
        "material" | "fluid" => serde_json::json!({ "radiusScale": 1.8 }),
        "christmas" => serde_json::json!({ "radiusScale": 1.5 }),
        "aero" | "aqua" => serde_json::json!({ "radiusScale": 1.4 }),
        "darkaero" => serde_json::json!({ "radiusScale": 0.9 }),
        "doodle" => serde_json::json!({ "radiusScale": 1.3 }),
        "manga" => serde_json::json!({ "radiusScale": 0.6 }),
        "industrial" => serde_json::json!({ "radiusScale": 0.8 }),
        "luxe" => serde_json::json!({ "radiusScale": 0.55 }),
        "paper" => serde_json::json!({ "radiusScale": 0.35 }),
        _ => serde_json::Value::Null,
    }
}

/// what a style makes of the shell's Roundness (its Theme.radius: 0 square)
fn style_radius(style: &serde_json::Value, setting: f32) -> f32 {
    let square = style["square"].as_bool() == Some(true) || style["chamfer"].as_bool() == Some(true) || setting <= 0.0;
    if square { 0.0 } else { (setting * style["radiusScale"].as_f64().unwrap_or(1.0) as f32).max(0.0) }
}

fn json(path: PathBuf) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// the shell's palette, the wallpaper's, and the shell's settings
fn monolith_files() -> (PathBuf, PathBuf, PathBuf) {
    let st = home_dir("XDG_STATE_HOME", ".local/state").join("monolith");
    // (the settings: always ~/.config's, whatever XDG_CONFIG_HOME says: the shell reads them there)
    (st.join("shell-palette.json"), st.join("next-palette.json"), PathBuf::from(util::home()).join(".config/monolith/next.json"))
}

/// the id of the style the shell is in
fn style_id(conf: &serde_json::Value) -> &str {
    conf["theme"]["style"].as_str().unwrap_or("material")
}

fn shell_round_from(conf: &serde_json::Value, style: &serde_json::Value) -> Option<ShellRound> {
    let th = conf.get("theme").filter(|t| t.is_object())?;
    let id = style_id(conf);
    let setting = th["radius"].as_f64().unwrap_or(12.0) as f32;
    let name = style["name"].as_str().map(String::from).unwrap_or_else(|| {
        let mut c = id.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    });
    Some(ShellRound { setting, radius: style_radius(style, setting), style: name })
}

/// Monolith's palette as a Vessel theme, with the shell's style: its frame lines, hard shadow,
/// font and painted background. The window is the shell's panels' colour, the cards its cards',
/// buttons and fields its raised container (as Strata has them)
fn monolith_from(data: &serde_json::Value, conf: &serde_json::Value, style: &serde_json::Value) -> Option<(Theme, String, crate::skin::Source)> {
    let th = &conf["theme"];
    let mode = data["mode"].as_str().filter(|m| ["dark", "light"].contains(m)).or(th["mode"].as_str()).unwrap_or("dark").to_string();
    let role = |name: &str| -> Option<Color32> {
        let v = &data["colors"][name];
        hex(v[mode.as_str()]["color"].as_str().or(v["default"]["color"].as_str())?)
    };
    let card = role("surface").or_else(|| role("background"))?;
    let text = role("on_surface").or_else(|| role("on_background"))?;
    let accent = role("primary")?;
    let light = mode == "light";
    let mut t = Theme {
        bg: role("surface_container_low").unwrap_or_else(|| mix(card, text, if light { 0.045 } else { 0.035 })),
        surface: card,
        surface2: role("surface_container_high").unwrap_or_else(|| mix(card, text, if light { 0.08 } else { 0.09 })),
        border: role("outline_variant").unwrap_or_else(|| mix(card, text, 0.15)),
        text,
        muted: role("on_surface_variant").unwrap_or_else(|| mix(text, card, 0.38)),
        accent,
        on_accent: role("on_primary").unwrap_or_else(|| ink_on(accent)),
        accent_hover: mix(accent, text, 0.14),
        light,
        danger: role("error").unwrap_or(if light { Color32::from_rgb(186, 26, 26) } else { Color32::from_rgb(255, 138, 128) }),
        danger_hover: Color32::BLACK,
        on_danger: Color32::BLACK,
        shell: true,
        round_shell: true,
        radius: 0.0,
        frame: 0.0,
        frame_colour: Color32::TRANSPARENT,
        hard_shadow: 0.0,
    };
    t.on_danger = role("on_error").unwrap_or_else(|| ink_on(t.danger));
    t.danger_hover = mix(t.danger, t.text, 0.14);
    // (the shell's own fills, as its palette has them: the window is its panels' (frame) colour,
    // at Panel opacity; the cards its cards'; what's raised its high container)
    let sh = &data["shell"];
    let fill = |k: &str| sh[k].as_str().and_then(hex);
    if let Some(c) = fill("frame") { t.bg = c; }
    if let Some(c) = fill("card") { t.surface = c; }
    if let Some(c) = fill("containerHigh") { t.surface2 = c; }
    // (the shell's style and Roundness: its corners, frames, shadow and font)
    t.radius = style_radius(style, th["radius"].as_f64().unwrap_or(12.0) as f32);
    t.frame = style["outline"][0].as_f64().unwrap_or(0.0) as f32;
    t.frame_colour = match style["outlineRole"].as_str().unwrap_or("rule") {
        "accent" => t.accent,
        "accentSoft" => super::alpha(t.accent, 0.5),
        "ink" | "text" => t.text,
        _ => super::alpha(t.text, 0.22),
    };
    t.hard_shadow = style["hardShadow"].as_f64().unwrap_or(0.0) as f32;
    let own_font = th["font"].as_str().unwrap_or("");
    let font = if !own_font.is_empty() { own_font.to_string() } else { style["font"].as_str().unwrap_or("").to_string() };
    let see = sh["see"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32;
    let skin = crate::skin::Source { conf: std::sync::Arc::new(conf.clone()), style: std::sync::Arc::new(style.clone()), fill: t.bg.gamma_multiply(see), accent };
    Some((t, font, skin))
}

/// Monolith's look as it is now (None: Monolith isn't set up here)
fn monolith() -> Option<(Theme, String, crate::skin::Source)> {
    let (shell, wall, conf) = monolith_files();
    let conf = json(conf).unwrap_or_default();
    // (the shell's palette, else the wallpaper's: one the shell left without a colour it needs
    // doesn't hide a whole one behind it)
    let style = shell_style(style_id(&conf));
    [shell, wall].into_iter().filter_map(json).find_map(|data| monolith_from(&data, &conf, &style))
}

/// the shell's Roundness, from its settings (None: Monolith isn't set up here)
fn shell_round() -> Option<ShellRound> {
    let conf = json(monolith_files().2)?;
    shell_round_from(&conf, &shell_style(style_id(&conf)))
}

/// What Vessel is drawn with, from its settings: Monolith's look where Monolith is and it is
/// followed ("Look" in Settings), else the theme picked in Vessel; the corners Monolith's
/// Roundness where it is followed, else Vessel's own
pub fn load(s: &Settings) -> Look {
    load_with(&s.look, &s.theme, &s.accent, s.round_follow, s.roundness)
}

/// the same, from the pieces (Settings shows a look before it is saved)
pub fn load_with(look: &str, theme: &str, accent: &str, round_follow: bool, roundness: f32) -> Look {
    let found = monolith();
    let round = shell_round();
    let monolith = found.is_some();
    let (mut t, font, skin) = match found.filter(|_| look != "own") {
        Some((t, font, skin)) => (t, font, Some(skin)),
        None => (super::theme_named(theme, accent), String::new(), None),
    };
    // (the corners: the shell's Roundness where the shell is and it is followed, whatever the
    // colours are from; else Vessel's own)
    match (&round, round_follow) {
        (Some(r), true) => {
            t.round_shell = true;
            t.radius = r.radius;
        }
        _ => {
            t.round_shell = false;
            t.radius = roundness.clamp(0.0, ROUND_MAX);
        }
    }
    let conf = json(monolith_files().2).unwrap_or_default();
    let still = conf["theme"]["still"].as_bool() == Some(true);
    let bare = no_title_bar(&conf["desktop"]);
    STILL.store(still, std::sync::atomic::Ordering::Relaxed);
    Look { theme: t, font, skin, round, monolith, still, bare }
}

/// Desktop mode (Settings → Desktop mode) with title bars off, or Vessel among the apps without one
fn no_title_bar(desktop: &serde_json::Value) -> bool {
    let left_out = desktop["noBar"].as_array().is_some_and(|l| l.iter().any(|a| a.as_str().is_some_and(|a| a.eq_ignore_ascii_case("vessel"))));
    desktop["enabled"].as_bool() == Some(true) && (desktop["titlebars"].as_bool() == Some(false) || left_out)
}

/// Watches the shell's files by their dates. `changed` is asked every frame and looks about once
/// a second
pub struct Watch {
    files: Vec<(PathBuf, Option<SystemTime>)>,
    last: Instant,
}

fn stamp(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).ok().and_then(|m| m.modified().ok())
}

impl Watch {
    pub fn new() -> Watch {
        let (a, b, c) = monolith_files();
        let files = [a, b, c].into_iter().map(|p| { let m = stamp(&p); (p, m) }).collect();
        Watch { files, last: Instant::now() }
    }

    pub fn changed(&mut self) -> bool {
        let mut any = false;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn j(s: &str) -> serde_json::Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn its_own_minimise_where_desktop_mode_gives_no_title_bar() {
        assert!(no_title_bar(&j(r#"{"enabled":true,"titlebars":false}"#)));
        assert!(no_title_bar(&j(r#"{"enabled":true,"noBar":["firefox","Vessel"]}"#)));
        for has in [r#"{"enabled":true}"#, r#"{"titlebars":false}"#, r#"{"enabled":true,"titlebars":true,"noBar":["steam"]}"#, "null"] { assert!(!no_title_bar(&j(has)), "{has}"); }
    }

    fn palette(mode: &str, shell: &str) -> serde_json::Value {
        let role = |d: &str, l: &str| format!("{{\"dark\":{{\"color\":\"{d}\"}},\"light\":{{\"color\":\"{l}\"}},\"default\":{{\"color\":\"{d}\"}}}}");
        j(&format!(
            "{{\"mode\":\"{mode}\",\"colors\":{{\"surface\":{},\"surface_container_low\":{},\"surface_container_high\":{},\"on_surface\":{},\"on_surface_variant\":{},\"primary\":{},\"on_primary\":{},\"outline_variant\":{},\"error\":{},\"on_error\":{}}}{shell}}}",
            role("#141218", "#fbf8f1"), role("#1d1b20", "#f3efe4"), role("#2b2930", "#e7e2d3"), role("#e6e0e9", "#1d1b16"), role("#cac4d0", "#5c584c"), role("#d0bcff", "#8a5a00"), role("#381e72", "#ffffff"), role("#49454f", "#cfc8b4"), role("#f2b8b5", "#b3261e"), role("#601410", "#ffffff")
        ))
    }

    const MATERIAL: &str = r#"{"name":"Material","radiusScale":1.8,"pill":true}"#;

    #[test]
    fn monolith_s_palette_becomes_the_theme() {
        let (t, font, skin) = monolith_from(&palette("dark", ""), &j(r#"{"theme":{"style":"material","radius":7}}"#), &j(MATERIAL)).unwrap();
        assert!(t.shell && !t.light);
        assert_eq!((t.bg, t.surface, t.surface2), (hex("#1d1b20").unwrap(), hex("#141218").unwrap(), hex("#2b2930").unwrap()), "the window, the cards, what is raised");
        assert_eq!((t.text, t.muted, t.accent, t.on_accent), (hex("#e6e0e9").unwrap(), hex("#cac4d0").unwrap(), hex("#d0bcff").unwrap(), hex("#381e72").unwrap()));
        assert_eq!((t.danger, t.on_danger), (hex("#f2b8b5").unwrap(), hex("#601410").unwrap()));
        assert!((t.radius - 12.6).abs() < 0.01 && t.frame == 0.0 && t.hard_shadow == 0.0, "Material: Roundness 7 × 1.8, no frame lines");
        assert!(font.is_empty() && skin.fill == t.bg);
        // (the mode the shell is in, its own fills over the palette's, Panel opacity on the window)
        let (t, font, skin) = monolith_from(&palette("light", r##","shell":{"frame":"#eeeeee","card":"#ffffff","containerHigh":"#dddddd","see":0.5}"##), &j(r#"{"theme":{"style":"material","radius":7,"font":"Inter"}}"#), &j(r#"{"font":"Google Sans Flex","radiusScale":1.8}"#)).unwrap();
        assert!(t.light && t.text == hex("#1d1b16").unwrap() && t.accent == hex("#8a5a00").unwrap());
        assert_eq!((t.bg, t.surface, t.surface2), (hex("#eeeeee").unwrap(), Color32::WHITE, hex("#dddddd").unwrap()));
        assert!(skin.fill.a() < 255 && skin.fill.a() > 100, "see-through as the shell's panels");
        assert_eq!(font, "Inter", "your own font before the style's");
        let (_, font, _) = monolith_from(&palette("dark", ""), &j("{}"), &j(r#"{"font":"Google Sans Flex"}"#)).unwrap();
        assert_eq!(font, "Google Sans Flex");
        // (a palette without the colours it needs: not Monolith's look)
        assert!(monolith_from(&j(r#"{"colors":{}}"#), &j("{}"), &j(MATERIAL)).is_none());
    }

    #[test]
    fn the_shell_s_style_shapes_it() {
        let look = |conf: &str, style: &str| monolith_from(&palette("dark", ""), &j(conf), &j(style)).unwrap().0;
        let t = look(r#"{"theme":{"radius":12}}"#, r#"{"square":true,"outline":[1,1],"outlineRole":"accent"}"#);
        assert!(t.square() && t.frame == 1.0 && t.frame_colour == t.accent, "Terminal: square, thin accent frames");
        let t = look(r#"{"theme":{"radius":12}}"#, r#"{"square":true,"outline":[3,2],"outlineRole":"ink","hardShadow":6}"#);
        assert!(t.square() && t.frame == 3.0 && t.frame_colour == t.text && t.hard_shadow == 6.0, "Concrete: heavy ink and a hard shadow");
        assert!(look(r#"{"theme":{"radius":12}}"#, r#"{"chamfer":true,"radiusScale":1.5}"#).square(), "Cyberpunk's cut corners: angular");
        assert!(look(r#"{"theme":{"radius":0}}"#, MATERIAL).square(), "Roundness at 0: square whatever the style");
        let r = shell_round_from(&j(r#"{"theme":{"style":"material","radius":7}}"#), &j(MATERIAL)).unwrap();
        assert!((r.radius - 12.6).abs() < 0.01 && r.setting == 7.0 && r.style == "Material", "{r:?}");
        assert!(shell_round_from(&j("{}"), &j(MATERIAL)).is_none(), "no shell here");
    }
}
