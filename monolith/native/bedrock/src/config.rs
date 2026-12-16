//! Bedrock's settings: ~/.config/bedrock/config.toml (every part optional; what's missing is the
//! default). Read at start and again on `bedrock msg reload-config`.
//!
//! ```toml
//! [general]
//! mode = "scrolling"       # "scrolling", "tiling" (as Hyprland) or "canvas" (as DriftWM): the mode Bedrock starts in
//! terminal = "kitty"
//! autostart = ["monolith start --login"]
//!
//! [look]
//! gap_in = 6               # between windows
//! gap_out = 10             # round the screen's edge
//! border = 2
//! border_active = "#89b4fa"
//! border_inactive = "#45475a"
//!
//! [input]
//! layout = "us,gr"         # keyboard layouts (xkb), Super+Space… as you bind it
//! options = "grp:alt_shift_toggle"
//!
//! [keybinds]
//! "Super+Return" = "spawn kitty"
//! "Super+Alt+P" = "mode-next"
//! "Super+D" = "none"       # a default taken away
//! ```

use std::collections::BTreeMap;

use serde::Deserialize;
use smithay::input::keyboard::{xkb, Keysym, ModifiersState};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct General {
    pub mode: Option<String>,
    pub terminal: Option<String>,
    /// what starts with it (none set: Monolith's shell, when Monolith is installed)
    pub autostart: Option<Vec<String>>,
    /// the screen the pointer starts on ("DP-1"); Settings → Displays keeps its pick in the
    /// main-screen file beside this one, which wins
    pub main_screen: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LookConf {
    pub gap_in: i32,
    pub gap_out: i32,
    pub border: i32,
    pub border_active: String,
    pub border_inactive: String,
    /// how long windows take to glide to their new places (ms; 0: at once)
    pub animation_ms: u64,
    /// windows' rounded corners: px (0: square), as Umbriel's `corner_radius`, or "monolith":
    /// Monolith's Roundness, as its menus have it (square with its square styles), followed live
    #[serde(alias = "radius")]
    pub corner_radius: Corners,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Corners {
    Px(f64),
    Word(String),
}

impl Corners {
    /// the size set in the file (None: Monolith's is followed)
    pub fn fixed(&self) -> Option<f64> {
        match self {
            Corners::Px(v) => Some(v.clamp(0.0, 64.0)),
            Corners::Word(w) => w.trim().parse::<f64>().ok().map(|v| v.clamp(0.0, 64.0)),
        }
    }
}

/// Monolith's Roundness as window corners (px): its setting times its style's scale, 0 for the
/// square styles (and Cyberpunk's cut corners), as the shell's own Theme.radius. None: no Monolith
pub fn monolith_corners() -> Option<f64> {
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(conf.join("monolith/next.json")).ok()?).ok()?;
    let th = &j["theme"];
    let setting = th["radius"].as_f64().unwrap_or(12.0);
    let style = monolith_style(th["style"].as_str().unwrap_or("material"));
    let square = style["square"].as_bool() == Some(true) || style["chamfer"].as_bool() == Some(true) || setting <= 0.0;
    Some(if square { 0.0 } else { (setting * style["radiusScale"].as_f64().unwrap_or(1.0)).clamp(0.0, 64.0) })
}

/// a style from Monolith's list (its core/styles.js, the user's copy, else the system's)
fn monolith_style(id: &str) -> serde_json::Value {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("MONOLITH_DATA").map(std::path::PathBuf::from).into_iter().collect();
    let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")));
    dirs.extend(data.map(|d| d.join("monolith/shell")));
    for d in std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into()).split(':').filter(|d| !d.is_empty()) {
        dirs.push(std::path::PathBuf::from(d).join("monolith/shell"));
    }
    dirs.push("/run/current-system/sw/share/monolith/shell".into());
    for d in dirs {
        let Ok(t) = std::fs::read_to_string(d.join("core/styles.js")) else { continue };
        let Some(start) = t.find("var list") else { continue };
        let (Some(i), Some(j)) = (t[start..].find('[').map(|i| i + start), t.rfind(']')) else { continue };
        let list: Vec<serde_json::Value> = serde_json::from_str(&t[i..=j]).unwrap_or_default();
        return list.into_iter().find(|s| s["id"].as_str() == Some(id)).unwrap_or_default();
    }
    match id {
        "terminal" | "concrete" => serde_json::json!({ "square": true }),
        "cyberpunk" => serde_json::json!({ "chamfer": true }),
        "material" => serde_json::json!({ "radiusScale": 1.8 }),
        _ => serde_json::Value::Null,
    }
}

