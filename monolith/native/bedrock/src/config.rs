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
    /// a fullscreen window's picture put straight on screen, not drawn into the screen's own:
    /// "any" (as it is with nothing set: whatever its pixel format), "same" (only in the screen's
    /// own format, as up to Monolith 8.3.2), "off" (never), "all" (overlay planes too: for trying)
    pub direct_scanout: Option<String>,
}

/// [general] direct_scanout as the number `redraw::PLANES` holds; None: a word that isn't one
pub fn planes_of(word: &str) -> Option<u8> {
    Some(match word.trim().to_ascii_lowercase().as_str() {
        "any" | "normal" | "on" => 1,
        "same" => 3,
        "off" | "none" => 0,
        "all" => 2,
        _ => return None,
    })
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
    /// the pointer's theme and size (none: XCURSOR_THEME and XCURSOR_SIZE, as the login set them)
    pub cursor_theme: Option<String>,
    pub cursor_size: Option<u32>,
    /// the pointer hidden after so long without moving (ms; 0: never)
    pub cursor_hide_ms: u64,
    /// games and other X11 apps see a scaled screen's real size (xscale.rs)
    pub x11_real: bool,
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
    monolith_settings()?;
    let Read::Text(Some(j)) = monolith_json() else { return None };
    let th = &j["theme"];
    let setting = th["radius"].as_f64().unwrap_or(12.0);
    let style = monolith_style(th["style"].as_str().unwrap_or("material"));
    let square = style["square"].as_bool() == Some(true) || style["chamfer"].as_bool() == Some(true) || setting <= 0.0;
    Some(if square { 0.0 } else { (setting * style["radiusScale"].as_f64().unwrap_or(1.0)).clamp(0.0, 64.0) })
}

/// a file as it stands on the disk: when it was written and changed, how long it is, which one it
/// is. The same again, and what was read from it last time still holds
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp(std::time::SystemTime, (i64, i64), u64, (u64, u64));

pub fn stamp(f: &std::path::Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(f).ok()?;
    Some(Stamp(m.modified().ok()?, (m.ctime(), m.ctime_nsec()), m.len(), (m.dev(), m.ino())))
}

/// what's kept of a file is believed for this long at most, whatever its stamp says (a disk that
/// doesn't tell of a change)
const BELIEVED: std::time::Duration = std::time::Duration::from_secs(30);

/// what reading Monolith's settings gave: not there; there but not to be read; its text, taken
/// apart (None: not JSON)
#[derive(Clone)]
pub enum Read {
    Missing,
    Unreadable,
    Text(Option<std::sync::Arc<serde_json::Value>>),
}

type Seen<T> = std::sync::Mutex<Option<(std::path::PathBuf, Stamp, std::time::Instant, T)>>;

/// Monolith's settings, read and taken apart only when the file was written since the last time.
/// Bedrock looks at them every second (Desktop mode, Roundness) and did both each time, twice,
/// and the styles' list with them: 70 kB of JSON on the main loop every second, for as long as
/// the session lasts
pub fn monolith_json() -> Read {
    json_of(&monolith_settings().unwrap_or_default())
}

fn json_of(f: &std::path::Path) -> Read {
    static SEEN: Seen<Read> = std::sync::Mutex::new(None);
    let f = f.to_path_buf();
    // (its stamp from before it's read: written anew meanwhile, the next look reads it again)
    let now = stamp(&f);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(now), Some((p, s, at, r))) = (&now, seen.as_ref()) {
        if *p == f && s == now && at.elapsed() < BELIEVED {
            return r.clone();
        }
    }
    let r = match std::fs::read_to_string(&f) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Missing,
        Err(_) => Read::Unreadable,
        Ok(t) => Read::Text(serde_json::from_str(&t).ok().map(std::sync::Arc::new)),
    };
    *seen = now.map(|s| (f, s, std::time::Instant::now(), r.clone()));
    r
}

/// the styles in one core/styles.js (None: not there, or not a list of them), kept the same way
fn style_list(f: &std::path::Path) -> Option<std::sync::Arc<Vec<serde_json::Value>>> {
    static SEEN: Seen<Option<std::sync::Arc<Vec<serde_json::Value>>>> = std::sync::Mutex::new(None);
    let now = stamp(f);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(now), Some((p, s, at, r))) = (&now, seen.as_ref()) {
        if p == f && s == now && at.elapsed() < BELIEVED {
            return r.clone();
        }
    }
    let r = std::fs::read_to_string(f).ok().and_then(|t| styles_in(&t)).map(std::sync::Arc::new);
    // (only the one that's used is kept: the first folder that has the list)
    if r.is_some() || seen.as_ref().is_none_or(|(p, ..)| p == f) {
        *seen = now.map(|s| (f.to_path_buf(), s, std::time::Instant::now(), r.clone()));
    }
    r
}

fn styles_in(t: &str) -> Option<Vec<serde_json::Value>> {
    let start = t.find("var list")?;
    let (i, j) = (t[start..].find('[').map(|i| i + start)?, t.rfind(']')?);
    // (a file cut short: its last ] can come before the list's [, and the session ended)
    if j < i {
        return None;
    }
    Some(serde_json::from_str(&t[i..=j]).unwrap_or_default())
}

/// a style from Monolith's list (its core/styles.js, the user's copy, else the system's)
fn monolith_style(id: &str) -> serde_json::Value {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("MONOLITH_DATA").map(std::path::PathBuf::from).into_iter().collect();
    let data = xdg_home("XDG_DATA_HOME", ".local/share");
    dirs.extend(data.map(|d| d.join("monolith/shell")));
    // (set but empty counts as not set, and a folder not named from the root is left out, as
    // XDG says (#1004))
    for d in std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into()).split(':').filter(|d| d.starts_with('/')) {
        dirs.push(std::path::PathBuf::from(d).join("monolith/shell"));
    }
    dirs.push("/run/current-system/sw/share/monolith/shell".into());
    for d in dirs {
        let Some(list) = style_list(&d.join("core/styles.js")) else { continue };
        return list.iter().find(|s| s["id"].as_str() == Some(id)).cloned().unwrap_or_default();
    }
    match id {
        "terminal" | "concrete" => serde_json::json!({ "square": true }),
        "cyberpunk" => serde_json::json!({ "chamfer": true }),
        "material" => serde_json::json!({ "radiusScale": 1.8 }),
        _ => serde_json::Value::Null,
    }
}

/// layouts.toml: a layout for each workspace (Settings → Workspaces, and the mode's key while it's
/// on). A workspace not named has the mode the others have
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(default)]
pub struct LayoutsConf {
    pub on: bool,
    /// "1" to "10": "scrolling", "tiling" or "canvas"
    pub workspaces: std::collections::BTreeMap<String, String>,
}