impl Default for LookConf {
    fn default() -> Self {
        LookConf {
            gap_in: 6,
            gap_out: 10,
            border: 2,
            border_active: "#89b4fa".into(),
            border_inactive: "#45475a".into(),
            animation_ms: 400,
            corner_radius: Corners::Word("monolith".into()),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct InputConf {
    pub layout: Option<String>,
    pub variant: Option<String>,
    pub options: Option<String>,
    /// the window under the pointer gets the keys (not raised), as Umbriel's sloppy focus
    #[serde(alias = "follows_mouse")]
    pub focus_follows_mouse: bool,
    /// [input.mouse] and [input.touchpad]: libinput's settings for each
    pub mouse: PointerConf,
    pub touchpad: PointerConf,
}

/// animations.toml: the window animations as Settings → Animations set them (each in ms; 0: that
/// one off; none: from [look] animation_ms). Its [niri] table is Settings' own (the cards as set)
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AnimSaved {
    pub off: bool,
    pub open_ms: Option<u64>,
    pub close_ms: Option<u64>,
    pub move_ms: Option<u64>,
    pub workspace_ms: Option<u64>,
    /// the workspace switch as a crossfade where the windows are (Settings' Fade), not a slide
    pub workspace_fade: bool,
    /// each kind's feel: "spring 0.6" (its damping), or a curve ("ease-out-expo", "bezier …")
    pub open_ease: Option<String>,
    pub close_ease: Option<String>,
    pub move_ease: Option<String>,
    pub workspace_ease: Option<String>,
}

/// input.toml: what Settings → Input set for the mouse, the touchpad and the keyboard
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct InputSaved {
    mouse: PointerConf,
    touchpad: PointerConf,
    keyboard: KeyboardSaved,
}

/// Settings → Input's keyboard languages ("us,gr") and xkb options (the keys that switch them)
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct KeyboardSaved {
    layout: Option<String>,
    options: Option<String>,
}

/// a pointer device's settings (none set: libinput's own)
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PointerConf {
    /// "flat" (no acceleration: the pointer moves as the hand does) or "adaptive"
    pub accel_profile: Option<String>,
    /// -1.0 (slowest) to 1.0 (fastest); 0.0 is libinput's middle ("sensitivity" in Umbriel's words)
    #[serde(alias = "sensitivity")]
    pub speed: Option<f64>,
    pub natural_scroll: Option<bool>,
    pub left_handed: Option<bool>,
    /// touchpads: tap to click, off while typing
    pub tap: Option<bool>,
    pub disable_while_typing: Option<bool>,
}

/// a screen's settings, by its connector's name: [output.DP-1]
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(default)]
pub struct OutputConf {
    /// false: the screen stays dark (a TV left connected)
    pub enabled: Option<bool>,
    /// its top-left corner in the layout, in logical pixels
    pub position: Option<[i32; 2]>,
    /// "2560x1440@239.970" (or without the rate: the fastest at that size)
    pub mode: Option<String>,
    pub scale: Option<f64>,
    /// "normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"
    pub transform: Option<String>,
}

impl OutputConf {
    /// (width, height, refresh in mHz if given)
    pub fn mode_wanted(&self) -> Option<(i32, i32, Option<i32>)> {
        let m = self.mode.as_deref()?.trim();
        let (size, rate) = match m.split_once('@') {
            Some((a, b)) => (a, b.trim().parse::<f64>().ok().map(|r| (r * 1000.0).round() as i32)),
            None => (m, None),
        };
        let (w, h) = size.split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?, rate))
    }