impl LayoutsConf {
    /// each workspace's own layout; none while it's off
    pub fn each(&self) -> [Option<crate::layout::Mode>; crate::layout::WORKSPACES] {
        std::array::from_fn(|k| self.workspaces.get(&(k + 1).to_string()).filter(|_| self.on).and_then(|m| crate::layout::Mode::parse(m)))
    }

    /// kept (the mode's key pressed on a workspace)
    pub fn save(&self) -> Result<(), String> {
        self.save_in(&path().with_file_name("layouts.toml"))
    }

    fn save_in(&self, p: &std::path::Path) -> Result<(), String> {
        // (one with a mistake in it is left for you to correct, not written over)
        read_toml::<LayoutsConf>(p)?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        swap_in(p, &format!("# Bedrock's layout for each workspace: Settings → Workspaces writes it.\n{text}")).map_err(|e| format!("{}: {e}", p.display()))
    }
}

/// look.toml: what Settings → Windows (or a theme) set, each over config.toml's [look]
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LookSaved {
    pub gap_in: Option<i32>,
    pub gap_out: Option<i32>,
    pub border: Option<i32>,
    pub border_active: Option<String>,
    pub border_inactive: Option<String>,
    pub corner_radius: Option<Corners>,
    pub cursor_theme: Option<String>,
    pub cursor_size: Option<u32>,
    pub cursor_hide_ms: Option<u64>,
    /// Settings → Display → Real size for games and X11 apps (1: on)
    pub x11_real: Option<i64>,
}

/// opacity.toml: how solid app windows are (Settings → Windows → Window opacity): the focused one,
/// the others, and the apps with one of their own, by their windows' names (lower case) (#97)
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OpacityConf {
    pub focused: Option<f64>,
    pub unfocused: Option<f64>,
    pub apps: BTreeMap<String, f64>,
}
impl OpacityConf {
    /// how solid a window of this name is (0.1 to 1). Monolith's Settings window stays as it is: it's
    /// glass of its own
    pub fn of(&self, app: &str, focused: bool) -> f32 {
        if app == "monolith-settings" { return 1.0; }
        let own = if self.apps.is_empty() { None } else { self.apps.get(&app.trim().to_lowercase()).copied() };
        let all = if focused { self.focused } else { self.unfocused };
        let x = own.or(all).unwrap_or(1.0);
        if x.is_finite() { x.clamp(0.1, 1.0) as f32 } else { 1.0 }
    }
}

/// apps.toml: where an app's windows open, and how (Settings → Windows → App rules)
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct AppsConf {
    /// the screen goes along to the workspace an app opens on
    pub follow: bool,
    pub app: Vec<AppRule>,
}
impl Default for AppsConf { fn default() -> Self { AppsConf { follow: true, app: Vec::new() } } }
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AppRule {
    /// its windows' names (lower case)
    pub names: Vec<String>,
    /// 1 to 10; 0: the one in use
    pub workspace: usize,
    /// "": the one in use
    pub screen: String,
    /// "float", "tile", "max", "full"; "": as usual
    pub how: String,
    /// a floating window's; 0: its own
    pub width: i32,
    pub height: i32,
}
impl AppsConf {
    pub fn of(&self, app: &str) -> Option<&AppRule> {
        if self.app.is_empty() { return None; }
        let n = app.trim().to_lowercase();
        self.app.iter().find(|r| r.names.contains(&n))
    }
}
impl AppRule {
    /// the size it asks for: a side left to the app being a usual one
    pub fn size(&self) -> Option<(i32, i32)> {
        let ok = |x: i32| x.clamp(0, 10000);
        match (ok(self.width), ok(self.height)) { (0, 0) => None, (w, 0) => Some((w, w * 2 / 3)), (0, h) => Some((h * 3 / 2, h)), s => Some(s) }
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
            cursor_theme: None,
            cursor_size: None,
            cursor_hide_ms: 0,
            x11_real: false,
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

impl InputConf {
    /// the keyboard's part: its layouts, variants and options
    pub fn keyboard(&self) -> (&Option<String>, &Option<String>, &Option<String>) {
        (&self.layout, &self.variant, &self.options)
    }

    /// the keyboard's part as `was`: one the keyboard refused isn't written down as in use, so
    /// the next reload sees it's still to do and tries again (#1005)
    pub fn keep_keyboard(&mut self, was: &InputConf) {
        self.layout = was.layout.clone();
        self.variant = was.variant.clone();
        self.options = was.options.clone();
    }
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
    /// how a window comes and goes, in Hyprland's words: "popin 87%", "slide left", "gnomed", "fade"
    pub open_style: Option<String>,
    pub close_style: Option<String>,
    /// panels (layer surfaces) coming and going: the same three each (moves.rs)
    pub layer_open_ms: Option<u64>,
    pub layer_close_ms: Option<u64>,
    pub layer_open_ease: Option<String>,
    pub layer_close_ease: Option<String>,
    pub layer_open_style: Option<String>,
    pub layer_close_style: Option<String>,
    /// a window's border changing colour as the keys come and go (0 or none: at once)
    pub border_ms: Option<u64>,
    pub border_ease: Option<String>,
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
#[serde(from = "PointerWritten")]
pub struct PointerConf {
    /// "flat" (no acceleration: the pointer moves as the hand does) or "adaptive"
    pub accel_profile: Option<String>,
    /// -1.0 (slowest) to 1.0 (fastest); 0.0 is libinput's middle ("sensitivity" in Umbriel's words)
    pub speed: Option<f64>,
    pub natural_scroll: Option<bool>,
    pub left_handed: Option<bool>,
    /// touchpads: tap to click (on unless said otherwise), off while typing
    pub tap: Option<bool>,
    pub disable_while_typing: Option<bool>,
}

/// a pointer's settings as written in the file. `sensitivity` is Umbriel's word for `speed`: as
/// another name for the one field, a file with both was refused whole ("duplicate field"), its
/// keyboard languages with it. Both are read now, and `speed` is the one taken (#1008)
#[derive(Default, Deserialize)]
#[serde(default)]
struct PointerWritten {
    accel_profile: Option<String>,
    speed: Option<f64>,
    sensitivity: Option<f64>,
    natural_scroll: Option<bool>,
    left_handed: Option<bool>,
    tap: Option<bool>,
    disable_while_typing: Option<bool>,
}

impl From<PointerWritten> for PointerConf {
    fn from(w: PointerWritten) -> Self {
        PointerConf {
            accel_profile: w.accel_profile,
            speed: w.speed.or(w.sensitivity),
            natural_scroll: w.natural_scroll,
            left_handed: w.left_handed,
            tap: w.tap,
            disable_while_typing: w.disable_while_typing,
        }
    }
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
    /// another screen's name: this one shows the same picture (scaled to fit), not a screen of
    /// its own in the layout. "" in a change: back to a screen of its own
    pub mirror: Option<String>,
    /// variable refresh rate (FreeSync, G-Sync Compatible, Adaptive-Sync): the screen shows a frame
    /// when it comes, not at its own fixed beat. "off" (as it was), "fullscreen" (only while a
    /// fullscreen window is on it: games and video, and the desktop keeps its steady rate), "on"
    pub vrr: Option<String>,
    /// HDR: the screen driven with the PQ curve and BT.2020's colours (HDR10), for the games and
    /// videos that draw in it; the desktop looks as it did, its white at `hdr_brightness`. For a
    /// screen that takes it (and has it on in its own menu)
    pub hdr: Option<bool>,
    /// how bright the desktop's white is on a screen in HDR, in cd/m² (203 when not set; 80 to 500)
    pub hdr_brightness: Option<f64>,
}

/// when a screen follows the frames it's given (OutputConf::vrr)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Vrr {
    #[default]
    Off,
    Fullscreen,
    On,
}

impl Vrr {
    pub fn name(self) -> &'static str {
        match self {
            Vrr::Off => "off",
            Vrr::Fullscreen => "fullscreen",
            Vrr::On => "on",
        }
    }

    /// as it's written in the settings (None: not a way there is)
    pub fn from_name(s: &str) -> Option<Vrr> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "no" | "0" | "" => Some(Vrr::Off),
            "fullscreen" | "games" | "auto" => Some(Vrr::Fullscreen),
            "on" | "true" | "yes" | "1" | "always" => Some(Vrr::On),
            _ => None,
        }
    }
}