    pub fn transform(&self) -> smithay::utils::Transform {
        use smithay::utils::Transform as T;
        match self.transform.as_deref().map(str::trim).unwrap_or("normal").to_ascii_lowercase().as_str() {
            "90" => T::_90,
            "180" => T::_180,
            "270" => T::_270,
            "flipped" => T::Flipped,
            "flipped-90" | "flipped90" => T::Flipped90,
            "flipped-180" | "flipped180" => T::Flipped180,
            "flipped-270" | "flipped270" => T::Flipped270,
            _ => T::Normal,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: LookConf,
    pub input: InputConf,
    pub keybinds: BTreeMap<String, String>,
    /// Settings → Animations: animations.toml beside this file (not read from config.toml)
    #[serde(skip)]
    pub animations: AnimSaved,
    /// each screen's settings, by its name
    pub output: BTreeMap<String, OutputConf>,
    /// Monolith's keys (monolith.toml beside config.toml, made by Monolith at each login): over
    /// Bedrock's own, under yours
    #[serde(skip)]
    pub monolith_keys: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct KeysOnly {
    keybinds: BTreeMap<String, String>,
}

pub fn path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| "/tmp".into());
    base.join("bedrock/config.toml")
}

/// the settings file read (its mistakes said in the log, and the defaults used instead)
/// the settings read again (reload-config), or why they can't be: config.toml or Monolith's keys
/// (monolith.toml) there but unreadable or half-written. Defaults took their place, and a reload
/// in the middle of a save took every shortcut and setting away (#352)
pub fn load_checked() -> Result<Config, String> {
    let p = path();
    for (f, keys) in [(p.clone(), false), (p.with_file_name("monolith.toml"), true)] {
        match std::fs::read_to_string(&f) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", f.display())),
            Ok(text) => {
                let bad = if keys { toml::from_str::<KeysOnly>(&text).err() } else { toml::from_str::<Config>(&text).err() };
                if let Some(e) = bad {
                    return Err(format!("{}: {e}", f.display()));
                }
            }
        }
    }
    Ok(load())
}

pub fn load() -> Config {
    let p = path();
    let mut c = match std::fs::read_to_string(&p) {
        Err(_) => Config::default(),
        Ok(text) => match toml::from_str(&text) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("{}: {e}", p.display());
                Config::default()
            }
        },
    };
    // (screens set in Settings → Displays or another screen tool: outputs.toml, over the
    // [output.NAME] tables here, since they were set later)
    for (name, o) in saved_outputs() {
        c.output.insert(name, o);
    }
    // (the mouse and touchpad as set in Settings → Input: input.toml, over config.toml's
    // [input.mouse] / [input.touchpad], as outputs.toml is for the screens)
    if let Some(i) = std::fs::read_to_string(p.with_file_name("input.toml")).ok().and_then(|t| toml::from_str::<InputSaved>(&t).ok()) {
        for (mine, saved) in [(&mut c.input.mouse, i.mouse), (&mut c.input.touchpad, i.touchpad)] {
            if saved.accel_profile.is_some() { mine.accel_profile = saved.accel_profile; }
            if saved.speed.is_some() { mine.speed = saved.speed; }
        }
        // (the keyboard's languages and switch keys: Monolith couldn't keep them on Bedrock (#13))
        if let Some(l) = i.keyboard.layout.filter(|l| !l.trim().is_empty()) { c.input.layout = Some(l); }
        if let Some(o) = i.keyboard.options { c.input.options = Some(o); }
    }
    // (the window animations as set in Settings → Animations: animations.toml)
    if let Some(a) = std::fs::read_to_string(p.with_file_name("animations.toml")).ok().and_then(|t| toml::from_str::<AnimSaved>(&t).ok()) {
        c.animations = a;
    }
    let mp = p.with_file_name("monolith.toml");
    if let Ok(text) = std::fs::read_to_string(&mp) {
        match toml::from_str::<KeysOnly>(&text) {
            Ok(k) => c.monolith_keys = k.keybinds,
            Err(e) => tracing::warn!("{}: {e}", mp.display()),
        }
    }
    c
}