impl OutputConf {
    /// when it follows its frames (anything unknown: off)
    pub fn vrr_mode(&self) -> Vrr { self.vrr.as_deref().and_then(Vrr::from_name).unwrap_or_default() }

    /// the screen it shows the same as (None: a screen of its own)
    pub fn mirror_of(&self) -> Option<&str> { self.mirror.as_deref().map(str::trim).filter(|m| !m.is_empty()) }

    /// (width, height, refresh in mHz if given)
    /// its scale, if it's one a screen can have (from the file it could be anything)
    pub fn scale_wanted(&self) -> Option<f64> { self.scale.filter(|s| (0.1..=10.0).contains(s)) }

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
    /// Settings → Windows: look.toml beside this file (not read from config.toml)
    #[serde(skip)]
    pub look_saved: LookSaved,
    /// Settings → Windows → Window opacity: opacity.toml beside this file (not read from config.toml)
    #[serde(skip)]
    pub opacity: OpacityConf,
    /// Settings → Windows → App rules: apps.toml beside this file (not read from config.toml)
    #[serde(skip)]
    pub apps: AppsConf,
    /// Settings → Workspaces: layouts.toml beside this file (not read from config.toml)
    #[serde(skip)]
    pub layouts: LayoutsConf,
    /// each screen's settings, by its name
    pub output: BTreeMap<String, OutputConf>,
    /// Monolith's keys (monolith.toml beside config.toml, made by Monolith at each login): over
    /// Bedrock's own, under yours
    #[serde(skip)]
    pub monolith_keys: BTreeMap<String, String>,
    /// input.toml as last read well (Settings → Input): what a reload goes on using when the
    /// file is there but can't be read (#1007)
    #[serde(skip)]
    input_saved: InputSaved,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct KeysOnly {
    keybinds: BTreeMap<String, String>,
}

/// a folder named by the environment, as XDG reads it: a value that's empty or not a whole path
/// (from the root) counts as not set
fn env_dir(value: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    value.map(std::path::PathBuf::from).filter(|p| p.is_absolute())
}

fn xdg_home_of(xdg: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>, under_home: &str) -> Option<std::path::PathBuf> {
    env_dir(xdg).or_else(|| env_dir(home).map(|h| h.join(under_home)))
}

/// one of the user's own folders: `var` (XDG_CONFIG_HOME, XDG_STATE_HOME, XDG_DATA_HOME), else its
/// usual place under the home folder (".config", ".local/state", ".local/share"). An
/// XDG_CONFIG_HOME set but empty gave "bedrock/config.toml" under whatever folder Bedrock was
/// started from, while Monolith wrote its settings to ~/.config (#1004)
pub fn xdg_home(var: &str, under_home: &str) -> Option<std::path::PathBuf> {
    xdg_home_of(std::env::var_os(var), std::env::var_os("HOME"), under_home)
}

/// Monolith's own settings file. The shell keeps it under ~/.config whatever XDG_CONFIG_HOME
/// says, so it's looked for there: with XDG_CONFIG_HOME set to another folder Bedrock looked in
/// that one, and never saw Desktop mode or Roundness (#1004)
pub fn monolith_settings() -> Option<std::path::PathBuf> {
    monolith_settings_of(std::env::var_os("HOME"))
}
fn monolith_settings_of(home: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    env_dir(home).map(|h| h.join(".config/monolith/next.json"))
}

/// Strata is the window apps open and save files in (Settings → Files): GTK 3 apps only ask for it
/// when told to, and opened GTK's own instead (Lab Music, every Tauri app). Read at each start of a
/// program, as it can be switched on and off meanwhile
pub fn strata_picks() -> bool {
    let Some(d) = xdg_home("XDG_CONFIG_HOME", ".config").map(|d| d.join("xdg-desktop-portal")) else { return false };
    ["bedrock-portals.conf", "portals.conf"].iter().find_map(|f| std::fs::read_to_string(d.join(f)).ok()).is_some_and(|t| strata_picks_in(&t))
}
fn strata_picks_in(text: &str) -> bool {
    text.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| k.trim() == "org.freedesktop.impl.portal.FileChooser")
        .last().is_some_and(|(_, v)| v.split(';').next().map(str::trim) == Some("strata"))
}

/// Settings → Animations → No animations (theme.still in Monolith's settings): windows and
/// workspaces go straight to where they end. What animations.toml says is kept for when it's off
pub fn monolith_still() -> bool {
    monolith_settings().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| still_in(&t))
}
fn still_in(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v["theme"]["still"].as_bool() == Some(true))
}

pub fn path() -> std::path::PathBuf {
    let base = xdg_home("XDG_CONFIG_HOME", ".config").unwrap_or_else(|| "/tmp".into());
    base.join("bedrock/config.toml")
}

/// one settings file as it is now: None when it isn't there; Err (the file, and why) when it's
/// there but can't be read or understood
fn read_toml<T: serde::de::DeserializeOwned>(f: &std::path::Path) -> Result<Option<T>, String> {
    match std::fs::read_to_string(f) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", f.display())),
        Ok(text) => toml::from_str(&text).map(Some).map_err(|e| format!("{}: {e}", f.display())),
    }
}