/// outputs.toml beside config.toml: the screens as last set by Settings → Displays (or wdisplays,
/// kanshi, wlr-randr): [NAME] tables, the same as config.toml's [output.NAME]
fn outputs_path() -> std::path::PathBuf {
    path().with_file_name("outputs.toml")
}

/// main-screen beside config.toml: the screen picked as the main one in Settings → Displays
pub fn main_screen_path() -> std::path::PathBuf {
    path().with_file_name("main-screen")
}

/// the main screen's name: as Settings picked it, else as config.toml says
pub fn main_screen(c: &Config) -> Option<String> {
    std::fs::read_to_string(main_screen_path()).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).or_else(|| c.general.main_screen.clone().filter(|t| !t.trim().is_empty()))
}

pub fn saved_outputs() -> BTreeMap<String, OutputConf> {
    std::fs::read_to_string(outputs_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

/// the same, a file there that can't be read or understood an error: not taken as none, which a
/// later save turned into the file with only the screens changed then (#505)
pub fn saved_outputs_checked() -> Result<BTreeMap<String, OutputConf>, String> {
    let p = outputs_path();
    match std::fs::read_to_string(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("{}: {e}", p.display())),
        Ok(t) => toml::from_str(&t).map_err(|e| format!("{}: {e}", p.display())),
    }
}

/// (Err: not kept, and why; it was only said in the log, and the change taken as kept (#111))
pub fn save_outputs(o: &BTreeMap<String, OutputConf>) -> Result<(), String> {
    let p = outputs_path();
    let head = "# The screens as set in Monolith's Settings → Displays (or another screen tool).\n# Read over config.toml's [output.NAME] tables. Delete a table to go back to those.\n\n";
    let t = toml::to_string(o).map_err(|e| format!("outputs.toml: {e}"))?;
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension("toml.new");
    std::fs::write(&tmp, format!("{head}{t}")).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| format!("couldn't write {}: {e}", p.display()))
}

/// "#rrggbb" or "#rrggbbaa" as a colour (0..1 each)
pub fn color(s: &str, fallback: [f32; 4]) -> [f32; 4] {
    let h = s.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|b| b as f32 / 255.0);
    match h.len() {
        6 => (|| Some([byte(0)?, byte(2)?, byte(4)?, 1.0]))().unwrap_or(fallback),
        8 => (|| Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]))().unwrap_or(fallback),
        _ => fallback,
    }
}

/// a letter's key as its small letter (A → a): the same key with Shift or without
fn lower(sym: u32) -> u32 {
    if (0x41..=0x5a).contains(&sym) || (0xc0..=0xde).contains(&sym) && sym != 0xd7 {
        sym + 0x20
    } else {
        sym
    }
}

/// a key with the modifiers held for it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    pub logo: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub sym: u32,
}

impl Combo {
    /// "Super+Shift+P", "Mod+Return", "Alt+F4", "Super+1"
    pub fn parse(s: &str) -> Option<Combo> {
        let mut c = Combo { logo: false, shift: false, ctrl: false, alt: false, sym: 0 };
        let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let (key, mods) = parts.split_last()?;
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "super" | "mod" | "mod4" | "logo" | "win" | "meta" => c.logo = true,
                "shift" => c.shift = true,
                "ctrl" | "control" => c.ctrl = true,
                "alt" | "mod1" => c.alt = true,
                _ => return None,
            }
        }
        let name = match key.to_ascii_lowercase().as_str() {
            "enter" => "Return".to_string(),
            "esc" => "Escape".to_string(),
            "space" => "space".to_string(),
            "left" => "Left".to_string(),
            "right" => "Right".to_string(),
            "up" => "Up".to_string(),
            "down" => "Down".to_string(),
            "print" => "Print".to_string(),
            "tab" => "Tab".to_string(),
            k if k.len() == 1 => k.to_string(),
            _ => key.to_string(),
        };
        let sym = xkb::keysym_from_name(&name, xkb::KEYSYM_CASE_INSENSITIVE);
        if sym.raw() == 0 {
            return None;
        }
        c.sym = lower(sym.raw());
        Some(c)
    }

    pub fn matches(&self, m: &ModifiersState, sym: Keysym) -> bool {
        self.logo == m.logo && self.shift == m.shift && self.ctrl == m.ctrl && self.alt == m.alt && lower(sym.raw()) == self.sym
    }
}

/// the keys Bedrock knows without any settings. Hyprland's and DriftWM's own keys where they
/// make sense in every mode, so the same fingers work whichever mode is on
pub fn default_binds(terminal: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![
        ("Super+Return".into(), format!("spawn {terminal}")),
        ("Super+Q".into(), "close".into()),
        // (Super+Alt+P: Super+Shift+P is "screens off" in Monolith's keys, which win over these, so
        // on Monolith the mode had no key at all. Both here: plain Bedrock keeps Super+Shift+P too)
        ("Super+Alt+P".into(), "mode-next".into()),
        ("Super+Shift+P".into(), "mode-next".into()),
        ("Alt+Tab".into(), "cycle-windows next".into()),
        ("Alt+Shift+Tab".into(), "cycle-windows prev".into()),
        ("Super+Shift+E".into(), "quit".into()),
        ("Super+F".into(), "fullscreen".into()),
        ("Super+V".into(), "float".into()),
        ("Super+R".into(), "width-next".into()),
        ("Super+Minus".into(), "grow -0.05".into()),
        ("Super+Equal".into(), "grow 0.05".into()),
        ("Super+Ctrl+Left".into(), "pan left".into()),
        ("Super+Ctrl+Right".into(), "pan right".into()),
        ("Super+Ctrl+Up".into(), "pan up".into()),
        ("Super+Ctrl+Down".into(), "pan down".into()),
        ("Super+Home".into(), "pan home".into()),
    ];
    for (k, d) in [("Left", "left"), ("Right", "right"), ("Up", "up"), ("Down", "down"), ("H", "left"), ("L", "right"), ("K", "up"), ("J", "down")] {
        v.push((format!("Super+{k}"), format!("focus {d}")));
        v.push((format!("Super+Shift+{k}"), format!("move {d}")));
    }
    for n in 1..=10 {
        let key = if n == 10 { "0".to_string() } else { n.to_string() };
        v.push((format!("Super+{key}"), format!("workspace {n}")));
        v.push((format!("Super+Shift+{key}"), format!("move-to-workspace {n}")));
    }
    v
}

/// "Super" alone in [keybinds]: what a tap of Super does (pressed and let go with nothing else)
fn is_tap_key(k: &str) -> bool {
    matches!(k.trim().to_ascii_lowercase().as_str(), "super" | "mod" | "logo" | "win" | "meta" | "super_l")
}

/// what a tap of Super does (Monolith's keys, then the settings' own; "none": nothing)
pub fn super_tap(c: &Config) -> Option<String> {
    let mut tap = None;
    for (k, a) in c.monolith_keys.iter().chain(c.keybinds.iter()) {
        if is_tap_key(k) {
            tap = Some(a.trim().to_string()).filter(|a| a != "none" && !a.is_empty());
        }
    }
    tap
}