/// the settings put together from config.toml (`p`) and the files beside it, each read once: the
/// text that was checked is the text that's used. They were checked, then opened again to be
/// used, and a save in between gave the defaults after all (#1006).
/// `live`: the settings in use (a reload). Then config.toml or monolith.toml there but unreadable
/// is an error and nothing changes (#352), and outputs.toml, input.toml or animations.toml there
/// but unreadable goes on as that file was last read, and is named in the list given back. They
/// were taken as not there: a half-written one put the pointer's speed, the keyboard's languages
/// or the animations back to the defaults at any reload (#1007).
/// None (the start): an unreadable file is as if not there, and named
fn assemble(p: &std::path::Path, live: Option<&Config>) -> Result<(Config, Vec<String>), String> {
    let mut bad = Vec::new();
    let mut c: Config = match read_toml(p) {
        Ok(c) => c.unwrap_or_default(),
        Err(e) if live.is_some() => return Err(e),
        Err(e) => {
            bad.push(e);
            Config::default()
        }
    };
    c.monolith_keys = match read_toml::<KeysOnly>(&p.with_file_name("monolith.toml")) {
        Ok(k) => k.unwrap_or_default().keybinds,
        Err(e) if live.is_some() => return Err(e),
        Err(e) => {
            bad.push(e);
            BTreeMap::new()
        }
    };
    // (screens set in Settings → Displays or another screen tool: outputs.toml, over the
    // [output.NAME] tables here, since they were set later)
    match read_toml::<BTreeMap<String, OutputConf>>(&p.with_file_name("outputs.toml")) {
        Ok(o) => c.output.extend(o.unwrap_or_default()),
        Err(e) => {
            bad.push(e);
            if let Some(l) = live {
                c.output = l.output.clone();
            }
        }
    }
    // (the mouse and touchpad as set in Settings → Input: input.toml, over config.toml's
    // [input.mouse] / [input.touchpad], as outputs.toml is for the screens)
    let saved: InputSaved = match read_toml(&p.with_file_name("input.toml")) {
        Ok(i) => i.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.input_saved.clone()).unwrap_or_default()
        }
    };
    for (mine, s) in [(&mut c.input.mouse, &saved.mouse), (&mut c.input.touchpad, &saved.touchpad)] {
        if s.accel_profile.is_some() { mine.accel_profile = s.accel_profile.clone(); }
        if s.speed.is_some() { mine.speed = s.speed; }
        if s.natural_scroll.is_some() { mine.natural_scroll = s.natural_scroll; }
        if s.tap.is_some() { mine.tap = s.tap; }
        if s.disable_while_typing.is_some() { mine.disable_while_typing = s.disable_while_typing; }
        if s.left_handed.is_some() { mine.left_handed = s.left_handed; }
    }
    // (the keyboard's languages and switch keys: Monolith couldn't keep them on Bedrock (#13))
    if let Some(l) = saved.keyboard.layout.clone().filter(|l| !l.trim().is_empty()) { c.input.layout = Some(l); }
    if let Some(o) = saved.keyboard.options.clone() { c.input.options = Some(o); }
    c.input_saved = saved;
    // (the window animations as set in Settings → Animations: animations.toml)
    c.animations = match read_toml(&p.with_file_name("animations.toml")) {
        Ok(a) => a.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.animations.clone()).unwrap_or_default()
        }
    };
    // (a layout for each workspace: layouts.toml)
    c.layouts = match read_toml(&p.with_file_name("layouts.toml")) {
        Ok(l) => l.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.layouts.clone()).unwrap_or_default()
        }
    };
    // (gaps, borders and corners as set in Settings → Windows, or by a theme: look.toml, over [look])
    c.look_saved = match read_toml(&p.with_file_name("look.toml")) {
        Ok(l) => l.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.look_saved.clone()).unwrap_or_default()
        }
    };
    // (how solid windows are: opacity.toml)
    c.opacity = match read_toml(&p.with_file_name("opacity.toml")) {
        Ok(o) => o.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.opacity.clone()).unwrap_or_default()
        }
    };
    // (where apps' windows open: apps.toml)
    c.apps = match read_toml(&p.with_file_name("apps.toml")) {
        Ok(o) => o.unwrap_or_default(),
        Err(e) => {
            bad.push(e);
            live.map(|l| l.apps.clone()).unwrap_or_default()
        }
    };
    let l = c.look_saved.clone();
    if let Some(x) = l.gap_in { c.look.gap_in = x; }
    if let Some(x) = l.gap_out { c.look.gap_out = x; }
    if let Some(x) = l.border { c.look.border = x; }
    if let Some(x) = l.border_active { c.look.border_active = x; }
    if let Some(x) = l.border_inactive { c.look.border_inactive = x; }
    if let Some(x) = l.corner_radius { c.look.corner_radius = x; }
    if l.cursor_theme.is_some() { c.look.cursor_theme = l.cursor_theme; }
    if l.cursor_size.is_some() { c.look.cursor_size = l.cursor_size; }
    if let Some(x) = l.cursor_hide_ms { c.look.cursor_hide_ms = x; }
    if let Some(x) = l.x11_real { c.look.x11_real = x != 0; }
    Ok((c, bad))
}

/// the settings read again (reload-config), or why they can't be: config.toml or Monolith's keys
/// (monolith.toml) there but unreadable or half-written. Defaults took their place, and a reload
/// in the middle of a save took every shortcut and setting away (#352). With them, the other
/// files that are there but unreadable: `live`'s part from each is in the settings given back
pub fn load_checked(live: &Config) -> Result<(Config, Vec<String>), String> {
    assemble(&path(), Some(live))
}