/// the key that does `action` now (the defaults, then yours and Monolith's over them), as written:
/// what the mode messages name, so they never name a key that does something else here (#50)
pub fn key_for(c: &Config, action: &str) -> Option<String> {
    binds_text(c).into_iter().find(|(_, a)| a.trim() == action).map(|(k, _)| k)
}

/// every key in force and what it does, as written (the IPC's "binds": Monolith's shortcut sheet)
pub fn binds_text(c: &Config) -> Vec<(String, String)> {
    let terminal = c.general.terminal.clone().unwrap_or_else(|| "kitty".into());
    let mut all: Vec<(String, String)> = default_binds(&terminal);
    for (k, a) in c.monolith_keys.iter().chain(c.keybinds.iter()) {
        if is_tap_key(k) {
            continue;
        }
        let Some(combo) = Combo::parse(k) else { continue };
        all.retain(|(dk, _)| Combo::parse(dk) != Some(combo));
        if a.trim() != "none" {
            all.push((k.clone(), a.clone()));
        }
    }
    all
}

/// Ctrl+Alt+BackSpace given an action of your own in the settings ("none" too): then it does that,
/// not Bedrock's built-in quit (#728: the quit ran first, so "none" still ended the session)
pub fn quit_key_taken(c: &Config) -> bool {
    let quit = Combo { logo: false, shift: false, ctrl: true, alt: true, sym: 0xff08 };
    c.monolith_keys.iter().chain(c.keybinds.iter()).any(|(k, _)| !is_tap_key(k) && Combo::parse(k) == Some(quit))
}