/// the settings files read at the start (their mistakes said in the log, and a file with one
/// left out)
pub fn load() -> Config {
    let (c, bad) = assemble(&path(), None).unwrap_or_default();
    for b in bad {
        tracing::warn!("{b}; this file is left out");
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

/// a settings file written beside itself and put in its place whole; a link into a dotfiles folder
/// stays one, when a file can be put where it points (not in the Nix store)
pub fn swap_in(p: &std::path::Path, text: &str) -> std::io::Result<()> {
    let real = p.canonicalize().ok().filter(|r| p.is_symlink() && r.is_file());
    let write = |p: &std::path::Path| {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let new = p.with_extension("toml.new");
        std::fs::write(&new, text).and_then(|_| std::fs::rename(&new, p)).inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
    };
    match real {
        Some(r) => write(&r).or_else(|_| write(p)),
        None => write(p),
    }
}

/// (Err: not kept, and why; it was only said in the log, and the change taken as kept (#111))
pub fn save_outputs(o: &BTreeMap<String, OutputConf>) -> Result<(), String> {
    let p = outputs_path();
    let head = "# The screens as set in Monolith's Settings → Displays (or another screen tool).\n# Read over config.toml's [output.NAME] tables. Delete a table to go back to those.\n\n";
    let t = toml::to_string(o).map_err(|e| format!("outputs.toml: {e}"))?;
    swap_in(&p, &format!("{head}{t}")).map_err(|e| format!("couldn't write {}: {e}", p.display()))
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

/// the wheel's four ways, as keys of their own past every keysym there is
const WHEEL: [&str; 4] = ["wheelup", "wheeldown", "wheelleft", "wheelright"];
const WHEEL_SYM: u32 = 0xffff_0000;
/// a mouse's other buttons as a key (#85), in niri's and Umbriel's words; the ones after those by
/// their number (a mouse for games has up to 16)
const BUTTONS: [&str; 14] = [
    "mousemiddle", "mouseback", "mouseforward", "mouse6", "mouse7", "mouse8", "mouse9", "mouse10", "mouse11", "mouse12", "mouse13", "mouse14", "mouse15",
    "mouse16",
];
const BUTTON_SYM: u32 = 0xffff_0010;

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
        // (the wheel, in niri's words or Umbriel's: with Super, Ctrl or Alt only, it's every app's)
        if let Some(i) = WHEEL.iter().position(|w| name.to_ascii_lowercase().replace("scroll", "") == *w) {
            c.sym = WHEEL_SYM + i as u32;
            return (c.logo || c.ctrl || c.alt).then_some(c);
        }
        // (a mouse's other buttons; the middle one alone is every app's)
        if let Some(i) = BUTTONS.iter().position(|b| name.eq_ignore_ascii_case(b)) {
            c.sym = BUTTON_SYM + i as u32;
            return (i > 0 || c.logo || c.ctrl || c.alt).then_some(c);
        }
        let sym = xkb::keysym_from_name(&name, xkb::KEYSYM_CASE_INSENSITIVE);
        if sym.raw() == 0 {
            return None;
        }
        c.sym = lower(sym.raw());
        Some(c)
    }

    pub fn is_wheel(&self) -> bool {
        (WHEEL_SYM..WHEEL_SYM + 4).contains(&self.sym)
    }

    /// a mouse button pressed with these held (its evdev code); None: the left and right ones
    pub fn button(m: &ModifiersState, code: u32) -> Option<Combo> {
        let i = match code { 0x112..=0x11f => code - 0x112, _ => return None };
        Some(Combo { logo: m.logo, shift: m.shift, ctrl: m.ctrl, alt: m.alt, sym: BUTTON_SYM + i })
    }

    /// the back or forward button a mouse's 6th and 7th are on some mice (Linux calls those two
    /// forward and back as well): what they do with no shortcut of their own
    pub fn button_else(m: &ModifiersState, code: u32) -> Option<Combo> {
        match code { 0x115 => Combo::button(m, 0x114), 0x116 => Combo::button(m, 0x113), _ => None }
    }

    /// the wheel turned that way (0 up, 1 down, 2 left, 3 right) with these held
    pub fn wheel(m: &ModifiersState, way: u32) -> Combo {
        Combo { logo: m.logo, shift: m.shift, ctrl: m.ctrl, alt: m.alt, sym: WHEEL_SYM + way }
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

/// those, with the terminal set (else one that's installed), and an app launcher on Super+D where
/// one is installed and Monolith's own isn't there
fn own_binds(c: &Config) -> Vec<(String, String)> {
    let mut all = default_binds(&crate::first::terminal(c));
    if let Some(l) = crate::first::launcher(c) {
        all.push(("Super+D".into(), format!("spawn {l}")));
    }
    all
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
    let mut all = own_binds(c);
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
    let mut all = own_binds(c);
    for (k, a) in c.monolith_keys.iter().chain(c.keybinds.iter()) {
        if is_tap_key(k) {
            continue;
        }
        let Some(combo) = Combo::parse(k) else {
            tracing::warn!("keybinds: can't read the key {k:?}");
            continue;
        };
        all.retain(|(dk, _)| Combo::parse(dk) != Some(combo));
        // (the wheel's "none" is kept: what Bedrock does with Super and the wheel by itself is off)
        if a.trim() != "none" || combo.is_wheel() {
            all.push((k.clone(), a.clone()));
        }
    }
    all.into_iter().filter_map(|(k, a)| Some((Combo::parse(&k)?, a))).collect()
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bedrock-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn strata_is_asked_only_when_its_first() {
        let k = "org.freedesktop.impl.portal.FileChooser";
        assert!(strata_picks_in(&format!("[preferred]\ndefault=gtk\n{k}=strata;gtk;\n")));
        assert!(!strata_picks_in(&format!("[preferred]\n{k}=gtk;strata\n")));
        assert!(!strata_picks_in(&format!("# before Strata: {k}=strata\n{k}=gtk\n")));
        assert!(!strata_picks_in(&format!("{k}=strata\n{k}=kde\n")), "the last one counts");
        assert!(!strata_picks_in("default=strata"));
    }

    #[test]
    fn settings_are_read_again_only_when_written() {
        let d = dir("json");
        let f = d.join("next.json");
        // (not there: said so each time, nothing kept)
        assert!(matches!(json_of(&f), Read::Missing));
        std::fs::write(&f, r#"{"theme":{"radius":11}}"#).unwrap();
        let Read::Text(Some(a)) = json_of(&f) else { panic!("not read") };
        assert_eq!(a["theme"]["radius"], 11);
        // (untouched: the very same one, not read again)
        let Read::Text(Some(b)) = json_of(&f) else { panic!("not read") };
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        // (put in place anew as the shell does it, as long as before: seen at once)
        let t = d.join("next.json.tmp");
        std::fs::write(&t, r#"{"theme":{"radius":12}}"#).unwrap();
        std::fs::rename(&t, &f).unwrap();
        let Read::Text(Some(c)) = json_of(&f) else { panic!("not read") };
        assert_eq!(c["theme"]["radius"], 12);
        // (written over where it is, longer: seen too)
        std::fs::write(&f, r#"{"theme":{"radius":13.5}}"#).unwrap();
        let Read::Text(Some(e)) = json_of(&f) else { panic!("not read") };
        assert_eq!(e["theme"]["radius"], 13.5);
        // (broken: said so, and good again when it is)
        std::fs::write(&f, "{ half").unwrap();
        assert!(matches!(json_of(&f), Read::Text(None)));
        std::fs::write(&f, r#"{"theme":{"radius":2}}"#).unwrap();
        assert!(matches!(json_of(&f), Read::Text(Some(v)) if v["theme"]["radius"] == 2));
        std::fs::remove_file(&f).unwrap();
        assert!(matches!(json_of(&f), Read::Missing));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_styles_list_is_kept_till_its_file_changes() {
        let d = dir("styles");
        let (none, f) = (d.join("none/styles.js"), d.join("styles.js"));
        assert!(style_list(&f).is_none());
        std::fs::write(&f, r#"var list = [{"id":"material","radiusScale":1.8},{"id":"concrete","square":true}];"#).unwrap();
        let a = style_list(&f).expect("a list");
        assert_eq!(a.len(), 2);
        // (a folder without the file looked in first, as every second: the one kept stays)
        assert!(style_list(&none).is_none());
        assert!(std::sync::Arc::ptr_eq(&a, &style_list(&f).unwrap()));
        std::fs::write(&f, r#"var list = [{"id":"material","radiusScale":2.5}];"#).unwrap();
        assert_eq!(style_list(&f).unwrap()[0]["radiusScale"], 2.5);
        // (cut short: no list, and never a panic)
        std::fs::write(&f, "] var list = [").unwrap();
        assert!(style_list(&f).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_scanout_words() {
        assert_eq!(planes_of("any"), Some(1));
        assert_eq!(planes_of(" Same "), Some(3));
        assert_eq!(planes_of("off"), Some(0));
        assert_eq!(planes_of("all"), Some(2));
        assert_eq!(planes_of("sometimes"), None);
        let c: Config = toml::from_str("[general]\ndirect_scanout = \"same\"\n").unwrap();
        assert_eq!(c.general.direct_scanout.as_deref().and_then(planes_of), Some(3));
        let c: Config = toml::from_str("").unwrap();
        assert!(c.general.direct_scanout.is_none());
    }

    #[test]
    fn a_linked_settings_file_stays_a_link() {
        let d = std::env::temp_dir().join(format!("bedrock-link-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dots")).unwrap();
        let (real, link) = (d.join("dots/outputs.toml"), d.join("outputs.toml"));
        std::fs::write(&real, "old").unwrap();
        std::os::unix::fs::symlink("dots/outputs.toml", &link).unwrap();
        swap_in(&link, "new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        // (one that points nowhere is replaced)
        std::fs::remove_file(&real).unwrap();
        swap_in(&link, "again").unwrap();
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "again");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_layout_for_each_workspace() {
        use crate::layout::Mode;
        // (as Settings writes it, and as Bedrock keeps it itself)
        let c: LayoutsConf = toml::from_str("on = true\n\n[workspaces]\n1 = \"tiling\"\n3 = \"canvas\"\n10 = \"scrolling\"\n11 = \"tiling\"\n4 = \"odd\"\n").unwrap();
        let e = c.each();
        assert_eq!((e[0], e[1], e[2], e[3], e[9]), (Some(Mode::Hypr), None, Some(Mode::Drift), None, Some(Mode::Tiling)));
        let back: LayoutsConf = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.each(), e);
        // (off: every one as the rest)
        let off = LayoutsConf { on: false, ..c };
        assert!(off.each().iter().all(|m| m.is_none()));
        // (what couldn't be written is said, and a file with a mistake in it stays (#1272))
        let d = std::env::temp_dir().join(format!("bedrock-layouts-{}", std::process::id()));
        std::fs::create_dir_all(d.join("layouts.toml.new")).unwrap();
        let p = d.join("layouts.toml");
        assert!(off.save_in(&p).is_err() && !p.exists());
        std::fs::remove_dir(d.join("layouts.toml.new")).unwrap();
        off.save_in(&p).unwrap();
        assert_eq!(read_toml::<LayoutsConf>(&p).unwrap().unwrap(), off);
        std::fs::write(&p, "on = tru").unwrap();
        assert!(off.save_in(&p).is_err() && std::fs::read_to_string(&p).unwrap() == "on = tru");
        std::fs::remove_dir_all(&d).unwrap();
        let none: LayoutsConf = toml::from_str("").unwrap();
        assert!(!none.on && none.each().iter().all(|m| m.is_none()));
    }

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
    fn a_mouse_button_is_a_key_too() {
        let none = ModifiersState::default();
        assert_eq!(Combo::parse("MouseBack"), Combo::button(&none, 0x113));
        assert_eq!(Combo::parse("MouseForward"), Combo::button(&none, 0x114));
        assert_eq!(Combo::parse("Super+MouseMiddle"), Combo::button(&ModifiersState { logo: true, ..none }, 0x112));
        // (the middle one alone is every app's; the left and right ones never are a key)
        assert!(Combo::parse("MouseMiddle").is_none() && Combo::button(&none, 0x110).is_none());
        assert!(!Combo::parse("MouseBack").unwrap().is_wheel());
        // (a mouse with more of them: each its own)
        for n in 6..=16 {
            assert_eq!(Combo::parse(&format!("Mouse{n}")), Combo::button(&none, 271 + n), "{n}");
            assert!(!Combo::parse(&format!("Mouse{n}")).unwrap().is_wheel());
        }
        assert!(Combo::parse("Mouse17").is_none() && Combo::parse("Mouse5").is_none() && Combo::button(&none, 0x120).is_none());
        assert_eq!(Combo::button_else(&none, 0x115), Combo::parse("MouseForward"));
        assert_eq!(Combo::button_else(&none, 0x116), Combo::parse("MouseBack"));
        assert!(Combo::button_else(&none, 0x117).is_none());
    }

    #[test]
    fn the_wheel_is_a_key_too() {
        let m = |f: fn(&mut ModifiersState)| { let mut m = ModifiersState::default(); f(&mut m); m };
        let c = Combo::parse("Super+Ctrl+WheelScrollUp").unwrap();
        assert_eq!(c, Combo::wheel(&m(|m| { m.logo = true; m.ctrl = true; }), 0));
        assert_eq!(Combo::parse("Mod+WheelDown").unwrap(), Combo::wheel(&m(|m| m.logo = true), 1));
        // (alone, or with Shift: every app's scrolling)
        assert!(Combo::parse("WheelScrollUp").is_none() && Combo::parse("Shift+WheelScrollUp").is_none());
        let mut conf = Config::default();
        conf.monolith_keys.insert("Super+WheelScrollDown".into(), "none".into());
        assert!(binds(&conf).iter().any(|(c, a)| c.is_wheel() && a == "none"));
        assert!(!binds_text(&conf).iter().any(|(k, _)| k.contains("Wheel")));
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

    /// a screen's variable refresh rate as it's written: off unless it says otherwise, and a word
    /// nobody knows is off, not an error that takes the whole file with it
    #[test]
    fn a_screens_variable_refresh_rate() {
        let c: std::collections::BTreeMap<String, OutputConf> = toml::from_str("[DP-1]\nvrr = \"fullscreen\"\n[DP-2]\nscale = 1.0\n[DP-3]\nvrr = \"On\"\n[DP-4]\nvrr = \"sometimes\"\n").unwrap();
        assert_eq!(c["DP-1"].vrr_mode(), Vrr::Fullscreen);
        assert_eq!(c["DP-2"].vrr_mode(), Vrr::Off);
        assert_eq!(c["DP-3"].vrr_mode(), Vrr::On);
        assert_eq!(c["DP-4"].vrr_mode(), Vrr::Off);
        for v in [Vrr::Off, Vrr::Fullscreen, Vrr::On] {
            assert_eq!(Vrr::from_name(v.name()), Some(v));
        }
        assert_eq!(Vrr::from_name("maybe"), None);
    }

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

    /// "sensitivity" is read as the speed, and a file with both is read whole, `speed` taken: it
    /// was refused whole, the keyboard's languages with it (#1008)
    #[test]
    fn speed_and_sensitivity_together_are_read() {
        let old: InputSaved = toml::from_str("[mouse]\nsensitivity = 0.4\n").unwrap();
        assert_eq!(old.mouse.speed, Some(0.4));
        let both = "[mouse]\nsensitivity = 0.4\nspeed = -0.25\naccel_profile = \"flat\"\n\n[keyboard]\nlayout = \"us,gr\"\n";
        let i: InputSaved = toml::from_str(both).unwrap();
        assert_eq!(i.mouse.speed, Some(-0.25));
        assert_eq!(i.mouse.accel_profile.as_deref(), Some("flat"));
        assert_eq!(i.keyboard.layout.as_deref(), Some("us,gr"));
        let c: Config = toml::from_str("[input.touchpad]\nspeed = 0.1\nsensitivity = 0.9\ntap = true\n").unwrap();
        assert_eq!((c.input.touchpad.speed, c.input.touchpad.tap), (Some(0.1), Some(true)));
        assert_eq!(c.input.mouse.speed, None);
    }
}

#[cfg(test)]
mod files_tests {
    use super::*;

    /// a scratch settings folder of this test's own; config.toml's place in it
    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bedrock-config-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("config.toml")
    }

    fn done(p: &std::path::Path) {
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    /// XDG_CONFIG_HOME set but empty, or not a whole path, is as if not set: the folder under the
    /// home folder, the same one Monolith writes to (#1004)
    #[test]
    fn an_empty_or_relative_folder_counts_as_not_set() {
        let os = |s: &str| Some(std::ffi::OsString::from(s));
        let usual = Some(std::path::PathBuf::from("/home/someone/.config"));
        assert_eq!(xdg_home_of(os(""), os("/home/someone"), ".config"), usual);
        assert_eq!(xdg_home_of(os("settings"), os("/home/someone"), ".config"), usual);
        assert_eq!(xdg_home_of(None, os("/home/someone"), ".config"), usual);
        assert_eq!(xdg_home_of(os("/elsewhere"), os("/home/someone"), ".config"), Some("/elsewhere".into()));
        assert_eq!(xdg_home_of(os(""), os(""), ".config"), None);
        assert_eq!(xdg_home_of(None, None, ".local/state"), None);
    }

    /// Monolith's settings are looked for where the shell keeps them, under the home folder
    /// (XDG_CONFIG_HOME has no say in it) (#1004)
    #[test]
    fn monoliths_settings_are_found_under_the_home_folder() {
        let os = |s: &str| Some(std::ffi::OsString::from(s));
        assert_eq!(monolith_settings_of(os("/home/someone")), Some("/home/someone/.config/monolith/next.json".into()));
        assert_eq!(monolith_settings_of(os("")), None);
        assert_eq!(monolith_settings_of(None), None);
    }

    /// No animations is read from Monolith's own settings; anything unreadable is "no"
    #[test]
    fn no_animations_is_monoliths_own_setting() {
        assert!(still_in(r#"{"theme": {"still": true, "animations": true}}"#));
        assert!(!still_in(r#"{"theme": {"still": false, "animations": false}}"#));
        assert!(!still_in(r#"{"theme": "#) && !still_in(""));
    }

    /// input.toml, animations.toml or outputs.toml there but unreadable at a reload: what each
    /// last gave goes on, and the file is named. Gone, its settings are gone too (#1007)
    #[test]
    fn a_broken_file_keeps_its_settings_in_use() {
        let p = scratch("broken");
        let f = |n: &str| p.with_file_name(n);
        std::fs::write(&p, "[input]\nvariant = \"dvorak\"\n[input.mouse]\nspeed = 0.1\nnatural_scroll = true\n").unwrap();
        std::fs::write(f("input.toml"), "[mouse]\nspeed = 0.35\naccel_profile = \"adaptive\"\n[touchpad]\nspeed = -0.2\ntap = false\nnatural_scroll = true\n[keyboard]\nlayout = \"us,gr\"\noptions = \"grp:alt_shift_toggle\"\n").unwrap();
        std::fs::write(f("animations.toml"), "open_ms = 180\nmove_ease = \"spring 0.6\"\n").unwrap();
        std::fs::write(f("outputs.toml"), "[DP-1]\nscale = 2.0\n").unwrap();
        let (live, bad) = assemble(&p, None).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!((live.input.mouse.speed, live.input.touchpad.speed), (Some(0.35), Some(-0.2)));
        // (the touchpad's switches in Settings: they were hidden on Bedrock, and not read)
        let t = &live.input.touchpad;
        assert_eq!((t.tap, t.natural_scroll, t.disable_while_typing, live.input.mouse.natural_scroll), (Some(false), Some(true), None, Some(true)));
        assert_eq!(live.output["DP-1"].scale, Some(2.0));

        // (each cut off in the middle of a line, as a save that was interrupted leaves it)
        std::fs::write(f("input.toml"), "[mouse]\nspeed = 0.").unwrap();
        std::fs::write(f("animations.toml"), "open_ms = ").unwrap();
        std::fs::write(f("outputs.toml"), "[DP-1\n").unwrap();
        // (and config.toml changed meanwhile: that still comes through)
        std::fs::write(&p, "[input]\nvariant = \"colemak\"\n[input.mouse]\nspeed = 0.1\n").unwrap();
        let (c, bad) = assemble(&p, Some(&live)).unwrap();
        assert_eq!(bad.len(), 3, "{bad:?}");
        for n in ["input.toml", "animations.toml", "outputs.toml"] {
            assert!(bad.iter().any(|b| b.contains(n)), "{n} isn't named in {bad:?}");
        }
        assert_eq!((c.input.mouse.speed, c.input.touchpad.speed), (Some(0.35), Some(-0.2)));
        assert_eq!(c.input.mouse.accel_profile.as_deref(), Some("adaptive"));
        assert_eq!((c.input.layout.as_deref(), c.input.options.as_deref()), (Some("us,gr"), Some("grp:alt_shift_toggle")));
        assert_eq!(c.input.variant.as_deref(), Some("colemak"));
        assert_eq!(c.input.mouse.natural_scroll, None);
        assert_eq!((c.animations.open_ms, c.animations.move_ease.as_deref()), (Some(180), Some("spring 0.6")));
        assert_eq!(c.output["DP-1"].scale, Some(2.0));
        // (still broken at the reload after: still what was last read well)
        let (again, bad) = assemble(&p, Some(&c)).unwrap();
        assert_eq!((again.input.mouse.speed, again.animations.open_ms, bad.len()), (Some(0.35), Some(180), 3));

        // (there but not a file to read: the same as broken, not the same as gone)
        std::fs::remove_file(f("input.toml")).unwrap();
        std::fs::create_dir(f("input.toml")).unwrap();
        let (c, bad) = assemble(&p, Some(&live)).unwrap();
        assert_eq!(c.input.mouse.speed, Some(0.35));
        assert!(bad.iter().any(|b| b.contains("input.toml")));

        // (taken away: config.toml's own again, and nothing to say)
        std::fs::remove_dir(f("input.toml")).unwrap();
        std::fs::remove_file(f("animations.toml")).unwrap();
        std::fs::remove_file(f("outputs.toml")).unwrap();
        let (c, bad) = assemble(&p, Some(&live)).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!((c.input.mouse.speed, c.input.touchpad.speed, c.input.layout.clone()), (Some(0.1), None, None));
        assert_eq!(c.animations.open_ms, None);
        assert!(c.output.is_empty());
        done(&p);
    }

    /// look.toml goes over config.toml's [look], a part it doesn't have stays config.toml's, and
    /// one that can't be read leaves the windows as they are
    #[test]
    fn look_toml_goes_over_config_toml() {
        let p = scratch("look");
        std::fs::write(&p, "[look]\ngap_in = 3\nborder = 5\n").unwrap();
        let f = p.with_file_name("look.toml");
        std::fs::write(&f, "gap_in = 12\ngap_out = 20\nborder_active = \"#ff0000\"\ncorner_radius = \"monolith\"\n").unwrap();
        let (live, bad) = assemble(&p, None).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!((live.look.gap_in, live.look.gap_out, live.look.border, live.look.border_active.as_str()), (12, 20, 5, "#ff0000"));
        assert_eq!(live.look.corner_radius.fixed(), None);
        // (the pointer: the login's until one is picked in Settings → Appearance → Cursor)
        assert_eq!((live.look.cursor_theme.as_deref(), live.look.cursor_size, live.look.cursor_hide_ms), (None, None, 0));
        std::fs::write(&f, "gap_in = 12\ncursor_theme = \"Some Theme (Big)\"\ncursor_size = 32\ncursor_hide_ms = 3000\n").unwrap();
        let (live, _) = assemble(&p, Some(&live)).unwrap();
        assert_eq!((live.look.cursor_theme.as_deref(), live.look.cursor_size, live.look.cursor_hide_ms), (Some("Some Theme (Big)"), Some(32), 3000));
        std::fs::write(&f, "gap_in = ").unwrap();
        let (c, bad) = assemble(&p, Some(&live)).unwrap();
        assert_eq!((c.look.gap_in, bad.len()), (12, 1));
        std::fs::remove_file(&f).unwrap();
        assert_eq!(assemble(&p, Some(&live)).unwrap().0.look.gap_in, 3);
        done(&p);
    }

    /// opacity.toml (Settings → Windows): an app's own over everyone's, never under a tenth, Settings'
    /// own window always solid, and a file that can't be read leaves the windows as they are (#97)
    #[test]
    fn opacity_toml_and_an_apps_own() {
        let p = scratch("opacity");
        assert_eq!(assemble(&p, None).unwrap().0.opacity.of("kitty", false), 1.0);
        let f = p.with_file_name("opacity.toml");
        std::fs::write(&f, "focused = 0.95\nunfocused = 0.85\n[apps]\n\"chromium\" = 1.0\n\"org.kde.kcalc\" = 0.02\n").unwrap();
        let (live, bad) = assemble(&p, None).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        let o = &live.opacity;
        assert_eq!((o.of("kitty", true), o.of("kitty", false)), (0.95, 0.85));
        assert_eq!((o.of("Chromium", true), o.of("chromium", false)), (1.0, 1.0));
        assert_eq!((o.of("org.kde.kcalc", false), o.of("monolith-settings", false)), (0.1, 1.0));
        std::fs::write(&f, "focused = ").unwrap();
        let (c, bad) = assemble(&p, Some(&live)).unwrap();
        assert_eq!((c.opacity.of("kitty", false), bad.len()), (0.85, 1));
        std::fs::remove_file(&f).unwrap();
        assert_eq!(assemble(&p, Some(&live)).unwrap().0.opacity.of("kitty", false), 1.0);
        done(&p);
    }

    /// config.toml or monolith.toml unreadable at a reload: nothing changes, and why is said
    /// (#352). At the start there's nothing to keep: the file is left out and named
    #[test]
    fn a_broken_main_file_stops_the_reload() {
        let p = scratch("main");
        std::fs::write(&p, "[keybinds]\n\"Super+T\" = \"spawn foot\"\n").unwrap();
        std::fs::write(p.with_file_name("monolith.toml"), "[keybinds]\n\"Super+S\" = \"spawn monolith msg toggle settings\"\n").unwrap();
        let (live, bad) = assemble(&p, None).unwrap();
        assert!(bad.is_empty());
        assert_eq!((live.keybinds.len(), live.monolith_keys.len()), (1, 1));

        std::fs::write(p.with_file_name("monolith.toml"), "[keybinds]\n\"Super+S\" = \"spawn mono").unwrap();
        let e = assemble(&p, Some(&live)).unwrap_err();
        assert!(e.contains("monolith.toml"), "{e}");
        let (start, bad) = assemble(&p, None).unwrap();
        assert_eq!((start.keybinds.len(), start.monolith_keys.len(), bad.len()), (1, 0, 1));

        std::fs::write(&p, "[keybinds\n").unwrap();
        let e = assemble(&p, Some(&live)).unwrap_err();
        assert!(e.contains("config.toml"), "{e}");
        done(&p);
    }

    /// a layout the keyboard refused isn't written down as the one in use: the same settings
    /// read again still differ from it, so the reload tries once more (#1005)
    #[test]
    fn a_refused_layout_is_tried_again() {
        let in_use: Config = toml::from_str("[input]\nlayout = \"us\"\n").unwrap();
        let asked = "[input]\nlayout = \"us,zz\"\noptions = \"grp:alt_shift_toggle\"\n";
        let mut new: Config = toml::from_str(asked).unwrap();
        assert!(new.input.keyboard() != in_use.input.keyboard());
        // (refused)
        new.input.keep_keyboard(&in_use.input);
        assert_eq!(new.input.layout.as_deref(), Some("us"));
        assert_eq!(new.input.options, None);
        let next: Config = toml::from_str(asked).unwrap();
        assert!(next.input.keyboard() != new.input.keyboard(), "the reload after would find nothing to do");
    }
}