/// the keys in force: the defaults, then the settings' own over them ("none" takes one away)
pub fn binds(c: &Config) -> Vec<(Combo, String)> {
    let terminal = c.general.terminal.clone().unwrap_or_else(|| "kitty".into());
    let mut all: Vec<(String, String)> = default_binds(&terminal);
    for (k, a) in c.monolith_keys.iter().chain(c.keybinds.iter()) {
        if is_tap_key(k) {
            continue;
        }
        let Some(combo) = Combo::parse(k) else {
            tracing::warn!("keybinds: can't read the key {k:?}");
            continue;
        };
        all.retain(|(dk, _)| Combo::parse(dk) != Some(combo));
        if a.trim() != "none" {
            all.push((k.clone(), a.clone()));
        }
    }
    all.into_iter().filter_map(|(k, a)| Some((Combo::parse(&k)?, a))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read() {
        let c = Combo::parse("Super+Shift+P").unwrap();
        assert!(c.logo && c.shift && !c.ctrl);
        assert_eq!(c.sym, xkb::keysym_from_name("p", 0).raw());
        assert!(Combo::parse("Super+Return").is_some());
        assert!(Combo::parse("Hyper+X").is_none());
    }

    /// Ctrl+Alt+BackSpace of your own (an action or "none") takes it from the built-in quit (#728)
    #[test]
    fn quit_key_can_be_taken() {
        let mut c = Config::default();
        assert!(!quit_key_taken(&c));
        c.keybinds.insert("Ctrl+Alt+BackSpace".into(), "none".into());
        assert!(quit_key_taken(&c));
        let mut d = Config::default();
        d.keybinds.insert("Super+Q".into(), "close".into());
        assert!(!quit_key_taken(&d));
    }

    #[test]
    fn settings_replace_and_remove_defaults() {
        let mut c = Config::default();
        c.keybinds.insert("Super+Q".into(), "none".into());
        c.keybinds.insert("Super+Return".into(), "spawn foot".into());
        let b = binds(&c);
        let q = Combo::parse("Super+Q").unwrap();
        assert!(!b.iter().any(|(k, _)| *k == q));
        let r = Combo::parse("Super+Return").unwrap();
        assert_eq!(b.iter().find(|(k, _)| *k == r).unwrap().1, "spawn foot");
    }

    #[test]
    fn monolith_keys_go_between_the_defaults_and_yours() {
        let mut c = Config::default();
        c.monolith_keys.insert("Super+V".into(), "spawn monolith msg toggle sidebar".into());
        c.monolith_keys.insert("Super+S".into(), "spawn monolith msg toggle settings".into());
        c.keybinds.insert("Super+S".into(), "spawn foot".into());
        let b = binds(&c);
        let find = |k: &str| b.iter().find(|(x, _)| *x == Combo::parse(k).unwrap()).map(|x| x.1.clone());
        assert_eq!(find("Super+V").unwrap(), "spawn monolith msg toggle sidebar");
        assert_eq!(find("Super+S").unwrap(), "spawn foot");
        assert_eq!(find("Super+Shift+P").unwrap(), "mode-next");
        assert_eq!(find("Super+Alt+P").unwrap(), "mode-next");
    }

    #[test]
    fn colours_are_read() {
        assert_eq!(color("#ff0000", [0.0; 4]), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(color("bad", [0.5; 4]), [0.5; 4]);
    }
}

#[cfg(test)]
mod round_tests {
    use super::*;

    #[test]
    fn whole_number_radius_and_outputs() {
        let c: Config = toml::from_str("[look]\nborder = 0\ncorner_radius = 11\n[output.DP-2]\nposition = [320, 0]\ntransform = \"180\"\n").unwrap();
        assert_eq!(c.look.corner_radius.fixed(), Some(11.0));
        let m: Config = toml::from_str("[look]\ncorner_radius = \"monolith\"\n").unwrap();
        assert_eq!(m.look.corner_radius.fixed(), None);
        let d: Config = toml::from_str("").unwrap();
        assert_eq!(d.look.corner_radius.fixed(), None, "Monolith's by default");
        assert_eq!(c.look.border, 0);
        assert!(c.output.contains_key("DP-2"));
    }

    #[test]
    fn users_own_config_if_given() {
        // (BEDROCK_TEST_CONFIG=path: that file must parse whole)
        if let Ok(p) = std::env::var("BEDROCK_TEST_CONFIG") {
            let s = std::fs::read_to_string(&p).unwrap();
            let c: Config = toml::from_str(&s).unwrap();
            let _ = c.look.corner_radius.fixed();
            eprintln!("outputs {:?}", c.output.keys().collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod input_saved_tests {
    use super::*;
    #[test]
    fn animations_toml_as_settings_writes_it() {
        let t = "# Settings\noff = false\nopen_ms = 180\nclose_ms = 0\nmove_ms = 354\n\n[niri]\nwindow-open = \"{ duration-ms 180; curve \\\"ease-out-expo\\\"; }\"\n";
        let a: AnimSaved = toml::from_str(t).unwrap();
        assert!(!a.off);
        assert_eq!((a.open_ms, a.close_ms, a.move_ms, a.workspace_ms), (Some(180), Some(0), Some(354), None));
    }

    #[test]
    fn input_toml_as_settings_writes_it() {
        let t = "# Settings → Input (Monolith)\n\n[mouse]\naccel_profile = \"adaptive\"\nspeed = 0.35\n\n[touchpad]\nspeed = -0.2\n";
        let i: InputSaved = toml::from_str(t).unwrap();
        assert_eq!(i.mouse.accel_profile.as_deref(), Some("adaptive"));
        assert_eq!(i.mouse.speed, Some(0.35));
        assert_eq!(i.touchpad.speed, Some(-0.2));
        assert_eq!(i.touchpad.accel_profile, None);
    }

    /// the keyboard's languages and switch keys as Monolith writes them (#13)
    #[test]
    fn input_toml_keyboard() {
        let t = "[keyboard]\nlayout = \"us,gr\"\noptions = \"grp:alt_shift_toggle\"\n";
        let i: InputSaved = toml::from_str(t).unwrap();
        assert_eq!(i.keyboard.layout.as_deref(), Some("us,gr"));
        assert_eq!(i.keyboard.options.as_deref(), Some("grp:alt_shift_toggle"));
    }
}
