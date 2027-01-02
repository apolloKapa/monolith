//! Settings, native: the Quickshell shell's Settings (hub/settings) drawn here. The sections down
//! the left (a section with several pages unfolds them), the page on the right: a header with
//! where you are, then a card per setting (its icon, name, what it does, and a switch, a number,
//! a choice or a text box). The pages are data (prefs_data.rs, generated from the QML), plus the
//! rows ported by hand below; what a page still has only in the old Settings is one row at its
//! end ("More of this page") until it's ported. A search finds any row on any page.

use std::sync::{Mutex, OnceLock};
use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: u32 = 1160;
pub const H: u32 = 875;
/// the narrowest it can be made (resize.rs): its page still reads, whichever way it's laid out
pub fn least(p: &mut crate::draw::Painter) -> u32 {
    let v = load();
    let look = crate::prefrail::look(&v);
    let w = match look {
        "islands" => crate::prefisl::least(p).max(760.0),
        x => crate::preflooks::named(x).map_or(SIDE + 24.0 + 560.0, crate::preflooks::least),
    };
    (w.ceil() as u32).clamp(640, W)
}
pub const SIDE: f32 = 274.0;
const PAD: f32 = 10.0;

// ── the data's types ──

#[derive(Clone, Copy, Debug)]
pub enum Lit { B(bool), N(f64), S(&'static str), Null }

impl Lit {
    pub fn json(&self) -> Value { match self { Lit::B(b) => (*b).into(), Lit::N(n) => num(*n), Lit::S(s) => (*s).into(), Lit::Null => Value::Null } }
}

/// a whole number stays one in the settings file (30, not 30.0)
fn num(n: f64) -> Value { if n.fract() == 0.0 && n.abs() < 1e15 { (n as i64).into() } else { n.into() } }

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub enum Show { Always, Is(&'static str, Lit, Lit), Not(&'static str, Lit, Lit), All(&'static [Show]),
    /// only on niri; a value in niri's config there or not ("animations|off")
    Niri, NiriHas(&'static str), NiriLacks(&'static str),
    /// on Hyprland only
    Hypr,
    /// on mango only
    Mango,
    /// whatever the old page's rule was, worked out from the settings
    When(fn(&Value) -> bool) }

/// NixOS: its settings can live in the system's configuration (Copy as Nix)
fn on_nixos(_: &Value) -> bool { std::path::Path::new("/etc/NIXOS").exists() }

/// more than one graphics card in the computer
fn several_cards(_: &Value) -> bool { crate::gpu::several() }

/// Bedrock, Monolith's own compositor (it draws the title bars itself)
fn on_bedrock(_: &Value) -> bool { crate::umbriel::bedrock() }
/// Hyprland (its hyprbars plugin) or Bedrock: a double click on a title bar maximises
fn hypr_or_bedrock(_: &Value) -> bool { crate::hypr::here() || crate::umbriel::bedrock() }

/// a window border is one colour here (niri and Hyprland can fade it into another)
fn one_colour(_: &Value) -> bool { !crate::hypr::here() && !crate::niri_here() }

/// DriftWM takes no mouse button as a shortcut
fn not_drift(_: &Value) -> bool { !crate::drift::here() }

/// an app has a rule (Windows → App rules)
/// this computer has a battery of its own, and is warned about
fn own_battery(v: &Value) -> bool { v["notifications"]["battery"]["on"].as_bool() != Some(false) && (crate::wfaces::battery().present && crate::lowbatt::now().iter().any(|b| b.own)) }
fn some_app_rule(v: &Value) -> bool { v["windows"]["apps"].as_object().is_some_and(|o| !o.is_empty()) }

/// sway has no opacity of its own for windows not focused
fn not_sway(_: &Value) -> bool { !crate::sway::here() }

/// the two with the sun over them (Dark Aero has a switch of its own for its light)
fn aero_sun(v: &Value) -> bool { matches!(v["theme"]["style"].as_str(), Some("aero" | "aqua")) }
/// Frutiger, Aqua or Dark Aero (Aqua is Frutiger Aero under the sea, Dark in black glass: the same settings, and their own)
fn aero_like(v: &Value) -> bool { matches!(v["theme"]["style"].as_str(), Some("aero" | "aqua" | "darkaero")) }

#[derive(Clone, Copy, Debug)]
pub enum Ctl {
    Toggle,
    /// a number: stored ÷ `scale` is what's shown; `zero` names 0 ("Never")
    Number { from: f64, to: f64, step: f64, scale: f64, unit: &'static str, zero: &'static str },
    Choice(&'static [(Lit, &'static str)]),
    /// a choice whose options are read from the shell's data once ("styles", "palettes")
    DynChoice(&'static str),
    /// the same choice shown whole: a card for each under the row (the styles as little windows
    /// in their own colours and corners, the colour themes with their colours' dots)
    Gallery(&'static str),
    Field { placeholder: &'static str },
    /// a button: what it does is the shell's (`Act`)
    Button { label: &'static str, act: &'static str },
    /// several buttons side by side (each with its own `act`)
    Buttons(&'static [Btn]),
    /// a text box with a button after it that takes what's typed (Enter does too)
    FieldBtn { placeholder: &'static str, label: &'static str, icon: &'static str },
    /// a heading between groups of rows (its title alone)
    Head,
    /// a part of a page drawn by itself, with no row round it (barpage.rs: the bar's styles as
    /// cards, the modules' arrangement, a module's preview…)
    Custom(&'static str),
    /// words only (how to do something, from a keybind…)
    Info,
    /// the screens drawn where they sit (niri's layout), to drag about; Apply puts them there
    Arrange,
    /// several picked at once, as chips under the row ("stats", "captools", "scripts": multi_opts)
    Multi(&'static str),
    /// keys to press, one after the other (Keys on screen: "pad-add")
    Keybind,
    /// a keyboard shortcut with every key it has (keyspage.rs): click one to press others, × takes it
    /// away, + adds one; the row's key is "bind@<what it does>" (or "bind-add": a new one)
    Keys,
}

/// one of a row's buttons: its words (none: its icon alone), what it does; filled with the accent
/// (primary), or tinted with the danger colour under the pointer
#[derive(Clone, Copy, Debug)]
pub struct Btn { pub label: &'static str, pub icon: &'static str, pub act: &'static str, pub primary: bool, pub danger: bool }

#[derive(Clone, Copy, Debug)]
pub struct Row { pub page: &'static str, pub key: &'static str, pub def: Lit, pub icon: &'static str, pub title: &'static str, pub desc: &'static str, pub ctl: Ctl, pub show: Show }

pub struct Cat { pub id: &'static str, pub title: &'static str, pub icon: &'static str, pub desc: &'static str, pub gap: bool, pub tabs: &'static [(&'static str, &'static str, &'static str)] }

/// Desktop mode is on: its own switch, and Experimental features not switched off (a file from
/// before that switch has none: on). The one test for the taskbar, the start menu, the title bars
pub fn desk_on(v: &Value) -> bool { v["desktop"]["enabled"].as_bool() == Some(true) && v["experimental"]["enabled"].as_bool() != Some(false) }

/// Experimental features are on (Desktop mode's tab is only there then), as last read
static EXPERIMENTAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the sections and their pages as they are now: Desktop mode only with Experimental features on
/// (Updates & about), as hub/SettingsPage.qml had it
pub fn cats_now() -> &'static [Cat] {
    static PLAIN: OnceLock<Vec<Cat>> = OnceLock::new();
    static READ: std::sync::Once = std::sync::Once::new();
    READ.call_once(|| EXPERIMENTAL.store(load()["experimental"]["enabled"].as_bool() == Some(true), std::sync::atomic::Ordering::Relaxed));
    if EXPERIMENTAL.load(std::sync::atomic::Ordering::Relaxed) { return crate::prefs_data::CATS; }
    PLAIN.get_or_init(|| crate::prefs_data::CATS.iter().map(|c| {
        let tabs: &'static [(&'static str, &'static str, &'static str)] = if c.tabs.iter().any(|t| t.0 == "desktopmode") { Box::leak(c.tabs.iter().filter(|t| t.0 != "desktopmode").copied().collect::<Vec<_>>().into_boxed_slice()) } else { c.tabs };
        Cat { id: c.id, title: c.title, icon: c.icon, desc: c.desc, gap: c.gap, tabs }
    }).collect())
}


/// rows ported by hand: buttons for what the shell does, and settings the generator couldn't read
/// the lock screen's transitions (locktrans.rs ALL), with the style's own first
/// (each language by its own name: what someone who can't read the one shown looks for)
const LANGUAGES: &[(Lit, &str)] = &[(Lit::S("auto"), "System language"), (Lit::S("en"), "English"), (Lit::S("el"), "Ελληνικά"), (Lit::S("tr"), "Türkçe"), (Lit::S("es"), "Español"),
    (Lit::S("cs"), "Čeština"), (Lit::S("it"), "Italiano"), (Lit::S("fr"), "Français"), (Lit::S("de"), "Deutsch"), (Lit::S("pt"), "Português"), (Lit::S("pl"), "Polski"),
    (Lit::S("nl"), "Nederlands"), (Lit::S("ro"), "Română"), (Lit::S("uk"), "Українська"), (Lit::S("ru"), "Русский"), (Lit::S("ja"), "日本語"), (Lit::S("ko"), "한국어"), (Lit::S("zh-CN"), "简体中文")];
const LOCK_IN: &[(Lit, &str)] = &[(Lit::S("theme"), "The style's own"), (Lit::S("blur"), "Smooth blur"), (Lit::S("fade"), "Cinematic fade"), (Lit::S("zoom"), "Soft zoom"), (Lit::S("depth"), "Depth"), (Lit::S("ripple"), "Water ripple"), (Lit::S("sweep"), "Light sweep"), (Lit::S("iris"), "Minimal reveal"), (Lit::S("frost"), "Frosted glass"), (Lit::S("dissolve"), "Particles"), (Lit::S("scan"), "Scanline"), (Lit::S("glitch"), "Glitch"), (Lit::S("glow"), "Warm glow"), (Lit::S("bubbles"), "Bubbles"), (Lit::S("tone"), "Screentone"), (Lit::S("instant"), "Instant")];
const LOCK_OUT: &[(Lit, &str)] = &[(Lit::S("same"), "Same as locking"), (Lit::S("theme"), "The style's own"), (Lit::S("blur"), "Smooth blur"), (Lit::S("fade"), "Cinematic fade"), (Lit::S("zoom"), "Soft zoom"), (Lit::S("depth"), "Depth"), (Lit::S("ripple"), "Water ripple"), (Lit::S("sweep"), "Light sweep"), (Lit::S("iris"), "Minimal reveal"), (Lit::S("frost"), "Frosted glass"), (Lit::S("dissolve"), "Particles"), (Lit::S("scan"), "Scanline"), (Lit::S("glitch"), "Glitch"), (Lit::S("glow"), "Warm glow"), (Lit::S("bubbles"), "Bubbles"), (Lit::S("tone"), "Screentone"), (Lit::S("instant"), "Instant")];

pub static CUSTOM: &[Row] = &[
    Row { page: "Wallpaper", key: "wallpaper.engineTab", def: Lit::B(true), icon: "deployed_code", title: "Wallpaper Engine tab", desc: "In the wallpaper picker: only what Steam has downloaded from Wallpaper Engine's Workshop. It's there once you have some", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Wallpaper", key: "", def: Lit::Null, icon: "wallpaper", title: "Pick a wallpaper", desc: "Every picture and video in your wallpapers folder", ctl: Ctl::Button { label: "Open", act: "wallpaper.pick" }, show: Show::Always },
    Row { page: "WallPlaylist", key: "", def: Lit::Null, icon: "skip_next", title: "Next wallpaper", desc: "Move on now (the timer starts again)", ctl: Ctl::Button { label: "Next", act: "wallpaper.next" }, show: Show::When(playlist_every) },
    Row { page: "LockScreen", key: "lock.now", def: Lit::Null, icon: "lock", title: "Lock now", desc: "", ctl: Ctl::Button { label: "Lock", act: "lock" }, show: Show::Always },
    Row { page: "Notifications", key: "notifications.dnd", def: Lit::B(false), icon: "do_not_disturb_on", title: "Do not disturb", desc: "Only urgent notifications pop up; the rest wait in Notifications", ctl: Ctl::Toggle, show: Show::Always },
    // (what the side panel shows: the same sheet as its gear, the panel opened with it out)
    Row { page: "Notifications", key: "", def: Lit::Null, icon: "view_agenda", title: "Side panel", desc: "What the side panel (Mod+V) shows and in which order: the clock, the weather, the calendar, the player, the power buttons, the notifications. Also the gear at its top right", ctl: Ctl::Button { label: "Edit", act: "sidebar.edit" }, show: Show::Always },
    Row { page: "Notifications", key: "sidebar.scale", def: Lit::N(1.0), icon: "zoom_in", title: "Side panel size", desc: "How big the side panel and everything on it are", ctl: Ctl::Number { from: 80.0, to: 130.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Notifications", key: "sidebar.shape", def: Lit::S("rounded"), icon: "rounded_corner", title: "Side panel shape", desc: "The corners of the side panel, its cards and its buttons", ctl: Ctl::Choice(&[(Lit::S("rounded"), "Rounded"), (Lit::S("square"), "Square"), (Lit::S("round"), "Pill")]), show: Show::Always },
    Row { page: "Notifications", key: "notifications.presenting", def: Lit::B(false), icon: "screen_share", title: "Presenting", desc: "For when others see your screen: a notification shows only which app it's from, a screenshot shows no preview and is copied only when you press Copy, and your location stays hidden", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Night", key: "nightlight.enabled", def: Lit::B(false), icon: "nightlight", title: "Night light", desc: "Warmer, less blue light. Also a tile in the control center", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Night", key: "nightlight.temp", def: Lit::N(4000.0), icon: "thermostat", title: "Warmth", desc: "Lower is warmer", ctl: Ctl::Number { from: 2500.0, to: 6000.0, step: 100.0, scale: 1.0, unit: "K", zero: "" }, show: Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "Night", key: "nightlight.schedule", def: Lit::S("always"), icon: "schedule", title: "When", desc: "", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("sun"), "Sunset to sunrise"), (Lit::S("custom"), "My hours")]), show: Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "Night", key: "nightlight.from", def: Lit::S("21:00"), icon: "bedtime", title: "From", desc: "HH:MM", ctl: Ctl::Field { placeholder: "21:00" }, show: Show::All(&[Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)), Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom"))]) },
    Row { page: "Night", key: "nightlight.to", def: Lit::S("07:00"), icon: "wb_sunny", title: "To", desc: "HH:MM", ctl: Ctl::Field { placeholder: "07:00" }, show: Show::All(&[Show::Is("nightlight.enabled", Lit::B(false), Lit::B(true)), Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom"))]) },
    // (Terminal: term.rs shows them as the terminal's own config has them until they're picked here)
    Row { page: "Terminal", key: "terminal.transparency", def: Lit::N(0.0), icon: "opacity", title: "Transparency", desc: "How much shows through its background. The words stay solid", ctl: Ctl::Number { from: 0.0, to: 95.0, step: 5.0, scale: 0.01, unit: "%", zero: "Solid" }, show: Show::When(|v| crate::term::can(v, "transparency")) },
    Row { page: "Terminal", key: "terminal.blur", def: Lit::B(false), icon: "blur_on", title: "Blur behind it", desc: "What's behind it goes soft. How soft: Appearance → Effects → Blur strength", ctl: Ctl::Toggle, show: Show::When(crate::term::blurs) },
    Row { page: "Terminal", key: "", def: Lit::Null, icon: "deblur", title: "No blur here", desc: "", ctl: Ctl::Info, show: Show::When(crate::term::no_blur) },
    Row { page: "Terminal", key: "apps.kitty", def: Lit::B(false), icon: "palette", title: "Colours from your theme", desc: "Its background, words and 16 colours follow the shell's", ctl: Ctl::Toggle, show: Show::When(crate::term::themed) },
    Row { page: "Terminal", key: "terminal.background", def: Lit::S("theme"), icon: "format_color_fill", title: "Background colour", desc: "", ctl: Ctl::Choice(&[(Lit::S("theme"), "Its own"), (Lit::S("black"), "Black"), (Lit::S("own"), "Another")]), show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.backgroundHex", def: Lit::S("#101014"), icon: "colorize", title: "Its colour", desc: "As #rrggbb", ctl: Ctl::Field { placeholder: "#101014" }, show: Show::Is("terminal.background", Lit::S("theme"), Lit::S("own")) },
    Row { page: "Terminal", key: "terminal.font", def: Lit::S(""), icon: "font_download", title: "Terminal font", desc: "Fonts whose letters are all as wide", ctl: Ctl::DynChoice("fonts-term"), show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.size", def: Lit::N(11.0), icon: "text_fields", title: "Text size", desc: "", ctl: Ctl::Number { from: 6.0, to: 40.0, step: 0.5, scale: 1.0, unit: "pt", zero: "" }, show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.line", def: Lit::N(1.0), icon: "height", title: "Line height", desc: "100% is the font's own", ctl: Ctl::Number { from: 80.0, to: 200.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::When(|v| crate::term::can(v, "line")) },
    Row { page: "Terminal", key: "terminal.ligatures", def: Lit::B(true), icon: "code", title: "Ligatures", desc: "Signs like != and -> drawn as one, in fonts that have them", ctl: Ctl::Toggle, show: Show::When(|v| crate::term::can(v, "ligatures")) },
    Row { page: "Terminal", key: "terminal.pad", def: Lit::N(0.0), icon: "padding", title: "Space round the words", desc: "Between them and the window's edge", ctl: Ctl::Number { from: 0.0, to: 80.0, step: 1.0, scale: 1.0, unit: "px", zero: "None" }, show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.cursor", def: Lit::S("block"), icon: "edit_note", title: "Cursor", desc: "", ctl: Ctl::Choice(&[(Lit::S("block"), "Block"), (Lit::S("beam"), "Line"), (Lit::S("underline"), "Underline")]), show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.blink", def: Lit::B(true), icon: "visibility", title: "Cursor blinks", desc: "", ctl: Ctl::Toggle, show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.trail", def: Lit::B(false), icon: "airwave", title: "Cursor trail", desc: "It leaves a trail when it jumps", ctl: Ctl::Toggle, show: Show::When(|v| crate::term::can(v, "trail")) },
    Row { page: "Terminal", key: "terminal.tabs", def: Lit::S("bottom"), icon: "tab", title: "Tabs", desc: "Where they are, once there's more than one", ctl: Ctl::Choice(&[(Lit::S("top"), "Top"), (Lit::S("bottom"), "Bottom")]), show: Show::When(|v| crate::term::can(v, "tabs")) },
    Row { page: "Terminal", key: "terminal.scrollback", def: Lit::N(2000.0), icon: "history", title: "Lines to scroll back", desc: "How many it remembers. More takes more memory", ctl: Ctl::Number { from: 0.0, to: 100000.0, step: 1000.0, scale: 1.0, unit: "", zero: "None" }, show: Show::When(|v| crate::term::can(v, "scrollback")) },
    Row { page: "Terminal", key: "terminal.copySelect", def: Lit::B(false), icon: "content_copy", title: "Copy what you select", desc: "As soon as it's selected, without Ctrl+Shift+C", ctl: Ctl::Toggle, show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "terminal.bell", def: Lit::B(true), icon: "notifications", title: "Bell", desc: "A sound when a program rings it (Tab with nothing to complete…)", ctl: Ctl::Toggle, show: Show::When(|v| crate::term::can(v, "bell")) },
    Row { page: "Terminal", key: "terminal.askClose", def: Lit::B(true), icon: "close", title: "Ask before closing", desc: "When a program still runs in it", ctl: Ctl::Toggle, show: Show::When(|v| crate::term::can(v, "askClose")) },
    Row { page: "Terminal", key: "", def: Lit::Null, icon: "terminal", title: "Open a terminal", desc: "To see what you changed", ctl: Ctl::Button { label: "Open", act: "term.open" }, show: Show::When(crate::term::some) },
    Row { page: "Terminal", key: "", def: Lit::Null, icon: "restart_alt", title: "Back to its own settings", desc: "Everything picked here forgotten: its config is again as it was", ctl: Ctl::Button { label: "Reset", act: "term.reset" }, show: Show::When(crate::term::any_set) },
    Row { page: "DefaultApps", key: "search.terminal", def: Lit::S(""), icon: "terminal", title: "Terminal app", desc: "What `> command` runs in, and terminal apps open with", ctl: Ctl::Field { placeholder: "kitty -e" }, show: Show::Always },
    Row { page: "Styles", key: "theme.radius", def: Lit::N(12.0), icon: "rounded_corner", title: "Roundness", desc: "How round the corners of everything are (the style multiplies it)", ctl: Ctl::Number { from: 0.0, to: 60.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Always },
    Row { page: "Styles", key: "theme.wavyLines", def: Lit::B(false), icon: "airwave", title: "Wavy lines", desc: "Sliders, progress bars, dividers and the frames you drag (a screenshot's area, a widget's border) wave instead of running straight", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Styles", key: "theme.continuousCorners", def: Lit::B(true), icon: "crop_square", title: "Smooth corners", desc: "Corners that ease into the sides (like iOS) instead of plain arcs", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Styles", key: "theme.cornerSmoothing", def: Lit::N(0.6), icon: "line_curve", title: "Corner smoothing", desc: "How gradually the corners ease in", ctl: Ctl::Number { from: 10.0, to: 100.0, step: 1.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Not("theme.continuousCorners", Lit::B(true), Lit::B(false)) },
    Row { page: "Styles", key: "widgets.followStyle", def: Lit::B(true), icon: "widgets", title: "Widgets take the style's look", desc: "Cyberpunk, Manga, Paper and the three Aeros bring their own looks for the widgets on the desktop and the lock screen: one of each kind on a screen takes it. Another style gives them back as they were", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Styles", key: "theme.christmas.lights", def: Lit::B(true), icon: "light", title: "Lights", desc: "A string of lights twinkling along the bar", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("christmas")) },
    Row { page: "Styles", key: "theme.christmas.snow", def: Lit::B(true), icon: "snowflake", title: "Snow", desc: "Snow on the menus and the dock, and falling in the menus", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("christmas")) },
    Row { page: "Styles", key: "theme.christmas.knit", def: Lit::B(true), icon: "texture", title: "Knitted pattern", desc: "The menus' background knitted like a winter jumper: reindeer, snowflakes and pines", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("christmas")) },
    Row { page: "Styles", key: "theme.aqua.fish", def: Lit::B(true), icon: "water", title: "Fish", desc: "Fish swimming behind the menus, seaweed swaying along their bottom and bubbles rising through them", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("aqua")) },
    Row { page: "Styles", key: "theme.aqua.light", def: Lit::B(true), icon: "waves", title: "Water light", desc: "Sunlight rippling through the menus as under a water surface", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("aqua")) },
    Row { page: "Styles", key: "theme.aero.gloss", def: Lit::N(1.0), icon: "flare", title: "Reflections", desc: "How glossy panels, cards and buttons are", ctl: Ctl::Number { from: 0.0, to: 1.5, step: 0.05, scale: 1.0, unit: "×", zero: "Off" }, show: Show::When(aero_like) },
    Row { page: "Styles", key: "theme.aero.bubbles", def: Lit::B(true), icon: "bubble_chart", title: "Floating bubbles", desc: "A few glass bubbles drift up over your wallpaper, under your windows", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("aero")) },
    // (Aqua Aero's own, off as made: its menus have bubbles of their own, and the wallpaper's
    // looked like those had got out of them)
    Row { page: "Styles", key: "theme.aqua.bubbles", def: Lit::B(false), icon: "bubble_chart", title: "Floating bubbles", desc: "A few glass bubbles drift up over your wallpaper, under your windows", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("aqua")) },
    Row { page: "Styles", key: "theme.aero.effects", def: Lit::B(true), icon: "animation", title: "Bubble animations", desc: "Menus are blown open like a bubble, notifications float in, and the lock screen comes in bubbles. Off: the plain animations", ctl: Ctl::Toggle, show: Show::When(aero_like) },
    Row { page: "Styles", key: "theme.aero.rays", def: Lit::B(true), icon: "wb_sunny", title: "Light rays", desc: "Soft sunlight slanting across the wallpaper, slowly shifting", ctl: Ctl::Toggle, show: Show::When(aero_sun) },
    // (Dark Aero's own, off as made: its wallpaper is black, and there's no sun over it)
    Row { page: "Styles", key: "theme.darkaero.rays", def: Lit::B(false), icon: "flare", title: "Light rays", desc: "Soft light slanting across the wallpaper, slowly shifting", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("darkaero")) },
    Row { page: "Styles", key: "theme.darkaero.bubbles", def: Lit::B(false), icon: "bubble_chart", title: "Floating bubbles", desc: "A few glass bubbles drift up over your wallpaper, under your windows", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("darkaero")) },
    Row { page: "Styles", key: "theme.aero.shimmer", def: Lit::B(false), icon: "water", title: "Moving light", desc: "Light rippling over the wallpaper as on water (an animated background)", ctl: Ctl::Toggle, show: Show::When(aero_like) },
    Row { page: "Styles", key: "theme.aero.fps", def: Lit::N(30.0), icon: "speed", title: "Ambient smoothness", desc: "How many times a second the bubbles and light move. Nothing is drawn while a window covers the screen", ctl: Ctl::Choice(&[(Lit::N(15.0), "Battery saver"), (Lit::N(30.0), "Normal"), (Lit::N(60.0), "Smooth")]), show: Show::When(aero_like) },
    Row { page: "Styles", key: "theme.fluid.waves", def: Lit::B(true), icon: "waves", title: "Waves", desc: "Waves of your accent colour flow in the menus' corners", ctl: Ctl::Toggle, show: Show::Is("theme.style", Lit::S("material"), Lit::S("fluid")) },
    Row { page: "Access", key: "theme.a11y.contrast", def: Lit::B(false), icon: "contrast", title: "Increase contrast", desc: "Text and controls stand out more: glass and see-through panels keep a 7:1 contrast with their words instead of 4.5:1, and outlines get stronger", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Access", key: "theme.a11y.solid", def: Lit::B(false), icon: "opacity", title: "Reduce transparency", desc: "Glass is frostier and see-through panels more solid, so less of what's behind them shows", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Access", key: "theme.a11y.motion", def: Lit::B(false), icon: "animation", title: "Reduce motion", desc: "No bouncing, swinging or zooming: things fade or slide a short way instead. Animations stay on, only gentler", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Styles", key: "theme.glass.material", def: Lit::S("clear"), icon: "opacity", title: "Glass", desc: "Clear glass shows your wallpaper as it is. Tinted glass softens and darkens what's behind it so every word reads, on any wallpaper", ctl: Ctl::Choice(&[(Lit::S("clear"), "Clear glass"), (Lit::S("tinted"), "Tinted glass")]), show: Show::Is("theme.style", Lit::S("material"), Lit::S("liquid")) },
    Row { page: "Styles", key: "theme.glass.frost", def: Lit::N(0.1), icon: "blur_on", title: "Glass frost", desc: "How frosted Liquid glass is: clear at the low end, milky at the high end", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 1.0, scale: 0.01, unit: "%", zero: "Clear" }, show: Show::Is("theme.style", Lit::S("material"), Lit::S("liquid")) },
    Row { page: "Styles", key: "theme.lava.on", def: Lit::B(false), icon: "bubble_chart", title: "Lava lamp", desc: "Slow blobs of colour rise, sink and melt into each other behind the menus", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Styles", key: "theme.lava.colours", def: Lit::S("accent"), icon: "palette", title: "Lava colours", desc: "", ctl: Ctl::Choice(&[(Lit::S("accent"), "My accent"), (Lit::S("sunset"), "Sunset"), (Lit::S("ocean"), "Ocean"), (Lit::S("aurora"), "Aurora"), (Lit::S("candy"), "Candy"), (Lit::S("custom"), "My own")]), show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.custom", def: Lit::S("#ff5e3a #ffb347"), icon: "colorize", title: "Lava's own colours", desc: "Two or more colours as #rrggbb, with spaces between", ctl: Ctl::Field { placeholder: "#ff5e3a #ffb347" }, show: Show::All(&[Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)), Show::Is("theme.lava.colours", Lit::S("accent"), Lit::S("custom"))]) },
    Row { page: "Styles", key: "theme.lava.count", def: Lit::N(6.0), icon: "scatter_plot", title: "Lava blobs", desc: "How many blobs there are", ctl: Ctl::Number { from: 1.0, to: 14.0, step: 1.0, scale: 1.0, unit: "", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.size", def: Lit::N(1.0), icon: "open_in_full", title: "Lava blob size", desc: "", ctl: Ctl::Number { from: 30.0, to: 250.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.speed", def: Lit::N(1.0), icon: "speed", title: "Lava speed", desc: "", ctl: Ctl::Number { from: 10.0, to: 400.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.strength", def: Lit::N(0.35), icon: "opacity", title: "Lava strength", desc: "How much of the blobs shows over the menu", ctl: Ctl::Number { from: 5.0, to: 100.0, step: 1.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.softness", def: Lit::N(0.4), icon: "blur_on", title: "Lava softness", desc: "Crisp, gooey edges at the low end, a soft glow at the high end", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 1.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Styles", key: "theme.lava.goo", def: Lit::N(1.0), icon: "join", title: "Lava stickiness", desc: "How readily blobs melt into one another when they meet", ctl: Ctl::Number { from: 0.0, to: 200.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("theme.lava.on", Lit::B(false), Lit::B(true)) },
    Row { page: "Appearance", key: "icons.colour", def: Lit::S("text"), icon: "format_color_fill", title: "Icon colour", desc: "For icon packs of one colour, such as YAMIS: the text's colour, or the theme's, changing with it. Icons with colours of their own keep them", ctl: Ctl::Choice(&[(Lit::S("text"), "Like the text"), (Lit::S("accent"), "The theme's")]), show: Show::Always },
    Row { page: "Appearance", key: "theme.mode", def: Lit::S("dark"), icon: "dark_mode", title: "Dark or light", desc: "The shell's colours in dark or light (the style and colour theme are in Style & colours)", ctl: Ctl::Choice(&[(Lit::S("dark"), "Dark"), (Lit::S("light"), "Light")]), show: Show::Always },
    Row { page: "Appearance", key: "theme.autoMode", def: Lit::B(false), icon: "wb_twilight", title: "Switch by itself", desc: "Light by day and dark at night. One you pick yourself stays until the next change", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Appearance", key: "theme.autoWhen", def: Lit::S("sun"), icon: "schedule", title: "Switches at", desc: "The sun's times are those of the weather's place (General → You & weather); with none set, 07:00 and 20:00", ctl: Ctl::Choice(&[(Lit::S("sun"), "Sunrise and sunset"), (Lit::S("custom"), "My hours")]), show: Show::Is("theme.autoMode", Lit::B(false), Lit::B(true)) },
    Row { page: "Appearance", key: "theme.autoLight", def: Lit::S("07:00"), icon: "light_mode", title: "Light from", desc: "", ctl: Ctl::Field { placeholder: "07:00" }, show: Show::All(&[Show::Is("theme.autoMode", Lit::B(false), Lit::B(true)), Show::Is("theme.autoWhen", Lit::S("sun"), Lit::S("custom"))]) },
    Row { page: "Appearance", key: "theme.autoDark", def: Lit::S("20:00"), icon: "dark_mode", title: "Dark from", desc: "", ctl: Ctl::Field { placeholder: "20:00" }, show: Show::All(&[Show::Is("theme.autoMode", Lit::B(false), Lit::B(true)), Show::Is("theme.autoWhen", Lit::S("sun"), Lit::S("custom"))]) },
    Row { page: "Appearance", key: "theme.appsFollow", def: Lit::B(true), icon: "apps", title: "Apps follow dark or light", desc: "GTK apps, browsers and Qt apps (through the portal) switch with the shell", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Effects", key: "theme.transparency", def: Lit::B(true), icon: "opacity", title: "Transparency", desc: "Panels let the wallpaper show through", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Effects", key: "theme.panelOpacity", def: Lit::N(1.0), icon: "opacity", title: "Panel opacity", desc: "How solid the bar, menus, dock and pop-ups are. Below 100 % you see through them", ctl: Ctl::Number { from: 0.2, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Not("theme.transparency", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.blur", def: Lit::B(false), icon: "blur_on", title: "Blur behind panels", desc: "The wallpaper and windows blurred behind menus and the bar", ctl: Ctl::Toggle, show: Show::Not("theme.transparency", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.blurOverFullscreen", def: Lit::B(true), icon: "fullscreen", title: "Blur over fullscreen apps", desc: "Menus keep their blur over an app in fullscreen. Off: no blur there (lighter on a slow GPU). Never in Game mode", ctl: Ctl::Toggle, show: Show::All(&[Show::Not("theme.transparency", Lit::B(true), Lit::B(false)), Show::Is("theme.blur", Lit::B(false), Lit::B(true))]) },
    Row { page: "Effects", key: "theme.blurStrength", def: Lit::N(3.0), icon: "deblur", title: "Blur strength", desc: "1 is a light haze, 8 is very soft", ctl: Ctl::Number { from: 1.0, to: 8.0, step: 1.0, scale: 1.0, unit: "", zero: "" }, show: Show::All(&[Show::Not("theme.transparency", Lit::B(true), Lit::B(false)), Show::Is("theme.blur", Lit::B(false), Lit::B(true))]) },
    Row { page: "Effects", key: "theme.material", def: Lit::S(""), icon: "texture", title: "Material", desc: "A texture under the panels", ctl: Ctl::Choice(&[(Lit::S(""), "The style's own"), (Lit::S("none"), "None (flat)"), (Lit::S("concrete"), "Concrete"), (Lit::S("paper"), "Paper"), (Lit::S("steel"), "Brushed steel"), (Lit::S("lacquer"), "Black lacquer")]), show: Show::Always },
    Row { page: "Effects", key: "theme.materialStrength", def: Lit::N(1.0), icon: "grain", title: "Texture", desc: "How much of the material shows", ctl: Ctl::Number { from: 0.2, to: 1.5, step: 0.1, scale: 1.0, unit: "%", zero: "" }, show: Show::When(has_material) },
    Row { page: "Effects", key: "theme.effects.grain", def: Lit::B(false), icon: "grain", title: "Film grain", desc: "A faint grain over menus, floating panels and the dock", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Effects", key: "theme.effects.edge", def: Lit::B(false), icon: "border_style", title: "Light edge", desc: "A thin light line along the panels' top edge", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Effects", key: "theme.shadow.on", def: Lit::B(true), icon: "shadow", title: "Shadows", desc: "Under menus, cards and the bar", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Effects", key: "theme.shadow.strength", def: Lit::N(1.0), icon: "contrast", title: "Shadow strength", desc: "", ctl: Ctl::Number { from: 0.1, to: 2.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Not("theme.shadow.on", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.shadow.softness", def: Lit::N(0.9), icon: "blur_medium", title: "Softness", desc: "0 % is a crisp edge, 100 % fades out far", ctl: Ctl::Number { from: 0.0, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Not("theme.shadow.on", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.shadow.distance", def: Lit::N(6.0), icon: "vertical_align_bottom", title: "Distance", desc: "How far down it falls (0 is all around)", ctl: Ctl::Number { from: -20.0, to: 30.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Not("theme.shadow.on", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.shadow.sideways", def: Lit::N(0.0), icon: "east", title: "Sideways", desc: "", ctl: Ctl::Number { from: -20.0, to: 20.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Not("theme.shadow.on", Lit::B(true), Lit::B(false)) },
    Row { page: "Effects", key: "theme.shadow.colour", def: Lit::S("black"), icon: "format_color_fill", title: "Colour", desc: "Black, a glow in the accent colour, or the text colour", ctl: Ctl::Choice(&[(Lit::S("black"), "Black"), (Lit::S("accent"), "Accent"), (Lit::S("ink"), "Text")]), show: Show::Not("theme.shadow.on", Lit::B(true), Lit::B(false)) },
    Row { page: "Wallpaper", key: "", def: Lit::Null, icon: "deployed_code", title: "Wallpapers with your system's logo", desc: "Five made here in its own colours, and any others made for it, into your wallpapers folder", ctl: Ctl::Button { label: "Make them", act: "wallpaper.logo" }, show: Show::Always },
    Row { page: "Wallpaper", key: "wallpaper.dir", def: Lit::S(""), icon: "folder", title: "Wallpaper folder", desc: "Where the wallpaper picker looks", ctl: Ctl::Field { placeholder: "~/Pictures/Wallpapers" }, show: Show::Always },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.on", def: Lit::B(false), icon: "slideshow", title: "Change the wallpaper by itself", desc: "A new wallpaper every few minutes, or at set times of day", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.mode", def: Lit::S("every"), icon: "schedule", title: "When", desc: "Every few minutes, or at set times of day (a morning and an evening wallpaper)", ctl: Ctl::Choice(&[(Lit::S("every"), "Every few minutes"), (Lit::S("times"), "Times of day")]), show: Show::Is("wallpaper.playlist.on", Lit::B(false), Lit::B(true)) },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.minutes", def: Lit::N(30.0), icon: "timer", title: "Every", desc: "", ctl: Ctl::Number { from: 1.0, to: 1440.0, step: 1.0, scale: 1.0, unit: "min", zero: "" }, show: Show::All(&[Show::Is("wallpaper.playlist.on", Lit::B(false), Lit::B(true)), Show::Not("wallpaper.playlist.mode", Lit::S("every"), Lit::S("times"))]) },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.from", def: Lit::S("pictures"), icon: "photo_library", title: "From", desc: "", ctl: Ctl::Choice(&[(Lit::S("pictures"), "Pictures"), (Lit::S("live"), "Live wallpapers"), (Lit::S("all"), "Pictures and live"), (Lit::S("favourites"), "Favourites")]), show: Show::All(&[Show::Is("wallpaper.playlist.on", Lit::B(false), Lit::B(true)), Show::Not("wallpaper.playlist.mode", Lit::S("every"), Lit::S("times"))]) },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.order", def: Lit::S("random"), icon: "shuffle", title: "Order", desc: "", ctl: Ctl::Choice(&[(Lit::S("random"), "Shuffled"), (Lit::S("order"), "In order")]), show: Show::All(&[Show::Is("wallpaper.playlist.on", Lit::B(false), Lit::B(true)), Show::Not("wallpaper.playlist.mode", Lit::S("every"), Lit::S("times"))]) },
    Row { page: "WallPlaylist", key: "wallpaper.playlist.perScreen", def: Lit::B(false), icon: "monitor", title: "A different one on each screen", desc: "Each screen gets its own pick from the set", ctl: Ctl::Toggle, show: Show::All(&[Show::Is("wallpaper.playlist.on", Lit::B(false), Lit::B(true)), Show::Not("wallpaper.playlist.mode", Lit::S("every"), Lit::S("times"))]) },
    Row { page: "Notifications", key: "notifications.battery.on", def: Lit::B(true), icon: "battery_alert", title: "Low battery warnings", desc: "Once when it runs low, once more just before it's empty", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Notifications", key: "notifications.battery.own", def: Lit::N(20.0), icon: "computer", title: "This computer at", desc: "", ctl: Ctl::Number { from: 8.0, to: 60.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::When(own_battery) },
    Row { page: "Notifications", key: "notifications.battery.other", def: Lit::N(15.0), icon: "mouse", title: "Mouse, headset, controller at", desc: "Anything wireless that says how full it is", ctl: Ctl::Number { from: 6.0, to: 60.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::Is("notifications.battery.on", Lit::B(true), Lit::B(true)) },
    Row { page: "Notifications", key: "notifications.group", def: Lit::B(true), icon: "view_agenda", title: "Grouped by app", desc: "In the list, an app's notifications stand together under its name; a click opens them", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Notifications", key: "notifications.preview", def: Lit::N(3.0), icon: "format_list_numbered", title: "How many show of each app", desc: "Before you open it", ctl: Ctl::Number { from: 1.0, to: 5.0, step: 1.0, scale: 1.0, unit: "", zero: "" }, show: Show::Is("notifications.group", Lit::B(true), Lit::B(true)) },
    Row { page: "Notifications", key: "notifications.ring", def: Lit::B(true), icon: "timer", title: "Time left", desc: "A line round a popup's icon that runs out as it does. It waits while the pointer is on it", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Notifications", key: "notifications.muted", def: Lit::Null, icon: "notifications_off", title: "Silenced apps", desc: "Theirs don't pop up or make a sound, they wait in the list; urgent ones still show. Apps appear here once they have sent one", ctl: Ctl::Multi("noteapps"), show: Show::Always },
    Row { page: "Notifications", key: "notifications.style", def: Lit::S("island"), icon: "notifications_active", title: "Style", desc: "Island: they drop out of the bar. Side: cards stack at an edge of the screen", ctl: Ctl::Choice(&[(Lit::S("island"), "Island"), (Lit::S("corner"), "Side")]), show: Show::Always },
    Row { page: "Notifications", key: "notifications.position", def: Lit::S("top-right"), icon: "picture_in_picture", title: "Where at the side", desc: "On the screen you're using", ctl: Ctl::Choice(&[(Lit::S("top-left"), "Top left"), (Lit::S("top"), "Top"), (Lit::S("top-right"), "Top right"), (Lit::S("left"), "Left"), (Lit::S("right"), "Right"), (Lit::S("bottom-left"), "Bottom left"), (Lit::S("bottom"), "Bottom"), (Lit::S("bottom-right"), "Bottom right")]), show: Show::Is("notifications.style", Lit::S("island"), Lit::S("corner")) },
    Row { page: "Notifications", key: "", def: Lit::Null, icon: "science", title: "Try it", desc: "Send a test notification", ctl: Ctl::Button { label: "Send", act: "notify.test" }, show: Show::Always },
    Row { page: "SoundEffects", key: "sounds.enabled", def: Lit::B(false), icon: "graphic_eq", title: "Sound effects", desc: "Little sounds as you use Monolith. Pick which below; notifications have their own switch", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "SoundEffects", key: "sounds.volume", def: Lit::N(0.5), icon: "volume_down", title: "Volume", desc: "How loud the effects are, next to everything else", ctl: Ctl::Number { from: 0.0, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Is("sounds.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "SoundEffects", key: "sounds.pack", def: Lit::S("soft"), icon: "library_music", title: "Sound pack", desc: "", ctl: Ctl::Choice(&[(Lit::S("soft"), "Soft"), (Lit::S("glass"), "Glass"), (Lit::S("pop"), "Pop"), (Lit::S("wood"), "Wood"), (Lit::S("custom"), "Your own")]), show: Show::Is("sounds.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "SoundEffects", key: "sounds.customDir", def: Lit::S(""), icon: "folder", title: "Your sounds folder", desc: "Files named like the packs' (click.wav, open.wav…)", ctl: Ctl::Field { placeholder: "~/Music/sounds" }, show: Show::All(&[Show::Is("sounds.enabled", Lit::B(false), Lit::B(true)), Show::Is("sounds.pack", Lit::S("soft"), Lit::S("custom"))]) },
    Row { page: "SoundEffects", key: "", def: Lit::Null, icon: "play_circle", title: "Hear the pack", desc: "A little tune of its sounds", ctl: Ctl::Button { label: "Hear it", act: "sounds:demo" }, show: Show::Is("sounds.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "SoundEffects", key: "notifications.sound", def: Lit::B(true), icon: "notifications_active", title: "A notification arriving", desc: "Plays even with the effects off; not for apps that ask for quiet", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "SoundEffects", key: "notifications.soundStyle", def: Lit::S("tone"), icon: "music_note", title: "Its sound", desc: "", ctl: Ctl::Choice(&[(Lit::S("tone"), "Monolith"), (Lit::S("pack"), "Pack"), (Lit::S("system"), "System"), (Lit::S("file"), "Your file")]), show: Show::Not("notifications.sound", Lit::B(true), Lit::B(false)) },
    Row { page: "SoundEffects", key: "notifications.tone", def: Lit::S("chime"), icon: "library_music", title: "Tone", desc: "Urgent notifications play an alert instead", ctl: Ctl::Choice(&[(Lit::S("chime"), "Chime"), (Lit::S("glass"), "Glass"), (Lit::S("bubble"), "Bubble"), (Lit::S("marimba"), "Marimba"), (Lit::S("soft"), "Soft")]), show: Show::All(&[Show::Not("notifications.sound", Lit::B(true), Lit::B(false)), Show::Is("notifications.soundStyle", Lit::S("tone"), Lit::S("tone"))]) },
    Row { page: "SoundEffects", key: "notifications.soundFile", def: Lit::S(""), icon: "audio_file", title: "Your own sound", desc: "A sound file (.oga, .wav, .mp3)", ctl: Ctl::Field { placeholder: "~/Music/ding.ogg" }, show: Show::All(&[Show::Not("notifications.sound", Lit::B(true), Lit::B(false)), Show::Is("notifications.soundStyle", Lit::S("tone"), Lit::S("file"))]) },
    Row { page: "SoundEffects", key: "notifications.soundVolume", def: Lit::N(0.8), icon: "volume_up", title: "Its volume", desc: "", ctl: Ctl::Number { from: 0.05, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Not("notifications.sound", Lit::B(true), Lit::B(false)) },
    Row { page: "SoundEffects", key: "notifications.fullscreenSound", def: Lit::B(false), icon: "volume_off", title: "Sound while fullscreen", desc: "Off: notifications are silent while a fullscreen app covers the screen", ctl: Ctl::Toggle, show: Show::Not("notifications.sound", Lit::B(true), Lit::B(false)) },
    Row { page: "Osd", key: "osd.x", def: Lit::N(0.5), icon: "swap_horiz", title: "Horizontal position", desc: "0 %: the left edge, 100 %: the right", ctl: Ctl::Number { from: 0.0, to: 1.0, step: 0.01, scale: 1.0, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Osd", key: "osd.y", def: Lit::N(0.88), icon: "swap_vert", title: "Vertical position", desc: "0 %: the top, 100 %: the bottom", ctl: Ctl::Number { from: 0.0, to: 1.0, step: 0.01, scale: 1.0, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Osd", key: "osd.orientation", def: Lit::S("horizontal"), icon: "screen_rotation", title: "Direction", desc: "", ctl: Ctl::Choice(&[(Lit::S("horizontal"), "Across"), (Lit::S("vertical"), "Upright"), (Lit::S("columns"), "Three columns")]), show: Show::Always },
    Row { page: "Osd", key: "osd.show.volume", def: Lit::B(true), icon: "volume_up", title: "For the volume", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.mic", def: Lit::B(true), icon: "mic", title: "Microphone", desc: "When it's muted, and when it isn't any more", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.brightness", def: Lit::B(true), icon: "brightness_medium", title: "Brightness", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.layout", def: Lit::B(true), icon: "keyboard", title: "Keyboard layout", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.caps", def: Lit::B(true), icon: "keyboard_capslock", title: "Caps Lock", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.num", def: Lit::B(true), icon: "pin", title: "Num Lock", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Osd", key: "osd.show.airplane", def: Lit::B(true), icon: "airplanemode_active", title: "Airplane mode", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "General", key: "general.language", def: Lit::S("auto"), icon: "language", title: "Language", desc: "Monolith's words. System language follows your login's (LANG)", ctl: Ctl::Choice(LANGUAGES), show: Show::Always },
    Row { page: "General", key: "weather.unit", def: Lit::S("metric"), icon: "thermostat", title: "Temperature units", desc: "", ctl: Ctl::Choice(&[(Lit::S("metric"), "°C, km/h"), (Lit::S("imperial"), "°F, mph")]), show: Show::Always },
    Row { page: "General", key: "weather.interval", def: Lit::N(20.0), icon: "update", title: "Weather refresh", desc: "How often the weather is fetched", ctl: Ctl::Number { from: 1.0, to: 60.0, step: 1.0, scale: 1.0, unit: "min", zero: "" }, show: Show::Always },
    Row { page: "General", key: "calendar.holidays", def: Lit::S("auto"), icon: "flag", title: "Public holidays", desc: "Marked in the calendars, from the country of the weather's place or the one picked here", ctl: Ctl::DynChoice("holidays"), show: Show::Always },
    Row { page: "General", key: "general.avatar", def: Lit::S(""), icon: "account_circle", title: "Your picture", desc: "On the lock screen. An image file", ctl: Ctl::Field { placeholder: "~/.face" }, show: Show::When(|_| false) },
    Row { page: "Desktop", key: "widgets.github.user", def: Lit::S(""), icon: "commit", title: "GitHub widget", desc: "Whose contributions it shows (a GitHub username)", ctl: Ctl::Field { placeholder: "your GitHub name" }, show: Show::Always },
    Row { page: "Desktop", key: "widgets.shadow", def: Lit::S("off"), icon: "shadow", title: "Widget shadows", desc: "", ctl: Ctl::Choice(&[(Lit::S("off"), "Off"), (Lit::S("soft"), "Soft"), (Lit::S("strong"), "Strong")]), show: Show::Always },
    Row { page: "DesktopMode", key: "", def: Lit::Null, icon: "aspect_ratio", title: "Remembered window sizes", desc: "Each app opens at the size you last gave it", ctl: Ctl::Button { label: "Forget them", act: "desktop.sizes.reset" }, show: Show::Always },
    Row { page: "About", key: "experimental.enabled", def: Lit::B(false), icon: "science", title: "Experimental features", desc: "Things still being made, like Desktop mode", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Windows", key: "niri:layout|gaps", def: Lit::N(16.0), icon: "padding", title: "Gaps", desc: "Space between windows and around them", ctl: Ctl::Number { from: 0.0, to: 200.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Niri },
    Row { page: "Windows", key: "niri-onoff:layout/border", def: Lit::B(false), icon: "border_outer", title: "Borders", desc: "A line around each window, brighter on the focused one", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Windows", key: "niri:layout/border|width", def: Lit::N(2.0), icon: "line_weight", title: "Border width", desc: "", ctl: Ctl::Number { from: 1.0, to: 50.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Niri },
    // (Umbriel: windows moved and resized with the mouse alone, no Super+R first (#54))
    Row { page: "Windows", key: "niri:umbriel|layout", def: Lit::S("scrolling"), icon: "dashboard", title: "How windows are laid out", desc: "Floating: every window at its own size and place, moved by its title bar and resized from its edges, as on a desktop", ctl: Ctl::Choice(&[(Lit::S("scrolling"), "Scrolling"), (Lit::S("dwindle"), "Tiling"), (Lit::S("master"), "Main and stack"), (Lit::S("stacking"), "Floating")]), show: Show::When(on_umbriel) },
    Row { page: "Windows", key: "niri-flag:umbriel|edge-resize", def: Lit::B(false), icon: "open_in_full", title: "Resize from the edges", desc: "Drag a window's edge, a corner or the gap beside it to resize it, without the Super key (floating windows always can)", ctl: Ctl::Toggle, show: Show::When(on_umbriel) },
    Row { page: "Windows", key: "niri:umbriel|titlebars", def: Lit::S("off"), icon: "web_asset", title: "Title bars", desc: "Umbriel's own bar on each window: drag it to move the window, double-click to make it big", ctl: Ctl::Choice(&[(Lit::S("off"), "Off"), (Lit::S("on"), "When apps don't draw one"), (Lit::S("forced"), "On every window"), (Lit::S("strip"), "A thin strip to drag")]), show: Show::When(on_umbriel) },
    // (what Umbriel does by itself, always: said, as nothing else showed it (#64))
    Row { page: "Windows", key: "", def: Lit::Null, icon: "mouse", title: MOUSE_MOVE.0, desc: MOUSE_MOVE.1, ctl: Ctl::Info, show: Show::When(on_umbriel) },
    Row { page: "Windows", key: "windows.frameTheme", def: Lit::S("off"), icon: "border_style", title: "Frame theme", desc: "An ornament round each window, under it: gothic thorns, royal gold or neon lines", ctl: Ctl::Choice(&[(Lit::S("off"), "None"), (Lit::S("gothic"), "Gothic"), (Lit::S("royal"), "Royal"), (Lit::S("neon"), "Neon")]), show: Show::Always },
    Row { page: "Windows", key: "windows.frameWhich", def: Lit::S("all"), icon: "select_window", title: "Framed windows", desc: "", ctl: Ctl::Choice(&[(Lit::S("all"), "All of them"), (Lit::S("focused"), "The focused one")]), show: Show::Not("windows.frameTheme", Lit::S("off"), Lit::S("off")) },
    Row { page: "Windows", key: "windows.frameRoom", def: Lit::B(true), icon: "padding", title: "Make room for frames", desc: "Wider gaps between windows while a frame theme is on, so the frames show (your own gaps come back when it's off)", ctl: Ctl::Toggle, show: Show::All(&[Show::Hypr, Show::Not("windows.frameTheme", Lit::S("off"), Lit::S("off"))]) },
    Row { page: "Windows", key: "windows.frameWidgets", def: Lit::B(false), icon: "widgets", title: "Frame desktop widgets", desc: "The same frame round each widget on the desktop (each widget's own Frame setting can say otherwise)", ctl: Ctl::Toggle, show: Show::Not("windows.frameTheme", Lit::S("off"), Lit::S("off")) },
    Row { page: "Windows", key: "windows.frameDock", def: Lit::B(false), icon: "dock_to_bottom", title: "Frame the dock", desc: "", ctl: Ctl::Toggle, show: Show::Not("windows.frameTheme", Lit::S("off"), Lit::S("off")) },
    Row { page: "Windows", key: "windows.frameBar", def: Lit::B(false), icon: "toolbar", title: "Frame the bar", desc: "The bar and the mini bars", ctl: Ctl::Toggle, show: Show::Not("windows.frameTheme", Lit::S("off"), Lit::S("off")) },
    Row { page: "Windows", key: "niri-on:layout/focus-ring", def: Lit::B(false), icon: "center_focus_strong", title: "Focus ring", desc: "A ring outside the focused window (on top of the border)", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Windows", key: "niri:window-rule|geometry-corner-radius", def: Lit::N(0.0), icon: "rounded_corner", title: "Window corners", desc: "How round the windows are", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Niri },
    Row { page: "Windows", key: "windows.opacity", def: Lit::N(1.0), icon: "opacity", title: "Window opacity", desc: "How solid app windows are. Below 100 % you see the wallpaper through them", ctl: Ctl::Number { from: 0.3, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Windows", key: "windows.opacityUnfocused", def: Lit::N(1.0), icon: "opacity", title: "Other windows' opacity", desc: "The windows you're not using", ctl: Ctl::Number { from: 0.3, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::When(not_sway) },
    // (which apps have one: a row each, in dyn_rows. Kept as windows.appOpacity (#97))
    Row { page: "Windows", key: "winapp:find", def: Lit::S(""), icon: "apps", title: "An app's own opacity", desc: "Look an app up to give it its own, whatever the ones above say. Its row then comes in below", ctl: Ctl::Field { placeholder: "Find an app" }, show: Show::Always },
    // (which apps have a rule: a row each, apprules.rs. Kept as windows.apps)
    Row { page: "Entries", key: "ownapp:add", def: Lit::S(""), icon: "add_circle", title: "Add an entry", desc: "A command, a script or a website of yours, shown as an app: in the launcher, Start and the dock, on every desktop", ctl: Ctl::FieldBtn { placeholder: "htop, ~/backup.sh, example.org", label: "Add", icon: "add" }, show: Show::Always },
    Row { page: "AppRules", key: "apprule:find", def: Lit::S(""), icon: "apps", title: "Add an app", desc: "Look an app up, then say where its windows open and how. It holds on every desktop, from the next window it opens", ctl: Ctl::Field { placeholder: "Find an app" }, show: Show::Always },
    Row { page: "AppRules", key: "windows.appsFollow", def: Lit::B(true), icon: "moving", title: "Go along to its workspace", desc: "When an app opens on another workspace, you're taken there. Off: it opens there quietly and you stay where you are", ctl: Ctl::Toggle, show: Show::When(some_app_rule) },
    Row { page: "Windows", key: "niri-off:recent-windows", def: Lit::B(true), icon: "tab", title: "Window switcher", desc: "Alt+Tab (Alt+Shift+Tab back) shows every window, most recent first, with live previews; let go of Alt to switch. Off: Alt+Tab just goes back to the last window", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Windows", key: "alttab.theme", def: Lit::B(true), icon: "palette", title: "In the theme's look", desc: "The chosen window is outlined in your accent colour, with your corners; it follows the wallpaper and theme", ctl: Ctl::Toggle, show: Show::All(&[Show::Niri, Show::NiriLacks("recent-windows|off")]) },
    Row { page: "Windows", key: "niri:recent-windows/previews|max-height", def: Lit::N(480.0), icon: "photo_size_select_large", title: "Preview size", desc: "How big each window's preview is", ctl: Ctl::Choice(&[(Lit::N(320.0), "Small"), (Lit::N(480.0), "Medium"), (Lit::N(640.0), "Large")]), show: Show::All(&[Show::Niri, Show::NiriLacks("recent-windows|off")]) },
    Row { page: "Windows", key: "niri:recent-windows|open-delay-ms", def: Lit::N(150.0), icon: "timer", title: "Show after", desc: "A quick Alt+Tab just switches to the last window; held this long, the switcher shows", ctl: Ctl::Number { from: 0.0, to: 1000.0, step: 10.0, scale: 1.0, unit: "ms", zero: "" }, show: Show::All(&[Show::Niri, Show::NiriLacks("recent-windows|off")]) },
    Row { page: "Input", key: "niri:input/keyboard|repeat-delay", def: Lit::N(600.0), icon: "timer", title: "Repeat delay", desc: "How long a key is held before it repeats", ctl: Ctl::Number { from: 50.0, to: 3000.0, step: 25.0, scale: 1.0, unit: "ms", zero: "" }, show: Show::Niri },
    Row { page: "Input", key: "niri:input/keyboard|repeat-rate", def: Lit::N(25.0), icon: "fast_forward", title: "Repeat rate", desc: "", ctl: Ctl::Number { from: 1.0, to: 200.0, step: 1.0, scale: 1.0, unit: "/s", zero: "" }, show: Show::Niri },
    Row { page: "Input", key: "niri-flag:input/keyboard|numlock", def: Lit::B(false), icon: "dialpad", title: "Num Lock on at login", desc: "", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Input", key: "niri:input/mouse|accel-speed", def: Lit::N(0.0), icon: "mouse", title: "Mouse speed", desc: "0 is normal; down to −1 slower, up to 1 faster", ctl: Ctl::Number { from: -1.0, to: 1.0, step: 0.05, scale: 1.0, unit: "", zero: "" }, show: Show::Niri },
    Row { page: "Input", key: "niri-flat:input/mouse", def: Lit::B(false), icon: "trending_flat", title: "No acceleration", desc: "The pointer moves exactly as far as the mouse (good for games)", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Input", key: "niri:input/mouse|scroll-factor", def: Lit::N(1.0), icon: "unfold_more", title: "Mouse scroll speed", desc: "How far one notch of the wheel scrolls, everywhere (apps and Monolith). 1× is normal", ctl: Ctl::Number { from: 0.1, to: 5.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Niri },
    Row { page: "Input", key: "niri-flag:input/mouse|natural-scroll", def: Lit::B(false), icon: "swap_vert", title: "Natural scrolling (mouse)", desc: "", ctl: Ctl::Toggle, show: Show::Niri },
    // (the pointer going away by itself: Monolith's own two settings, given to the compositor as
    // they change, main.rs: Hyprland's cursor:inactive_timeout, niri's hide-after-inactive-ms)
    Row { page: "Input", key: "", def: Lit::Null, icon: "mouse", title: "Mouse buttons as shortcuts", desc: "The buttons at your mouse's side open an app, close a window or do any other shortcut", ctl: Ctl::Button { label: "Open", act: "go:keybinds" }, show: Show::When(not_drift) },
    Row { page: "Input", key: "input.hidePointer", def: Lit::B(false), icon: "visibility_off", title: "Hide the pointer when it's still", desc: "It goes away after a moment without moving and comes back as soon as the mouse moves", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Input", key: "input.hidePointerAfter", def: Lit::N(3.0), icon: "timer", title: "Hide after", desc: "How long the pointer stays still before it goes", ctl: Ctl::Number { from: 0.5, to: 60.0, step: 0.5, scale: 1.0, unit: "s", zero: "" }, show: Show::Is("input.hidePointer", Lit::B(false), Lit::B(true)) },
    // (Umbriel alone binds a modifier by itself: a tap of Super opens the launcher there, as
    // Umbriel's own config has it for its shell. A switch, for those it gets in the way of)
    Row { page: "Search", key: "niri-flag:umbriel|super-tap", def: Lit::B(false), icon: "keyboard_command_key", title: "Super key opens the launcher", desc: "A tap of the Super key by itself opens and closes the launcher (Super + Space and Super + Z always do)", ctl: Ctl::Toggle, show: Show::When(on_umbriel) },
    Row { page: "Input", key: "niri-flag:input/touchpad|tap", def: Lit::B(false), icon: "touch_app", title: "Tap to click", desc: "", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Input", key: "niri-flag:input/touchpad|natural-scroll", def: Lit::B(false), icon: "swap_vert", title: "Natural scrolling (touchpad)", desc: "", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Input", key: "niri-flag:input/touchpad|dwt", def: Lit::B(false), icon: "keyboard_hide", title: "Off while typing", desc: "", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Input", key: "niri:input/touchpad|accel-speed", def: Lit::N(0.0), icon: "speed", title: "Touchpad speed", desc: "", ctl: Ctl::Number { from: -1.0, to: 1.0, step: 0.05, scale: 1.0, unit: "", zero: "" }, show: Show::Niri },
    Row { page: "Animations", key: "theme.smoothSailing", def: Lit::B(false), icon: "sailing", title: "Smooth sailing", desc: "When you log in, the bar glides in from its edge, the desktop's widgets rise in one after another and the dock comes up last (once per login; restarting the shell doesn't play it again)", ctl: Ctl::Toggle, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "Animations", key: "theme.goodbyeStyle", def: Lit::S("glow"), icon: "power_settings_new", title: "Goodbye", desc: "What plays when you shut down, restart, log out or go to sleep", ctl: Ctl::Choice(&[(Lit::S("glow"), "Glow"), (Lit::S("quiet"), "Quiet"), (Lit::S("tv"), "Old TV"), (Lit::S("iris"), "Iris"), (Lit::S("blinds"), "Blinds"), (Lit::S("pixels"), "Pixels")]), show: Show::Always },
    Row { page: "Animations", key: "theme.goodbyeInk", def: Lit::S(""), icon: "format_color_text", title: "Goodbye's words", desc: "Their colour: the style's own (white, TV's green), white, your accent or a colour of yours", ctl: Ctl::Choice(&[(Lit::S(""), "The style's"), (Lit::S("white"), "White"), (Lit::S("accent"), "Accent"), (Lit::S("own"), "Your colour")]), show: Show::Always },
    Row { page: "Animations", key: "theme.goodbyeInkHex", def: Lit::S("#ffffff"), icon: "colorize", title: "Your colour", desc: "As #rrggbb", ctl: Ctl::Field { placeholder: "#ffffff" }, show: Show::Is("theme.goodbyeInk", Lit::S(""), Lit::S("own")) },
    Row { page: "Animations", key: "", def: Lit::Null, icon: "play_circle", title: "Try the goodbye", desc: "Plays it now; nothing shuts down", ctl: Ctl::Button { label: "Preview", act: "goodbye.preview" }, show: Show::Always },
    Row { page: "Animations", key: "theme.animSpeed", def: Lit::N(1.0), icon: "speed", title: "Speed", desc: "How fast menus and pop-ups move", ctl: Ctl::Number { from: 0.25, to: 3.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "Animations", key: "theme.animIntensity", def: Lit::N(1.0), icon: "waves", title: "Intensity", desc: "How lively things move: how far bounces overshoot and how far things travel. 0 keeps every animation but with no overshoot", ctl: Ctl::Number { from: 0.0, to: 1.5, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "Animations", key: "niri-off:animations", def: Lit::B(true), icon: "animation", title: "Window animations", desc: "Off: windows, workspaces and the overview move at once", ctl: Ctl::Toggle, show: Show::Niri },
    Row { page: "Animations", key: "niri-speed:animations", def: Lit::N(1.0), icon: "speed", title: "Overall speed", desc: "Every window animation at once (niri's slowdown is 1 ÷ this). Each one's own speed is below", ctl: Ctl::Number { from: 0.1, to: 10.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::All(&[Show::Niri, Show::NiriLacks("animations|off")]) },
    Row { page: "Capture", key: "capture.quality", def: Lit::N(92.0), icon: "high_quality", title: "Quality", desc: "", ctl: Ctl::Number { from: 40.0, to: 100.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::Not("capture.format", Lit::S("png"), Lit::S("png")) },
    Row { page: "Capture", key: "capture.editor", def: Lit::S("builtin"), icon: "edit", title: "Editor", desc: "What edits a screenshot", ctl: Ctl::Choice(&[(Lit::S("builtin"), "Monolith"), (Lit::S("satty"), "Satty"), (Lit::S("swappy"), "Swappy")]), show: Show::Always },
    Row { page: "Capture", key: "capture.delay", def: Lit::N(0.0), icon: "timer_3", title: "Delay in the Capture page", desc: "Area and Screen there wait this long first (a menu that has to be open). Also: monolith capture-in <seconds>", ctl: Ctl::Choice(&[(Lit::N(0.0), "None"), (Lit::N(3.0), "3 s"), (Lit::N(5.0), "5 s"), (Lit::N(10.0), "10 s")]), show: Show::Always },
    Row { page: "Search", key: "", def: Lit::Null, icon: "delete_sweep", title: "Forget what it learned", desc: "Start the ranking over", ctl: Ctl::Button { label: "Forget", act: "launches.reset" }, show: Show::Always },
    Row { page: "Search", key: "search.height", def: Lit::N(0.0), icon: "height", title: "Height", desc: "How tall the launcher is", ctl: Ctl::Number { from: 0.0, to: 1400.0, step: 10.0, scale: 1.0, unit: "px", zero: "Auto" }, show: Show::When(classic_launcher) },
    Row { page: "Search", key: "search.favColumns", def: Lit::N(6.0), icon: "grid_view", title: "Favourites per row", desc: "", ctl: Ctl::Number { from: 2.0, to: 12.0, step: 1.0, scale: 1.0, unit: "", zero: "" }, show: Show::When(fav_above) },
    Row { page: "Search", key: "search.favSideColumns", def: Lit::N(2.0), icon: "view_column", title: "Favourites per row (beside the apps)", desc: "How wide their column is", ctl: Ctl::Number { from: 1.0, to: 4.0, step: 1.0, scale: 1.0, unit: "", zero: "" }, show: Show::When(fav_beside) },
    Row { page: "Dock", key: "dock.show", def: Lit::S("empty"), icon: "visibility", title: "When it shows", desc: "Dodge windows: out of the way while a window is where it sits. Touching its edge always brings it (the bar has the same choices: Bar → When it shows)", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("dodge"), "Dodge windows"), (Lit::S("empty"), "On empty workspaces"), (Lit::S("edge"), "Only when you touch the edge")]), show: Show::Always },
    Row { page: "Dock", key: "", def: Lit::Null, icon: "push_pin", title: "Pinned apps", desc: "Right-click an app in the dock to pin or unpin it. Reset puts back the default list", ctl: Ctl::Button { label: "Reset", act: "dock.pinned.reset" }, show: Show::Always },
    Row { page: "SysMon", key: "sysmon.dropdown", def: Lit::B(true), icon: "monitoring", title: "Clicking the bar's stats", desc: "", ctl: Ctl::Choice(&[(Lit::B(true), "Dropdown"), (Lit::B(false), "Control center")]), show: Show::Always },
    Row { page: "SysMon", key: "sysmon.card", def: Lit::S(""), icon: "developer_board", title: "Graphics card", desc: "Which one's numbers are shown. Automatic: the one that's working hardest", ctl: Ctl::DynChoice("gpus"), show: Show::When(several_cards) },
    Row { page: "SysMon", key: "sysmon.warn.on", def: Lit::B(false), icon: "warning", title: "Warn me", desc: "A notification (it shows even over games and through Do Not Disturb) when one of these is at or over its line for about ten seconds (a moment under doesn't start the count again). Said again every five minutes while it stays over, or once it's been fine for a minute and goes over again", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "SysMon", key: "", def: Lit::Null, icon: "science", title: "Try it", desc: "Send a warning now, with the numbers as they are, to see how one looks", ctl: Ctl::Button { label: "Send", act: "sysmon.warn.test" }, show: Show::Always },
    Row { page: "SysMon", key: "sysmon.warn.mem", def: Lit::N(95.0), icon: "data_usage", title: "Memory over", desc: "", ctl: Ctl::Number { from: 50.0, to: 100.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::Is("sysmon.warn.on", Lit::B(false), Lit::B(true)) },
    Row { page: "SysMon", key: "sysmon.warn.vram", def: Lit::N(95.0), icon: "developer_board", title: "Video memory over", desc: "", ctl: Ctl::Number { from: 50.0, to: 100.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::Is("sysmon.warn.on", Lit::B(false), Lit::B(true)) },
    Row { page: "SysMon", key: "sysmon.warn.cpuTemp", def: Lit::N(90.0), icon: "thermostat", title: "CPU hotter than", desc: "", ctl: Ctl::Number { from: 60.0, to: 110.0, step: 1.0, scale: 1.0, unit: "°C", zero: "" }, show: Show::Is("sysmon.warn.on", Lit::B(false), Lit::B(true)) },
    Row { page: "SysMon", key: "sysmon.warn.gpuTemp", def: Lit::N(90.0), icon: "device_thermostat", title: "GPU hotter than", desc: "", ctl: Ctl::Number { from: 60.0, to: 110.0, step: 1.0, scale: 1.0, unit: "°C", zero: "" }, show: Show::Is("sysmon.warn.on", Lit::B(false), Lit::B(true)) },
    Row { page: "MenuOpening", key: "theme.menuInSpeed", def: Lit::N(1.0), icon: "open_in_full", title: "Opening speed", desc: "", ctl: Ctl::Number { from: 0.25, to: 4.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "MenuOpening", key: "theme.menuOutSpeed", def: Lit::N(1.0), icon: "close_fullscreen", title: "Closing speed", desc: "", ctl: Ctl::Number { from: 0.25, to: 4.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "MenuOpening", key: "theme.fxSpeed", def: Lit::N(1.0), icon: "auto_awesome", title: "Style effect speed", desc: "", ctl: Ctl::Number { from: 0.25, to: 3.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::All(&[Show::Not("theme.animations", Lit::B(true), Lit::B(false)), Show::When(crate::pages::has_fx)]) },
    Row { page: "MenuOpening", key: "menus.turn", def: Lit::S("liquid"), icon: "water_drop", title: "One menu into another", desc: "Open a menu while another is there (the control center, the launcher, Settings, AppImages) and how the one gives way to the other. Absorbed: it becomes the other like a drop, out of the frame and back into it with the Frame bar. Normal: it glides straight there, and one with the Frame bar just goes, as before", ctl: Ctl::Choice(&[(Lit::S("liquid"), "Absorbed"), (Lit::S("glide"), "Normal"), (Lit::S("off"), "Off")]), show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "SettingsWin", key: "menus.settingsLook", def: Lit::S("islands"), icon: "settings", title: "Settings window", desc: "How this window is laid out. Every setting is in each of them", ctl: Ctl::Gallery("setwin"), show: Show::Always },
    Row { page: "SettingsWin", key: "menus.settingsAs", def: Lit::S("menu"), icon: "select_window", title: "Opens as", desc: "A menu over your windows, or an app of its own: in Alt+Tab and the dock, tiled and moved like any window, and there until you close it", ctl: Ctl::Choice(&[(Lit::S("menu"), "Menu"), (Lit::S("app"), "App window")]), show: Show::Always },
    Row { page: "SettingsWin", key: "", def: Lit::Null, icon: "open_in_full", title: "Size of the windows", desc: "Drag a corner or a side of Settings, AppImages or Clips, and it stays that size. A double click on a corner puts it back", ctl: Ctl::Button { label: "Put all back", act: "menus.sizes.reset" }, show: Show::Always },
    Row { page: "SettingsWin", key: "", def: Lit::Null, icon: "ads_click", title: "Your desktop is the menu", desc: "A label on your bar, dock, widgets and windows, right where they are. Press one and Settings opens there. For a key of your own: monolith point, or Keyboard shortcuts", ctl: Ctl::Button { label: "Show", act: "point" }, show: Show::Always },
    Row { page: "SettingsWin", key: "", def: Lit::Null, icon: "terminal", title: "The whole shell like this", desc: "The Terminal style: the bar, the menus and everything else drawn as a terminal draws too", ctl: Ctl::Button { label: "Use it", act: "style:terminal" }, show: Show::When(term_only) },
    Row { page: "SettingsWin", key: "", def: Lit::Null, icon: "notes", title: "The whole shell on paper", desc: "The Paper style: the bar, the menus and everything else on paper too", ctl: Ctl::Button { label: "Use it", act: "style:paper" }, show: Show::When(cards_only) },
    Row { page: "SettingsWin", key: "menus.islandBack", def: Lit::S("forest"), icon: "layers", title: "Behind the pieces", desc: "A forest, a desert at night, your style's plain background, or nothing: only the pieces, over your desktop", ctl: Ctl::Choice(&[(Lit::S("forest"), "Forest"), (Lit::S("desert"), "Desert"), (Lit::S("plain"), "Plain"), (Lit::S("none"), "Nothing")]), show: Show::When(islands) },
    Row { page: "SettingsWin", key: "menus.lookBack", def: Lit::S("own"), icon: "layers", title: "Behind it", desc: "What this layout has of its own, a forest, or a desert at night", ctl: Ctl::Choice(&[(Lit::S("own"), "Its own"), (Lit::S("forest"), "Forest"), (Lit::S("desert"), "Desert")]), show: Show::When(others) },
    Row { page: "SettingsWin", key: "menus.desertSky", def: Lit::S("still"), icon: "star", title: "Desert sky", desc: "Stars that shine and dim, and now and then one that falls", ctl: Ctl::Choice(&[(Lit::S("still"), "Nothing moves"), (Lit::S("stars"), "Moving stars")]), show: Show::When(deserted) },
    Row { page: "SettingsWin", key: "menus.forestSky", def: Lit::S("still"), icon: "rainy", title: "Forest sky", desc: "Stars that shine and dim and now and then fall, or rain", ctl: Ctl::Choice(&[(Lit::S("still"), "Nothing moves"), (Lit::S("stars"), "Moving stars"), (Lit::S("rain"), "Rain")]), show: Show::When(wooded) },
    Row { page: "SettingsWin", key: "menus.islandSolid", def: Lit::N(0.94), icon: "opacity", title: "How solid the pieces are", desc: "Lower shows more of what's behind them. At 0 only what's on them is left", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 2.0, scale: 0.01, unit: "%", zero: "Invisible" }, show: Show::When(islands) },
    Row { page: "SettingsWin", key: "menus.islandBlur", def: Lit::B(false), icon: "blur_on", title: "Blur behind the pieces", desc: "What's behind them is soft. It shows as soon as the pieces aren't fully solid", ctl: Ctl::Toggle, show: Show::When(islands_over) },
    Row { page: "SettingsWin", key: "menus.lookSolid", def: Lit::N(0.8), icon: "opacity", title: "How solid it is", desc: "Lower shows more of what's behind it", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 2.0, scale: 0.01, unit: "%", zero: "Invisible" }, show: Show::When(others_scene) },
    Row { page: "SettingsWin", key: "menus.lookBlur", def: Lit::B(false), icon: "blur_on", title: "Blur the background", desc: "What's behind it is soft. It shows as soon as it isn't fully solid", ctl: Ctl::Toggle, show: Show::When(others_scene) },
    Row { page: "HubLook", key: "menus.hubLook", def: Lit::S("classic"), icon: "page_info", title: "Control center", desc: "Its pages listed down the side or along the top, every one in the same menu. Classic is how it always was", ctl: Ctl::Gallery("hubwin"), show: Show::Always },
    Row { page: "HubLook", key: "menus.hubList", def: Lit::S("normal"), icon: "menu_open", title: "Width of the list", desc: "The list of pages at the side", ctl: Ctl::Choice(&[(Lit::S("narrow"), "Narrow"), (Lit::S("normal"), "Normal"), (Lit::S("wide"), "Wide")]), show: Show::When(hub_side) },
    Row { page: "HubLook", key: "menus.hubTurn", def: Lit::S("slide"), icon: "swipe_right", title: "From page to page", desc: "The new page slides in card by card, or the one fades into the other", ctl: Ctl::Choice(&[(Lit::S("slide"), "Slide"), (Lit::S("blend"), "Fade")]), show: Show::When(hub_newer) },
    Row { page: "HubLook", key: "menus.hubSong", def: Lit::S("right"), icon: "music_note", title: "The song on Controls", desc: "Which side its card is on", ctl: Ctl::Choice(&[(Lit::S("left"), "Left"), (Lit::S("right"), "Right")]), show: Show::When(hub_newer) },
    Row { page: "HubLook", key: "menus.hubChip", def: Lit::B(true), icon: "memory", title: "The processor with depth", desc: "Monitor's chip, a column for each of its threads. Off: plain bars", ctl: Ctl::Toggle, show: Show::When(hub_newer) },
    Row { page: "HubLook", key: "menus.hubPillars", def: Lit::B(true), icon: "water_drop", title: "Glass pillars", desc: "Overview's CPU and memory, filled like glasses. Off: plain bars", ctl: Ctl::Toggle, show: Show::When(hub_newer) },
    Row { page: "HubLook", key: "menus.hubWaves", def: Lit::B(true), icon: "waves", title: "Waves on Media", desc: "A sheet of waves that moves with the sound. Off: plain bars", ctl: Ctl::Toggle, show: Show::When(hub_newer) },
    Row { page: "Menus", key: "menus.hangLook", def: Lit::S("same"), icon: "layers", title: "Hanging from the bar", desc: "", ctl: Ctl::Choice(&[(Lit::S("same"), "Same colour as the bar"), (Lit::S("under"), "Darker, behind the bar")]), show: Show::When(bar_hangs) },
    Row { page: "Menus", key: "menus.edgeMotion", def: Lit::S("slide"), icon: "swipe_right", title: "Out of the bar or a side", desc: "How a menu comes out of the bar or a side of the screen", ctl: Ctl::Choice(&[(Lit::S("slide"), "Slides out whole"), (Lit::S("unroll"), "Unrolls")]), show: Show::Always },
    Row { page: "Menus", key: "menus.position", def: Lit::S("center"), icon: "open_in_new", title: "Floating", desc: "Where a menu not hanging from the bar opens", ctl: Ctl::Choice(&[(Lit::S("center"), "Middle of the screen"), (Lit::S("top-center"), "Top, under the bar"), (Lit::S("bottom"), "Bottom"), (Lit::S("left"), "Left side"), (Lit::S("right"), "Right side")]), show: Show::Always },
    Row { page: "Menus", key: "menus.scrollSpeed", def: Lit::N(1.6), icon: "menu_open", title: "Menu scroll speed", desc: "How far one notch scrolls Monolith's menus, Settings and lists, on top of the mouse scroll speed. 1× is normal", ctl: Ctl::Number { from: 0.25, to: 4.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Always },
    Row { page: "Menus", key: "menus.clickAway", def: Lit::B(false), icon: "ads_click", title: "Close on a click outside", desc: "A click outside the hub, Settings, AppImages or the sidebar closes it. Off: they stay open while you use other apps, so you can drag files out of them; close them with their key, Escape or their button", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "QuickAccess", key: "quick.edgeSize", def: Lit::N(2.0), icon: "line_weight", title: "Edge thickness", desc: "How wide the strip along the edge is that brings it out", ctl: Ctl::Choice(&[(Lit::N(1.0), "1 px"), (Lit::N(2.0), "2 px"), (Lit::N(3.0), "3 px"), (Lit::N(4.0), "4 px"), (Lit::N(6.0), "6 px"), (Lit::N(8.0), "8 px")]), show: Show::Always },
    Row { page: "Fastfetch", key: "", def: Lit::Null, icon: "settings_backup_restore", title: "Deleted presets", desc: "Monolith's own that you deleted", ctl: Ctl::Button { label: "Bring back", act: "fastfetch.restore" }, show: Show::When(crate::pages::ff_gone) },
    Row { page: "Fastfetch", key: "", def: Lit::Null, icon: "sports_baseball", title: "Pokes", desc: "", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Fastfetch", key: "fastfetch.pokes", def: Lit::S(""), icon: "favorite", title: "Your favourite", desc: "A Pokémon's name, like pikachu. Empty: a random one in each new terminal", ctl: Ctl::Field { placeholder: "Random" }, show: Show::Always },
    Row { page: "Fastfetch", key: "fastfetch.pokesShiny", def: Lit::B(false), icon: "auto_awesome", title: "Shiny", desc: "Your favourite in its shiny colours", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Fastfetch", key: "fastfetch.pokesSize", def: Lit::S("normal"), icon: "aspect_ratio", title: "Pokémon size", desc: "How big it is in your terminal. One too wide for the window is made smaller till it fits", ctl: Ctl::Choice(&[(Lit::S("small"), "Small"), (Lit::S("normal"), "Normal"), (Lit::S("large"), "Large"), (Lit::S("huge"), "Huge")]), show: Show::Always },
    Row { page: "Fastfetch", key: "", def: Lit::Null, icon: "download", title: "Get the Pokémon", desc: "Installs krabby, a sprite tool, with Rust's cargo (in a terminal, for you only: no password)", ctl: Ctl::Button { label: "Get", act: "pokes.get" }, show: Show::When(crate::pages::pokes_missing) },
    Row { page: "Fastfetch", key: "fastfetch.defaultColors", def: Lit::B(false), icon: "format_color_reset", title: "Fastfetch's own colours", desc: "Off: its logo in your colours", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Colours", key: "", def: Lit::Null, icon: "refresh", title: "Reapply colours", desc: "If an app lost its colours", ctl: Ctl::Button { label: "Reapply", act: "colours.apply" }, show: Show::Always },
    Row { page: "Styles", key: "theme.style", def: Lit::S("material"), icon: "style", title: "The shell's look", desc: "", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Styles", key: "look:themefilter", def: Lit::S(""), icon: "", title: "", desc: "", ctl: Ctl::Field { placeholder: "Find a colour theme" }, show: Show::Always },
    Row { page: "Colours", key: "apps.kitty", def: Lit::B(false), icon: "terminal", title: "Kitty", desc: "The terminal's background, text and 16 colours (open windows change at once)", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Colours", key: "apps.gtk", def: Lit::B(false), icon: "web_asset", title: "GTK apps", desc: "GTK 3 and GTK 4 / libadwaita apps: accent, window and card colours (apps pick it up when they open)", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Colours", key: "apps.qt", def: Lit::B(false), icon: "widgets", title: "Qt apps", desc: "Qt apps through qt6ct and qt5ct (needs QT_QPA_PLATFORMTHEME=qt6ct, which Monolith sets in its own sessions)", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Colours", key: "apps.greySelection", def: Lit::B(false), icon: "format_color_reset", title: "Grey selections", desc: "What's picked or under the pointer in Qt and GTK apps (Luciole, Dolphin, Thunar…) in a soft grey instead of your accent colour", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:browser", def: Lit::S(""), icon: "language", title: "Web browser", desc: "Links and web pages", ctl: Ctl::DynChoice("defapp:browser"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:files", def: Lit::S(""), icon: "folder_open", title: "File manager", desc: "Folders, and \"Show in folder\"", ctl: Ctl::DynChoice("defapp:files"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:editor", def: Lit::S(""), icon: "edit_note", title: "Text editor", desc: "Plain text, notes, logs, scripts and settings files", ctl: Ctl::DynChoice("defapp:editor"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:video", def: Lit::S(""), icon: "movie", title: "Video player", desc: "MP4, MKV, WebM and other videos", ctl: Ctl::DynChoice("defapp:video"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:music", def: Lit::S(""), icon: "music_note", title: "Music player", desc: "MP3, FLAC, Ogg and other audio files", ctl: Ctl::DynChoice("defapp:music"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:images", def: Lit::S(""), icon: "image", title: "Image viewer", desc: "PNG, JPEG, WebP, GIF and other pictures", ctl: Ctl::DynChoice("defapp:images"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:pdf", def: Lit::S(""), icon: "picture_as_pdf", title: "PDF viewer", desc: "PDF documents", ctl: Ctl::DynChoice("defapp:pdf"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:mail", def: Lit::S(""), icon: "mail", title: "Email", desc: "Email links (mailto:)", ctl: Ctl::DynChoice("defapp:mail"), show: Show::Always },
    Row { page: "DefaultApps", key: "defapp:archives", def: Lit::S(""), icon: "folder_zip", title: "Archive manager", desc: "ZIP, 7z, RAR and tar archives", ctl: Ctl::DynChoice("defapp:archives"), show: Show::Always },
    Row { page: "BarLayout", key: "", def: Lit::Null, icon: "desktop_windows", title: "Desktop mode is on", desc: "The taskbar is your bar, in its style, at the taskbar's edge with the apps in its middle; what you change here is kept (place and height come back when it's off)", ctl: Ctl::Button { label: "Open", act: "go:desktopmode" }, show: Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "bar.position", def: Lit::S("top"), icon: "vertical_split", title: "Position", desc: "", ctl: Ctl::Choice(&[(Lit::S("top"), "Top"), (Lit::S("bottom"), "Bottom"), (Lit::S("left"), "Left side"), (Lit::S("right"), "Right side")]), show: Show::Not("desktop.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "desktop.edge", def: Lit::S("dock"), icon: "vertical_split", title: "Position", desc: "The taskbar's edge", ctl: Ctl::Choice(&[(Lit::S("dock"), "Where the dock is"), (Lit::S("bar"), "Where the bar is"), (Lit::S("bottom"), "Bottom"), (Lit::S("top"), "Top"), (Lit::S("left"), "Left side"), (Lit::S("right"), "Right side")]), show: Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "bar.show", def: Lit::S("always"), icon: "visibility", title: "When it shows", desc: "", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("dodge"), "Dodge windows"), (Lit::S("edge"), "Only when you touch the edge")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.margin", def: Lit::N(8.0), icon: "vertical_align_top", title: "Space from the edge", desc: "How far the floating bar sits from the edge of the screen", ctl: Ctl::Number { from: 0.0, to: 40.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::When(|v| matches!(v["bar"]["style"].as_str().unwrap_or("island"), "solid" | "modular")) },
    Row { page: "BarLayout", key: "bar.frameWidth", def: Lit::N(8.0), icon: "border_outer", title: "Border width", desc: "The frame round the screen", ctl: Ctl::Number { from: 2.0, to: 40.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Is("bar.style", Lit::S("island"), Lit::S("frame")) },
    Row { page: "BarLayout", key: "bar.frameRadius", def: Lit::N(20.0), icon: "rounded_corner", title: "Border's inside corners", desc: "", ctl: Ctl::Number { from: 0.0, to: 60.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Is("bar.style", Lit::S("island"), Lit::S("frame")) },
    Row { page: "BarLayout", key: "bar.outline", def: Lit::S("style"), icon: "border_style", title: "Outline", desc: "A line round the bar (with Frame, round the frame too)", ctl: Ctl::Choice(&[(Lit::S("style"), "The style's"), (Lit::S("off"), "Off"), (Lit::S("accent"), "Accent colour"), (Lit::S("text"), "Text colour"), (Lit::S("subtle"), "Subtle")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.outlineWidth", def: Lit::N(2.0), icon: "line_weight", title: "Outline width", desc: "", ctl: Ctl::Number { from: 1.0, to: 8.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Always },
    Row { page: "BarLayout", key: "bar.frameOutline", def: Lit::S("style"), icon: "border_style", title: "Frame outline", desc: "", ctl: Ctl::Choice(&[(Lit::S("style"), "The style's"), (Lit::S("off"), "Off"), (Lit::S("accent"), "Accent colour"), (Lit::S("text"), "Text colour"), (Lit::S("subtle"), "Subtle")]), show: Show::Is("bar.style", Lit::S("island"), Lit::S("frame")) },
    Row { page: "BarLayout", key: "bar.frameOutlineWidth", def: Lit::N(2.0), icon: "line_weight", title: "Outline width", desc: "", ctl: Ctl::Number { from: 1.0, to: 8.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Is("bar.style", Lit::S("island"), Lit::S("frame")) },
    Row { page: "BarLayout", key: "bar.radius", def: Lit::B(false), icon: "rounded_corner", title: "Its own roundness", desc: "Off: the theme's", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "BarLayout", key: "bar:radiuspx", def: Lit::N(14.0), icon: "rounded_corner", title: "Roundness", desc: "", ctl: Ctl::Number { from: 0.0, to: 40.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::When(bar_own_radius) },
    Row { page: "BarLayout", key: "bar.lengthMode", def: Lit::S("fit"), icon: "width", title: "Length", desc: "", ctl: Ctl::Choice(&[(Lit::S("fit"), "Fit"), (Lit::S("percent"), "% of screen"), (Lit::S("px"), "Pixels")]), show: Show::All(&[Show::Not("bar.style", Lit::S("island"), Lit::S("frame")), Show::Not("desktop.enabled", Lit::B(false), Lit::B(true))]) },
    Row { page: "BarLayout", key: "desktop.lengthMode", def: Lit::S("fit"), icon: "width", title: "Length", desc: "The taskbar's", ctl: Ctl::Choice(&[(Lit::S("fit"), "Fit"), (Lit::S("percent"), "% of screen"), (Lit::S("px"), "Pixels")]), show: Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "bar.length", def: Lit::N(1.0), icon: "percent", title: "Share of the screen", desc: "Centred; it never gets shorter than its modules", ctl: Ctl::Number { from: 0.2, to: 1.0, step: 0.01, scale: 1.0, unit: "%", zero: "" }, show: Show::All(&[Show::Not("desktop.enabled", Lit::B(false), Lit::B(true)), Show::Is("bar.lengthMode", Lit::S("fit"), Lit::S("percent"))]) },
    Row { page: "BarLayout", key: "desktop.length", def: Lit::N(1.0), icon: "percent", title: "Share of the screen", desc: "Centred; it never gets shorter than its modules", ctl: Ctl::Number { from: 0.2, to: 1.0, step: 0.01, scale: 1.0, unit: "%", zero: "" }, show: Show::All(&[Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)), Show::Is("desktop.lengthMode", Lit::S("fit"), Lit::S("percent"))]) },
    Row { page: "BarLayout", key: "bar.lengthPx", def: Lit::N(1600.0), icon: "straighten", title: "Length in pixels", desc: "Centred; never shorter than its modules or longer than the screen", ctl: Ctl::Number { from: 200.0, to: 7680.0, step: 10.0, scale: 1.0, unit: "px", zero: "" }, show: Show::All(&[Show::Not("desktop.enabled", Lit::B(false), Lit::B(true)), Show::Is("bar.lengthMode", Lit::S("fit"), Lit::S("px"))]) },
    Row { page: "BarLayout", key: "desktop.lengthPx", def: Lit::N(1600.0), icon: "straighten", title: "Length in pixels", desc: "Centred; never shorter than its modules or longer than the screen", ctl: Ctl::Number { from: 200.0, to: 7680.0, step: 10.0, scale: 1.0, unit: "px", zero: "" }, show: Show::All(&[Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)), Show::Is("desktop.lengthMode", Lit::S("fit"), Lit::S("px"))]) },
    Row { page: "BarLayout", key: "bar.minWidth", def: Lit::N(600.0), icon: "expand", title: "At least this long", desc: "It grows from here as modules need more room", ctl: Ctl::Number { from: 200.0, to: 2000.0, step: 10.0, scale: 1.0, unit: "px", zero: "" }, show: Show::All(&[Show::Not("bar.style", Lit::S("island"), Lit::S("frame")), Show::Is("bar.lengthMode", Lit::S("fit"), Lit::S("fit"))]) },
    Row { page: "BarLayout", key: "", def: Lit::Null, icon: "monitor", title: "Screens with a bar", desc: "Bar → Bar & dock per screen", ctl: Ctl::Button { label: "Open", act: "go:barscreens" }, show: Show::Always },
    Row { page: "BarLayout", key: "bar.clock.seconds", def: Lit::B(false), icon: "timer", title: "Seconds", desc: "Hours, minutes and seconds", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "BarLayout", key: "bar.clock.stackTime", def: Lit::B(false), icon: "view_agenda", title: "Hours over minutes", desc: "The time stacked in lines instead of one row (the plain and pill clocks)", ctl: Ctl::Toggle, show: Show::When(|v| matches!(v["bar"]["clock"]["theme"].as_str().unwrap_or("digital"), "digital" | "pill" | "")) },
    Row { page: "BarLayout", key: "bar.clock.hour12", def: Lit::B(false), icon: "schedule", title: "12-hour time", desc: "With AM / PM", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "BarLayout", key: "bar.clock.dateLayout", def: Lit::S("stacked"), icon: "splitscreen", title: "Date layout", desc: "", ctl: Ctl::Choice(&[(Lit::S("stacked"), "Stacked"), (Lit::S("inline"), "One line")]), show: Show::Is("bar.clock.date", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "bar.clock.weekday", def: Lit::B(false), icon: "event", title: "Day of the week", desc: "Its name with the date", ctl: Ctl::Toggle, show: Show::Is("bar.clock.date", Lit::B(false), Lit::B(true)) },
    Row { page: "BarLayout", key: "bar.net.dropdown", def: Lit::B(true), icon: "lan", title: "A click opens", desc: "The network's menu under it, or the control center's Network page", ctl: Ctl::Choice(&[(Lit::B(true), "Dropdown"), (Lit::B(false), "Control center")]), show: Show::Always },
    Row { page: "BarLayout", key: "sysmon.dropdown", def: Lit::B(true), icon: "monitoring", title: "A click opens", desc: "The system monitor under it, or the control center's Monitor tab", ctl: Ctl::Choice(&[(Lit::B(true), "Dropdown"), (Lit::B(false), "Control center")]), show: Show::Always },
    Row { page: "BarLayout", key: "sysmon.card", def: Lit::S(""), icon: "developer_board", title: "Graphics card", desc: "Which one's numbers are shown. Automatic: the one that's working hardest", ctl: Ctl::DynChoice("gpus"), show: Show::When(several_cards) },
    Row { page: "About", key: "", def: Lit::Null, icon: "waving_hand", title: "Welcome tour", desc: "The first-launch setup again", ctl: Ctl::Button { label: "Show it", act: "welcome" }, show: Show::Always },
    Row { page: "About", key: "", def: Lit::Null, icon: "content_copy", title: "Copy as Nix", desc: "Your settings as NixOS's programs.monolith.settings, copied to paste into your configuration", ctl: Ctl::Button { label: "Copy", act: "nix.copy" }, show: Show::When(on_nixos) },
    Row { page: "About", key: "", def: Lit::Null, icon: "keyboard_command_key", title: "Keybinds", desc: "Every keybind is on the Keys page", ctl: Ctl::Button { label: "Open", act: "keys" }, show: Show::Always },
    Row { page: "Colours", key: "", def: Lit::Null, icon: "dark_mode", title: "Dark or light apps", desc: "Apps that only follow dark or light: Appearance → Dark mode, font & icons", ctl: Ctl::Button { label: "Open", act: "go:appearance" }, show: Show::Always },
    Row { page: "Dock", key: "", def: Lit::Null, icon: "desktop_windows", title: "Desktop mode is on", desc: "The dock is the taskbar's apps while it's on (pinned apps and the icons' look still come from here)", ctl: Ctl::Button { label: "Open", act: "go:desktopmode" }, show: Show::Is("desktop.enabled", Lit::B(false), Lit::B(true)) },
    Row { page: "Dock", key: "dock.iconTint", def: Lit::B(false), icon: "format_color_fill", title: "Tint colour", desc: "Off: the theme's accent colour", ctl: Ctl::Toggle, show: Show::When(dock_tinted) },
    Row { page: "Dock", key: "dock.colour", def: Lit::B(false), icon: "colors", title: "Its own colour", desc: "Off: the theme's. The outline takes a shade of it", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Dock", key: "dock.outlineColour", def: Lit::B(false), icon: "palette", title: "Outline colour", desc: "Off: the theme's, or a shade of the dock's own colour", ctl: Ctl::Toggle, show: Show::Is("dock.border", Lit::B(true), Lit::B(true)) },
    Row { page: "Dock", key: "dock.badges", def: Lit::B(false), icon: "notifications_active", title: "Notification badges", desc: "A bubble on an app's icon with how many of its notifications you haven't looked at yet. Opening the app clears it, and so does clearing them in the notification list", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Dock", key: "dock.badgeColour", def: Lit::B(false), icon: "format_color_fill", title: "Badge colour", desc: "Off: the theme's accent colour", ctl: Ctl::Toggle, show: Show::When(dock_badged) },
    Row { page: "Dock", key: "dock.badgesOff", def: Lit::Null, icon: "notifications_off", title: "Apps without a badge", desc: "Pick the ones to leave out", ctl: Ctl::Multi("dockapps"), show: Show::When(dock_badged) },
    Row { page: "Dock", key: "dock.radius", def: Lit::B(false), icon: "rounded_corner", title: "Its own roundness", desc: "Off: the theme's", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Dock", key: "dock:radiuspx", def: Lit::N(24.0), icon: "", title: "", desc: "", ctl: Ctl::Number { from: 0.0, to: 80.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::When(dock_own_radius) },
    Row { page: "Fastfetch", key: "", def: Lit::Null, icon: "terminal", title: "Fastfetchlings", desc: "The system info a new terminal shows (fastfetch). Pick a preset below; New makes your own. It takes the wallpaper's colours unless you keep fastfetch's own", ctl: Ctl::Buttons(&[Btn { label: "New", icon: "add", act: "fastfetch.new", primary: false, danger: false }, Btn { label: "Reload", icon: "refresh", act: "ff.reload", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Osd", key: "osd.enabled", def: Lit::B(true), icon: "featured_video", title: "Show a pop-up", desc: "A small pill when you change the volume, keyboard layout, Caps Lock or Num Lock", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "QuickAccess", key: "", def: Lit::Null, icon: "draw", title: "Whiteboard", desc: "The Draw tool's drawing on the whole screen: its own page of settings", ctl: Ctl::Button { label: "Open", act: "go:whiteboard" }, show: Show::Always },
    Row { page: "Hud", key: "gaming.overlay", def: Lit::B(false), icon: "speed", title: "Performance overlay", desc: "Over everything, clicks go through it. Works with game mode or without", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Hud", key: "gaming.overlayWhen", def: Lit::S("always"), icon: "sports_esports", title: "Shown", desc: "", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("game"), "While game mode is on")]), show: Show::Is("gaming.overlay", Lit::B(false), Lit::B(true)) },
    Row { page: "Hud", key: "", def: Lit::Null, icon: "info", title: "The frame rate can't be told here", desc: "Only Bedrock tells it to Monolith: those three stay off the overlay on another desktop, or until you log in again after updating", ctl: Ctl::Info, show: Show::When(no_frames) },
    Row { page: "Hud", key: "", def: Lit::Null, icon: "open_with", title: "Where the overlay is", desc: "Drag it on the screen itself", ctl: Ctl::Buttons(&[Btn { label: "Move it", icon: "open_with", act: "hud.move", primary: true, danger: false }, Btn { label: "Back to its corner", icon: "restart_alt", act: "hud.back", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Hud", key: "gaming.hud.screen", def: Lit::S(""), icon: "monitor", title: "The overlay's screen", desc: "", ctl: Ctl::DynChoice("screens"), show: Show::When(many_screens) },
    Row { page: "Hud", key: "gaming.hud.layout", def: Lit::S("list"), icon: "view_agenda", title: "Side by side or in rows", desc: "", ctl: Ctl::Choice(&[(Lit::S("list"), "In rows"), (Lit::S("line"), "Side by side")]), show: Show::Always },
    Row { page: "Hud", key: "gaming.hud.size", def: Lit::N(1.0), icon: "open_in_full", title: "The overlay's size", desc: "", ctl: Ctl::Number { from: 50.0, to: 300.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Hud", key: "gaming.hud.opacity", def: Lit::N(0.85), icon: "opacity", title: "Behind the numbers", desc: "0%: only the numbers", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Hud", key: "gaming.hud.colour", def: Lit::S("accent"), icon: "palette", title: "The overlay's colour", desc: "The names' and the graph's", ctl: Ctl::Choice(&[(Lit::S("accent"), "Accent"), (Lit::S("primary"), "Primary"), (Lit::S("secondary"), "Secondary"), (Lit::S("tertiary"), "Tertiary"), (Lit::S("text"), "Text"), (Lit::S("white"), "White")]), show: Show::Always },
    Row { page: "Hud", key: "gaming.hud.labels", def: Lit::B(true), icon: "label", title: "Names before the numbers", desc: "CPU, GPU…", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Pad", key: "gaming.keys", def: Lit::B(false), icon: "keyboard", title: "Keys on screen", desc: "The keys you pick, lit while you press them, and how many a second. For any game, with game mode or without. Nothing you type is kept", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Pad", key: "gaming.keysWhen", def: Lit::S("always"), icon: "sports_esports", title: "Shown", desc: "", ctl: Ctl::Choice(&[(Lit::S("always"), "Always"), (Lit::S("game"), "While game mode is on")]), show: Show::Is("gaming.keys", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "pad-add", def: Lit::Null, icon: "add", title: "Add a key", desc: "Click, then press them one after the other. Esc when you're done", ctl: Ctl::Keybind, show: Show::Always },
    Row { page: "Pad", key: "", def: Lit::Null, icon: "mouse", title: "Add a mouse button", desc: "", ctl: Ctl::Buttons(&[Btn { label: "Left", icon: "", act: "pad.add.272", primary: false, danger: false }, Btn { label: "Right", icon: "", act: "pad.add.273", primary: false, danger: false }, Btn { label: "Middle", icon: "", act: "pad.add.274", primary: false, danger: false }, Btn { label: "Side 1", icon: "", act: "pad.add.275", primary: false, danger: false }, Btn { label: "Side 2", icon: "", act: "pad.add.276", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Pad", key: "", def: Lit::Null, icon: "view_agenda", title: "Start from", desc: "In place of the keys there are now. The letters are for typing: whoever sees your screen can read along, passwords too", ctl: Ctl::Buttons(&[Btn { label: "The letters", icon: "", act: "pad.set.letters", primary: false, danger: false }, Btn { label: "osu!", icon: "", act: "pad.set.osu", primary: false, danger: false }, Btn { label: "4 keys", icon: "", act: "pad.set.4k", primary: false, danger: false }, Btn { label: "7 keys", icon: "", act: "pad.set.7k", primary: false, danger: false }, Btn { label: "WASD", icon: "", act: "pad.set.wasd", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.cat", def: Lit::B(false), icon: "bongocat", title: "Bongo cat", desc: "A cat over the keys that taps the ones you press. The bar has one too: Bar → Layout & modules → Bongo cat", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.catKind", def: Lit::S("4k"), icon: "bongocat", title: "Which cat", desc: "4 and 7 keys: the keys you picked, from left to right. The first two show every key you press: whoever sees your screen can read along, passwords too", ctl: Ctl::Choice(&[(Lit::S("mouse"), "Follows the mouse"), (Lit::S("keyboard"), "Full keyboard"), (Lit::S("4k"), "4 keys"), (Lit::S("7k"), "7 keys"), (Lit::S("own"), "Monolith's own")]), show: Show::Is("gaming.pad.cat", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.catOnly", def: Lit::B(false), icon: "visibility_off", title: "Only the cat", desc: "Without the keys under it", ctl: Ctl::Toggle, show: Show::When(real_cat) },
    Row { page: "Pad", key: "gaming.pad.catFur", def: Lit::S("white"), icon: "palette", title: "The cat's fur", desc: "", ctl: Ctl::Choice(&[(Lit::S("white"), "White"), (Lit::S("black"), "Black"), (Lit::S("ginger"), "Ginger"), (Lit::S("grey"), "Grey"), (Lit::S("accent"), "Accent"), (Lit::S("text"), "Like the text")]), show: Show::When(own_cat) },
    Row { page: "Pad", key: "gaming.pad.numbers", def: Lit::Null, icon: "speed", title: "Numbers under the keys", desc: "KPS: keys a second", ctl: Ctl::Multi("padnums"), show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.under", def: Lit::S("count"), icon: "percent", title: "On each key", desc: "", ctl: Ctl::Choice(&[(Lit::S("count"), "Times pressed"), (Lit::S("kps"), "Its own KPS"), (Lit::S("none"), "Nothing")]), show: Show::Always },
    Row { page: "Pad", key: "", def: Lit::Null, icon: "restart_alt", title: "Count from zero", desc: "Also: monolith overlay keys reset, for a shortcut of your own", ctl: Ctl::Button { label: "Reset", act: "pad.reset" }, show: Show::Always },
    Row { page: "Pad", key: "", def: Lit::Null, icon: "open_with", title: "Where the keys are", desc: "Drag them on the screen itself", ctl: Ctl::Buttons(&[Btn { label: "Move them", icon: "open_with", act: "pad.move", primary: true, danger: false }, Btn { label: "Back to their corner", icon: "restart_alt", act: "pad.back", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.screen", def: Lit::S(""), icon: "monitor", title: "The keys' screen", desc: "", ctl: Ctl::DynChoice("screens"), show: Show::When(many_screens) },
    Row { page: "Pad", key: "gaming.pad.size", def: Lit::N(1.0), icon: "open_in_full", title: "The keys' size", desc: "", ctl: Ctl::Number { from: 50.0, to: 300.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.opacity", def: Lit::N(0.85), icon: "opacity", title: "Behind the keys", desc: "0%: only the letters", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.colour", def: Lit::S("accent"), icon: "palette", title: "The keys' colour", desc: "", ctl: Ctl::Choice(&[(Lit::S("accent"), "Accent"), (Lit::S("primary"), "Primary"), (Lit::S("secondary"), "Secondary"), (Lit::S("tertiary"), "Tertiary"), (Lit::S("text"), "Text"), (Lit::S("white"), "White")]), show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.fade", def: Lit::B(true), icon: "gradient", title: "Keys fade out when you let go", desc: "Off: a key goes dark the moment you let go", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.trail", def: Lit::B(false), icon: "trending_up", title: "A trail from each key", desc: "Marks that rise while you hold it", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Pad", key: "gaming.pad.trailSpeed", def: Lit::N(125.0), icon: "speed", title: "Trail speed", desc: "How fast the marks rise", ctl: Ctl::Number { from: 25.0, to: 1500.0, step: 25.0, scale: 1.0, unit: "px/s", zero: "" }, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailHeight", def: Lit::N(150.0), icon: "height", title: "Trail height", desc: "How far up they go before they're gone", ctl: Ctl::Number { from: 50.0, to: 600.0, step: 10.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailWidth", def: Lit::N(0.76), icon: "width", title: "Trail width", desc: "Of the key's own", ctl: Ctl::Number { from: 5.0, to: 100.0, step: 1.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailColour", def: Lit::S("keys"), icon: "palette", title: "Trail colour", desc: "", ctl: Ctl::Choice(&[(Lit::S("keys"), "Like the keys"), (Lit::S("accent"), "Accent"), (Lit::S("primary"), "Primary"), (Lit::S("secondary"), "Secondary"), (Lit::S("tertiary"), "Tertiary"), (Lit::S("text"), "Text"), (Lit::S("white"), "White")]), show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailStrong", def: Lit::N(0.75), icon: "opacity", title: "Trail strength", desc: "Lower: more see-through", ctl: Ctl::Number { from: 5.0, to: 100.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailFades", def: Lit::B(true), icon: "gradient", title: "Trail fades out", desc: "Fainter the higher it gets. Off: one strength all the way up", ctl: Ctl::Toggle, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Pad", key: "gaming.pad.trailRound", def: Lit::B(false), icon: "rounded_corner", title: "Round ends on the trail", desc: "", ctl: Ctl::Toggle, show: Show::Is("gaming.pad.trail", Lit::B(false), Lit::B(true)) },
    Row { page: "Input", key: "", def: Lit::Null, icon: "keyboard_hide", title: "Virtual keyboard", desc: "Keys on the screen for a mouse or a finger, typing into the app in use on your own keyboard layout. Also a module for the bar and the dock, and monolith keyboard for a keybind", ctl: Ctl::Button { label: "Open", act: "osk" }, show: Show::Always },
    Row { page: "Input", key: "osk.size", def: Lit::N(1.0), icon: "open_in_full", title: "Virtual keyboard's size", desc: "Never wider than the screen. Or drag its edges and corners, with the resize button on the keyboard", ctl: Ctl::Number { from: 50.0, to: 250.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Input", key: "osk.tall", def: Lit::N(1.0), icon: "height", title: "Virtual keyboard's key height", desc: "Taller or flatter keys, for the same width", ctl: Ctl::Number { from: 40.0, to: 250.0, step: 5.0, scale: 0.01, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "Input", key: "osk.float", def: Lit::B(false), icon: "open_with", title: "Virtual keyboard floats", desc: "Move it anywhere by the line at its top. Off: at the bottom of the screen", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Input", key: "osk.room", def: Lit::B(true), icon: "dock_to_bottom", title: "Windows make room for it", desc: "Off: it covers what's under it", ctl: Ctl::Toggle, show: Show::Is("osk.float", Lit::B(false), Lit::B(false)) },
    Row { page: "Input", key: "osk.fkeys", def: Lit::B(false), icon: "keyboard_command_key", title: "F keys on the virtual keyboard", desc: "A row with F1 to F12 and Print Screen", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "clips.on", def: Lit::B(false), icon: "movie", title: "Keep the last moments of the screen", desc: "Always ready to be saved as a clip with a key. Nothing leaves this computer, and nothing is saved until you press it. Never while the screen is locked", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "", def: Lit::Null, icon: "info", title: "gpu-screen-recorder isn't installed", desc: "It does the keeping: install the package gpu-screen-recorder with your package manager. Fedora and Debian don't have it themselves; its own page says how to get it there. On NixOS: programs.gpu-screen-recorder.enable = true", ctl: Ctl::Button { label: "Its page", act: "clips.get" }, show: Show::When(clips_missing) },
    Row { page: "Clips", key: "", def: Lit::Null, icon: "info", title: "The recorder may not look at the screen yet", desc: "Its helper needs a right that its package gives it on most systems. Once, in a terminal: sudo setcap cap_sys_admin+ep \"$(command -v gsr-kms-server)\"", ctl: Ctl::Button { label: "Copy it", act: "clips.right" }, show: Show::When(clips_no_right) },
    Row { page: "Clips", key: "", def: Lit::Null, icon: "folder_open", title: "Your clips", desc: "Watch them, keep a part, cut one out, copy them or get a link", ctl: Ctl::Button { label: "Open", act: "clips" }, show: Show::Always },
    Row { page: "Clips", key: "clips.seconds", def: Lit::N(60.0), icon: "timer", title: "How much is kept", desc: "The longest a clip can be. A key can save less of it", ctl: Ctl::Choice(&[(Lit::N(15.0), "15 seconds"), (Lit::N(30.0), "30 seconds"), (Lit::N(60.0), "1 minute"), (Lit::N(120.0), "2 minutes"), (Lit::N(300.0), "5 minutes"), (Lit::N(600.0), "10 minutes"), (Lit::N(1200.0), "20 minutes")]), show: Show::Always },
    Row { page: "Clips", key: "clips.when", def: Lit::S("always"), icon: "sports_esports", title: "Kept", desc: "In games: while Game mode is on or something is fullscreen, and for a moment after", ctl: Ctl::Choice(&[(Lit::S("always"), "All the time"), (Lit::S("games"), "Only in games")]), show: Show::Always },
    Row { page: "Clips", key: "clips.screen", def: Lit::S(""), icon: "monitor", title: "The screen that's kept", desc: "", ctl: Ctl::DynChoice("screens"), show: Show::When(many_screens) },
    Row { page: "Clips", key: "clips.store", def: Lit::S("ram"), icon: "memory", title: "Kept in", desc: "Memory is gentler on the drive; the drive is for long clips on a computer with little memory", ctl: Ctl::Choice(&[(Lit::S("ram"), "Memory"), (Lit::S("disk"), "The drive")]), show: Show::Always },
    Row { page: "Clips", key: "clips.size", def: Lit::S(""), icon: "aspect_ratio", title: "A clip's size", desc: "Never bigger than the screen", ctl: Ctl::Choice(&[(Lit::S(""), "The screen's own"), (Lit::S("1440"), "1440p"), (Lit::S("1080"), "1080p"), (Lit::S("720"), "720p")]), show: Show::Always },
    Row { page: "Clips", key: "clips.fps", def: Lit::N(60.0), icon: "speed", title: "Frames a second", desc: "", ctl: Ctl::Choice(&[(Lit::N(30.0), "30"), (Lit::N(60.0), "60"), (Lit::N(120.0), "120"), (Lit::N(144.0), "144")]), show: Show::Always },
    Row { page: "Clips", key: "clips.quality", def: Lit::S("high"), icon: "high_quality", title: "A clip's quality", desc: "Higher takes more memory, and its files are bigger", ctl: Ctl::Choice(&[(Lit::S("medium"), "Good"), (Lit::S("high"), "High"), (Lit::S("best"), "Best")]), show: Show::Always },
    Row { page: "Clips", key: "clips.sound", def: Lit::B(true), icon: "volume_up", title: "The computer's sound", desc: "", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "clips.mic", def: Lit::B(false), icon: "mic", title: "Your microphone", desc: "In the clip with the rest: what you say is heard in it. It can be left out of a version you make later", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "clips.mute", def: Lit::S(""), icon: "volume_off", title: "Apps that stay out of it", desc: "Not heard in clips: their names with commas between them, like discord, spotify", ctl: Ctl::Field { placeholder: "None" }, show: Show::Always },
    Row { page: "Clips", key: "clips.hud", def: Lit::B(false), icon: "speed", title: "The performance overlay in clips", desc: "Drawn on the clip when it's saved, not on your screen, where and as Performance overlay has it. Saving takes a little longer", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "clips.pad", def: Lit::B(false), icon: "keyboard", title: "Your keys in clips", desc: "The same for the ones in Keys on screen. Only those keys are noted, only for as long as is kept", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Clips", key: "", def: Lit::Null, icon: "info", title: "Shown on your screen as well", desc: "What's switched on under Performance overlay or Keys on screen is on the screen, so it's in the clip anyway", ctl: Ctl::Info, show: Show::When(clips_seen) },
    Row { page: "Clips", key: "clips.folder", def: Lit::S(""), icon: "folder", title: "Clips folder", desc: "Where saved clips go", ctl: Ctl::Field { placeholder: "~/Videos/Clips" }, show: Show::Always },
    Row { page: "Clips", key: "clips.most", def: Lit::N(0.0), icon: "hard_drive", title: "Room for clips", desc: "Over it the oldest go to the trash, never a favourite, and never a video Clips didn't make", ctl: Ctl::Choice(&[(Lit::N(0.0), "No limit"), (Lit::N(5.0), "5 GB"), (Lit::N(10.0), "10 GB"), (Lit::N(25.0), "25 GB"), (Lit::N(50.0), "50 GB"), (Lit::N(100.0), "100 GB")]), show: Show::Always },
    Row { page: "Clips", key: "", def: Lit::Null, icon: "terminal", title: "Any length", desc: "monolith clip  ·  monolith clip 45 (the last 45 seconds)  ·  monolith clip mark  ·  monolith clip record  ·  monolith clips (the window)", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Board", key: "", def: Lit::Null, icon: "draw", title: "Whiteboard", desc: "Draw, write and point things out on the whole screen: on paper, or over the apps you have open. The same drawing as Quick access's Draw tool", ctl: Ctl::Button { label: "Open", act: "whiteboard" }, show: Show::Always },
    Row { page: "Board", key: "", def: Lit::Null, icon: "keyboard", title: "From a keybind", desc: "monolith whiteboard  ·  monolith whiteboard over", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Board", key: "board.paper", def: Lit::S("theme"), icon: "wallpaper", title: "Background", desc: "Over your apps: no paper, you draw on top of what's open and can still use it", ctl: Ctl::Choice(&[(Lit::S("theme"), "Theme"), (Lit::S("white"), "White"), (Lit::S("black"), "Black"), (Lit::S("glass"), "Over your apps")]), show: Show::Always },
    Row { page: "Board", key: "board.size", def: Lit::S("full"), icon: "open_in_full", title: "Size", desc: "The whole screen, or a board in the middle of it (a click beside it closes it)", ctl: Ctl::Choice(&[(Lit::S("full"), "Whole screen"), (Lit::S("card"), "In the middle")]), show: Show::Not("board.paper", Lit::S("theme"), Lit::S("glass")) },
    Row { page: "Board", key: "board.bar", def: Lit::S("bottom"), icon: "toolbar", title: "Where the tools are", desc: "The bar of tools, with what the one in hand can be set to beside it", ctl: Ctl::Choice(&[(Lit::S("bottom"), "Bottom"), (Lit::S("top"), "Top"), (Lit::S("left"), "Left"), (Lit::S("right"), "Right")]), show: Show::Always },
    Row { page: "Board", key: "board.tips", def: Lit::B(true), icon: "label_outline", title: "Names of the tools", desc: "A button's name and key when you point at it", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Board", key: "board.start", def: Lit::S("last"), icon: "edit", title: "Starts with", desc: "The tool in hand when it opens; its colour and thickness are always the last ones", ctl: Ctl::Choice(&[(Lit::S("last"), "The last tool"), (Lit::S("pen"), "Pen"), (Lit::S("select"), "Select")]), show: Show::Always },
    Row { page: "Board", key: "board.smooth", def: Lit::S("some"), icon: "line_curve", title: "Smooth pen lines", desc: "Evens out a shaky hand or a mouse once you let go", ctl: Ctl::Choice(&[(Lit::S("off"), "Off"), (Lit::S("some"), "A little"), (Lit::S("lots"), "A lot")]), show: Show::Always },
    Row { page: "Board", key: "quick.drawGrid", def: Lit::S("dots"), icon: "grid_on", title: "Grid", desc: "Moves and zooms with the drawing; it's never in a saved picture", ctl: Ctl::Choice(&[(Lit::S("off"), "Off"), (Lit::S("dots"), "Dots"), (Lit::S("lines"), "Lines")]), show: Show::Always },
    Row { page: "Board", key: "quick.drawSnap", def: Lit::B(false), icon: "grid_guides", title: "Snap to the grid", desc: "Lines, shapes and what you move land on it", ctl: Ctl::Toggle, show: Show::Not("quick.drawGrid", Lit::S("dots"), Lit::S("off")) },
    Row { page: "Board", key: "board.folder", def: Lit::S(""), icon: "folder", title: "Folder", desc: "Where saved drawings go", ctl: Ctl::Field { placeholder: "~/Pictures/Drawings" }, show: Show::Always },
    Row { page: "Board", key: "board.savePaper", def: Lit::B(true), icon: "image", title: "Background in saved pictures", desc: "Off: only the drawing, see-through round it", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Board", key: "board.keepInk", def: Lit::B(false), icon: "layers", title: "Keep what's drawn over your apps", desc: "For the next time, until you clear it or Monolith restarts. Off: it's gone when you close it. Drawings on paper are always kept", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Board", key: "", def: Lit::Null, icon: "keyboard_command_key", title: "Keys", desc: "1 to 9 and 0, or V P H L A R O T N E M: the tools  ·  B: background and grid  ·  Shift: straight lines, even shapes, more than one thing  ·  Tab: hide the tools  ·  F: show all of it  ·  F11: its size  ·  [ and ]: to the back, to the front", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Search", key: "", def: Lit::Null, icon: "visibility_off", title: "Hide apps from the launcher", desc: "In Apps in the launcher", ctl: Ctl::Button { label: "Open", act: "go:apps" }, show: Show::Always },
    Row { page: "Software", key: "software.appimages", def: Lit::S(""), icon: "folder", title: "AppImage folder", desc: "Where dropped AppImages go", ctl: Ctl::Field { placeholder: "~/Appimages" }, show: Show::Always },
    Row { page: "Software", key: "", def: Lit::Null, icon: "upload_file", title: "The AppImages window", desc: "Drop an AppImage on it and it's set up like an installed app (Mod+I, or AppImages in the launcher)", ctl: Ctl::Button { label: "Open", act: "appimages" }, show: Show::Always },
    Row { page: "SysMon", key: "", def: Lit::Null, icon: "toolbar", title: "What the bar shows", desc: "CPU, memory, temperatures, GPU and video memory: Bar → Layout & modules → System stats", ctl: Ctl::Button { label: "Open", act: "go:bar" }, show: Show::Always },
    Row { page: "WallPlaylist", key: "", def: Lit::Null, icon: "star", title: "Favourites", desc: "Star wallpapers in the picker", ctl: Ctl::Button { label: "Open", act: "wallpaper.pick" }, show: Show::Always },
    Row { page: "Windows", key: "", def: Lit::Null, icon: "animation", title: "Window animations", desc: "How fast windows, workspaces and the overview move: in Animations → Speeds & windows", ctl: Ctl::Button { label: "Open", act: "go:animations" }, show: Show::Always },
    Row { page: "Capture", key: "niri-shotdir", def: Lit::S(""), icon: "folder", title: "Screenshot folder", desc: "Where screenshots are saved (Monolith's and niri's own)", ctl: Ctl::Field { placeholder: "~/Pictures/Screenshots" }, show: Show::Niri },
    Row { page: "Input", key: "kb:switch", def: Lit::S("none"), icon: "translate", title: "Switch language with", desc: "The keys that change to the next keyboard language", ctl: Ctl::Choice(KB_SWITCH), show: Show::Always },
    Row { page: "Input", key: "kb:main", def: Lit::Null, icon: "keyboard", title: "Main keyboard language", desc: "The one every session starts with. The others are a switch away: the control center's keyboard tile, or the keys below", ctl: Ctl::DynChoice("kblayouts"), show: Show::Always },
    Row { page: "Input", key: "kb:layouts", def: Lit::Null, icon: "language", title: "Keyboard languages", desc: "Pick one to add it, or to take it out when it's in (four at most)", ctl: Ctl::DynChoice("kblayouts"), show: Show::Always },
    Row { page: "Appearance", key: "niri:cursor|xcursor-size", def: Lit::N(24.0), icon: "arrow_selector_tool", title: "Cursor", desc: "Its size", ctl: Ctl::Number { from: 8.0, to: 128.0, step: 2.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Niri },
    Row { page: "DesktopMode", key: "", def: Lit::Null, icon: "minimize", title: "Minimising", desc: "Click an app on the taskbar to minimise its window, and again to bring it back. Right-click it for its windows, maximise and close", ctl: Ctl::Info, show: Show::Always },
    Row { page: "DesktopMode", key: "", def: Lit::Null, icon: "info", title: "Your bar and dock", desc: "Desktop mode doesn't change their settings: the taskbar keeps your bar's style (Bar → Style), and it only stands in for where the bar is, how tall it is and its middle while it's on. They're as you left them when it's off", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Search", key: "", def: Lit::Null, icon: "keyboard", title: "What you can type", desc: "Search: apps.  > runs a command.  : emojis.  / or ~ files.  Any page: just type to search.", ctl: Ctl::Info, show: Show::Always },
    // (#101: a cursor theme from a downloaded archive; the packs Monolith brings are there already)
    Row { page: "Appearance", key: "", def: Lit::Null, icon: "folder_zip", title: "From a downloaded file", desc: "A cursor theme as it was downloaded, from gnome-look.org or anywhere else (.tar.gz, .tar.xz, .zip)", ctl: Ctl::Buttons(&[Btn { label: "Pick", icon: "file_open", act: "look.addcursorfile", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Appearance", key: "theme.font", def: Lit::S(""), icon: "font_download", title: "Font", desc: "Used everywhere in the shell", ctl: Ctl::DynChoice("fonts"), show: Show::Always },
    Row { page: "Appearance", key: "", def: Lit::Null, icon: "interests", title: "Icons", desc: "", ctl: Ctl::Buttons(&[Btn { label: "", icon: "add", act: "look.addicons", primary: false, danger: false }]), show: Show::Always },
    Row { page: "Phone", key: "", def: Lit::Null, icon: "link", title: "Pair over Wi-Fi", desc: "Once for each phone (Android 11 and newer): asks for the address and the code under Pair device with pairing code", ctl: Ctl::Button { label: "Pair", act: "phone.pair" }, show: Show::Always },
    Row { page: "Hotspot", key: "", def: Lit::Null, icon: "wifi_tethering", title: "Wi-Fi hotspot", desc: "This computer's internet for your phone, with a QR code to join. Switched in the network menu, under Wi-Fi", ctl: Ctl::Button { label: "Open", act: "hotspot.open" }, show: Show::Always },
    Row { page: "Hotspot", key: "hotspot.name", def: Lit::S(""), icon: "edit", title: "Its name", desc: "What others see in their list of networks. From the next time it's switched on", ctl: Ctl::Field { placeholder: "Monolith" }, show: Show::Always },
    Row { page: "Hotspot", key: "hotspot.band", def: Lit::S(""), icon: "wifi", title: "Band", desc: "2.4 GHz reaches further and every phone has it, 5 GHz is faster", ctl: Ctl::Choice(&[(Lit::S(""), "Automatic"), (Lit::S("bg"), "2.4 GHz"), (Lit::S("a"), "5 GHz")]), show: Show::Always },
    Row { page: "Lights", key: "lights.on", def: Lit::B(false), icon: "lightbulb", title: "Lights in the accent colour", desc: "Your keyboard's, mouse's and case's RGB lights follow Monolith's colour, through OpenRGB. Off again, they're as they were before", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Lights", key: "lights.deep", def: Lit::B(true), icon: "palette", title: "Deeper colour", desc: "Lights show a soft colour as almost white: made stronger for them", ctl: Ctl::Toggle, show: Show::When(|v| v["lights"]["on"] == true) },
    Row { page: "Lights", key: "lights.brightness", def: Lit::N(1.0), icon: "brightness_medium", title: "Brightness", desc: "", ctl: Ctl::Number { from: 0.1, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::When(|v| v["lights"]["on"] == true) },
    Row { page: "KeySounds", key: "keysounds.on", def: Lit::B(false), icon: "keyboard", title: "Keyboard sounds", desc: "A sound with each key you press, in every app. Silent on the lock screen; what you type isn't kept", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "KeySounds", key: "keysounds.pack", def: Lit::S("thock"), icon: "library_music", title: "Sound pack", desc: "", ctl: Ctl::Choice(&[(Lit::S("thock"), "Thock"), (Lit::S("clicky"), "Clicky"), (Lit::S("soft"), "Soft"), (Lit::S("typewriter"), "Typewriter"), (Lit::S("bubble"), "Bubbles"), (Lit::S("custom"), "Your own folder")]), show: Show::Always },
    Row { page: "KeySounds", key: "keysounds.folder", def: Lit::S(""), icon: "folder", title: "Your folder", desc: "A pack made for Mechvibes, or sounds named key1 to key5, space, enter, back and up (.wav, .ogg, .mp3)", ctl: Ctl::Field { placeholder: "~/Music/keyboard" }, show: Show::When(|v| v["keysounds"]["pack"] == "custom") },
    Row { page: "KeySounds", key: "", def: Lit::Null, icon: "play_circle", title: "Hear it", desc: "A few words typed with this pack", ctl: Ctl::Button { label: "Play", act: "keysounds.demo" }, show: Show::Always },
    Row { page: "KeySounds", key: "keysounds.volume", def: Lit::N(0.5), icon: "volume_down", title: "Volume", desc: "It has a level of its own in the sound menu too, while you type", ctl: Ctl::Number { from: 0.05, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "KeySounds", key: "keysounds.up", def: Lit::B(true), icon: "arrow_upward", title: "Keys coming up too", desc: "A smaller sound as a key is let go", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "KeySounds", key: "keysounds.full", def: Lit::B(false), icon: "stadia_controller", title: "In full screen", desc: "Off: no sounds while a game or a film covers the screen", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Phone", key: "phone.address", def: Lit::S(""), icon: "wifi", title: "Address on Wi-Fi", desc: "The one Wireless debugging shows on the phone. Enter connects to it", ctl: Ctl::Field { placeholder: "192.168.1.40:37015" }, show: Show::Always },
    Row { page: "Phone", key: "phone.size", def: Lit::N(0.0), icon: "high_quality", title: "Picture", desc: "Lighter is smoother over a slow Wi-Fi", ctl: Ctl::Choice(&[(Lit::N(0.0), "As sharp as the phone"), (Lit::N(1600.0), "Lighter"), (Lit::N(1024.0), "Lightest")]), show: Show::Always },
    Row { page: "Phone", key: "phone.sound", def: Lit::B(true), icon: "volume_up", title: "Sound on this PC", desc: "The phone's sound comes out here while its screen is open (Android 11 and newer). Off: it stays on the phone", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Phone", key: "phone.watch", def: Lit::B(false), icon: "visibility", title: "Only look", desc: "The mouse and the keyboard don't reach the phone", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Phone", key: "", def: Lit::Null, icon: "keyboard", title: "From a keybind", desc: "monolith phone  ·  Phone screen in the launcher", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Devices", key: "wpctl:source", def: Lit::N(1.0), icon: "mic", title: "Microphone level", desc: "How loud you are to others", ctl: Ctl::Number { from: 0.0, to: 1.5, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always },
    Row { page: "LockScreen", key: "lock.animIn", def: Lit::S("theme"), icon: "lock", title: "Locking animation", desc: "How your desktop turns into the lock screen. The screen is locked first; this only plays on the locked screen", ctl: Ctl::Choice(LOCK_IN), show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "LockScreen", key: "lock.animOut", def: Lit::S("same"), icon: "lock_open", title: "Unlocking animation", desc: "Plays only after the right password or finger: the lock screen dissolves into your desktop", ctl: Ctl::Choice(LOCK_OUT), show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "LockScreen", key: "lock.animLength", def: Lit::N(1.0), icon: "timer", title: "Animation length", desc: "Longer or shorter than made (Animations → Speed counts too)", ctl: Ctl::Number { from: 0.3, to: 3.0, step: 0.05, scale: 1.0, unit: "×", zero: "" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "LockScreen", key: "", def: Lit::Null, icon: "play_circle", title: "Try the lock animation", desc: "Plays the way in and out over your desktop; nothing is locked", ctl: Ctl::Button { label: "Preview", act: "lock.preview" }, show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) },
    Row { page: "LockScreen", key: "lock.finger", def: Lit::B(true), icon: "fingerprint", title: "Unlock with your fingerprint", desc: "A finger enrolled on this computer opens the lock screen", ctl: Ctl::Toggle, show: Show::When(has_reader_tools) },
    Row { page: "General", key: "general.powerButtons", def: Lit::S("hold"), icon: "power_settings_new", title: "Power buttons", desc: "Sleep, log out, restart and power off, in the menus and on the lock screen", ctl: Ctl::Choice(&[(Lit::S("hold"), "Hold for a second"), (Lit::S("press"), "One press")]), show: Show::Always },
    Row { page: "LockScreen", key: "lock.passwordScreen", def: Lit::S(""), icon: "password", title: "Password box on", desc: "You can type on any screen: the others show the dots and point you to it", ctl: Ctl::DynChoice("screens"), show: Show::When(many_screens) },
    Row { page: "General", key: "weather:city", def: Lit::S(""), icon: "location_on", title: "Location", desc: "", ctl: Ctl::FieldBtn { placeholder: "Find a city", label: "From my connection", icon: "my_location" }, show: Show::Always },
    Row { page: "General", key: "", def: Lit::Null, icon: "visibility", title: "Show my location", desc: "Shows it for 3 seconds", ctl: Ctl::Button { label: "Show", act: "location.reveal" }, show: Show::When(crate::pages::place_set) },
    Row { page: "BarLayout", key: "bar.vis.roundness", def: Lit::N(1.0), icon: "rounded_corner", title: "Bar ends", desc: "", ctl: Ctl::Choice(&[(Lit::N(0.0), "Square"), (Lit::N(0.35), "Slightly round"), (Lit::N(0.7), "Round"), (Lit::N(1.0), "Fully round")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.vis.scale", def: Lit::N(1.0), icon: "expand", title: "How tall loud parts get", desc: "", ctl: Ctl::Choice(&[(Lit::N(0.5), "50 %"), (Lit::N(0.75), "75 %"), (Lit::N(1.0), "100 %"), (Lit::N(1.25), "125 %"), (Lit::N(1.5), "150 %")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.vis.rest", def: Lit::N(2.0), icon: "horizontal_rule", title: "Height when silent", desc: "", ctl: Ctl::Choice(&[(Lit::N(0.0), "0 px"), (Lit::N(1.0), "1 px"), (Lit::N(2.0), "2 px"), (Lit::N(3.0), "3 px"), (Lit::N(4.0), "4 px"), (Lit::N(6.0), "6 px")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.vis.smoothing", def: Lit::N(70.0), icon: "animation", title: "Movement", desc: "", ctl: Ctl::Choice(&[(Lit::N(0.0), "Instant"), (Lit::N(40.0), "Snappy"), (Lit::N(70.0), "Smooth"), (Lit::N(120.0), "Smoother"), (Lit::N(200.0), "Slow")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.vis.colour", def: Lit::S("accent"), icon: "palette", title: "Colour", desc: "", ctl: Ctl::Choice(&[(Lit::S("accent"), "Accent"), (Lit::S("primary"), "Primary"), (Lit::S("secondary"), "Secondary"), (Lit::S("tertiary"), "Tertiary"), (Lit::S("text"), "Text"), (Lit::S("white"), "White")]), show: Show::Always },
    Row { page: "BarLayout", key: "bar.vis.colour2", def: Lit::S(""), icon: "gradient", title: "Blend into", desc: "A second colour across the bars (none: one colour)", ctl: Ctl::Choice(&[(Lit::S(""), "None"), (Lit::S("accent"), "Accent"), (Lit::S("primary"), "Primary"), (Lit::S("secondary"), "Secondary"), (Lit::S("tertiary"), "Tertiary"), (Lit::S("text"), "Text"), (Lit::S("white"), "White")]), show: Show::Always },
    Row { page: "BarLayout", key: "", def: Lit::Null, icon: "tune", title: "What it hears", desc: "Input, sensitivity, frequencies and the equaliser are cava's settings, shared with the desktop visualiser widgets (their settings in the widget editor)", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Desktop", key: "", def: Lit::Null, icon: "dashboard_customize", title: "Desktop widgets", desc: "Drag, resize, add or take away the widgets on your desktops", ctl: Ctl::Button { label: "Edit the desktop", act: "widgets.desktop" }, show: Show::Always },
    Row { page: "Desktop", key: "", def: Lit::Null, icon: "widgets", title: "A widget of your own", desc: "Put one together from pieces: words, icons, pictures, rings, bars, graphs and buttons that do things", ctl: Ctl::Button { label: "Make a widget", act: "widgets.make" }, show: Show::Always },
    Row { page: "Desktop", key: "", def: Lit::Null, icon: "file_open", title: "A widget from a file", desc: "One somebody exported for you. It hangs with yours under Add widget, in Your own", ctl: Ctl::Button { label: "Import a widget", act: "widgets.import" }, show: Show::Always },
    Row { page: "LockScreen", key: "", def: Lit::Null, icon: "dashboard_customize", title: "Arrange the lock screen", desc: "Its parts, the password box and your widgets (drag them in the editor)", ctl: Ctl::Button { label: "Edit", act: "widgets.lock" }, show: Show::Always },
    // (the login screen, SDDM with Monolith's theme: what's behind it. The theme follows the desktop
    // by itself (makepal.rs → scripts/login_sync.py); these two were only in the installer's menu)
    Row { page: "Health", key: "health.daily", def: Lit::B(true), icon: "autorenew", title: "Look once a day", desc: "A while after you log in, quietly. You're told only when something that worked has stopped working", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Login", key: "login.background", def: Lit::S("wallpaper"), icon: "wallpaper", title: "Background", desc: "What's behind the login screen", ctl: Ctl::Choice(&[(Lit::S("wallpaper"), "Your wallpaper"), (Lit::S("mono"), "Wallpaper in greys"), (Lit::S("colours"), "Your colours"), (Lit::S("black"), "Black"), (Lit::S("picture"), "A picture of your own")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "", def: Lit::Null, icon: "image", title: "The picture", desc: "Shown behind the login screen instead of your wallpaper", ctl: Ctl::Buttons(LOGIN_PIC), show: Show::All(&[Show::When(login_theme), Show::Is("login.background", Lit::S("wallpaper"), Lit::S("picture"))]) },
    Row { page: "Login", key: "login.blur", def: Lit::S("strong"), icon: "blur_on", title: "Blur", desc: "How soft the picture behind it is", ctl: Ctl::Choice(&[(Lit::S("none"), "Sharp"), (Lit::S("soft"), "A little"), (Lit::S("strong"), "Strong")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.dim", def: Lit::N(50.0), icon: "contrast", title: "Shade", desc: "How dark it gets towards the bottom, so the words stay easy to read", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 5.0, scale: 1.0, unit: "%", zero: "None" }, show: Show::When(login_theme) },
    // (each full design's own parts: shown under the designs while that one is picked)
    Row { page: "Login", key: "login.part.Others", def: Lit::B(true), icon: "view_column", title: "The other accounts", desc: "Their cards, beside yours", ctl: Ctl::Toggle, show: Show::When(login_is_everyone) },
    Row { page: "Login", key: "login.part.Hint", def: Lit::B(true), icon: "label", title: "The line under a name", desc: "\"Last to log in\", \"Click to switch\"", ctl: Ctl::Toggle, show: Show::When(login_is_everyone) },
    Row { page: "Login", key: "login.part.Title", def: Lit::B(true), icon: "label", title: "The question", desc: "\"Where to?\", across the top", ctl: Ctl::Toggle, show: Show::When(login_is_whereto) },
    Row { page: "Login", key: "login.part.Pictures", def: Lit::B(true), icon: "image", title: "The desktops' pictures", desc: "How each one lays its windows out, drawn small", ctl: Ctl::Toggle, show: Show::When(login_is_whereto) },
    Row { page: "Login", key: "login.part.Says", def: Lit::B(true), icon: "label", title: "The line under a desktop", desc: "A few words on how it lays windows out", ctl: Ctl::Toggle, show: Show::When(login_is_whereto) },
    Row { page: "Login", key: "login.part.SameKeys", def: Lit::B(true), icon: "keyboard", title: "The same in all of them", desc: "The line under the question, about your keys and your desktop", ctl: Ctl::Toggle, show: Show::When(login_is_whereto) },
    Row { page: "Login", key: "login.part.Scene", def: Lit::B(true), icon: "wallpaper", title: "The desert and the moon", desc: "The design's own picture behind the slab", ctl: Ctl::Toggle, show: Show::When(login_is_monolith) },
    Row { page: "Login", key: "login.part.Slab", def: Lit::B(true), icon: "crop_square", title: "The slab", desc: "What the time and the password stand on", ctl: Ctl::Toggle, show: Show::When(login_is_monolith) },
    Row { page: "Login", key: "login.part.Line", def: Lit::B(true), icon: "horizontal_rule", title: "The line under the password", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_monolith) },
    Row { page: "Login", key: "login.part.Ground", def: Lit::B(true), icon: "dark_mode", title: "The dark ground", desc: "Behind the three panels", ctl: Ctl::Toggle, show: Show::When(login_is_panels) },
    Row { page: "Login", key: "login.part.Labels", def: Lit::B(true), icon: "label", title: "Words on the power buttons", desc: "Sleep, Restart, Power off beside their icons", ctl: Ctl::Toggle, show: Show::When(login_is_panels) },
    Row { page: "Login", key: "login.part.Stub", def: Lit::B(true), icon: "crop_square", title: "The stub", desc: "The end that tears off, with your picture", ctl: Ctl::Toggle, show: Show::When(login_is_ticket) },
    Row { page: "Login", key: "login.part.Barcode", def: Lit::B(true), icon: "straighten", title: "The barcode", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_ticket) },
    Row { page: "Login", key: "login.part.Band", def: Lit::B(true), icon: "horizontal_rule", title: "The dark band", desc: "Along the top of the ticket", ctl: Ctl::Toggle, show: Show::When(login_is_ticket) },
    Row { page: "Login", key: "login.part.Fields", def: Lit::B(true), icon: "label", title: "The small print", desc: "Passenger, date, leaves and keys", ctl: Ctl::Toggle, show: Show::When(login_is_ticket) },
    Row { page: "Login", key: "login.part.Sheet", def: Lit::B(true), icon: "wallpaper", title: "The sheet", desc: "The flat paper the plan is drawn on", ctl: Ctl::Toggle, show: Show::When(login_is_plan) },
    Row { page: "Login", key: "login.part.Grid", def: Lit::B(true), icon: "grid_on", title: "The grid", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_plan) },
    Row { page: "Login", key: "login.part.Frame", def: Lit::B(true), icon: "crop_square", title: "The frame", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_plan) },
    Row { page: "Login", key: "login.part.Measures", def: Lit::B(true), icon: "straighten", title: "The measuring lines", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_plan) },
    Row { page: "Login", key: "login.part.Tiles", def: Lit::B(true), icon: "grid_view", title: "Your wallpaper breaks up", desc: "Into bricks that build the slab; off, the slab is there already", ctl: Ctl::Toggle, show: Show::When(login_is_slab) },
    Row { page: "Login", key: "login.part.Dust", def: Lit::B(true), icon: "flare", title: "Specks of light", desc: "Drifting round the slab", ctl: Ctl::Toggle, show: Show::When(login_is_slab) },
    Row { page: "Login", key: "login.part.Sunset", def: Lit::B(true), icon: "palette", title: "Sunset colours", desc: "Pink, violet and deep blue; off, your own accent", ctl: Ctl::Toggle, show: Show::When(login_has_sunset) },
    Row { page: "Login", key: "login.dunes", def: Lit::S("clock"), icon: "view_agenda", title: "What stands in the sand", desc: "The time in tall numbers, or the Slab's own slab with the time cut into it", ctl: Ctl::Choice(&[(Lit::S("clock"), "Clock"), (Lit::S("monolith"), "Monolith")]), show: Show::When(login_is_dunes) },
    Row { page: "Login", key: "login.part.Grains", def: Lit::B(true), icon: "grain", title: "Your wallpaper turns to sand", desc: "It crumbles and blows away over the dunes; off, they're there already", ctl: Ctl::Toggle, show: Show::When(login_is_dunes) },
    Row { page: "Login", key: "login.part.Wind", def: Lit::B(true), icon: "waves", title: "Sand in the wind", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_dunes) },
    Row { page: "Login", key: "login.part.Stars", def: Lit::B(true), icon: "star", title: "Falling stars", desc: "", ctl: Ctl::Toggle, show: Show::When(login_is_dunes) },
    Row { page: "Login", key: "login.part.Logo", def: Lit::B(true), icon: "flag", title: "The Monolith logo", desc: "Floating over the dunes", ctl: Ctl::Toggle, show: Show::When(login_has_logo) },
    Row { page: "Login", key: "login.layout", def: Lit::S("center"), icon: "view_quilt", title: "Where it sits", desc: "The clock and the password box", ctl: Ctl::Choice(&[(Lit::S("left"), "Left"), (Lit::S("center"), "Middle"), (Lit::S("right"), "Right")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.clock", def: Lit::S("big"), icon: "schedule", title: "Clock", desc: "12- or 24-hour as the bar's clock is", ctl: Ctl::Choice(&[(Lit::S("big"), "Big"), (Lit::S("small"), "Small"), (Lit::S("off"), "None")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.date", def: Lit::B(true), icon: "calendar_today", title: "Date", desc: "Under the clock, in your language", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.greeting", def: Lit::S(""), icon: "waving_hand", title: "A line of your own", desc: "Under the date, like \"Welcome back\" (empty: none)", ctl: Ctl::Field { placeholder: "Welcome back" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.shape", def: Lit::S("pill"), icon: "rounded_corner", title: "Password box", desc: "Its corners", ctl: Ctl::Choice(&[(Lit::S("pill"), "Round"), (Lit::S("rounded"), "Rounded"), (Lit::S("square"), "Square")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.face", def: Lit::B(true), icon: "account_circle", title: "Your picture", desc: "In the password box (General → You)", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.accent", def: Lit::S(""), icon: "palette", title: "Accent", desc: "The arrow and the ring round the box: #rrggbb, or empty for your accent", ctl: Ctl::Field { placeholder: "#rrggbb" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.autoenter", def: Lit::B(false), icon: "password", title: "Press Enter for me", desc: "You're logged in as soon as your whole password is typed. Press Enter yourself the first time: the login screen remembers how long the password is, never the password itself", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    // (what SDDM's own rules say, not a setting kept here; switching it on shows the warning under it)
    Row { page: "Boot", key: "boot:on", def: Lit::B(false), icon: "power_settings_new", title: "Plymouth", desc: "Shows the boot animation when this computer starts and shuts down. Off: plain text", ctl: Ctl::Toggle, show: Show::When(crate::bootpage::can_switch) },
    Row { page: "Login", key: "login:nopass", def: Lit::B(false), icon: "lock_open", title: "Log in without a password", desc: "Enter is enough at the login screen. The lock screen and admin tasks still ask", ctl: Ctl::Toggle, show: Show::When(login_nopass_can) },
    Row { page: "Login", key: "login.power", def: Lit::B(true), icon: "power_settings_new", title: "Power buttons", desc: "Sleep, restart and power off, bottom right", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.session", def: Lit::B(true), icon: "desktop_windows", title: "Session", desc: "Which desktop to start, bottom left", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.sessionName", def: Lit::B(true), icon: "label", title: "The session's name", desc: "Written beside its icon. Off, only the icon and the arrow show; a click opens the list as before", ctl: Ctl::Toggle, show: Show::All(&[Show::When(login_theme), Show::Is("login.session", Lit::B(true), Lit::B(true))]) },
    // (more of its look and its ways, 8.2.5: each works in every design)
    Row { page: "Login", key: "login.size", def: Lit::N(100.0), icon: "zoom_in", title: "Size", desc: "Everything on the login screen, bigger or smaller", ctl: Ctl::Number { from: 70.0, to: 130.0, step: 5.0, scale: 1.0, unit: "%", zero: "" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.font", def: Lit::S(""), icon: "font_download", title: "Font", desc: "A font for the login screen alone, by its name (empty: your desktop's font)", ctl: Ctl::Field { placeholder: "JetBrains Mono" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.dateStyle", def: Lit::S("long"), icon: "calendar_month", title: "Date's style", desc: "Written out, short (Sun 27 Dec), or in numbers as your language writes them", ctl: Ctl::Choice(&[(Lit::S("long"), "Written out"), (Lit::S("short"), "Short"), (Lit::S("numbers"), "Numbers")]), show: Show::All(&[Show::When(login_theme), Show::Is("login.date", Lit::B(true), Lit::B(true))]) },
    Row { page: "Login", key: "login.dots", def: Lit::S("dots"), icon: "more_horiz", title: "Typed characters", desc: "What shows for each one you type. Nothing: not even how many", ctl: Ctl::Choice(&[(Lit::S("dots"), "Dots"), (Lit::S("stars"), "Stars"), (Lit::S("squares"), "Squares"), (Lit::S("none"), "Nothing")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.name", def: Lit::S("full"), icon: "person", title: "Your name", desc: "As your account's full name where it has one, or always as the name you log in with", ctl: Ctl::Choice(&[(Lit::S("full"), "Full name"), (Lit::S("login"), "Login name")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.intro", def: Lit::B(true), icon: "animation", title: "Coming in", desc: "The clock, the password box and the corners arrive one after another; off, they're there at once", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.rest", def: Lit::N(0.0), icon: "visibility_off", title: "Clear when idle", desc: "Left alone this long, everything but the background fades away. A key or the mouse brings it back", ctl: Ctl::Number { from: 0.0, to: 300.0, step: 10.0, scale: 1.0, unit: "s", zero: "Never" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.tint", def: Lit::S("theme"), icon: "format_color_fill", title: "Shade's colour", desc: "What the shade over the picture is made of", ctl: Ctl::Choice(&[(Lit::S("theme"), "As the theme"), (Lit::S("accent"), "Your accent"), (Lit::S("black"), "Black")]), show: Show::When(login_theme) },
    Row { page: "Login", key: "login.vignette", def: Lit::N(0.0), icon: "contrast", title: "Darker edges", desc: "The picture darkens towards its edges", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 5.0, scale: 1.0, unit: "%", zero: "None" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.grain", def: Lit::N(0.0), icon: "grain", title: "Grain", desc: "Fine grain over the whole screen, like film", ctl: Ctl::Number { from: 0.0, to: 100.0, step: 5.0, scale: 1.0, unit: "%", zero: "None" }, show: Show::When(login_theme) },
    Row { page: "Login", key: "login.powerPlace", def: Lit::S("right"), icon: "align_horizontal_center", title: "Where the power buttons sit", desc: "Along the bottom: at the right, or in the middle", ctl: Ctl::Choice(&[(Lit::S("right"), "Right"), (Lit::S("center"), "Middle")]), show: Show::All(&[Show::When(login_theme), Show::Is("login.power", Lit::B(true), Lit::B(true))]) },
    Row { page: "Login", key: "login.powerSleep", def: Lit::B(true), icon: "bedtime", title: "Sleep button", desc: "", ctl: Ctl::Toggle, show: Show::All(&[Show::When(login_theme), Show::Is("login.power", Lit::B(true), Lit::B(true))]) },
    Row { page: "Login", key: "login.powerRestart", def: Lit::B(true), icon: "restart_alt", title: "Restart button", desc: "", ctl: Ctl::Toggle, show: Show::All(&[Show::When(login_theme), Show::Is("login.power", Lit::B(true), Lit::B(true))]) },
    Row { page: "Login", key: "login.powerOff", def: Lit::B(true), icon: "power_settings_new", title: "Power off button", desc: "", ctl: Ctl::Toggle, show: Show::All(&[Show::When(login_theme), Show::Is("login.power", Lit::B(true), Lit::B(true))]) },
    // (the older designs' own parts)
    Row { page: "Login", key: "login.part.Rings", def: Lit::B(true), icon: "radio_button_unchecked", title: "The rings", desc: "Two slow rings round the clock", ctl: Ctl::Toggle, show: Show::When(login_is_orbit) },
    Row { page: "Login", key: "login.part.Seconds", def: Lit::B(true), icon: "timer", title: "The second marks", desc: "Sixty marks, lit up to the second it is", ctl: Ctl::Toggle, show: Show::When(login_is_orbit) },
    Row { page: "Login", key: "login.part.Brand", def: Lit::B(true), icon: "label", title: "The word Monolith", desc: "At the top of the panel", ctl: Ctl::Toggle, show: Show::When(login_is_split) },
    Row { page: "Login", key: "login.part.Edge", def: Lit::B(true), icon: "vertical_split", title: "The accent line", desc: "Down the panel's edge", ctl: Ctl::Toggle, show: Show::When(login_is_split) },
    Row { page: "Login", key: "login.part.TwoTone", def: Lit::B(true), icon: "palette", title: "Minutes in your accent", desc: "Off, both lines of the time are one colour", ctl: Ctl::Toggle, show: Show::When(login_is_poster) },
    Row { page: "Login", key: "login.part.TopBar", def: Lit::B(true), icon: "horizontal_rule", title: "The line along the top", desc: "The date and the time, across the top of the screen", ctl: Ctl::Toggle, show: Show::When(login_is_card) },
    Row { page: "Login", key: "login.part.Lines", def: Lit::B(true), icon: "menu", title: "The screen's lines", desc: "Faint lines across it, as on an old monitor", ctl: Ctl::Toggle, show: Show::When(login_is_terminal) },
    Row { page: "Login", key: "login.part.Header", def: Lit::B(true), icon: "terminal", title: "The first line", desc: "Monolith's name and version, as a console prints it", ctl: Ctl::Toggle, show: Show::When(login_is_terminal) },
    Row { page: "Login", key: "login.animated", def: Lit::B(true), icon: "animation", title: "Moving background", desc: "The background drifts and zooms slowly; off, it stays still", ctl: Ctl::Toggle, show: Show::When(login_theme) },
    Row { page: "WorkspaceSwitch", key: "animations.workspaceSwitch.speed", def: Lit::S("normal"), icon: "speed", title: "Speed", desc: "How quickly a switch is over", ctl: Ctl::Choice(&[(Lit::S("relaxed"), "Relaxed"), (Lit::S("normal"), "Normal"), (Lit::S("fast"), "Fast"), (Lit::S("fastest"), "Fastest")]), show: Show::Not("animations.workspaceSwitch.style", Lit::S("slidevert"), Lit::S("off")) },
    Row { page: "WorkspaceSwitch", key: "animations.workspaceSwitch.feel", def: Lit::S("smooth"), icon: "waves", title: "Feel", desc: "Bouncy goes a little past and settles back", ctl: Ctl::Choice(&[(Lit::S("smooth"), "Smooth"), (Lit::S("bouncy"), "Bouncy")]),
        show: Show::All(&[Show::Not("animations.workspaceSwitch.style", Lit::S("slidevert"), Lit::S("off")), Show::Not("animations.workspaceSwitch.style", Lit::S("slidevert"), Lit::S("fade")), Show::Not("animations.workspaceSwitch.style", Lit::S("slidevert"), Lit::S("slide"))]) },
    Row { page: "BarLayout", key: "bar.clock.date", def: Lit::B(true), icon: "calendar_today", title: "Date", desc: "The date beside the time", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "BarLayout", key: "bar.stats", def: Lit::Null, icon: "memory", title: "System stats", desc: "Which ones show", ctl: Ctl::Multi("stats"), show: Show::Always },
    Row { page: "Capture", key: "capture.tools", def: Lit::Null, icon: "handyman", title: "Tools in the capture menu", desc: "Save is always there; the ones switched off lose their key too", ctl: Ctl::Multi("captools"), show: Show::Always },
    Row { page: "Capture", key: "capture.translateTo", def: Lit::S("auto"), icon: "translate", title: "Translate to", desc: "What Translate in the capture menu turns text into. Its Language button changes this too", ctl: Ctl::DynChoice("translate-to"), show: Show::Always },
    Row { page: "Capture", key: "capture.translator", def: Lit::S("google"), icon: "language", title: "Translate with", desc: "Google: the text read (never the picture) goes to Google's translator. Ollama: a model on this PC, nothing leaves it", ctl: Ctl::Choice(&[(Lit::S("google"), "Google"), (Lit::S("ollama"), "Ollama, on this PC")]), show: Show::Always },
    Row { page: "Capture", key: "capture.translateModel", def: Lit::S(""), icon: "memory", title: "Ollama model", desc: "Which of its models translates", ctl: Ctl::DynChoice("ollama-models"), show: Show::Is("capture.translator", Lit::S("google"), Lit::S("ollama")) },
    Row { page: "Capture", key: "capture.scripts", def: Lit::Null, icon: "abc", title: "Text to look for", desc: "Latin letters, Chinese and Japanese are always read. Each of these is fetched once, when it's first needed (about 8 MB)", ctl: Ctl::Multi("scripts"), show: Show::Always },
    Row { page: "Capture", key: "capture.recordSound", def: Lit::B(true), icon: "volume_up", title: "Record the PC's sound", desc: "What you hear goes into screen recordings. Also in the capture menu, set to Video", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Capture", key: "capture.recordMic", def: Lit::B(false), icon: "mic", title: "Record the microphone", desc: "Your voice goes into screen recordings, together with the PC's sound when that's on too. Also in the capture menu, set to Video", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "Capture", key: "", def: Lit::Null, icon: "videocam", title: "Recordings", desc: "Screen recordings go to ~/Videos/Recordings. The capture menu's Video, or the Record tile, starts one; the tile stops it", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Capture", key: "", def: Lit::Null, icon: "ads_click", title: "In the capture menu", desc: "Drag: an area  ·  drag inside it: move  ·  corners: resize  ·  F: whole screen  ·  Tab: photo / video  ·  Enter: save (or record)  ·  S, M: a recording's sound, microphone  ·  Ctrl+C: copy  ·  E: edit  ·  P: pin  ·  T: text  ·  L: translate  ·  Q: QR code  ·  Esc: cancel", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Night", key: "nightlight.from", def: Lit::S("21:00"), icon: "more_time", title: "Custom hours", desc: "24-hour times, like 21:00 and 07:00", ctl: Ctl::Field { placeholder: "21:00" }, show: Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom")) },
    Row { page: "Night", key: "nightlight.to", def: Lit::S("07:00"), icon: "more_time", title: "Custom hours", desc: "24-hour times, like 21:00 and 07:00", ctl: Ctl::Field { placeholder: "07:00" }, show: Show::Is("nightlight.schedule", Lit::S("always"), Lit::S("custom")) },
    Row { page: "Dock", key: "", def: Lit::Null, icon: "edit", title: "Edit the dock", desc: "Reorder (drag), unpin (×) and add apps (+). Or hold an app in the dock for a moment", ctl: Ctl::Button { label: "Edit", act: "dock.edit" }, show: Show::Always },
    Row { page: "QuickAccess", key: "quick:edges", def: Lit::S("all"), icon: "border_outer", title: "Edges", desc: "Where it can come out (not along the bar's own edge; on the dock's edge, only away from the dock)", ctl: Ctl::Choice(&[(Lit::S("all"), "All four"), (Lit::S("left"), "Left"), (Lit::S("right"), "Right"), (Lit::S("top"), "Top"), (Lit::S("bottom"), "Bottom"), (Lit::S("sides"), "Left and right"), (Lit::S("topbottom"), "Top and bottom")]), show: Show::Always },
    Row { page: "DesktopMode", key: "", def: Lit::Null, icon: "build", title: "Title bars on every window", desc: "Hyprland draws none itself: they're its hyprbars plugin, which Monolith builds from Hyprland's own plugins the first time Desktop mode is on and again after Hyprland updates (a minute or so, no password). Build: now, in a terminal, to see what it says", ctl: Ctl::Button { label: "Build", act: "desk.buildbars" }, show: Show::Hypr },
    Row { page: "DesktopMode", key: "desktop.doubleClickMs", def: Lit::N(300.0), icon: "ads_click", title: "Double-click speed", desc: "How quick the two clicks on a title bar have to be to maximise the window", ctl: Ctl::Number { from: 100.0, to: 700.0, step: 10.0, scale: 1.0, unit: "ms", zero: "" }, show: Show::When(hypr_or_bedrock) },
    Row { page: "DesktopMode", key: "desktop.titlebarStyle", def: Lit::S("monolith"), icon: "web_asset", title: "Title bar style", desc: "How the window buttons look", ctl: Ctl::Choice(&[(Lit::S("monolith"), "Monolith"), (Lit::S("square"), "Square"), (Lit::S("dots"), "Coloured dots"), (Lit::S("round"), "Round"), (Lit::S("pill"), "Pill"), (Lit::S("minimal"), "Minimal")]), show: Show::All(&[Show::When(on_bedrock), Show::Not("desktop.titlebars", Lit::B(true), Lit::B(false))]) },
    Row { page: "DesktopMode", key: "desktop.titlebarColor", def: Lit::S("window"), icon: "palette", title: "Title bar colour", desc: "The window's own colour, so the bar runs into it, or the theme's. See-through and blurred when the theme's Transparency is on", ctl: Ctl::Choice(&[(Lit::S("window"), "The window's"), (Lit::S("theme"), "The theme's")]), show: Show::All(&[Show::When(on_bedrock), Show::Not("desktop.titlebars", Lit::B(true), Lit::B(false))]) },
    Row { page: "DesktopMode", key: "desktop.snap", def: Lit::B(true), icon: "view_column", title: "Snap to the edges", desc: "Drag a window to the left or right edge for half the screen, a corner for a quarter, the top to maximise it. Drag it away and it gets its size back", ctl: Ctl::Toggle, show: Show::When(on_bedrock) },
    Row { page: "DesktopMode", key: "desktop.newWindows", def: Lit::S("calm"), icon: "web_asset", title: "New windows", desc: "A window an app opens by itself while you're in another one waits under it, marked on the taskbar, and doesn't take the keys: a game keeps them. The ones you open, an app's first window and a window's own dialogs get them as always", ctl: Ctl::Choice(&[(Lit::S("calm"), "Wait their turn"), (Lit::S("focus"), "Take the focus")]), show: Show::When(on_bedrock) },
    Row { page: "DesktopMode", key: "desk:nobar", def: Lit::S(""), icon: "web_asset_off", title: "No title bar for", desc: "Apps that draw their own bar (browsers, GNOME apps, Discord…), by app id, separated by commas. * matches anything", ctl: Ctl::Field { placeholder: "firefox, org.gnome.*" }, show: Show::Hypr },
    Row { page: "Animations", key: "anim:preset", def: Lit::S(""), icon: "auto_awesome", title: "Ready-made sets", desc: "One set for every animation at once (the ones below follow)", ctl: Ctl::Choice(&[(Lit::S("monolith"), "Monolith"), (Lit::S("snappy"), "Snappy"), (Lit::S("smooth"), "Smooth"), (Lit::S("bouncy"), "Bouncy"), (Lit::S("niri"), "niri"), (Lit::S(""), "Yours")]), show: Show::All(&[Show::Niri, Show::NiriLacks("animations|off")]) },
    Row { page: "Capture", key: "", def: Lit::Null, icon: "keyboard", title: "Keybinds", desc: "Print: the capture menu (freezes the screen; pick an area, then save, copy, edit, read the text or a QR code, or record it)  ·  Ctrl+Print: the whole screen at once  ·  Shift+Print: the menu, Enter opens the editor  ·  Alt+Print: the whole screen in the menu, Enter opens the editor", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Desktop", key: "", def: Lit::Null, icon: "keyboard", title: "From a keybind", desc: "monolith widgets  ·  monolith widgets lock", ctl: Ctl::Info, show: Show::Always },
    Row { page: "Windows", key: "border:active:mode", def: Lit::S("solid"), icon: "select_window", title: "Focused window's border", desc: "One colour, or fading from one to another", ctl: Ctl::Choice(&[(Lit::S("solid"), "Solid"), (Lit::S("fade"), "Fade")]), show: Show::Niri },
    Row { page: "Windows", key: "border:active:angle", def: Lit::N(180.0), icon: "gradient", title: "Fades to", desc: "And the direction it fades in", ctl: Ctl::Number { from: 0.0, to: 359.0, step: 1.0, scale: 1.0, unit: "°", zero: "" }, show: Show::All(&[Show::Niri, Show::NiriHas("layout/border|active-gradient")]) },
    Row { page: "Windows", key: "border:inactive:mode", def: Lit::S("solid"), icon: "tab_unselected", title: "Other windows' border", desc: "One colour, or fading from one to another", ctl: Ctl::Choice(&[(Lit::S("solid"), "Solid"), (Lit::S("fade"), "Fade")]), show: Show::Niri },
    Row { page: "Windows", key: "border:inactive:angle", def: Lit::N(180.0), icon: "gradient", title: "Fades to", desc: "And the direction it fades in", ctl: Ctl::Number { from: 0.0, to: 359.0, step: 1.0, scale: 1.0, unit: "°", zero: "" }, show: Show::All(&[Show::Niri, Show::NiriHas("layout/border|inactive-gradient")]) },
    // (mango's borders are one colour each: the colour alone, no fade)
    Row { page: "Windows", key: "border:active:solid", def: Lit::Null, icon: "select_window", title: "Focused window's border", desc: "Its colour", ctl: Ctl::Info, show: Show::When(one_colour) },
    Row { page: "Windows", key: "border:inactive:solid", def: Lit::Null, icon: "tab_unselected", title: "Other windows' border", desc: "Their colour", ctl: Ctl::Info, show: Show::When(one_colour) },
    Row { page: "LockScreen", key: "lock:perScreen", def: Lit::B(false), icon: "monitor", title: "Each screen its own lock screen", desc: "Every screen its own widgets and its own place for the password box (arranged in the lock screen's editor)", ctl: Ctl::Toggle, show: Show::When(many_screens) },
    Row { page: "LockScreen", key: "lock.designWidgets", def: Lit::B(false), icon: "widgets", title: "Your widgets on the design", desc: "The widgets from Arrange the lock screen stay, over the design", ctl: Ctl::Toggle, show: Show::When(lock_designed) },
    Row { page: "LockScreen", key: "lock.designSize", def: Lit::N(100.0), icon: "aspect_ratio", title: "Design size", desc: "Bigger or smaller than it was drawn", ctl: Ctl::Number { from: 60.0, to: 130.0, step: 5.0, scale: 1.0, unit: "%", zero: "" }, show: Show::When(lock_designed) },
    Row { page: "LockScreen", key: "lock.designAcross", def: Lit::N(0.0), icon: "swap_horiz", title: "Design across", desc: "Its middle moved left (below 0) or right, in hundredths of the screen", ctl: Ctl::Number { from: -40.0, to: 40.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::When(lock_designed) },
    Row { page: "LockScreen", key: "lock.designDown", def: Lit::N(0.0), icon: "swap_vert", title: "Design down", desc: "Its middle moved up (below 0) or down, in hundredths of the screen", ctl: Ctl::Number { from: -40.0, to: 40.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: Show::When(lock_designed) },
    Row { page: "LockScreen", key: "lock.part.time", def: Lit::B(true), icon: "schedule", title: "The time", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_time) },
    Row { page: "LockScreen", key: "lock.part.date", def: Lit::B(true), icon: "calendar_today", title: "The date", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_date) },
    Row { page: "LockScreen", key: "lock.part.weather", def: Lit::B(true), icon: "cloud", title: "The weather", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_weather) },
    Row { page: "LockScreen", key: "lock.part.events", def: Lit::B(true), icon: "event", title: "Today's events", desc: "From your calendars, where the design shows them", ctl: Ctl::Toggle, show: Show::When(lock_has_events) },
    Row { page: "LockScreen", key: "lock.part.power", def: Lit::B(true), icon: "power_settings_new", title: "Sleep, restart and power off", desc: "The three buttons you hold", ctl: Ctl::Toggle, show: Show::When(lock_has_power) },
    Row { page: "LockScreen", key: "lock.part.status", def: Lit::B(true), icon: "battery_full", title: "Battery and network", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_status) },
    Row { page: "LockScreen", key: "lock.part.face", def: Lit::B(true), icon: "person", title: "Your picture", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_face) },
    Row { page: "LockScreen", key: "lock.part.name", def: Lit::B(true), icon: "person", title: "Your name", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_name) },
    Row { page: "LockScreen", key: "lock.part.arrow", def: Lit::B(true), icon: "arrow_forward", title: "The arrow button", desc: "Off: Enter alone sends the password", ctl: Ctl::Toggle, show: Show::When(lock_has_arrow) },
    Row { page: "LockScreen", key: "lock.part.lyrics", def: Lit::B(true), icon: "lyrics", title: "The lyrics", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_lyrics) },
    Row { page: "LockScreen", key: "lock.part.buttons", def: Lit::B(true), icon: "skip_next", title: "The song's buttons", desc: "Previous, pause and next", ctl: Ctl::Toggle, show: Show::When(lock_has_buttons) },
    Row { page: "LockScreen", key: "lock.part.song", def: Lit::B(true), icon: "music_note", title: "The song", desc: "What's playing, where the design shows it", ctl: Ctl::Toggle, show: Show::When(lock_has_song) },
    Row { page: "LockScreen", key: "lock.part.came", def: Lit::B(true), icon: "notifications", title: "What came while you were away", desc: "Only whose, how many and when: never what they say", ctl: Ctl::Toggle, show: Show::When(lock_has_came) },
    Row { page: "LockScreen", key: "lock.part.finger", def: Lit::B(true), icon: "fingerprint", title: "The fingerprint line", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_finger) },
    Row { page: "LockScreen", key: "lock.part.seconds", def: Lit::B(true), icon: "timer", title: "The seconds", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_seconds) },
    Row { page: "LockScreen", key: "lock.part.tiles", def: Lit::B(true), icon: "grid_view", title: "Your desktop breaks up", desc: "Into bricks that build the slab; off, the slab is there already", ctl: Ctl::Toggle, show: Show::When(lock_has_tiles) },
    Row { page: "LockScreen", key: "lock.part.dust", def: Lit::B(true), icon: "flare", title: "Specks of light", desc: "Drifting round the slab", ctl: Ctl::Toggle, show: Show::When(lock_has_dust) },
    Row { page: "LockScreen", key: "lock.part.sunset", def: Lit::B(true), icon: "palette", title: "Sunset colours", desc: "Pink, violet and deep blue; off, your own accent", ctl: Ctl::Toggle, show: Show::When(lock_has_sunset) },
    Row { page: "LockScreen", key: "lock.dunes", def: Lit::S("clock"), icon: "view_agenda", title: "What stands in the sand", desc: "The time in tall numbers, or the Slab's own slab with the time cut into it", ctl: Ctl::Choice(&[(Lit::S("clock"), "Clock"), (Lit::S("monolith"), "Monolith")]), show: Show::When(lock_has_grains) },
    Row { page: "LockScreen", key: "lock.part.grains", def: Lit::B(true), icon: "grain", title: "Your desktop turns to sand", desc: "It crumbles and blows away over the dunes; off, they're there already", ctl: Ctl::Toggle, show: Show::When(lock_has_grains) },
    Row { page: "LockScreen", key: "lock.part.wind", def: Lit::B(true), icon: "waves", title: "Sand in the wind", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_wind) },
    Row { page: "LockScreen", key: "lock.part.stars", def: Lit::B(true), icon: "star", title: "Falling stars", desc: "", ctl: Ctl::Toggle, show: Show::When(lock_has_stars) },
    Row { page: "LockScreen", key: "lock.part.logo", def: Lit::B(true), icon: "flag", title: "The Monolith logo", desc: "Floating over the dunes", ctl: Ctl::Toggle, show: Show::When(lock_has_logo) },
    Row { page: "Devices", key: "", def: Lit::Null, icon: "videocam", title: "Look through the camera", desc: "Opens your camera's picture in a window (mpv or ffplay)", ctl: Ctl::Button { label: "Show", act: "camera" }, show: Show::Always },
    Row { page: "General", key: "internet.on", def: Lit::B(true), icon: "travel_explore", title: "Internet lookups", desc: "Privacy: off, Monolith itself asks the internet nothing", ctl: Ctl::Toggle, show: Show::Always },
    Row { page: "General", key: "lyrics.online", def: Lit::B(true), icon: "lyrics", title: "Lyrics from the internet", desc: "The song's name goes to lrclib.net to find its lyrics", ctl: Ctl::Toggle, show: Show::Always },
];

/// the options of a DynChoice, made once: the styles (core/styles.js), the colour themes (themes/)
pub fn dyn_opts(src: &str) -> &'static [(Lit, &'static str)] {
    use std::sync::OnceLock;
    static STYLES: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
    static PALETTES: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
    let leak = |t: String| -> &'static str { Box::leak(t.into_boxed_str()) };
    match src {
        "setwin" => crate::preflooks::LOOKS,
        "hubwin" => crate::preflooks::HUBS,
        "styles" => STYLES.get_or_init(|| {
            let Some(dir) = crate::makepal::shell_dir() else { return Vec::new() };
            crate::makepal::styles(&dir).iter().filter_map(|s| Some((Lit::S(leak(s["id"].as_str()?.to_string())), leak(s["name"].as_str()?.to_string())))).collect()
        }),
        "palettes" => PALETTES.get_or_init(|| {
            let mut out = vec![(Lit::S(""), "The wallpaper's (or the style's own)")];
            if let Some(dir) = crate::makepal::shell_dir() {
                let mut names: Vec<String> = std::fs::read_dir(dir.join("themes")).into_iter().flatten().flatten()
                    .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from)).filter(|n| n != "Matugen").collect();
                names.sort_by_key(|n| n.to_lowercase());
                for n in names { let n = leak(n); out.push((Lit::S(n), n)); }
            }
            out
        }),
        // (App rules: the screens there are now)
        "apprule-screens" => intern_opts(std::iter::once((String::new(), "The one in use".to_string())).chain(screen_names().into_iter().map(|n| (n.clone(), n))).collect()),
        "profiles" | "screens" | "icons" | "startup-add" => defapps().get(src).map_or(&[][..], |x| x.1),
        "fonts" => {
            static FONTS: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            FONTS.get_or_init(|| {
                let out = std::process::Command::new("fc-list").args([":", "family"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
                let mut names: Vec<String> = out.lines().filter_map(|l| l.split(',').next()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && !x.starts_with('.')).collect();
                names.sort_by_key(|n| n.to_lowercase());
                names.dedup();
                let mut v = vec![(Lit::S(""), "The style's (or Google Sans)")];
                for n in names { let n: &'static str = Box::leak(n.into_boxed_str()); v.push((Lit::S(n), n)); }
                v
            })
        }
        // (a terminal's: those with letters all as wide)
        "fonts-term" => {
            static TERM: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            TERM.get_or_init(|| std::iter::once((Lit::S(""), "Its own")).chain(crate::term::fonts().into_iter().map(|n| { let n = leak(n); (Lit::S(n), n) })).collect())
        }
        "gpus" => {
            static CARDS: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            CARDS.get_or_init(|| std::iter::once((Lit::S(""), "Automatic")).chain(crate::gpu::to_pick().into_iter().map(|(s, n)| (Lit::S(leak(s)), leak(n)))).collect())
        }
        "translate-to" => {
            static TO: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            TO.get_or_init(|| std::iter::once((Lit::S("auto"), "The shell's language")).chain(crate::translate::TO.iter().map(|l| (Lit::S(l.0), l.1))).collect())
        }
        "holidays" => {
            static H: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            H.get_or_init(|| [(Lit::S("auto"), "The weather's place"), (Lit::S("off"), "Off")].into_iter().chain(crate::holidays::COUNTRIES.iter().map(|c| (Lit::S(c.0), c.1))).collect())
        }
        "ollama-models" => {
            static M: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            M.get_or_init(|| std::iter::once((Lit::S(""), "The first one it has")).chain(crate::translate::models().into_iter().map(|m| { let m = leak(m); (Lit::S(m), m) })).collect())
        }
        // (the dock's player, #62: whatever is playing, or one of the players seen while it was on,
        // and the one picked even when it hasn't been seen since the shell started)
        "players" => {
            let mut names: Vec<String> = crate::widgets::SEEN.lock().map(|v| v.clone()).unwrap_or_default();
            let p = crate::widgets::follow_of(&crate::settings::current());
            if !p.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(&p)) { names.insert(0, p); }
            names.sort_by_key(|n| n.to_lowercase());
            let list = std::iter::once((String::new(), "Whatever is playing".to_string())).chain(names.into_iter().map(|n| { let l = crate::dock::player_name(&n); (n, l) })).collect();
            intern_opts(list)
        }
        // (a font for one part of the shell: the list above, its first the shell's own font)
        "fonts-own" => {
            static OWN: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            OWN.get_or_init(|| {
                let mut v: Vec<(Lit, &'static str)> = dyn_opts("fonts").to_vec();
                if let Some(f) = v.first_mut() { *f = (Lit::S(""), "The shell's font"); }
                v
            })
        }
        _ if src.starts_with("menus:") => defapps().get(src).map_or(&[][..], |x| x.1),
        // (xkb's own list of layouts, by name: a pick adds the layout, or takes it out when it's in)
        "kblayouts" => {
            static L: OnceLock<Vec<(Lit, &'static str)>> = OnceLock::new();
            L.get_or_init(|| {
                let text = ["/usr/share/X11/xkb/rules/evdev.lst", "/usr/share/X11/xkb/rules/base.lst", "/usr/share/xkeyboard-config-2/rules/evdev.lst", "/run/current-system/sw/share/X11/xkb/rules/evdev.lst", "/etc/X11/xkb/rules/evdev.lst"].iter().find_map(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
                let mut on = false;
                let mut out: Vec<(String, String)> = Vec::new();
                for l in text.lines() {
                    if l.starts_with('!') { on = l.trim() == "! layout"; continue; }
                    if !on { continue; }
                    let t = l.trim();
                    let Some((code, name)) = t.split_once(char::is_whitespace) else { continue };
                    if code != "custom" { out.push((code.to_string(), name.trim().to_string())); }
                }
                out.sort_by(|a, b| a.1.cmp(&b.1));
                out.into_iter().map(|(c, n)| (Lit::S(leak(c)), leak(n))).collect()
            })
        }
        _ if src == "displays" || ["sizes:", "rates:", "mirror:", "rot:", "vrr:"].iter().any(|p| src.starts_with(p)) => defapps().get(src).map_or(&[][..], |x| x.1),
        _ => match src.strip_prefix("defapp:").or_else(|| src.strip_prefix("modes:").map(|_| src)) { Some(role) => defapps().get(role).map_or(&[][..], |x| x.1), None => &[] },
    }
}

/// a list of options made 'static once per distinct content (an app list read again is the same
/// list: nothing more is kept)
pub(crate) fn intern_opts(list: Vec<(String, String)>) -> &'static [(Lit, &'static str)] {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, &'static [(Lit, &'static str)]>>> = Mutex::new(None);
    let key = list.iter().map(|(a, b)| format!("{a}\u{1}{b}")).collect::<Vec<_>>().join("\u{2}");
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(x) = m.get(&key) { return x; }
    let leak = |t: String| -> &'static str { Box::leak(t.into_boxed_str()) };
    let v: Vec<(Lit, &'static str)> = list.into_iter().map(|(a, b)| (Lit::S(leak(a)), leak(b))).collect();
    let out: &'static [(Lit, &'static str)] = Box::leak(v.into_boxed_slice());
    m.insert(key, out);
    out
}

/// a string made 'static once (screen names, their modes: a small set)
pub(crate) fn intern(t: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let set = g.get_or_insert_with(HashSet::new);
    if let Some(x) = set.get(t) { return x; }
    let x: &'static str = Box::leak(t.to_string().into_boxed_str());
    set.insert(x);
    x
}

/// a row made 'static once per distinct content
/// a row's buttons kept for good (the same set once)
pub(crate) fn intern_btns(b: Vec<Btn>) -> &'static [Btn] {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, &'static [Btn]>>> = Mutex::new(None);
    let key = format!("{b:?}");
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(x) = m.get(&key) { return x; }
    let x: &'static [Btn] = Box::leak(b.into_boxed_slice());
    m.insert(key, x);
    x
}

pub(crate) fn intern_row(r: Row) -> &'static Row {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, &'static Row>>> = Mutex::new(None);
    let key = format!("{r:?}");
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(x) = m.get(&key) { return x; }
    let x: &'static Row = Box::leak(Box::new(r));
    m.insert(key, x);
    x
}

/// rows made from what's there now: each screen's on/off, mode and scale (niri)
// (the modifiers held, bits Super, Ctrl, Alt, Shift, since a recording's last key: Prefs::rec_mods)
thread_local! { static REC_MODS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }

/// your shortcuts from before Monolith (keys.py list's "old": how many can be put back, from
/// where, whether Undo can), and what the last Use or Undo said
pub fn old_keys() -> &'static Mutex<Value> { static O: OnceLock<Mutex<Value>> = OnceLock::new(); O.get_or_init(|| Mutex::new(Value::Null)) }
/// Reset to Monolith's shortcuts: asked once (Reset, Cancel), and what the last reset or its Undo said
pub static RESET_ASK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn reset_keys_msg() -> &'static Mutex<String> { static O: OnceLock<Mutex<String>> = OnceLock::new(); O.get_or_init(|| Mutex::new(String::new())) }
pub fn old_keys_msg() -> &'static Mutex<String> { static O: OnceLock<Mutex<String>> = OnceLock::new(); O.get_or_init(|| Mutex::new(String::new())) }

/// the screens' names, in order
pub fn screen_names() -> Vec<String> { let mut l: Vec<String> = outputs().as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default(); l.sort(); l }

fn dyn_rows(page: &str) -> Vec<&'static Row> {
    // (Gaming → Keys on screen: the picked key's own)
    if page == "Pad" { return crate::hudpage::rows(page, &load()); }
    // (Windows: the apps with an opacity of their own (#97))
    if page == "Windows" {
        return crate::winalpha::apps_of(&load()).into_iter().map(|(id, _)| intern_row(Row { page: "Windows", key: intern(&format!("winop:{id}")), def: Lit::N(1.0), icon: "opacity", title: intern(&crate::winalpha::app_named(&id).0), desc: "",
            ctl: Ctl::Number { from: 0.3, to: 1.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always })).collect();
    }
    if page == "Entries" { return crate::ownapps::rows(); }
    if page == "Lights" { return crate::lights::rows(); }
    if page == "AppRules" { return crate::apprules::rows(&load()); }
    // Bar → Bar & dock per screen (hub/settings/BarScreens.qml): each screen, its bar and its dock
    if page == "BarScreens" {
        let mut out: Vec<&'static Row> = Vec::new();
        let o = outputs();
        let mut names: Vec<String> = o.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        names.sort();
        for n in names {
            let i = &o[&n];
            let model = format!("{} {}", i["make"].as_str().unwrap_or(""), i["model"].as_str().unwrap_or("")).trim().to_string();
            let size = match (i["logical"]["width"].as_f64(), i["logical"]["height"].as_f64()) { (Some(w), Some(h)) => format!("  ·  {} × {}", w.round(), h.round()), _ => String::new() };
            out.push(intern_row(Row { page: "BarScreens", key: "", def: Lit::Null, icon: "", title: intern(&format!("{n}{}{size}", if model.is_empty() { String::new() } else { format!("  ·  {model}") })), desc: "", ctl: Ctl::Head, show: Show::Always }));
            out.push(intern_row(Row { page: "BarScreens", key: intern(&format!("scrbar:{n}")), def: Lit::B(true), icon: "toolbar", title: "Bar on this screen", desc: "", ctl: Ctl::Toggle, show: Show::Always }));
            out.push(intern_row(Row { page: "BarScreens", key: intern(&format!("scrdock:{n}")), def: Lit::B(true), icon: "dock_to_bottom", title: "Dock on this screen", desc: "", ctl: Ctl::Toggle, show: Show::Always }));
        }
        return out;
    }
    if page == "Community" {
        static OPEN: &[Btn] = &[Btn { label: "Browse", icon: "open_in_new", act: "community.browse", primary: true, danger: false }];
        static IMPORT: &[Btn] = &[Btn { label: "Add theme…", icon: "file_open", act: "community.import", primary: false, danger: false }];
        static SHARE: &[Btn] = &[Btn { label: "Publish…", icon: "ios_share", act: "community.publish", primary: false, danger: false }];
        return vec![
            intern_row(Row { page: "Community", key: "", def: Lit::Null, icon: "palette", title: "Community themes", desc: "Preview themes in your browser and download one. No account needed.", ctl: Ctl::Buttons(OPEN), show: Show::Always }),
            intern_row(Row { page: "Community", key: "", def: Lit::Null, icon: "download", title: "Add a downloaded theme", desc: "Choose a .monolith.json or .monolith-theme file, then switch in Profiles & backup. Your previous look is saved first.", ctl: Ctl::Buttons(IMPORT), show: Show::Always }),
            intern_row(Row { page: "Community", key: "", def: Lit::Null, icon: "share", title: "Share your look", desc: "Save your current look with desktop and lock screen previews. Review the images in your browser before sharing.", ctl: Ctl::Buttons(SHARE), show: Show::Always }),
        ];
    }
    // General → Profiles & backup, as hub/settings/Profiles.qml laid it out
    if page == "Profiles" {
        let v = load();
        let with_wall = get(&v, "profile.withWallpaper").as_bool() != Some(false);
        let cur = get(&v, "profile.current").as_str().unwrap_or("").to_string();
        let list = crate::profiles::info_full();
        let row = |r: Row| intern_row(r);
        let mut cards = Vec::new();
        let mut out = vec![
            row(Row { page: "Profiles", key: "profile:save", def: Lit::S(""), icon: "add_circle", title: "Save these settings as a profile",
                desc: if with_wall { "Everything: style, bar, dock, widgets, menus, sounds… and the wallpaper" } else { "Everything: style, bar, dock, widgets, menus, sounds… but not the wallpaper (switching keeps yours)" },
                ctl: Ctl::FieldBtn { placeholder: "Gaming, Clean, Work…", label: "Save", icon: "save" }, show: Show::Always }),
            row(Row { page: "Profiles", key: "profile.withWallpaper", def: Lit::B(true), icon: "wallpaper", title: "Include the wallpaper", desc: "Off: the profile leaves the wallpaper alone when you switch to it", ctl: Ctl::Toggle, show: Show::Always }),
            row(Row { page: "Profiles", key: "profile.withKeys", def: Lit::B(false), icon: "keyboard", title: "Include shortcuts and desktop settings",
                desc: "A full profile: your keyboard shortcuts and the window manager's own settings (Bedrock's animations, input, look) come back with it. Your screens' layout stays as it is. Never in a shared profile or a backup, as shortcuts run commands",
                ctl: Ctl::Toggle, show: Show::Always }),
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "", title: if list.is_empty() { "No profiles yet" } else { "Your profiles" }, desc: "", ctl: Ctl::Head, show: Show::Always }),
        ];
        for (name, saved, wall, full) in &list {
            let on = *name == cur;
            // ("Saved 28 Nov 2026, 10:41")
            // (read here: a date process for each row held Settings up with many profiles (#545))
            let when = (|| -> Option<String> {
                let (d, t) = saved.split_once('T')?;
                let mut p = d.split('-');
                let (y, m, day) = (p.next()?, p.next()?.parse::<usize>().ok()?, p.next()?.parse::<u32>().ok()?);
                let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].get(m.checked_sub(1)?)?;
                Some(format!("{day} {} {y}, {}", crate::i18n::tr(mon), t.get(..5)?))
            })().unwrap_or_default();
            let desc = crate::i18n::trf("Saved {}{}{}", &[&(when), &(if *wall { "" } else { "   ·   keeps your wallpaper" }), &(if *full { "   ·   with shortcuts and desktop settings" } else { "" })]);
            // (its card, with its pictures: profshot.rs. Its name and words here too, for the search)
            out.push(row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "person_pin", title: intern(name), desc: intern(&desc), ctl: Ctl::Custom(intern(&format!("profcard:{name}"))), show: Show::Always }));
            let act = |a: &str| intern(&format!("{a}:{name}"));
            cards.push(crate::profshot::Card { name: name.clone(), on, desc, acts: [("Switch", "", act("profile.apply")), ("Update", "", act("profile.update")),
                ("Publish", "", if on { "community.publish" } else { act("community.publish") }), ("", "delete", act("profile.remove"))] });
        }
        crate::profshot::set(cards);
        static SHARE: &[Btn] = &[Btn { label: "Publish…", icon: "share", act: "community.publish", primary: false, danger: false }, Btn { label: "Import…", icon: "file_open", act: "profile.shareimport", primary: false, danger: false }, Btn { label: "Export…", icon: "ios_share", act: "profile.shareexport", primary: true, danger: false }];
        static BACKUP: &[Btn] = &[Btn { label: "Back up…", icon: "download", act: "profile.export", primary: false, danger: false }];
        static RESTORE: &[Btn] = &[Btn { label: "Open…", icon: "folder_open", act: "profile.import", primary: false, danger: false }];
        out.extend([
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "share", title: "Share a profile", desc: "Your whole look as one file: widgets, wallpaper, borders, glass, bar and dock. Import adds someone else's to your profiles; switching to it keeps yours to go back to.", ctl: Ctl::Buttons(SHARE), show: Show::Always }),
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "keyboard", title: "From a keybind", desc: "monolith profile <name>   (e.g. a shortcut in Keyboard shortcuts › Apps that runs: monolith profile Gaming)", ctl: Ctl::Info, show: Show::Always }),
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "", title: "Backup", desc: "", ctl: Ctl::Head, show: Show::Always }),
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "upload_file", title: "Back up to a file", desc: "All your Monolith settings in one .json (to keep, or to take to another PC). What runs commands stays out: your idle actions and the terminal setting", ctl: Ctl::Buttons(BACKUP), show: Show::Always }),
            row(Row { page: "Profiles", key: "", def: Lit::Null, icon: "restore_page", title: "Bring back from a file", desc: "Only restore your own trusted backup or next.json. For downloaded profiles, use Share a profile → Import.", ctl: Ctl::Buttons(RESTORE), show: Show::Always }),
        ]);
        return out;
    }
    if page == "SoundEffects" && false {
        // (every event its own switch, under the effects)
        let on = prefs_on("sounds.enabled");
        return if on { crate::sounds::EVENTS.iter().map(|(id, name)| intern_row(Row { page: "SoundEffects", key: intern(&format!("sndev:{id}")), def: Lit::B(true), icon: "graphic_eq", title: name, desc: "", ctl: Ctl::Toggle, show: Show::Always })).collect() } else { Vec::new() };
    }
    if page == "Workspaces" && crate::drift::here() {
        // (DriftWM: no workspaces, its bookmarks are: nothing to set here)
        return vec![intern_row(Row { page: "Workspaces", key: "", def: Lit::Null, icon: "bookmark", title: "Bookmarks",
            desc: "On DriftWM the workspaces are its bookmarks, places on the canvas: Super+1 to 9 go to one, Super+Shift+1 to 9 move the window there", ctl: Ctl::Info, show: Show::Always })];
    }
    if page == "Workspaces" && crate::sway::here() {
        // (sway: its own numbered workspaces, made as they're used)
        return vec![intern_row(Row { page: "Workspaces", key: "", def: Lit::Null, icon: "view_column", title: "sway's workspaces",
            desc: "sway makes a workspace when you go to it and removes it when it's empty: Super+1 to 9 go to one, Super+Ctrl+1 to 9 move the window there", ctl: Ctl::Info, show: Show::Always })];
    }
    if page == "Workspaces" && crate::mango::here() {
        // (mango: one number of workspaces for every screen)
        return vec![intern_row(Row { page: "Workspaces", key: "wscount:*", def: Lit::N(0.0), icon: "monitor", title: "Every screen",
            desc: "mango gives each screen the same number of workspaces", ctl: Ctl::Number { from: 0.0, to: 31.0, step: 1.0, scale: 1.0, unit: "", zero: "Auto (9)" }, show: Show::Always })];
    }
    if page == "Workspaces" {
        let w = workspaces().lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut out = Vec::new();
        // (Bedrock: how windows are arranged, on all of them or on each its own)
        if crate::umbriel::bedrock() {
            static HOW: &[(Lit, &str)] = &[(Lit::S("scrolling"), "Scrolling"), (Lit::S("tiling"), "Tiling"), (Lit::S("canvas"), "Canvas")];
            static EACH: &[(Lit, &str)] = &[(Lit::S(""), "As the others"), (Lit::S("scrolling"), "Scrolling"), (Lit::S("tiling"), "Tiling"), (Lit::S("canvas"), "Canvas")];
            let (on, _) = rock_layouts();
            out.push(intern_row(Row { page: "Workspaces", key: "rocklay:all", def: Lit::S("scrolling"), icon: "view_quilt", title: if on { "Every other workspace" } else { "Every workspace" },
                desc: "Scrolling: side by side on an endless strip. Tiling: they share the screen, as on Hyprland. Canvas: they stay where you put them", ctl: Ctl::Choice(HOW), show: Show::Always }));
            out.push(intern_row(Row { page: "Workspaces", key: "rocklay:on", def: Lit::B(false), icon: "dashboard_customize", title: "A layout for each workspace",
                desc: "Each one below keeps its own. The layout's key (Super+Alt+P) then changes only the workspace you're on", ctl: Ctl::Toggle, show: Show::Always }));
            if on {
                for n in 1..=10 {
                    out.push(intern_row(Row { page: "Workspaces", key: intern(&format!("rocklay:{n}")), def: Lit::S(""), icon: "view_week", title: intern(&crate::i18n::trf("Workspace {}", &[&n.to_string()])), desc: "", ctl: Ctl::Choice(EACH), show: Show::Always }));
                }
            }
        }
        for (i, name) in w.0.iter().enumerate() {
            // (as Workspaces.qml: its name (the main one marked), what it is and its size; 0 is Auto)
            let o = &outputs()[name.as_str()];
            let what = format!("{}  ·  {} × {}", format!("{} {}", o["make"].as_str().unwrap_or(""), o["model"].as_str().unwrap_or("")).trim(), o["logical"]["width"].as_u64().or(o["modes"][o["current_mode"].as_u64().unwrap_or(0) as usize]["width"].as_u64()).unwrap_or(0), o["logical"]["height"].as_u64().or(o["modes"][o["current_mode"].as_u64().unwrap_or(0) as usize]["height"].as_u64()).unwrap_or(0));
            out.push(intern_row(Row { page: "Workspaces", key: intern(&format!("wscount:{name}")), def: Lit::N(0.0), icon: "monitor", title: intern(&format!("{name}{}", if i == 0 && w.0.len() > 1 { "  (main)" } else { "" })),
                desc: intern(&what), ctl: Ctl::Number { from: 0.0, to: 20.0, step: 1.0, scale: 1.0, unit: "", zero: "Auto" }, show: Show::Always }));
        }
        return out;
    }
    if page == "WallPlaylist" {
        let v = load();
        let pl = &v["wallpaper"]["playlist"];
        if pl["on"].as_bool() != Some(true) || pl["mode"].as_str() != Some("times") { return Vec::new(); }
        let mut out = vec![intern_row(Row { page: "WallPlaylist", key: "", def: Lit::Null, icon: "add_alarm", title: "Add a time", desc: "Uses the wallpaper you have now; pick another one first to use that", ctl: Ctl::Button { label: "Add", act: "pl.add" }, show: Show::Always })];
        for (i, e) in pl["times"].as_array().into_iter().flatten().enumerate() {
            let file = e["path"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            out.push(intern_row(Row { page: "WallPlaylist", key: intern(&format!("pltime:{i}")), def: Lit::S(""), icon: "alarm", title: intern(&crate::clockfmt::kept(e["at"].as_str().unwrap_or("—"))), desc: intern(&file), ctl: Ctl::Field { placeholder: "07:30" }, show: Show::Always }));
            out.push(intern_row(Row { page: "WallPlaylist", key: "", def: Lit::Null, icon: "delete", title: intern(&crate::clockfmt::kept(e["at"].as_str().unwrap_or("—"))), desc: "Take this time away", ctl: Ctl::Button { label: "Remove", act: intern(&format!("pl.remove:{i}")) }, show: Show::Always }));
        }
        return out;
    }
    if page == "Idle" {
        let v = load();
        let acts = v["idle"]["actions"].as_array().cloned().unwrap_or_default();
        let mut out = vec![intern_row(Row { page: "Idle", key: "", def: Lit::Null, icon: "terminal", title: "Run a command when you're away", desc: "After the time you set; the second command runs when you're back (optional)", ctl: Ctl::Button { label: "Add", act: "idle.add" }, show: Show::Always })];
        for (i, a) in acts.iter().enumerate() {
            let t = intern(a["name"].as_str().filter(|x| !x.is_empty()).unwrap_or("Action"));
            out.push(intern_row(Row { page: "Idle", key: intern(&format!("idleact:{i}:after")), def: Lit::N(600.0), icon: "bolt", title: t, desc: "After this long away", ctl: Ctl::Number { from: 5.0, to: 86400.0, step: 5.0, scale: 1.0, unit: "s", zero: "" }, show: Show::Always }));
            out.push(intern_row(Row { page: "Idle", key: intern(&format!("idleact:{i}:command")), def: Lit::S(""), icon: "terminal", title: t, desc: "The command", ctl: Ctl::Field { placeholder: "e.g. playerctl pause" }, show: Show::Always }));
            out.push(intern_row(Row { page: "Idle", key: intern(&format!("idleact:{i}:resume")), def: Lit::S(""), icon: "login", title: t, desc: "When you're back (optional)", ctl: Ctl::Field { placeholder: "e.g. playerctl play" }, show: Show::Always }));
            out.push(intern_row(Row { page: "Idle", key: "", def: Lit::Null, icon: "delete", title: t, desc: "Take it away", ctl: Ctl::Button { label: "Remove", act: intern(&format!("idle.remove:{i}")) }, show: Show::Always }));
        }
        return out;
    }
    // (Bedrock: its windows have a page of their own, winmove.rs)
    if page == "Animations" { return if crate::umbriel::bedrock() { Vec::new() } else { crate::pages::anim_rows() }; }
    if page == "WindowAnims" { return crate::winmove::rows(page); }
    if page == "Desktop" {
        let set = !load()["widgets"]["imagePath"].as_str().unwrap_or("").is_empty();
        let mut b = vec![Btn { label: "Choose…", icon: "folder_open", act: "widgets.pickimage", primary: true, danger: false }];
        if set { b.push(Btn { label: crate::i18n::clear(), icon: "", act: "widgets.clearimage", primary: false, danger: false }); }
        return vec![intern_row(Row { page: "Desktop", key: "widgets.imagePath", def: Lit::S(""), icon: "image", title: "Picture widget's picture", desc: "", ctl: Ctl::Buttons(intern_btns(b)), show: Show::Always })];
    }
    if page == "Dock" {
        // (how far from its edge: named for the edge it's on)
        let side = load()["dock"]["position"].as_str().unwrap_or("bottom").to_string();
        let (icon, title) = match side.as_str() { "top" => ("vertical_align_top", "How low it sits"), "bottom" => ("vertical_align_bottom", "How high it sits"), _ => ("width", "Distance from the edge") };
        return vec![intern_row(Row { page: "Dock", key: "dock.margin", def: Lit::N(12.0), icon, title, desc: "How far it is from the edge of the screen. You can also hold the dock for a second and drag it by its background", ctl: Ctl::Number { from: 0.0, to: 400.0, step: 1.0, scale: 1.0, unit: "px", zero: "" }, show: Show::Always })];
    }
    if page == "MenuOpening" || page == "WorkspaceSwitch" {
        let v = load();
        let opts = |list: Vec<(&'static str, String)>| -> &'static [(Lit, &'static str)] {
            use std::collections::HashMap;
            use std::sync::Mutex;
            static SEEN: Mutex<Option<HashMap<String, &'static [(Lit, &'static str)]>>> = Mutex::new(None);
            let key = format!("{list:?}");
            let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            let m = g.get_or_insert_with(HashMap::new);
            if let Some(x) = m.get(&key) { return x; }
            let x: &'static [(Lit, &'static str)] = Box::leak(list.into_iter().map(|(k, l)| (Lit::S(k), intern(&l))).collect::<Vec<_>>().into_boxed_slice());
            m.insert(key, x);
            x
        };
        if page == "MenuOpening" {
            let (list, icon) = crate::pages::menu_anims(&v);
            return vec![intern_row(Row { page: "MenuOpening", key: "menu:anim", def: Lit::Null, icon, title: "How menus open", desc: "", ctl: Ctl::Choice(opts(list)), show: Show::Not("theme.animations", Lit::B(true), Lit::B(false)) })];
        }
        return vec![intern_row(Row { page: "WorkspaceSwitch", key: "animations.workspaceSwitch.style", def: Lit::S("slidevert"), icon: "swap_vert", title: "Style", desc: "How the workspaces move", ctl: Ctl::Choice(opts(crate::pages::ws_styles(&v))), show: Show::Always })];
    }
    if page == "Wallpaper" {
        let v = load();
        let screens = crate::pages::screens();
        if screens.len() < 2 { return Vec::new(); }
        return screens.iter().map(|(name, w, h)| {
            let own = v["wallpaper"]["screens"][name.replace('.', "_")].as_str().unwrap_or("").to_string();
            let mut b = Vec::new();
            if !own.is_empty() { b.push(Btn { label: "Use the shared one", icon: "", act: intern(&format!("wall.shared:{name}")), primary: false, danger: false }); }
            b.push(Btn { label: "Pick", icon: "", act: intern(&format!("wall.pick:{name}")), primary: false, danger: false });
            intern_row(Row { page: "Wallpaper", key: "", def: Lit::Null, icon: "monitor", title: intern(&format!("{name} ({w}×{h})")),
                desc: intern(&if own.is_empty() { "Same as every screen".to_string() } else { crate::i18n::trf("Its own: {}", &[&(own.rsplit('/').next().unwrap_or(""))]) }), ctl: Ctl::Buttons(intern_btns(b)), show: Show::Always })
        }).collect();
    }
    if page == "Styles" {
        let v = load();
        let editing = crate::pages::EDITING.load(std::sync::atomic::Ordering::Relaxed);
        let changed = crate::pages::edit_theme(&v).is_some_and(|(k, _, _)| v["theme"]["overrides"][&k].as_object().is_some_and(|o| !o.is_empty()) || ["hue", "saturation", "brightness", "contrast"].iter().any(|a| crate::pages::adjust_of(&v, &k, a) != 0.0));
        let mut eb = Vec::new();
        // (there all the time the editor is open: coming with the first change, it moved the editor)
        if changed || editing { eb.push(Btn { label: "Reset all", icon: "undo", act: "colours.reset", primary: false, danger: false }); }
        eb.push(if editing { Btn { label: "Done", icon: "check", act: "colours.edit", primary: true, danger: false } } else { Btn { label: "Edit", icon: "edit", act: "colours.edit", primary: false, danger: false } });
        let edit_row = intern_row(Row { page: "Styles", key: "", def: Lit::Null, icon: "format_color_fill", title: "Edit colours", desc: "", ctl: Ctl::Buttons(intern_btns(eb)), show: Show::When(named_colours) });
        let now = crate::pages::palette_name(&v);
        let st = crate::draw::style_now();
        // (colours from the wallpaper are the Matugen card at the top of the colour themes now)
        let mut b = Vec::new();
        if st["colors"].is_object() { b.push(Btn { label: intern(&format!("{}'s colours", st["name"].as_str().unwrap_or("The style"))), icon: "", act: "palette:style", primary: now == "style", danger: false }); }
        let part = |k: &'static str| intern_row(Row { page: "Styles", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(k), show: Show::Always });
        return vec![intern_row(Row { page: "Styles", key: "theme.palette", def: Lit::Null, icon: "palette", title: "Where the colours come from", desc: "", ctl: Ctl::Buttons(intern_btns(b)), show: Show::Always }), edit_row, part("edit:whole"), part("edit:shell"), part("edit:apps")];
    }
    if page == "About" {
        let a = crate::pages::about_now();
        let mut out = vec![intern_row(Row { page: "About", key: "", def: Lit::Null, icon: "deployed_code", title: intern(&crate::i18n::trf("Monolith {}", &[&(crate::pages::version())])), desc: "A desktop shell for niri, Hyprland, sway, mango and DriftWM. GPL-3.0. Its settings are in ~/.config/monolith/next.json",
            ctl: Ctl::Buttons(&[Btn { label: "GitHub", icon: "open_in_new", act: "open:github", primary: false, danger: false }]), show: Show::Always })];
        let before = crate::heal::before();
        if !before.is_empty() && before != crate::pages::version() {
            out.push(intern_row(Row { page: "About", key: "", def: Lit::Null, icon: "history", title: "The version before", desc: intern(&crate::i18n::trf("Monolith {} is kept from before the last update. Your settings stay; you can come back the same way", &[&before])),
                ctl: Ctl::Button { label: "Go back to it", act: "rollback" }, show: Show::Always }));
        }
        out.extend(crate::snaps::rows());
        for c in &a.checks {
            let id = &c.id;
            let icon = match id.as_str() { "world" => "list_alt", "depclean" | "orphans" => "account_tree", "distfiles" => "download", "pkgcache" => "inventory_2", "aurcache" => "build", "flatunused" => "deployed_code", "flatdata" => "folder_delete", _ => "cleaning_services" };
            out.push(intern_row(Row { page: "About", key: "", def: Lit::Null, icon, title: intern(&c.title), desc: intern(&c.says()),
                // (nothing there to clean: no button for it)
                ctl: if c.state == "none" || (c.state == "look" && c.what.is_empty()) { Ctl::Info } else { Ctl::Button { label: if id == "world" { "Show" } else { "Clean…" }, act: intern(&format!("clean:{id}")) } }, show: Show::Always }));
        }
        return out;
    }
    if page == "MiniBars" {
        let v = load();
        let n = v["bar"]["minis"].as_array().map_or(0, |a| a.len());
        let mut out = vec![intern_row(Row { page: "MiniBars", key: "bar.minis", def: Lit::Null, icon: "view_agenda", title: "Mini bars", desc: "Little bars of their own, each with the modules you put in it, in a corner, the middle of an edge or down a side. Modules stay in the bar too (take one out in Layout & modules if you want it only here). Hold a mini bar to move it on the screen",
            ctl: Ctl::Buttons(&[Btn { label: "Move them", icon: "open_with", act: "mini.move", primary: false, danger: false }, Btn { label: "Add a mini bar", icon: "add", act: "mini.add", primary: true, danger: false }]), show: Show::Always })];
        const PLACES: &[(Lit, &str)] = &[(Lit::S("top-left"), "Top left corner"), (Lit::S("top"), "Top, in the middle"), (Lit::S("top-right"), "Top right corner"), (Lit::S("left"), "Left side"), (Lit::S("right"), "Right side"), (Lit::S("bottom-left"), "Bottom left corner"), (Lit::S("bottom"), "Bottom, in the middle"), (Lit::S("bottom-right"), "Bottom right corner")];
        const SHOWS: &[(Lit, &str)] = &[(Lit::S("bar"), "Like the bar"), (Lit::S("always"), "Always"), (Lit::S("dodge"), "Dodge windows"), (Lit::S("edge"), "Only when you touch the edge")];
        // (more than one screen: a big button for each at the top, the screen whose mini bars these
        // are; a new one goes on it. Ones made before there was a choice are on every screen)
        let screens = mini_screens();
        let picked = mini_pick(&screens);
        if screens.len() > 1 { out.insert(1, intern_row(Row { page: "MiniBars", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom("mini:screens"), show: Show::Always })); }
        for i in 0..n {
            let on = v["bar"]["minis"][i]["screen"].as_str().filter(|x| !x.is_empty());
            if screens.len() > 1 && on.is_some_and(|x| x != picked) { continue; }
            out.push(intern_row(Row { page: "MiniBars", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(intern(&format!("mini:card:{i}"))), show: Show::Always }));
            out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:place")), def: Lit::S("top-right"), icon: "", title: "Where it sits", desc: "", ctl: Ctl::Choice(PLACES), show: Show::Always }));
            out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:show")), def: Lit::S("bar"), icon: "", title: "When it shows", desc: "", ctl: Ctl::Choice(SHOWS), show: Show::Always }));
            out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:scale")), def: Lit::N(1.0), icon: "", title: "Size", desc: "", ctl: Ctl::Number { from: 0.6, to: 1.6, step: 0.01, scale: 1.0, unit: "%", zero: "" }, show: Show::Always }));
            // (how far from the side, and from the top or bottom: in the middle of an edge only that one)
            let place = v["bar"]["minis"][i]["place"].as_str().unwrap_or("top-right");
            let far = Ctl::Number { from: 0.0, to: 400.0, step: 1.0, scale: 1.0, unit: "px", zero: "" };
            if place.starts_with("top") || place.starts_with("bottom") { out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:offEdge")), def: Lit::N(8.0), icon: "", title: if place.starts_with("top") { "Distance from the top" } else { "Distance from the bottom" }, desc: "", ctl: far, show: Show::Always })); }
            if place.ends_with("left") || place.ends_with("right") { out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:offSide")), def: Lit::N(8.0), icon: "", title: "Distance from the side", desc: "", ctl: far, show: Show::Always })); }
            out.push(intern_row(Row { page: "MiniBars", key: intern(&format!("mini:{i}:clear")), def: Lit::B(true), icon: "", title: "Windows keep clear of it", desc: "", ctl: Ctl::Toggle, show: Show::Always }));
        }
        return out;
    }
    if page == "Keybinds" { return crate::keyspage::rows(); }
    if page == "Clips" { return crate::keyspage::rows_of(&["Save a clip", "Save the last 15 seconds", "Save the last 30 seconds", "Save the last minute", "Mark this moment", "Record until pressed again", "Your clips' window"]); }
    if page == "BarScreens" {
        // (each screen: the bar on it, the dock on it)
        let names: Vec<String> = Some(outputs())
            .and_then(|v| v.as_object().map(|m| { let mut k: Vec<String> = m.keys().cloned().collect(); k.sort(); k })).unwrap_or_default();
        let mut out = Vec::new();
        for n in names {
            out.push(intern_row(Row { page: "BarScreens", key: intern(&format!("hide:bar|{n}")), def: Lit::B(true), icon: "toolbar", title: "Bar on this screen", desc: intern(&n), ctl: Ctl::Toggle, show: Show::Always }));
            out.push(intern_row(Row { page: "BarScreens", key: intern(&format!("hide:dock|{n}")), def: Lit::B(true), icon: "dock_to_bottom", title: "Dock on this screen", desc: intern(&n), ctl: Ctl::Toggle, show: Show::Always }));
        }
        return out;
    }
    if page == "Menus" {
        // (out of the bar or a side; then each menu's own two places)
        let v = load();
        let leak_opts = |l: Vec<(String, String)>| intern_opts(l);
        let bp = crate::pages::bar_places(&v);
        defapps().insert("menus:bar".into(), (crate::pages::bar_default(&v), leak_opts(bp.iter().map(|p| (p.0.to_string(), p.1.clone())).collect())));
        let mut own_bar: Vec<(String, String)> = vec![("same".into(), "Same as the default".into()), ("off".into(), "Off: float".into())];
        own_bar.extend(bp.iter().skip(1).map(|p| (p.0.to_string(), p.1.clone())));
        let mut own_float: Vec<(String, String)> = vec![(String::new(), "Same as the default".into())];
        own_float.extend(crate::pages::FLOAT_PLACES.iter().map(|p| (p.0.to_string(), p.1.to_string())));
        let (ob, of) = (leak_opts(own_bar), leak_opts(own_float));
        let mut out = vec![intern_row(Row { page: "Menus", key: "menus:barplace", def: Lit::Null, icon: if crate::pages::bar_edge(&v) == "bottom" { "vertical_align_top" } else { "vertical_align_bottom" }, title: "Menus come out of the bar", desc: "Like macOS: pick From the bar and every menu grows out of the bar there (or slides in from a side of the screen). Off: menus float where Floating says. Each menu can have its own below", ctl: Ctl::DynChoice("menus:bar"), show: Show::Always })];
        for (id, title, icon) in crate::pages::MENUS {
            let (b, f) = crate::pages::menu_own(&v, id);
            defapps().insert(format!("menus:ob:{id}"), (b, ob));
            defapps().insert(format!("menus:of:{id}"), (f, of));
            out.push(intern_row(Row { page: "Menus", key: intern(&format!("menuown:{id}")), def: Lit::Null, icon, title, desc: "", ctl: Ctl::DynChoice(intern(&format!("menus:ob:{id}"))), show: Show::Always }));
            out.push(intern_row(Row { page: "Menus", key: intern(&format!("menufloat:{id}")), def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::DynChoice(intern(&format!("menus:of:{id}"))), show: Show::Always }));
        }
        return out;
    }
    if page == "Apps" {
        let n = load()["search"]["hidden"].as_array().map_or(0, |a| a.len());
        let part = |k: &'static str| intern_row(Row { page: "Apps", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(k), show: Show::Always });
        return vec![
            intern_row(Row { page: "Apps", key: "", def: Lit::Null, icon: "visibility_off", title: "Apps in the launcher", desc: "", ctl: Ctl::Buttons(if n > 0 { &[Btn { label: "Show all", icon: "", act: "search.hidden.reset", primary: false, danger: false }] } else { &[] }), show: Show::Always }),
            intern_row(Row { page: "Apps", key: "apps:find", def: Lit::S(""), icon: "", title: "", desc: "", ctl: Ctl::Field { placeholder: "Find an app" }, show: Show::Always }),
            part("apps:list"),
        ];
    }
    if page == "AppIcons" { return crate::appicons::rows(); }
    if page == "Software" {
        // (Start at login: a box to find an app, the apps found under it; the AppImages after)
        let all = crate::pages::STARTUP_ALL.load(std::sync::atomic::Ordering::Relaxed);
        let part = |k: &'static str| intern_row(Row { page: "Software", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(k), show: Show::Always });
        return vec![
            intern_row(Row { page: "Software", key: "startup:find", def: Lit::S(""), icon: "rocket_launch", title: "Startup apps", desc: "", ctl: Ctl::FieldBtn { placeholder: "Find an app", label: if all { "Only these" } else { "All apps" }, icon: "" }, show: Show::Always }),
            part("su:list"),
            part("ai:list"),
        ];
    }
    if page != "Display" { return Vec::new(); }
    // (as Display.qml: the arrangement, the screen to set up, then that screen's card)
    let mut out = vec![intern_row(Row { page: "Display", key: "arrange", def: Lit::Null, icon: "drag_pan", title: "Arrangement", desc: "Click a screen to set it up below. Drag it to move it: it snaps against the others, lined up with their edges or middles (no gaps, no overlaps)", ctl: Ctl::Arrange, show: Show::Always })];
    let v = outputs();
    if !v.is_object() { return out; }
    let mut names: Vec<String> = v.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    names.sort();
    if names.is_empty() { return out; }
    // (a screen without a make and model, a virtual one: its name alone, no "·" after it)
    let label = |n: &str| { let o = &v[n]; let m = format!("{} {}", o["make"].as_str().unwrap_or(""), o["model"].as_str().unwrap_or("")); let m = m.trim(); if m.is_empty() { n.to_string() } else { format!("{n}  ·  {m}") } };
    let picked = { let p = DISPLAY_PICK.lock().map(|x| x.clone()).unwrap_or_default(); if names.contains(&p) { p } else { names[0].clone() } };
    defapps().insert("displays".into(), (picked.clone(), intern_opts(names.iter().map(|n| (n.clone(), label(n))).collect())));
    out.push(intern_row(Row { page: "Display", key: "display:pick", def: Lit::Null, icon: "desktop_windows", title: "Display", desc: "The screen to set up", ctl: Ctl::DynChoice("displays"), show: Show::Always }));
    let name = picked;
    let o = &v[name.as_str()];
    let block = format!("output \"{name}\"");
    let on = o["current_mode"].is_u64();
    let modes: Vec<(u64, u64, u64)> = o["modes"].as_array().into_iter().flatten().filter_map(|m| Some((m["width"].as_u64()?, m["height"].as_u64()?, m["refresh_rate"].as_u64()?))).collect();
    let cur = o["current_mode"].as_u64().and_then(|i| modes.get(i as usize)).copied();
    let scale = o["logical"]["scale"].as_f64().unwrap_or(1.0);
    let mirror = o["mirror_of"].as_str().unwrap_or("").to_string();
    let card = |t: &'static str| intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(t), show: Show::Always });
    out.push(card("disp:card:start"));
    let state = if !mirror.is_empty() && on { crate::i18n::trf("Showing the same as {}", &[&(mirror)]) } else if let Some((w, h, r)) = cur { if r == 0 { format!("{w} × {h}, scale {}", (scale * 100.0).round() / 100.0) } else { format!("{w} × {h} at {} Hz, scale {}", (r as f64 / 1000.0).round(), (scale * 100.0).round() / 100.0) } } else { "Off".into() };
    out.push(intern_row(Row { page: "Display", key: intern(&format!("niri-off:{block}")), def: Lit::B(true), icon: "monitor", title: intern(&label(&name)), desc: intern(&state),
        // (DriftWM can't switch a screen off: it refuses, "out of scope" in its own words. Its name, no switch)
        ctl: if crate::drift::here() { Ctl::Info } else { Ctl::Toggle }, show: Show::Always }));
    // (Bedrock: the screen the mouse starts on at login, one of them)
    if crate::umbriel::bedrock() && on {
        out.push(intern_row(Row { page: "Display", key: intern(&format!("mainscreen:{name}")), def: Lit::B(false), icon: "star", title: "Main monitor", desc: "The mouse starts here when you log in. Only one screen is the main one; none picked, it's the biggest", ctl: Ctl::Toggle, show: Show::Always }));
    }
    if let Some((cw, ch, cr)) = cur {
        // (the sizes, biggest first; the rates at this size, fastest first)
        let mut sizes: Vec<(u64, u64)> = Vec::new();
        for m in &modes { if !sizes.contains(&(m.0, m.1)) { sizes.push((m.0, m.1)); } }
        sizes.sort_by_key(|z| std::cmp::Reverse(z.0 * z.1));
        let best = |w: u64, h: u64| modes.iter().filter(|m| m.0 == w && m.1 == h).max_by_key(|m| m.2).copied();
        defapps().insert(format!("sizes:{name}"), (format!("{cw}x{ch}@{:.3}", best(cw, ch).map_or(cr, |m| m.2) as f64 / 1000.0), intern_opts(sizes.iter().filter_map(|z| { let m = best(z.0, z.1)?; Some((format!("{}x{}@{:.3}", m.0, m.1, m.2 as f64 / 1000.0), format!("{} × {}", z.0, z.1))) }).collect())));
        out.push(intern_row(Row { page: "Display", key: intern(&format!("dispsize:{block}")), def: Lit::Null, icon: "aspect_ratio", title: "Resolution", desc: "", ctl: Ctl::DynChoice(intern(&format!("sizes:{name}"))), show: Show::Always }));
        let mut rates: Vec<u64> = Vec::new();
        let mut seen: Vec<u64> = Vec::new();
        let mut at_size: Vec<u64> = modes.iter().filter(|m| m.0 == cw && m.1 == ch).map(|m| m.2).collect();
        at_size.sort_by(|a, b| b.cmp(a));
        for r in at_size { let hz = (r as f64 / 1000.0).round() as u64; if seen.contains(&hz) { continue; } seen.push(hz); rates.push(if (cr as f64 / 1000.0).round() as u64 == hz { cr } else { r }); }
        if rates.len() > 1 {
            defapps().insert(format!("rates:{name}"), (format!("{cw}x{ch}@{:.3}", cr as f64 / 1000.0), intern_opts(rates.iter().map(|r| (format!("{cw}x{ch}@{:.3}", *r as f64 / 1000.0), format!("{:.0} Hz", *r as f64 / 1000.0))).collect())));
            out.push(intern_row(Row { page: "Display", key: intern(&format!("niri:{block}|mode")), def: Lit::Null, icon: "speed", title: "Refresh rate", desc: "", ctl: Ctl::DynChoice(intern(&format!("rates:{name}"))), show: Show::Always }));
        }
        out.push(intern_row(Row { page: "Display", key: intern(&format!("niri:{block}|scale")), def: Lit::N(scale), icon: "zoom_in", title: "Scale", desc: "Bigger text and controls on this screen", ctl: Ctl::Number { from: 0.5, to: 4.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always }));
        // (turned: a screen standing on its side or hanging upside down, and its mirror images. Both
        // compositors count the turns as Wayland does, so one list serves: niri's names for them)
        let turn = match &o["logical"]["transform"] {
            Value::Number(n) => (n.as_u64().unwrap_or(0) as usize).min(7),
            Value::String(t) => { let t: String = t.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect(); ["normal", "90", "180", "270", "flipped", "flipped90", "flipped180", "flipped270"].iter().position(|x| *x == t).unwrap_or(0) }
            _ => 0,
        };
        defapps().insert(format!("rot:{name}"), (TURNS[turn].0.to_string(), intern_opts(TURNS.iter().map(|t| (t.0.to_string(), t.1.to_string())).collect())));
        out.push(intern_row(Row { page: "Display", key: intern(&format!("disprot:{block}")), def: Lit::S("normal"), icon: "screen_rotation", title: "Rotation", desc: "Turns the picture for a screen that stands on its side or hangs upside down", ctl: Ctl::DynChoice(intern(&format!("rot:{name}"))), show: Show::Always }));
        // (how bright this screen is: a laptop's backlight, a monitor's own brightness set over
        // its cable (DDC/CI), as its buttons do. What can't be set says why)
        match crate::bright::level(&name) {
            Ok(b) => {
                defapps().insert(format!("bright:{name}"), (b.to_string(), &[]));
                out.push(intern_row(Row { page: "Display", key: intern(&format!("bright:{name}")), def: Lit::N(100.0), icon: "brightness_medium", title: "Brightness", desc: if crate::bright::built_in(&name) { "This screen's backlight" } else { "The monitor's own brightness, as its buttons set it" },
                    ctl: Ctl::Number { from: if crate::bright::built_in(&name) { 1.0 } else { 0.0 }, to: 100.0, step: 5.0, scale: 1.0, unit: "%", zero: "" }, show: Show::Always }));
            }
            Err(why) => {
                use crate::bright::Why;
                let said = match why {
                    Why::Looking => crate::i18n::tr("Looking…"),
                    Why::NoBrightnessctl => crate::i18n::tr("Needs brightnessctl, which isn't installed: the backlight is set with it"),
                    Why::NoBacklight => crate::i18n::tr("No backlight was found for this screen"),
                    Why::NoDdcutil => crate::i18n::tr("Needs ddcutil, which isn't installed: a monitor's own brightness is set with it"),
                    Why::NoAnswer => crate::i18n::tr("This screen doesn't take brightness commands over its cable (DDC). Many TVs don't; on a monitor it can be turned on in its own menu"),
                };
                out.push(intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "brightness_medium", title: "Brightness", desc: intern(&said), ctl: Ctl::Info, show: Show::Always }));
            }
        }
        // (HDR, Hyprland's, on a screen that has it and shows its own picture: 10 bits a colour
        // and the HDR preset in its rule. niri and mango have none yet)
        if crate::hypr::here() && o["hdr_ok"].as_bool() == Some(true) && mirror.is_empty() {
            let hdr = o["hdr"].as_bool() == Some(true);
            defapps().insert(format!("hdr:{name}"), (if hdr { "1" } else { "0" }.to_string(), &[]));
            defapps().insert(format!("sdr:{name}"), (format!("{}", o["sdr_brightness"].as_f64().unwrap_or(1.0)), &[]));
            out.push(intern_row(Row { page: "Display", key: intern(&format!("hyprhdr:{name}")), def: Lit::B(false), icon: "contrast", title: "HDR", desc: "Brighter highlights and more colours in games and videos made for it. Still experimental in Hyprland; the screen goes dark for a moment when it changes", ctl: Ctl::Toggle, show: Show::Always }));
            if hdr {
                out.push(intern_row(Row { page: "Display", key: intern(&format!("hyprsdr:{name}")), def: Lit::N(1.0), icon: "brightness_medium", title: "Brightness of everything else", desc: "How bright what isn't HDR is while HDR is on: the desktop and most apps", ctl: Ctl::Number { from: 0.5, to: 2.0, step: 0.05, scale: 1.0, unit: "%", zero: "" }, show: Show::Always }));
            }
        }
        // (HDR on sway: its own switch, where sway can (the screen has it, and sway runs on its
        // Vulkan renderer); a screen that has it while sway can't: said why)
        if crate::sway::here() && mirror.is_empty() {
            let (can, on) = crate::sway::hdr(&name);
            if can {
                defapps().insert(format!("hdr:{name}"), (if on { "1" } else { "0" }.to_string(), &[]));
                out.push(intern_row(Row { page: "Display", key: intern(&format!("swayhdr:{name}")), def: Lit::B(false), icon: "contrast", title: "HDR", desc: "Brighter highlights and more colours in games and videos made for it. The screen goes dark for a moment when it changes", ctl: Ctl::Toggle, show: Show::Always }));
            } else if crate::sway::edid_hdr(&name) {
                out.push(intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "contrast", title: "HDR", desc: "This screen can show HDR, but sway only does it with its Vulkan renderer. Start sway with WLR_RENDERER=vulkan (in its login entry), and the switch is here", ctl: Ctl::Info, show: Show::Always }));
            }
        }
        // (HDR, Bedrock's, on a screen that takes it and shows its own picture. Switched on, it's
        // tried first: a notice asks to keep it, and Bedrock switches it off again by itself when
        // nobody does (main.rs). A screen without HDR has no row: most have none)
        if crate::umbriel::bedrock() && on && mirror.is_empty() && o["hdr"]["can"].as_bool() == Some(true) {
            let live = o["hdr"]["live"].as_bool() == Some(true);
            defapps().insert(format!("hdr:{name}"), (if live { "1" } else { "0" }.to_string(), &[]));
            defapps().insert(format!("sdr:{name}"), (format!("{}", o["hdr"]["brightness"].as_f64().unwrap_or(203.0)), &[]));
            out.push(intern_row(Row { page: "Display", key: intern(&format!("bedrockhdr:{name}")), def: Lit::B(false), icon: "contrast", title: "HDR", desc: "Brighter highlights and more colours in games and videos made for it. The screen goes dark for a moment when it changes", ctl: Ctl::Toggle, show: Show::Always }));
            if live {
                let most = o["hdr"]["most"].as_f64().unwrap_or(500.0).max(100.0);
                out.push(intern_row(Row { page: "Display", key: intern(&format!("bedrocksdr:{name}")), def: Lit::N(203.0), icon: "brightness_medium", title: "Brightness of everything else", desc: "How bright what isn't HDR is while HDR is on: the desktop and most apps", ctl: Ctl::Number { from: 80.0, to: most, step: 5.0, scale: 1.0, unit: "nits", zero: "" }, show: Show::Always }));
            }
        }
        // (variable refresh rate, Bedrock's: the screen follows a game's frames. Off as it always
        // was, while a fullscreen window is there, or always. A screen that can't: said, so nobody
        // looks for the switch)
        if crate::umbriel::bedrock() && on && mirror.is_empty() && o["vrr"].is_object() {
            if o["vrr"]["can"].as_bool() == Some(true) {
                let opts = vec![("off".to_string(), "Off".to_string()), ("fullscreen".to_string(), "Fullscreen only".to_string()), ("on".to_string(), "Always".to_string())];
                defapps().insert(format!("vrr:{name}"), (o["vrr"]["mode"].as_str().unwrap_or("off").to_string(), intern_opts(opts)));
                out.push(intern_row(Row { page: "Display", key: intern(&format!("bedrockvrr:{name}")), def: Lit::S("off"), icon: "speed", title: "Variable refresh rate", desc: "The screen shows each frame of a game or video when it's ready, not at its own fixed rate (FreeSync, G-Sync Compatible). Smoother when a game runs below the screen's rate. Fullscreen only keeps the desktop at its steady rate", ctl: Ctl::DynChoice(intern(&format!("vrr:{name}"))), show: Show::Always }));
            } else {
                out.push(intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "speed", title: "Variable refresh rate", desc: "This screen doesn't offer it over this cable, or it's switched off in the screen's own menu (FreeSync, Adaptive-Sync)", ctl: Ctl::Info, show: Show::Always }));
            }
        }
        // (HDMI: the picture drawn smaller for a TV that zooms in; niri with Monolith's patch, Bedrock)
        if name.starts_with("HDMI") {
            let us = underscan().lock().unwrap_or_else(|e| e.into_inner()).clone();
            let me = &us["outputs"][name.as_str()];
            let driver = me["driver"].as_str().unwrap_or("");
            let most = me["max"].as_f64().unwrap_or(0.0);
            let driver_ok = driver.is_empty() || ["amdgpu", "radeon", "nouveau"].contains(&driver);
            let can = me["can"].as_bool() != Some(false);
            if can && driver_ok && us["patched"].as_bool() == Some(true) && most > 0.0 {
                out.push(intern_row(Row { page: "Display", key: intern(&format!("underscan:{name}")), def: Lit::N(0.0), icon: "fit_screen", title: "HDMI scaling", desc: "Makes the picture smaller so a TV that zooms in shows the edges. The screen goes dark for a moment when it changes",
                    ctl: Ctl::Number { from: 0.0, to: most.max(0.5), step: 0.5, scale: 1.0, unit: "%", zero: "" }, show: Show::Always }));
            } else {
                let why = if !driver_ok { crate::i18n::trf("Edges cut off on a TV? This graphics driver ({}) can't draw the picture smaller (only AMD's and nouveau can), so turn the zoom off on the TV: Samsung, Picture Size → Fit to Screen; LG, Just Scan; Sony, Full Pixel", &[&(driver)]) }
                    else if !can { crate::i18n::trf("Edges cut off on a TV? The picture can't be drawn smaller on {}, so turn the zoom off on the TV: Samsung, Picture Size → Fit to Screen; LG, Just Scan; Sony, Full Pixel", &[&name]) }
                    else if us["restart"].as_bool() == Some(true) { crate::i18n::trf("Installed: log out and in to start using it ({} is still running the version from before)", &[&(if crate::hypr::here() { "Hyprland" } else if crate::mango::here() { "mango" } else if crate::umbriel::bedrock() { "Bedrock" } else { "niri" })]) }
                    // (Bedrock does it by itself: an older one is all that can be missing)
                    else if crate::umbriel::bedrock() { crate::i18n::tr("Edges cut off on a TV? This Bedrock is from before HDMI scaling: update Monolith, then log out and in").to_string() }
                    else { crate::i18n::trf("Edges cut off on a TV? This needs {} with Monolith's HDMI scaling patch: turn on \"HDMI scaling\" in the installer's menu (monolith install). Until then, on the TV: Samsung, Picture Size → Fit to Screen; LG, Just Scan; Sony, Full Pixel", &[&(if crate::hypr::here() { "Hyprland's display library" } else { "niri" })]) };
                out.push(intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "fit_screen", title: "HDMI scaling", desc: intern(&why), ctl: Ctl::Info, show: Show::Always }));
            }
        }
        // (another screen to show the same as)
        let others: Vec<String> = names.iter().filter(|n| **n != name && v[n.as_str()]["current_mode"].is_u64() && v[n.as_str()]["mirror_of"].as_str().unwrap_or("").is_empty()).cloned().collect();
        if !others.is_empty() || !mirror.is_empty() {
            if crate::hypr::here() || crate::umbriel::bedrock() {
                let mut opts = vec![(String::new(), "Off (its own screen)".to_string())];
                opts.extend(others.iter().map(|n| (n.clone(), crate::i18n::trf("Same as {}", &[&(n)]))));
                defapps().insert(format!("mirror:{name}"), (mirror.clone(), intern_opts(opts)));
                out.push(intern_row(Row { page: "Display", key: intern(&format!("hyprmirror:{name}")), def: Lit::S(""), icon: "screen_share", title: "Mirror", desc: if mirror.is_empty() { "Show the same picture as another screen, say on a TV or projector" } else { "Shows the same as another screen (turns on with it)" }, ctl: Ctl::DynChoice(intern(&format!("mirror:{name}"))), show: Show::Always }));
            } else {
                out.push(intern_row(Row { page: "Display", key: "", def: Lit::Null, icon: "screen_share", title: "Mirror", desc: if crate::mango::here() { "mango can't mirror screens" } else { "niri can't mirror screens yet" }, ctl: Ctl::Info, show: Show::Always }));
            }
        }
    }
    out.push(card("disp:card:end"));
    // (Bedrock, for all its screens: what a game is told a scaled screen's size is)
    if crate::umbriel::bedrock() {
        out.push(intern_row(Row { page: "Display", key: "bedrock:x11real", def: Lit::B(false), icon: "sports_esports", title: "Real resolution for games", desc: "On a scaled screen, games and other X11 apps see the screen's real resolution and stay sharp, not the smaller scaled one stretched. A few old X11 apps get small. For apps opened after the change", ctl: Ctl::Toggle, show: Show::Always }));
    }
    out
}

/// a screen's turns (Monitors → Rotation): niri's word for each, in Wayland's order (Hyprland's
/// number is the place in this list), and what Settings calls it
pub const TURNS: [(&str, &str); 8] = [("normal", "Normal"), ("90", "90°"), ("180", "180° (upside down)"), ("270", "270°"),
    ("flipped", "Mirrored"), ("flipped-90", "Mirrored, 90°"), ("flipped-180", "Mirrored, 180°"), ("flipped-270", "Mirrored, 270°")];

thread_local! { static CARD_H: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) }; }

/// the screen Monitors sets up (picked from its list)
pub static DISPLAY_PICK: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// Mini bars: the screen picked at the top of the page
pub static MINI_PICK: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// the screens that are on: name, and its make and model (or size) to show under it
pub fn mini_screens() -> Vec<(String, String)> {
    let v = outputs();
    let mut out: Vec<(String, String)> = v.as_object().map(|m| m.iter().filter(|(_, o)| o["current_mode"].is_u64() || o["current_mode"].is_null() && o["logical"].is_object()).map(|(n, o)| {
        let mm = format!("{} {}", o["make"].as_str().unwrap_or(""), o["model"].as_str().unwrap_or("")).trim().to_string();
        let size = o["logical"]["width"].as_u64().zip(o["logical"]["height"].as_u64()).map(|(w, h)| format!("{w} × {h}")).unwrap_or_default();
        (n.clone(), if mm.is_empty() { size } else { mm })
    }).collect()).unwrap_or_default();
    out.sort();
    out
}
/// the screen picked on the Mini bars page (the first, none picked yet)
pub fn mini_pick(screens: &[(String, String)]) -> String {
    let p = MINI_PICK.lock().map(|x| x.clone()).unwrap_or_default();
    if screens.iter().any(|s| s.0 == p) { p } else { screens.first().map(|s| s.0.clone()).unwrap_or_default() }
}

/// HDMI scaling's state (scripts/underscan.py read), read with the Display page
pub fn underscan() -> &'static Mutex<Value> { static U: OnceLock<Mutex<Value>> = OnceLock::new(); U.get_or_init(|| Mutex::new(Value::Null)) }
/// (asked only where there's an HDMI screen to show it for, and not again within a few seconds:
/// it's a helper started and waited for, 70 to 80 ms, and it ran at every change on the Displays
/// page, HDMI or not. What Settings itself sets is put in the kept answer at once, main.rs)
fn underscan_load(hdmi: bool) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if !hdmi { return; }
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed().as_secs() < 8) { return; }
        *last = Some(std::time::Instant::now());
    }
    underscan_read();
}
fn underscan_ask(args: &[&str]) -> Option<Value> {
    let d = crate::makepal::shell_dir()?;
    let o = std::process::Command::new("python3").arg(d.join("scripts/underscan.py")).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    serde_json::from_slice(&o.stdout).ok()
}
fn underscan_read() {
    let v = underscan_ask(&["read"]).unwrap_or_default();
    let mut u = underscan().lock().unwrap_or_else(|e| e.into_inner());
    *u = with_wishes(v, &WISHES.lock().unwrap_or_else(|e| e.into_inner()));
}
/// moved in Settings and not set yet: shown as they're moved. Everything else is what the screen has
static WISHES: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());
fn with_wishes(mut v: Value, wishes: &[(String, f64)]) -> Value {
    for (n, pct) in wishes { if v["outputs"][n.as_str()].is_object() { v["outputs"][n.as_str()]["pct"] = (*pct).into(); } }
    v
}
/// a screen's slider moved: shown at once, set once it stops (`underscan_set`)
pub fn underscan_wish(name: &str, pct: f64) {
    let mut w = WISHES.lock().unwrap_or_else(|e| e.into_inner());
    w.retain(|x| x.0 != name);
    w.push((name.into(), pct));
    drop(w);
    if let Ok(mut u) = underscan().lock() { u["outputs"][name]["pct"] = pct.into(); }
}
/// …set: on a thread, one screen after the other, then read again, so the slider shows what the
/// screen really got; one that couldn't be is said (#1234, #1235)
pub fn underscan_set(name: &str, pct: f64) {
    let name = name.to_string();
    std::thread::spawn(move || {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let got = underscan_ask(&["set", &name, &format!("{pct:.1}")]).unwrap_or_default();
        // (moved again meanwhile: that wish stays)
        WISHES.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| *x != (name.clone(), pct));
        underscan_read();
        drop(one);
        crate::pages::redraw();
        if got["ok"] == true { return; }
        let say = match got["why"].as_str() {
            Some("gone") => crate::i18n::trf("{} isn't connected any more: nothing was changed", &[&name]),
            Some("cant") => crate::i18n::trf("The picture can't be drawn smaller on {}: nothing was changed", &[&name]),
            _ => crate::i18n::trf("Nothing was changed: {}", &[&got["error"].as_str().unwrap_or("underscan.py")]),
        };
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", crate::i18n::tr("HDMI scaling"), &say]).spawn());
    });
}
#[cfg(test)]
mod underscan_tests {
    use super::*;
    use serde_json::json;
    /// what a screen really has is shown, but one still being moved stays where it was moved to
    #[test]
    fn a_slider_being_moved_isnt_put_back() {
        let had = json!({ "outputs": { "HDMI-A-1": { "pct": 1.7 }, "HDMI-A-2": { "pct": 0.0 } } });
        let v = with_wishes(had.clone(), &[("HDMI-A-2".into(), 4.0), ("HDMI-A-9".into(), 3.0)]);
        assert_eq!(v, json!({ "outputs": { "HDMI-A-1": { "pct": 1.7 }, "HDMI-A-2": { "pct": 4.0 } } }));
        assert_eq!(with_wishes(Value::Null, &[("HDMI-A-1".into(), 4.0)])["outputs"]["HDMI-A-1"], Value::Null);
    }
}

/// the screens being arranged: (name, x, y, w, h) in the layout's logical pixels
#[derive(Default, Clone, Debug)]
pub struct Arr {
    pub screens: Vec<(String, f32, f32, f32, f32)>,
    /// the one being dragged, and where in it it was taken
    pub drag: Option<(usize, f32, f32)>,
    /// moved since it was read (Apply shows)
    pub dirty: bool,
    /// how the preview was drawn: logical → window (k, x0, y0)
    pub view: (f32, f32, f32),
    /// while dragging: where it would land (logical x, y), and whether it's snapped there now
    pub ghost: Option<(f32, f32, bool)>,
    /// how each screen is turned (Wayland's count: 0 normal, 1 90°, 2 180°, 3 270°, 4–7 mirrored)
    pub turns: std::collections::HashMap<String, i64>,
    /// a screen just turned: how far (degrees) its card spins to its new way round, the spin not
    /// begun yet (the drawing starts it)
    pub spin_new: std::collections::HashMap<String, f32>,
    /// spins going on: the degrees each started from
    pub spin: std::collections::HashMap<String, f32>,
    /// spins kept back while Settings' own screen turns (its window is fitted again first)
    pub spin_hold: std::collections::HashMap<String, f32>,
}

/// a screen's turn as an output list says it: a number (wlr) or niri's name ("90", "Flipped270")
pub fn turn_index(t: &Value) -> i64 {
    match t {
        Value::Number(n) => (n.as_u64().unwrap_or(0) as i64).min(7),
        Value::String(t) => { let t: String = t.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect(); ["normal", "90", "180", "270", "flipped", "flipped90", "flipped180", "flipped270"].iter().position(|x| *x == t).unwrap_or(0) as i64 }
        _ => 0,
    }
}

impl Arr {
    fn outputs() -> Value {
        outputs()
    }
    fn count_on() -> usize { Self::outputs().as_object().map_or(0, |m| m.values().filter(|o| o["logical"].is_object()).count()) }
    pub fn load(&mut self) {
        let v = Self::outputs();
        let mut l: Vec<(String, f32, f32, f32, f32)> = v.as_object().into_iter().flatten().filter_map(|(n, o)| {
            let g = &o["logical"];
            Some((n.clone(), g["x"].as_f64()? as f32, g["y"].as_f64()? as f32, g["width"].as_f64()? as f32, g["height"].as_f64()? as f32))
        }).collect();
        l.sort_by(|a, b| a.0.cmp(&b.0));
        // (turned since the last look, by Settings or anything else: its card spins round to it)
        let turns: std::collections::HashMap<String, i64> = v.as_object().into_iter().flatten().filter(|(_, o)| o["logical"].is_object()).map(|(n, o)| (n.clone(), turn_index(&o["logical"]["transform"]))).collect();
        let mut spin_new = std::mem::take(&mut self.spin_new);
        for (n, t) in &turns {
            if let Some(old) = self.turns.get(n) { if old != t && !spin_new.contains_key(n) { spin_new.insert(n.clone(), Self::spin_of(*old, *t)); } }
        }
        let spin = std::mem::take(&mut self.spin);
        let spin_hold = std::mem::take(&mut self.spin_hold);
        *self = Arr { screens: l, turns, spin_new, spin, spin_hold, ..Default::default() };
    }
    /// how far a card spins going from one turn to another (degrees, the short way; a mirror
    /// alone: none)
    fn spin_of(old: i64, new: i64) -> f32 {
        let mut d = ((new % 4) - (old % 4)) as f32 * 90.0;
        if d > 180.0 { d -= 360.0; }
        if d <= -180.0 { d += 360.0; }
        d
    }
    /// a turn picked in Settings: the card turned at once (a screen on its side is tall), and
    /// spinning there; the compositor's own answer read after confirms it
    pub fn turn_to(&mut self, name: &str, to: &str, own: bool) {
        let new = TURNS.iter().position(|t| t.0 == to).unwrap_or(0) as i64;
        let old = self.turns.get(name).copied().unwrap_or(0);
        if new == old { return; }
        if old % 2 != new % 2 {
            if let Some(s) = self.screens.iter_mut().find(|s| s.0 == name) { std::mem::swap(&mut s.3, &mut s.4); }
        }
        let d = Self::spin_of(old, new);
        // (Settings' own screen standing up or lying down: its window is fitted to it again
        // first, so the spin is seen whole and not on a window hanging off the screen)
        if d != 0.0 { if own && old % 2 != new % 2 { self.spin_hold.insert(name.to_string(), d); } else { self.spin_new.insert(name.to_string(), d); } }
        self.turns.insert(name.to_string(), new);
    }
    pub fn grab(&mut self, k: usize, wx: f32, wy: f32) {
        let (sc, x0, y0) = self.view;
        let Some(s) = self.screens.get(k) else { return };
        if sc <= 0.0 { return; }
        self.drag = Some((k, (wx - x0) / sc - s.1, (wy - y0) / sc - s.2));
    }
    /// dragging: it follows the pointer and snaps onto the nearest spot it can go once that's
    /// within 26 px of the preview (the outline shows where it lands)
    pub fn moved(&mut self, wx: f32, wy: f32) {
        let Some((k, dx, dy)) = self.drag else { return };
        let (sc, x0, y0) = self.view;
        if sc <= 0.0 { return; }
        let (rx, ry) = ((wx - x0) / sc - dx, (wy - y0) / sc - dy);
        let (sx, sy) = self.settle(k, rx, ry);
        let near = ((sx - rx) * sc).hypot((sy - ry) * sc) < 26.0;
        if let Some(s) = self.screens.get_mut(k) { (s.1, s.2) = if near { (sx, sy) } else { (rx, ry) }; self.dirty = true; }
        self.ghost = Some((sx, sy, near));
    }
    /// where screen `k` can go near (x, y): touching another along at least 200 px of edge,
    /// overlapping none; the closest such spot, lined up (top, bottom or middle; left, right or
    /// middle) when one is within about 8 % of the screen (as Display.qml's settle)
    fn settle(&self, k: usize, x: f32, y: f32) -> (f32, f32) {
        let Some(me) = self.screens.get(k) else { return (x, y) };
        let (w, h) = (me.3, me.4);
        let others: Vec<&(String, f32, f32, f32, f32)> = self.screens.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, o)| o).collect();
        if others.is_empty() { return (x, y); }
        let share = 200.0f32;
        let mut cands: Vec<(f32, f32, bool)> = Vec::new();
        for o in &others {
            let (ox, oy, ow, oh) = (o.1, o.2, o.3, o.4);
            for cy in [oy, oy + oh - h, oy + (oh - h) / 2.0] { cands.push((ox - w, cy, true)); cands.push((ox + ow, cy, true)); }
            let (lo, hi) = (oy - h + share, oy + oh - share);
            let fy = y.clamp(lo.min(hi), hi.max(lo));
            cands.push((ox - w, fy, false)); cands.push((ox + ow, fy, false));
            for cx in [ox, ox + ow - w, ox + (ow - w) / 2.0] { cands.push((cx, oy - h, true)); cands.push((cx, oy + oh, true)); }
            let (lo, hi) = (ox - w + share, ox + ow - share);
            let fx = x.clamp(lo.min(hi), hi.max(lo));
            cands.push((fx, oy - h, false)); cands.push((fx, oy + oh, false));
        }
        let overlaps = |cx: f32, cy: f32| others.iter().any(|o| cx < o.1 + o.3 - 0.5 && cx + w > o.1 + 0.5 && cy < o.2 + o.4 - 0.5 && cy + h > o.2 + 0.5);
        let ok: Vec<(f32, f32, bool)> = cands.into_iter().filter(|c| !overlaps(c.0, c.1)).collect();
        let Some(mut best) = ok.iter().copied().min_by(|a, b| ((a.0 - x).powi(2) + (a.1 - y).powi(2)).total_cmp(&((b.0 - x).powi(2) + (b.1 - y).powi(2)))) else { return (x, y) };
        if !best.2 {
            let reach = 60.0f32.max(0.08 * w.max(h));
            if let Some(sn) = ok.iter().copied().filter(|c| c.2 && (c.0 - best.0).hypot(c.1 - best.1) < reach).min_by(|a, b| (a.0 - best.0).hypot(a.1 - best.1).total_cmp(&(b.0 - best.0).hypot(b.1 - best.1))) { best = sn; }
        }
        (best.0.round(), best.1.round())
    }
    /// let go: it settles where the outline was; then the top-left one is at 0, 0
    pub fn drop_it(&mut self) {
        let Some((k, _, _)) = self.drag.take() else { return };
        self.ghost = None;
        let (x, y) = { let me = &self.screens[k]; self.settle(k, me.1, me.2) };
        self.screens[k].1 = x;
        self.screens[k].2 = y;
        let (minx, miny) = self.screens.iter().fold((f32::MAX, f32::MAX), |a, s| (a.0.min(s.1), a.1.min(s.2)));
        for s in &mut self.screens { s.1 -= minx; s.2 -= miny; }
    }
}

/// the default apps (scripts/default_apps.py list): role → (the app now, the apps that can)
fn defapps() -> std::sync::MutexGuard<'static, std::collections::HashMap<String, (String, &'static [(Lit, &'static str)])>> {
    use std::sync::{Mutex, OnceLock};
    static M: OnceLock<Mutex<std::collections::HashMap<String, (String, &'static [(Lit, &'static str)])>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Default::default())).lock().unwrap_or_else(|e| e.into_inner())
}

/// how a Refresh of the default apps' lists goes: pressed when, the lists in when
#[derive(Clone, Copy, Default)]
struct DefRefresh { since: Option<std::time::Instant>, back: Option<std::time::Instant> }
static DEF_REFRESH: Mutex<DefRefresh> = Mutex::new(DefRefresh { since: None, back: None });
/// goes up when an app is picked: a list read before that is out of date
static DEF_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DEF_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// (seconds, at the animation speed: the names and icons go, the button turns at least this long)
const DEF_OUT: f32 = 0.24;
const DEF_TURN: f32 = 0.75;

/// the lists of apps read by a thread, the page drawn again once they're in. They were read each
/// time anything on the page changed or opened, with everything standing still for a quarter of a
/// second (nine programs asked in turn)
pub fn defapps_load() {
    use std::sync::atomic::Ordering::SeqCst;
    if DEF_BUSY.swap(true, SeqCst) { return; }
    std::thread::spawn(|| {
        let mut again = true;
        while std::mem::take(&mut again) {
            let made = DEF_GEN.load(SeqCst);
            let got = defapps_read();
            // (pressed Refresh: not in before the old ones are out of sight)
            let since = DEF_REFRESH.lock().unwrap_or_else(|e| e.into_inner()).since;
            if let Some(left) = since.and_then(|t| std::time::Duration::from_secs_f32(DEF_OUT.max(DEF_TURN) * crate::draw::ms(1000.0)).checked_sub(t.elapsed())) { std::thread::sleep(left); }
            if DEF_GEN.load(SeqCst) != made { again = true; continue; }
            if let Some(got) = got { let mut m = defapps(); for (k, v) in got { m.insert(k, v); } }
            let mut r = DEF_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
            if r.since.is_some() && r.back.is_none() { r.back = Some(std::time::Instant::now()); }
        }
        DEF_BUSY.store(false, SeqCst);
        crate::pages::redraw_listed();
    });
}
fn defapps_read() -> Option<Vec<(String, (String, &'static [(Lit, &'static str)]))>> {
    let dir = crate::makepal::shell_dir()?;
    let o = std::process::Command::new("python3").arg(dir.join("scripts/default_apps.py")).arg("list").stderr(std::process::Stdio::null()).output().ok()?;
    let v = serde_json::from_slice::<Value>(&o.stdout).ok()?;
    Some(v.as_array()?.iter().filter_map(|r| {
        let id = r["id"].as_str()?;
        let apps: Vec<(String, String)> = r["apps"].as_array().into_iter().flatten().filter_map(|a| Some((a["id"].as_str()?.to_string(), a["name"].as_str()?.to_string()))).collect();
        let apps = if apps.is_empty() { vec![(String::new(), "None installed".to_string())] } else { apps };
        Some((id.to_string(), (r["current"].as_str().unwrap_or("").to_string(), intern_opts(apps))))
    }).collect())
}

/// Refresh pressed: the lists read anew, for an app installed or removed since
pub fn defapps_refresh() {
    {
        let mut r = DEF_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
        // (pressed again while it turns: it's on it)
        if r.since.is_some() && r.back.is_none() { return; }
        *r = DefRefresh { since: Some(std::time::Instant::now()), back: None };
    }
    std::thread::spawn(|| {
        let apps = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/applications");
        if apps.is_dir() { let _ = std::process::Command::new("update-desktop-database").arg(&apps).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); }
        DEF_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        defapps_load();
    });
}
/// how far round Refresh's arrows are (degrees), and whether they still turn: once a second while
/// the lists are read, coming to rest at a whole turn
pub fn defapps_turn() -> (f32, bool) {
    let r = *DEF_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(since) = r.since.filter(|_| crate::draw::animations_on()) else { return (0.0, false) };
    let k = crate::draw::ms(1000.0).max(0.01);
    let at = |t: std::time::Instant| t.elapsed().as_secs_f32() / k;
    let Some(back) = r.back else { return (at(since) * 400.0 % 360.0, true) };
    let was = back.saturating_duration_since(since).as_secs_f32() / k * 400.0;
    let t = at(back) / 0.6;
    if t >= 1.0 { return (0.0, false); }
    let to = ((was + 120.0) / 360.0).ceil() * 360.0;
    (was + (to - was) * (1.0 - (1.0 - t).powi(3)), true)
}
/// a row that goes and comes back with Refresh: the lists', and the terminal's, which is written
fn defapp_row(key: &str) -> bool { key.starts_with("defapp:") || key == "search.terminal" }
/// how much the `n`th row's icon and app are there: they go when Refresh is pressed, and come back
/// one after the other with the new lists; whether they're on their way
fn defapps_shown(n: usize) -> (f32, bool) {
    let r = *DEF_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(since) = r.since.filter(|_| crate::draw::animations_on()) else { return (1.0, false) };
    let k = crate::draw::ms(1000.0).max(0.01);
    let at = |t: std::time::Instant| t.elapsed().as_secs_f32() / k;
    if let Some(back) = r.back {
        let t = (at(back) - n as f32 * 0.045) / 0.36;
        return (if t >= 1.0 { 1.0 } else { crate::draw::curve(crate::draw::SPRINGY, t.max(0.0)) }, t < 1.0);
    }
    (1.0 - ((at(since) - n as f32 * 0.012) / (DEF_OUT - 0.1)).clamp(0.0, 1.0), true)
}

/// a default app picked: shown at once, written by a thread (scripts/default_apps.py set)
pub fn defapp_write(key: &str, val: &Value) -> bool {
    let (Some(role), Some(app)) = (key.strip_prefix("defapp:"), val.as_str()) else { return false };
    if app.is_empty() { return false; }
    let Some(dir) = crate::makepal::shell_dir() else { return false };
    if let Some(e) = defapps().get_mut(role) { e.0 = app.to_string(); }
    DEF_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (role, app) = (role.to_string(), app.to_string());
    std::thread::spawn(move || {
        // (one after the other: each reads the file and writes it back)
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::process::Command::new("python3").arg(dir.join("scripts/default_apps.py")).args(["set", &role, &app]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        DEF_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        defapps_load();
    });
    true
}

/// a row's options (a Choice's own, a DynChoice's read)
/// a multi-pick's choices: (id, name)
pub fn multi_opts(src: &str) -> Vec<(String, String)> {
    match src {
        "stats" => [("cpu", "CPU"), ("mem", "Memory"), ("temp", "CPU °"), ("gpu", "GPU"), ("vram", "VRAM"), ("gtemp", "GPU °")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        "captools" => [("copy", "Copy  (Ctrl+C)"), ("edit", "Edit  (E)"), ("pin", "Pin on screen  (P)"), ("text", "Read text  (T)"), ("translate", "Translate  (L)"), ("qr", "QR code  (Q)")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        m if m.starts_with("minimods") => ["workspaces", "clock", "weather", "media", "visualizer", "stats", "gaming", "tray", "notifications", "network", "sound", "power", "title", "keyboard", "battery", "search", "nightlight", "awake", "shuffle", "bongocat"]
            .iter().map(|x| (x.to_string(), if *x == "bongocat" { "Bongo cat".to_string() } else { let mut c = x.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() })).collect(),
        "dockapps" => crate::badges::to_pick(),
        "noteapps" => crate::notify::apps().into_iter().map(|a| (a.clone(), a)).collect(),
        "padnums" => crate::gamehud::NUMBERS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        "scripts" => crate::reader::SCRIPTS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        _ => Vec::new(),
    }
}

/// the ones picked (bar.stats: a list; capture.tools: and capture.scripts: each on unless false)
pub fn multi_on(v: &Value, key: &str) -> Vec<String> {
    if let Some(i) = key.strip_prefix("mini:").and_then(|r| r.strip_suffix(":modules")).and_then(|n| n.parse::<usize>().ok()) {
        return v["bar"]["minis"][i]["modules"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default();
    }
    let x = get(v, key);
    match key {
        "capture.tools" => multi_opts("captools").into_iter().filter(|(id, _)| x[id.as_str()].as_bool() != Some(false)).map(|(id, _)| id).collect(),
        "capture.scripts" => crate::reader::scripts_on(v),
        "gaming.pad.numbers" => crate::gamehud::Pad::of(v).numbers,
        // (the bar's stats have two on when none were picked; any other list starts empty)
        _ => x.as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_else(|| if key == "bar.stats" { vec!["cpu".into(), "temp".into()] } else { Vec::new() }),
    }
}

/// one switched: the setting as it's kept
pub fn multi_toggle(v: &Value, key: &str, id: &str) -> Value {
    let mut on = multi_on(v, key);
    if let Some(i) = on.iter().position(|x| x == id) { on.remove(i); } else { on.push(id.to_string()); }
    match key {
        "capture.tools" => { let mut m = serde_json::Map::new(); for (t, _) in multi_opts("captools") { m.insert(t.clone(), on.contains(&t).into()); } Value::Object(m) }
        "capture.scripts" => Value::Object(multi_opts("scripts").into_iter().map(|(s, _)| (s.clone(), on.contains(&s).into())).collect()),
        k if k.starts_with("mini:") => Value::Array(on.into_iter().map(Value::String).collect()),
        _ => Value::Array(on.into_iter().map(Value::String).collect()),
    }
}

pub fn opts_of(c: &Ctl) -> Option<&'static [(Lit, &'static str)]> {
    match c { Ctl::Choice(o) => Some(o), Ctl::DynChoice(src) | Ctl::Gallery(src) => Some(dyn_opts(src)), _ => None }
}

/// a page's file name ("Dock") as Settings names the place: "Dock › Look"
pub fn place_of(page: &str) -> Option<String> {
    cats_now().iter().find_map(|c| c.tabs.iter().find(|t| t.2 == page).map(|t| if c.title == t.1 { crate::i18n::tr(t.1).to_string() } else { format!("{} › {}", crate::i18n::tr(c.title), crate::i18n::tr(t.1)) }))
}
/// … and its tab
pub fn tab_for(page: &str) -> Option<&'static str> { cats_now().iter().find_map(|c| c.tabs.iter().find(|t| t.2 == page).map(|t| t.0)) }

/// a setting from the file: its place ("idle.lockAfter")
pub fn get<'a>(v: &'a Value, key: &str) -> &'a Value { key.split('.').fold(v, |at, k| &at[k]) }

pub fn matches(v: &Value, l: &Lit) -> bool {
    match l { Lit::B(b) => v.as_bool() == Some(*b), Lit::N(n) => v.as_f64().is_some_and(|x| (x - n).abs() < 1e-9), Lit::S(s) => v.as_str() == Some(*s), Lit::Null => v.is_null() }
}

/// a row's value: the settings file's (or niri's config's), or its default
pub fn value(v: &Value, niri: &serde_json::Map<String, Value>, r: &Row) -> Value {
    // (Monitors: a screen's refresh rate and resolution, as niri runs it now)
    if let Some(n) = r.key.strip_prefix("niri:output \"").and_then(|b| b.strip_suffix("\"|mode")) { return Value::String(defapps().get(&format!("rates:{n}")).map_or(String::new(), |x| x.0.clone())); }
    let has = |k: &str| niri.get(k).is_some_and(|x| !x.is_null());
    let raw = |k: &str| niri.get(k).and_then(|x| x.as_str()).map(|x| x.trim_matches('"').to_string());
    if let Some(spec) = r.key.strip_prefix("niri:") {
        return match raw(spec) { Some(t) => t.parse::<f64>().map(num).unwrap_or(Value::String(t)), None => r.def.json() };
    }
    if let Some(spec) = r.key.strip_prefix("niri-flag:") { return has(spec).into(); }
    if let Some(b) = r.key.strip_prefix("niri-onoff:") { return (has(&format!("{b}|on")) || (!has(&format!("{b}|off")) && has(&format!("{b}|width")))).into(); }
    if let Some(b) = r.key.strip_prefix("niri-on:") { return has(&format!("{b}|on")).into(); }
    if let Some(b) = r.key.strip_prefix("niri-off:") { return (!has(&format!("{b}|off"))).into(); }
    if let Some(b) = r.key.strip_prefix("niri-flat:") { return (raw(&format!("{b}|accel-profile")).as_deref() == Some("flat")).into(); }
    match r.key {
        // (on only when panels are see-through: it was on by default with the panels at full
        // opacity, so it showed on with nothing see-through, and switching it off changed nothing)
        "theme.transparency" => return (get(v, "theme.transparency").as_bool() != Some(false) && get(v, "theme.panelOpacity").as_f64().unwrap_or(1.0) < 0.995).into(),
        // (a tint: any colour is on)
        // (off for everything (theme.still), or for the shell alone, as older settings had it)
        "theme.animations" => return (get(v, "theme.animations").as_bool() != Some(false) && !crate::settings::is_still(v)).into(),
        "dock.iconTint" => return get(v, "dock.iconTint").as_str().is_some_and(|x| !x.is_empty()).into(),
        "dock.badgeColour" => return get(v, "dock.badgeColour").as_str().is_some_and(|x| !x.is_empty()).into(),
        "dock.colour" => return get(v, "dock.colour").as_str().is_some_and(|x| !x.is_empty()).into(),
        "dock.outlineColour" => return get(v, "dock.outlineColour").as_str().is_some_and(|x| !x.is_empty()).into(),
        "dock.radius" => return get(v, "dock.radius").as_f64().is_some_and(|x| x >= 0.0).into(),
        "bar.radius" => return get(v, "bar.radius").as_f64().is_some_and(|x| x >= 0.0).into(),
        // (mango has no screenshot folder of its own: Monolith keeps it)
        "niri-shotdir" if crate::mango::here() || crate::drift::here() || crate::sway::here() || crate::umbriel::here() => return Value::String(get(v, "capture.folder").as_str().unwrap_or("").to_string()),
        "niri-shotdir" => {
            let p = raw("-|screenshot-path").unwrap_or_default();
            let home = std::env::var("HOME").unwrap_or_default();
            return Value::String(std::path::Path::new(&p).parent().map(|d| d.to_string_lossy().replacen(&home, "~", 1)).unwrap_or_default());
        }
        _ => {}
    }
    if let Some(spec) = r.key.strip_prefix("niri-str:") { return Value::String(raw(spec).unwrap_or_default()); }
    if let Some(name) = r.key.strip_prefix("hide:bar|") { return (!get(v, "bar.hiddenScreens").as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(name)))).into(); }
    if let Some(name) = r.key.strip_prefix("hide:dock|") { return (!get(v, "dock.hiddenScreens").as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(name)))).into(); }
    if r.key == "profile:apply" { return get(v, "profile.current").clone(); }
    if matches!(r.key, "bind-mono" | "bind-win") { return Value::String(crate::keyspage::menu_value(r.key)); }
    if matches!(r.key, "bind-add" | "pad-add" | "pad-key" | "bind-cmd") || r.key.starts_with("bind@") { return Value::String(String::new()); }
    if r.key == "lock:perScreen" { return get(v, "lock.perScreen").as_bool().unwrap_or(false).into(); }
    if let Some(rest) = r.key.strip_prefix("border:") {
        let (side, what) = rest.split_once(':').unwrap_or(("active", "mode"));
        let b = border_side(niri, side);
        return match what { "mode" => Value::String(if b.1.is_empty() { "solid" } else { "fade" }.into()), "a" => Value::String(b.0), "b" => Value::String(b.1), _ => num(b.2) };
    }
    if let Some(x) = crate::pages::anim_value(r.key, niri) { return x; }
    if r.key == "moves:set" || (r.key == "anim:preset" && crate::umbriel::bedrock()) { return Value::String(crate::winmove::set_now(v).into()); }
    if r.key == "anim:preset" {
        // (the set that matches niri's config now; "" when they were changed one by one)
        // (numbers as numbers: 1.00 is 1.0, so a slider moved back leaves the set named (#300))
        let norm = |t: &str| t.split_whitespace().map(|w| {
            let (head, n) = match w.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.') { Some(i) if w[i..].parse::<f64>().is_ok() => (&w[..i], w[i..].parse::<f64>().ok()), _ => (w, None) };
            match n { Some(x) => format!("{head}{x}"), None => w.to_string() }
        }).collect::<Vec<_>>().join(" ");
        let kinds: &[&str] = if crate::mango::here() { crate::pages::MANGO_ANIMS } else if crate::umbriel::bedrock() { BEDROCK_ANIMS } else { ANIM_KINDS };
        let found = ANIM_PRESETS.iter().find(|(_, vals)| kinds.iter().all(|k| {
            let have = niri.get(&format!("animations|{k}")).and_then(|x| x.as_str()).map(norm);
            match vals.iter().find(|(n, _)| n == k) { Some((_, want)) => have.as_deref() == Some(norm(want).as_str()), None => have.is_none() }
        })).map(|(n, _)| *n).unwrap_or("");
        return Value::String(found.into());
    }
    if r.key == "desk:nobar" {
        return Value::String(match get(v, "desktop.noBar").as_array() { Some(a) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "), None => "firefox, librewolf, zen, brave-browser, chromium, google-chrome, vivaldi-stable, org.gnome.*, *discord*, *vesktop*, code, codium, *vscodium*, obsidian".into() });
    }
    // (the bar and the dock on a screen: on unless it's in their list of hidden ones)
    if let Some(n) = r.key.strip_prefix("scrbar:") { return Value::Bool(!get(v, "bar.hiddenScreens").as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(n)))); }
    if let Some(n) = r.key.strip_prefix("scrdock:") { return Value::Bool(!get(v, "dock.hiddenScreens").as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(n)))); }
    if let Some(e) = r.key.strip_prefix("sndev:") {
        // (the switches before there was one for every event: a kind covered a few)
        let ev = &v["sounds"]["events"];
        return Value::Bool(ev[e].as_bool().unwrap_or_else(|| crate::sounds::legacy(e).is_none_or(|k| ev[k].as_bool() != Some(false))));
    }
    if r.key == "wscount:*" {
        let conf: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        return num(conf["tag_num"].as_str().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0));
    }
    if let Some(k) = r.key.strip_prefix("rocklay:") {
        let (on, l) = rock_layouts();
        return match k { "on" => Value::Bool(on), "all" => Value::String(rock_mode()), n => Value::String(l.get(n).cloned().unwrap_or_default()) };
    }
    if let Some(n) = r.key.strip_prefix("wscount:") { return num(workspaces().lock().unwrap_or_else(|e| e.into_inner()).1[n].as_f64().unwrap_or(0.0)); }
    if let Some(i) = r.key.strip_prefix("pltime:") {
        return Value::String(crate::clockfmt::kept(v["wallpaper"]["playlist"]["times"][i.parse::<usize>().unwrap_or(0)]["at"].as_str().unwrap_or("")));
    }
    if a_time(r.key) { return Value::String(crate::clockfmt::kept(get(v, r.key).as_str().or(r.def.json().as_str()).unwrap_or(""))); }
    if let Some(rest) = r.key.strip_prefix("idleact:") {
        let (i, what) = rest.split_once(':').unwrap_or(("0", ""));
        let a = &v["idle"]["actions"][i.parse::<usize>().unwrap_or(0)];
        return if what == "after" { num(a["after"].as_f64().unwrap_or(600.0)) } else { Value::String(a[what].as_str().unwrap_or("").into()) };
    }
    if let Some(rest) = r.key.strip_prefix("mini:") {
        let (i, what) = rest.split_once(':').unwrap_or(("0", ""));
        let m = &v["bar"]["minis"][i.parse::<usize>().unwrap_or(0)];
        if what == "scale" { return num(m["scale"].as_f64().filter(|k| *k > 0.0).map_or(1.0, |k| k.clamp(0.6, 1.6))); }
        // (not set: how far it is by itself)
        if what == "offSide" || what == "offEdge" {
            let own = crate::MINI_AT.lock().ok().and_then(|a| a.get(i.parse::<usize>().ok()?).copied()).unwrap_or((8, 8));
            return num(m[what].as_f64().unwrap_or(if what == "offSide" { own.0 } else { own.1 } as f64).clamp(0.0, 400.0));
        }
        if what == "clear" { return Value::Bool(m["clear"].as_bool() != Some(false)); }
        if what == "place" { return Value::String(m["place"].as_str().unwrap_or("top-right").to_string()); }
        return m[what].clone().as_str().map(|x| Value::String(x.into())).unwrap_or_else(|| Value::String(if what == "show" { "bar".into() } else { String::new() }));
    }
    if r.key == "quick:edges" {
        let mut have: Vec<String> = get(v, "quick.edges").as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| vec![get(v, "quick.edge").as_str().unwrap_or("right").to_string()]);
        have.sort();
        let name = match have.join(",").as_str() { "bottom,left,right,top" => "all", "left" => "left", "right" => "right", "top" => "top", "bottom" => "bottom", "left,right" => "sides", "bottom,top" => "topbottom", _ => "all" };
        return Value::String(name.into());
    }
    if let Some(n) = r.key.strip_prefix("underscan:") { return num(underscan().lock().unwrap_or_else(|e| e.into_inner())["outputs"][n]["pct"].as_f64().unwrap_or(0.0)); }
    if r.key.starts_with("startup:") { return true.into(); }
    if r.key == "startup-add" { return Value::String(String::new()); }
    if r.key == "icons:theme" { return defapps().get("icons").map_or(Value::String(String::new()), |x| Value::String(x.0.clone())); }
    // (a box to look a city up in: what was found is listed under it)
    if r.key == "weather:city" { return Value::String(String::new()); }
    if r.key == "display:pick" { return Value::String(defapps().get("displays").map_or(String::new(), |x| x.0.clone())); }
    if let Some(n) = r.key.strip_prefix("dispsize:").and_then(|b| b.strip_prefix("output \"")).and_then(|b| b.strip_suffix('"')) { return Value::String(defapps().get(&format!("sizes:{n}")).map_or(String::new(), |x| x.0.clone())); }
    if let Some(n) = r.key.strip_prefix("disprot:").and_then(|b| b.strip_prefix("output \"")).and_then(|b| b.strip_suffix('"')) { return Value::String(defapps().get(&format!("rot:{n}")).map_or(String::new(), |x| x.0.clone())); }
    if let Some(n) = r.key.strip_prefix("swayhdr:") { return (defapps().get(&format!("hdr:{n}")).is_some_and(|x| x.0 == "1")).into(); }
    if r.key == "login:nopass" { return Value::Bool(login_nopass()); }
    if r.key == "boot:on" { return Value::Bool(crate::bootpage::plymouth() == Some(true)); }
    if let Some(n) = r.key.strip_prefix("mainscreen:") { return Value::Bool(main_screen().as_deref() == Some(n)); }
    if r.key == "bedrock:x11real" { return Value::Bool(crate::winlook::bedrock_x11_real()); }
    if let Some(n) = r.key.strip_prefix("hyprhdr:") { return (defapps().get(&format!("hdr:{n}")).is_some_and(|x| x.0 == "1")).into(); }
    if let Some(n) = r.key.strip_prefix("bright:") { return num(defapps().get(&format!("bright:{n}")).and_then(|x| x.0.parse::<f64>().ok()).unwrap_or(50.0)); }
    if let Some(n) = r.key.strip_prefix("hyprsdr:") { return num(defapps().get(&format!("sdr:{n}")).and_then(|x| x.0.parse::<f64>().ok()).unwrap_or(1.0)); }
    if let Some(n) = r.key.strip_prefix("hyprmirror:") { return Value::String(defapps().get(&format!("mirror:{n}")).map_or(String::new(), |x| x.0.clone())); }
    if let Some(n) = r.key.strip_prefix("bedrockhdr:") { return (defapps().get(&format!("hdr:{n}")).is_some_and(|x| x.0 == "1")).into(); }
    if let Some(n) = r.key.strip_prefix("bedrocksdr:") { return num(defapps().get(&format!("sdr:{n}")).and_then(|x| x.0.parse::<f64>().ok()).unwrap_or(203.0)); }
    if let Some(n) = r.key.strip_prefix("bedrockvrr:") { return Value::String(defapps().get(&format!("vrr:{n}")).map_or("off".to_string(), |x| x.0.clone())); }
    // (the keyboard languages in use, by code: shown as their names; the dropdown shows the first)
    if r.key == "dock:radiuspx" { return num(get(v, "dock.radius").as_f64().unwrap_or(24.0).max(0.0)); }
    if r.key == "bar:radiuspx" { return num(get(v, "bar.radius").as_f64().unwrap_or(14.0).max(0.0)); }
    if r.key == "kb:switch" { return Value::String(kb_switch_of(&kb_options(niri))); }
    if r.key == "kb:main" { let raw = niri.get("input/keyboard/xkb|layout").and_then(|x| x.as_str()).map(|t| t.trim_matches('"').to_string()).unwrap_or_default(); return Value::String(raw.split(',').next().unwrap_or("").trim().to_string()); }
    if r.key == "kb:layouts" { let raw = niri.get("input/keyboard/xkb|layout").and_then(|x| x.as_str()).map(|t| t.trim_matches('"').to_string()).unwrap_or_default(); return Value::String(raw); }
    if r.key == "menus:barplace" { return Value::String(defapps().get("menus:bar").map_or(String::new(), |x| x.0.clone())); }
    if let Some(id) = r.key.strip_prefix("menuown:") { return Value::String(defapps().get(&format!("menus:ob:{id}")).map_or(String::new(), |x| x.0.clone())); }
    if let Some(id) = r.key.strip_prefix("menufloat:") { return Value::String(defapps().get(&format!("menus:of:{id}")).map_or(String::new(), |x| x.0.clone())); }
    if r.key == "keys:find" { return Value::String(crate::keyspage::FIND.lock().map(|f| f.clone()).unwrap_or_default()); }
    if r.key == "apps:find" { return Value::String(crate::pages::APPS_FIND.lock().map(|f| f.clone()).unwrap_or_default()); }
    if let Some(n) = r.key.strip_prefix("light:") { return Value::Bool(!v["lights"]["skip"].as_array().into_iter().flatten().any(|x| x == n)); }
    if r.key == "apprule:find" { return Value::String(crate::apprules::FIND.lock().map(|f| f.clone()).unwrap_or_default()); }
    if r.key.starts_with("ownapp.") { return crate::ownapps::value(r.key).unwrap_or(Value::Null); }
    if r.key.starts_with("apprule.") { if let Some(x) = crate::apprules::value(v, r.key) { return x; } }
    if r.key == "winapp:find" { return Value::String(crate::winalpha::FIND.lock().map(|f| f.clone()).unwrap_or_default()); }
    if let Some(id) = r.key.strip_prefix("winop:") { return num(v["windows"]["appOpacity"][id].as_f64().unwrap_or(1.0)); }
    if r.key.starts_with("appicon:") { return crate::appicons::value(r.key).unwrap_or(Value::Null); }
    if r.key == "startup:find" { return Value::String(crate::pages::STARTUP_FIND.lock().map(|f| f.clone()).unwrap_or_default()); }
    if let Some(k) = r.key.strip_prefix("ovr:") { return Value::String(crate::pages::edit_theme(v).and_then(|t| t.2.get(k).and_then(|x| x.as_str()).map(String::from)).unwrap_or_default()); }
    if let Some(k) = r.key.strip_prefix("colour:") { return Value::String(get(v, k).as_str().unwrap_or("").to_string()); }
    // (How menus open: with a style that has its own way, that or Dynamic)
    if r.key == "menu:anim" { let a = get(v, "theme.menuAnim"); let a = a.as_str().unwrap_or("zoom"); return Value::String(if opts_of(&r.ctl).is_some_and(|o| o.len() == 2) { if a == "dynamic" { "dynamic" } else { "style" } } else { a }.to_string()); }
    if r.key == "look:themefilter" { return Value::String(crate::pages::THEME_FILTER.lock().map(|f| f.clone()).unwrap_or_default()); }
    if r.key == "wpctl:source" {
        if crate::audio::backend() != crate::audio::Backend::Wp { return crate::audio::get(true).map_or(num(1.0), |(x, _)| num(((x as f64) * 100.0).round() / 100.0)); }
        let o = std::process::Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        return o.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok()).map_or(num(1.0), |x| num((x * 100.0).round() / 100.0));
    }
    if r.key == "profile:save" { return Value::String(String::new()); }
    if let Some(role) = r.key.strip_prefix("defapp:") { return defapps().get(role).map_or(Value::String(String::new()), |x| Value::String(x.0.clone())); }
    if r.key == "niri-speed:animations" { return raw("animations|slowdown").and_then(|t| t.parse::<f64>().ok()).filter(|x| *x > 0.0).map_or(num(1.0), |x| num((100.0 / x).round() / 100.0)); }
    let x = get(v, r.key); if x.is_null() { r.def.json() } else { x.clone() }
}

/// the keys that switch keyboard languages (xkb's grp: options)
pub const KB_SWITCH: &[(Lit, &str)] = &[(Lit::S("grp:alt_shift_toggle"), "Alt + Shift"), (Lit::S("grp:win_space_toggle"), "Super + Space"), (Lit::S("grp:ctrl_shift_toggle"), "Ctrl + Shift"),
    (Lit::S("grp:alt_space_toggle"), "Alt + Space"), (Lit::S("grp:ctrl_space_toggle"), "Ctrl + Space"), (Lit::S("grp:caps_toggle"), "Caps Lock"), (Lit::S("grp:shift_caps_toggle"), "Shift + Caps Lock"),
    (Lit::S("grp:alt_caps_toggle"), "Alt + Caps Lock"), (Lit::S("grp:rctrl_toggle"), "Right Ctrl"), (Lit::S("grp:ralt_toggle"), "Right Alt"), (Lit::S("grp:menu_toggle"), "Menu key"), (Lit::S("none"), "No keys")];
/// the keys that can switch languages, as words ("alt shift caps lock …"): typed in Find a shortcut,
/// they find the language row
pub fn kb_switch_words() -> String { KB_SWITCH.iter().map(|(_, l)| l.to_lowercase().replace('+', " ")).collect::<Vec<_>>().join(" ") }
/// the keyboard's xkb options as the compositor has them (comma separated)
pub fn kb_options(niri: &serde_json::Map<String, Value>) -> String { niri.get("input/keyboard/xkb|options").and_then(|x| x.as_str()).map(|t| t.trim_matches('"').to_string()).unwrap_or_default() }
/// the keys picked to switch languages (a grp: option), "none" without
pub fn kb_switch_of(opts: &str) -> String { opts.split(',').map(|x| x.trim()).find(|x| x.starts_with("grp:")).map_or("none".to_string(), String::from) }

/// the niri config's values a page's rows need ("layout|gaps", "layout/border|on"…)
pub(crate) fn niri_specs(rows: &[&Row]) -> Vec<String> {
    let mut out = Vec::new();
    for r in rows {
        let k = r.key;
        if let Some(spec) = k.strip_prefix("niri:").or_else(|| k.strip_prefix("niri-flag:")) { out.push(spec.to_string()); }
        for (pre, ends) in [("niri-onoff:", &["on", "off", "width"][..]), ("niri-on:", &["on"][..]), ("niri-off:", &["off"][..]), ("niri-flat:", &["accel-profile"][..])] {
            if let Some(b) = k.strip_prefix(pre) { for e in ends { out.push(format!("{b}|{e}")); } }
        }
        if k == "niri-speed:animations" { out.push("animations|slowdown".into()); }
        if k == "kb:layouts" || k == "kb:main" { out.push("input/keyboard/xkb|layout".into()); }
        if k == "kb:switch" { out.push("input/keyboard/xkb|options".into()); }
        if let Some(side) = k.strip_prefix("border:").and_then(|r| r.split(':').next()) { out.push(format!("layout/border|{side}-color")); out.push(format!("layout/border|{side}-gradient")); }
        if k == "anim:preset" { for a in ANIM_KINDS { out.push(format!("animations|{a}")); } out.push("animations|off".into()); }
        if k == "niri-shotdir" { out.push("-|screenshot-path".into()); }
        if let Some(spec) = k.strip_prefix("niri-str:") { out.push(spec.to_string()); }
        for sh in [r.show].iter().chain(match &r.show { Show::All(l) => l.iter().collect::<Vec<_>>(), _ => Vec::new() }.into_iter()) {
            if let Show::NiriHas(x) | Show::NiriLacks(x) = sh { out.push(x.to_string()); }
        }
    }
    out.sort(); out.dedup();
    out
}

/// Settings → Input rows Bedrock takes (input.toml beside its config.toml)
const BEDROCK_INPUT: &[&str] = &["niri:input/mouse|accel-speed", "niri-flat:input/mouse", "niri:input/touchpad|accel-speed",
    "niri-flag:input/mouse|natural-scroll", "niri-flag:input/touchpad|tap", "niri-flag:input/touchpad|natural-scroll", "niri-flag:input/touchpad|dwt"];
/// a switch of theirs: (the device, its name in input.toml, what it is when nothing says)
fn bedrock_flag(spec: &str) -> Option<(&'static str, &'static str, bool)> {
    Some(match spec {
        "input/mouse|natural-scroll" => ("mouse", "natural_scroll", false),
        "input/touchpad|tap" => ("touchpad", "tap", true),
        "input/touchpad|natural-scroll" => ("touchpad", "natural_scroll", false),
        "input/touchpad|dwt" => ("touchpad", "disable_while_typing", true),
        _ => return None,
    })
}

fn bedrock_input_file() -> std::path::PathBuf { main_screen_file().with_file_name("input.toml") }

/// input.toml read: {"mouse": {"accel_profile", "speed"}, "touchpad": {…}} (only the lines
/// Monolith writes: [mouse] / [touchpad], key = "text" or a number)
/// Bedrock's window animations (Settings → Animations), by niri's names: opening, closing and
/// gliding (moving and resizing as one). niri's others it hasn't. Its workspace switch is set
/// on Workspace switching's page (wsfx.rs), as niri's is
pub const BEDROCK_ANIMS: &[&str] = &["window-open", "window-close", "window-movement"];

fn bedrock_anim_file() -> std::path::PathBuf { main_screen_file().with_file_name("animations.toml") }

/// animations.toml read: whether they're off, and each one as niri writes it (its [niri] table,
/// Settings' own: the cards as they were set)
fn bedrock_anims_load() -> (bool, serde_json::Map<String, Value>) {
    let (mut off, mut m, mut sec) = (false, serde_json::Map::new(), String::new());
    for l in std::fs::read_to_string(bedrock_anim_file()).unwrap_or_default().lines() {
        let l = l.trim();
        if l.starts_with('#') || l.is_empty() { continue; }
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        let Some((k, x)) = l.split_once('=') else { continue };
        let (k, x) = (k.trim(), x.trim());
        if sec.is_empty() && k == "off" { off = x == "true"; }
        if sec == "niri" { if let Ok(Value::String(t)) = serde_json::from_str::<Value>(x) { m.insert(k.to_string(), Value::String(t)); } }
    }
    (off, m)
}

/// how long one of niri's animations takes, as Bedrock's time for it (ms; 0: off): a timed one its
/// duration-ms; a spring the time it takes to settle (Bedrock's are springs that don't overshoot)
pub fn bedrock_anim_ms(t: &str) -> Option<u64> {
    let t = t.trim().trim_start_matches('{').trim_end_matches('}');
    let words: Vec<&str> = t.split(|c: char| c == ';' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    if words.first() == Some(&"off") { return Some(0); }
    if let Some(i) = words.iter().position(|w| *w == "duration-ms") { return words.get(i + 1)?.parse::<f64>().ok().map(|n| n.round().max(0.0) as u64); }
    let stiff = words.iter().find_map(|w| w.strip_prefix("stiffness=")).and_then(|n| n.parse::<f64>().ok())?;
    Some((10000.0 / stiff.max(1.0).sqrt()).round() as u64)
}

/// how one of niri's animations moves, as Bedrock's words for it: "spring 0.6" (its damping
/// ratio), "ease-out-expo", "bezier x1 y1 x2 y2"; None for off (#297, #298: only the time went)
pub fn bedrock_anim_ease(t: &str) -> Option<String> {
    let t = t.trim().trim_start_matches('{').trim_end_matches('}');
    let words: Vec<&str> = t.split(|c: char| c == ';' || c.is_whitespace()).map(|w| w.trim_matches('"')).filter(|w| !w.is_empty()).collect();
    if words.first() == Some(&"off") { return None; }
    if let Some(i) = words.iter().position(|w| *w == "curve") {
        let name = *words.get(i + 1)?;
        if name == "cubic-bezier" {
            let n: Vec<f64> = words[i + 2..].iter().take(4).filter_map(|w| w.parse::<f64>().ok()).collect();
            return (n.len() == 4).then(|| format!("bezier {} {} {} {}", n[0], n[1], n[2], n[3]));
        }
        return Some(name.to_string());
    }
    if words.contains(&"duration-ms") { return Some("ease-out-cubic".into()); }
    let z = words.iter().find_map(|w| w.strip_prefix("damping-ratio=")).and_then(|n| n.parse::<f64>().ok()).unwrap_or(1.0);
    Some(format!("spring {}", (z.clamp(0.2, 1.0) * 100.0).round() / 100.0))
}

/// animations.toml written (Bedrock's times, and the cards as set), and Bedrock told
fn bedrock_anims_save(off: bool, m: &serde_json::Map<String, Value>) -> bool {
    let mut out = String::from("# Settings → Animations (Monolith): Bedrock's window animations, in ms (0: that one off).\n# Over config.toml's [look] animation_ms. [niri] is how Settings shows them.\n");
    out.push_str(&format!("off = {off}\n"));
    for (kind, key) in [("window-open", "open"), ("window-close", "close"), ("window-movement", "move"), ("workspace-switch", "workspace")] {
        let Some(t) = m.get(kind).and_then(|x| x.as_str()) else { continue };
        if let Some(ms) = bedrock_anim_ms(t) { out.push_str(&format!("{key}_ms = {ms}\n")); }
        if let Some(e) = bedrock_anim_ease(t) { out.push_str(&format!("{key}_ease = \"{e}\"\n")); }
    }
    // (Fade: a crossfade where the windows are, Bedrock's own (the shell draws none over it there))
    if m.get("workspace-switch").and_then(|x| x.as_str()).is_some_and(|t| t.split(|c: char| c == ';' || c.is_whitespace() || c == '{' || c == '}').any(|w| w == "fade")) {
        out.push_str("workspace_fade = true\n");
    }
    out.push_str(&crate::winmove::bedrock_lines(&crate::settings::current()));
    if !m.is_empty() {
        out.push_str("\n[niri]\n");
        for (k, x) in m { if let Some(t) = x.as_str() { out.push_str(&format!("{k} = {}\n", serde_json::to_string(t).unwrap_or_default())); } }
    }
    let f = bedrock_anim_file();
    // (there but not readable: what was read is nothing, and writing it would throw away every
    // other animation, the workspace effect and the off switch: left alone (#301))
    let was = std::fs::read_to_string(&f);
    if (f.exists() || f.is_symlink()) && was.is_err() { return false; }
    // (nothing set and nothing there, or the same as it is)
    if was.as_deref().ok() == Some(out.as_str()) { return true; }
    if crate::secure::swap_in(&f, &out).is_err() { return false; }
    crate::umbriel::act("reload-config", serde_json::json!({}));
    true
}

/// Settings → Animations → Windows & panels changed: the file made again with its lines
pub fn bedrock_moves_save() -> bool { let (off, m) = bedrock_anims_load(); bedrock_anims_save(off, &m) }

/// the window cards as they were set on the old page, taken out of animations.toml (winmove::start)
pub fn bedrock_cards_take() -> Vec<(String, String)> {
    let (off, mut m) = bedrock_anims_load();
    let out: Vec<(String, String)> = BEDROCK_ANIMS.iter().filter_map(|k| Some((k.to_string(), m.remove(*k)?.as_str()?.to_string()))).collect();
    if !out.is_empty() { bedrock_anims_save(off, &m); }
    out
}

/// one of Bedrock's animations set as niri writes it (None: Bedrock's own again)
pub fn bedrock_anim(kind: &str, text: Option<&str>) -> bool {
    if !BEDROCK_ANIMS.contains(&kind) && kind != "workspace-switch" { return false; }
    let (off, mut m) = bedrock_anims_load();
    // (the same as it is: not written again, nor Bedrock told (the shell says it at every start))
    // (a file from before the feel went with the times: written again once, with it)
    let has_feel = std::fs::read_to_string(bedrock_anim_file()).is_ok_and(|t| t.contains("_ease"));
    if m.get(kind).and_then(|x| x.as_str()) == text && (has_feel || text.is_none()) { return true; }
    match text { Some(t) => { m.insert(kind.to_string(), Value::String(t.to_string())); } None => { m.remove(kind); } }
    bedrock_anims_save(off, &m)
}

/// a row Bedrock takes (Settings shows it there)
fn bedrock_has(key: &str) -> bool {
    if let Some(rest) = key.strip_prefix("anim:") { return rest == "preset" || rest.split(':').next().is_some_and(|k| BEDROCK_ANIMS.contains(&k)); }
    if key == "niri-off:animations" { return true; }
    // (its borders are one colour a side)
    if matches!(key, "border:active:mode" | "border:inactive:mode" | "border:active:angle" | "border:inactive:angle") { return false; }
    !is_niri_key(key) || BEDROCK_INPUT.contains(&key) || crate::winlook::BEDROCK_ROWS.contains(&key) || key.split_once(':').is_some_and(|x| x.1.starts_with("output \"") && !x.1.ends_with("|workspaces"))
}

fn bedrock_input_load() -> Value {
    let mut v = serde_json::json!({ "mouse": {}, "touchpad": {}, "keyboard": {} });
    let mut sec = String::new();
    for l in std::fs::read_to_string(bedrock_input_file()).unwrap_or_default().lines() {
        let l = l.trim();
        if l.starts_with('#') || l.is_empty() { continue; }
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        let Some((k, x)) = l.split_once('=') else { continue };
        if sec != "mouse" && sec != "touchpad" && sec != "keyboard" { continue; }
        let (k, x) = (k.trim(), x.trim());
        let val = if let Some(t) = x.strip_prefix('"').and_then(|t| t.strip_suffix('"')) { Value::from(t) } else if let Ok(n) = x.parse::<f64>() { Value::from(n) } else if let Ok(b) = x.parse::<bool>() { Value::from(b) } else { continue };
        // ("sensitivity" is Bedrock's other name for speed: shown as speed, and speed wins when
        // both are written. The slider stood in the middle for it, #1008)
        if k == "sensitivity" { if v[sec.as_str()].get("speed").is_none() { v[sec.as_str()]["speed"] = val; } continue; }
        v[sec.as_str()][k] = val;
    }
    v
}

/// a pointer's settings as Bedrock puts them on: config.toml's [input.mouse] / [input.touchpad],
/// input.toml's over them. Only input.toml's were shown, so a speed or profile set in config.toml
/// alone showed as none at all (#302)
fn bedrock_pointer(inp: &Value, dev: &str) -> Value {
    let mut out = serde_json::Map::new();
    let mut sec = String::new();
    for l in std::fs::read_to_string(main_screen_file().with_file_name("config.toml")).unwrap_or_default().lines() {
        let l = l.split(" #").next().unwrap_or("").trim();
        if l.starts_with('#') { continue; }
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        if sec != format!("input.{dev}") { continue; }
        let Some((k, x)) = l.split_once('=') else { continue };
        let x = x.trim();
        let val = if let Some(t) = x.strip_prefix('"').and_then(|t| t.strip_suffix('"')) { Value::from(t) } else if let Ok(n) = x.parse::<f64>() { Value::from(n) } else if let Ok(b) = x.parse::<bool>() { Value::from(b) } else { continue };
        if k.trim() == "sensitivity" { out.entry("speed".to_string()).or_insert(val); continue; }
        out.insert(k.trim().to_string(), val);
    }
    if let Some(o) = inp[dev].as_object() { for (k, x) in o { out.insert(k.clone(), x.clone()); } }
    Value::Object(out)
}

/// a value of config.toml's [input] (layout, options), as Bedrock was set up
fn bedrock_conf_input(key: &str) -> Option<String> {
    let mut sec = String::new();
    for l in std::fs::read_to_string(main_screen_file().with_file_name("config.toml")).unwrap_or_default().lines() {
        let l = l.split(" #").next().unwrap_or("").trim();
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        if sec != "input" { continue; }
        let Some((k, x)) = l.split_once('=') else { continue };
        if k.trim() == key { return x.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')).map(String::from); }
    }
    None
}

/// input.toml written, and Bedrock told to read it again (the mice connected take it at once)
fn bedrock_input_save(v: &Value) -> bool {
    let mut out = String::from("# Settings → Input (Monolith): the mouse, the touchpad and the keyboard's languages. Over config.toml's [input.mouse] / [input.touchpad] / [input]\n");
    for sec in ["mouse", "touchpad", "keyboard"] {
        let Some(m) = v[sec].as_object().filter(|m| !m.is_empty()) else { continue };
        out.push_str(&format!("\n[{sec}]\n"));
        for (k, x) in m {
            match x {
                Value::String(t) => out.push_str(&format!("{k} = \"{}\"\n", t.replace('\\', "").replace('"', ""))),
                Value::Number(n) => out.push_str(&format!("{k} = {}\n", n.as_f64().unwrap_or(0.0))),
                Value::Bool(b) => out.push_str(&format!("{k} = {b}\n")),
                _ => {}
            }
        }
    }
    let f = bedrock_input_file();
    if crate::secure::swap_in(&f, &out).is_err() { return false; }
    crate::umbriel::act("reload-config", serde_json::json!({}));
    true
}

/// Bedrock's main screen (Settings → Displays → Main monitor): its main-screen file, else the
/// biggest screen on, as Bedrock picks it then
/// (Bedrock's settings folder as Bedrock finds it: an XDG_CONFIG_HOME that's empty or not a
/// whole path counts as not set (#1004))
pub fn main_screen_file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("XDG_CONFIG_HOME").ok().filter(|x| x.starts_with('/')).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))).join("bedrock/main-screen")
}
/// the main screen picked: the main-screen file, else config.toml's [general] main_screen (as
/// Bedrock reads it; config.toml's was skipped (#112))
pub fn main_screen_wanted() -> Option<String> {
    if let Some(n) = std::fs::read_to_string(main_screen_file()).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) { return Some(n); }
    let mut sec = String::new();
    for l in std::fs::read_to_string(main_screen_file().with_file_name("config.toml")).unwrap_or_default().lines() {
        let l = l.split(" #").next().unwrap_or("").trim();
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        if sec != "general" { continue; }
        if let Some((k, x)) = l.split_once('=') {
            if k.trim() == "main_screen" { let n = x.trim().trim_matches('"').trim(); return (!n.is_empty()).then(|| n.to_string()); }
        }
    }
    None
}

/// the main screen Bedrock uses: the one picked while it's on, else the biggest on (a picked one
/// that's off showed as the main one, though Bedrock had gone to the biggest (#112))
pub fn main_screen() -> Option<String> {
    let v = outputs();
    let on = |n: &str| v[n]["current_mode"].is_u64();
    if let Some(n) = main_screen_wanted() { if on(&n) || !v.is_object() { return Some(n); } }
    let mut best: Option<(i64, String)> = None;
    for (n, o) in v.as_object()? {
        if !o["current_mode"].is_u64() { continue; }
        let area = (o["logical"]["width"].as_f64().unwrap_or(0.0) * o["logical"]["height"].as_f64().unwrap_or(0.0)) as i64;
        if best.as_ref().is_none_or(|(a, bn)| area > *a || (area == *a && n < bn)) { best = Some((area, n.clone())); }
    }
    best.map(|b| b.1)
}
/// a screen made the main one (or not): kept for the next login, the mouse put there now
pub fn set_main_screen(name: &str, on: bool) {
    outputs_forget();
    let f = main_screen_file();
    if on {
        if crate::secure::swap_in(&f, &format!("{name}\n")).is_ok() {
            crate::umbriel::act(&format!("main-screen {name}"), serde_json::json!({}));
        }
    } else if std::fs::read_to_string(&f).is_ok_and(|t| t.trim() == name) {
        let _ = std::fs::remove_file(&f);
    }
}

pub fn niri_dir() -> String { format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))) }

/// niri's config read (scripts/niri_conf.py: the values named, null for those it doesn't have)
pub fn niri_read(specs: &[String]) -> serde_json::Map<String, Value> {
    if specs.is_empty() { return Default::default(); }
    if crate::hypr::here() { return hypr_read(specs); }
    if crate::mango::here() { return mango_read(specs); }
    if crate::drift::here() { return drift_read(specs); }
    if crate::umbriel::bedrock() {
        // (its screens: whether each is off, as Umbriel's; the mouse and touchpad: input.toml)
        let outs: Vec<String> = specs.iter().filter(|s| s.starts_with("output \"")).cloned().collect();
        let mut m = if outs.is_empty() { Default::default() } else { umbriel_read(&outs) };
        let inp = bedrock_input_load();
        let anims = if specs.iter().any(|s| s.starts_with("animations|")) { Some(bedrock_anims_load()) } else { None };
        for s in specs {
            if let (Some(k), Some((off, a))) = (s.strip_prefix("animations|"), anims.as_ref()) {
                m.insert(s.clone(), if k == "off" { if *off { Value::Bool(true) } else { Value::Null } } else { a.get(k).cloned().unwrap_or(Value::Null) });
                continue;
            }
            let x = match s.as_str() {
                // (the keyboard's languages and switch keys: input.toml's, else config.toml's [input])
                "input/keyboard/xkb|layout" | "input/keyboard/xkb|options" => {
                    let k = if s.ends_with("layout") { "layout" } else { "options" };
                    inp["keyboard"][k].as_str().map(String::from).or_else(|| bedrock_conf_input(k))
                        .map_or(Value::Null, |t| Value::String(format!("\"{t}\"")))
                }
                "input/mouse|accel-speed" => bedrock_pointer(&inp, "mouse")["speed"].as_f64().map_or(Value::Null, |n| Value::String(format!("{n}"))),
                "input/touchpad|accel-speed" => bedrock_pointer(&inp, "touchpad")["speed"].as_f64().map_or(Value::Null, |n| Value::String(format!("{n}"))),
                // (a mouse is flat on Bedrock unless set otherwise)
                "input/mouse|accel-profile" => if bedrock_pointer(&inp, "mouse")["accel_profile"].as_str() == Some("adaptive") { Value::Null } else { Value::String("\"flat\"".into()) },
                x if bedrock_flag(x).is_some() => match bedrock_flag(x) { Some((dev, k, unset)) if bedrock_pointer(&inp, dev)[k].as_bool().unwrap_or(unset) => Value::Bool(true), _ => Value::Null },
                x => match crate::winlook::bedrock_spec(x) { Some(v) => v, None => continue },
            };
            m.insert(s.clone(), x);
        }
        return m;
    }
    if crate::umbriel::here() { return umbriel_read(specs); }
    if crate::sway::here() { return sway_read(specs); }
    let Some(dir) = crate::makepal::shell_dir() else { return Default::default() };
    std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).arg("json").arg(niri_dir()).args(specs)
        .stderr(std::process::Stdio::null()).output().ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// a niri row written into niri's config (niri reads it again by itself)
pub fn niri_write(key: &str, val: &Value) -> bool {
    crate::places::follow(key);
    outputs_forget();
    if crate::hypr::here() { return hypr_write(key, val); }
    if crate::mango::here() { return mango_write(key, val); }
    if crate::drift::here() { return drift_write(key, val); }
    if crate::umbriel::bedrock() {
        let spec = key.split_once(':').map_or("", |x| x.1);
        if let Some(rest) = spec.strip_prefix("output \"") {
            let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
            let what = if key.starts_with("niri-off:") { "off" } else { what };
            return umbriel_screens(&[(name.to_string(), what.to_string(), val.clone())]);
        }
        if key == "niri-off:animations" {
            let (_, m) = bedrock_anims_load();
            return bedrock_anims_save(val.as_bool() != Some(true), &m);
        }
        let mut inp = bedrock_input_load();
        match key {
            "niri:input/mouse|accel-speed" => inp["mouse"]["speed"] = Value::from((val.as_f64().unwrap_or(0.0).clamp(-1.0, 1.0) * 100.0).round() / 100.0),
            "niri:input/touchpad|accel-speed" => inp["touchpad"]["speed"] = Value::from((val.as_f64().unwrap_or(0.0).clamp(-1.0, 1.0) * 100.0).round() / 100.0),
            "niri-flat:input/mouse" => inp["mouse"]["accel_profile"] = Value::from(if val.as_bool() == Some(true) { "flat" } else { "adaptive" }),
            // (Settings → Input's keyboard languages and switch keys (#13: these weren't kept on Bedrock))
            "niri-str:input/keyboard/xkb|layout" => inp["keyboard"]["layout"] = Value::from(val.as_str().unwrap_or("").trim()),
            "niri-opts:input/keyboard/xkb|options" => inp["keyboard"]["options"] = Value::from(val.as_str().unwrap_or("").trim()),
            _ => match key.strip_prefix("niri-flag:").and_then(bedrock_flag) {
                Some((dev, k, _)) => inp[dev][k] = Value::from(val.as_bool() == Some(true)),
                None => return crate::winlook::bedrock_row(key, val).unwrap_or(false),
            },
        }
        return bedrock_input_save(&inp);
    }
    if crate::umbriel::here() { return umbriel_write(key, val); }
    if crate::sway::here() { return sway_write(key, val); }
    let Some(dir) = crate::makepal::shell_dir() else { return false };
    let script = dir.join("scripts/niri_conf.py");
    let nd = niri_dir();
    let run = |args: &[&str]| std::process::Command::new("python3").arg(&script).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let on = val.as_bool() == Some(true);
    let text = |v: &Value| match v { Value::Number(n) => { let f = n.as_f64().unwrap_or(0.0); if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f:.3}").trim_end_matches('0').to_string() } } Value::String(t) => t.clone(), x => x.to_string() };
    if let Some(spec) = key.strip_prefix("niri:") {
        let Some((block, k)) = spec.split_once('|') else { return false };
        let t = if k == "mode" || k == "transform" { format!("\"{}\"", text(val)) } else { text(val) };
        let ok = run(&["set", &nd, block, k, &t]);
        // (a window rule for every window that sets its own border or ring width follows along: it
        // overrides the layout's, and the slider did nothing)
        if let Some(sec) = block.strip_prefix("layout/").filter(|b| matches!(*b, "border" | "focus-ring")) { run(&["rules", &nd, sec, "set", k, &t]); }
        // (rounded windows are cut to that shape too)
        if spec == "window-rule|geometry-corner-radius" { run(&["set", &nd, "window-rule", "clip-to-geometry", "true"]); }
        return ok;
    }
    if let Some(spec) = key.strip_prefix("niri-flag:") { let Some((b, k)) = spec.split_once('|') else { return false }; return run(&["flag", &nd, b, k, if on { "on" } else { "off" }]); }
    if let Some(b) = key.strip_prefix("niri-onoff:").or_else(|| key.strip_prefix("niri-on:")) {
        // (window rules for every window that turn borders or the ring on or off follow the switch:
        // a rule turning borders on for all tiled windows kept them on whatever it said)
        if let Some(sec) = b.strip_prefix("layout/").filter(|x| matches!(*x, "border" | "focus-ring" | "shadow")) { run(&["rules", &nd, sec, if on { "on" } else { "off" }]); }
        return run(&["flag", &nd, b, "off", if on { "off" } else { "on" }]) && run(&["flag", &nd, b, "on", if on { "on" } else { "off" }]); }
    if let Some(b) = key.strip_prefix("niri-off:") { return run(&["flag", &nd, b, "off", if on { "off" } else { "on" }]); }
    if let Some(b) = key.strip_prefix("niri-flat:") { return run(&["set", &nd, b, "accel-profile", if on { "\"flat\"" } else { "\"adaptive\"" }]); }
    if key == "niri-speed:animations" { let x = val.as_f64().unwrap_or(1.0).max(0.05); return run(&["set", &nd, "animations", "slowdown", &format!("{:.3}", 1.0 / x)]); }
    if let Some(spec) = key.strip_prefix("niri-opts:") {
        let Some((b, k)) = spec.split_once('|') else { return false };
        let t = val.as_str().unwrap_or("");
        if !t.chars().all(|c| c.is_ascii_alphanumeric() || "_:,+-".contains(c)) { return false; }
        return run(&["set", &nd, b, k, &format!("\"{t}\"")]);
    }
    if let Some(spec) = key.strip_prefix("niri-str:") {
        let Some((b, k)) = spec.split_once('|') else { return false };
        // (keyboard layouts: letters, digits, _ and - only, comma separated)
        let t: String = val.as_str().unwrap_or("").split(',').map(|x| x.trim()).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).collect::<Vec<_>>().join(",");
        if t.is_empty() { return false; }
        return run(&["set", &nd, b, k, &format!("\"{t}\"")]);
    }
    if key == "niri-shotdir" {
        let home = std::env::var("HOME").unwrap_or_default();
        let d = val.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
        if d.is_empty() || d.contains('"') || d.contains('\\') { return false; }
        let d = if let Some(r) = d.strip_prefix('~') { format!("{home}{r}") } else { d };
        let now = niri_read(&["-|screenshot-path".to_string()]).get("-|screenshot-path").and_then(|x| x.as_str()).map(|x| x.trim_matches('"').to_string()).unwrap_or_default();
        let pattern = std::path::Path::new(&now).file_name().map(|n| n.to_string_lossy().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Screenshot_%Y%m%d_%H%M%S.png".into());
        return run(&["set", &nd, "-", "screenshot-path", &format!("\"{d}/{pattern}\"")]);
    }
    false
}

pub fn is_niri_key(k: &str) -> bool { k.starts_with("niri") }

/// a desktop row this desktop takes (Settings shows it here): carry.rs writes only these
pub fn backend_has(key: &str) -> bool {
    if crate::hypr::here() { hypr_has(key) }
    else if crate::mango::here() { mango_has(key) }
    else if crate::drift::here() { drift_has(key) }
    else if crate::umbriel::bedrock() { bedrock_has(key) }
    else if crate::umbriel::here() { umbriel_has(key) }
    else if crate::sway::here() { sway_has(key) }
    else { true }
}

/// a pointer theme's name that can be set: its folder's, without what would break out of a config
/// line (quotes, a backslash, a slash). One with brackets in it couldn't be picked at all
pub fn cursor_name_ok(n: &str) -> bool { !n.is_empty() && !n.starts_with('-') && n.chars().all(|c| c.is_alphanumeric() || " ._-+()[]@!~".contains(c)) }

/// hypr_cursor.sh read's answer: (theme, size). The theme's name may have spaces: only its first
/// word was taken, and a new size then set a theme that isn't there
fn hypr_cursor_now(t: &str) -> (String, String) {
    let t = t.trim_end_matches(['\n', '\r']);
    let (a, b) = t.rsplit_once(' ').unwrap_or(("", t));
    (a.trim().to_string(), b.trim().to_string())
}
pub fn hypr_cursor_theme() -> String { hypr_script("hypr_cursor.sh", &["read"]).map(|t| hypr_cursor_now(&t).0).unwrap_or_default() }

/// the pointer's look (Appearance → Cursor, and carry.rs): each desktop's own setting, at the size it has
pub fn cursor_set(name: &str) {
    if !cursor_name_ok(name) { return; }
    let size = niri_read(&["cursor|xcursor-size".to_string()]).get("cursor|xcursor-size").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|t| t.parse().ok()))).unwrap_or(24.0).round() as i64;
    if crate::hypr::here() { if let Some(d) = crate::makepal::shell_dir() { crate::reap::bg(std::process::Command::new("sh").arg(d.join("scripts/hypr_cursor.sh")).arg(name).arg(size.to_string()).spawn()); } }
    // (mango: its cursor_theme and cursor_size, and GTK's, by scripts/mango_conf.py)
    else if crate::mango::here() { mango_set(&[("cursor_theme", name.to_string()), ("cursor_size", size.to_string())]); }
    else if crate::drift::here() { drift_set(&[("cursor.theme", Value::from(name.to_string())), ("cursor.size", Value::from(size))]); }
    else if crate::umbriel::real() { umbriel_set(&[("input.cursor.theme", Value::from(name.to_string())), ("input.cursor.size", Value::from(size))]); }
    else if crate::sway::here() { sway_cursor(name, size as f64); }
    else {
        niri_write("niri:cursor|xcursor-theme", &Value::String(format!("\"{name}\"")));
        crate::reap::bg(std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-theme", name]).spawn());
        crate::reap::bg(std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-size", &size.to_string()]).spawn());
    }
}

/// words as they're looked for: small letters, no accents ("Σκιά" is found by "σκια", "Größe" by "grosse")
fn plain(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.to_lowercase().chars() {
        if c == 'ß' { out.push_str("ss"); continue; }
        out.push(match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a', 'ç' | 'ć' | 'č' => 'c', 'ď' | 'đ' => 'd', 'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e', 'ğ' => 'g', 'ì'..='ï' | 'ı' | 'ī' => 'i', 'ł' => 'l', 'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ő' | 'ø' => 'o', 'ř' => 'r', 'ś' | 'ş' | 'š' | 'ș' => 's', 'ť' | 'ţ' | 'ț' => 't', 'ù'..='ü' | 'ů' | 'ű' => 'u', 'ý' | 'ÿ' => 'y', 'ź' | 'ż' | 'ž' => 'z',
            'ά' => 'α', 'έ' => 'ε', 'ή' => 'η', 'ί' | 'ϊ' | 'ΐ' => 'ι', 'ό' => 'ο', 'ύ' | 'ϋ' | 'ΰ' => 'υ', 'ώ' => 'ω', 'ς' => 'σ', 'ё' => 'е',
            // (a mark of its own after its letter: İ in small letters)
            '\u{300}'..='\u{36f}' => continue,
            c => c,
        });
    }
    out
}
/// shown or not by another setting alone (not by the desktop it runs on, or what's plugged in)
fn goes_with(s: &Show) -> bool { match s { Show::Is(..) | Show::Not(..) => true, Show::All(l) => l.iter().all(goes_with), _ => false } }
fn shown(v: &Value, niri: &serde_json::Map<String, Value>, s: &Show) -> bool {
    // (Desktop mode's rows: on only with Experimental features on, as everything of it)
    let cur = |k: &str, d: &Lit| { if k == "desktop.enabled" { return Value::Bool(desk_on(v)); } let x = get(v, k); if x.is_null() { d.json() } else { x.clone() } };
    match s {
        Show::Always => true,
        Show::Is(k, d, l) => matches(&cur(k, d), l),
        Show::Not(k, d, l) => !matches(&cur(k, d), l),
        Show::All(l) => l.iter().all(|x| shown(v, niri, x)),
        Show::Niri => !crate::hypr::here() && !crate::mango::here() && !crate::drift::here() && !crate::sway::here() && !crate::umbriel::here(),
        Show::Hypr => crate::hypr::here(),
        Show::Mango => crate::mango::here(),
        Show::NiriHas(k) => niri.get(*k).is_some_and(|x| !x.is_null()),
        Show::NiriLacks(k) => niri.get(*k).is_none_or(|x| x.is_null()),
        Show::When(f) => f(v),
    }
}

/// how many screens there are (rows that are only for several)
pub static SCREENS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
/// Umbriel's own way to move and size any window, in Windows and in the shortcuts
pub const MOUSE_MOVE: (&str, &str) = ("Move any window with the mouse", "Hold Super and drag anywhere on the window: the left button moves it, the right one resizes it. With no title bar too");
fn on_umbriel(_: &Value) -> bool { crate::umbriel::real() }
/// Monolith installed by its installer (not NixOS's: its desktops are set in the configuration there)
fn not_packaged(_: &Value) -> bool { !std::path::Path::new("/etc/NIXOS").exists() }
/// where the login screen's pictures and colours are kept (the installer makes it, yours to write)
pub fn login_dir() -> std::path::PathBuf { std::env::var_os("MONOLITH_LOGIN_DIR").map(Into::into).unwrap_or_else(|| "/var/lib/monolith/login".into()) }
/// Login screen → A picture of your own: chosen in the file dialog, or let go
static LOGIN_PIC: &[Btn] = &[Btn { label: "Choose…", icon: "folder_open", act: "login.pickpicture", primary: true, danger: false }, Btn { label: "Back to the wallpaper", icon: "undo", act: "login.clearpicture", primary: false, danger: false }];
/// Monolith's login screen is set up here (its folder is there)
pub fn login_theme(_: &Value) -> bool { login_dir().is_dir() }
/// what this computer has of Monolith's login screen (Lock & login → Login screen)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoginState { NoSddm, NotSetUp, Ready }
/// (its folder there: set up; else SDDM there or not)
pub fn login_state_of(folder: bool, sddm: bool) -> LoginState {
    if folder { LoginState::Ready } else if sddm { LoginState::NotSetUp } else { LoginState::NoSddm }
}
/// SDDM's sign-in rules (where install/modules/sddm.sh has them)
fn login_pam() -> std::path::PathBuf { std::env::var_os("MONOLITH_SDDM_PAM").map(Into::into).unwrap_or_else(|| "/etc/pam.d/sddm".into()) }
/// the accounts those rules let in without a password (`monolith login-password off` writes one line
/// for each)
pub fn login_nopass_of(rules: &str) -> Vec<String> {
    rules.lines().filter_map(|l| {
        let mut w = l.split_whitespace();
        let head: Vec<&str> = w.by_ref().take(6).collect();
        (head == ["auth", "sufficient", "pam_succeed_if.so", "quiet", "user", "="]).then(|| w.next().unwrap_or("").to_string()).filter(|u| !u.is_empty() && w.next().is_none())
    }).collect()
}
/// (looked at again every few seconds, and at once after the switch's terminal closes)
static NOPASS: Mutex<Option<(std::time::Instant, Vec<String>)>> = Mutex::new(None);
pub fn login_nopass_users() -> Vec<String> {
    let mut g = NOPASS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, u)) = g.as_ref() { if t.elapsed().as_secs() < 5 { return u.clone(); } }
    let u = login_nopass_of(&std::fs::read_to_string(login_pam()).unwrap_or_default());
    *g = Some((std::time::Instant::now(), u.clone()));
    u
}
pub fn login_nopass() -> bool {
    static ME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let me = ME.get_or_init(|| std::process::Command::new("id").arg("-un").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default());
    !me.is_empty() && login_nopass_users().iter().any(|u| u == me)
}
/// can it be switched here? Monolith's login screen, rules of its own to change (not NixOS), and
/// PAM's check it goes by (Linux's)
pub fn login_nopass_can(v: &Value) -> bool {
    if !login_theme(v) { return false; }
    if std::env::var_os("MONOLITH_SDDM_PAM").is_some() { return true; }
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        let has = |d: &std::path::Path| d.join("security/pam_succeed_if.so").exists();
        !std::path::Path::new("/etc/NIXOS").exists()
            && ["/lib", "/lib64", "/usr/lib", "/usr/lib64"].iter().any(|d| has(d.as_ref()) || std::fs::read_dir(d).is_ok_and(|r| r.flatten().any(|e| e.file_name().to_string_lossy().contains("-linux-") && has(&e.path()))))
    })
}
/// the warning under "Log in without a password", up while it waits for a yes or a no
pub static NOPASS_ASK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn login_state() -> LoginState { login_state_of(login_dir().is_dir(), sddm_here()) }
/// (SDDM's program looked for at most every few seconds, not each frame; Refresh looks at once)
static SDDM_SEEN: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
pub fn sddm_here() -> bool {
    // (MONOLITH_SDDM=yes|no: for tests)
    if let Some(v) = std::env::var_os("MONOLITH_SDDM") { return v == "yes"; }
    let mut g = SDDM_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, yes)) = *g { if at.elapsed() < std::time::Duration::from_secs(5) { return yes; } }
    let path = std::env::var("PATH").unwrap_or_default();
    let dirs: Vec<&str> = path.split(':').filter(|d| !d.is_empty()).chain(["/usr/bin", "/usr/sbin", "/usr/local/bin", "/usr/local/sbin", "/run/current-system/sw/bin"]).collect();
    let yes = ["sddm", "sddm-greeter-qt6", "sddm-greeter"].iter().any(|b| dirs.iter().any(|d| std::path::Path::new(d).join(b).is_file()));
    *g = Some((std::time::Instant::now(), yes));
    yes
}
/// looked for again at the next ask (Refresh, the terminal closed)
pub fn login_recheck() { *NOPASS.lock().unwrap_or_else(|e| e.into_inner()) = None; *SDDM_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None; }
#[cfg(test)]
mod login_state_tests {
    use super::{login_state_of, LoginState};
    #[test]
    fn three_states() {
        // (the folder is what counts: set up, whether SDDM's program is found or not)
        assert_eq!(login_state_of(true, true), LoginState::Ready);
        assert_eq!(login_state_of(true, false), LoginState::Ready);
        // (who gets in without a password: only the line the switch writes counts)
        let rules = "#%PAM-1.0\nauth requisite pam_nologin.so\nauth required pam_succeed_if.so user != root quiet_success\n# auth sufficient pam_succeed_if.so quiet user = no\nauth        sufficient  pam_succeed_if.so quiet user = ann\nauth        sufficient  pam_succeed_if.so quiet user = bob\nauth sufficient pam_succeed_if.so user ingroup nopasswdlogin\n@include common-auth\n";
        assert_eq!(super::login_nopass_of(rules), ["ann", "bob"]);
        assert!(super::login_nopass_of("").is_empty());
        // (SDDM there without Monolith's theme: offered, not "run the installer")
        assert_eq!(login_state_of(false, true), LoginState::NotSetUp);
        assert_eq!(login_state_of(false, false), LoginState::NoSddm);
    }
}
/// the frame rate can't be told to the performance overlay here (gamehudwin.rs)
fn no_frames(_: &Value) -> bool { !crate::umbriel::bedrock() || crate::keyfeed::NO_FRAMES.load(std::sync::atomic::Ordering::Relaxed) }
/// (Clips: looked at once for a few seconds; a page asks for it row by row)
fn clips_can() -> crate::clips::Can {
    static C: Mutex<Option<(crate::clips::Can, std::time::Instant)>> = Mutex::new(None);
    let mut c = C.lock().unwrap_or_else(|e| e.into_inner());
    if c.is_none_or(|c| c.1.elapsed().as_secs() >= 4) { *c = Some((crate::clips::can(), std::time::Instant::now())); }
    c.map_or(crate::clips::Can::Yes, |c| c.0)
}
fn clips_missing(_: &Value) -> bool { clips_can() == crate::clips::Can::NoRecorder }
fn clips_no_right(_: &Value) -> bool { clips_can() == crate::clips::Can::NoRight }
fn clips_seen(v: &Value) -> bool { let on = |k: &str| get(v, k).as_bool() == Some(true); on("clips.hud") && on("gaming.overlay") || on("clips.pad") && on("gaming.keys") }
/// a lock screen design is picked (its own settings show), and it has this part
fn login_is_everyone(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("everyone") }
fn login_is_whereto(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("whereto") }
fn login_is_monolith(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("monolith") }
fn login_is_panels(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("panels") }
fn login_is_ticket(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("ticket") }
/// the dock's icons are tinted, all of them or all but the open apps (#108)
fn dock_badged(v: &Value) -> bool { get(v, "dock.badges").as_bool() == Some(true) }
fn dock_tinted(v: &Value) -> bool { matches!(get(v, "dock.iconStyle").as_str(), Some("tinted" | "tintedopen")) }
fn login_is_slab(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("slab") }
fn login_is_dunes(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("dunes") }
fn login_has_sunset(v: &Value) -> bool { login_is_slab(v) || login_is_dunes(v) }
// (the slab itself stands there: no second one over it)
fn login_has_logo(v: &Value) -> bool { login_is_dunes(v) && get(v, "login.dunes").as_str() != Some("monolith") }
fn login_is_plan(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("plan") }
fn login_is_orbit(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("orbit") }
fn login_is_split(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("split") }
fn login_is_poster(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("poster") }
fn login_is_card(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("card") }
fn login_is_terminal(v: &Value) -> bool { login_theme(v) && get(v, "login.design").as_str() == Some("terminal") }
fn lock_designed(v: &Value) -> bool { crate::lockdesign::from_name(get(v, "lock.design").as_str().unwrap_or("free")).is_some() }
fn lock_has_time(v: &Value) -> bool { crate::lockdesign::design_has(v, "time") }
fn lock_has_date(v: &Value) -> bool { crate::lockdesign::design_has(v, "date") }
fn lock_has_weather(v: &Value) -> bool { crate::lockdesign::design_has(v, "weather") }
fn lock_has_events(v: &Value) -> bool { crate::lockdesign::design_has(v, "events") }
fn lock_has_power(v: &Value) -> bool { crate::lockdesign::design_has(v, "power") }
fn lock_has_status(v: &Value) -> bool { crate::lockdesign::design_has(v, "status") }
fn lock_has_face(v: &Value) -> bool { crate::lockdesign::design_has(v, "face") }
fn lock_has_name(v: &Value) -> bool { crate::lockdesign::design_has(v, "name") }
fn lock_has_arrow(v: &Value) -> bool { crate::lockdesign::design_has(v, "arrow") }
fn lock_has_lyrics(v: &Value) -> bool { crate::lockdesign::design_has(v, "lyrics") }
fn lock_has_buttons(v: &Value) -> bool { crate::lockdesign::design_has(v, "buttons") }
fn lock_has_song(v: &Value) -> bool { crate::lockdesign::design_has(v, "song") }
fn lock_has_came(v: &Value) -> bool { crate::lockdesign::design_has(v, "came") }
/// fprintd is installed here (its verify tool is what the lock's reader runs): looked for once
fn has_reader_tools(_: &Value) -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| crate::clips::which("fprintd-verify").is_some())
}
fn lock_has_finger(v: &Value) -> bool { crate::lockdesign::design_has(v, "finger") }
fn lock_has_seconds(v: &Value) -> bool { crate::lockdesign::design_has(v, "seconds") }
fn lock_has_tiles(v: &Value) -> bool { crate::lockdesign::design_has(v, "tiles") }
fn lock_has_dust(v: &Value) -> bool { crate::lockdesign::design_has(v, "dust") }
fn lock_has_sunset(v: &Value) -> bool { crate::lockdesign::design_has(v, "sunset") }
fn lock_has_grains(v: &Value) -> bool { crate::lockdesign::design_has(v, "grains") }
fn lock_has_logo(v: &Value) -> bool { crate::lockdesign::design_has(v, "logo") && get(v, "lock.dunes").as_str() != Some("monolith") }
fn lock_has_wind(v: &Value) -> bool { crate::lockdesign::design_has(v, "wind") }
fn lock_has_stars(v: &Value) -> bool { crate::lockdesign::design_has(v, "stars") }
fn term_only(v: &Value) -> bool { crate::prefrail::look(v) == "terminal" && v["theme"]["style"].as_str() != Some("terminal") }
fn cards_only(v: &Value) -> bool { crate::prefrail::look(v) == "cards" && v["theme"]["style"].as_str() != Some("paper") }
fn hub_newer(v: &Value) -> bool { crate::cc::hublook::name(v) != "classic" }
fn hub_side(v: &Value) -> bool { crate::cc::hublook::name(v) == "side" }
fn islands(v: &Value) -> bool { crate::prefrail::look(v) == "islands" }
/// … with something behind the pieces that a blur would show: not the style's plain background
fn islands_over(v: &Value) -> bool { islands(v) && !crate::prefisl::mine(v).plain }
fn others(v: &Value) -> bool { !islands(v) }
fn others_scene(v: &Value) -> bool { !islands(v) && crate::prefisl::mine(v).scene }
fn wooded(v: &Value) -> bool { let m = crate::prefisl::mine(v); m.scene && !m.sand }
fn deserted(v: &Value) -> bool { let m = crate::prefisl::mine(v); m.scene && m.sand }
fn pad_cat(v: &Value) -> Option<bool> { let g = &v["gaming"]["pad"]; (g["cat"].as_bool() == Some(true)).then(|| crate::catreal::Kind::of(g["catKind"].as_str().unwrap_or(crate::cat::PAD_KIND)).is_some()) }
fn real_cat(v: &Value) -> bool { pad_cat(v) == Some(true) }
fn own_cat(v: &Value) -> bool { pad_cat(v) == Some(false) }
fn many_screens(_: &Value) -> bool { SCREENS.load(std::sync::atomic::Ordering::Relaxed) > 1 }
/// (Theme.material: the one picked, else the style's own)
fn has_material(v: &Value) -> bool {
    match get(v, "theme.material").as_str().unwrap_or("") {
        "none" => false,
        "" => crate::draw::style_value("material").as_str().is_some_and(|m| !m.is_empty() && m != "none"),
        _ => true,
    }
}
/// (the feel is the compositor's spring: not for the switches Monolith draws itself on niri, nor when it's off)
fn ws_feel(v: &Value) -> bool { let st = get(v, "animations.workspaceSwitch.style"); let st = st.as_str().unwrap_or("slidevert"); st != "off" && (crate::hypr::here() || (st != "fade" && st != "slide")) }
fn dock_own_radius(v: &Value) -> bool { get(v, "dock.radius").as_f64().is_some_and(|x| x >= 0.0) }
fn bar_own_radius(v: &Value) -> bool { get(v, "bar.radius").as_f64().is_some_and(|x| x >= 0.0) }
pub fn classic_launcher(v: &Value) -> bool { !crate::riel::on(v) }
pub fn grid_launcher(v: &Value) -> bool { classic_launcher(v) && get(v, "search.grid").as_bool() == Some(true) }
fn fav_beside(v: &Value) -> bool { classic_launcher(v) && matches!(get(v, "search.favPlace").as_str(), Some("left" | "right")) }
fn fav_above(v: &Value) -> bool { classic_launcher(v) && !fav_beside(v) }
fn bar_hangs(v: &Value) -> bool { matches!(get(v, "bar.style").as_str().unwrap_or("solid"), "solid" | "fill") }
/// (Look.baseColors: a style's or a theme's colours; the wallpaper's too once they're made, as
/// they can be edited now)
fn named_colours(v: &Value) -> bool { crate::pages::palette_name(v) != "wallpaper" || crate::pages::edit_theme(v).is_some() }
fn playlist_every(v: &Value) -> bool { get(v, "wallpaper.playlist.on").as_bool() == Some(true) && get(v, "wallpaper.playlist.mode").as_str() != Some("times") }

/// the rows of a page (by its file name), shown ones only
pub fn rows_of(v: &Value, niri: &serde_json::Map<String, Value>, page: &str) -> Vec<&'static Row> {
    // (the Bar page is laid out by hand: barpage.rs)
    if page == "BarLayout" { return with_lines(crate::barpage::rows()); }
    if page == "DeskMenu" { return crate::barpage::menu_rows(); }
    if page == "StartLogo" { return crate::barpage::logo_rows(); }
    let made: Vec<&'static Row> = crate::prefs_data::ROWS.iter().filter(|r| r.page == page).collect();
    if page == "SoundEffects" {
        let extra: Vec<&'static Row> = CUSTOM.iter().filter(|r| r.page == page && !made.iter().any(|g| g.key == r.key)).collect();
        let all: Vec<&'static Row> = made.into_iter().chain(extra).collect();
        return with_lines(crate::pages::sound_rows(&all, v).into_iter().filter(|r| shown(v, niri, &r.show)).collect());
    }
    let extra: Vec<&'static Row> = CUSTOM.iter().filter(|r| r.page == page && (r.key.is_empty() || !made.iter().any(|g| g.key == r.key))).collect();
    let have: Vec<&'static Row> = made.into_iter().chain(extra).chain(dyn_rows(page)).filter(|r| if crate::hypr::here() { hypr_has(r.key) && hypr_shown(v, niri, r) } else if crate::mango::here() { mango_has(r.key) && mango_shown(v, niri, r) } else if crate::drift::here() { drift_has(r.key) && mango_shown(v, niri, r) } else if crate::umbriel::bedrock() { bedrock_has(r.key) && mango_shown(v, niri, r) } else if crate::umbriel::here() { umbriel_has(r.key) && mango_shown(v, niri, r) } else if crate::sway::here() { sway_has(r.key) && mango_shown(v, niri, r) } else { shown(v, niri, &r.show) }).filter(|r| crate::pages::keep(r.key, niri))
        // (hidden by the desktop itself: these three have no such setting)
        .filter(|r| !r.key.starts_with("input.hidePointer") || !(crate::drift::here() || crate::sway::here() || crate::umbriel::real())).collect();
    let rows = with_lines(in_order(page, have));
    rows.into_iter().map(wm_words).collect()
}

/// a row as said on mango: "niri" in its words (headings, what it does, its choices) is mango
/// the desktop Monolith runs on when it isn't niri, by its name (None: niri)
pub fn wm_name() -> Option<&'static str> {
    if crate::hypr::here() { Some("Hyprland") } else if crate::mango::here() { Some("mango") } else if crate::drift::here() { Some("DriftWM") } else if crate::umbriel::bedrock() { Some("Bedrock") } else if crate::umbriel::here() { Some("Umbriel") } else if crate::sway::here() { Some("sway") } else { None }
}

/// a row's words on another desktop: "niri" said as that desktop's name ("niri can't mirror screens
/// yet" on DriftWM: "DriftWM can't…"). Rows are kept made, one per row and desktop
fn wm_words(r: &'static Row) -> &'static Row {
    let Some(wm) = wm_name() else { return r };
    if r.page == "About" { return r; }
    use std::collections::HashMap;
    use std::sync::Mutex;
    static MADE: Mutex<Option<HashMap<usize, &'static Row>>> = Mutex::new(None);
    let says = |t: &str| t.contains("niri");
    let choices = match r.ctl { Ctl::Choice(c) if c.iter().any(|x| says(x.1)) => Some(c), _ => None };
    if !says(r.title) && !says(r.desc) && choices.is_none() { return r; }
    let mut g = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    let id = r as *const Row as usize;
    if let Some(x) = m.get(&id) { return x; }
    let word = |t: &str| intern(&t.replace("niri's slowdown is 1 ÷ this", "each one's length ÷ this").replace("niri", wm));
    let mut n = *r;
    n.title = word(r.title);
    n.desc = word(r.desc);
    if let Some(c) = choices { n.ctl = Ctl::Choice(Box::leak(c.iter().map(|(l, t)| (*l, word(t))).collect::<Vec<_>>().into_boxed_slice())); }
    let x = intern_row(n);
    m.insert(id, x);
    x
}


/// the settings a row's showing goes by (a switch's settings name the switch)
fn show_keys(s: &Show, out: &mut Vec<&'static str>) {
    match s { Show::Is(k, ..) | Show::Not(k, ..) => out.push(k), Show::All(l) => for x in *l { show_keys(x, out); }, _ => {} }
}

fn custom_kind(r: &Row) -> &'static str { if let Ctl::Custom(k) = r.ctl { k } else { "" } }
/// a line across the page between two of its parts
fn is_line(r: &Row) -> bool { let k = custom_kind(r); k == "line" || k.starts_with("line:") }
/// a group's name only the pages on top say: to the lines it isn't there
fn is_name(r: &Row) -> bool { custom_kind(r).starts_with("name:") }
/// a heading over a part of a page (a section's, a small one, a title, the sound page's own)
fn is_head(r: &Row) -> bool { matches!(r.ctl, Ctl::Head) || ["small:", "title:", "snd:head:"].iter().any(|p| custom_kind(r).starts_with(p)) }

/// A page's parts told apart by lines: one above every heading, and one above and one under a
/// switch (or a choice) together with the settings that go with it, the rows shown only by it.
/// The lines a page asks for itself ("---" in prefs_order.rs) stay; never two in a row, none at a
/// page's start or end, none straight under a heading, none inside a card of rows.
pub fn with_lines(rows: Vec<&'static Row>) -> Vec<&'static Row> {
    let n = rows.len();
    if n < 2 { return rows; }
    let page = rows[0].page;
    let mut before = vec![false; n + 1];
    let (mut in_card, mut group_end) = (false, 0usize);
    for i in 0..n {
        match custom_kind(rows[i]) { "disp:card:start" => in_card = true, "disp:card:end" => { in_card = false; continue; } _ => {} }
        if in_card { continue; }
        if i > 0 && is_head(rows[i]) { before[i] = true; }
        // (each of niri's window animations with its own speeds and curve)
        if i > 0 && rows[i].key.starts_with("anim:") && rows[i].key.ends_with(":mode") { before[i] = true; }
        // (a switch and what it switches: not the groups inside one, a switch among the settings of another)
        if i >= group_end && !rows[i].key.is_empty() {
            let mut keys = vec![rows[i].key];
            let mut j = i + 1;
            while j < n {
                let mut d = Vec::new();
                show_keys(&rows[j].show, &mut d);
                if !d.iter().any(|k| keys.contains(k)) { break; }
                if !rows[j].key.is_empty() { keys.push(rows[j].key); }
                j += 1;
            }
            if j > i + 1 { before[i] = true; before[j] = true; group_end = j; }
        }
    }
    let line = || intern_row(Row { page, key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom("line"), show: Show::Always });
    let mut out: Vec<&'static Row> = Vec::with_capacity(n + 8);
    for (i, r) in rows.into_iter().enumerate() {
        let free = out.iter().rev().find(|l| !is_name(l)).is_some_and(|l| !is_line(l) && !is_head(l));
        if is_line(r) {
            // (straight after another: the one line, with the later one's name)
            if free { out.push(r); } else if custom_kind(r) != "line" { if let Some(l) = out.last_mut().filter(|l| is_line(l)) { *l = r; } }
            continue;
        }
        if before[i] && free { out.push(line()); }
        out.push(r);
    }
    while out.last().is_some_and(|l| is_line(l)) { out.pop(); }
    out
}

/// a page's rows as the old page had them (prefs_order.rs): its rows by title in that order, its
/// headings between (one with nothing under it left out), what the page has beyond those after
fn in_order(page: &str, mut have: Vec<&'static Row>) -> Vec<&'static Row> {
    let order = crate::prefs_order::of(page);
    if order.is_empty() { return have; }
    let page: &'static str = cats_now().iter().flat_map(|c| c.tabs.iter()).find(|t| t.2 == page).map_or("", |t| t.2);
    let mut out: Vec<&'static Row> = Vec::new();
    let mut head: Option<&'static Row> = None;
    for o in order {
        // (a part drawn by itself, a title, a note in small type)
        if let Some(part) = o.strip_prefix('@').map(String::from).or_else(|| o.strip_prefix("##").map(|t| format!("title:{t}"))).or_else(|| o.strip_prefix('~').map(|t| format!("note:{t}"))) {
            if let Some(h) = head.take() { out.push(h); }
            out.push(intern_row(Row { page, key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(intern(&part)),
                // (nothing in them until the login theme is set up: their headings stood there alone)
                show: if matches!(part.as_str(), "login:designs" | "login:warn") { Show::When(login_theme) } else { Show::Always } }));
            continue;
        }
        // (a line across the page here, between two of its parts: with_lines keeps the ones that part something)
        // ("--- Weather": what's under it, by name: said with the pages on top. "+Language": the
        // same with no line above it, said there only)
        if let Some(t) = o.strip_prefix("---") {
            let kind = if t.is_empty() { "line" } else { intern(&format!("line:{}", t.trim())) };
            if !out.is_empty() { out.push(intern_row(Row { page, key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(kind), show: Show::Always })); }
            continue;
        }
        if let Some(t) = o.strip_prefix('+') {
            out.push(intern_row(Row { page, key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(intern(&format!("name:{t}"))), show: Show::Always }));
            continue;
        }
        if let Some(t) = o.strip_prefix('#') {
            head = Some(intern_row(Row { page, key: "", def: Lit::Null, icon: "", title: intern(t), desc: "", ctl: Ctl::Head, show: Show::Always }));
            continue;
        }
        // (what the page has beyond the list: here)
        if *o == "…" { if !have.is_empty() { if let Some(h) = head.take() { out.push(h); } } out.append(&mut have); continue; }
        let starts = o.strip_prefix('*');
        let by_key = o.strip_prefix('=');
        let keys = o.strip_prefix('^');
        let mut k = 0;
        while k < have.len() {
            if (have[k].title == *o || starts.is_some_and(|st| have[k].title.starts_with(st)) || by_key.is_some_and(|key| have[k].key == key) || keys.is_some_and(|key| have[k].key.starts_with(key))) && !matches!(have[k].ctl, Ctl::Head) {
                if let Some(h) = head.take() { out.push(h); }
                out.push(have.remove(k));
            } else { k += 1; }
        }
    }
    out.extend(have);
    out
}

/// how many of a page's settings aren't native yet (its rows by title, less those drawn here)

/// every page's rows in order, shown or not (`monolith-bar rows`)
pub fn dump_rows() {
    for c in cats_now() { for t in c.tabs {
        println!("=== {} ({}: {} › {})", t.2, t.0, c.title, t.1);
        let page = t.2;
        let rows: Vec<&'static Row> = if page == "BarLayout" { with_lines(crate::barpage::rows()) } else if page == "DeskMenu" { crate::barpage::menu_rows() } else if page == "StartLogo" { crate::barpage::logo_rows() } else {
            let made: Vec<&'static Row> = crate::prefs_data::ROWS.iter().filter(|r| r.page == page).collect();
            let extra: Vec<&'static Row> = CUSTOM.iter().filter(|r| r.page == page && (r.key.is_empty() || !made.iter().any(|g| g.key == r.key))).collect();
            with_lines(in_order(page, made.into_iter().chain(extra).chain(dyn_rows(page)).collect()))
        };
        for r in rows {
            let ctl = format!("{:?}", r.ctl);
            println!("ROW key={} icon={} title={:?}\n    desc={:?}\n    ctl={}\n    show={:?}", r.key, r.icon, r.title, r.desc, ctl.chars().take(200).collect::<String>(), r.show);
        }
    } }
}

/// a page's place: (category, its tab: id, title, file)
pub fn place(tab: &str) -> Option<(&'static Cat, &'static (&'static str, &'static str, &'static str))> {
    cats_now().iter().find_map(|c| c.tabs.iter().find(|t| t.0 == tab).map(|t| (c, t)))
}

// ── the window's state ──

#[derive(Clone, Debug, PartialEq)]
pub enum Hit { Close, Cat(usize), Tab(&'static str), Row(usize), Less(usize), More(usize), Opt(usize, usize), Open(usize), Pick(usize), Field(usize), Act(usize), Search, Result(usize), KeySet(usize, usize), KeyDrop(usize, usize), KeyAdd(usize), Replace(usize), Screen(usize), ArrApply, ArrUndo, Multi(usize, usize), Me, FindClear, Revert(usize), NumEdit(usize), Slide(usize), FieldGo(usize), Btn(usize, usize),
    /// the pointer on a row, off its control (the row lights up, its icon tilts)
    Over(usize),
    /// a card or a chip that sets a setting to a value; a module's chip in the bar's zones (zone, place)
    Set(&'static str, &'static str), Chip(usize, usize),
    /// a colour picker's button (its row), a part of its card (1 square, 2 hue, 3 opacity, 4 code, 10 + n a colour)
    CpOpen(usize), CpPart(u8),
    /// an open list's scroll bar: held, the list follows the pointer
    PopBar,
    /// the pages that have no tab of their own (prefrail.rs)
    MoreTabs }

impl Hit {
    /// the row it's on (the page's rows: the pointer on any part of one is on it)
    pub fn row(&self) -> Option<usize> {
        match self { Hit::Row(i) | Hit::Less(i) | Hit::More(i) | Hit::Opt(i, _) | Hit::Open(i) | Hit::Field(i) | Hit::Act(i) | Hit::KeySet(i, _) | Hit::KeyDrop(i, _) | Hit::KeyAdd(i) | Hit::Replace(i) | Hit::Multi(i, _) | Hit::Revert(i) | Hit::NumEdit(i) | Hit::Slide(i) | Hit::FieldGo(i) | Hit::Btn(i, _) | Hit::Over(i) => Some(*i), _ => None }
    }
}

/// what a click or a key asks of the shell
pub enum Do { Nothing, Close, Write(&'static str, Value), Unset(&'static str), Act(&'static str) }

/// a setting that is a time of day: shown and typed in your clock's way, kept as 21:00
pub fn a_time(key: &str) -> bool { matches!(key, "nightlight.from" | "nightlight.to" | "theme.autoLight" | "theme.autoDark") }
/// what a setting changes besides itself (the shell's handlers did these): (setting, new value or
/// taken out)
pub fn also(key: &str, val: &Value, v: &Value) -> Vec<(&'static str, Option<Value>)> {
    let opacity = get(v, "theme.panelOpacity").as_f64().unwrap_or(1.0);
    match key {
        // (transparent or blurred at full opacity shows nothing: a little see-through)
        "theme.transparency" | "theme.blur" if val.as_bool() == Some(true) && opacity > 0.95 => vec![("theme.panelOpacity", Some(0.75.into()))],
        // (a colour theme that's dark of its own: light is it flipped, as Look.setMode)
        "theme.mode" => match crate::makepal::palette_mode(v) {
            Some((name, native)) if val.as_str() == Some(native.as_str()) => { let _ = name; vec![("theme.paletteFlip", None)] }
            Some((name, _)) => vec![("theme.paletteFlip", Some(name.into()))],
            None => Vec::new(),
        },
        // (and dark or light worked out again for the new style's colours: the last one's flip was
        // carried over, and a style already the mode asked for came out the other way (#569))
        "theme.style" => {
            let mut nv = v.clone();
            nv["theme"]["style"] = val.clone();
            nv["theme"]["palette"] = "".into();
            let mode = get(v, "theme.mode").as_str().unwrap_or("dark").to_string();
            // (a style that's meant light or dark (Manga: white paper) puts the shell in that mode;
            // the mode it was in comes back with the next style, unless it was changed meanwhile.
            // Not while day and night switch it)
            let meant = |id: &str| crate::makepal::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().into_iter().find(|s| s["id"].as_str() == Some(id)).and_then(|s| s["ownMode"].as_str().map(String::from));
            let (was, will) = (meant(get(v, "theme.style").as_str().unwrap_or("")), meant(val.as_str().unwrap_or("")));
            let before = get(v, "theme.modeBefore").as_str().map(String::from);
            let auto = get(v, "theme.autoMode").as_bool() == Some(true);
            let (mode, extra) = match (&was, &will, before) {
                (None, Some(m), _) if *m != mode && !auto => (m.clone(), vec![("theme.modeBefore", Some(Value::from(mode))), ("theme.mode", Some(Value::from(m.clone())))]),
                (Some(m), None, Some(b)) if *m == mode && !auto => (b.clone(), vec![("theme.modeBefore", None), ("theme.mode", Some(Value::from(b)))]),
                (Some(_), None, Some(_)) => (mode, vec![("theme.modeBefore", None)]),
                _ => (mode, Vec::new()),
            };
            let flip = match crate::makepal::palette_mode(&nv) { Some((name, native)) if native != mode => Some(Value::from(name)), _ => None };
            let mut out = vec![("theme.palette", Some("".into())), ("theme.paletteFlip", flip)];
            out.extend(extra);
            out
        }
        "bar.show" => vec![("status.autohide", Some((val.as_str() == Some("edge")).into()))],
        _ => Vec::new(),
    }
}

/// the list of sections moving, as the shell's did: a section's pages unfold under it (and fold
/// away), the open page's highlight glides to the page you pick, its mark on the line stretching
/// on the way (its head there first, its tail catching up)
#[derive(Default)]
pub struct SideAnim {
    /// how far open each section is (0..1): 380 ms on the standard curve
    open: Vec<crate::draw::Tween>,
    /// the section the highlight is in, and where its head (260 ms, easing out) and its tail
    /// (520 ms, a touch past and back) are, px down its pages
    glide: Option<(usize, crate::draw::Tween, crate::draw::Tween)>,
    started: bool,
    /// still moving after the last step (another frame wanted)
    pub moving: bool,
}

pub struct Prefs {
    pub side: SideAnim,
    pub tab: &'static str,
    /// the scroll just put back (where Settings was left): kept until the page has been measured once
    pub pending_scroll: bool,
    pub open_cat: Option<usize>,
    pub scroll: f32,
    pub side_scroll: f32,
    /// the page and the side list as drawn: gliding to `scroll` / `side_scroll` after a wheel's notch
    pub glide: crate::draw::Glide, pub side_glide: crate::draw::Glide,
    /// Cross: how far the wheel has turned toward the next part of its row, and when it last did
    row_turn: (f32, Option<std::time::Instant>),
    pub max_scroll: f32,
    pub max_side: f32,
    pub v: Value,
    pub hover: Option<Hit>,
    /// the setting the keyboard is on (prefkeys.rs), the settings in view, a found one to bring into view
    pub kb: Option<usize>, pub in_view: Vec<usize>, pub res_show: Option<usize>,
    /// (preflooks.rs) the keys go through the parts and pages, not the settings; the setting pointed at and
    /// what it's for; Index cards' rows, back to front; the look drawn last
    pub nav: bool, pub says: Vec<(usize, String)>, pub card_rows: [u8; 3], look_was: Option<Option<crate::preflooks::Look>>, pub cross_h: f32,
    /// a text box being typed in: its row (on this page) and what's typed
    pub editing: Option<(usize, String)>,
    /// a shortcut row waiting for its new keys
    pub recording: Option<usize>,
    /// a row to scroll into view on the next drawing (a new shortcut's keys being recorded)
    pub reveal: Option<usize>,
    /// the setting a search result was picked for: its title, when, and the scroll it was given
    /// (kept in view while the page above it is still growing, until you scroll; ringed for a moment)
    pub found: Option<(&'static str, std::time::Instant, f32)>,
    /// what keys.py said of a change on a row: (row, the keys asked for, its words, whether
    /// another shortcut has them and could give them up)
    pub bind_msg: Option<(usize, String, String, bool)>,
    /// the keys being changed for others (none: one more set), and the modifiers held meanwhile
    pub rec_from: Option<String>,
    pub rec_held: [bool; 4],
    /// the screens' layout being arranged (Display)
    pub arr: Arr,
    /// a choice's list open: its row
    pub popup: Option<usize>,
    /// how far its list is scrolled (a long one: ten at a time)
    pub popup_top: usize,
    /// how many of its choices fit on the screen as drawn (the wheel scrolls it past that)
    pub pop_shown: usize,
    /// the open list's scroll bar: its track (top, length, thumb length, in the window), and while
    /// it's held where it was pressed and the first row shown then
    pub pop_track: [f32; 3],
    pub pop_bar: Option<(f32, usize)>,
    /// what's typed while a long list is open: its choices narrowed to the ones with it in their name
    pub pop_q: String,
    pub query: String,
    pub searching: bool,
    /// niri's config, what this page's rows need of it
    pub niri: serde_json::Map<String, Value>,
    pub rows: Vec<&'static Row>,
    /// those that come and go under a switch, on their way
    folds: crate::preffold::Folds,
    /// what the search found: (its page's tab, title, where/what)
    pub results: Vec<(&'static str, &'static str, String)>,
    /// with the pages on top (prefrail.rs): the list under "More" open, the found settings' scroll,
    /// the part the rail and the heading were last drawn for, the one whose name was shown last
    pub more_tabs: bool,
    pub res_scroll: f32, pub max_res: f32, pub res_glide: crate::draw::Glide,
    /// Islands (prefisl.rs): where the page's pieces are
    pub isl: crate::prefisl::Isl,
    
    pub rail_at: Option<usize>, pub rail_cat: Option<usize>,
    /// what moves by itself (a switch's knob, a hover's tint, rows rising in): draw::Motion
    pub motion: crate::draw::Motion,
    /// what's held under the pointer (a button gives a little)
    pub pressed: Option<Hit>,
    /// a number's track being dragged: its row
    pub slide: Option<usize>,
    /// where each number's track is (row: its left edge and width), for dragging it
    slide_geo: std::collections::HashMap<usize, (f32, f32)>,
    /// a switch held: its row, where the press was, whether it was on, how far over its knob is
    /// now (0 off … 1 on), and whether it's been dragged (else it's a click, let go)
    pub tdrag: Option<(usize, f32, bool, f32, bool)>,
    /// where each switch is (row: its left edge), for grabbing it
    tog_geo: std::collections::HashMap<usize, f32>,
    /// counts the pages shown (a page's rows arrive anew each time), and which way the last one
    /// came from in the list (1: from above), and whether rows are still rising
    pgen: usize,
    page_dir: f32,
    rising: bool,
    popup_drawn: Option<usize>,
    res_gen: usize,
    /// the bar's modules being arranged: the one dragged, the zones as last drawn (barpage.rs)
    pub zdrag: Option<crate::barpage::ZDrag>,
    /// how far down the Dock page's module editor its zones start (its words are above them)
    pub dock_top: f32,
    /// a colour picker open, the part held (1 square, 2 hue, 3 opacity), its buttons' places, its card's room
    pub cpick: Option<crate::cpick::CPick>,
    /// the colours its card offers, as shown
    pub cp_presets: Vec<String>,
    /// each colour button's colour as a code, as drawn (a named one's as it shows: the picker opens at it)
    pub cp_shown: std::collections::HashMap<usize, String>,
    /// the whole theme's adjustment held: which, its value as it's dragged, its track (x, w, most)
    pub adrag: Option<(&'static str, f32, f32, f32, f32)>,
    pub cdrag: Option<u8>,
    pub cp_rects: std::collections::HashMap<usize, (f32, f32, f32, f32)>,
    pub cp_bounds: (f32, f32, f32, f32),
    pub zgeo: Vec<crate::barpage::ZBox>,
    /// the window's background as last drawn (what it was drawn for, its picture)
    pub chrome: Option<(String, Vec<u8>)>,
    /// the page beside the list as last drawn at rest (what it was drawn on, its pixels, what can
    /// be pressed on it): while you type in the search only the list is drawn, not the whole page
    /// again for each of its frames (the Workspaces page took 33 ms each). Forgotten by any draw
    /// that isn't the search's own (main.rs, draw_settings)
    pub page_kept: Option<(String, Vec<u8>, Vec<(f32, f32, f32, f32, Hit)>)>,
    /// the page alone, in this box (left, top, width, bottom) of another menu's: no window of its
    /// own, no list of sections, no banner (the control center's Gaming tab)
    pub guest: Option<(f32, f32, f32, f32)>,
}

pub fn load() -> Value { (*crate::settings::current()).clone() }
/// the settings as you set them (game mode's stripping left out): what Settings shows
pub fn load_raw() -> Value { (*crate::settings::raw()).clone() }

impl Prefs {
    /// open at a page (a tab id: "idle", "nightlight"…, or a category's id); "" the first
    /// where the list of sections wants to be: each section open or not, the highlight's section and slot
    fn side_want(&self) -> (Vec<f32>, Option<(usize, f32)>) {
        let cats = cats_now();
        let open = cats.iter().enumerate().map(|(ci, c)| if self.open_cat == Some(ci) && c.tabs.len() > 1 { 1.0 } else { 0.0 }).collect();
        let at = cats.iter().enumerate().find_map(|(ci, c)| if c.tabs.len() > 1 { c.tabs.iter().position(|t| t.0 == self.tab).map(|i| (ci, i as f32 * 36.0)) } else { None });
        (open, at)
    }

    /// whether the list is on its way somewhere (it's drawn each frame then, no fade over it)
    pub fn side_pending(&self) -> bool {
        if !self.side.started { return false; }
        let (open, at) = self.side_want();
        self.side.open.len() != open.len() || self.side.open.iter().zip(&open).any(|(t, w)| t.goal() != *w || t.moving())
            || match (&self.side.glide, at) { (Some((c, h, t)), Some((wc, w))) => *c != wc || h.goal() != w || h.moving() || t.moving(), (None, None) => false, _ => true }
    }

    /// the list sent where it wants to be, on the shell's curves and lengths over the animation
    /// speed (at once the first time, and with animations off)
    fn side_step(&mut self) {
        use crate::draw::{Tween, OUT_CUBIC, SPRING, STANDARD};
        let (open, at) = self.side_want();
        let speed = crate::draw::anim_speed();
        if !self.side.started || self.side.open.len() != open.len() || speed <= 0.0 {
            self.side.open = open.iter().map(|w| Tween::at(*w)).collect();
            self.side.glide = at.map(|(c, y)| (c, Tween::at(y), Tween::at(y)));
            self.side.started = true;
            self.side.moving = false;
            return;
        }
        for (t, w) in self.side.open.iter_mut().zip(&open) { t.go(*w, 0.38 / speed, STANDARD); }
        // (the highlight: into another section, it's there)
        self.side.glide = match (self.side.glide.take(), at) {
            (Some((c, mut h, mut t)), Some((wc, w))) if c == wc => { h.go(w, 0.26 / speed, OUT_CUBIC); t.go(w, 0.52 / speed, SPRING); Some((c, h, t)) }
            (_, Some((wc, w))) => Some((wc, Tween::at(w), Tween::at(w))),
            (_, None) => None,
        };
        self.side.moving = self.side.open.iter().any(|t| t.moving()) || self.side.glide.as_ref().is_some_and(|g| g.1.moving() || g.2.moving());
    }

    pub fn new(at: &str) -> Prefs {
        // (Extras' apps were a tab each: those names open their page now)
        let at = match at { "strata" | "vessel" => "ownapps", a => a };
        DISPLAY_SHOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        // (the font lists and the terminal's settings, asked for behind: fc-list three times and
        // terminal.py held the Terminal page's first picture for 60 ms, Appearance's for 10)
        #[cfg(not(test))]
        { static ASKED: std::sync::Once = std::sync::Once::new(); ASKED.call_once(|| { std::thread::spawn(|| { crate::term::warm(); dyn_opts("fonts-term"); dyn_opts("fonts"); }); }); }
        let cats = cats_now();
        let tab = place(at).map(|(_, t)| t.0).or_else(|| cats.iter().find(|c| c.id == at).map(|c| c.tabs[0].0)).unwrap_or(cats[0].tabs[0].0);
        let open_cat = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == tab));
        let mut p = Prefs { folds: Default::default(), row_turn: (0.0, None), nav: false, says: Vec::new(), card_rows: [2, 1, 0], look_was: None, cross_h: 0.0, kb: None, in_view: Vec::new(), res_show: None, more_tabs: false, res_scroll: 0.0, max_res: 0.0, res_glide: Default::default(), isl: Default::default(), rail_at: None, rail_cat: None, rec_from: None, rec_held: [false; 4], pending_scroll: false, found: None, side: SideAnim::default(), tab, open_cat, scroll: 0.0, side_scroll: 0.0, glide: Default::default(), side_glide: Default::default(), max_scroll: 0.0, max_side: 0.0, v: load(), hover: None, editing: None, recording: None, reveal: None, bind_msg: None, arr: Arr::default(), popup: None, popup_top: 0, pop_shown: POP_ROWS, pop_track: [0.0; 3], pop_bar: None, pop_q: String::new(), query: String::new(), searching: false, niri: Default::default(), rows: Vec::new(), results: Vec::new(), motion: Default::default(), pressed: None, slide: None, slide_geo: Default::default(), tdrag: None, tog_geo: Default::default(), pgen: 0, page_dir: 1.0, rising: true, popup_drawn: None, res_gen: 0, zdrag: None, dock_top: 0.0, cp_shown: Default::default(), cp_presets: Vec::new(), cpick: None, adrag: None, cdrag: None, cp_rects: Default::default(), cp_bounds: (0.0, 0.0, 0.0, 0.0), zgeo: Vec::new(), chrome: None, page_kept: None, guest: None };
        p.refresh();
        p
    }

    pub fn file(&self) -> &'static str { place(self.tab).map(|(_, t)| t.2).unwrap_or("") }

    /// the settings read again (after a write, or from elsewhere)
    /// what's shown isn't what's set any more
    pub fn behind(&self) -> bool { let now = load_raw(); ["theme", "bar", "dock", "widgets", "wallpaper", "profile", "windows", "lock", "menus"].iter().any(|k| now[*k] != self.v[*k]) }
    /// its rows made again from the settings it has (tests change those by hand)
    #[cfg(test)]
    pub fn again(&mut self) { self.rows = rows_of(&self.v, &self.niri, self.file()); }
    /// the same as a switch pressed has them made again: they fold
    #[cfg(test)]
    pub fn switched(&mut self) { let new = rows_of(&self.v, &self.niri, self.file()); let old = std::mem::take(&mut self.rows); self.rows = self.folds.turn(&old, new, (self.tab, self.pgen)); }
    pub fn refresh(&mut self) { self.refresh_with(false) }
    /// `listed`: only because the page's own list came in (it isn't asked for again)
    pub fn refresh_with(&mut self, listed: bool) {
        let at = std::time::Instant::now();
        let _prof = crate::prof::on().then(|| crate::prof::Span::new("settings_page"));
        self.refresh_now(listed);
        // (a page that asks other programs before it shows: the log says which)
        if at.elapsed().as_millis() >= 40 { eprintln!("slow: settings page {} {} ms", self.file(), at.elapsed().as_millis()); }
    }
    /// how far a row has come up into its place, the page just opened. One that comes under a switch,
    /// or into view because of that, is simply there: it unfolds, it doesn't fade in on top of that
    fn rise(&mut self, i: usize, rid: u64, delay: f32, ms: f32) -> f32 {
        if self.folds.moving() || self.folds.came(i) { self.motion.there(rid, 1.0); }
        self.motion.arrive(rid, 0.0, 1.0, delay, ms, crate::draw::OUT_CUBIC)
    }
    fn refresh_now(&mut self, listed: bool) {
        self.v = load_raw();
        if self.file() == "Terminal" { if self.slide.is_none() { crate::term::load(); } crate::term::fill(&mut self.v); }
        // (a slider being dragged: Monolith's own settings alone, read again at each step. The
        // rest below asks the compositor for its config through a script (python, hyprctl: a
        // tenth of a second) and the page's other lists: at every step of a drag that held the
        // shell up for seconds, and the whole desktop with it. Nothing else changes under a drag;
        // a compositor's setting being dragged is shown from what was just set, niri_shown)
        if self.slide.is_some() {
            self.rows = rows_of(&self.v, &self.niri, self.file());
            self.find();
            return;
        }
        crate::prof::mark("read");
        EXPERIMENTAL.store(self.v["experimental"]["enabled"].as_bool() == Some(true), std::sync::atomic::Ordering::Relaxed);
        // (the page you're on went away with Experimental features: to the section's first)
        if place(self.tab).is_none() { self.tab = cats_now().iter().find(|c| c.id == "desktop").map_or("general", |c| c.tabs[0].0); }
        // (niri's config: read for a page that has rows of it)
        let all: Vec<&'static Row> = crate::prefs_data::ROWS.iter().chain(CUSTOM.iter()).filter(|r| r.page == self.file()).collect();
        let mut all = all;
        if matches!(self.file(), "Keybinds" | "Clips") && !listed { crate::keyspage::load(self.tab); }
        if self.file() == "Software" && !listed { crate::pages::software_load(); }
        if self.file() == "Fastfetch" && !listed { crate::pages::ff_load(); }
        if self.file() == "Workspaces" { workspaces_load(); }
        if self.file() == "Display" && !self.arr.dirty { self.arr.load(); }
        if self.file() == "Display" { underscan_load(self.arr.screens.iter().any(|s| s.0.starts_with("HDMI")) || DISPLAY_PICK.lock().is_ok_and(|p| p.starts_with("HDMI")) || outputs().as_object().is_some_and(|m| m.keys().any(|n| n.starts_with("HDMI")))); }
        if (self.file() == "Display") != DISPLAY_SHOWN.swap(self.file() == "Display", std::sync::atomic::Ordering::Relaxed) && self.file() == "Display" { crate::bright::ask(crate::bright::Ask::Look); }
        crate::prof::mark("lists");
        all.extend(dyn_rows(self.file()));
        let specs = niri_specs(&all);
        crate::prof::mark("dyn");
        if self.file() == "DefaultApps" && !listed { defapps_load(); }
        // (for every page with a choice of screens: read for Lock & login alone, the others' lists
        // opened empty)
        if all.iter().any(|r| matches!(r.ctl, Ctl::DynChoice("screens"))) {
            let names: Vec<String> = Some(outputs())
                .and_then(|v| v.as_object().map(|m| { let mut k: Vec<String> = m.keys().cloned().collect(); k.sort(); k })).unwrap_or_default();
            // (none picked: the password box is on every screen, the overlay and the keys on the one
            // in use, a clip is of the main one)
            let none = match self.file() { "LockScreen" => "Every screen", "Clips" => "The first one", _ => "The one in use" };
            let mut opts = vec![(String::new(), none.to_string())];
            opts.extend(names.into_iter().map(|n| (n.clone(), n)));
            defapps().insert("screens".into(), (String::new(), intern_opts(opts)));
        }
        // (Appearance asked themes.py and gsettings for the icon packs here, 45 ms at every click on
        // the page, for a list no row shows any more: the packs' cards have their own, pages::themes_load)
        // (the profiles there are, as a list to pick from)
        if self.file() == "Profiles" {
            let names: Vec<(String, String)> = crate::profiles::list().into_iter().map(|(n, _)| (n.clone(), n)).collect();
            let names = if names.is_empty() { vec![(String::new(), "None saved yet".to_string())] } else { names };
            let cur = get(&self.v, "profile.current").as_str().unwrap_or("").to_string();
            defapps().insert("profiles".into(), (cur, intern_opts(names)));
        }
        crate::prof::mark("before");
        self.niri = niri_read(&specs);
        crate::prof::mark("wm");
        let new = rows_of(&self.v, &self.niri, self.file());
        // (a list that came in by itself is just there)
        self.rows = if listed { new } else { let old = std::mem::take(&mut self.rows); self.folds.turn(&old, new, (self.tab, self.pgen)) };
        crate::prof::mark("rows");
        self.find();
        crate::prof::mark("find");
    }

    /// the search's results for what's typed (alone while typing: the whole refresh read the page's
    /// files and niri's config again at every key, and the letters came late)
    fn find(&mut self) {
        self.res_scroll = 0.0;
        self.results = Prefs::looked_up(&self.query);
    }
    /// the settings and pages found for these words: page, the setting's name, where it is
    pub fn looked_up(q: &str) -> Vec<(&'static str, &'static str, String)> {
        let q = plain(q.trim());
        if q.is_empty() { Vec::new() } else {
            // (ranked: a page whose name matches, then settings whose title starts with the words,
            // has a word starting so, or contains them; a description only as a last resort, a few
            // at most and only when the titles found little: "dock" listed every setting that
            // mentions the dock somewhere in its help)
            let words: Vec<&str> = q.split_whitespace().collect();
            let lower = plain;
            let starts_word = |t: &str, w: &str| t.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w));
            // (and run together: "popup" finds "pop-up", "rightclick" "Right-click menu")
            let compact = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
            let q_compact = compact(&q);
            let title_one = |t: &str| -> Option<u8> {
                let t = lower(t);
                if !words.iter().all(|w| t.contains(w)) { return (q_compact.chars().count() >= 4 && compact(&t).contains(&q_compact)).then_some(3); }
                Some(if t.starts_with(&q) { 1 } else if words.iter().all(|w| starts_word(&t, w)) { 2 } else { 3 })
            };
            // (by the name it has on the screen, and by its English one)
            let title_tier = |t: &str| -> Option<u8> { let own = crate::i18n::tr(t); let a = title_one(own); if own == t { a } else { a.into_iter().chain(title_one(t)).min() } };
            let desc_one = |d: &str| { let d = lower(d); words.iter().all(|w| starts_word(&d, w)) };
            let desc_hit = |d: &str| desc_one(crate::i18n::tr(d)) || desc_one(d);
            let v = crate::settings::current();
            let none = serde_json::Map::new();
            let mut out: Vec<(u8, &'static str, &'static str, String)> = Vec::new();
            for c in cats_now() { for t in c.tabs {
                let tier = title_tier(t.1).or_else(|| title_tier(c.title).map(|x| x + 1));
                if let Some(tier) = tier { out.push((0.max(tier.saturating_sub(1)), t.0, t.1, c.title.to_string())); }
            } }
            let pages: Vec<&str> = out.iter().map(|o| o.1).collect();
            let rows = crate::prefs_data::INDEX.iter().map(|(p, t, d)| (*p, *t, *d)).chain(CUSTOM.iter().map(|r| (r.page, r.title, r.desc)));
            let mut by_desc: Vec<(u8, &'static str, &'static str, String)> = Vec::new();
            for (page, title, desc) in rows {
                let Some((c, t)) = cats_now().iter().find_map(|c| c.tabs.iter().find(|t| t.2 == page).map(|t| (c, t))) else { continue };
                if out.iter().any(|o| o.2 == title && o.1 == t.0) || by_desc.iter().any(|o| o.2 == title && o.1 == t.0) { continue; }
                let mut place = if c.title == t.1 { crate::i18n::tr(c.title).to_string() } else { format!("{} › {}", crate::i18n::tr(c.title), crate::i18n::tr(t.1)) };
                // (only there with another setting of its page on, or on another desktop: said, so nobody
                // looks for it in vain)
                let me = || crate::prefs_data::ROWS.iter().chain(CUSTOM.iter()).filter(|r| r.page == page && r.title == title);
                if me().next().is_some() && !me().any(|r| shown(&v, &none, &r.show)) {
                    if me().all(|r| goes_with(&r.show)) { place = format!("{place} · {}", crate::i18n::tr("goes with another setting there")); }
                    else if me().all(|r| matches!(r.show, Show::When(_))) { place = format!("{place} · {}", crate::i18n::tr("not on its page right now")); }
                }
                if let Some(tier) = title_tier(title) { out.push((tier + 1, t.0, title, place)); }
                // (its page already listed: going there shows it)
                else if !pages.contains(&t.0) && desc_hit(desc) { by_desc.push((9, t.0, title, place)); }
            }
            out.sort_by_key(|o| o.0);
            if out.len() < 3 { out.extend(by_desc.into_iter().take(3)); }
            out.truncate(24);
            out.into_iter().map(|(_, a, b, c)| (a, b, c)).collect()
        }
    }

    /// a search result: its page, scrolled to the setting itself (it opened at the top, and a
    /// setting further down looked as if it wasn't there)
    pub fn go_to(&mut self, tab: &'static str, title: &'static str) {
        self.go(tab);
        if self.rows.iter().any(|r| r.title == title) { self.found = Some((title, std::time::Instant::now(), 0.0)); }
    }

    /// the bar's page at its modules' settings (a module on the dock clicked)
    pub fn go_module(&mut self) { self.go_to("bar", "Module settings"); }

    /// the page as another one of its own (an app picked in App icons, or back from it): it comes in
    /// as a page does, `dir` 1 from below, -1 from above, `scroll` down it
    pub fn turn(&mut self, dir: f32, scroll: f32) {
        self.page_dir = dir;
        self.pgen += 1;
        self.rising = true;
        self.editing = None;
        self.popup = None;
        self.scroll = scroll;
        self.pending_scroll = scroll > 0.0;
        self.refresh_with(true);
    }

    fn go(&mut self, tab: &'static str) {
        self.found = None;
        if tab != self.tab {
            // (your location hidden at once as the page is left)
            crate::pages::place_hide();
            // (which way it came from in the list: the new page slides in from there)
            let order: Vec<&str> = cats_now().iter().flat_map(|c| c.tabs.iter().map(|t| t.0)).collect();
            let at = |t: &str| order.iter().position(|x| *x == t).unwrap_or(0);
            self.page_dir = if at(tab) >= at(self.tab) { 1.0 } else { -1.0 };
            self.pgen += 1;
            self.rising = true;
        }
        self.tab = tab;
        self.open_cat = cats_now().iter().position(|c| c.tabs.iter().any(|t| t.0 == tab));
        self.scroll = 0.0;
        self.editing = None;
        self.recording = None;
        self.bind_msg = None;
        self.popup = None;
        self.slide = None;
        // (what was looked for on Keyboard shortcuts, or a new one never given its keys: not kept)
        if self.file() == "Keybinds" { crate::keyspage::fresh(); }
        // (App icons begins with the apps again)
        crate::appicons::fresh();
        self.refresh();
    }

    /// a number's track dragged to `x` (the window's): its value there
    /// the sliders showing now, a line (the test session's: where each is, its range, its value)
    pub fn debug_sliders(&self, hits: &[(f32, f32, f32, f32, Hit)]) -> String {
        let mut out = String::new();
        for h in hits {
            let Hit::Slide(i) = h.4 else { continue };
            let (Some(r), Some((tx, tw))) = (self.rows.get(i), self.slide_geo.get(&i)) else { continue };
            let Ctl::Number { from, to, step, scale, .. } = r.ctl else { continue };
            let end = crate::pages::slide_end(r.key).or_else(|| crate::prefs_order::slide(r.page, r.title)).unwrap_or(to);
            let cur = value(&self.v, &self.niri, r).as_f64().map(|v| v / scale);
            out.push_str(&format!("{}\t{}\t{tx:.1}\t{:.1}\t{tw:.1}\t{from}\t{end}\t{step}\t{scale}\t{cur:?};;", r.page, r.key, h.1 + h.3 / 2.0));
        }
        out
    }

    /// a press on a switch itself (not its row): held, its knob follows the pointer. True: taken
    pub fn tog_grab(&mut self, i: usize, x: f32) -> bool {
        let (Some(r), Some(cx)) = (self.rows.get(i).copied(), self.tog_geo.get(&i).copied()) else { return false };
        if !matches!(r.ctl, Ctl::Toggle) || x < cx - 6.0 || x > cx + 58.0 { return false; }
        let on = value(&self.v, &self.niri, r).as_bool().unwrap_or(false);
        self.tdrag = Some((i, x, on, on as u8 as f32, false));
        true
    }
    /// the held switch's knob, where the pointer has taken it (its travel: 24 px)
    pub fn tog_move(&mut self, x: f32) -> bool {
        let Some((i, x0, on, _, moved)) = self.tdrag else { return false };
        let dx = x - x0;
        let f = ((on as u8 as f32) + dx / 24.0).clamp(0.0, 1.0);
        // (a click's own wobble isn't a drag: a sensitive mouse moves a few pixels as it's clicked,
        // and the switch then did nothing. Under 10 of the knob's 24 px it's still a click)
        self.tdrag = Some((i, x0, on, f, moved || dx.abs() > 10.0));
        true
    }
    /// the switch let go: dragged, it's on if its knob is past the middle; not dragged, a click
    pub fn tog_release(&mut self) -> Do {
        let Some((i, _, on, f, moved)) = self.tdrag.take() else { return Do::Nothing };
        if !moved { return self.press(Hit::Row(i)); }
        let now = f > 0.5;
        if now == on { return Do::Nothing; }
        match self.rows.get(i).copied() { Some(r) => Do::Write(r.key, now.into()), None => Do::Nothing }
    }

    pub fn slide_to(&mut self, i: usize, x: f32) -> Do {
        let (Some(r), Some((tx, tw))) = (self.rows.get(i).copied(), self.slide_geo.get(&i).copied()) else { return Do::Nothing };
        let Ctl::Number { from, to, step, scale, .. } = r.ctl else { return Do::Nothing };
        let f = ((x - tx) / tw.max(1.0)).clamp(0.0, 1.0) as f64;
        let end = crate::pages::slide_end(r.key).or_else(|| crate::prefs_order::slide(r.page, r.title)).unwrap_or(to);
        let v = (((from + f * (end - from) - from) / step).round() * step + from).clamp(from, to);
        let cur = value(&self.v, &self.niri, r).as_f64().unwrap_or(from * scale) / scale;
        if (v - cur).abs() < 1e-9 { return Do::Nothing; }
        Do::Write(r.key, num((v * scale * 1e6).round() / 1e6))
    }

    /// a click on `hit`
    pub fn press(&mut self, hit: Hit) -> Do {
        // (a profile's picture, seen large and closed again)
        if crate::profshot::press(&hit) { return Do::Nothing; }
        // (a colour picker: its button opens or closes it, its parts change the colour, a press
        // anywhere else closes it)
        if hit.row().is_some() { self.nav = false; }
        match &hit {
            Hit::Set("ovr:open", _) => return Do::Nothing,
            Hit::CpOpen(i) => {
                if self.cpick.as_ref().is_some_and(|c| c.row == *i) { self.cpick = None; return Do::Nothing; }
                let Some(r) = self.rows.get(*i).copied() else { return Do::Nothing };
                let Some((key, _, alpha)) = crate::pages::colour_slot(r.key) else { return Do::Nothing };
                let cur = self.cp_shown.get(i).cloned().unwrap_or_else(|| value(&self.v, &self.niri, &Row { key, ..*r }).as_str().unwrap_or("").to_string());
                let at = self.cp_rects.get(i).copied().unwrap_or((0.0, 0.0, 120.0, 36.0));
                self.cpick = Some(crate::cpick::CPick::new(key, *i, if cur.is_empty() { "#ffffff" } else { &cur }, alpha, at));
                self.popup = None;
                return Do::Nothing;
            }
            // (the code's box: what's typed starts as the colour's code once. Each press in it put
            // the code back, and a half-typed one was gone on placing the caret (#981))
            Hit::CpPart(4) => { if let Some(c) = &mut self.cpick { if c.typing.is_none() { c.typing = Some(c.code()); } } return Do::Nothing; }
            Hit::CpPart(_) => return Do::Nothing,
            _ => { self.cpick = None; }
        }
        // (keys being recorded, a press anywhere but on that row: no longer recording. Left on, what
        // was typed in a box next went into the shortcut)
        if let Some(j) = self.recording {
            if !matches!(hit, Hit::Row(k) | Hit::Open(k) | Hit::Over(k) | Hit::Replace(k) | Hit::KeyAdd(k) | Hit::KeySet(k, _) | Hit::FieldGo(k) if k == j) { self.recording = None; }
        }
        // (one of the places found, picked while typing the city: that's the place, and what was
        // typed goes; looked up again, the pick was lost)
        if matches!(hit, Hit::Set("weather:pick" | "bind:pick", _)) { self.editing = None; }
        // (anywhere else than its list: the list closes; a text box loses its focus, kept)
        let commit = self.commit_field(&hit);
        // (its own row pressed again closes it too: what was open is remembered for that)
        let was_open = self.popup;
        if !matches!(hit, Hit::Pick(_)) { self.popup = None; }
        if !matches!(hit, Hit::Set("style:apart" | "theme.style", _)) { crate::pages::style_apart(None); }
        if !matches!(hit, Hit::Search) && self.searching && !matches!(hit, Hit::Result(_)) && !(matches!(hit, Hit::Set("noop", "")) && crate::prefrail::on(self)) { self.searching = false; }
        if !matches!(hit, Hit::MoreTabs) { self.more_tabs = false; }
        if let Some(d) = commit { return d; }
        // (the box being typed in pressed again: only its caret moves (typed::press_at). It was opened
        // anew with what's kept in the settings: what had been typed was gone)
        if let Some((j, _)) = &self.editing {
            let field = |k: usize| self.rows.get(k).is_some_and(|r| matches!(r.ctl, Ctl::Field { .. } | Ctl::FieldBtn { .. }));
            if matches!(hit, Hit::Field(k) | Hit::NumEdit(k) if k == *j) || matches!(hit, Hit::Row(k) if k == *j && field(k)) { return Do::Nothing; }
        }
        match hit {
            Hit::Close => Do::Close,
            Hit::MoreTabs => { self.more_tabs = !self.more_tabs; Do::Nothing }
            // (a section: its first page, as the shell's list did)
            Hit::Cat(i) => {
                let c = &cats_now()[i];
                if !c.tabs.iter().any(|t| t.0 == self.tab) { self.go(c.tabs[0].0); }
                Do::Nothing
            }
            Hit::Me | Hit::Set("rail:me", _) => { self.go("general"); Do::Nothing }
            Hit::FindClear => { self.query.clear(); self.searching = true; self.res_gen += 1; self.find(); Do::Nothing }
            Hit::Revert(i) => { self.rec_from = None; self.rows.get(i).map_or(Do::Nothing, |r| if r.title == "The shell's look" { Do::Act("look.revert") } else if r.key == "menu:anim" { Do::Unset("theme.menuAnim") } else { Do::Unset(r.key) }) }
            Hit::NumEdit(i) => {
                if let Some(r) = self.rows.get(i).copied() {
                    if let Ctl::Number { from, scale, step, .. } = r.ctl {
                        let cur = value(&self.v, &self.niri, r).as_f64().unwrap_or(from * scale) / scale;
                        // (the bare number: what's typed over)
                        let t = number_text(cur, "", "", step, f64::MIN);
                        self.editing = Some((i, if matches!(r.ctl, Ctl::Number { unit: "%", step, .. } if step < 1.0) { format!("{}", (cur * 100.0).round()) } else { t }));
                    }
                }
                Do::Nothing
            }
            Hit::Slide(_) | Hit::Over(_) | Hit::Chip(..) | Hit::CpOpen(_) | Hit::CpPart(_) | Hit::PopBar => Do::Nothing,
            Hit::Set(k, id) if k.starts_with("tray:") => crate::barpage::tray_pick(self, k, id),
            Hit::Set("act", act) => Do::Act(act),
            Hit::Set("noop", _) => Do::Nothing,
            Hit::Set("ovr:open" | "adj:track", _) => Do::Nothing,
            Hit::Set("apps:only", v) => { crate::pages::APPS_HIDDEN.store(v == "1", std::sync::atomic::Ordering::Relaxed); Do::Nothing }
            // (a workspace style's tile: Letters and Roman numerals are a style and its labels)
            Hit::Set("ws:tile", t) => {
                let (style, labels) = crate::barpage::ws_tile_parts(t);
                if let Some(l) = labels { crate::settings::write("bar.ws.labels", l.into()); }
                Do::Write("bar.workspaces", style.into())
            }
            // (a style's card with several looks: it comes apart to pick one)
            Hit::Set("style:apart", id) => { crate::pages::style_apart(Some(id)); Do::Nothing }
            // (one of them picked, and they go together again; "cyberpunk:yellow": a style and its colours)
            Hit::Set("theme.style", v) => {
                let apart = crate::pages::is_piece(v);
                crate::pages::style_apart(None);
                let (id, set) = v.split_once(':').map_or((v, None), |(a, b)| (a, Some(b)));
                // (picked by its colours, so those are what it gets: with a colour theme on, or the
                // wallpaper's, the piece pressed changed next to nothing)
                if apart && !self.v["theme"]["palette"].as_str().unwrap_or("").is_empty() { crate::settings::unset("theme.palette"); }
                if let Some(set) = set { crate::settings::write("theme.cyber.colours", set.into()); }
                Do::Write("theme.style", id.into())
            }
            Hit::Set(key, value) => Do::Write(key, value.into()),
            // (the button after a text box: what's typed is taken, as Enter does; commit_field did it)
            // (find by pressing the keys; or what's looked for taken out)
            Hit::FieldGo(i) if self.rows.get(i).is_some_and(|r| r.key == "keys:find") => {
                let was = self.recording == Some(i);
                let had = crate::keyspage::FIND.lock().is_ok_and(|mut f| { let had = !f.is_empty(); f.clear(); had });
                self.editing = None; self.bind_msg = None; self.rec_from = None; self.rec_held = [false; 4];
                self.recording = if had || was { None } else { Some(i) };
                self.rows = rows_of(&self.v, &self.niri, self.file());
                Do::Nothing
            }
            Hit::FieldGo(i) => match self.rows.get(i).map(|r| r.key) { Some("weather:city") => Do::Act("location.ip"), Some("startup:find") => Do::Act("su.all"), Some("bind-cmd") => Do::Act("bind.allapps"), _ => Do::Nothing },
            Hit::Btn(i, k) => match self.rows.get(i).map(|r| r.ctl) { Some(Ctl::Buttons(list)) => list.get(k).map_or(Do::Nothing, |b| Do::Act(b.act)), _ => Do::Nothing },
            Hit::Tab(t) => { self.go(t); Do::Nothing }
            Hit::Row(i) | Hit::Open(i) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                match r.ctl {
                    Ctl::Toggle => { let on = value(&self.v, &self.niri, r).as_bool().unwrap_or(false); Do::Write(r.key, (!on).into()) }
                    Ctl::Gallery(_) if !matches!(hit, Hit::Open(_)) => Do::Nothing,
                    // (a gallery is a list too where it's one line: the Terminal look)
                    Ctl::Choice(_) | Ctl::DynChoice(_) | Ctl::Gallery(_) => {
                        // (a long list opens at the one picked)
                        let cur = value(&self.v, &self.niri, r);
                        let at = opts_of(&r.ctl).and_then(|o| o.iter().position(|x| matches(&cur, &x.0))).unwrap_or(0);
                        self.pop_q.clear();
                        self.popup = if was_open == Some(i) { None } else { self.popup_top = at.saturating_sub(3); Some(i) };
                        Do::Nothing
                    }
                    Ctl::Field { .. } | Ctl::FieldBtn { .. } => { self.editing = Some((i, value(&self.v, &self.niri, r).as_str().unwrap_or("").to_string())); Do::Nothing }
                    Ctl::Head | Ctl::Buttons(_) | Ctl::Custom(_) => Do::Nothing,
                    Ctl::Button { .. } => return self.press(Hit::Act(i)),
                    Ctl::Keybind => { self.bind_msg = None; self.recording = if self.recording == Some(i) { None } else { Some(i) }; Do::Nothing }
                    // (its keys recorded: pressed again, it stops)
                    Ctl::Keys => { if self.recording == Some(i) && matches!(hit, Hit::Open(_)) { self.rec_stop(); } Do::Nothing }
                    Ctl::Number { .. } | Ctl::Info | Ctl::Arrange | Ctl::Multi(_) => Do::Nothing,
                }
            }
            Hit::Less(i) | Hit::More(i) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                let Ctl::Number { from, to, step, scale, .. } = r.ctl else { return Do::Nothing };
                let cur = value(&self.v, &self.niri, r).as_f64().unwrap_or(from * scale) / scale;
                let next = if matches!(hit, Hit::More(_)) { cur + step } else { cur - step };
                let next = ((next / step).round() * step).clamp(from, to);
                Do::Write(r.key, num((next * scale * 1e6).round() / 1e6))
            }
            Hit::Opt(i, k) => self.choose(i, k),
            Hit::Pick(k) => match self.popup.take() { Some(i) => self.choose(i, k), None => Do::Nothing },
            Hit::Field(i) => { if let Some(r) = self.rows.get(i) { self.editing = Some((i, value(&self.v, &self.niri, r).as_str().unwrap_or("").to_string())); } Do::Nothing }
            Hit::Act(i) => match self.rows.get(i).map(|r| r.ctl) {
                // ("go:<page>": another page of Settings)
                Some(Ctl::Button { act, .. }) if act.starts_with("go:") => {
                    let t = &act[3..];
                    if let Some((_, tab)) = place(t) { self.open_cat = cats_now().iter().position(|c| c.tabs.iter().any(|x| x.0 == tab.0)); self.go(tab.0); }
                    Do::Nothing
                }
                Some(Ctl::Button { act, .. }) => Do::Act(act),
                _ => Do::Nothing,
            },
            Hit::Screen(_) => Do::Nothing,
            Hit::Multi(i, k) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                let Ctl::Multi(src) = r.ctl else { return Do::Nothing };
                let Some((id, _)) = multi_opts(src).into_iter().nth(k) else { return Do::Nothing };
                Do::Write(r.key, multi_toggle(&self.v, r.key, &id))
            }
            Hit::ArrUndo => { self.arr.load(); Do::Nothing }
            Hit::ArrApply => {
                let l: Vec<Value> = self.arr.screens.iter().map(|s| serde_json::json!({ "name": s.0, "x": s.1.round() as i64, "y": s.2.round() as i64 })).collect();
                self.arr.dirty = false;
                Do::Write("arrange", Value::Array(l))
            }
            // (a set of its keys: others pressed in its place; one set in another file: said)
            Hit::KeySet(i, k) => {
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                let g = crate::keyspage::group(r.key).unwrap_or_default();
                self.bind_msg = None;
                if g["keys"][k]["fixed"].as_str().is_some_and(|f| !f.is_empty()) {
                    self.recording = None;
                    self.bind_msg = Some((i, String::new(), crate::i18n::tr("Those keys aren't in Monolith's shortcuts: they're changed where they're set").to_string(), false));
                } else { self.rec_from = g["keys"][k]["key"].as_str().map(String::from); self.rec_held = [false; 4]; self.recording = Some(i); }
                Do::Nothing
            }
            Hit::KeyAdd(i) => { self.bind_msg = None; self.rec_from = None; self.rec_held = [false; 4]; self.recording = Some(i); Do::Nothing }
            Hit::KeyDrop(i, k) => {
                self.recording = None; self.bind_msg = None;
                let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
                crate::keyspage::group(r.key).and_then(|g| g["keys"][k]["key"].as_str().map(|k| Do::Write(r.key, serde_json::json!({ "drop": k })))).unwrap_or(Do::Nothing)
            }
            // (the keys another shortcut has: it gives them up. No keys said: its own were being put back)
            Hit::Replace(i) => match { self.recording = None; self.bind_msg.take() } {
                Some((j, keys, _, true)) if j == i => self.rows.get(i).map_or(Do::Nothing, |r| Do::Write(r.key, if keys.is_empty() { serde_json::json!({ "restore": true, "replace": true }) } else { serde_json::json!({ "keys": keys, "from": self.rec_from, "replace": true }) })),
                _ => Do::Nothing,
            },
            Hit::Search => {
                // (the caret where it was clicked, a word or all of it: put there already, typed::press_at)
                self.searching = true; Do::Nothing
            }
            Hit::Result(i) => {
                if let Some((t, title, _)) = self.results.get(i).cloned() { self.go_to(t, title); }
                // (its list hangs over the page: gone, so what was found is seen)
                if crate::prefrail::on(self) { self.searching = false; }
                Do::Nothing
            }
        }
    }

    /// a row's choice now, how many it has; a switch's side
    pub fn pop_now(&self, i: usize) -> Option<usize> {
        let r = self.rows.get(i)?;
        let cur = value(&self.v, &self.niri, r);
        opts_of(&r.ctl)?.iter().position(|x| matches(&cur, &x.0))
    }
    pub fn pop_list_all(&self, i: usize) -> usize { self.rows.get(i).and_then(|r| opts_of(&r.ctl)).map_or(0, |o| o.len()) }
    pub fn is_on(&self, i: usize) -> bool { self.rows.get(i).is_some_and(|r| value(&self.v, &self.niri, r).as_bool() == Some(true)) }
    pub fn slide_at(&mut self, i: usize, x: f32, w: f32) { self.slide_geo.insert(i, (x, w)); }
    /// the page moved by `k` of what's seen of it
    pub fn scroll_keys(&mut self, k: f32) {
        self.glide.to = self.scroll;
        self.glide.by(k * (H as f32 - 200.0), true, 0.0, self.max_scroll);
        self.scroll = self.glide.to;
        self.kb = None;
        self.hover = None;
    }
    pub fn first_in_view(&self, of: &[usize]) -> Option<usize> { self.in_view.iter().copied().find(|i| of.contains(i)) }

    pub fn choose(&mut self, i: usize, k: usize) -> Do {
        self.popup = None;
        let Some(r) = self.rows.get(i).copied() else { return Do::Nothing };
        let Some(opts) = opts_of(&r.ctl) else { return Do::Nothing };
        match opts.get(k) {
            // ("" where the default is "": the setting taken out, back to its default)
            Some((Lit::S(""), _)) if matches!(r.def, Lit::S("")) => Do::Unset(r.key),
            Some(o) => Do::Write(r.key, o.0.json()),
            None => Do::Nothing,
        }
    }

    /// a text box's value kept when it loses its focus (Enter, or a click elsewhere)
    fn commit_field(&mut self, hit: &Hit) -> Option<Do> {
        let (i, _) = self.editing.as_ref()?;
        if matches!(hit, Hit::Field(j) | Hit::Row(j) | Hit::NumEdit(j) if j == i) { return None; }
        let (i, text) = self.editing.take()?;
        let r = self.rows.get(i).copied()?;
        // (looked for, nothing to keep in the settings: what was clicked, one of those found say, goes on)
        match r.key {
            "apprule:find" => { if let Ok(mut f) = crate::apprules::FIND.lock() { *f = text; } return None; }
            "winapp:find" => { if let Ok(mut f) = crate::winalpha::FIND.lock() { *f = text; } return None; }
            "appicon:find" => { crate::appicons::looked_for(&text); return None; }
            "apps:find" => { if let Ok(mut f) = crate::pages::APPS_FIND.lock() { *f = text; } return None; }
            _ => {}
        }
        // (a number typed: within its range, on its steps)
        if let Ctl::Number { from, to, step, scale, unit, .. } = r.ctl {
            let typed: f64 = text.trim().replace(',', ".").parse().ok()?;
            let shown = if unit == "%" && step < 1.0 { typed / 100.0 } else { typed };
            let v = (((shown - from) / step).round() * step + from).clamp(from, to);
            let cur = value(&self.v, &self.niri, r).as_f64().unwrap_or(from * scale) / scale;
            return ((v - cur).abs() > 1e-9).then(|| Do::Write(r.key, num((v * scale * 1e6).round() / 1e6)));
        }
        (value(&self.v, &self.niri, r).as_str() != Some(text.as_str())).then(|| Do::Write(r.key, text.into()))
    }

    /// the keys pressed for a shortcut being recorded (evdev code, its keysym, Super/Ctrl/Alt/Shift)
    pub fn record(&mut self, code: u32, sym: smithay_client_toolkit::seat::keyboard::Keysym, mods: [bool; 4]) -> Do {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        let Some(i) = self.recording else { return Do::Nothing };
        // (a key for the screen: any but Esc, a modifier too, and still recording for the next)
        if self.rows.get(i).is_some_and(|r| r.key == "pad-add") {
            if sym == Keysym::Escape { self.recording = None; self.bind_msg = None; return Do::Nothing; }
            return Do::Write("pad:add", serde_json::json!({ "code": code, "label": crate::hudpage::label(code, sym) }));
        }
        // (the picked one is another key from now on: the first one pressed)
        if self.rows.get(i).is_some_and(|r| r.key == "pad-key") {
            self.recording = None; self.bind_msg = None;
            return if sym == Keysym::Escape { Do::Nothing } else { Do::Write("pad:key", serde_json::json!({ "code": code, "label": crate::hudpage::label(code, sym) })) };
        }
        let name = if sym == Keysym::Escape { Some("Escape".to_string()) } else { crate::keyspage::key_of(code).or_else(|| key_name(code, sym)) };
        self.record_key(i, name.as_deref(), mods)
    }

    /// the wheel turned with a modifier held while keys are recorded: a shortcut's too. Whether it was
    /// taken
    pub fn record_wheel(&mut self, dx: f32, dy: f32, mods: [bool; 4]) -> Option<Do> {
        let i = self.recording?;
        if self.rows.get(i).is_none_or(|r| matches!(r.key, "pad-add" | "pad-key")) || !(mods[0] || mods[1] || mods[2]) || dx == 0.0 && dy == 0.0 { return None; }
        let n = if dy.abs() >= dx.abs() { if dy > 0.0 { "WheelScrollDown" } else { "WheelScrollUp" } } else if dx > 0.0 { "WheelScrollRight" } else { "WheelScrollLeft" };
        Some(self.record_key(i, Some(n), mods))
    }

    /// one of the mouse's other buttons pressed while keys are recorded: a shortcut's too (#85). The two
    /// at its side by themselves, the middle one with Super, Ctrl or Alt
    pub fn record_button(&mut self, code: u32, mods: [bool; 4]) -> Option<Do> {
        let i = self.recording?;
        if self.rows.get(i).is_some_and(|r| r.key == "pad-key") {
            let label = crate::gamehud::mouse_name(code).filter(|_| code > 0x111)?;
            self.recording = None; self.bind_msg = None;
            return Some(Do::Write("pad:key", serde_json::json!({ "code": code, "label": label })));
        }
        if code < 0x112 || self.rows.get(i).is_none_or(|r| r.key == "pad-add") { return None; }
        let Some(n) = mouse_key(code, mouse_most()) else {
            self.bind_msg = Some((i, String::new(), crate::i18n::tr("This desktop can't have that mouse button as a shortcut").to_string(), false));
            return Some(Do::Nothing);
        };
        if n == "MouseMiddle" && !(mods[0] || mods[1] || mods[2]) { return None; }
        Some(self.record_key(i, Some(&n), mods))
    }

    /// no longer recording; a new one picked but given no keys goes
    fn rec_stop(&mut self) {
        let new = self.recording.take().and_then(|i| self.rows.get(i)).is_some_and(|r| r.key == "bind-add");
        self.bind_msg = None;
        self.rec_held = [false; 4];
        if new { if let Ok(mut n) = crate::keyspage::NEW.lock() { *n = Default::default(); } self.rows = rows_of(&self.v, &self.niri, self.file()); }
    }

    fn record_key(&mut self, i: usize, name: Option<&str>, mods: [bool; 4]) -> Do {
        // (looking for what has the keys: found, whatever they are)
        if self.rows.get(i).is_some_and(|r| r.key == "keys:find") {
            match rec_key(name, mods) {
                RecKey::Wait => return Do::Nothing,
                RecKey::Keys(k) | RecKey::Bare(k) => { if let Ok(mut f) = crate::keyspage::FIND.lock() { *f = crate::keyspage::said(&k); } }
                _ => {}
            }
            self.recording = None;
            REC_MODS.set(0);
            self.rows = rows_of(&self.v, &self.niri, self.file());
            return Do::Nothing;
        }
        match rec_key(name, mods) {
            RecKey::Wait => Do::Nothing,
            // (Esc: nothing changes; a note of keys already used goes too)
            RecKey::Cancel => { self.rec_stop(); Do::Nothing }
            // (Backspace or Delete alone: its keys taken away, the shortcut kept; a new one: nothing yet)
            RecKey::Clear => {
                self.recording = None; self.bind_msg = None;
                match (self.rows.get(i), self.rec_from.take()) { (Some(r), Some(k)) => Do::Write(r.key, serde_json::json!({ "drop": k })), _ => Do::Nothing }
            }
            RecKey::Keys(keys) => {
                self.recording = None; self.bind_msg = None;
                REC_MODS.set(0);
                self.rows.get(i).map_or(Do::Nothing, |r| Do::Write(r.key, serde_json::json!({ "keys": keys, "from": self.rec_from, "replace": false })))
            }
            // (still recording: said why on the row)
            RecKey::Bare(keys) => {
                REC_MODS.set(0);
                self.bind_msg = Some((i, keys, crate::i18n::tr("A key used for typing needs Super, Ctrl or Alt with it").to_string(), false));
                Do::Nothing
            }
        }
    }

    /// the modifiers now, while keys are recorded: Super, Ctrl, Alt or Shift held and let go with no
    /// key reaching Settings means the desktop kept that key for a shortcut of its own (DriftWM
    /// does, even while Settings asks it not to): said, so the keys don't just seem dead. True:
    /// that was said
    pub fn rec_mods(&mut self, mods: [bool; 4]) -> bool {
        let Some(i) = self.recording else { REC_MODS.set(0); return false };
        if self.rows.get(i).is_some_and(|r| matches!(r.key, "pad-add" | "pad-key")) { REC_MODS.set(0); return false; }
        let bits = mods.iter().enumerate().fold(0u8, |b, (k, on)| if *on { b | 1 << k } else { b });
        if bits != 0 { REC_MODS.set(REC_MODS.get() | bits); return false; }
        let held = REC_MODS.replace(0);
        if held == 0 { return false; }
        let names: Vec<&str> = ["Super", "Ctrl", "Alt", "Shift"].iter().enumerate().filter(|(k, _)| held & 1 << k != 0).map(|(_, n)| *n).collect();
        self.bind_msg = Some((i, String::new(), crate::i18n::trf("Only {} came through (another shortcut has the key). Press others", &[&names.join(" + ")]), false));
        true
    }

    /// one of Monolith's shortcuts ran while keys are recorded (the desktop kept the keys pressed
    /// and ran what it has on them): still recording, said on the row. False: not recording
    pub fn rec_taken(&mut self) -> bool {
        let Some(i) = self.recording else { return false };
        REC_MODS.set(0);
        self.bind_msg = Some((i, String::new(), crate::i18n::tr("Those keys ran another shortcut: free them first, or press others").to_string(), false));
        true
    }

    /// the keyboard gone from Settings while it records (a menu or a window took it: on DriftWM
    /// the keys pressed ran one of its own shortcuts): no longer recording, so what's typed later
    /// isn't taken for the shortcut's keys
    pub fn rec_focus_lost(&mut self) -> bool {
        let Some(i) = self.recording.take() else { return false };
        REC_MODS.set(0);
        self.bind_msg = Some((i, String::new(), crate::i18n::tr("Stopped: the keys went elsewhere. Click to try again").to_string(), false));
        true
    }

    /// a row of this page brought into view, ringed for a moment
    pub fn show_row(&mut self, key: &str) {
        if let Some(r) = self.rows.iter().find(|r| r.key == key) { self.found = Some((r.title, std::time::Instant::now(), self.scroll)); }
    }

    /// what a new shortcut does just picked: its keys recorded at once (no click first), its row
    /// scrolled into view
    pub fn record_new(&mut self, key: &str) {
        let Some(i) = self.rows.iter().position(|r| r.key == key) else { return };
        self.rec_from = None;
        self.rec_held = [false; 4];
        self.editing = None;
        self.popup = None;
        self.bind_msg = None;
        self.recording = Some(i);
        self.reveal = Some(i);
    }

    /// a key: typing in a text box or the search; Escape closes what's open, then the window
    pub fn key(&mut self, sym: smithay_client_toolkit::seat::keyboard::Keysym, utf8: Option<&str>, ctrl: bool, shift: bool) -> Do {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        use crate::typed::{edit, Edit};
        if crate::profshot::key(sym) { return Do::Nothing; }
        if let Some(c) = &mut self.cpick {
            if let Some(text) = &mut c.typing {
                match sym {
                    Keysym::Escape => { c.typing = None; }
                    // (one that isn't a code stays to be put right, with a sound; it went, unsaid (#564))
                    Keysym::Return | Keysym::KP_Enter => { let t = text.clone(); if c.set_code(&t) { c.typing = None; return Do::Write(c.key, Value::String(c.code())); } crate::sounds::play("error"); }
                    // (a colour's code: select, copy, paste as anywhere; what's pasted kept to a code)
                    _ => if edit(text, sym, utf8.filter(|t| t.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '#')), ctrl, shift, None, 9) == Edit::Changed && !text.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '#') {
                        let t: String = text.chars().filter(|ch| ch.is_ascii_hexdigit() || *ch == '#').take(9).collect(); *text = t;
                    },
                }
                return Do::Nothing;
            }
            if sym == Keysym::Escape { self.cpick = None; return Do::Nothing; }
        }
        if let Some((i, text)) = &mut self.editing {
            let finding = self.rows.get(*i).is_some_and(|r| r.key == "keys:find");
            match sym {
                Keysym::Escape => { self.editing = None; }
                Keysym::Return | Keysym::KP_Enter if !finding => { return self.commit_field(&Hit::Row(usize::MAX)).unwrap_or(Do::Nothing); }
                Keysym::Return | Keysym::KP_Enter => {}
                // (a number's box: as many letters as a number has)
                _ => { let max = if self.rows.get(*i).is_some_and(|r| matches!(r.ctl, Ctl::Number { .. })) { 12 } else { 200 }; edit(text, sym, utf8, ctrl, shift, None, max); }
            }
            // (the shortcuts found as it's typed: the box stays the page's first row)
            if finding {
                let t = self.editing.as_ref().map(|e| e.1.clone());
                if let Ok(mut f) = crate::keyspage::FIND.lock() { *f = t.unwrap_or_default(); }
                self.rows = rows_of(&self.v, &self.niri, self.file());
            }
            return Do::Nothing;
        }
        // (nothing typed: the arrows, Enter, Tab and the page keys (prefkeys.rs))
        if let Some(d) = self.go_key(sym, ctrl, shift) { return d; }
        // (a long list open: typing narrows it (the keyboard languages: over a hundred); Enter picks
        // the first left, Escape clears what's typed, then closes it)
        if let Some(i) = self.popup.filter(|&i| self.rows.get(i).and_then(|r| opts_of(&r.ctl)).is_some_and(|o| o.len() > POP_ROWS)) {
            match sym {
                Keysym::Escape => { if self.pop_q.is_empty() { self.popup = None; } else { self.pop_q.clear(); self.popup_top = 0; } }
                Keysym::BackSpace if !ctrl => { if edit(&mut self.pop_q, sym, utf8, ctrl, shift, None, 40) == Edit::Changed { self.popup_top = 0; } }
                Keysym::Return | Keysym::KP_Enter => { if let Some(&k) = self.pop_list(i).first() { return self.choose(i, k); } }
                _ => { if edit(&mut self.pop_q, sym, utf8, ctrl, shift, None, 40) == Edit::Changed { self.popup_top = 0; } },
            }
            return Do::Nothing;
        }
        match sym {
            Keysym::Escape => {
                if self.popup.is_some() { self.popup = None; return Do::Nothing; }
                if self.searching || !self.query.is_empty() { self.searching = false; self.query.clear(); self.res_gen += 1; self.find(); return Do::Nothing; }
                Do::Close
            }
            // (the search: select all, copy, paste, delete as in any field)
            _ if !matches!(sym, Keysym::Escape | Keysym::Return | Keysym::KP_Enter) && { let r = edit(&mut self.query, sym, utf8, ctrl, shift, None, 200); if r == Edit::Changed { if self.query.is_empty() { self.res_gen += 1; } else { self.searching = true; } self.find(); } r != Edit::None } => Do::Nothing,
            // (Enter in the search: the first thing found)
            Keysym::Return | Keysym::KP_Enter if !self.query.trim().is_empty() => { if let Some((t, title, _)) = self.results.first().cloned() { self.go_to(t, title); if crate::prefrail::on(self) { self.searching = false; } } Do::Nothing }
            _ => {
                // (typing anywhere searches)
                if let Some(t) = utf8.filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) { self.query.push_str(t); self.searching = true; self.find(); }
                Do::Nothing
            }
        }
    }

    /// one of the card's colours picked: written at once
    pub fn cp_preset(&mut self, code: String) -> Do {
        let Some(c) = &mut self.cpick else { return Do::Nothing };
        // (a code being typed ends: Enter then wrote the old draft over this pick (#562))
        c.typing = None;
        if c.set_code(&code) { Do::Write(c.key, Value::String(c.code())) } else { Do::Nothing }
    }
    /// the square, the hue or the opacity held at `x`, `y`: the colour follows (written when let go)
    pub fn cp_drag(&mut self, x: f32, y: f32) {
        let (Some(part), Some(c)) = (self.cdrag, &mut self.cpick) else { return };
        c.typing = None;
        c.drag(part, x, y, self.cp_bounds);
    }
    pub fn cp_release(&mut self) -> Do {
        if self.cdrag.take().is_none() { return Do::Nothing; }
        self.cpick.as_ref().map_or(Do::Nothing, |c| Do::Write(c.key, Value::String(c.code())))
    }

    /// an open list's choices as shown: all of them, or the ones with what's typed in their name
    pub fn pop_list(&self, i: usize) -> Vec<usize> {
        let Some(opts) = self.rows.get(i).and_then(|r| opts_of(&r.ctl)) else { return Vec::new() };
        let q = self.pop_q.trim().to_lowercase();
        (0..opts.len()).filter(|&k| q.is_empty() || opts[k].1.to_lowercase().contains(&q)
            // (a curve by the name others give it: "easeOutQuint")
            || matches!(opts[k].0, Lit::S(c) if crate::winmove::split(self.rows[i].key).is_some_and(|x| x.1 == "curve") && crate::curves::find(c).is_some_and(|c| c.was.to_lowercase().contains(&q)))).collect()
    }

    /// the open list's scroll bar pressed: on the thumb it's held where it was taken, on the track
    /// the thumb comes to the pointer first, then follows it
    pub fn pop_bar_press(&mut self, y: f32) {
        let Some(i) = self.popup else { return };
        let [top, len, th] = self.pop_track;
        let n = self.pop_list(i).len();
        let fit = self.pop_shown.clamp(1, POP_ROWS);
        if n <= fit || len - th <= 0.0 { return; }
        let most = n - fit;
        let ty = top + (len - th) * self.popup_top.min(most) as f32 / most as f32;
        if !(y >= ty && y <= ty + th) {
            self.popup_top = (((y - th / 2.0 - top) / (len - th)) * most as f32).round().clamp(0.0, most as f32) as usize;
        }
        self.pop_bar = Some((y, self.popup_top.min(most)));
    }
    /// held and moved: true when the rows shown changed
    pub fn pop_bar_move(&mut self, y: f32) -> bool {
        let (Some((y0, t0)), Some(i)) = (self.pop_bar, self.popup) else { return false };
        let [_, len, th] = self.pop_track;
        let n = self.pop_list(i).len();
        let fit = self.pop_shown.clamp(1, POP_ROWS);
        if n <= fit || len - th <= 0.0 { return false; }
        let most = n - fit;
        let t = (t0 as f32 + (y - y0) / (len - th) * most as f32).round().clamp(0.0, most as f32) as usize;
        let changed = t != self.popup_top;
        self.popup_top = t;
        changed
    }

    /// the wheel: over the sidebar it, over Cross's row of parts that, else the page. `d`: how far
    /// across and down (the row takes the bigger of the two)
    pub fn wheel(&mut self, (x, y): (f32, f32), (dx, dy): (f32, f32), notch: bool) -> Do {
        if crate::profshot::is_big() { return Do::Nothing; }
        // (a list open: the wheel goes through its choices when there are more than fit, and it
        // stays open either way; it went to the page under it, which closed the list)
        if let Some(i) = self.popup {
            let n = self.pop_list(i).len();
            let fit = self.pop_shown.clamp(1, POP_ROWS);
            if n > fit { self.popup_top = (self.popup_top as i64 + dy.signum() as i64).clamp(0, (n - fit) as i64) as usize; }
            return Do::Nothing;
        }
        // (the pages on top: over the found settings those, over the rail the rail)
        let rail = crate::prefrail::on(self);
        if rail && self.searching && !self.query.trim().is_empty() && { let (a, b) = if let Some(l) = crate::preflooks::of(self) { crate::preflooks::found_span(l, W as f32) } else if crate::prefisl::on(self) { crate::prefisl::found_span(W as f32) } else { (0.0, 0.0) }; x >= a && x <= b } {
            self.res_glide.to = self.res_scroll; self.res_glide.by(dy, notch, 0.0, self.max_res); self.res_scroll = self.res_glide.to;
            return Do::Nothing;
        }
        self.more_tabs = false;
        if crate::preflooks::of(self).is_some_and(|l| crate::preflooks::over_row(l, y)) { return self.turn_part(if dx.abs() > dy.abs() { dx } else { dy }, notch); }
        if let Some(l) = crate::preflooks::of(self).filter(|l| !crate::preflooks::over_parts(*l, x)) { let _ = l; self.glide.to = self.scroll; self.glide.by(dy, notch, 0.0, self.max_scroll); self.scroll = self.glide.to; self.popup = None; }
        else if self.guest.is_none() && x < if crate::preflooks::of(self).is_some() { f32::MAX } else if crate::prefisl::on(self) { 0.0 } else { SIDE + PAD } { self.side_glide.to = self.side_scroll; self.side_glide.by(dy, notch, 0.0, self.max_side); self.side_scroll = self.side_glide.to; }
        else { self.glide.to = self.scroll; self.glide.by(dy, notch, 0.0, self.max_scroll); self.scroll = self.glide.to; self.popup = None; }
        Do::Nothing
    }

    /// Cross: the wheel over its row of parts: a notch opens the one beside, as the arrow keys do; a
    /// touchpad one after each stretch
    fn turn_part(&mut self, d: f32, notch: bool) -> Do {
        let step = if notch { crate::draw::notch_px() } else { 72.0 };
        let now = std::time::Instant::now();
        // (what was left of another movement doesn't count)
        if self.row_turn.0 * d < 0.0 || self.row_turn.1.is_none_or(|t| now.duration_since(t).as_millis() > 400) { self.row_turn.0 = 0.0; }
        self.row_turn = (self.row_turn.0 + d / step, Some(now));
        let by = (self.row_turn.0 + 0.001 * d.signum()).trunc();
        self.row_turn.0 -= by;
        if by == 0.0 { return Do::Nothing; }
        let cats = cats_now();
        let at = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == self.tab)).unwrap_or(0);
        let to = (at as i64 + by as i64).clamp(0, cats.len() as i64 - 1) as usize;
        if to == at { return Do::Nothing; }
        let done = self.press(Hit::Cat(to));
        self.nav = true;
        // (the row slides on under the pointer: what it was on isn't there any more)
        self.hover = None;
        done
    }
}

pub(crate) fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the shown value of a row's number
pub fn number_text(v: f64, unit: &str, zero: &str, step: f64, from: f64) -> String {
    if v == 0.0 && !zero.is_empty() { return zero.into(); }
    // (under its range: the shell's own choice, -1 in the settings)
    if v < from { return "Auto".into(); }
    let n = if unit == "%" && step < 1.0 { format!("{}", (v * 100.0).round()) } else if step.fract() != 0.0 { if ((step * 10.0).round() - step * 10.0).abs() < 1e-9 { format!("{v:.1}") } else { format!("{v:.2}") } } else { format!("{}", v.round()) };
    if unit.is_empty() { n } else { format!("{n} {unit}") }
}

/// the words of `t` that fit in `room` at `px`, on up to `max` lines
pub(crate) fn wrap(p: &mut Painter, t: &str, px: f32, room: f32, max: usize) -> Vec<String> {
    let t = crate::i18n::tr(t);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (sp, w) in crate::i18n::units(t) {
        let next = crate::i18n::join(&cur, (sp, w));
        if p.width(&next, px) > room && !cur.is_empty() {
            out.push(std::mem::replace(&mut cur, w.to_string()));
            if out.len() == max { break; }
        } else { cur = next; }
    }
    if out.len() < max && !cur.is_empty() { out.push(cur); }
    // (cut short: the last line ends in …)
    let used: usize = out.iter().map(|x| x.len() + 1).sum();
    if out.len() == max && t.len() > used { if let Some(l) = out.last_mut() { while p.width(&format!("{l}…"), px) > room && l.pop().is_some() {} l.push('…'); } }
    out
}

/// a glyph turned and sized about its middle (an arrow turning over, an icon tilting under the pointer)
#[allow(clippy::too_many_arguments)]
pub(crate) fn glyph_turn(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, cy: f32, px: f32, col: tiny_skia::Color, s: f32, filled: bool, deg: f32, scale: f32) {
    if deg.abs() < 0.4 && (scale - 1.0).abs() < 0.005 { glyph_f(p, pm, name, cx, cy, px, col, s, filled); return; }
    let side = (px * s * 1.6).ceil().max(4.0) as u32;
    let Some(mut tmp) = tiny_skia::Pixmap::new(side, side) else { return };
    let c = side as f32 / 2.0;
    glyph_f(p, &mut tmp.as_mut(), name, c / s, c / s, px, col, s, filled);
    let t = tiny_skia::Transform::from_translate(-c, -c).post_scale(scale, scale).post_concat(tiny_skia::Transform::from_rotate(deg)).post_translate(cx * s, cy * s);
    pm.draw_pixmap(0, 0, tmp.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
}

/// a row's icon in its bubble (ui/Bubble.qml), a little bigger and tilted while the pointer's on its row
#[allow(clippy::too_many_arguments)]
pub(crate) fn bubble(p: &mut Painter, pm: &mut PixmapMut, icon: &str, cx: f32, cy: f32, size: f32, r: f32, bg: tiny_skia::Color, fg: tiny_skia::Color, s: f32, deg: f32, scale: f32) {
    if deg.abs() < 0.2 && (scale - 1.0).abs() < 0.004 {
        Painter::pill(pm, (cx - size / 2.0) * s, (cy - size / 2.0) * s, size * s, size * s, r * s, bg);
        glyph_f(p, pm, icon, cx, cy, (size * 0.56).round(), fg, s, false);
        return;
    }
    let side = (size * s * 1.5).ceil().max(4.0) as u32;
    let Some(mut tmp) = tiny_skia::Pixmap::new(side, side) else { return };
    let c = side as f32 / 2.0;
    {
        let mut t = tmp.as_mut();
        Painter::pill(&mut t, c - size * s / 2.0, c - size * s / 2.0, size * s, size * s, r * s, bg);
        glyph_f(p, &mut t, icon, c / s, c / s, (size * 0.56).round(), fg, s, false);
    }
    let t = tiny_skia::Transform::from_translate(-c, -c).post_scale(scale, scale).post_concat(tiny_skia::Transform::from_rotate(deg)).post_translate(cx * s, cy * s);
    pm.draw_pixmap(0, 0, tmp.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
}

/// a box with a line round it (a control's outline): `bw` thick, inside the box
#[allow(clippy::too_many_arguments)]
pub(crate) fn boxed(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: tiny_skia::Color, bw: f32, line: tiny_skia::Color, s: f32) {
    // (line and fill in one go: cut out and filled, its corners came out whiter and grainy)
    Painter::outlined(pm, x * s, y * s, w * s, h * s, r * s, fill, bw * s, line);
}

/// an open list's card (a choice's, the city search's), drawn in a picture of its own and laid over
/// the page: always solid. Through `boxed` a card filling its whole picture was taken by Liquid
/// glass for the menu's own box and left out, and the rows under the list showed through it
pub(crate) fn list_card(pm: &mut PixmapMut, w: f32, h: f32, fill: tiny_skia::Color, line: tiny_skia::Color, s: f32) {
    Painter::outlined_plain(pm, 0.0, 0.0, w * s, h * s, 16.0 * s, fill, s, line);
}

/// a button's words: semi-bold, plain with the pages on top
fn words_k() -> u8 { if crate::prefrail::drawn() { 0 } else { 5 } }

/// a button (ui/Button.qml): 40 tall, its words semi-bold, an icon before them; `k` how much the
/// pointer's on it (its ink over it), `down` held (it gives a little)
#[allow(clippy::too_many_arguments)]
pub(crate) fn button(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, w: f32, label: &str, icon: &str, fill: tiny_skia::Color, ink: tiny_skia::Color, k: f32, down: f32, s: f32) {
    // (about 6 px smaller held, whatever its size)
    let sc = 1.0 - down * (6.0 / w.max(40.0)).min(0.08);
    let (bw, bh) = (w * sc, if crate::prefrail::drawn() { 38.0 } else { 40.0 } * sc);
    let (bx, by) = (x + (w - bw) / 2.0, mid - bh / 2.0);
    let col = if fill.alpha() < 0.01 { alpha(ink, 0.08 * k + 0.04 * down) } else { crate::draw::lerp(fill, tiny_skia::Color::from_rgba(ink.red(), ink.green(), ink.blue(), 1.0).unwrap_or(ink), (0.08 * k + 0.04 * down) * ink.alpha()) };
    Painter::pill(pm, bx * s, by * s, bw * s, bh * s, 10.0 * s, col);
    let tw = if label.is_empty() { 0.0 } else { p.width_k(label, 13.0 * s, words_k()) / s };
    let iw = if icon.is_empty() { 0.0 } else { 18.0 + if label.is_empty() { 0.0 } else { 6.0 } };
    let mut tx = x + (w - tw - iw) / 2.0;
    if !icon.is_empty() { glyph_f(p, pm, icon, tx + 9.0, mid, if label.is_empty() { 20.0 } else if crate::prefrail::drawn() { 17.0 } else { 18.0 }, ink, s, false); tx += iw; }
    if !label.is_empty() { p.text_k(pm, label, tx * s, mid * s, 13.0 * s, ink, words_k()); }
}

/// how wide a button is: 96 at least, its words and icon with 16 each side
pub(crate) fn button_w(p: &mut Painter, label: &str, icon: &str, s: f32) -> f32 {
    if label.is_empty() { return 40.0; }
    (p.width_k(label, 13.0 * s, words_k()) / s + if icon.is_empty() { 0.0 } else { 24.0 } + 32.0).max(if crate::prefrail::drawn() { 62.0 } else { 96.0 })
}

/// a row's setting isn't its default (the dot by its title, the button that puts it back)
fn row_changed(v: &Value, r: &Row) -> bool {
    if r.title == "The shell's look" { return !get(v, "theme.style").is_null() || !get(v, "theme.palette").is_null(); }
    if r.key == "menu:anim" { return !get(v, "theme.menuAnim").is_null(); }
    if r.key.starts_with("bind@") { return crate::keyspage::changed(r.key); }
    if r.key == "theme.palette" { return !get(v, "theme.palette").is_null(); }
    if r.key == "theme.animations" { return crate::settings::is_still(v) || get(v, r.key).as_bool() == Some(false); }
    // (switched off again: as it was. "" and -1 aren't the false their rows start from, and the mark stayed)
    if matches!(r.key, "dock.iconTint" | "dock.badgeColour" | "dock.colour" | "dock.outlineColour" | "dock.radius" | "bar.radius") { let x = get(v, r.key); return x.as_str().is_some_and(|t| !t.is_empty()) || x.as_f64().is_some_and(|n| n >= 0.0); }
    // (a list everything was taken out of again: as it was)
    if matches!(r.key, "dock.badgesOff" | "notifications.muted") { return get(v, r.key).as_array().is_some_and(|l| !l.is_empty()); }
    if r.key == "widgets.imagePath" { return get(v, "widgets.imagePath").as_str().is_some_and(|x| !x.is_empty()); }
    if r.key.starts_with("terminal.") { return crate::term::set(v, r.key); }
    // (rows the old pages built from a list had no dot)
    if r.key.starts_with("apps.") || r.key.starts_with("osd.show.") { return false; }
    if r.key.is_empty() || r.key.starts_with("settings.") || r.key.contains(':') || r.key.starts_with("niri") || matches!(r.ctl, Ctl::Button { .. } | Ctl::Buttons(_) | Ctl::Info | Ctl::Head | Ctl::Keybind | Ctl::Keys | Ctl::Arrange | Ctl::Custom(_)) { return false; }
    // (settings Settings keeps for itself, and ones other things answer for)
    if matches!(r.key, "profile.withWallpaper" | "lock.now" | "notifications.dnd" | "nightlight.enabled") { return false; }
    let x = get(v, r.key);
    !x.is_null() && (matches!(r.def, Lit::Null) || crate::prefs_order::NODEF.contains(&r.key) || *x != r.def.json())
}

/// part of the canvas shown only `k` of the way (0: what was there before, `bg`; 1: what's drawn)
fn blend_back(pm: &mut PixmapMut, bg: &[u8], x: f32, y: f32, w: f32, h: f32, k: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((x.floor() as i32).clamp(0, cw), ((x + w).ceil() as i32).clamp(0, cw));
    let (y0, y1) = ((y.floor() as i32).clamp(0, ch), ((y + h).ceil() as i32).clamp(0, ch));
    let a = (k.clamp(0.0, 1.0) * 256.0) as i32;
    let d = pm.data_mut();
    if bg.len() != d.len() { return; }
    for yy in y0..y1 {
        let (i0, i1) = ((yy * cw + x0) as usize * 4, (yy * cw + x1) as usize * 4);
        for (o, b) in d[i0..i1].iter_mut().zip(&bg[i0..i1]) { *o = (*b as i32 + ((*o as i32 - *b as i32) * a >> 8)) as u8; }
    }
}

/// `bg` as it's now in this box (a piece just drawn: what's on it fades in over it)
fn keep_part(bg: &mut [u8], pm: &PixmapMut, x: f32, y: f32, w: f32, h: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((x.floor() as i32).clamp(0, cw), ((x + w).ceil() as i32).clamp(0, cw));
    let d = pm.as_ref();
    let d = d.data();
    if bg.len() != d.len() { return; }
    for yy in (y.floor() as i32).clamp(0, ch)..((y + h).ceil() as i32).clamp(0, ch) {
        let (a, b) = ((yy * cw + x0) as usize * 4, (yy * cw + x1) as usize * 4);
        bg[a..b].copy_from_slice(&d[a..b]);
    }
}

/// what's round the page and over it: every layout but the list
fn over_page(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs) -> Vec<(f32, f32, f32, f32, Hit)> {
    if let Some(l) = crate::preflooks::of(st) { crate::preflooks::top(l, p, pm, wl, hl, s, st, cats_now()) } else { crate::prefisl::top(p, pm, wl, hl, s, st, cats_now()) }
}
/// List at the side: its name, and the card its list is on
#[allow(clippy::too_many_arguments)]
fn list_ground(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, top: f32, side_h: f32, s: f32) {
    let (container, on_accent) = (p.colors.m("surface_container", (20, 20, 20), 1.0), p.colors.m("on_primary", (0, 0, 0), 1.0));
    let (text, accent) = (p.colors.text, p.colors.accent);
    let (ow, oc) = crate::draw::outline(text, accent);
    let (sx, sw) = (PAD, SIDE - PAD);
    let scene = crate::prefisl::behind();
    // (in from the corner sideways, always at the same height)
    let t0 = crate::draw::pad_in(22.0, wl, hl, PAD) * 1.3 + 4.6;
    Painter::pill(pm, t0 * s, 18.0 * s, 32.0 * s, 32.0 * s, 9.0 * s, accent);
    glyph_f(p, pm, "settings", t0 + 16.0, 34.0, 20.0, on_accent, s, true);
    p.text_k(pm, "Settings", (t0 + 38.0) * s, 34.0 * s, 17.0 * s, text, 0);
    // (rounded as the shell's sidebar: Theme.corner(56, 6), however tall it is)
    crate::draw::capped(crate::draw::theme_corner(56.0, 6.0) * s, || if scene {
        crate::prefisl::pane(pm, sx, top, sw, side_h, 16.0, container, s);
        if ow > 0.0 { boxed(pm, sx, top, sw, side_h, 16.0, tiny_skia::Color::TRANSPARENT, ow, oc, s); }
    } else { boxed(pm, sx, top, sw, side_h, 16.0, container, ow, oc, s) });
}

/// what a setting says of itself now
fn desc_now(st: &Prefs, r: &Row, val: &Value) -> String {
    crate::still::says(r.page, r.key, r.title, &st.v).or_else(|| (r.key == "notifications.battery.on").then(|| format!("{}. {}", crate::i18n::tr(r.desc), crate::lowbatt::right_now()))).or_else(|| match r.key { "lights.on" => crate::lights::words(), "keysounds.on" => crate::keysounds::note(&st.v), _ => None }).or_else(|| crate::pages::desc_of(r.key, val)).or_else(|| crate::pages::desc(r.page, r.title, &st.v)).unwrap_or_else(|| r.desc.to_string())
}

/// the window at `progress`; where its controls are (logical boxes). Drawn as the shell's
/// hub/SettingsPage.qml and its ui/ parts were, to their sizes, with what moved moving (st.motion)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut Prefs) -> Vec<(f32, f32, f32, f32, Hit)> {
    let later = (st.editing.as_ref().map(|e| st.folds.later(e.0)), st.recording.map(|i| st.folds.later(i)));
    if let Some(left) = st.folds.begin(&st.rows, (st.tab, st.pgen)) {
        // (what was being typed in or pressed for is where it is now)
        st.rows = left;
        if let Some(n) = later.0 { match (n, st.editing.as_mut()) { (Some(n), Some(e)) => e.0 = n, _ => st.editing = None } }
        if let Some(n) = later.1 { st.recording = n; }
        st.motion.moving = true;
    }
    let look = crate::preflooks::of(st);
    if st.look_was != Some(look) { st.look_was = Some(look); st.nav = look == Some(crate::preflooks::Look::Cross); }
    let as_ = crate::preflooks::begin(p, look, { let m = crate::prefisl::mine(&st.v); m.scene && m.solid < 0.5 });
    let mut hits = paint_once(p, canvas, w, h, s, progress, st);
    st.isl.drawn = 1;
    // (Islands: a piece is drawn before what's on it, as tall as it was last time. One that came
    // out another size, or a page just opened: drawn again at once, now that it's known)
    for _ in 0..3 { if !st.isl.again || !crate::prefisl::on(st) { break; } hits = paint_once(p, canvas, w, h, s, progress, st); st.isl.drawn += 1; }
    crate::preflooks::end(p, as_);
    hits
}

fn paint_once(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut Prefs) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    // (a page in another menu's box: that menu's canvas, its background and its way in)
    let own = st.guest.is_none();
    if own {
        crate::draw::blobs_scroll();
        crate::finish::glass_canvas(w, h);
        crate::draw::blob_canvas(w, h);
    }
    use crate::draw::{lerp, mid as id, ENTER, OUT_BACK, OUT_CUBIC, STANDARD};
    // (the window's own background, the same every frame: kept and copied, not drawn again)
    let lk = crate::draw::look();
    let bg_key = format!("{w} {h} {s} {:?} {:?} {} {} {} {}", p.colors.frame(), p.colors.m("surface_container", (20, 20, 20), 1.0), p.colors.text_hex, lk.round, lk.square, lk.chamfer) + &format!(" {} {} {:?}", lk.outline, lk.outline_role, p.colors.accent) + if crate::draw::edges() { " edges" } else { "" };
    // (and its finishes: Material, Film grain and Edge light are on its background too)
    let bg_key = format!("{bg_key} {} {} {} {} {}", lk.material, lk.mat_strength, lk.grain, lk.edge_light, crate::finish::glass_stamp()) + if crate::finish::waves_on() { " waves" } else { "" } + &crate::joined::stamp();
    // (the lava lamp moves: the window's background drawn again each frame while it's on; its
    // settings too, so a change shows at once when animations are off)
    // (Cyberpunk's static crawls on the window: its background drawn again on each step, 50 ms)
    // (no more: the background is kept without its moving lines, laid on each draw: scan below)
    // (and Aqua Aero's sea: laid on the same way, from below)
    let isl = own && crate::prefisl::on(st);
    let mine = crate::prefisl::take(&st.v, own);
    let (loose, scenic) = (mine.loose, mine.scene);
    let sky = if scenic { crate::preflooks::under(p, |p| crate::prefisl::sky(p, w as usize, h as usize)) } else { None };
    let more = if own { crate::preflooks::of(st) } else { None };
    let (term, lean) = (more == Some(crate::preflooks::Look::Term), more == Some(crate::preflooks::Look::Cross));
    // (Islands over the style's plain background: what moves on that moves there too)
    let scan = own && (!isl || mine.plain) && !crate::preflooks::solid(st) && (crate::draw::look().chamfer || crate::aqua::keeps()) && crate::draw::animations_on();
    // (Christmas: the snow falls through the window too: its background drawn again as it does.
    // Kept, the flakes on it hung still while those on the cards fell)
    let bg_key = if crate::finish::knit_on() { format!("{bg_key} knit") } else { bg_key };
    let bg_key = if crate::finish::snow_on() && crate::draw::animations_on() { format!("{bg_key} snow {}", (crate::draw::clock_s() * 30.0) as u64) } else { bg_key };
    // (Aqua Aero: its two settings change the background, still or not)
    let bg_key = if crate::draw::look().aqua { format!("{bg_key} aqua {} {}", crate::aqua::fish_on(), crate::aqua::light_on()) } else { bg_key };
    let bg_key = if crate::finish::lava_on() { format!("{bg_key} lava {} {}", crate::settings::current()["theme"]["lava"], if crate::draw::animations_on() { (crate::draw::clock_s() * 60.0) as u64 } else { 0 }) } else { bg_key };
    // (being kept to be carried: a background for each of its three pictures)
    let bg_key = if crate::finish::glow_held() { format!("{bg_key} held {}", crate::finish::scan_mode_now() as u8) } else { bg_key };
    // (the pages on top: a slim rail, and the part's name, the search and its pages over the page)
    let rail = own && crate::prefrail::on(st);
    let _look = crate::prefrail::drawing(rail, isl);
    let bg_key = if let Some(l) = more { bg_key + &crate::preflooks::stamp(l, st, w, h) } else if isl { bg_key + " islands" } else { bg_key };
    let bg_key = if own { format!("{bg_key} {mine:?}") } else { bg_key };
    let cached = own && st.chrome.as_ref().is_some_and(|c| c.0 == bg_key && c.1.len() == canvas.len());
    // (painted over nothing, for the sky to show through: sky::under clears it all in a moment)
    let cleared = crate::sky::bare() && sky.is_some();
    if cached { if let Some(c) = &st.chrome { if !cleared { canvas.copy_from_slice(&c.1); } crate::finish::real_kept("prefs", &bg_key); } } else if own { canvas.fill(0); }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    st.motion.begin();
    crate::pick::begin(st.motion.instant, crate::prefrail::look(&st.v));
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
    let sub = if isl || scenic { crate::prefisl::dim(sub, text) } else { sub };
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let card = c.card();
    // (Theme.container, containerHigh, control)
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = c.m("error", (255, 180, 171), 1.0);
    let frame = c.frame();
    let hair = c.hair;
    let sel = c.m("secondary_container", (79, 79, 79), 1.0);
    let acc_box = c.m("primary_container", (60, 60, 80), 1.0);
    let on_acc_box = if c.roles.contains_key("on_primary_container") { c.m("on_primary_container", (230, 230, 230), 1.0) } else { text };
    let faint = alpha(text, 0.45);
    let ring = alpha(text, 0.14);
    let wavy = crate::draw::look().wavy;
    // (the style's outline on panels, rows and controls: none in Material)
    let (ow, oc) = crate::draw::outline(text, accent);
    let pgen = st.pgen;
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    st.in_view.clear();
    st.says.clear();
    // (the window's margin: 10, more as Roundness makes its corners cut in, so the title, the
    // list and the page all stay clear of the curve)
    // (only the bottom margin grows with Roundness: the list and the page as wide as ever, so
    // dragging Roundness's slider doesn't rewrap the rows and jump the page under the pointer.
    // `wm` is as far up as the window's curve needs for a box 10 in from the side to clear it)
    let wm = crate::draw::pad_v(22.0, wl, hl, PAD, PAD);
    let top = 64.0;
    let (sx, sw) = (PAD, SIDE - PAD);
    let side_h = hl - top - wm;
    let fw = if crate::draw::edges() { ow.max(1.0) } else { 0.0 };
    // (the forest covers all of it: while it's dragged to another size it isn't made as well)
    let under = scenic && fw == 0.0 && crate::resize::HELD.load(std::sync::atomic::Ordering::Relaxed);
    if own && !cached && !loose && !under {
        // (Cyberpunk moving: its lines left off what's kept)
        let _later = scan.then(crate::finish::scan_later);
        // the window: the frame's fill with a hairline
        // (Windows → Borders off: none)
        // (out of the Frame's frame: in its colour, square and with no rim where they meet)
        if !crate::joined::lay(&mut pm) {
            if fw > 0.0 { Painter::pill(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, if ow > 0.0 { oc } else { hair }); }
            crate::notify::clear_inside(&mut pm, fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, (22.0 - fw) * s);
            Painter::pill(&mut pm, fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, (22.0 - fw) * s, frame);
        }
        let (bx, by, bw, bh) = crate::joined::boxed(fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, (22.0 - fw) * s);
        crate::prof::mark("base");
        crate::finish::panel(&mut pm, bx, by, bw, bh, (22.0 - fw) * s, s, accent);
        crate::finish::glass_pane(&mut pm, bx, by, bw, bh, (22.0 - fw) * s);
        crate::prof::mark("finish");
        crate::finish::lava(&mut pm, bx, by, bw, bh, p.colors.accent, crate::draw::clock_s());
        crate::prof::mark("lava");
        crate::finish::waves(&mut pm, bx, by, bw, bh, p.colors.accent, 0.0, 0.5);
        // (kept from here when the lines move: they go over this, under the title and the list)
        if scan { st.chrome = Some((bg_key.clone(), pm.as_ref().data().to_vec())); crate::finish::real_keep("prefs", &bg_key); }
    }
    if scan && crate::draw::look().chamfer { crate::finish::cyber_scan(&mut pm, fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, s, accent); }
    if scan && crate::draw::look().aqua { crate::aqua::water(&mut pm, fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, crate::draw::corner_now((22.0 - fw) * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s), s, accent); }
    let at = crate::joined::boxed(fw * s, fw * s, (wl - 2.0 * fw) * s, (hl - 2.0 * fw) * s, (22.0 - fw) * s);
    // (between the drawing and the page: Islands' top piece, the list's card…)
    let between = |p: &mut Painter, pm: &mut PixmapMut| if isl { crate::prefisl::panel(p, pm, wl, s); } else if let Some(l) = more { crate::preflooks::over(l, p, pm, wl, hl, at, (22.0 - fw) * s, s); } else { list_ground(p, pm, wl, hl, top, side_h, s); };
    if own && (!cached || scan) {
        if scenic { crate::preflooks::under(p, |p| crate::joined::faded(&mut pm, |pm| crate::prefisl::scene(p, pm, at, (22.0 - fw) * s))); }
        if scenic || isl || more.is_none() {
            // (something moves in its sky: that comes between the scene, which is kept, and the pieces)
            if sky.is_none() { between(p, &mut pm); }
        } else if let Some(l) = more { crate::preflooks::back(l, p, &mut pm, st, wl, hl, at, (22.0 - fw) * s, s); }
        crate::prof::mark("pieces");
        // (into what it was kept in before: with a background that moves this is every picture,
        // and new room for a whole window each time cost more than the copy)
        if !scan {
            let mut kept = st.chrome.take().map(|c| c.1).unwrap_or_default();
            kept.resize(pm.as_ref().data().len(), 0);
            kept.copy_from_slice(pm.as_ref().data());
            st.chrome = Some((bg_key.clone(), kept)); crate::finish::real_keep("prefs", &bg_key);
        }
    }

    // (something moves behind the page, rain, stars, Cyberpunk's lines, the sea: a page kept for
    // the search would have them in it as they were then. They stood still from the first click
    // in the search box until it was left, moving only while something else did)
    let kept_ok = sky.is_none() && !scan;
    let under_page = sky.map(|(mode, place)| {
        crate::sky::under(&mut pm, mode, place, &crate::prefisl::STARS);
        between(p, &mut pm);
        if isl { crate::prefisl::under_rows(pm.as_ref().data(), w as usize, h as usize, hl, s) } else { Vec::new() }
    });

    // ── the list of sections (264 wide) ──
    crate::prof::mark("chrome");
    let (list_top, list_bottom) = if more.is_some() { (0.0, hl) } else if isl { (0.0, 0.0) } else if own {
    // you: your name and the version (a click: General)
    {
        let hov = st.hover == Some(Hit::Me);
        let k = st.motion.to(id("me", 0), hov as u8 as f32, 160.0, OUT_CUBIC);
        if k > 0.003 { Painter::pill(&mut pm, (sx + 8.0) * s, (top + 8.0) * s, (sw - 16.0) * s, 64.0 * s, 12.0 * s, alpha(high, k)); }
        let sc = st.motion.to(id("mes", 0), if hov { 1.06 } else { 1.0 }, 260.0, OUT_BACK);
        let (ax, ay, ad) = (sx + 18.0 + 21.0, top + 8.0 + 32.0, 42.0 * sc);
        crate::pages::avatar(p, &mut pm, ax, ay, ad, s);
        let me = crate::lock::user();
        p.text_k(&mut pm, &me, (sx + 72.0) * s, (ay - 9.0) * s, 14.0 * s, text, 5);
        p.text_k(&mut pm, &crate::prefrail::version(), (sx + 72.0) * s, (ay + 10.0) * s, 11.0 * s, sub, 0);
        hits.push((sx + 8.0, top + 8.0, sw - 16.0, 64.0, Hit::Me));
    }
    // the search box (ui/Field.qml: a line round it in the accent while it's typed in)
    {
        let (fx, fy, fw) = (sx + 10.0, top + 78.0, sw - 20.0);
        let fk = st.motion.to(id("findf", 0), st.searching as u8 as f32, 160.0, OUT_CUBIC);
        boxed(&mut pm, fx, fy, fw, 40.0, 10.0, container, ow + (2.0 - ow) * fk, lerp(oc, accent, fk), s);
        // (what's typed arrives letter by letter, the caret gliding after it: typed.rs)
        let tid = id("typed-find", 0);
        let qe = p.typed_in(&mut pm, tid, &st.query, (fx + 14.0) * s, (fy + 20.0) * s, 12.0 * s, (fw - 14.0 - 36.0) * s, text, 0, false) / s;
        let ha = crate::typed::hint(tid, st.query.is_empty());
        if ha > 0.01 { p.text_k(&mut pm, "Search settings", (fx + 14.0) * s, (fy + 20.0) * s, 11.0 * s, crate::typed::faded(sub, ha), 0); }
        if st.searching { Painter::pill(&mut pm, (qe + 1.0 - ha) * s, (fy + 11.0) * s, 1.5 * s, 18.0 * s, 0.0, accent); }
        // (the magnifier turns into a cross once something's typed)
        let tk = st.motion.to(id("findx", 0), (!st.query.is_empty()) as u8 as f32, 200.0, OUT_CUBIC);
        let (ix, iy) = (fx + fw - 21.0, fy + 20.0);
        if tk < 0.99 { glyph_turn(p, &mut pm, "search", ix, iy, 18.0, alpha(lerp(sub, accent, fk), 1.0 - tk), s, false, 90.0 * tk, 1.0 - 0.5 * tk); }
        if tk > 0.01 { glyph_turn(p, &mut pm, "close", ix, iy, 18.0, alpha(sub, tk), s, false, -90.0 * (1.0 - tk), 0.5 + 0.5 * tk); hits.push((ix - 15.0, iy - 15.0, 30.0, 30.0, Hit::FindClear)); }
        hits.push((fx, fy, fw, 40.0, Hit::Search));
    }
    crate::draw::divider(&mut pm, (sx + 16.0) * s, (top + 126.0) * s, (sw - 32.0) * s, s, hair);
    let (lx, lw) = (sx + 8.0, sw - 16.0);
    // (the list's last row kept above its card's rounded bottom)
    let side_r = crate::draw::drawn_corner(16.0, sw, side_h).min(crate::draw::theme_corner(56.0, 6.0));
    let (list_top, list_bottom) = (top + 133.0, top + side_h - (side_r * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + 4.0).ceil().max(8.0));
    // (the list scrolls inside its card: what's above and below is kept, and put back after)
    let side_out = crate::draw::Outside::keep(&pm, list_top * s, list_bottom * s);
    let seen_y = |y: f32, hh: f32| y + hh > list_top && y < list_bottom;
    if let Some(k) = st.res_show.filter(|_| !rail) { st.res_show = None; st.side_scroll = reveal_to(k as f32 * 48.0, 48.0, st.side_scroll, list_bottom - list_top).min(st.max_side.max(0.0)); }
    // (drawn where it's gliding to; moved some other way, it's there at once)
    if (st.side_glide.to - st.side_scroll).abs() > 0.01 { st.side_glide.go(st.side_scroll, false); }
    let side_now = st.side_glide.now();
    if st.side_glide.moving() { st.motion.moving = true; }
    let mut y = list_top - side_now;
    if !st.query.trim().is_empty() {
        // what the search found, in the list's place
        if st.results.is_empty() { let t = "Nothing found"; let tw = p.width(t, 13.0 * s) / s; p.text_k(&mut pm, t, (lx + (lw - tw) / 2.0) * s, (y + 26.0) * s, 13.0 * s, sub, 0); }
        let results = st.results.clone();
        for (i, (tab, title, wher)) in results.iter().enumerate() {
            let e = st.motion.arrive(id("res", st.res_gen.wrapping_mul(1_000_003) ^ (id(title, 0) as usize) ^ (id(tab, 1) as usize)), 0.0, 1.0, (i as f32 * 22.0).min(220.0), 240.0, OUT_CUBIC);
            let ry = y + (1.0 - e) * 12.0;
            if seen_y(ry, 46.0) {
                let hk = st.motion.to(id("resh", i), (st.hover == Some(Hit::Result(i))) as u8 as f32, 160.0, OUT_CUBIC);
                if hk > 0.003 { Painter::pill(&mut pm, lx * s, ry * s, lw * s, 46.0 * s, 10.0 * s, alpha(high, hk * e)); }
                let icon = place(tab).map(|(c, _)| c.icon).unwrap_or("tune");
                glyph_f(p, &mut pm, icon, lx + 19.5, ry + 19.5, 19.0, alpha(sub, e), s, false);
                let room = (lw - 47.0) * s;
                let fit = |p: &mut Painter, t: &str, px: f32, k: u8| -> String { let mut t = t.to_string(); t = p.fit(&t, px, k, room); t };
                let t1 = fit(p, title, 12.0 * s, 5);
                p.text_k(&mut pm, &t1, (lx + 39.0) * s, (ry + 16.0) * s, 12.0 * s, alpha(text, e), 5);
                let t2 = fit(p, wher, 10.0 * s, 0);
                p.text_k(&mut pm, &t2, (lx + 39.0) * s, (ry + 31.0) * s, 10.0 * s, alpha(sub, e), 0);
                if e > 0.5 { hits.push((lx, ry, lw, 46.0, Hit::Result(i))); }
            }
            y += 48.0;
        }
    } else {
        st.side_step();
        let cur_cat = cats_now().iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab));
        for (ci, cat) in cats_now().iter().enumerate() {
            if cat.gap { crate::draw::divider(&mut pm, (lx + 10.0) * s, (y + 5.5) * s, (lw - 20.0) * s, s, hair); y += 13.0; }
            let cur = cur_cat == Some(ci);
            let many = cat.tabs.len() > 1;
            let hov = st.hover == Some(Hit::Cat(ci));
            let down = st.pressed == Some(Hit::Cat(ci));
            if seen_y(y, 44.0) {
                let hk = st.motion.to(id("cath", ci), hov as u8 as f32, 220.0, OUT_CUBIC);
                let ck = st.motion.to(id("catc", ci), cur as u8 as f32, 220.0, OUT_CUBIC);
                if cur && !many { Painter::pill(&mut pm, lx * s, y * s, lw * s, 44.0 * s, 10.0 * s, alpha(sel, ck)); }
                else if hk > 0.003 { Painter::pill(&mut pm, lx * s, y * s, lw * s, 44.0 * s, 10.0 * s, alpha(high, hk)); }
                // its icon's tile: the accent on the one you're in, a little bigger under the pointer
                let sc = st.motion.to(id("cats", ci), if down { 0.9 } else if hov && !cur { 1.08 } else { 1.0 }, 260.0, OUT_BACK);
                let ts = 30.0 * sc;
                let tile = lerp(alpha(highest, hk), accent, ck);
                if tile.alpha() > 0.003 { Painter::pill(&mut pm, (lx + 22.0 - ts / 2.0) * s, (y + 22.0 - ts / 2.0) * s, ts * s, ts * s, 8.0 * sc * s, tile); }
                glyph_f(p, &mut pm, cat.icon, lx + 22.0, y + 22.0, 19.0 * sc, lerp(text, on_accent, ck), s, cur);
                p.text_k(&mut pm, cat.title, (lx + 48.0) * s, (y + 22.0) * s, 13.0 * s, text, if cur { 5 } else { 0 });
                if many {
                    let rot = st.motion.to(id("catr", ci), if cur { 0.0 } else { -90.0 }, 380.0, OUT_CUBIC);
                    glyph_turn(p, &mut pm, "expand_more", lx + lw - 19.0, y + 22.0, 18.0, sub, s, false, rot, 1.0);
                }
                hits.push((lx, y, lw, 44.0, Hit::Cat(ci)));
            }
            y += 44.0;
            if many {
                // (how far open its pages are: unfolding, folding away)
                let k = st.side.open.get(ci).map_or(0.0, |t| t.now()).clamp(0.0, 1.0);
                y += 2.0 * k;
                if k > 0.001 {
                    let n = cat.tabs.len() as f32;
                    let pages_h = n * 34.0 + (n - 1.0) * 2.0;
                    let room = (pages_h + 4.0) * k;
                    let y_tabs = y;
                    // (cut where the fold is, as the shell clipped it)
                    let fold = (k < 0.999).then(|| crate::draw::Outside::keep(&pm, (y_tabs.max(list_top)) * s, ((y_tabs + room).min(list_bottom)).max(y_tabs.max(list_top)) * s));
                    Painter::pill(&mut pm, (lx + 21.0) * s, (y_tabs + 2.0) * s, 2.0 * s, (pages_h - 4.0) * s, 1.0 * s, hair);
                    // the open page's highlight where it's gliding, and its mark on the line,
                    // stretched between where it's coming from and going
                    if let Some((_, head, tail)) = st.side.glide.as_ref().filter(|g| g.0 == ci).map(|g| (g.0, g.1.now(), g.2.now())) {
                        Painter::pill(&mut pm, (lx + 30.0) * s, (y_tabs + 2.0 + tail) * s, (lw - 30.0) * s, 34.0 * s, 10.0 * s, sel);
                        Painter::pill(&mut pm, (lx + 20.0) * s, (y_tabs + 2.0 + head.min(tail) + 8.0) * s, 4.0 * s, (18.0 + (head - tail).abs()) * s, 2.0 * s, accent);
                    }
                    for (ti, t) in cat.tabs.iter().enumerate() {
                        let ty = y_tabs + 2.0 + ti as f32 * 36.0;
                        let on = t.0 == st.tab;
                        if seen_y(ty, 34.0) && ty < y_tabs + room {
                            let hk = st.motion.to(id("tabh", ci * 64 + ti), (!on && st.hover == Some(Hit::Tab(t.0))) as u8 as f32, 160.0, OUT_CUBIC);
                            if hk > 0.003 { Painter::pill(&mut pm, (lx + 30.0) * s, ty * s, (lw - 30.0) * s, 34.0 * s, 10.0 * s, alpha(high, 0.7 * hk)); }
                            p.text_k(&mut pm, t.1, (lx + 42.0 + 3.0 * hk) * s, (ty + 17.0) * s, 12.0 * s, if on { text } else { sub }, if on { 5 } else { 0 });
                            if k > 0.6 { hits.push((lx + 30.0, ty, lw - 30.0, 34.0, Hit::Tab(t.0))); }
                        }
                    }
                    if let Some(f) = fold { f.back(&mut pm, sx * s, (sx + sw) * s); }
                    y = y_tabs + room;
                }
            }
            y += 2.0;
        }
    }
    st.max_side = (y + side_now - list_bottom).max(0.0);
    side_out.back(&mut pm, 0.0, SIDE * s);
    (list_top, list_bottom)
    } else { (0.0, 0.0) };

    // (searching, and nothing on the page moves or changed: it's put there as it was)
    if lean { crate::preflooks::cross_under(p, &mut pm, wl, hl, s, st); }
    if more == Some(crate::preflooks::Look::Cards) { let ci = cats_now().iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab)).unwrap_or(0); crate::preflooks::cards(p, &mut pm, wl, hl, s, st, cats_now(), ci, &mut hits); }
    let side_edge = if isl || more.is_some() { 0.0 } else { SIDE };
    let split = (side_edge * s).ceil() as usize;
    if cached && progress >= 0.999 && kept_ok {
        if let Some((k, px, kept)) = st.page_kept.as_ref().filter(|k| k.0 == bg_key && k.1.len() == (w as usize - split) * h as usize * 4) {
            let _ = k;
            let (row, part) = (w as usize * 4, (w as usize - split) * 4);
            for (to, from) in pm.data_mut().chunks_exact_mut(row).zip(px.chunks_exact(part)) { to[split * 4..].copy_from_slice(from); }
            for h in hits.iter_mut() {
                if matches!(h.4, Hit::Cat(_) | Hit::Tab(_) | Hit::Result(_)) { let (a, b) = (h.1.max(list_top), (h.1 + h.3).min(list_bottom)); h.1 = a; h.3 = (b - a).max(0.0); }
            }
            hits.extend(kept.iter().cloned());
            if rail { let mut first = over_page(p, &mut pm, wl, hl, s, st); first.extend(hits); hits = first; }
            crate::prof::mark("side");
            return hits;
        }
    }
    let side_moving = std::mem::replace(&mut st.motion.moving, false);
    // ── the page: its banner, then its rows ──
    let geo = more.map(|l| crate::preflooks::geo(l, st, wl, hl));
    let (px0, pw) = st.guest.map_or(if let Some(g) = geo { (g.x, g.w) } else if isl { crate::prefisl::column(wl) } else { (SIDE + 12.0, wl - SIDE - 12.0 - PAD) }, |g| (g.0, g.2));
    if let Some((cat, tab)) = place(st.tab).filter(|_| own && !rail) {
        let pop = st.motion.arrive(id("banner", pgen), 0.0, 1.0, 0.0, 420.0, OUT_CUBIC);
        Painter::pill(&mut pm, (px0 + 4.0) * s, (top + 6.0) * s, 52.0 * s, 52.0 * s, 14.0 * s, accent);
        glyph_f(p, &mut pm, cat.icon, px0 + 30.0, top + 32.0, 28.0, on_accent, s, true);
        let tx = px0 + 72.0 + 14.0 * (1.0 - pop);
        let mut x2 = tx;
        if cat.tabs.len() > 1 && tab.1 != cat.title {
            let ex = p.text_k(&mut pm, cat.title, tx * s, (top + 22.0) * s, 20.0 * s, alpha(sub, pop), 0) / s;
            glyph_f(p, &mut pm, "chevron_right", ex + 18.0, top + 23.0, 20.0, alpha(sub, pop), s, false);
            x2 = ex + 36.0;
        }
        p.text_k(&mut pm, if cat.tabs.len() > 1 { tab.1 } else { cat.title }, x2 * s, (top + 22.0) * s, 20.0 * s, alpha(text, pop), 5);
        p.text_k(&mut pm, cat.desc, tx * s, (top + 46.0) * s, 13.0 * s, alpha(sub, pop), 0);
    }
    let (ptop, page_bottom) = if let Some(g) = geo { (g.top, g.bottom) } else { st.guest.map_or((if isl { crate::prefisl::PAGE_TOP } else { top + 76.0 }, if isl { hl - fw } else if rail {
        // (its column is far from the window's corners: down to the window's end, unless they're very round)
        hl - crate::draw::pad_v(22.0, wl, hl, px0.min(wl - px0 - pw) - 10.0, PAD)
    } else { hl - wm }), |g| (g.1, g.3)) };
    // (there, every box to press or type in has the one line round it, in a style without one too;
    // and a button is a step under the lit things)
    let (ow, oc) = if rail && ow <= 0.0 { (1.0, hair) } else { (ow, oc) };
    let btn = if rail { crate::prefrail::button_fill(p) } else { highest };
    let (sel, on_sel) = if rail { (acc_box, on_acc_box) } else { (sel, text) };
    let ctl_h = if rail { 38.0 } else { 40.0 };
    let top = if own && !rail { top } else { ptop };
    // (a row with the pages on top: no box of its own, its icon at the column's edge, a line to the
    // next; its words a size bigger. Where its icon, its words and its control's end are, the
    // words' sizes and their lines' height, and the least it's tall)
    let (row_ic, row_tx, row_end) = if rail { (18.0, 50.0, 0.0) } else { (31.0, 62.0, 14.0) };
    let (title_px, desc_px, desc_ln, title_ln, row_min) = if rail { (14.0, 12.0, 16.0, 18.0, if lean { 54.0 } else { 60.0 }) } else { (13.0, 11.0, 15.0, 17.0, 64.0) };
    let in_view = |y: f32, h: f32| y + h > ptop && y < page_bottom;
    crate::prof::mark("side");
    // (the page scrolls between its banner and the window's edge: a row half out never shows over them)
    let page_out = crate::draw::Outside::keep(&pm, ptop * s, page_bottom * s);
    // a page arriving: it fades in and slides up or down into place (the way you went through the
    // list), its rows rising one after another
    let page_op = st.motion.arrive(id("pageop", pgen), 0.0, 1.0, 0.0, 320.0, OUT_CUBIC);
    let page_in = st.motion.arrive(id("pagein", pgen), 0.0, 1.0, 0.0, 320.0, ENTER);
    let shift_all = st.page_dir * 28.0 * (1.0 - page_in);
    let mut before: Option<crate::draw::Buf> = (st.rising || page_op < 0.999).then(|| crate::draw::Buf::of(pm.as_ref().data()));
    let mut rising = page_op < 0.999;
    if st.pending_scroll || (st.glide.to - st.scroll).abs() > 0.01 { st.glide.go(st.scroll, false); }
    // (while it glides the page is a whole number of pixels from where it's going: every piece,
    // card and word then falls on the pixels as it will at rest, and what was worked out for one
    // picture (shadows, corners, letters) serves the next. In between pixels all of it was
    // worked out anew for each picture of a scroll)
    let page_now = { let (now, to) = (st.glide.now(), st.glide.to); if now == to { to } else { to - ((to - now) * s).round() / s } };
    if st.glide.moving() { st.motion.moving = true; }
    let rows = st.rows.clone();
    let lead = if let Some(g) = geo { g.lead } else if !rail { 0.0 } else if isl { crate::prefisl::LEAD } else { 0.0 };
    let start = ptop - page_now + lead;
    let mut y = start;
    let mut popup_at: Option<(usize, f32, f32, f32, f32)> = None;
    // (General → Location's box: the places found drop down under it)
    let mut city_box: Option<(f32, f32, f32, usize)> = None;
    let mut tip: Option<(f32, f32)> = None;
    let mut tip_says = "Back to default";
    st.slide_geo.clear();
    // (Monitors: the screen's rows on a card of their own, inset 12: drawn behind them first)
    let card_span = rows.iter().position(|r| matches!(r.ctl, Ctl::Custom("disp:card:start"))).zip(rows.iter().position(|r| matches!(r.ctl, Ctl::Custom("disp:card:end"))));
    let (mut pxo, mut pwo) = (px0, pw);
    let mut lay = isl.then(|| {
        let mut own = std::mem::take(&mut st.isl);
        let folds = std::mem::take(&mut st.folds);
        let l = crate::prefisl::Lay::new(&mut own, st.tab, &rows, px0, pw, start, &folds, |k, w| crate::barpage::part(p, None, k, px0, start, w, s, st, &mut Vec::new()));
        st.isl = own;
        st.folds = folds;
        l
    });
    let mut card_from: Option<f32> = None;
    if st.folds.moving() { st.motion.moving = true; }
    let mut run: Option<crate::preffold::Run> = None;
    for (i, r) in rows.iter().enumerate() {
        let rid = pgen.wrapping_mul(4096) + st.folds.slot(i);
        // (rows on their way in or out under a switch: drawn in full, cut where they've got to)
        let fk = st.folds.k(i);
        if run.as_ref().is_some_and(|q| !q.goes_on(fk) || lay.as_ref().is_some_and(|l| l.begins(&st.isl, i))) { if let Some(q) = run.take() { y = q.end(&mut pm, y, &mut hits, &mut st.folds, s); } }
        // (Islands: a group begins, on a piece of its own)
        if let Some((x, yy, w, h)) = lay.as_mut().and_then(|l| l.open(&mut st.isl, i, y, &mut st.folds)) {
            if h > 0.0 && in_view(yy - 24.0, h + 48.0) {
                crate::prefisl::piece(p, &mut pm, x, yy + shift_all, w, h, page_op * (lay.as_ref().map_or(1.0, |l| l.part()) * 3.0).min(1.0), s);
                st.isl.boxes.push([x, yy + shift_all, w, h]);
                // (its rows rise in over it, not over the forest)
                if let Some(b) = before.as_mut() { keep_part(b, &pm, x * s, (yy + shift_all) * s, w * s, h * s); }
            }
            let part = lay.as_ref().map_or(1.0, |l| l.part());
            (pxo, pwo, y) = crate::prefisl::inside(x, yy, w, h, r);
            st.folds.grew += (y - yy) * lay.as_ref().map_or(0.0, |l| l.by());
            y = yy + (y - yy) * part;
            // (a piece that begins with a line without a name: the piece's edge is that)
            if matches!(r.ctl, Ctl::Custom("line")) { continue; }
        }
        if fk.0 < 1.0 {
            if run.is_none() { run = Some(crate::preffold::Run::new(&pm, fk, st.folds.by(i), y, hits.len(), s)); }
            // (they unfold: they don't rise in as well)
            st.motion.set(id("rise", rid), 1.0);
        }
        // (inside the card: the rows 12 in on each side)
        let inside = card_span.is_some_and(|(a, b)| i > a && i < b);
        let (px0, pw) = if inside { (pxo + 12.0, pwo - 24.0) } else { (pxo, pwo) };
        // (its fill drawn at its first row, as tall as it came out last time; its height noted at its end)
        if card_span.is_some_and(|(a, _)| a == i) {
            card_from = Some(y);
            let h = CARD_H.with(|c| c.get());
            if h > 0.0 && in_view(y, h) { boxed(&mut pm, pxo, y + shift_all, pwo, h, 18.0, container, 0.0, container, s); }
        }
        if let (Some(top), Some((_, b))) = (card_from, card_span) {
            if b == i {
                let h = y - top + 8.0;
                if (CARD_H.with(|c| c.get()) - h).abs() > 0.5 { CARD_H.with(|c| c.set(h)); st.motion.moving = true; }
                card_from = None;
            }
        }
        // a heading between groups of rows (ui/SectionHead.qml)
        if matches!(r.ctl, Ctl::Head) {
            let sentence = crate::prefrail::sentence(r.title);
            let (mid, tall) = if rail && !sentence { crate::prefrail::heading(y <= start) } else { (20.0, 44.0) };
            y += 4.0;
            // (sent here (a module on the dock clicked): at the top of the page, what's under it below)
            if let Some((title, at, set)) = st.found.filter(|f| f.0 == r.title) {
                if at.elapsed().as_millis() as f32 > FOUND_MS { st.found = None; } else if (st.scroll - set).abs() <= 0.5 {
                    let want = (y + page_now - ptop - 8.0).max(0.0);
                    if (want - st.scroll).abs() > 0.5 { st.scroll = want; }
                    st.found = Some((title, at, st.scroll));
                    st.motion.moving = true;
                }
            }
            if in_view(y, 32.0) {
                let e = st.rise(i, id("rise", rid), ((y + page_now - ptop).max(0.0) * 0.15).min(120.0), 280.0);
                // (a whole sentence isn't a heading: as it's written)
                if rail && !sentence { crate::prefrail::head_words(p, &mut pm, r.title, px0, y - 4.0 + mid + (1.0 - e) * 16.0 + shift_all, pw, s, alpha(sub, e * page_op)); }
                else { p.text_k(&mut pm, r.title, (px0 + if rail { 0.0 } else { 8.0 }) * s, (y + 16.0 + (1.0 - e) * 16.0 + shift_all) * s, 12.0 * s, alpha(sub, e * page_op), 5); }
                if e < 0.999 { rising = true; }
            } else { st.motion.to(id("rise", rid), 1.0, 0.0, OUT_CUBIC); }
            y += tall - 4.0;
            continue;
        }
        // a text box by itself across the page (Style & colours: Find a colour theme)
        if let (true, Ctl::Field { placeholder }) = (r.title.is_empty(), r.ctl) {
            if in_view(y, 40.0) {
                let val = value(&st.v, &st.niri, r);
                let editing = st.editing.as_ref().filter(|(j, _)| *j == i).map(|(_, t)| t.clone());
                let fk = st.motion.to(id("fld", rid), editing.is_some() as u8 as f32, 160.0, OUT_CUBIC);
                let yy = y + shift_all;
                let keys_btn = (r.key == "keys:find").then(|| ["Press the keys…", "Press keys", crate::i18n::clear()].iter().map(|t| button_w(p, t, "keyboard", s)).fold(0.0, f32::max));
                boxed(&mut pm, px0, yy, (pw - keys_btn.map_or(0.0, |w| w + 8.0)).max(40.0), 40.0, 10.0, container, ow + (2.0 - ow) * fk, lerp(oc, accent, fk), s);
                let shown_t = editing.clone().unwrap_or_else(|| val.as_str().unwrap_or("").to_string());
                let empty = shown_t.is_empty();
                let ph = if r.key == "look:themefilter" { format!("{} ({})", crate::i18n::tr(placeholder), crate::pages::theme_count()) } else { placeholder.to_string() };
                // (Apps: All apps / Hidden beside the box)
                let pw = if r.key == "apps:find" || r.key == "appicon:find" {
                    // (App icons: every app, or those with an icon of yours)
                    let icons = r.key == "appicon:find";
                    let only = if icons { &crate::appicons::ONLY } else { &crate::pages::APPS_HIDDEN }.load(std::sync::atomic::Ordering::Relaxed);
                    let second = if icons { "Changed" } else { "Hidden" };
                    // (as wide as its words are in this language: Greek's ran out of the lit one)
                    let words = ["All apps", second].iter().map(|t| p.width_k(t, 11.0 * s, 5) / s).fold(0.0, f32::max);
                    let wide = ((words + 24.0) * 2.0 + 8.0).clamp(220.0, (pw - 120.0).max(220.0));
                    let sx = px0 + pw - wide;
                    boxed(&mut pm, sx, yy, wide, 40.0, 10.0, container, ow, oc, s);
                    let cell = (wide - 8.0) / 2.0;
                    for (k, (label, hit)) in [("All apps", Hit::Set(if icons { "appicon:only" } else { "apps:only" }, "0")), (second, Hit::Set(if icons { "appicon:only" } else { "apps:only" }, "1"))].into_iter().enumerate() {
                        let cx = sx + 4.0 + k as f32 * cell;
                        if (k == 1) == only { Painter::pill(&mut pm, cx * s, (yy + 4.0) * s, cell * s, 32.0 * s, 8.0 * s, sel); }
                        let tw = p.width_k(label, 11.0 * s, 5) / s;
                        p.text_k(&mut pm, label, (cx + (cell - tw) / 2.0) * s, (yy + 20.0) * s, 11.0 * s, text, if (k == 1) == only { 5 } else { 0 });
                        hits.push((cx, y, cell, 40.0, hit));
                    }
                    pw - wide - 8.0
                } else if let Some(wide) = keys_btn {
                    // (found by pressing its keys; or what was looked for taken out)
                    let rec = st.recording == Some(i);
                    let (label, icon) = if rec { ("Press the keys…", "keyboard") } else if empty { ("Press keys", "keyboard") } else { (crate::i18n::clear(), "close") };
                    let hit = Hit::FieldGo(i);
                    let k = st.motion.to(id("btnh", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                    let dn = st.motion.to(id("btnd", rid), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                    let (fill, ink) = if rec { (accent, on_accent) } else { (btn, text) };
                    button(p, &mut pm, px0 + pw - wide, yy + 20.0, wide, label, icon, fill, ink, k, dn, s);
                    hits.push((px0 + pw - wide, y, wide, 40.0, hit));
                    pw - wide - 8.0
                } else { pw };
                let tid = id("typed-box", i);
                let end = p.typed_in(&mut pm, tid, &shown_t, (px0 + 14.0) * s, (yy + 20.0) * s, 12.0 * s, (pw - 28.0).max(20.0) * s, text, 0, false) / s;
                let ha = crate::typed::hint(tid, empty);
                if ha > 0.01 { p.text_k(&mut pm, &ph, (px0 + 14.0) * s, (yy + 20.0) * s, 11.0 * s, crate::typed::faded(sub, ha), 0); }
                if editing.is_some() { Painter::pill(&mut pm, (end + 1.0 - ha) * s, (yy + 11.0) * s, 1.5 * s, 18.0 * s, 0.0, accent); }
                hits.push((px0, y, pw.max(40.0), 40.0, Hit::Field(i)));
            }
            y += 48.0;
            continue;
        }
        // a part of the page drawn by itself (the Bar page's cards, zones, previews)
        if let Ctl::Custom(kind) = r.ctl {
            // (the pages on top: a heading parts two groups by itself; a line alone gets room above)
            if !rail && kind.starts_with("name:") { continue; }
            if rail {
                // (a name with nothing under it says nothing)
                let next = rows.get(i + 1);
                if (is_line(r) || kind.starts_with("name:")) && next.is_none_or(|n| is_head(n) || is_line(n)) { continue; }
                // (every heading as the others are here, whatever it is in the list's look)
                let name = ["small:", "title:", "line:", "name:"].iter().find_map(|k| kind.strip_prefix(k));
                if let Some(t) = name {
                    let (mid, tall) = crate::prefrail::heading(y <= start);
                    // (a button on it: a little room before the first row)
                    let tall = if kind == "small:Clean up" { tall.max(mid + 18.0) } else { tall };
                    if in_view(y, tall) {
                        let e = st.rise(i, id("rise", rid), ((y + page_now - ptop).max(0.0) * 0.15).min(120.0), 280.0);
                        let at = y + mid + (1.0 - e) * 16.0 + shift_all;
                        let own = crate::pages::head_button(p, Some(&mut pm), kind, px0 + pw, at, e * page_op, st, &mut hits, s);
                        crate::prefrail::head_words(p, &mut pm, t.trim_start_matches('^'), px0, at, pw - own, s, alpha(sub, e * page_op));
                        if e < 0.999 { rising = true; }
                    } else { st.motion.to(id("rise", rid), 1.0, 0.0, OUT_CUBIC); }
                    y += tall;
                    continue;
                }
                // (a line of its own, without a name: straight across, a little room round it)
                if is_line(r) {
                    if in_view(y, 20.0) { Painter::pill_plain(&mut pm, px0 * s, (y + 9.0 + shift_all) * s, pw * s, s.max(1.0), 0.0, alpha(hair, page_op)); }
                    y += 19.0;
                    continue;
                }
            }
            let more = if isl { crate::prefisl::wider(kind) } else { 0.0 };
            let (px0, pw) = (px0 - more, pw + 2.0 * more);
            let ph = crate::barpage::part(p, None, kind, px0, y, pw, s, st, &mut Vec::new());
            if ph <= 0.0 { y += ph; continue; }
            if in_view(y - 20.0, ph + 40.0) {
                let e = st.rise(i, id("rise", rid), ((y + page_now - ptop).max(0.0) * 0.18).min(140.0), 240.0);
                let yy = y + (1.0 - e) * 16.0 + shift_all;
                crate::barpage::part(p, Some(&mut pm), kind, px0, yy, pw, s, st, &mut hits);
                if e * page_op < 0.999 {
                    if let Some(b) = &before { blend_back(&mut pm, b, (px0 - 4.0) * s, (yy - 4.0) * s, (pw + 8.0) * s, (ph + 8.0) * s, e * page_op); }
                    if e < 0.999 { rising = true; }
                }
            } else { st.motion.to(id("rise", rid), 1.0, 0.0, OUT_CUBIC); }
            y += ph + 8.0;
            continue;
        }
        let val = value(&st.v, &st.niri, r);
        // (Terminal: a setting is a line)
        if term && crate::prefterm::plain(r) && crate::pages::place(r.key, &st.niri, pw).is_none() && crate::pages::colour_slot(r.key).is_none() && crate::pages::plus(r.page, r.title).is_none() && crate::pages::before(r.key).is_none() {
            let rh = crate::prefterm::LINE;
            if st.hover.as_ref().and_then(Hit::row) == Some(i) { let t = desc_now(st, r, &val); st.says.push((i, t)); }
            if st.reveal == Some(i) {
                st.reveal = None;
                let want = reveal_to(y + page_now - ptop, rh, st.scroll, page_bottom - ptop);
                if (want - st.scroll).abs() > 0.5 { st.scroll = want; st.motion.moving = true; }
            }
            if let Some((title, at, set)) = st.found.filter(|f| f.0 == r.title) {
                if at.elapsed().as_millis() as f32 > FOUND_MS { st.found = None; } else {
                    if (st.scroll - set).abs() <= 0.5 {
                        let (top, view) = (y + page_now - ptop, page_bottom - ptop);
                        let want = if top + rh > st.scroll + view || top < st.scroll { (top - view * 0.22).max(0.0) } else { st.scroll };
                        if (want - st.scroll).abs() > 0.5 { st.scroll = want; }
                        st.found = Some((title, at, st.scroll));
                    }
                    if st.hover.is_none() { st.hover = Some(Hit::Over(i)); }
                    st.motion.moving = true;
                }
            }
            if in_view(y, rh) {
                let changed = row_changed(&st.v, r);
                if let Some(at) = crate::prefterm::row(p, &mut pm, i, r, (px0, y + rh / 2.0 + shift_all, pw), page_op, changed, s, st, &mut hits) { popup_at = Some(at); }
                if y >= ptop - 1.0 { st.in_view.push(i); }
            }
            y += rh;
            continue;
        }
        // (as the old page had it: a segmented control or a dropdown, and how wide)
        let was = crate::prefs_order::ctl(r.page, r.title);
        let seg = match (r.ctl, was) { (Ctl::Choice(_), _) if r.key.starts_with("anim:") || r.key.starts_with("mini:") => false, (Ctl::Choice(_), Some(w)) if w.2 == b'S' => true, (Ctl::Choice(_), Some(w)) if w.2 == b'D' => false, (Ctl::Choice(o), _) => segmented(p, o, s), _ => false };
        // (choices side by side that would leave their words no room: a list)
        let seg = seg && (!(isl || more.is_some()) || match r.ctl { Ctl::Choice(o) => pw - segmented_w(p, o, s) > 190.0, _ => true });
        let was_w = was.map(|w| w.3);
        // (a shortcut: its keys laid out first, as many lines as they take)
        let keys = matches!(r.ctl, Ctl::Keys).then(|| {
            let g = crate::keyspage::group(r.key).unwrap_or_default();
            let rec = (st.recording == Some(i) || st.bind_msg.as_ref().is_some_and(|m| m.0 == i && m.3)).then_some(st.rec_from.as_deref());
            let room = (pw - row_tx - row_end - 12.0 - 44.0 - p.width_k(r.title, title_px * s, 5) / s).max(pw * 0.45);
            let (l, lines) = crate::keyspage::lay(p, &g, rec, room, s);
            (g, l, lines, room)
        });
        let ctl_w = match r.ctl {
            Ctl::Gallery(_) | Ctl::Info | Ctl::Head | Ctl::Multi(_) | Ctl::Custom(_) => 0.0,
            Ctl::Toggle => if rail { crate::prefrail::SWITCH.0 } else { 52.0 },
            // (as wide as its longest words need, so it never changes as it's moved)
            Ctl::Number { from, to, step, unit, zero, .. } if rail => {
                let need = [number_text(from, unit, zero, step, from), number_text(to, unit, zero, step, from), zero.to_string()].iter().map(|t| p.width_k(t, 12.0 * s, 5) / s).fold(0.0, f32::max) + 22.0;
                (need + 8.0 + 160.0).clamp(240.0, was_w.unwrap_or(300.0).max(240.0))
            }
            Ctl::Number { .. } => was_w.unwrap_or(300.0),
            // (never narrower than its words: "Three columns", and many a translation)
            Ctl::Choice(o) if seg => { let need = segmented_w(p, o, s); was_w.map_or(need, |w| w.max(need.min(pw * 0.62))) }
            Ctl::Choice(_) => was_w.unwrap_or(240.0),
            Ctl::DynChoice(_) => if r.key.starts_with("menuown:") { 196.0 } else { was_w.unwrap_or(240.0) },
            Ctl::Field { .. } => was_w.unwrap_or(240.0) + if r.key == "general.avatar" { 50.0 + 46.0 } else { 0.0 },
            // (Islands: the city's button is its icon alone, as in the design)
            Ctl::FieldBtn { .. } if isl && r.key == "weather:city" => 170.0 + 6.0 + 44.0,
            Ctl::FieldBtn { label, icon, .. } => btn_field(r) + 6.0 + button_w(p, label, icon, s),
            Ctl::Button { label, .. } => { let b = crate::prefs_order::btn(r.page, r.title); button_w(p, b.map_or(label, |b| b.2), b.map_or("", |b| b.3), s) }
            Ctl::Buttons(list) => list.iter().map(|b| button_w(p, b.label, b.icon, s)).sum::<f32>() + 6.0 * (list.len().max(1) - 1) as f32,
            Ctl::Arrange => 190.0,
            Ctl::Keybind => 260.0,
            Ctl::Keys => keys.as_ref().map_or(0.0, |k| k.3 - k.1.iter().map(|e| e.x).fold(k.3, f32::min)),
        };
        let place = crate::pages::place(r.key, &st.niri, pw);
        let ctl_w = place.as_ref().map_or(ctl_w, |pl| pl.w);
        let changed = place.is_none() && row_changed(&st.v, r);
        let chk = st.motion.to(id("chg", rid), changed as u8 as f32, 260.0, OUT_BACK);
        let plus = crate::pages::plus(r.page, r.title);
        let colour = crate::pages::colour_slot(r.key);
        let bare = crate::pages::before(r.key);
        let slot_left = match &place { Some(pl) => px0 + pl.x, None => px0 + pw - row_end - ctl_w - if plus.is_some() { 48.0 } else { 0.0 } - if colour.is_some() { 130.0 } else { 0.0 } - if bare.is_some() { 42.0 } else { 0.0 } - if r.key.starts_with("menuown:") { 216.0 } else { 0.0 } };
        // (a menu's row: a little screen showing where that menu opens, before its two choices)
        let preview = r.key.strip_prefix("menuown:").filter(|_| place.is_none());
        let text_right = (if changed || r.key.starts_with("winop:") || r.key.starts_with("ownapp:") && r.key != "ownapp:add" || r.key.starts_with("apprule:") && r.key != "apprule:find" { slot_left - 40.0 } else { slot_left }) - 12.0 - if preview.is_some() { 76.0 } else { 0.0 };
        let text_room = (text_right - (px0 + row_tx)).max(80.0);
        // (what keys.py said of a change here, in place of the description)
        let said = st.bind_msg.as_ref().filter(|m| m.0 == i).map(|m| m.2.clone());
        let desc_t = said.clone().unwrap_or_else(|| desc_now(st, r, &val));
        if st.hover.as_ref().and_then(Hit::row) == Some(i) { st.says.push((i, desc_t.clone())); }
        // (Cross: a setting is its name; what it's for is said at the card's foot)
        let mut lines = if desc_t.is_empty() || (lean && said.is_none() && !matches!(r.ctl, Ctl::Info | Ctl::Multi(_)) && !matches!(r.ctl, Ctl::Button { act, .. } if act.starts_with("clean:")) && place.is_none()) { Vec::new() } else { wrap(p, &desc_t, desc_px * s, text_room * s, 6) };
        // (Edit colours: its words change with each colour set, its buttons with them. It keeps the
        // most lines it has had on this page, so the editor under it never moves as you pick)
        if r.title == "Edit colours" {
            thread_local! { static MOST: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((usize::MAX, 0)) }; }
            let most = MOST.with(|m| { let (k, n) = m.get(); let n = if k == rid { n.max(lines.len()) } else { lines.len() }; m.set((rid, n)); n });
            while lines.len() < most { lines.push(String::new()); }
        }
        // (a shortcut's keys being recorded, or its buttons under the pointer: what to do, in place
        // of its words, only when it takes no more lines than they did (the row never changes height))
        let mut hinted = false;
        if matches!(r.ctl, Ctl::Keybind | Ctl::Keys) {
            let most = lines.len().max(if st.recording == Some(i) { 1 } else { 0 });
            for h in key_hints(st, i, r.key, said.as_deref()) {
                let l = wrap(p, &h, desc_px * s, text_room * s, 6);
                if l.len() <= most { lines = l; hinted = true; break; }
            }
        }
        if let Some(l) = lay.as_mut() { if lines.len() > if text_room < 260.0 { 3 } else { 5 } || p.width_k(r.title, title_px * s, 0) > text_room * s { l.tight(&mut st.isl); } }
        let texts_h = title_ln + if lines.is_empty() { 0.0 } else { 2.0 + lines.len() as f32 * desc_ln };
        let rh = match &keys { Some(k) => (texts_h + 22.0).max(56.0).max(k.2 as f32 * crate::keyspage::LINE + 14.0), None => (texts_h + 24.0).max(row_min) };
        // (as rows come and go under a switch, one whose words need another line now grows into it)
        let rh = st.folds.tall(i, rh);
        // (a multi-pick: its chips in rows under the words, as many rows as they take)
        let multi: Vec<(String, String)> = if let Ctl::Multi(src) = r.ctl { multi_opts(src) } else { Vec::new() };
        // (the capture menu's tools: chips with icons in a box of their own under the row, as Capture.qml)
        let boxed_chips = matches!(r.ctl, Ctl::Multi("captools"));
        let chip_w = |p: &mut Painter, l: &str| if boxed_chips { p.width(l, 11.0 * s) / s + 17.0 + 6.0 + 28.0 } else { p.width(l, 12.0 * s) / s + 26.0 };
        let chip_rows = if multi.is_empty() { 0 } else {
            let (mut x, mut rows) = (0.0, 1);
            let room = if boxed_chips { pw - 20.0 } else { pw - 76.0 };
            for (_, l) in &multi { let w = chip_w(p, l); if x + w > room && x > 0.0 { rows += 1; x = 0.0; } x += w + 6.0; }
            rows
        };
        let pre = if matches!(r.ctl, Ctl::Arrange) { 230.0 } else if chip_rows > 0 && boxed_chips { 8.0 + chip_rows as f32 * 42.0 - 6.0 + 20.0 } else if chip_rows > 0 { chip_rows as f32 * 38.0 + 6.0 } else if let Ctl::Gallery(src) = r.ctl { gallery_height(src) } else { 0.0 };
        let (rh, ctl_mid) = match &place { Some(pl) => (pl.top + pl.h, pl.top + pl.h / 2.0), None => (rh + pre, rh / 2.0) };
        let row_y = y + place.as_ref().map_or(0.0, |pl| pl.dy);
        // (a row to bring into view: the page scrolled just far enough to show it whole)
        if st.reveal == Some(i) {
            st.reveal = None;
            let want = reveal_to(row_y + page_now - ptop, rh, st.scroll, page_bottom - ptop);
            if (want - st.scroll).abs() > 0.5 { st.scroll = want; st.motion.moving = true; }
        }
        // (a search result: the same, again as long as what's above it still grows (pictures and
        // lists read in), unless you've scrolled since. Then the ring, below)
        let mut found_k = 0.0;
        if let Some((title, at, set)) = st.found.filter(|f| f.0 == r.title) {
            let age = at.elapsed().as_millis() as f32;
            if age > FOUND_MS { st.found = None; } else {
                if (st.scroll - set).abs() <= 0.5 {
                    // (well up the page, not at its bottom edge: what belongs to it is often below it)
                    let (top, view) = (row_y + page_now - ptop, page_bottom - ptop);
                    let want = if top + rh > st.scroll + view || top < st.scroll { (top - view * 0.22).max(0.0) } else { st.scroll };
                    if (want - st.scroll).abs() > 0.5 { st.scroll = want; }
                    st.found = Some((title, at, st.scroll));
                }
                found_k = ((FOUND_MS - age) / 500.0).clamp(0.0, 1.0);
                st.motion.moving = true;
            }
        }
        if in_view(row_y - 30.0, rh + 60.0) {
            // (rising in: 16 px up into place as it fades in, later the further down the page it is)
            let e = st.rise(i, id("rise", rid), ((row_y + page_now - ptop).max(0.0) * 0.18).min(140.0), 240.0);
            let op = e * page_op;
            let y = row_y + (1.0 - e) * 16.0 + shift_all;
            let hov = st.hover.as_ref().is_some_and(|h| h.row() == Some(i)) || st.popup == Some(i);
            let hk = st.motion.to(id("rowh", rid), hov as u8 as f32, 160.0, OUT_CUBIC);
            // (a row just found by the search: a ring in the accent for a moment)
            let hits_before = hits.len();
            if let Some(pl) = &place {
                // (a card's first line: its box, what it is; a line under it: its words before the control)
                if pl.head {
                    Painter::pill(&mut pm, px0 * s, y * s, pw * s, pl.card * s, 16.0 * s, container);
                    p.text_k(&mut pm, r.title, (px0 + 16.0) * s, (y + pl.top + 11.0) * s, 13.0 * s, text, 5);
                    p.text_k(&mut pm, r.desc, (px0 + 16.0) * s, (y + pl.top + 29.0) * s, 11.0 * s, sub, 0);
                } else { p.text_k(&mut pm, pl.label, (slot_left - 72.0) * s, (y + ctl_mid) * s, 11.0 * s, sub, 0); }
            } else {
            // (a shortcut whose keys are being recorded: ringed in the accent; so is the one the keyboard is on)
            let keyed = st.kb == Some(i) && hov;
            let (ow, oc) = if st.recording == Some(i) { (ow.max(1.5), accent) } else if found_k > 0.0 { (ow.max(1.5), lerp(oc, accent, found_k)) } else if keyed { (ow.max(1.5), accent) } else { (ow, oc) };
            let bh = if boxed_chips { rh - pre } else { rh };
            if rail {
                // (lit under the pointer, a little past the column at both ends; ringed as the boxes are)
                let ringed = st.recording == Some(i) || found_k > 0.0 || keyed;
                if hk > 0.003 || ringed { boxed(&mut pm, px0 - 10.0, y, pw + 20.0, bh, 12.0, alpha(container, hk), if ringed { ow } else { 0.0 }, if found_k > 0.0 { alpha(accent, found_k) } else { oc }, s); }
                // (a part that isn't there now doesn't come between two rows)
                let next = rows[i + 1..].iter().find(|n| match n.ctl { Ctl::Custom(k) => !k.is_empty() && (is_head(n) || is_line(n) || crate::barpage::part(p, None, k, px0, y, pw, s, st, &mut Vec::new()) > 0.0), _ => true });
                if next.is_some_and(|n| !matches!(n.ctl, Ctl::Head | Ctl::Custom(_)) && !n.title.is_empty()) { Painter::pill_plain(&mut pm, (px0 + row_tx) * s, (y + rh) * s, (pw - row_tx) * s, s.max(1.0), 0.0, hair); }
            } else if scenic {
                crate::prefisl::pane(&mut pm, px0, y, pw, bh, 12.0, lerp(high, highest, 0.55 * hk), s);
                if ow > 0.0 { boxed(&mut pm, px0, y, pw, bh, 12.0, tiny_skia::Color::TRANSPARENT, ow, oc, s); }
            } else { boxed(&mut pm, px0, y, pw, bh, 12.0, lerp(high, highest, 0.55 * hk), ow, oc, s); }
            let bk = st.motion.to(id("rowb", rid), hov as u8 as f32, 260.0, OUT_BACK);
            // (an app's row (its own opacity): the app's icon there, and a cross that takes it off the list)
            let app = r.key.strip_prefix("winop:").or_else(|| r.key.strip_prefix("apprule:").filter(|k| *k != "find")).or_else(|| r.key.strip_prefix("ownapp:").filter(|k| *k != "add"));
            match app.and_then(|id| crate::pages::app_icon(p, &crate::winalpha::app_named(id).1, (30.0 * s).round() as u32)) {
                Some(ic) => crate::draw::blit_over(&mut pm, &ic, ((px0 + row_ic) * s - ic.width() as f32 / 2.0).round() as i32, ((y + ctl_mid) * s - ic.height() as f32 / 2.0).round() as i32, None),
                None => {
                    // (Default apps, Refresh pressed: the icon goes, and comes back with the lists)
                    let there = if defapp_row(r.key) { let (k, on) = defapps_shown(i); if on { st.motion.moving = true; } k } else { 1.0 };
                    if there > 0.01 { bubble(p, &mut pm, crate::pages::icon(r.page, r.title, &st.v).unwrap_or(r.icon), px0 + row_ic, y + ctl_mid, if rail { 36.0 } else { 38.0 }, if rail { 10.0 } else { 14.0 }, alpha(if rail { lerp(container, highest, hk) } else { highest }, there.min(1.0)), alpha(text, there.min(1.0)), s, -6.0 * bk, (1.0 + 0.1 * bk) * (0.5 + 0.5 * there)); }
                }
            }
            if app.is_some() {
                let (bx, by) = (slot_left - 40.0, y + ctl_mid - 16.0);
                let hot = st.hover == Some(Hit::Revert(i));
                let rk = st.motion.to(id("rev", rid), hot as u8 as f32, 160.0, OUT_CUBIC);
                if rk > 0.003 { Painter::pill(&mut pm, bx * s, by * s, 32.0 * s, 32.0 * s, 10.0 * s, alpha(highest, rk)); }
                glyph_f(p, &mut pm, "close", bx + 16.0, by + 16.0, 18.0, lerp(sub, text, rk), s, false);
                hits.push((bx, by, 32.0, 32.0, Hit::Revert(i)));
                if hot { tip = Some((bx + 16.0, by - 6.0)); tip_says = "Take it off the list"; }
            }
            let t0 = y + (rh - pre - texts_h) / 2.0;
            if let Some(mid) = preview {
                let (edge, (mx, my, mw, mh), joined) = crate::pages::menu_preview(&st.v, mid);
                let (sw, sh) = (62.0, 38.0);
                let (sx, sy) = (text_right + 12.0, y + ctl_mid - sh / 2.0);
                Painter::pill(&mut pm, sx * s, sy * s, sw * s, sh * s, 5.0 * s, alpha(container, op));
                // (the bar along its edge)
                // (in the screen's inner box, 2 px in from its rim: as thick as menu_preview counts it)
                let (iw0, ih0) = (sw - 4.0, sh - 4.0);
                let (tx, ty) = (crate::pages::PREVIEW_BAR.0 * iw0, crate::pages::PREVIEW_BAR.1 * ih0);
                let (bx, by, bw, bh) = match edge.as_str() { "bottom" => (0.0, ih0 - ty, iw0, ty), "left" => (0.0, 0.0, tx, ih0), "right" => (iw0 - tx, 0.0, tx, ih0), _ => (0.0, 0.0, iw0, ty) };
                let ink = lerp(highest, sub, 0.75);
                Painter::pill(&mut pm, (sx + 2.0 + bx) * s, (sy + 2.0 + by) * s, bw * s, bh * s, 1.5 * s, alpha(ink, op));
                // (the menu: glides to where a new choice puts it)
                let gx = st.motion.to(id("mpvx", rid), mx, 260.0, OUT_CUBIC);
                let gy = st.motion.to(id("mpvy", rid), my, 260.0, OUT_CUBIC);
                let (ix, iy) = (sx + 2.0 + gx * (sw - 4.0), sy + 2.0 + gy * (sh - 4.0));
                let (iw, ih) = (mw * (sw - 4.0), mh * (sh - 4.0));
                Painter::pill(&mut pm, ix * s, iy * s, iw * s, ih * s, if joined { 1.5 } else { 2.5 } * s, alpha(accent, op * if joined { 0.9 } else { 1.0 }));
                crate::prefs::boxed(&mut pm, sx, sy, sw, sh, 5.0, tiny_skia::Color::TRANSPARENT, 1.0, alpha(lerp(highest, sub, 0.25), op), s);
            }
            let mut title = r.title.to_string();
            let title_room = (text_room - if changed { 14.0 } else { 0.0 }) * s;
            title = p.fit(&title, title_px * s, 5, title_room);
            let te = p.text_k(&mut pm, &title, (px0 + row_tx) * s, (t0 + title_ln / 2.0) * s, title_px * s, text, if rail { 0 } else { 5 }) / s;
            // changed from its default: a dot by its title, and a button that puts it back
            if chk > 0.01 {
                let d = 7.0 * chk.min(1.3);
                Painter::pill(&mut pm, (te + 6.0 + 3.5 - d / 2.0) * s, (t0 + 9.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, accent);
                let (bx, by) = (slot_left - 40.0, y + ctl_mid - 16.0);
                let rh_ = st.hover == Some(Hit::Revert(i));
                let rk = st.motion.to(id("rev", rid), rh_ as u8 as f32, 160.0, OUT_CUBIC);
                let sc = 0.5 + 0.5 * chk.min(1.0);
                if rk > 0.003 { Painter::pill(&mut pm, (bx + 16.0 - 16.0 * sc) * s, (by + 16.0 - 16.0 * sc) * s, 32.0 * sc * s, 32.0 * sc * s, 10.0 * s, alpha(highest, rk)); }
                // (the old shell left its room but never showed it: here it shows while the pointer's on the row)
                let seen = st.motion.to(id("revs", rid), hov as u8 as f32, 160.0, OUT_CUBIC);
                if seen > 0.01 { glyph_turn(p, &mut pm, "settings_backup_restore", bx + 16.0, by + 16.0, 19.0, alpha(lerp(sub, accent, rk), chk.min(1.0) * seen), s, false, 0.0, sc); }
                if changed { hits.push((bx, by, 32.0, 32.0, Hit::Revert(i))); if rh_ { tip = Some((bx + 16.0, by - 6.0)); } }
            }
            for (k, l) in lines.iter().enumerate() { p.text_k(&mut pm, l, (px0 + row_tx) * s, (t0 + title_ln + 2.0 + desc_ln / 2.0 + k as f32 * desc_ln) * s, desc_px * s, if said.is_some() { danger } else if hinted && st.recording == Some(i) { accent } else { sub }, 0); }
            }
            let mid = y + ctl_mid;
            // (a colour picker's button beside the control: before it, or after)
            let cx = if let Some((ck, before, _)) = colour {
                let bx = if before { slot_left } else { slot_left + ctl_w + 10.0 };
                let code = st.cpick.as_ref().filter(|c| c.key == ck).map(|c| c.code()).unwrap_or_else(|| value(&st.v, &st.niri, &Row { key: ck, ..**r }).as_str().unwrap_or("#ffffff").to_string());
                // (a named colour, or none (the accent): its code as it shows now)
                // (the dock's, not picked: the colour it has, not the accent)
                let code = match ck {
                    "colour:dock.colour" if code.is_empty() => crate::pages::hex_of(p.colors.card),
                    "colour:dock.outlineColour" if code.is_empty() => crate::pages::hex_of(crate::dock::line_now(&p.colors, crate::dock::own_colour(&st.v["dock"]))),
                    _ => crate::pages::colour_code(p, &code),
                };
                st.cp_shown.insert(i, code.clone());
                let open = st.cpick.as_ref().is_some_and(|c| c.row == i);
                crate::cpick::button(p, &mut pm, bx, mid, &code, st.hover == Some(Hit::CpOpen(i)), open, s);
                hits.push((bx, mid - 18.0, 120.0, 36.0, Hit::CpOpen(i)));
                st.cp_rects.insert(i, (bx, mid - 18.0, 120.0, 36.0));
                if open { if let Some(c) = &mut st.cpick { c.at = (bx, mid - 18.0, 120.0, 36.0); } }
                if before { slot_left + 130.0 } else { slot_left }
            } else { slot_left };
            let cx = if let Some((icon, act)) = bare {
                let hit = Hit::Set("act", act);
                let hk = st.motion.to(id("bareh", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                if hk > 0.003 { Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, 36.0 * s, 36.0 * s, 10.0 * s, alpha(high, hk)); }
                glyph_f(p, &mut pm, icon, cx + 18.0, mid, 20.0, text, s, false);
                hits.push((cx, mid - 18.0, 36.0, 36.0, hit));
                cx + 42.0
            } else { cx };
            if let Some(act) = plus {
                let hit = Hit::Set("act", act);
                let bx = px0 + pw - row_end - 40.0;
                let hk = st.motion.to(id("plush", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                let dn = st.motion.to(id("plusd", rid), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                button(p, &mut pm, bx, mid, 40.0, "", "add", btn, text, hk, dn, s);
                hits.push((bx, mid - 20.0, 40.0, 40.0, hit));
            }
            match r.ctl {
                Ctl::Gallery(src) => {
                    let side = if rail { 0.0 } else { 14.0 };
                    let (gx, gy, gw) = (px0 + side, y + rh - pre, pw - 2.0 * side);
                    let boxes = gallery_boxes(src, gx, gy, gw);
                    let hub = src == "hubwin";
                    let now = if hub { crate::cc::hublook::name(&st.v) } else { crate::prefrail::look(&st.v) };
                    let group = if hub { "hub look" } else { "settings look" };
                    let cur = dyn_opts(src).iter().position(|l| matches!(l.0, Lit::S(id) if id == now));
                    let tiles: Vec<crate::pick::Tile> = boxes.iter().map(|b| crate::pick::tile(group, b.0, cur == Some(b.0), st.hover == Some(Hit::Opt(i, b.0)))).collect();
                    // (its cards drawn once and kept, until the colours change: drawing all of them
                    // again for every move of the pointer made the page drag. Only the one picked,
                    // and one on its way, is drawn itself)
                    let key = format!("{src} {gw} {s} {} {:?}", p.colors.text_hex, accent);
                    let m = 4.0;
                    let still = |t: &crate::pick::Tile| t.k <= 0.001 && t.hov <= 0.001;
                    GALLERY.with(|g| {
                        let mut g = g.borrow_mut();
                        if g.as_ref().is_none_or(|c| c.0 != key) {
                            let (cw, ch) = (((gw + 2.0 * m) * s).ceil() as u32, ((pre + 2.0 * m) * s).ceil() as u32);
                            if let Some(mut px) = tiny_skia::Pixmap::new(cw.max(1), ch.max(1)) {
                                let mut cpm = px.as_mut();
                                for (k, bx, by, bw, bh) in &boxes { crate::preflooks::mini(p, &mut cpm, src, *k, bx - gx + m, by - gy + m, *bw, *bh, s, 0.0, 0.0); }
                                *g = Some((key.clone(), px));
                            }
                        }
                        let Some((_, px)) = g.as_ref() else { return };
                        for ((_, bx, by, bw, bh), _) in boxes.iter().zip(&tiles).filter(|b| still(b.1)) {
                            let clip = (((bx - m) * s).max(px0 * s - m * s) as i32, ((by - m) * s).max(ptop * s) as i32, ((bx + bw + m) * s) as i32, ((by + bh + m) * s).min(page_bottom * s) as i32);
                            crate::draw::blit_over(&mut pm, px, ((gx - m) * s).round() as i32, ((gy - m) * s).round() as i32, Some(clip));
                        }
                    });
                    let mut on = None;
                    for ((k, bx, by, bw, bh), t) in boxes.iter().zip(&tiles) {
                        if cur == Some(*k) { on = Some((*bx, *by, *bw, *bh)); }
                        if !still(t) { t.draw(&mut pm, (*bx, *by, *bw, *bh), s, |pm| crate::preflooks::mini(p, pm, src, *k, *bx, *by, *bw, *bh, s, t.k, t.hov)); }
                    }
                    crate::pick::ring(&mut pm, group, on, (gx, gy), 14.0, 2.0, accent, s);
                    for (k, bx, by, bw, bh) in boxes { if in_view(by, bh) { hits.push((bx, by, bw, bh, Hit::Opt(i, k))); } }
                }
                Ctl::Multi(_) if boxed_chips => {
                    let on = multi_on(&st.v, r.key);
                    let by = y + rh - pre + 8.0;
                    Painter::pill(&mut pm, px0 * s, by * s, pw * s, (pre - 8.0) * s, 12.0 * s, high);
                    let (mut x, mut yy) = (px0 + 10.0, by + 10.0);
                    for (k, (id, l)) in multi.iter().enumerate() {
                        let w = chip_w(p, l);
                        if x + w > px0 + pw - 10.0 && x > px0 + 10.0 { x = px0 + 10.0; yy += 42.0; }
                        let picked = on.contains(id);
                        let hovc = st.hover == Some(Hit::Multi(i, k));
                        Painter::pill(&mut pm, x * s, yy * s, w * s, 36.0 * s, 10.0 * s, if picked { acc_box } else if hovc { crate::draw::lerp(highest, text, 0.08) } else { highest });
                        let icon = if picked { "check" } else { match id.as_str() { "copy" => "content_copy", "edit" => "edit", "pin" => "push_pin", "text" => "document_scanner", _ => "qr_code_scanner" } };
                        glyph_f(p, &mut pm, icon, x + 14.0 + 8.5, yy + 18.0, 17.0, if picked { on_acc_box } else { text }, s, false);
                        p.text_k(&mut pm, l, (x + 14.0 + 17.0 + 6.0) * s, (yy + 18.0) * s, 11.0 * s, if picked { on_acc_box } else { text }, if picked { 5 } else { 0 });
                        hits.push((x, yy, w, 36.0, Hit::Multi(i, k)));
                        x += w + 6.0;
                    }
                }
                Ctl::Multi(_) => {
                    let on = multi_on(&st.v, r.key);
                    let (mut x, mut yy) = (px0 + row_tx, y + rh - pre);
                    for (k, (id, l)) in multi.iter().enumerate() {
                        let w = p.width(l, 12.0 * s) / s + 26.0;
                        if x + w > px0 + pw - row_end && x > px0 + row_tx { x = px0 + row_tx; yy += 38.0; }
                        let picked = on.contains(id);
                        // (picked as the segmented choices are: on the text colour)
                        Painter::pill(&mut pm, x * s, yy * s, w * s, 32.0 * s, 16.0 * s, if picked { text } else if st.hover == Some(Hit::Multi(i, k)) { crate::draw::lerp(highest, text, 0.1) } else { highest });
                        p.text_k(&mut pm, l, (x + 13.0) * s, (yy + 16.0) * s, 12.0 * s, if picked { solid(card) } else { text }, if picked { 5 } else { 0 });
                        hits.push((x, yy, w, 32.0, Hit::Multi(i, k)));
                        x += w + 6.0;
                    }
                }
                Ctl::Arrange => {
                    if st.arr.dirty {
                        for (k, (label, hit)) in [("Undo", Hit::ArrUndo), ("Apply", Hit::ArrApply)].into_iter().enumerate() {
                            let bx = cx + k as f32 * 96.0;
                            let prim = hit == Hit::ArrApply;
                            Painter::pill(&mut pm, bx * s, (mid - 18.0) * s, 90.0 * s, 36.0 * s, 10.0 * s, if prim { accent } else if st.hover == Some(hit.clone()) { text } else { highest });
                            let tw = p.width(label, 13.0 * s) / s;
                            p.text_k(&mut pm, label, (bx + (90.0 - tw) / 2.0) * s, mid * s, 13.0 * s, if prim { on_accent } else if st.hover == Some(hit.clone()) { solid(card) } else { text }, 0);
                            hits.push((bx, mid - 18.0, 90.0, 36.0, hit));
                        }
                    }
                    // the screens, fitted into the area under the title
                    // (monitors are rectangles, in every style)
                    let _plain = crate::draw::plain();
                    let side = if rail { 0.0 } else { 20.0 };
                    let (ax, ay, aw, ah) = (px0 + side, y + rh - pre - 4.0, pw - 2.0 * side, pre - 16.0);
                    Painter::pill(&mut pm, ax * s, ay * s, aw * s, ah * s, 12.0 * s, container);
                    let l = st.arr.screens.clone();
                    if !l.is_empty() {
                        let (minx, miny, maxx, maxy) = l.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, s| (a.0.min(s.1), a.1.min(s.2), a.2.max(s.1 + s.3), a.3.max(s.2 + s.4)));
                        // (while dragging the view stays put)
                        if st.arr.drag.is_none() {
                            let k = ((aw - 40.0) / (maxx - minx).max(1.0)).min((ah - 30.0) / (maxy - miny).max(1.0));
                            st.arr.view = (k, ax + (aw - (maxx - minx) * k) / 2.0 - minx * k, ay + (ah - (maxy - miny) * k) / 2.0 - miny * k);
                        }
                        let (k, x0, y0) = st.arr.view;
                        // where the one dragged will land: an outline, brighter once it's snapped there
                        if let (Some((gx, gy, near)), Some((dj, _, _))) = (st.arr.ghost, st.arr.drag) {
                            if let Some(g) = l.get(dj) {
                                let (gx, gy, gw, gh) = (x0 + gx * k, y0 + gy * k, g.3 * k, g.4 * k);
                                Painter::pill(&mut pm, gx * s, gy * s, gw * s, gh * s, 8.0 * s, alpha(accent, if near { 0.9 } else { 0.45 }));
                                Painter::pill(&mut pm, (gx + 2.0) * s, (gy + 2.0) * s, (gw - 4.0) * s, (gh - 4.0) * s, 6.0 * s, container);
                                Painter::pill(&mut pm, (gx + 2.0) * s, (gy + 2.0) * s, (gw - 4.0) * s, (gh - 4.0) * s, 6.0 * s, alpha(accent, if near { 0.16 } else { 0.08 }));
                            }
                        }
                        let dragging = st.arr.drag.is_some();
                        for (j, sc) in l.iter().enumerate() {
                            let (rx, ry, rw, rh2) = (x0 + sc.1 * k, y0 + sc.2 * k, sc.3 * k, sc.4 * k);
                            // (let go, or the view fitted again: each glides to its place; while
                            // dragging they're where they are)
                            // (kept from the area's corner, so scrolling the page moves them at once)
                            let (rx, ry) = if dragging { st.motion.set(id("arrx", j), rx - ax); st.motion.set(id("arry", j), ry - ay); (rx, ry) }
                                else { (ax + st.motion.to(id("arrx", j), rx - ax, 250.0, STANDARD), ay + st.motion.to(id("arry", j), ry - ay, 250.0, STANDARD)) };
                            let held = st.arr.drag.is_some_and(|d| d.0 == j);
                            let hov = st.hover == Some(Hit::Screen(j));
                            // (the one being set up below: outlined in the accent)
                            let picked = DISPLAY_PICK.lock().map(|p| if p.is_empty() { j == 0 } else { *p == sc.0 }).unwrap_or(false);
                            // (an outline drawn as one, not a box of its colour under the card: a see-through
                            // card let the whole box show, the picked screen a solid block of the accent.
                            // Picked or held: the accent's outline, and only a faint tint of it inside)
                            // (just turned: the card spins round to its new way, as the monitor
                            // itself does; its name stays upright over it)
                            // (not in a window's opening picture, where nothing inside moves: once it's open)
                            if !st.motion.instant { if let Some(d) = st.arr.spin_new.remove(&sc.0) { st.arr.spin.insert(sc.0.clone(), d); st.motion.set(id("arrspin", j), 0.0); } }
                            let e = if st.motion.instant { None } else { st.arr.spin.get(&sc.0).copied().map(|d| (d, st.motion.to(id("arrspin", j), 1.0, 560.0, OUT_CUBIC))) };
                            let line = if held || picked { accent } else if hov { highest } else { high };
                            let drawn_turned = match e {
                                Some((d, e)) if e < 0.999 => {
                                    // (the card drawn upright on its own, then put on the page turned)
                                    let pad = 4.0;
                                    let (bw_, bh_) = (((rw + 2.0 * pad) * s).ceil() as u32, ((rh2 + 2.0 * pad) * s).ceil() as u32);
                                    match crate::draw::scratch(bw_.max(1), bh_.max(1)) {
                                        Some(mut layer) => {
                                            {
                                                let mut lm = layer.as_mut();
                                                Painter::outlined(&mut lm, pad * s, pad * s, rw * s, rh2 * s, 8.0 * s, card, 2.0 * s, line);
                                                if held || picked { Painter::pill(&mut lm, (pad + 2.0) * s, (pad + 2.0) * s, (rw - 4.0) * s, (rh2 - 4.0) * s, 6.0 * s, alpha(accent, if held { 0.16 } else { 0.10 })); }
                                            }
                                            let (cxp, cyp) = ((rx + rw / 2.0) * s, (ry + rh2 / 2.0) * s);
                                            let t = tiny_skia::Transform::from_translate((rx - pad) * s, (ry - pad) * s).post_rotate_at(-d * (1.0 - e), cxp, cyp);
                                            pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
                                            true
                                        }
                                        None => false,
                                    }
                                }
                                Some(_) => { st.arr.spin.remove(&sc.0); false }
                                None => false,
                            };
                            if !drawn_turned {
                                Painter::outlined(&mut pm, rx * s, ry * s, rw * s, rh2 * s, 8.0 * s, card, 2.0 * s, line);
                                if held || picked { Painter::pill(&mut pm, (rx + 2.0) * s, (ry + 2.0) * s, (rw - 4.0) * s, (rh2 - 4.0) * s, 6.0 * s, alpha(accent, if held { 0.16 } else { 0.10 })); }
                            }
                            let fg = text;
                            let tw = p.width(&sc.0, 13.0 * s) / s;
                            p.text_k(&mut pm, &sc.0, (rx + (rw - tw) / 2.0) * s, (ry + rh2 / 2.0 - 7.0) * s, 13.0 * s, fg, 5);
                            // (how it's turned, when it is)
                            let turn = st.arr.turns.get(&sc.0).copied().unwrap_or(0);
                            // (on one line when the card is wide enough; a narrow one (a screen on
                            // its side): the turn on a line of its own, or left out)
                            let size = format!("{} × {}", sc.3.round(), sc.4.round());
                            let how = if turn == 0 { String::new() } else { crate::i18n::tr(TURNS[turn.clamp(0, 7) as usize].1).to_string() };
                            let one = if how.is_empty() { size.clone() } else { format!("{size} · {how}") };
                            let (fits_one, fits_how) = (p.width(&one, 10.5 * s) / s <= rw - 10.0, p.width(&how, 10.5 * s) / s <= rw - 10.0);
                            let lines: Vec<&str> = if how.is_empty() || fits_one { vec![&one] } else if fits_how && rh2 > 70.0 { vec![&size, &how] } else { vec![&size] };
                            for (n, t) in lines.iter().enumerate() {
                                let dw = p.width(t, 10.5 * s) / s;
                                p.text_k(&mut pm, t, (rx + (rw - dw) / 2.0) * s, (ry + rh2 / 2.0 + 10.0 + n as f32 * 13.0) * s, 10.5 * s, sub, 0);
                            }
                            hits.insert(0, (rx, ry, rw, rh2, Hit::Screen(j)));
                        }
                    }
                }
                Ctl::Head | Ctl::Info | Ctl::Custom(_) => {}
                // ui/Toggle.qml: 52 × 32, its knob growing and sliding over as it goes on
                Ctl::Toggle => {
                    let on = val.as_bool().unwrap_or(false);
                    // (held and dragged: the knob where the pointer has it, its colour going along)
                    let held = st.tdrag.filter(|d| d.0 == i && d.4).map(|d| d.3);
                    if let Some(f) = held { st.motion.set(id("togx", rid), f); st.motion.set(id("togc", rid), f); }
                    let goal = held.unwrap_or(on as u8 as f32);
                    let kx = st.motion.to(id("togx", rid), goal, 260.0, STANDARD);
                    let kc = st.motion.to(id("togc", rid), goal, 200.0, OUT_CUBIC);
                    st.tog_geo.insert(i, cx);
                    let (tw, th) = if rail { crate::prefrail::SWITCH } else { (52.0, 32.0) };
                    boxed(&mut pm, cx, mid - th / 2.0, tw, th, th / 2.0, lerp(highest, accent, kc), 2.0 * (1.0 - kc), alpha(faint, 1.0 - kc), s);
                    let d = if rail { 14.0 + 8.0 * kc } else { 16.0 + 8.0 * kc };
                    let x = if rail { cx + th / 2.0 + (tw - th) * kx - d / 2.0 } else { cx + 8.0 + (52.0 - 24.0 - 4.0 - 8.0) * kx };
                    Painter::pill(&mut pm, x * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, lerp(sub, on_accent, kc));
                    if kc > 0.3 { glyph_f(p, &mut pm, "check", x + d / 2.0, mid, 16.0, alpha(accent, (kc - 0.3) / 0.7), s, false); }
                    hits.push((cx, mid - 16.0, tw, 32.0, Hit::Row(i)));
                }
                // ui/NumberBox.qml: a track to drag (or scroll over), its number in a box to type in
                Ctl::Number { from, to, step, scale, unit, zero } => {
                    let cur = val.as_f64().unwrap_or(from * scale) / scale;
                    let editing = st.editing.as_ref().filter(|(j, _)| *j == i).map(|(_, t)| t.clone());
                    let t = editing.clone().unwrap_or_else(|| number_text(cur, unit, zero, step, from));
                    // (never the whole row: a long text typed in it left the track less than no room, and the shell ended)
                    let vbw = (p.width_k(&t, 12.0 * s, 5) / s + 22.0).clamp(72.0, (ctl_w * 0.6).max(72.0));
                    let vbx = cx + ctl_w - vbw;
                    let (vr, vo, vc) = if editing.is_some() { (if rail { 10.0 } else { 16.0 }, 2.0, accent) } else if rail { (10.0, ow, oc) } else { (16.0, 0.0, accent) };
                    boxed(&mut pm, vbx, mid - 16.0, vbw, 32.0, vr, if editing.is_some() { high } else { container }, vo, vc, s);
                    let tw = p.width_k(&t, 12.0 * s, 5) / s;
                    let end = if editing.is_some() { p.typed(&mut pm, id("typed-num", i), &t, (vbx + (vbw - tw) / 2.0) * s, mid * s, 12.0 * s, text, 5) / s }
                              else { p.text_k(&mut pm, &t, (vbx + (vbw - tw) / 2.0) * s, mid * s, 12.0 * s, text, 5) / s };
                    if editing.is_some() { Painter::pill(&mut pm, (end + 1.0) * s, (mid - 8.0) * s, 1.5 * s, 16.0 * s, 0.0, accent); }
                    hits.push((vbx, mid - 16.0, vbw, 32.0, Hit::NumEdit(i)));
                    let (tx, tw_) = (cx, vbx - 8.0 - cx);
                    let end = crate::pages::slide_end(r.key).or_else(|| crate::prefs_order::slide(r.page, r.title)).unwrap_or(to);
                    let frac = if end > from { ((cur.clamp(from, end) - from) / (end - from)) as f32 } else { 0.0 };
                    let held = st.slide == Some(i);
                    let hx_goal = (tw_ * frac - 3.0).clamp(0.0, (tw_ - 6.0).max(0.0));
                    let hx = if held { st.motion.set(id("numx", rid), hx_goal); hx_goal } else { st.motion.to(id("numx", rid), hx_goal, 180.0, OUT_CUBIC) };
                    let hot = held || st.hover == Some(Hit::Slide(i));
                    let hh = st.motion.to(id("numh", rid), if hot { 30.0 } else { 26.0 }, 140.0, OUT_CUBIC);
                    if rail {
                        // (thin and straight, its handle a slim bar with a little room at each side)
                        let hh = hh - 8.0;
                        let (a, b) = (hx - 2.0, hx + 8.0);
                        if a > 1.0 { Painter::pill(&mut pm, tx * s, (mid - 2.0) * s, a * s, 4.0 * s, 2.0 * s, accent); }
                        if tw_ - b > 1.0 { Painter::pill(&mut pm, (tx + b) * s, (mid - 2.0) * s, (tw_ - b) * s, 4.0 * s, 2.0 * s, highest); }
                        Painter::pill(&mut pm, (tx + hx + 1.0) * s, (mid - hh / 2.0) * s, 4.0 * s, hh * s, 2.0 * s, accent);
                    } else if wavy { crate::cc::wavy(&mut pm, tx, mid, tw_, (hx + 3.0) / tw_.max(1.0), s, accent, highest); }
                    else {
                        Painter::pill(&mut pm, tx * s, (mid - 5.0) * s, tw_ * s, 10.0 * s, 5.0 * s, highest);
                        if hx + 3.0 > 0.5 { Painter::pill(&mut pm, tx * s, (mid - 5.0) * s, (hx + 3.0) * s, 10.0 * s, 5.0f32.min((hx + 3.0) / 2.0) * s, accent); }
                    }
                    if !rail {
                        Painter::pill(&mut pm, (tx + hx) * s, (mid - hh / 2.0) * s, 6.0 * s, hh * s, 3.0 * s, card);
                        Painter::pill(&mut pm, (tx + hx + 2.0) * s, (mid - hh / 2.0 + 2.0) * s, 2.0 * s, (hh - 4.0) * s, 1.0 * s, accent);
                    }
                    st.slide_geo.insert(i, (tx, tw_));
                    hits.push((tx - 4.0, mid - 18.0, tw_ + 8.0, 36.0, Hit::Slide(i)));
                }
                Ctl::Choice(_) | Ctl::DynChoice(_) => {
                    let opts = opts_of(&r.ctl).unwrap_or(&[]);
                    if seg {
                        // ui/Segmented.qml: the picked one's tile glides to where you pick
                        let (sh, sr, sp) = if rail { (30.0, 12.0, 9.0) } else { (32.0, 10.0, 10.0) };
                        boxed(&mut pm, cx, mid - ctl_h / 2.0, ctl_w, ctl_h, sr, container, ow, oc, s);
                        let cell = (ctl_w - 8.0) / opts.len().max(1) as f32;
                        if let Some(at) = opts.iter().position(|o| matches(&val, &o.0)) {
                            let gx = st.motion.to(id("segx", rid), at as f32 * cell, 380.0, STANDARD);
                            Painter::pill(&mut pm, (cx + 4.0 + gx) * s, (mid - sh / 2.0) * s, cell * s, sh * s, sp * s, sel);
                        }
                        for (k, o) in opts.iter().enumerate() {
                            let ox = cx + 4.0 + k as f32 * cell;
                            let pick = matches(&val, &o.0);
                            let hk = st.motion.to(id("segh", rid * 8 + k), (st.hover == Some(Hit::Opt(i, k))) as u8 as f32, 150.0, OUT_CUBIC);
                            if hk > 0.003 { Painter::pill(&mut pm, ox * s, (mid - sh / 2.0) * s, cell * s, sh * s, sp * s, alpha(text, 0.08 * hk)); }
                            let tw = p.width_k(o.1, seg_px(opts.len()) * s, if pick { 5 } else { 0 }) / s;
                            p.text_k(&mut pm, o.1, (ox + (cell - tw) / 2.0) * s, mid * s, seg_px(opts.len()) * s, if pick { on_sel } else { text }, if pick { 5 } else { 0 });
                            hits.push((ox, mid - 16.0, cell, 32.0, Hit::Opt(i, k)));
                        }
                    } else {
                        // ui/Dropdown.qml: its arrow turns over while its list is open
                        let open = st.popup == Some(i);
                        let multi_label;
                        let label = if r.key == "kb:layouts" {
                            let codes: Vec<String> = val.as_str().unwrap_or("").split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                            multi_label = if codes.is_empty() { "Choose…".to_string() } else { codes.iter().map(|c| opts.iter().find(|o| matches!(o.0, Lit::S(x) if x == c)).map_or(c.clone(), |o| o.1.to_string())).collect::<Vec<_>>().join(", ") };
                            multi_label.as_str()
                        } else {
                            // (a colour picked with its picker: none of the names, so said as that)
                            let own = colour.is_some() && val.as_str().is_some_and(|t| t.starts_with('#'));
                            opts.iter().find(|o| matches(&val, &o.0)).map(|o| o.1).unwrap_or(if own { "Your own colour" } else { "Choose…" })
                        };
                        let hk = st.motion.to(id("ddh", rid), (open || st.hover == Some(Hit::Open(i))) as u8 as f32, 160.0, OUT_CUBIC);
                        boxed(&mut pm, cx, mid - ctl_h / 2.0, ctl_w, ctl_h, 10.0, lerp(container, high, hk), if open { 2.0 } else { ow.max(1.0) }, if open { accent } else if ow > 0.0 { oc } else { ring }, s);
                        let mut t = label.to_string();
                        let room = (ctl_w - 16.0 - 40.0) * s;
                        // (a size smaller when its words need it)
                        let (dpx, dk) = if !rail { (12.0, 5) } else if p.width_k(&t, 13.0 * s, 0) > room { (12.0, 0) } else { (13.0, 0) };
                        t = p.fit(&t, dpx * s, dk, room);
                        // (the default apps' lists still coming in, or read again: their names with them)
                        let role = r.key.strip_prefix("defapp:");
                        let there = if role.is_some() { let (k, on) = defapps_shown(i); if on { st.motion.moving = true; } k.min(1.0) } else { 1.0 };
                        let there = there * if role.is_some() { st.motion.to(id("defin", rid), !opts.is_empty() as u8 as f32, 220.0, OUT_CUBIC) } else { 1.0 };
                        if there > 0.01 { p.text_k(&mut pm, &t, (cx + 16.0 + 10.0 * (1.0 - there)) * s, mid * s, dpx * s, alpha(text, there), dk); }
                        let rot = st.motion.to(id("ddr", rid), if open { 180.0 } else { 0.0 }, 160.0, OUT_CUBIC);
                        glyph_turn(p, &mut pm, "expand_more", cx + ctl_w - 22.0, mid, 20.0, text, s, false, rot, 1.0);
                        // (a movement's curve: the curve itself beside its name)
                        if crate::winmove::split(r.key).is_some_and(|k| k.1 == "curve") && ctl_w > 210.0 {
                            if let Some(c) = val.as_str().and_then(crate::curves::find) { crate::winmove::graph(&mut pm, c.shape, cx + ctl_w - 82.0, mid - 11.0, 36.0, 22.0, s, 1.8, (sub, text), None); }
                        }
                        hits.push((cx, mid - 20.0, ctl_w, 40.0, Hit::Open(i)));
                        if open { popup_at = Some((i, cx, mid - 20.0, ctl_w, 40.0)); }
                    }
                }
                // ui/Field.qml
                Ctl::Field { placeholder } | Ctl::FieldBtn { placeholder, .. } => {
                    let fw = if matches!(r.ctl, Ctl::FieldBtn { .. }) { if isl && r.key == "weather:city" { 170.0 } else { btn_field(r) } } else { ctl_w };
                    // (General → Your picture: the picture itself before the box)
                    // (and a + after the box: an image chosen in the file dialog)
                    let (cx, fw) = if r.key == "general.avatar" {
                        crate::pages::avatar(p, &mut pm, cx + 20.0, mid, 40.0, s);
                        let hit = Hit::Set("avatar:pick", "pick");
                        let bx = cx + fw - 40.0;
                        let k = st.motion.to(id("avpick", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                        let dn = st.motion.to(id("avpickd", rid), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                        let sz = 40.0 * (1.0 - 0.06 * dn);
                        Painter::pill(&mut pm, (bx + (40.0 - sz) / 2.0) * s, (mid - sz / 2.0) * s, sz * s, sz * s, sz / 2.0 * s, lerp(highest, accent, k));
                        crate::cc::glyph_f(p, &mut pm, "add", bx + 20.0, mid, 22.0, lerp(text, on_accent, k), s, false);
                        hits.push((bx, mid - 20.0, 40.0, 40.0, hit));
                        (cx + 50.0, fw - 50.0 - 46.0)
                    } else { (cx, fw) };
                    let editing = st.editing.as_ref().filter(|(j, _)| *j == i).map(|(_, t)| t.clone());
                    let fk = st.motion.to(id("fld", rid), editing.is_some() as u8 as f32, 160.0, OUT_CUBIC);
                    boxed(&mut pm, cx, mid - ctl_h / 2.0, fw, ctl_h, 10.0, container, ow + (2.0 - ow) * fk, lerp(oc, accent, fk), s);
                    // (a folder under your home: shown from ~, as the pages did)
                    let home = std::env::var("HOME").unwrap_or_default();
                    let shown_t = editing.clone().unwrap_or_else(|| { let t = val.as_str().unwrap_or("").to_string(); if !home.is_empty() && t.starts_with(&format!("{home}/")) { format!("~{}", &t[home.len()..]) } else { t } });
                    let empty = shown_t.is_empty();
                    let hpx = if rail { 12.0 } else { 11.0 };
                    let (mut t, col, px) = if empty { (crate::deskicons::tilde_here(placeholder), sub, hpx) } else { (shown_t, text, 12.0) };
                    // (longer than the box: its end, which is where you type)
                    let long = p.width(&t, px * s) / s > fw - 28.0;
                    if long {
                        if empty { while !t.is_empty() && p.width(&format!("{t}…"), px * s) / s > fw - 28.0 { t.pop(); } t.push('…'); }
                        else if editing.is_none() { while !t.is_empty() && p.width(&format!("…{t}"), px * s) / s > fw - 28.0 { t.remove(0); } t = format!("…{t}"); }
                    }
                    // (being typed in: its letters arrive one by one, typed.rs. Longer than the box it
                    // moves along with the caret)
                    if editing.is_some() {
                        let tid = id("typed-fld", i);
                        let end = p.typed_in(&mut pm, tid, if empty { "" } else { &t }, (cx + 14.0) * s, mid * s, 12.0 * s, (fw - 28.0).max(20.0) * s, text, 0, false) / s;
                        let ha = crate::typed::hint(tid, empty);
                        if ha > 0.01 { let hint = if empty { t.clone() } else { placeholder.to_string() }; if !(long && !empty) && p.width(&hint, hpx * s) / s <= fw - 28.0 || empty { p.text_k(&mut pm, &hint, (cx + 14.0) * s, mid * s, hpx * s, crate::typed::faded(sub, ha), 0); } }
                        Painter::pill(&mut pm, (end + 1.0 - ha) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0, accent);
                    } else {
                        // (Default apps, Refresh pressed: its words go and come back with the other rows' apps)
                        let there = if editing.is_none() && defapp_row(r.key) { let (k, on) = defapps_shown(i); if on { st.motion.moving = true; } k.min(1.0) } else { 1.0 };
                        let end = if there > 0.01 { p.text_k(&mut pm, &t, (cx + 14.0 + 10.0 * (1.0 - there)) * s, mid * s, px * s, alpha(col, there), 0) / s } else { cx + 14.0 };
                        if editing.is_some() { Painter::pill(&mut pm, (end + 1.0) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0, accent); }
                    }
                    hits.push((cx, mid - 20.0, fw, 40.0, Hit::Field(i)));
                    if let Ctl::FieldBtn { label, icon, .. } = r.ctl {
                        let (bx, bw) = (cx + fw + 6.0, ctl_w - fw - 6.0);
                        let hit = Hit::FieldGo(i);
                        let k = st.motion.to(id("btnh", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                        let dn = st.motion.to(id("btnd", rid), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                        if r.key == "weather:city" { city_box = Some((cx, mid + 20.0, fw, i)); }
                        let (fill, ink) = if r.key == "weather:city" || r.key == "startup:find" { (btn, text) } else { (accent, on_accent) };
                        if isl && r.key == "weather:city" {
                            button(p, &mut pm, bx, mid, bw, "", "", fill, ink, k, dn, s);
                            glyph_f(p, &mut pm, icon, bx + bw / 2.0, mid, 18.0, ink, s, false);
                        } else { button(p, &mut pm, bx, mid, bw, label, icon, fill, ink, k, dn, s); }
                        hits.push((bx, mid - 20.0, bw, 40.0, hit));
                    }
                }
                Ctl::Keys => {
                    if let Some((g, l, lines, room)) = &keys {
                        let ink = crate::keyspage::Ink { well: container, cap: lerp(highest, text, 0.07), text, sub, accent, on_accent, danger };
                        crate::keyspage::draw(p, &mut pm, i, g, l, px0 + pw - row_end - room, mid - (*lines as f32 * crate::keyspage::LINE - 6.0) / 2.0, st, &ink, &mut hits, s);
                    }
                }
                Ctl::Keybind => {
                    let rec = st.recording == Some(i);
                    let bg = if rec { accent } else if st.hover == Some(Hit::Open(i)) { crate::draw::lerp(container, text, 0.08) } else { container };
                    Painter::pill(&mut pm, cx * s, (mid - 18.0) * s, ctl_w * s, 36.0 * s, 10.0 * s, bg);
                    let t = match (rec, r.key == "pad-key") { (true, true) => "Press a key…", (true, _) => "Press the keys…", (_, true) => "Change the key", _ => "Add keys" };
                    let tw = p.width_k(t, 12.5 * s, if rec { 5 } else { 0 }) / s;
                    p.text_k(&mut pm, t, (cx + (ctl_w - tw) / 2.0) * s, mid * s, 12.5 * s, if rec { on_accent } else { text }, if rec { 5 } else { 0 });
                    hits.push((cx, mid - 18.0, ctl_w, 36.0, Hit::Open(i)));
                }
                Ctl::Button { label, .. } => {
                    let hit = Hit::Act(i);
                    let k = st.motion.to(id("btnh", rid), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                    let dn = st.motion.to(id("btnd", rid), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                    let was = crate::prefs_order::btn(r.page, r.title);
                    let (fill, ink) = if was.is_some_and(|b| b.4) { (accent, on_accent) } else { (btn, text) };
                    button(p, &mut pm, cx, mid, ctl_w, was.map_or(label, |b| b.2), was.map_or("", |b| b.3), fill, ink, k, dn, s);
                    hits.push((cx, mid - 20.0, ctl_w, 40.0, hit));
                }
                // several buttons side by side (a profile's Switch, Update and delete)
                Ctl::Buttons(list) => {
                    let mut bx = cx;
                    for (k, b) in list.iter().enumerate() {
                        let bw = button_w(p, b.label, b.icon, s);
                        let hit = Hit::Btn(i, k);
                        let hk = st.motion.to(id("btnh", rid * 8 + k), (st.hover == Some(hit.clone())) as u8 as f32, 150.0, OUT_CUBIC);
                        let dn = st.motion.to(id("btnd", rid * 8 + k), (st.pressed == Some(hit.clone())) as u8 as f32, 160.0, OUT_CUBIC);
                        if b.label.is_empty() && b.icon == "add" { button(p, &mut pm, bx, mid, 40.0, "", b.icon, btn, text, hk, dn, s); }
                        else if b.label.is_empty() {
                            // (an icon alone: bare, the danger's tint under the pointer)
                            if hk > 0.003 { Painter::pill(&mut pm, bx * s, (mid - 20.0) * s, 40.0 * s, 40.0 * s, 10.0 * s, alpha(if b.danger { danger } else { text }, if b.danger { 0.2 } else { 0.08 } * hk)); }
                            glyph_f(p, &mut pm, b.icon, bx + 20.0, mid, 20.0, text, s, false);
                        } else { button(p, &mut pm, bx, mid, bw, b.label, b.icon, if b.primary { accent } else { btn }, if b.primary { on_accent } else { text }, hk, dn, s); }
                        hits.push((bx, mid - 20.0, bw, 40.0, hit));
                        bx += bw + 6.0;
                    }
                }
            }
            // (niri's own, shown but not to be changed: at half strength, answering nothing)
            if place.as_ref().is_some_and(|pl| pl.dim) {
                hits.truncate(hits_before);
                if popup_at.is_some_and(|x| x.0 == i) { popup_at = None; }
                let mut veil = container; veil.set_alpha(0.5);
                Painter::pill(&mut pm, (slot_left - 76.0) * s, (y + ctl_mid - 20.0) * s, (ctl_w + 78.0) * s, 40.0 * s, 0.0, veil);
            }
            if place.is_none() { hits.push((px0, y, pw, rh, Hit::Over(i))); if y >= ptop - 1.0 { st.in_view.push(i); } }
            // (drawn up into the card before it, the dock's roundness beside its switch: found before
            // that card's own row, which lay over it and took its presses: the track couldn't be moved)
            else if place.as_ref().is_some_and(|pl| pl.dy < 0.0) { let n = hits.len() - hits_before; hits.rotate_right(n); }
            if op < 0.999 {
                if let Some(b) = &before { blend_back(&mut pm, b, (px0 - 4.0) * s, (y - 4.0) * s, (pw + 8.0) * s, (rh + 8.0) * s, op); }
                if e < 0.999 { rising = true; }
            }
        } else { st.motion.to(id("rise", rid), 1.0, 0.0, OUT_CUBIC); }
        y += place.as_ref().map_or(rh + if rail { 1.0 } else { 8.0 }, |pl| pl.advance);
    }
    if let Some(q) = run.take() { y = q.end(&mut pm, y, &mut hits, &mut st.folds, s); }
    if let Some(l) = lay.as_mut() { y = l.done(&mut st.isl, y, &mut st.folds) + 10.0; }
    st.rising = rising;
    if rising { st.motion.moving = true; }
    st.max_scroll = (y + page_now - page_bottom + 8.0).max(0.0);
    if lean { let h = y + page_now - geo.as_ref().map_or(0.0, |g| g.top); if (h - st.cross_h).abs() > 0.5 { st.cross_h = h; st.motion.moving = true; } }
    crate::prof::mark("rows");
    // (put back where it was left, a page that's shorter now: at its end)
    if st.scroll > st.max_scroll + 0.5 && !st.pending_scroll {
        // (a setting being gone to on a page that isn't all there yet: held at its end so far, and
        // on from there as the rest comes in)
        if let Some(f) = st.found.as_mut().filter(|f| (f.2 - st.scroll).abs() <= 0.5) { f.2 = st.max_scroll; }
        st.scroll = st.max_scroll;
    }
    st.pending_scroll = false;
    // (the rows that were only drawn to rise in don't answer yet; a row half under the banner neither)
    page_out.back(&mut pm, 0.0, wl * s);
    if isl { if let Some((_, kept)) = &st.chrome { crate::prefisl::tuck(&mut pm, match &under_page { Some(rows) => crate::prefisl::Under::Rows(rows), None => crate::prefisl::Under::All(kept) }, kept, &st.isl.boxes, hl, s); } }
    // a module being dragged between the bar's zones: its chip at the pointer, over everything
    crate::barpage::drag_chip(p, &mut pm, s, st);
    // "Back to default", over the button
    if let Some((tx, ty)) = tip {
        let t = tip_says;
        let tw = p.width(t, 10.0 * s) / s;
        let (bw, bx) = (tw + 16.0, (tx - (tw + 16.0) / 2.0).min(wl - PAD - tw - 16.0));
        boxed(&mut pm, bx, ty - 26.0, bw, 26.0, 13.0, tiny_skia::Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame), 1.0, hair, s);
        p.text_k(&mut pm, t, (bx + 8.0) * s, (ty - 13.0) * s, 10.0 * s, text, 0);
    }
    // the places a city's name found: a list under the box (it grows in), one pressed is the place
    let found = crate::pages::FOUND.lock().map(|l| l.clone()).unwrap_or_default();
    let looking = crate::pages::PLACE_SAID.lock().map(|t| t.as_str() == "Looking…").unwrap_or(false);
    let typing_city = city_box.is_some_and(|b| st.editing.as_ref().is_some_and(|(j, _)| *j == b.3));
    let city_open = city_box.is_some() && popup_at.is_none() && (!found.is_empty() || (looking && typing_city));
    let ck = st.motion.to(id("cityk", 0), city_open as u8 as f32, 220.0, OUT_CUBIC);
    if let (Some((bx, by, bw, _)), true) = (city_box, ck > 0.01) {
        let n = found.len().min(6);
        let lw = bw.max(340.0);
        let lh = if n == 0 { 52.0 } else { 12.0 + n as f32 * 44.0 + (n - 1) as f32 * 2.0 };
        let (lx, ly) = (bx, by + 6.0);
        if let Some(mut tmp) = tiny_skia::Pixmap::new(((lw * s).ceil() as u32).max(1), ((lh * s).ceil() as u32).max(1)) {
            let mut t = tmp.as_mut();
            list_card(&mut t, lw, lh, tiny_skia::Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame), hair, s);
            let mut list_hits = Vec::new();
            if n == 0 {
                glyph_f(p, &mut t, "progress_activity", 26.0, lh / 2.0, 18.0, accent, s, false);
                p.text_k(&mut t, "Looking…", 46.0 * s, (lh / 2.0) * s, 12.5 * s, sub, 0);
            }
            let mut oy = 6.0;
            for (k2, (label, _)) in found.iter().enumerate().take(n) {
                let hit = Hit::Set("weather:pick", crate::prefs::intern(&k2.to_string()));
                let hk = st.motion.to(id("cityh", k2), (st.hover == Some(hit.clone())) as u8 as f32, 140.0, OUT_CUBIC);
                if hk > 0.01 { Painter::pill(&mut t, 6.0 * s, oy * s, (lw - 12.0) * s, 44.0 * s, 10.0 * s, alpha(high, hk)); }
                glyph_f(p, &mut t, "pin_drop", 26.0, oy + 22.0, 18.0, accent, s, true);
                // (the city first, strong; where it is after it)
                let (city, rest) = label.split_once(", ").unwrap_or((label.as_str(), ""));
                let room = lw - 46.0 - 16.0;
                let cw = p.width_k(city, 13.0 * s, 5) / s;
                p.text_k(&mut t, city, 46.0 * s, (oy + 22.0) * s, 13.0 * s, text, 5);
                if !rest.is_empty() && cw + 10.0 < room {
                    let mut r2 = rest.to_string();
                    while !r2.is_empty() && p.width(&format!("{r2}…"), 11.5 * s) / s > room - cw - 10.0 { r2.pop(); }
                    if r2.len() < rest.len() { r2.push('…'); }
                    p.text_k(&mut t, &r2, (46.0 + cw + 10.0) * s, (oy + 22.0) * s, 11.5 * s, sub, 0);
                }
                list_hits.push((lx + 6.0, ly + oy, lw - 12.0, 44.0, hit));
                oy += 46.0;
            }
            let sc = 0.94 + 0.06 * ck;
            let ox = lw * s / 2.0;
            let tr = tiny_skia::Transform::from_translate(-ox, 0.0).post_scale(sc, sc).post_translate(lx * s + ox, ly * s);
            pm.draw_pixmap(0, 0, tmp.as_ref(), &tiny_skia::PixmapPaint { opacity: ck, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, None);
            // (its rows answer first: they're over everything)
            if city_open { for h in list_hits.into_iter().rev() { hits.insert(0, h); } }
        }
    }
    crate::prof::mark("over");
    // a choice's list (ui/Dropdown.qml's): under its box, as wide; it grows in from the box
    if st.popup != st.popup_drawn { if st.popup.is_some() { st.motion.set(id("pop", 0), 0.0); st.motion.set(id("popo", 0), 0.0); } st.popup_drawn = st.popup; }
    if let Some((i, dx, dy, dw, dh)) = popup_at {
        if let Some(opts) = st.rows.get(i).and_then(|r| opts_of(&r.ctl)) {
            let val = value(&st.v, &st.niri, st.rows[i]);
            // (a long list: a line to search it on top, its choices the ones that match)
            let searchable = opts.len() > POP_ROWS;
            let list = st.pop_list(i);
            let find_h = if searchable { 40.0 } else { 0.0 };
            // (ui/Dropdown.qml: a choice that says something under its name is 52 high, else 38)
            let says: &[(&str, &str)] = crate::prefs_order::ctl(st.rows[i].page, st.rows[i].title).map_or(&[], |w| w.4);
            // (a curve's: what others call it under its name, the curve itself at the side)
            let curves = crate::winmove::split(st.rows[i].key).is_some_and(|k| k.1 == "curve");
            let said = |o: &(Lit, &'static str)| -> Option<&'static str> { if curves { return match o.0 { Lit::S(c) => crate::curves::find(c).map(|c| c.was).filter(|w| !w.is_empty()), _ => None }; } let v = o.0.json(); let key = v.as_str().map(String::from).unwrap_or_else(|| v.to_string()); says.iter().find(|d| d.0 == key).map(|d| d.1) };
            // (a font list: each name in its own font, the rows taller, the list wider)
            let fonts = matches!(st.rows[i].ctl, Ctl::DynChoice("fonts" | "fonts-own" | "fonts-term"));
            let oh = |o: &(Lit, &'static str)| if said(o).is_some() { 52.0 } else if fonts { 46.0 } else { 38.0 };
            let height = |top_i: usize, n: usize| list.iter().skip(top_i).take(n).map(|&k| oh(&opts[k])).sum::<f32>() + (n.max(1) - 1) as f32 * 2.0 + 12.0 + find_h + if list.is_empty() { 34.0 } else { 0.0 };
            // (as many as fit under its box or over it, whichever has more room: on a small screen
            // the rest are a wheel away, not off the screen where nothing reached them)
            let room = (page_bottom - (dy + dh + 4.0)).max(dy - 4.0 - top);
            let mut shown_n = list.len().min(POP_ROWS);
            while shown_n > 1 && (0..=list.len() - shown_n).any(|t| height(t, shown_n) > room) { shown_n -= 1; }
            st.pop_shown = shown_n.max(1);
            let top_i = st.popup_top.min(list.len().saturating_sub(shown_n));
            let lh = height(top_i, shown_n);
            let up = dy + dh + 4.0 + lh > page_bottom && dy - 4.0 - lh > top;
            let lw = if fonts { dw.max(420.0).min(pw - 16.0) } else if curves { dw.max(300.0).min(pw - 16.0) } else { dw };
            let (lx, ly, lw) = (if fonts || curves { dx.min(px0 + pw - 8.0 - lw).max(px0 + 8.0) } else { dx }, if up { dy - 4.0 - lh } else { dy + dh + 4.0 }, lw);
            let k = st.motion.to(id("pop", 0), 1.0, 320.0, ENTER);
            let ko = st.motion.to(id("popo", 0), 1.0, 320.0, OUT_CUBIC);
            let (tw_, th_) = ((lw * s).ceil() as u32, (lh * s).ceil() as u32);
            if let Some(mut tmp) = tiny_skia::Pixmap::new(tw_.max(1), th_.max(1)) {
                let mut t = tmp.as_mut();
                list_card(&mut t, lw, lh, tiny_skia::Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame), hair, s);
                // (the list's rows answer first: they're over everything)
                let mut list_hits = Vec::new();
                let mut oy = 6.0;
                if searchable {
                    // (what's typed, or what to do; a line under it)
                    glyph_f(p, &mut t, "search", 22.0, oy + 17.0, 16.0, sub, s, false);
                    let tid = id("typed-pop", 0);
                    let qe = p.typed_in(&mut t, tid, &st.pop_q, 38.0 * s, (oy + 17.0) * s, 12.0 * s, (lw - 38.0 - 16.0) * s, text, 0, false) / s;
                    // (drawn in the list's own picture, laid at lx, ly)
                    crate::typed::moved_by(lx * s, ly * s);
                    let ha = crate::typed::hint(tid, st.pop_q.is_empty());
                    if ha > 0.01 { p.text_k(&mut t, "Type to search", 38.0 * s, (oy + 17.0) * s, 12.0 * s, crate::typed::faded(sub, ha), 0); }
                    if ha < 0.99 { Painter::pill(&mut t, (qe + 1.0) * s, (oy + 9.0) * s, 1.5 * s, 16.0 * s, 0.0, crate::typed::faded(accent, 1.0 - ha)); }
                    Painter::pill(&mut t, 12.0 * s, (oy + 34.0) * s, (lw - 24.0) * s, s, 0.0, hair);
                    oy += find_h;
                    if list.is_empty() { p.text_k(&mut t, "Nothing matches that", 18.0 * s, (oy + 17.0) * s, 12.0 * s, sub, 0); }
                }
                for &k2 in list.iter().skip(top_i).take(shown_n) {
                    let o = &opts[k2];
                    let h1 = oh(o);
                    let note = said(o);
                    let pick = matches(&val, &o.0);
                    let hov = st.hover == Some(Hit::Pick(k2));
                    if pick { Painter::pill(&mut t, 6.0 * s, oy * s, (lw - 12.0) * s, h1 * s, 10.0 * s, acc_box); }
                    else if hov { Painter::pill(&mut t, 6.0 * s, oy * s, (lw - 12.0) * s, h1 * s, 10.0 * s, high); }
                    let mut tt = o.1.to_string();
                    let room = (lw - 12.0 - 44.0 - if curves { 54.0 } else { 0.0 }) * s;
                    let fpx = if fonts { 14.0 } else { 12.0 };
                    // (too long: cut in the language it's shown in. The English was cut, and stayed English (#64))
                    if p.width_k(&tt, fpx * s, if pick { 5 } else { 0 }) > room { tt = p.fit(&tt, fpx * s, if pick { 5 } else { 0 }, room); }
                    let own = match (&o.0, fonts) { (Lit::S(f), true) if !f.is_empty() => crate::draw::name_pic(f, 16.0 * s).flatten(), _ => None };
                    match own {
                        Some(pic) => crate::draw::put_name(&mut t, &pic, 18.0 * s, (oy + h1 / 2.0) * s, if pick { on_acc_box } else { text }, room),
                        None => { p.text_k(&mut t, &tt, 18.0 * s, (oy + if note.is_some() { 18.0 } else { h1 / 2.0 }) * s, fpx * s, if pick { on_acc_box } else { text }, if pick { 5 } else { 0 }); }
                    }
                    if let Some(n) = note {
                        let mut nt = n.to_string();
                        nt = p.fit(&nt, 10.0 * s, 0, room);
                        p.text_k(&mut t, &nt, 18.0 * s, (oy + 35.0) * s, 10.0 * s, sub, 0);
                    }
                    if curves { if let Lit::S(c) = o.0 { if let Some(c) = crate::curves::find(c) {
                        let line = if pick { on_acc_box } else if hov { accent } else { alpha(text, 0.75) };
                        crate::winmove::graph(&mut t, c.shape, lw - 88.0, oy + 7.0, 44.0, h1 - 14.0, s, 2.0, (line, line), None);
                    } } }
                    if pick { glyph_f(p, &mut t, "check", lw - 6.0 - 10.0 - 9.0, oy + h1 / 2.0, 18.0, on_acc_box, s, false); }
                    list_hits.push((lx + 6.0, ly + oy, lw - 12.0, h1, Hit::Pick(k2)));
                    oy += h1 + 2.0;
                }
                // (a longer list: a thin bar for where it's scrolled to)
                if list.len() > shown_n {
                    let (lt, lhh) = (6.0 + find_h, lh - 12.0 - find_h);
                    let bh = (lhh * shown_n as f32 / list.len() as f32).max(20.0);
                    let by = lt + (lhh - bh) * top_i as f32 / (list.len() - shown_n) as f32;
                    // (it can be taken and dragged: wider and brighter under the pointer, more held)
                    let held = st.pop_bar.is_some();
                    let on = held || st.hover == Some(Hit::PopBar);
                    let bw = if on { 6.0 } else { 3.0 };
                    Painter::pill(&mut t, (lw - 3.5 - bw / 2.0) * s, by * s, bw * s, bh * s, bw / 2.0 * s, alpha(text, if held { 0.7 } else if on { 0.55 } else { 0.4 }));
                    st.pop_track = [ly + lt, lhh, bh];
                    list_hits.insert(0, (lx + lw - 14.0, ly + lt, 14.0, lhh, Hit::PopBar));
                }
                // (from 94 % of its size, out of the edge by its box)
                let sc = 0.94 + 0.06 * k;
                let (ox, oy) = (lw * s / 2.0, if up { lh * s } else { 0.0 });
                let tr = tiny_skia::Transform::from_translate(-ox, -oy).post_scale(sc, sc).post_translate(lx * s + ox, ly * s + oy);
                pm.draw_pixmap(0, 0, tmp.as_ref(), &tiny_skia::PixmapPaint { opacity: ko, quality: if k < 0.999 { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest }, ..Default::default() }, tr, None);
                if k > 0.5 { list_hits.extend(hits); hits = list_hits; }
            }
        }
    }
    // (an open colour picker's card, over everything; its parts answer first)
    st.cp_bounds = (px0, ptop, px0 + pw, page_bottom);
    if let Some(c) = st.cpick.clone() {
        let parts = crate::cpick::card(p, &mut pm, &c, st.cp_bounds, s);
        // (as drawn here: on Index cards the page has colours of its own, not the ones outside)
        st.cp_presets = crate::cpick::presets(p);
        let (cx0, cy0, cw0, ch0) = c.card(st.cp_bounds);
        let mut first: Vec<(f32, f32, f32, f32, Hit)> = parts.into_iter().map(|(x, y, w, h, k)| (x, y, w, h, Hit::CpPart(k))).collect();
        first.push((cx0, cy0, cw0, ch0, Hit::CpPart(0)));
        first.extend(hits);
        hits = first;
    }
    // (the pages on top: what's over the page last. The page without it is what the search keeps)
    let still = !st.motion.moving && !st.pending_scroll && st.popup.is_none() && st.cpick.is_none() && st.found.is_none() && st.editing.is_none() && st.recording.is_none();
    let bare = (rail && still && cached && progress >= 0.999 && st.searching && kept_ok).then(|| crate::draw::Buf::of(pm.as_ref().data()));
    let first = if rail { over_page(p, &mut pm, wl, hl, s, st) } else { Vec::new() };
    if own { crate::profshot::over(p, &mut pm, w as f32 / s, h as f32 / s, s, st); }
    finish(&mut pm, progress);
    // (the page's controls only where the page is: not under the banner or the sidebar)
    hits.retain(|h| matches!(h.4, Hit::Close | Hit::Cat(_) | Hit::Tab(_) | Hit::Search | Hit::FindClear | Hit::Me | Hit::Result(_) | Hit::Pick(_) | Hit::PopBar | Hit::CpPart(_)) || (h.1 + h.3 > ptop && h.1 < page_bottom));
    // (cards and chips answer before the rows they sit among)
    hits.sort_by_key(|h| match h.4 { Hit::PopBar => 0u8, Hit::Pick(_) => 1, _ => 2 });
    for h in hits.iter_mut() {
        if matches!(h.4, Hit::Close | Hit::Search | Hit::FindClear | Hit::Me | Hit::Pick(_) | Hit::PopBar) { continue; }
        let (lo, hi) = if matches!(h.4, Hit::Cat(_) | Hit::Tab(_) | Hit::Result(_)) { (list_top, list_bottom) } else { (ptop, page_bottom) };
        let (a, b) = (h.1.max(lo), (h.1 + h.3).min(hi));
        h.1 = a; h.3 = (b - a).max(0.0);
    }
    let page_hits: Vec<_> = if bare.is_some() { hits.iter().filter(|h| h.0 >= side_edge).cloned().collect() } else { Vec::new() };
    if rail { let mut f = first; f.extend(hits); hits = f; }
    if own { crate::profshot::only(&mut hits, w as f32 / s, h as f32 / s); }
    // (at rest, nothing open over it: kept for the search's next frames)
    let still = !rail && !st.motion.moving && still;
    st.motion.moving |= side_moving;
    if let Some(d) = bare {
        let (row, part) = (w as usize * 4, (w as usize - split) * 4);
        let mut px = Vec::with_capacity(part * h as usize);
        for r in d.chunks_exact(row) { px.extend_from_slice(&r[split * 4..]); }
        st.page_kept = Some((bg_key, px, page_hits));
        return hits;
    }
    st.page_kept = (still && cached && progress >= 0.999 && kept_ok && (st.searching || !st.query.is_empty())).then(|| {
        let (row, part) = (w as usize * 4, (w as usize - split) * 4);
        let mut px = Vec::with_capacity(part * h as usize);
        for r in pm.as_ref().data().chunks_exact(row) { px.extend_from_slice(&r[split * 4..]); }
        (bg_key, px, hits.iter().filter(|h| h.0 >= SIDE).cloned().collect())
    });
    hits
}

/// a segmented choice's words: a size bigger with the pages on top
/// (four of them: as small as in the list, or they took the room of what the row says)
fn seg_px(n: usize) -> f32 { if crate::prefrail::drawn() && n < 4 { 12.0 } else { 11.0 } }
/// a segmented choice's width: 220 at least, wider when its words need it
fn segmented_w(p: &mut Painter, opts: &[(Lit, &str)], s: f32) -> f32 {
    let cell = opts.iter().map(|o| p.width_k(o.1, seg_px(opts.len()) * s, 5) / s + 22.0).fold(0.0f32, f32::max);
    (cell * opts.len() as f32 + 8.0).max(220.0)
}

const POP_ROWS: usize = 10;

fn segmented(p: &mut Painter, opts: &[(Lit, &str)], s: f32) -> bool {
    opts.len() <= 4 && opts.iter().map(|o| p.width(o.1, 12.0 * s) / s + 28.0).sum::<f32>() <= 380.0
}
fn choice_w(p: &mut Painter, opts: &[(Lit, &str)], s: f32) -> f32 {
    if segmented(p, opts, s) { opts.iter().map(|o| p.width(o.1, 12.0 * s) / s + 28.0).sum::<f32>() + 6.0 }
    else { opts.iter().map(|o| p.width(o.1, 12.5 * s) / s).fold(120.0f32, f32::max) + 48.0 }
}

fn finish(pm: &mut PixmapMut, progress: f32) {
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}

/// what a shortcut's row says in place of its words while its keys are recorded, or while one of
/// its buttons is under the pointer: the first of these that fits is shown (none: its own words)
fn key_hints(st: &Prefs, i: usize, key: &str, said: Option<&str>) -> Vec<String> {
    let rec = st.recording == Some(i);
    // (keys for the screen: any, one after the other)
    if key == "pad-add" { return if rec { vec!["Press each key to add. Esc when you're done".into(), "Esc when you're done".into()] } else { Vec::new() }; }
    if key == "pad-key" { return if rec { vec!["Press the new key. Esc cancels".into()] } else { Vec::new() }; }
    if let Some(m) = said {
        // (keys another shortcut has: other keys can be pressed at once, or Replace takes them)
        let can = st.bind_msg.as_ref().is_some_and(|b| b.0 == i && b.3);
        return if rec && can { vec![crate::i18n::trf("{}. Press other keys, or Replace", &[&m])] } else { Vec::new() };
    }
    if !rec { return Vec::new(); }
    let l: &[&str] = if key == "bind-add" || st.rec_from.is_none() { &["Press the keys now, with Super, Ctrl, Alt or Shift. Esc cancels", "Press the keys now. Esc cancels", "Press the keys now"] }
        else { &["Press the new keys. Backspace takes the keys away, Esc cancels", "Press the new keys. Esc cancels", "Press the new keys"] };
    l.iter().map(|t| t.to_string()).collect()
}

/// how wide a text box with a button after it is
fn btn_field(r: &Row) -> f32 { if r.key == "bind-cmd" { 250.0 } else { 200.0 } }

/// how long a setting found by the search stays ringed
const FOUND_MS: f32 = 2200.0;

/// the scroll that shows a row (its top `top` on the page, `h` tall) whole in a view `view` tall
/// now scrolled to `scroll`: as it is when it's already seen, else just far enough (12 to spare)
pub fn reveal_to(top: f32, h: f32, scroll: f32, view: f32) -> f32 {
    if top < scroll { (top - 12.0).max(0.0) }
    else if top + h > scroll + view { (top + h - view + 12.0).min(top.max(0.0)) }
    else { scroll }
}

/// what a key does while a shortcut is being recorded
#[derive(Debug, PartialEq)]
pub enum RecKey { Wait, Cancel, Clear, Keys(String),
    /// a key used for typing with no Super, Ctrl or Alt: not taken (still recording)
    Bare(String) }

/// the keys pressed, as a shortcut's are recorded (Chisel's window has its own)
pub fn keys_said(code: u32, sym: smithay_client_toolkit::seat::keyboard::Keysym, mods: [bool; 4]) -> RecKey {
    let name = if sym == smithay_client_toolkit::seat::keyboard::Keysym::Escape { Some("Escape".to_string()) } else { crate::keyspage::key_of(code).or_else(|| key_name(code, sym)) };
    rec_key(name.as_deref(), mods)
}

/// a key pressed while recording (its name from key_name; None: a modifier alone, wait for the
/// rest). Esc alone cancels, Backspace or Delete alone clears; with Super, Ctrl, Alt or Shift held
/// they are keys like any other. A typing key (a letter, Space, Enter…) needs Super, Ctrl or Alt:
/// alone (or with Shift) it was saved as it was, and the desktop then took that key from every
/// app (Enter or Space opened the shortcut's app, on DriftWM after its own shortcut took the
/// modifier's key away)
fn rec_key(name: Option<&str>, mods: [bool; 4]) -> RecKey {
    let Some(k) = name.filter(|k| !k.is_empty()) else { return RecKey::Wait };
    if mods == [false; 4] {
        match k { "Escape" => return RecKey::Cancel, "BackSpace" | "Delete" => return RecKey::Clear, _ => {} }
    }
    if !mods[0] && !mods[1] && !mods[2] && !alone_ok(k) { return RecKey::Bare(combo(mods, k)); }
    RecKey::Keys(combo(mods, k))
}

/// how many of a mouse's buttons this desktop can have shortcuts on (keys.py's refused says the same)
fn mouse_most() -> u32 { if crate::umbriel::bedrock() || crate::hypr::here() { 16 } else if crate::sway::here() || crate::mango::here() { 8 } else { 5 } }
/// a mouse's button as a shortcut's key, in niri's words; the 6th and on by their number. (A
/// desktop that knows back and forward alone takes the 6th and 7th for those, as Linux names them)
fn mouse_key(code: u32, most: u32) -> Option<String> {
    Some(match code {
        0x112 => "MouseMiddle".into(),
        0x113 => "MouseBack".into(),
        0x114 => "MouseForward".into(),
        0x115..=0x11f if code - 271 <= most => format!("Mouse{}", code - 271),
        0x115 => "MouseForward".into(),
        0x116 => "MouseBack".into(),
        _ => return None,
    })
}

/// a key that can be a shortcut by itself: F-keys, Print, Pause, media and other special keys
/// (scripts/keys.py has the same rule)
fn alone_ok(k: &str) -> bool {
    k.starts_with("XF86") || matches!(k, "Print" | "Pause" | "Scroll_Lock" | "Menu" | "Help" | "Cancel" | "MouseBack" | "MouseForward")
        || k.strip_prefix('F').or(k.strip_prefix("Mouse")).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// keys (as combo writes them) that are a single one used for typing
pub fn typing_key(k: &str) -> bool {
    let parts: Vec<&str> = k.split('+').collect();
    !parts.iter().any(|p| matches!(*p, "Super" | "Ctrl" | "Alt")) && parts.last().is_some_and(|k| !k.is_empty() && !alone_ok(k))
}

/// the keys as keys.py takes them: "Super+Shift+B"
fn combo(mods: [bool; 4], key: &str) -> String {
    let mut parts: Vec<&str> = ["Super", "Ctrl", "Alt", "Shift"].iter().zip(mods).filter(|(_, on)| *on).map(|(n, _)| *n).collect();
    parts.push(key);
    parts.join("+")
}

/// a key in niri's (and keys.py's) words, by where it is on the keyboard (so Shift+1 is 1, not !),
/// else by its keysym; a modifier alone is none
fn key_name(code: u32, sym: smithay_client_toolkit::seat::keyboard::Keysym) -> Option<String> {
    const SCAN: &[(u32, &str)] = &[
        (10, "1"), (11, "2"), (12, "3"), (13, "4"), (14, "5"), (15, "6"), (16, "7"), (17, "8"), (18, "9"), (19, "0"), (20, "Minus"), (21, "Equal"),
        (24, "Q"), (25, "W"), (26, "E"), (27, "R"), (28, "T"), (29, "Y"), (30, "U"), (31, "I"), (32, "O"), (33, "P"), (34, "BracketLeft"), (35, "BracketRight"),
        (38, "A"), (39, "S"), (40, "D"), (41, "F"), (42, "G"), (43, "H"), (44, "J"), (45, "K"), (46, "L"), (47, "Semicolon"), (48, "Apostrophe"), (49, "Grave"),
        (51, "Backslash"), (52, "Z"), (53, "X"), (54, "C"), (55, "V"), (56, "B"), (57, "N"), (58, "M"), (59, "Comma"), (60, "Period"), (61, "Slash"),
        (9, "Escape"), (22, "BackSpace"), (23, "Tab"), (36, "Return"), (65, "Space"), (104, "Return"), (107, "Print"),
        (67, "F1"), (68, "F2"), (69, "F3"), (70, "F4"), (71, "F5"), (72, "F6"), (73, "F7"), (74, "F8"), (75, "F9"), (76, "F10"), (95, "F11"), (96, "F12"),
        (110, "Home"), (111, "Up"), (112, "Page_Up"), (113, "Left"), (114, "Right"), (115, "End"), (116, "Down"), (117, "Page_Down"), (118, "Insert"), (119, "Delete"),
    ];
    // (the modifiers themselves: Shift, Control, Alt, Super, AltGr…)
    let raw = sym.raw();
    if (0xffe1..=0xffee).contains(&raw) || raw == 0xfe03 { return None; }
    if let Some((_, n)) = SCAN.iter().find(|(c, _)| *c == code + 8) { return Some(n.to_string()); }
    let n = sym.name()?;
    let n = if let Some(x) = n.strip_prefix("XF86XK_") { format!("XF86{x}") } else { n.strip_prefix("XK_").unwrap_or(n).to_string() };
    (!n.is_empty()).then_some(n)
}

#[cfg(test)]
mod arr_tests {
    use super::Arr;
    fn two() -> Arr { Arr { screens: vec![("A".into(), 0.0, 0.0, 2560.0, 1440.0), ("B".into(), 2560.0, 0.0, 1920.0, 1080.0)], view: (0.1, 0.0, 0.0), ..Default::default() } }
    #[test]
    fn settles_beside_lined_up() {
        // B dragged to the left of A, a little low: it lands touching A's left edge, tops level
        let mut a = two();
        a.grab(1, 260.0, 10.0);
        a.moved(-150.0, 14.0);
        a.drop_it();
        let (b, aa) = (&a.screens[1], &a.screens[0]);
        assert_eq!(b.1 + b.3, aa.1, "touching: {:?}", a.screens);
        assert_eq!(b.2, aa.2);
        assert_eq!(a.screens.iter().map(|s| s.1).fold(f32::MAX, f32::min), 0.0);
    }
    #[test]
    fn settles_below_never_overlapping() {
        // B dropped right on top of A: it goes to the nearest free side
        let mut a = two();
        a.grab(1, 260.0, 10.0);
        a.moved(50.0, 60.0);
        a.drop_it();
        let (b, aa) = (&a.screens[1], &a.screens[0]);
        let overlap = b.1 < aa.1 + aa.3 && b.1 + b.3 > aa.1 && b.2 < aa.2 + aa.4 && b.2 + b.4 > aa.2;
        assert!(!overlap, "{:?}", a.screens);
    }
}

/// niri's animations a ready-made set covers (the workspace switch has its own page)
pub const ANIM_KINDS: &[&str] = &["window-open", "window-close", "window-movement", "window-resize", "horizontal-view-movement", "overview-open-close", "recent-windows-close", "screenshot-ui-open", "config-notification-open-close", "exit-confirmation-open-close"];

/// the ready-made sets (Settings → Animations), as the shell has them: each animation's value, the ones left out niri's own
pub const ANIM_PRESETS: &[(&str, &[(&str, &str)])] = &[
    ("monolith", &[("window-open", "{ duration-ms 180; curve \"ease-out-expo\"; }"), ("window-close", "{ duration-ms 140; curve \"ease-out-quad\"; }"), ("window-movement", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), ("window-resize", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), ("horizontal-view-movement", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), ("workspace-switch", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), ("overview-open-close", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), ("screenshot-ui-open", "{ duration-ms 200; curve \"ease-out-quad\"; }"), ("config-notification-open-close", "{ spring damping-ratio=0.6 stiffness=1000 epsilon=0.001; }"), ("exit-confirmation-open-close", "{ spring damping-ratio=0.6 stiffness=500 epsilon=0.01; }")]),
    ("snappy", &[("window-open", "{ duration-ms 110; curve \"ease-out-expo\"; }"), ("window-close", "{ duration-ms 90; curve \"ease-out-quad\"; }"), ("window-movement", "{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.0001; }"), ("window-resize", "{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.0001; }"), ("horizontal-view-movement", "{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.0001; }"), ("workspace-switch", "{ spring damping-ratio=1.0 stiffness=1600 epsilon=0.0001; }"), ("overview-open-close", "{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.0001; }"), ("recent-windows-close", "{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.001; }"), ("screenshot-ui-open", "{ duration-ms 120; curve \"ease-out-quad\"; }"), ("config-notification-open-close", "{ spring damping-ratio=0.8 stiffness=1600 epsilon=0.001; }"), ("exit-confirmation-open-close", "{ spring damping-ratio=0.8 stiffness=900 epsilon=0.01; }")]),
    ("smooth", &[("window-open", "{ duration-ms 300; curve \"ease-out-expo\"; }"), ("window-close", "{ duration-ms 220; curve \"ease-out-cubic\"; }"), ("window-movement", "{ spring damping-ratio=1.0 stiffness=450 epsilon=0.0001; }"), ("window-resize", "{ spring damping-ratio=1.0 stiffness=450 epsilon=0.0001; }"), ("horizontal-view-movement", "{ spring damping-ratio=1.0 stiffness=450 epsilon=0.0001; }"), ("workspace-switch", "{ spring damping-ratio=1.0 stiffness=500 epsilon=0.0001; }"), ("overview-open-close", "{ spring damping-ratio=1.0 stiffness=450 epsilon=0.0001; }"), ("recent-windows-close", "{ spring damping-ratio=1.0 stiffness=450 epsilon=0.001; }"), ("screenshot-ui-open", "{ duration-ms 280; curve \"ease-out-cubic\"; }"), ("config-notification-open-close", "{ spring damping-ratio=0.7 stiffness=700 epsilon=0.001; }"), ("exit-confirmation-open-close", "{ spring damping-ratio=0.7 stiffness=400 epsilon=0.01; }")]),
    ("bouncy", &[("window-open", "{ duration-ms 260; curve \"ease-out-expo\"; }"), ("window-close", "{ duration-ms 150; curve \"ease-out-quad\"; }"), ("window-movement", "{ spring damping-ratio=0.65 stiffness=700 epsilon=0.0001; }"), ("window-resize", "{ spring damping-ratio=0.7 stiffness=700 epsilon=0.0001; }"), ("horizontal-view-movement", "{ spring damping-ratio=0.7 stiffness=700 epsilon=0.0001; }"), ("workspace-switch", "{ spring damping-ratio=0.75 stiffness=700 epsilon=0.0001; }"), ("overview-open-close", "{ spring damping-ratio=0.75 stiffness=700 epsilon=0.0001; }"), ("recent-windows-close", "{ spring damping-ratio=0.75 stiffness=700 epsilon=0.001; }"), ("screenshot-ui-open", "{ duration-ms 220; curve \"ease-out-expo\"; }"), ("config-notification-open-close", "{ spring damping-ratio=0.5 stiffness=900 epsilon=0.001; }"), ("exit-confirmation-open-close", "{ spring damping-ratio=0.5 stiffness=500 epsilon=0.01; }")]),
    ("niri", &[]),
];

/// a border side as niri's config has it: its colour, the colour it fades to ("": one colour), the angle
pub fn border_side(niri: &serde_json::Map<String, Value>, side: &str) -> (String, String, f64) {
    let raw = |k: &str| niri.get(&format!("layout/border|{side}-{k}")).and_then(|x| x.as_str()).map(String::from).unwrap_or_default();
    let g = raw("gradient");
    let grab = |pat: &str| g.split(pat).nth(1).and_then(|r| r.split('"').next()).map(String::from);
    if let (Some(a), Some(b)) = (grab("from=\""), grab("to=\"")) {
        let angle = g.split("angle=").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|x| x.parse().ok()).unwrap_or(180.0);
        return (a, b, angle);
    }
    let c = raw("color").trim_matches('"').to_string();
    (if c.is_empty() { if side == "active" { "#ffffff".into() } else { "#505050".into() } } else { c }, String::new(), 180.0)
}

/// the screens in order (the main one first) and each one's workspaces (scripts/workspaces.py read)
pub fn workspaces() -> &'static Mutex<(Vec<String>, Value)> { static W: OnceLock<Mutex<(Vec<String>, Value)>> = OnceLock::new(); W.get_or_init(|| Mutex::new((Vec::new(), Value::Null))) }
pub fn workspaces_load() {
    // (the screens left to right: the leftmost is the main one, as the installer has it)
    let mut screens: Vec<(i64, String)> = if crate::hypr::here() {
        std::process::Command::new("hyprctl").args(["monitors", "-j"]).output().ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            .and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(|m| Some((m["x"].as_i64().unwrap_or(0), m["name"].as_str()?.to_string()))).collect()
    } else {
        outputs().as_object().cloned().unwrap_or_default().iter().map(|(n, o)| (o["logical"]["x"].as_i64().unwrap_or(i64::MAX), n.clone())).collect()
    };
    screens.sort();
    // (Umbriel: each screen's count in its config's [output.NAME] tables, none for made-as-used)
    let counts = if crate::umbriel::real() {
        let conf: Value = umbriel_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Value::Object(conf["outputs"].as_object().into_iter().flatten().filter_map(|(n, o)| Some((n.clone(), Value::from(o["workspaces"].as_i64()?)))).collect())
    } else {
        crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/workspaces.py")).arg("read").stderr(std::process::Stdio::null()).output().ok())
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or(Value::Null)
    };
    *workspaces().lock().unwrap_or_else(|e| e.into_inner()) = (screens.into_iter().map(|s| s.1).collect(), counts);
}

/// Bedrock's layout for each workspace: layouts.toml beside its config.toml (Bedrock writes it too, by
/// the layout's key): (whether it's on, {"1": "tiling"})
pub fn rock_layouts() -> (bool, std::collections::BTreeMap<String, String>) {
    rock_layouts_in(&std::fs::read_to_string(main_screen_file().with_file_name("layouts.toml")).unwrap_or_default())
}
fn rock_layouts_in(text: &str) -> (bool, std::collections::BTreeMap<String, String>) { text.parse().map(|d| rock_layouts_of(&d)).unwrap_or_default() }
/// …as Bedrock reads it: any way TOML writes them ('canvas' counts as "canvas"), under any of the
/// names Bedrock takes
fn rock_layouts_of(d: &toml_edit::DocumentMut) -> (bool, std::collections::BTreeMap<String, String>) {
    let mode = |m: &str| Some(match m.trim().to_ascii_lowercase().as_str() {
        "scrolling" | "scroll" | "strip" | "umbriel" | "niri" => "scrolling",
        "tiling" | "tile" | "hyprland" | "hypr" | "dwindle" => "tiling",
        "canvas" | "board" | "drift" | "driftwm" | "floating" => "canvas",
        _ => return None,
    }.to_string());
    let each = d.get("workspaces").and_then(|t| t.as_table_like()).into_iter().flat_map(|t| t.iter())
        .filter(|(k, _)| k.parse::<u32>().is_ok_and(|n| (1..=10).contains(&n))).filter_map(|(k, v)| Some((k.to_string(), mode(v.as_str()?)?))).collect();
    (d.get("on").and_then(|x| x.as_bool()) == Some(true), each)
}
/// one of them changed in the file's text; everything else in it stays as it's written (the ones
/// written another way than Settings does were lost, #1271)
fn rock_layouts_with(text: &str, k: &str, v: &Value) -> Result<String, String> {
    let mut d: toml_edit::DocumentMut = text.parse().map_err(|_| crate::i18n::tr("Bedrock's layouts.toml has a mistake in it. It's left as it is: correct it, then try again.").to_string())?;
    if k == "on" { d["on"] = toml_edit::value(v.as_bool() == Some(true)); }
    else {
        if d.get("on").is_none() { d["on"] = toml_edit::value(false); }
        if d.get("workspaces").is_none() { d["workspaces"] = toml_edit::table(); }
        let t = d["workspaces"].as_table_like_mut().ok_or_else(|| crate::i18n::tr("Bedrock's layouts.toml has a mistake in it. It's left as it is: correct it, then try again.").to_string())?;
        match v.as_str().filter(|x| !x.is_empty()) { Some(x) => { t.insert(k, toml_edit::value(x)); } None => { t.remove(k); } }
    }
    let out = d.to_string();
    Ok(if text.trim().is_empty() { format!("# Bedrock's layout for each workspace: Settings → Workspaces writes it.\n{out}") } else { out })
}
/// written, and Bedrock told
pub fn rock_layouts_set(k: &str, v: &Value) -> Result<(), String> {
    let f = main_screen_file().with_file_name("layouts.toml");
    let text = match std::fs::read_to_string(&f) { Ok(t) => t, Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(), Err(e) => return Err(e.to_string()) };
    let out = rock_layouts_with(&text, k, v)?;
    crate::secure::swap_in(&f, &out).map_err(|e| e.to_string())?;
    crate::umbriel::act("reload-config", serde_json::json!({}));
    Ok(())
}
/// the layout every workspace without its own has: the one last picked, else config.toml's
fn rock_mode() -> String {
    let base = std::env::var("XDG_STATE_HOME").ok().filter(|x| x.starts_with('/')).unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    let kept = std::fs::read_to_string(format!("{base}/bedrock/mode")).unwrap_or_default();
    match kept.split_whitespace().next() { Some(m @ ("scrolling" | "tiling" | "canvas")) => m.to_string(), _ => {
        let conf = std::fs::read_to_string(main_screen_file().with_file_name("config.toml")).unwrap_or_default();
        let (mut sec, mut mode) = (String::new(), String::new());
        for l in conf.lines().map(|l| l.split(" #").next().unwrap_or("").trim()) {
            if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); }
            else if let Some((k, x)) = l.split_once('=') { if sec == "general" && k.trim() == "mode" { mode = x.trim().trim_matches('"').to_string(); } }
        }
        match mode.as_str() { "tiling" | "tile" | "hyprland" | "hypr" | "dwindle" => "tiling", "canvas" | "board" | "drift" | "driftwm" | "floating" => "canvas", _ => "scrolling" }.to_string()
    } }
}

/// a switch's value in the settings file now (dyn rows that come and go with it)
fn prefs_on(key: &str) -> bool { get(&load(), key).as_bool() == Some(true) }

/// the screens, in `niri msg -j outputs`' shape (Hyprland's by scripts/hypr_monitors.py)
/// a screen's HDR switch or its brightness as just set, shown before the compositor is read back
/// a screen's brightness as just set (shown at once; the monitor takes a moment)
pub fn bright_said(name: &str, v: f64) { defapps().insert(format!("bright:{name}"), (format!("{}", v.round()), &[])); }

/// whether the page shown last was the screens' (the monitors are looked for as it opens)
static DISPLAY_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn hdr_said(name: &str, hdr: Option<bool>, sdr: Option<f64>) {
    outputs_forget();
    if let Some(h) = hdr { defapps().insert(format!("hdr:{name}"), (if h { "1" } else { "0" }.to_string(), &[])); }
    if let Some(b) = sdr { defapps().insert(format!("sdr:{name}"), (format!("{b}"), &[])); }
}

/// (the answer kept for a moment: one look at the Displays page asks half a dozen times, each a
/// round trip to the compositor or a helper started (Hyprland's: a tenth of a second each).
/// Anything Settings sets about a screen lets it go: outputs_forget)
pub fn outputs() -> Value {
    {
        let k = OUTPUTS_KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, v)) = k.as_ref() { if t.elapsed().as_millis() < 150 { return v.clone(); } }
    }
    let v = outputs_now();
    *OUTPUTS_KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), v.clone()));
    v
}
static OUTPUTS_KEPT: Mutex<Option<(std::time::Instant, Value)>> = Mutex::new(None);
/// the screens asked again at the next look (something about them was just set)
pub fn outputs_forget() { *OUTPUTS_KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None; }
fn outputs_now() -> Value {
    // (mango: asked over Wayland, wlr-output-management; its own IPC has no list of sizes and rates)
    // (DriftWM too: the same protocol)
    if crate::mango::here() || crate::drift::here() || crate::sway::here() || crate::umbriel::here() {
        let mut v = crate::mangoout::outputs();
        // (Bedrock: the screens showing another's picture, which the protocol has no word for)
        if crate::umbriel::bedrock() {
            if let (Some(o), Value::Object(m)) = (v.as_object_mut(), crate::umbriel::mirrors()) {
                for (n, of) in m { if let Some(x) = o.get_mut(&n) { x["mirror_of"] = of; } }
            }
            // (and whether each follows its frames: variable refresh rate)
            if let (Some(o), Value::Object(m)) = (v.as_object_mut(), crate::umbriel::vrrs()) {
                for (n, how) in m { if let Some(x) = o.get_mut(&n) { x["vrr"] = how; } }
            }
            // (and HDR: whether each can, is in it, and how bright the desktop is there)
            if let (Some(o), Value::Object(m)) = (v.as_object_mut(), crate::umbriel::hdrs()) {
                for (n, how) in m { if let Some(x) = o.get_mut(&n) { x["hdr"] = how; } }
            }
        }
        return v;
    }
    let out = if crate::hypr::here() {
        crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/hypr_monitors.py")).arg("read").stderr(std::process::Stdio::null()).output().ok())
    } else {
        std::process::Command::new("niri").args(["msg", "-j", "outputs"]).stderr(std::process::Stdio::null()).output().ok()
    };
    out.and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or_default()
}

// ── Hyprland: the niri rows read and written as Hyprland's options ──
// (niri_read gives what Hyprland has in niri's shape, so the rows, the border colours and the
// screens work as they are; niri_write writes Hyprland's: scripts/hypr_input.py, hypr_borders.py,
// hypr_cursor.sh, hypr_monitors.py)

/// a niri setting's Hyprland option (hypr_input.py)
fn hypr_opt(spec: &str) -> Option<&'static str> {
    Some(match spec {
        "layout|gaps" => "general:gaps_out",
        "window-rule|geometry-corner-radius" => "decoration:rounding",
        "input/keyboard|repeat-delay" => "input:repeat_delay",
        "input/keyboard|repeat-rate" => "input:repeat_rate",
        "input/keyboard|numlock" => "input:numlock_by_default",
        "input/keyboard/xkb|layout" => "input:kb_layout",
        "input/keyboard/xkb|options" => "input:kb_options",
        "input/mouse|accel-speed" => "input:sensitivity",
        "input/mouse|accel-profile" => "input:accel_profile",
        "input/mouse|scroll-factor" => "input:scroll_factor",
        "input/mouse|natural-scroll" => "input:natural_scroll",
        "input/touchpad|tap" => "input:touchpad:tap-to-click",
        "input/touchpad|natural-scroll" => "input:touchpad:natural_scroll",
        "input/touchpad|dwt" => "input:touchpad:disable_while_typing",
        _ => return None,
    })
}

/// whether a row means something on Hyprland (a niri one only if Hyprland has its like)
fn hypr_has(key: &str) -> bool {
    if !is_niri_key(key) && key != "anim:preset" { return true; }
    let spec = key.split_once(':').map_or("", |x| x.1);
    hypr_opt(spec).is_some() || spec.starts_with("output \"") || key == "niri-flat:input/mouse" || key == "niri-off:animations"
        || matches!(key, "niri:layout/border|width" | "niri-onoff:layout/border" | "niri:cursor|xcursor-size")
}

/// Hyprland options set through hypr_input.py (its own list of the ones it takes)
pub fn hypr_set_opts(pairs: &[(&str, String)]) -> bool {
    let mut a = vec!["set"];
    for (k, v) in pairs { a.push(k); a.push(v); }
    hypr_script("hypr_input.py", &a).is_some_and(|o| o.contains("\"ok\": true"))
}

pub(crate) fn hypr_script(name: &str, args: &[&str]) -> Option<String> {
    let d = crate::makepal::shell_dir()?;
    let mut c = if name.ends_with(".sh") { std::process::Command::new("sh") } else { std::process::Command::new("python3") };
    let o = c.arg(d.join("scripts").join(name)).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn hypr_read(specs: &[String]) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let need = |pre: &str| specs.iter().any(|s| s.starts_with(pre));
    let opts: Value = if specs.iter().any(|s| hypr_opt(s).is_some() || s == "animations|off") { hypr_script("hypr_input.py", &["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() } else { Value::Null };
    let borders: Value = if need("layout/border") { hypr_script("hypr_borders.py", &["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() } else { Value::Null };
    let outs = if need("output \"") { outputs() } else { Value::Null };
    for spec in specs {
        let x = if let Some(o) = hypr_opt(spec) {
            let v = &opts[o];
            match v {
                Value::Bool(true) => Value::Bool(true),
                Value::Bool(false) | Value::Null => Value::Null,
                Value::Number(n) => Value::String(n.to_string()),
                Value::String(t) if t.is_empty() => Value::Null,
                Value::String(t) => Value::String(format!("\"{t}\"")),
                _ => Value::Null,
            }
        } else {
            match spec.as_str() {
                "animations|off" => if opts["animations:enabled"] == Value::Bool(false) { Value::Bool(true) } else { Value::Null },
                // (no border: width 0, read as off)
                "layout/border|width" => match borders["width"].as_i64().unwrap_or(2) { 0 => Value::Null, w => Value::String(w.to_string()) },
                "layout/border|on" => if borders["width"].as_i64().unwrap_or(2) > 0 { Value::Bool(true) } else { Value::Null },
                "layout/border|active-color" | "layout/border|inactive-color" | "layout/border|active-gradient" | "layout/border|inactive-gradient" => {
                    let (side, kind) = spec[14..].split_once('-').unwrap_or(("active", "color"));
                    let b = &borders[side];
                    let (a, to, angle) = (b["a"].as_str().unwrap_or(""), b["b"].as_str().unwrap_or(""), b["angle"].as_f64().unwrap_or(45.0));
                    match kind {
                        "color" if !a.is_empty() => Value::String(format!("\"{a}\"")),
                        "gradient" if !a.is_empty() && !to.is_empty() => Value::String(format!("from=\"{a}\" to=\"{to}\" angle={angle}")),
                        _ => Value::Null,
                    }
                }
                "cursor|xcursor-size" => hypr_script("hypr_cursor.sh", &["read"]).map(|t| hypr_cursor_now(&t).1).filter(|t| !t.is_empty()).map_or(Value::Null, Value::String),
                s if s.starts_with("output \"") => {
                    let (name, what) = s[8..].split_once("\"|").unwrap_or(("", ""));
                    // (off: a screen there that isn't drawn; its mode and scale: what it has now, the rows' own)
                    if what == "off" && outs[name].is_object() && !outs[name]["logical"].is_object() { Value::Bool(true) } else { Value::Null }
                }
                _ => Value::Null,
            }
        };
        m.insert(spec.clone(), x);
    }
    m
}

/// A slider being dragged on Hyprland: its option set live through Hyprland's socket, with no
/// file written (each write had Hyprland read its whole config again and Settings ask it for every
/// option back, so the slider crawled behind the pointer). The file is written once, when it's let
/// go (niri_write). False when this one can't be set like that
pub fn hypr_live(key: &str, val: &Value) -> bool {
    let n = val.as_f64().unwrap_or(0.0);
    let spec = key.split_once(':').map_or("", |x| x.1);
    let pairs: Vec<(&str, String)> = match key {
        "niri:layout|gaps" => vec![("general:gaps_out", format!("{}", n.round())), ("general:gaps_in", format!("{}", (n.round() / 2.0).round()))],
        "niri:layout/border|width" => vec![("general:border_size", format!("{}", n.round()))],
        _ => match hypr_opt(spec) { Some(o) if val.is_number() && o != "input:kb_layout" => vec![(o, format!("{n}"))], _ => return false },
    };
    // ("general:gaps_out" -> { general = { ["gaps_out"] = 10 } }, the same table the file has)
    let mut parts = Vec::new();
    for (o, v) in &pairs {
        let path: Vec<&str> = o.split(':').collect();
        let mut t = v.clone();
        for p in path.iter().rev() { t = format!("{{ [\"{p}\"] = {t} }}"); }
        parts.push(format!("hl.config({t})"));
    }
    crate::hypr::eval(&parts.join("; "))
}

/// The pointer hidden by itself after `secs` without moving (Devices → Keyboard & mouse), or never:
/// Hyprland's cursor:inactive_timeout (seconds, 0 never) in Monolith's part of its config, niri's
/// cursor { hide-after-inactive-ms } (taken out again when it's off)
pub fn pointer_hide_apply(on: bool, secs: f64) -> bool {
    let secs = if secs.is_finite() { secs.clamp(0.5, 3600.0) } else { 3.0 };
    if crate::hypr::here() {
        let t = if on { format!("{secs}") } else { "0".to_string() };
        return hypr_script("hypr_input.py", &["set", "cursor:inactive_timeout", &t]).is_some_and(|o| o.contains("\"ok\": true"));
    }
    // (mango: whole seconds, 0 never)
    if crate::mango::here() { return mango_set(&[("cursor_hide_timeout", if on { format!("{}", secs.round().max(1.0) as u64) } else { "0".into() })]); }
    // (Bedrock: its own look.toml. niri's config was written there, and nothing hid)
    if crate::umbriel::bedrock() { return crate::winlook::bedrock_pointer_hide(if on { (secs * 1000.0).round() as i64 } else { 0 }); }
    // (DriftWM, sway and Umbriel have no such setting, and niri's config isn't theirs)
    if std::env::var_os("NIRI_SOCKET").is_none() { return false; }
    let Some(dir) = crate::makepal::shell_dir() else { return false };
    let nd = niri_dir();
    let mut c = std::process::Command::new("python3");
    c.arg(dir.join("scripts/niri_conf.py"));
    if on { c.args(["set", &nd, "cursor", "hide-after-inactive-ms", &format!("{}", (secs * 1000.0).round() as u64)]); } else { c.args(["unset", &nd, "cursor", "hide-after-inactive-ms"]); }
    c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Blur strength (1 a light haze … 8 very soft) as Hyprland's blur: its passes and size, by the
/// rule niri's follow (niriconf.rs: passes, and an offset of 1 + 0.6 for each), so a strength
/// looks alike on both. 3, where Settings starts, is the 3 and 3 Monolith's Hyprland config has
fn hypr_blur_of(strength: f64) -> (u32, u32) {
    let n = strength.round().clamp(1.0, 8.0);
    ((1.0 + n * 0.6).round() as u32, n as u32)
}
/// Blur strength on Hyprland, set live (nothing written): niri's is in its config (niriconf.rs)
pub fn hypr_blur_live(strength: f64) -> bool {
    let (size, passes) = hypr_blur_of(strength);
    crate::hypr::eval(&format!("hl.config({{ decoration = {{ blur = {{ size = {size}, passes = {passes} }} }} }})"))
}
/// the same written to Monolith's part of Hyprland's config, so it stays
pub fn hypr_blur_write(strength: f64) -> bool {
    let (size, passes) = hypr_blur_of(strength);
    hypr_script("hypr_input.py", &["set", "decoration:blur:size", &size.to_string(), "decoration:blur:passes", &passes.to_string()]).is_some_and(|o| o.contains("\"ok\": true"))
}

// ── mango: the niri rows read and written as mango's options ──
// (as Hyprland's above. scripts/mango_conf.py keeps them in ~/.config/mango/monolith/settings.conf
// and tells the running mango; the screens come from wlr-output-management, mangoout.rs)

/// a niri setting's mango option, and what mango uses when no config sets it
fn mango_opt(spec: &str) -> Option<(&'static str, &'static str)> {
    Some(match spec {
        "layout|gaps" => ("gap_outer_horizontal", "10"),
        "layout/border|width" => ("border_px", "4"),
        "window-rule|geometry-corner-radius" => ("border_radius", "0"),
        "input/keyboard|repeat-delay" => ("repeat_delay", "600"),
        "input/keyboard|repeat-rate" => ("repeat_rate", "25"),
        "input/keyboard|numlock" => ("numlock_on", "0"),
        "input/keyboard/xkb|layout" => ("xkb_rules_layout", "us"),
        "input/keyboard/xkb|options" => ("xkb_rules_options", ""),
        "input/mouse|accel-speed" => ("mouse_accel_speed", "0"),
        "input/mouse|accel-profile" => ("mouse_accel_profile", "2"),
        "input/mouse|scroll-factor" => ("axis_scroll_factor", "1"),
        "input/mouse|natural-scroll" => ("mouse_natural_scrolling", "0"),
        "input/touchpad|tap" => ("tap_to_click", "1"),
        "input/touchpad|natural-scroll" => ("trackpad_natural_scrolling", "0"),
        "input/touchpad|dwt" => ("trackpad_disable_while_typing", "1"),
        "input/touchpad|accel-speed" => ("trackpad_accel_speed", "0"),
        "cursor|xcursor-size" => ("cursor_size", "24"),
        "cursor|xcursor-theme" => ("cursor_theme", ""),
        _ => return None,
    })
}

/// whether a row means something on mango (a niri one only if mango has its like)
fn mango_has(key: &str) -> bool {
    // (window animations: the ones mango has, opening, closing and moving; the rest are niri's own)
    if let Some(rest) = key.strip_prefix("anim:") { return rest == "preset" || rest.split(':').next().is_some_and(|k| crate::pages::MANGO_ANIMS.contains(&k)); }
    // (borders are one colour on mango; Alt+Tab is mango's own switcher; its layer blur shows the
    // wallpaper, over a fullscreen app too)
    if matches!(key, "border:active:mode" | "border:inactive:mode" | "border:active:angle" | "border:inactive:angle" | "alttab.theme" | "theme.blurOverFullscreen") { return false; }
    if !is_niri_key(key) { return true; }
    let spec = key.split_once(':').map_or("", |x| x.1);
    mango_opt(spec).is_some() || spec.starts_with("output \"") || matches!(key, "niri-flat:input/mouse" | "niri-off:animations" | "niri-onoff:layout/border" | "niri-speed:animations" | "niri-shotdir")
}

/// a row shown on mango: a niri row mango has the like of, as if it were niri
fn mango_shown(v: &Value, niri: &serde_json::Map<String, Value>, r: &Row) -> bool {
    fn go(v: &Value, niri: &serde_json::Map<String, Value>, s: &Show) -> bool {
        match s { Show::Niri => true, Show::All(l) => l.iter().all(|x| go(v, niri, x)), other => shown(v, niri, other) }
    }
    // (the window animations' rows are niri's, as is its switch)
    if is_niri_key(r.key) || r.key.starts_with("anim:") { go(v, niri, &r.show) } else { shown(v, niri, &r.show) }
}

fn mango_script(args: &[&str]) -> Option<String> { hypr_script("mango_conf.py", args) }

// ── DriftWM: the niri rows read and written as its config's values ──
// (scripts/drift_conf.py keeps them in ~/.config/driftwm/monolith/settings.json and makes
// config.toml again, which DriftWM reads again by itself; DriftWM checks it first, and a value it
// refuses isn't kept. The screens come from wlr-output-management, as on mango)

/// a niri setting's DriftWM value (dotted, as in its config)
fn drift_opt(spec: &str) -> Option<&'static str> {
    Some(match spec {
        "layout/border|width" => "decorations.border_width",
        "layout/border|active-color" => "decorations.border_color_focused",
        "layout/border|inactive-color" => "decorations.border_color",
        "window-rule|geometry-corner-radius" => "decorations.corner_radius",
        "input/keyboard|repeat-delay" => "input.keyboard.repeat_delay",
        "input/keyboard|repeat-rate" => "input.keyboard.repeat_rate",
        "input/keyboard|numlock" => "input.keyboard.num_lock",
        "input/keyboard/xkb|layout" => "input.keyboard.layout",
        "input/keyboard/xkb|options" => "input.keyboard.options",
        "input/mouse|accel-speed" => "input.mouse.accel_speed",
        "input/mouse|accel-profile" => "input.mouse.accel_profile",
        "input/mouse|natural-scroll" => "input.mouse.natural_scroll",
        "input/touchpad|tap" => "input.trackpad.tap_to_click",
        "input/touchpad|natural-scroll" => "input.trackpad.natural_scroll",
        "input/touchpad|dwt" => "input.trackpad.disable_while_typing",
        "input/touchpad|accel-speed" => "input.trackpad.accel_speed",
        "cursor|xcursor-size" => "cursor.size",
        "cursor|xcursor-theme" => "cursor.theme",
        _ => return None,
    })
}

/// whether a row means something on DriftWM (a niri one only if it has the like)
fn drift_has(key: &str) -> bool {
    // (its window animations are one speed; borders one colour a side; Alt+Tab its own)
    if key.starts_with("anim:") || matches!(key, "border:active:mode" | "border:inactive:mode" | "border:active:angle" | "border:inactive:angle" | "alttab.theme") { return false; }
    if !is_niri_key(key) { return true; }
    let spec = key.split_once(':').map_or("", |x| x.1);
    drift_opt(spec).is_some() || spec.starts_with("output \"") || matches!(key, "niri:layout|gaps" | "niri-flat:input/mouse" | "niri-off:animations" | "niri-onoff:layout/border" | "niri-shotdir")
}

fn drift_script(args: &[&str]) -> Option<String> { hypr_script("drift_conf.py", args) }

/// values kept in Monolith's DriftWM settings (JSON each), its config made again
pub fn drift_set(pairs: &[(&str, Value)]) -> bool {
    let vals: Vec<String> = pairs.iter().map(|(_, v)| v.to_string()).collect();
    let mut a = vec!["set"];
    for ((k, _), v) in pairs.iter().zip(&vals) { a.push(k); a.push(v); }
    drift_script(&a).is_some_and(|o| o.contains("\"ok\": true"))
}

fn drift_read(specs: &[String]) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let conf: Value = drift_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let outs = if specs.iter().any(|s| s.starts_with("output \"")) { outputs() } else { Value::Null };
    let width = conf["decorations.border_width"].as_f64().unwrap_or(0.0);
    for spec in specs {
        let x = match spec.as_str() {
            "layout|gaps" => conf["snap.gap"].as_f64().map_or(Value::Null, |g| Value::String(format!("{}", g.round()))),
            "layout/border|width" => if width > 0.0 { Value::String(format!("{width}")) } else { Value::Null },
            "layout/border|on" => if width > 0.0 { Value::Bool(true) } else { Value::Null },
            "animations|off" => if conf["effects.animation_speed"].as_f64().is_some_and(|x| x >= 0.999) { Value::Bool(true) } else { Value::Null },
            "input/mouse|accel-profile" => if conf["input.mouse.accel_profile"].as_str() == Some("flat") { Value::String("\"flat\"".into()) } else { Value::Null },
            s if s.starts_with("output \"") => {
                let (name, what) = s[8..].split_once("\"|").unwrap_or(("", ""));
                if what == "off" && outs[name].is_object() && !outs[name]["logical"].is_object() { Value::Bool(true) } else { Value::Null }
            }
            s => match drift_opt(s).map(|k| &conf[k]) {
                Some(Value::Bool(b)) => if *b { Value::Bool(true) } else { Value::Null },
                Some(Value::Number(n)) => Value::String(n.to_string()),
                Some(Value::String(t)) if !t.is_empty() && t != "none" => Value::String(format!("\"{t}\"")),
                _ => Value::Null,
            },
        };
        m.insert(spec.clone(), x);
    }
    m
}

fn drift_write(key: &str, val: &Value) -> bool {
    let on = val.as_bool() == Some(true);
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        // (niri's gaps are between windows and round the edge alike: DriftWM's two)
        "niri:layout|gaps" => { let n = Value::from(val.as_f64().unwrap_or(16.0).round()); return drift_set(&[("snap.gap", n.clone()), ("snap.outer_gap", n)]); }
        "niri-flat:input/mouse" => return drift_set(&[("input.mouse.accel_profile", Value::from(if on { "flat" } else { "adaptive" }))]),
        // (off: every window animation at once, DriftWM's speed 1; on: its own, 0.5)
        "niri-off:animations" => return drift_set(&[("effects.animation_speed", Value::from(if on { 0.5 } else { 1.0 }))]),
        "niri-onoff:layout/border" => return drift_set(&[("decorations.border_width", Value::from(if on { 2 } else { 0 }))]),
        "niri-shotdir" => {
            let d = val.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
            if d.contains('\n') { return false; }
            crate::settings::write("capture.folder", Value::String(d));
            return true;
        }
        _ => {}
    }
    if let Some(o) = drift_opt(spec) {
        let v = match (o, val) {
            ("input.keyboard.layout", _) => Value::from(val.as_str().unwrap_or("").split(',').map(|x| x.trim()).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect::<Vec<_>>().join(",")),
            (_, Value::String(t)) => {
                let t = t.trim_matches('"').to_string();
                match t.parse::<f64>() { Ok(n) => Value::from(n), Err(_) => Value::from(t) }
            }
            (_, v) => v.clone(),
        };
        if v.as_str().is_some_and(|t| t.contains('\n')) { return false; }
        return drift_set(&[(o, v)]);
    }
    if let Some(rest) = spec.strip_prefix("output \"") {
        let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
        let what = if key.starts_with("niri-off:") { "off" } else { what };
        return drift_screens(&[(name.to_string(), what.to_string(), val.clone())]);
    }
    false
}

/// Screens changed on DriftWM (Settings → Displays): kept in its config's [[outputs]], which it
/// applies as it reads the file. Off: switched off live (DriftWM's file has no "off")
pub fn drift_screens(changes: &[(String, String, Value)]) -> bool {
    outputs_forget();
    let mut args: Vec<String> = vec!["screen".into()];
    for (name, what, val) in changes {
        let text = val.as_str().unwrap_or("").trim_matches('"').trim().to_string();
        let v = match what.as_str() {
            // (the switch shows the screen on: false is off)
            "off" => { if val.as_bool() == Some(false) && !crate::mangoout::switch_off(name) { return false; } continue; }
            // ("2560x1440@143.912": DriftWM takes whole hertz)
            "mode" => {
                let Some((size, hz)) = text.split_once('@') else { return false };
                let Ok(hz) = hz.parse::<f64>() else { return false };
                Value::from(format!("{size}@{}", hz.round() as i64))
            }
            "scale" => match val.as_f64().or_else(|| text.parse().ok()) { Some(x) if x > 0.0 => Value::from(x), _ => return false },
            "transform" => Value::from(if text.is_empty() { "normal".to_string() } else { text }),
            // ("x=1920 y=0")
            "position" => {
                let n = |k: &str| text.split_whitespace().find_map(|p| p.strip_prefix(k)).and_then(|x| x.parse::<i64>().ok());
                let (Some(x), Some(y)) = (n("x="), n("y=")) else { return false };
                serde_json::json!([x, y])
            }
            _ => return false,
        };
        args.push(name.clone()); args.push(what.clone()); args.push(v.to_string());
    }
    if args.len() == 1 { return true; }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    drift_script(&a).is_some_and(|o| o.contains("\"ok\": true"))
}

/// mango's number of workspaces (None: its own, 9)
pub fn mango_tags(n: Option<&str>) {
    match n { Some(n) => { mango_set(&[("tag_num", n.to_string())]); } None => { mango_script(&["unset", "tag_num"]); } }
}

/// a window animation on mango, as niri's config writes it (None: mango's own), or "slowdown"
pub fn mango_anim(kind: &str, text: Option<&str>) -> bool {
    mango_script(&["anim", kind, text.unwrap_or("-")]).is_some_and(|o| o.contains("\"ok\": true"))
}

/// options kept in Monolith's mango file and set in the running mango
pub fn mango_set(pairs: &[(&str, String)]) -> bool {
    let mut a = vec!["set"];
    for (k, v) in pairs { a.push(k); a.push(v); }
    mango_script(&a).is_some_and(|o| o.contains("\"ok\": true"))
}

/// mango's 0xrrggbbaa as "#rrggbb" ("#rrggbbaa" when it's see-through)
fn mango_colour(c: &str) -> Option<String> {
    let h = c.trim().trim_start_matches("0x").trim_start_matches("0X").trim_start_matches('#').to_lowercase();
    if !(h.len() == 6 || h.len() == 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    Some(if h.len() == 8 && h.ends_with("ff") { format!("#{}", &h[..6]) } else { format!("#{h}") })
}
/// "#rrggbb" or "#rrggbbaa" as mango's 0xrrggbbaa
pub fn mango_colour_out(c: &str) -> Option<String> {
    let h = c.trim().trim_start_matches('#').to_lowercase();
    if !(h.len() == 6 || h.len() == 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    Some(if h.len() == 6 { format!("0x{h}ff") } else { format!("0x{h}") })
}

fn mango_read(specs: &[String]) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let conf: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let outs = if specs.iter().any(|s| s.starts_with("output \"")) { outputs() } else { Value::Null };
    // (the window animations as niri writes them, kept by mango_conf.py and made into mango's own)
    let anims: Value = if specs.iter().any(|s| s.starts_with("animations|") && s != "animations|off") { mango_script(&["anims"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() } else { Value::Null };
    let opt = |k: &str, d: &str| conf[k].as_str().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| d.to_string());
    let width = opt("border_px", "4").parse::<f64>().unwrap_or(4.0);
    for spec in specs {
        let x = match spec.as_str() {
            "layout/border|width" => if width > 0.0 { Value::String(format!("{width}")) } else { Value::Null },
            "layout/border|on" => if width > 0.0 { Value::Bool(true) } else { Value::Null },
            "layout/border|active-color" => mango_colour(&opt("focus_color", "0xc66b25ff")).map_or(Value::Null, |c| Value::String(format!("\"{c}\""))),
            "layout/border|inactive-color" => mango_colour(&opt("border_color", "0x444444ff")).map_or(Value::Null, |c| Value::String(format!("\"{c}\""))),
            "animations|off" => if opt("animations", "1") == "0" { Value::Bool(true) } else { Value::Null },
            s if s.starts_with("animations|") => anims[&s[11..]].as_str().map_or(Value::Null, |t| Value::String(t.to_string())),
            "input/mouse|accel-profile" => if opt("mouse_accel_profile", "2") == "1" { Value::String("\"flat\"".into()) } else { Value::Null },
            "input/keyboard|numlock" | "input/mouse|natural-scroll" | "input/touchpad|tap" | "input/touchpad|natural-scroll" | "input/touchpad|dwt" => {
                let (k, d) = mango_opt(spec).unwrap_or(("", "0"));
                if opt(k, d) == "0" { Value::Null } else { Value::Bool(true) }
            }
            s if s.starts_with("output \"") => {
                let (name, what) = s[8..].split_once("\"|").unwrap_or(("", ""));
                if what == "off" && outs[name].is_object() && !outs[name]["logical"].is_object() { Value::Bool(true) } else { Value::Null }
            }
            s => match mango_opt(s) {
                Some((k, d)) => { let t = opt(k, d); if t.is_empty() { Value::Null } else if t.parse::<f64>().is_ok() { Value::String(t) } else { Value::String(format!("\"{t}\"")) } }
                None => Value::Null,
            },
        };
        m.insert(spec.clone(), x);
    }
    m
}

/// A slider being dragged on mango: its option set in the running mango, no file written (the
/// file once, when it's let go: niri_write). False when this one can't be set like that
pub fn mango_live(key: &str, val: &Value) -> bool {
    let Some(n) = val.as_f64() else { return false };
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        "niri:layout|gaps" => for k in ["gap_inner_horizontal", "gap_inner_vertical", "gap_outer_horizontal", "gap_outer_vertical"] { crate::mango::setoption(k, &format!("{}", n.round())); },
        _ => match mango_opt(spec) { Some((k, _)) if !spec.starts_with("cursor") && k != "xkb_rules_layout" => crate::mango::setoption(k, &mango_num(k, n)), _ => return false },
    }
    true
}

/// a number as mango takes it: whole, but for the speeds and the scroll factor
fn mango_num(opt: &str, n: f64) -> String {
    if matches!(opt, "mouse_accel_speed" | "trackpad_accel_speed" | "axis_scroll_factor") { format!("{:.2}", n) } else { format!("{}", n.round() as i64) }
}

fn mango_write(key: &str, val: &Value) -> bool {
    let on = val.as_bool() == Some(true);
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        // (niri's gaps are between windows and round the edge alike: mango's four)
        "niri:layout|gaps" => { let n = format!("{}", val.as_f64().unwrap_or(16.0).round()); return mango_set(&[("gap_inner_horizontal", n.clone()), ("gap_inner_vertical", n.clone()), ("gap_outer_horizontal", n.clone()), ("gap_outer_vertical", n)]); }
        "niri-flat:input/mouse" => return mango_set(&[("mouse_accel_profile", if on { "1".into() } else { "2".into() })]),
        "niri-off:animations" => return mango_set(&[("animations", if on { "1".into() } else { "0".into() })]),
        "niri-shotdir" => {
            let d = val.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
            if d.contains('\n') { return false; }
            crate::settings::write("capture.folder", Value::String(d));
            return true;
        }
        // (niri's slowdown: every window animation's length times it)
        "niri-speed:animations" => { let x = val.as_f64().unwrap_or(1.0).max(0.05); return mango_anim("slowdown", Some(&format!("{:.3}", 1.0 / x))); }
        // (no border: 0 wide; on again: 2, Monolith's own)
        "niri-onoff:layout/border" => return mango_set(&[("border_px", if on { "2".into() } else { "0".into() })]),
        _ => {}
    }
    if let Some((o, _)) = mango_opt(spec) {
        let t = match (o, val) {
            ("xkb_rules_layout", _) => val.as_str().unwrap_or("").split(',').map(|x| x.trim()).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect::<Vec<_>>().join(","),
            (_, Value::Bool(b)) => (if *b { "1" } else { "0" }).to_string(),
            (_, Value::Number(n)) => mango_num(o, n.as_f64().unwrap_or(0.0)),
            (_, Value::String(t)) => t.trim_matches('"').to_string(),
            _ => String::new(),
        };
        if (t.is_empty() && o != "xkb_rules_options") || t.contains('\n') { return false; }
        return mango_set(&[(o, t)]);
    }
    if let Some(rest) = spec.strip_prefix("output \"") {
        let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
        let what = if key.starts_with("niri-off:") { "off" } else { what };
        return mango_screens(&[(name.to_string(), what.to_string(), val.clone())]);
    }
    false
}

/// The screens changed on mango (Settings → Displays): every screen's rule written whole, as it is
/// now but for the changes (name, what: off / mode "WxH@R" / scale / transform / position
/// "x=10 y=0"; an "off" value true means the screen is on, as the row's switch). A rule with a
/// place for some screens only left the others wherever mango put them, so all get one. The ones
/// beside a screen that grew or shrank move along with its edge (a gap between two screens is a
/// wall to the pointer), and the whole layout starts at 0, 0 (X11 apps want no negative places).
pub fn mango_screens(changes: &[(String, String, Value)]) -> bool {
    outputs_forget();
    let outs = outputs();
    let Some(all) = outs.as_object() else { return false };
    let saved: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| v["monitors"].clone()).unwrap_or_default();
    // (on or off as mango has it: a screen mango can't switch off can still be listed as on by
    // wlr-output-management, with no room in mango's layout)
    let shown: Option<Vec<(String, bool)>> = crate::mango::monitors().map(|ms| ms.iter().filter_map(|m| Some((m["name"].as_str()?.to_string(), m["width"].as_i64().unwrap_or(0) > 0))).collect());
    let mango_off = |name: &str| shown.as_ref().is_some_and(|s| s.iter().any(|(n, on)| n == name && !on));
    #[derive(Clone)]
    struct R { name: String, w: i64, h: i64, hz: f64, x: i64, y: i64, scale: f64, rr: i64, off: bool, placed: bool }
    impl R { fn size(&self) -> (i64, i64) { let (w, h) = ((self.w as f64 / self.scale).round() as i64, (self.h as f64 / self.scale).round() as i64); if self.rr % 2 == 1 { (h, w) } else { (w, h) } } }
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|t| t.parse().ok()));
    let mut rs: Vec<R> = Vec::new();
    for (name, o) in all {
        let s = &saved[name.as_str()];
        let modes: Vec<(i64, i64, f64)> = o["modes"].as_array().into_iter().flatten().filter_map(|m| Some((m["width"].as_i64()?, m["height"].as_i64()?, m["refresh_rate"].as_f64()? / 1000.0))).collect();
        let cur = o["current_mode"].as_u64().and_then(|i| modes.get(i as usize)).copied();
        let l = &o["logical"];
        let r = if let (Some((w, h, hz)), true, false) = (cur, l.is_object(), mango_off(name)) {
            R { name: name.clone(), w, h, hz, x: l["x"].as_i64().unwrap_or(0), y: l["y"].as_i64().unwrap_or(0), scale: l["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0), rr: l["transform"].as_i64().unwrap_or(0), off: false, placed: true }
        } else {
            // (off: what its rule kept, else its biggest picture at its fastest)
            let best = modes.iter().copied().max_by(|a, b| (a.0 * a.1).cmp(&(b.0 * b.1)).then(a.2.total_cmp(&b.2)));
            let (w, h, hz) = match (num(&s["width"]), num(&s["height"]), num(&s["refresh"])) { (Some(w), Some(h), Some(hz)) if w > 0.0 && h > 0.0 => (w as i64, h as i64, hz), _ => best.unwrap_or((0, 0, 60.0)) };
            R { name: name.clone(), w, h, hz, x: num(&s["x"]).unwrap_or(0.0) as i64, y: num(&s["y"]).unwrap_or(0.0) as i64, scale: num(&s["scale"]).filter(|s| *s > 0.0).unwrap_or(1.0), rr: num(&s["rr"]).unwrap_or(0.0) as i64, off: true, placed: num(&s["x"]).is_some() }
        };
        rs.push(r);
    }
    for (name, what, val) in changes {
        let Some(i) = rs.iter().position(|r| r.name == *name) else { return false };
        let before = if rs[i].off { (0, 0) } else { rs[i].size() };
        let (bx, by) = (rs[i].x, rs[i].y);
        match what.as_str() {
            "off" => {
                let on = val.as_bool() == Some(true);
                if on && rs[i].off {
                    // (back on: where it was if that's free, else after the last screen on the right)
                    let (w, h) = rs[i].size();
                    let hit = !rs[i].placed || rs.iter().enumerate().any(|(k, o)| k != i && !o.off && { let (ow, oh) = o.size(); bx < o.x + ow && o.x < bx + w && by < o.y + oh && o.y < by + h });
                    if hit { rs[i].x = rs.iter().filter(|o| !o.off).map(|o| o.x + o.size().0).max().unwrap_or(0); rs[i].y = 0; }
                    rs[i].off = false;
                    continue;
                }
                rs[i].off = !on;
            }
            "mode" => {
                let t = val.as_str().unwrap_or("");
                let Some((size, hz)) = t.split_once('@') else { return false };
                let Some((w, h)) = size.split_once('x') else { return false };
                let (Ok(w), Ok(h), Ok(hz)) = (w.parse::<i64>(), h.parse::<i64>(), hz.parse::<f64>()) else { return false };
                rs[i].w = w; rs[i].h = h; rs[i].hz = hz;
            }
            "scale" => { let s = val.as_f64().unwrap_or(1.0); if !(0.25..=8.0).contains(&s) { return false; } rs[i].scale = (s * 100.0).round() / 100.0; }
            "transform" => rs[i].rr = TURNS.iter().position(|t| Some(t.0) == val.as_str()).unwrap_or(0) as i64,
            "position" => {
                let t = val.as_str().unwrap_or("");
                let part = |k: &str| t.split_whitespace().find_map(|p| p.strip_prefix(k)).and_then(|n| n.parse::<i64>().ok());
                let (Some(x), Some(y)) = (part("x="), part("y=")) else { return false };
                rs[i].x = x; rs[i].y = y;
                continue;
            }
            _ => return false,
        }
        // (its size changed: the screens touching its right or bottom edge keep touching it, when
        // that lands them on no other screen. Switched off or on: the others stay where they are)
        if what == "off" { continue; }
        let after = rs[i].size();
        let (dx, dy) = (after.0 - before.0, after.1 - before.1);
        let overlaps = |rs: &[R], k: usize, x: i64, y: i64| { let (w, h) = rs[k].size(); rs.iter().enumerate().any(|(j, o)| j != k && !o.off && { let (ow, oh) = o.size(); x < o.x + ow && o.x < x + w && y < o.y + oh && o.y < y + h }) };
        for k in 0..rs.len() {
            if k == i || rs[k].off { continue; }
            let (ow, oh) = rs[k].size();
            let (ox, oy) = (rs[k].x, rs[k].y);
            let beside = ox == bx + before.0 && oy < by + before.1 && by < oy + oh;
            let below = oy == by + before.1 && ox < bx + before.0 && bx < ox + ow;
            let (nx, ny) = (if dx != 0 && beside { ox + dx } else { ox }, if dy != 0 && below { oy + dy } else { oy });
            if (nx, ny) != (ox, oy) && !overlaps(&rs, k, nx, ny) { rs[k].x = nx; rs[k].y = ny; }
        }
    }
    let (mx, my) = (rs.iter().filter(|r| !r.off).map(|r| r.x).min().unwrap_or(0), rs.iter().filter(|r| !r.off).map(|r| r.y).min().unwrap_or(0));
    let mut j = serde_json::Map::new();
    for r in &rs {
        if r.w <= 0 || r.h <= 0 { continue; }
        let (x, y) = if r.off { (r.x.max(0), r.y.max(0)) } else { (r.x - mx, r.y - my) };
        j.insert(r.name.clone(), serde_json::json!({ "width": r.w, "height": r.h, "refresh": (r.hz * 1000.0).round() / 1000.0, "x": x, "y": y, "scale": r.scale, "rr": r.rr, "disable": r.off as u8 }));
    }
    let ok = mango_script(&["monitors", &Value::Object(j).to_string()]).is_some_and(|o| o.contains("\"ok\": true"));
    if ok { std::thread::sleep(std::time::Duration::from_millis(250)); mango_stuck_off(); }
    ok
}

/// mango: the check below a moment after the shell starts or a screen comes (one at a time: every
/// screen there is comes one after the other at the start)
pub fn mango_settle_soon() {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !crate::mango::here() || BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
        mango_stuck_off();
    });
}

/// mango: a screen its rule switches off that mango still has in its layout (frames asked for it
/// that all fail, an unseen screen the pointer and windows can go to) switched off for real. Done
/// when the shell starts and after the screens change. The names it had to switch off
pub fn mango_stuck_off() -> Vec<String> {
    let saved: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| v["monitors"].clone()).unwrap_or_default();
    let Some(ms) = crate::mango::monitors() else { return Vec::new() };
    let off = |name: &str| { let d = &saved[name]["disable"]; d.as_f64().or_else(|| d.as_str().and_then(|t| t.parse().ok())).unwrap_or(0.0) > 0.0 || d.as_bool() == Some(true) };
    let mut done = Vec::new();
    for m in &ms {
        let Some(name) = m["name"].as_str() else { continue };
        if m["width"].as_i64().unwrap_or(0) > 0 && off(name) && crate::mangoout::switch_off(name) { done.push(name.to_string()); }
    }
    done
}

/// a compositor row's value as it shows, ahead of reading it back (a slider being dragged)
impl Prefs {
    /// a setting that shows what's in here: `val` is shown at once, before it's written. false: it's
    /// kept elsewhere (a screen, a sound device)
    pub fn show_now(&mut self, key: &str, val: &Value) -> bool {
        if key.starts_with("niri:") { self.niri_shown(key, val); return true; }
        if !key.contains('.') || key.contains([':', '@', '|', '/']) { return false; }
        let mut at = &mut self.v;
        for k in key.split('.') {
            if !at.is_object() { *at = serde_json::json!({}); }
            at = &mut at[k];
        }
        *at = val.clone();
        true
    }
    pub fn niri_shown(&mut self, key: &str, val: &Value) {
        let Some(spec) = key.strip_prefix("niri:") else { return };
        let t = match val { Value::Number(n) => n.to_string(), Value::String(t) => t.clone(), _ => return };
        self.niri.insert(spec.to_string(), Value::String(t));
    }
}

fn hypr_write(key: &str, val: &Value) -> bool {
    let on = val.as_bool() == Some(true);
    let text = |v: &Value| match v { Value::Number(n) => n.to_string(), Value::String(t) => t.clone(), Value::Bool(b) => (if *b { "1" } else { "0" }).into(), _ => String::new() };
    let set = |pairs: &[(&str, String)]| { let mut a = vec!["set"]; for (k, v) in pairs { a.push(k); a.push(v); } hypr_script("hypr_input.py", &a).is_some_and(|o| o.contains("\"ok\": true")) };
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        // (niri's gaps are between windows and round the edge alike: Hyprland's in-between half of each side)
        "niri:layout|gaps" => { let n = val.as_f64().unwrap_or(16.0).round(); return set(&[("general:gaps_out", format!("{n}")), ("general:gaps_in", format!("{}", (n / 2.0).round()))]); }
        "niri-flat:input/mouse" => return set(&[("input:accel_profile", if on { "flat".into() } else { "adaptive".into() })]),
        "niri-off:animations" => return set(&[("animations:enabled", if on { "1".into() } else { "0".into() })]),
        "niri:layout/border|width" | "niri-onoff:layout/border" => {
            let mut b: Value = hypr_script("hypr_borders.py", &["read"]).and_then(|t| serde_json::from_str(&t).ok()).filter(|x: &Value| x.is_object()).unwrap_or_else(|| serde_json::json!({}));
            let w = if key.ends_with("width") { val.as_f64().unwrap_or(2.0).round() as i64 } else if on { b["width"].as_i64().filter(|w| *w > 0).unwrap_or(2) } else { 0 };
            b["width"] = w.into();
            return hypr_script("hypr_borders.py", &["apply", &b.to_string()]).is_some();
        }
        "niri:cursor|xcursor-size" => {
            let theme = Some(hypr_cursor_theme()).filter(|t| !t.is_empty()).or_else(|| std::env::var("XCURSOR_THEME").ok()).unwrap_or_else(|| "Adwaita".into());
            return hypr_script("hypr_cursor.sh", &[&theme, &format!("{}", val.as_f64().unwrap_or(24.0).round())]).is_some();
        }
        _ => {}
    }
    if let Some(o) = hypr_opt(spec) {
        let t = if o == "input:kb_layout" {
            val.as_str().unwrap_or("").split(',').map(|x| x.trim()).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect::<Vec<_>>().join(",")
        } else { text(val) };
        // (no keyboard options at all: allowed, it's how a language switch is taken off)
        if t.is_empty() && o != "input:kb_options" { return false; }
        return set(&[(o, t)]);
    }
    // the screens: hypr_monitors.py set NAME KEY VALUE
    if let Some(rest) = spec.strip_prefix("output \"") {
        let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
        let (k, v) = match (key.starts_with("niri-off:"), what) {
            (true, _) => ("off", if on { "0".to_string() } else { "1".to_string() }),
            (false, "mode") => ("mode", text(val)),
            (false, "scale") => ("scale", hypr_scale(name, val.as_f64().unwrap_or(1.0))),
            (false, "transform") => ("transform", TURNS.iter().position(|t| Some(t.0) == val.as_str()).unwrap_or(0).to_string()),
            // (niri's "x=10 y=0": Hyprland's "10 0")
            (false, "position") => ("position", text(val).split_whitespace().map(|p| p.split('=').next_back().unwrap_or("0").to_string()).collect::<Vec<_>>().join(" ")),
            _ => return false,
        };
        return hypr_script("hypr_monitors.py", &["set", name, k, &v]).is_some_and(|o| !o.contains("\"ok\": false"));
    }
    false
}

/// a row shown on Hyprland: a niri row Hyprland has the like of (or a border colour) as if it were niri
fn hypr_shown(v: &Value, niri: &serde_json::Map<String, Value>, r: &Row) -> bool {
    fn go(v: &Value, niri: &serde_json::Map<String, Value>, s: &Show) -> bool {
        match s { Show::Niri => true, Show::All(l) => l.iter().all(|x| go(v, niri, x)), other => shown(v, niri, other) }
    }
    if is_niri_key(r.key) || r.key.starts_with("border:") { go(v, niri, &r.show) } else { shown(v, niri, &r.show) }
}

/// a scale Hyprland takes for a screen: a multiple of 1/120 that leaves a whole number of pixels
/// each way (it puts any other back to one that does: 1.05 on 1600 × 900 stays 1). One step from where
/// the screen is now: the next such scale that way; further off: the one nearest; written to 10 places
fn hypr_scale(name: &str, want: f64) -> String {
    let o = outputs();
    let m = &o[name];
    let cur = m["logical"]["scale"].as_f64().unwrap_or(1.0);
    // (its pixels: the mode's, else its size on screen times its scale, when there's no mode list)
    let mode = m["current_mode"].as_u64().and_then(|i| m["modes"].get(i as usize));
    let px = |k: &str| mode.and_then(|x| x[k].as_u64()).or_else(|| m["logical"][k].as_f64().map(|l| (l * cur).round() as u64)).filter(|v| *v > 0);
    let (Some(w), Some(h)) = (px("width"), px("height")) else { return format!("{want:.2}") };
    // (Hyprland's own test, in doubles exactly: 125/120 on 1600 × 900 gives 1535.9999…, so it's out)
    let even = |p: u64, s: f64| { let l = p as f64 / s; l == l.round() };
    let ok: Vec<f64> = (60..=360u64).map(|n| n as f64 / 120.0).filter(|s| even(w, *s) && even(h, *s)).collect();
    // (one step of the − and + buttons: the next one that way, however far it is. A slider dragged
    // further, or a number typed: the one nearest to what was asked for. Before, a drag from
    // 100 % to 200 % only went one scale up)
    // (a button's step is 5 %, rounded to a 5: up to 7.5 % from a scale between two of them)
    let step = (want - cur).abs() <= 0.075 + 1e-6;
    let pick = if !step { None }
        else if want > cur + 1e-6 { ok.iter().copied().find(|s| *s > cur + 1e-6) }
        else if want < cur - 1e-6 { ok.iter().copied().rev().find(|s| *s < cur - 1e-6) }
        else { None };
    let s = pick.unwrap_or_else(|| ok.iter().copied().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap_or(want));
    format!("{s:.10}")
}

thread_local! {
    /// the gallery last drawn: what it was drawn for, its picture (one at a time: the one in view)
    static GALLERY: std::cell::RefCell<Option<(String, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(None) };
}
/// (let go with the pages' other pictures: pages::kept_idle)
pub(crate) fn forget_gallery() { GALLERY.with(|g| *g.borrow_mut() = None); }

// ── the galleries: every style and every colour theme as a card (Settings → Appearance → Style & colours) ──

/// a card of a gallery: a style or a colour theme, with what it looks like
pub struct Card {
    name: &'static str, desc: String,
    /// its own colours (base, a raised surface, text, quieter text, accent); None: the wallpaper's (as they are now)
    own: Option<[(u8, u8, u8); 5]>,
    dots: Vec<(u8, u8, u8)>,
    /// its corners (the style's factor on Roundness; 0 square), cut straight across, its outline's width
    round: f32, chamfer: bool, outline: f32,
    light: bool,
}

fn hex(v: &Value) -> Option<(u8, u8, u8)> {
    let t = v.as_str()?.trim_start_matches('#');
    if t.len() < 6 || !t.is_ascii() { return None; }
    Some((u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?))
}

fn card_of(name: &'static str, desc: &str, colors: &Value, style: &Value) -> Card {
    let own = (|| Some([hex(&colors["base"])?, hex(&colors["surface0"]).or(hex(&colors["mantle"]))?, hex(&colors["text"])?, hex(&colors["subtext0"]).or(hex(&colors["text"]))?, hex(&colors["blue"]).or(hex(&colors["mauve"]))?]))();
    let dots = ["red", "peach", "yellow", "green", "teal", "blue", "pink"].iter().filter_map(|k| hex(&colors[*k])).collect();
    let light = own.is_some_and(|c| (c[0].0 as u32 * 3 + c[0].1 as u32 * 6 + c[0].2 as u32) > 1400);
    Card { name, desc: desc.to_string(), own, dots,
        round: if style["square"].as_bool() == Some(true) { 0.0 } else { style["radiusScale"].as_f64().unwrap_or(1.0) as f32 },
        chamfer: style["chamfer"].as_bool() == Some(true), outline: style["outline"][0].as_f64().unwrap_or(0.0) as f32, light }
}

/// a gallery's cards, in its options' order (dyn_opts): made once
pub fn gallery(src: &str) -> &'static [Card] {
    use std::sync::OnceLock;
    static STYLES: OnceLock<Vec<Card>> = OnceLock::new();
    static PALETTES: OnceLock<Vec<Card>> = OnceLock::new();
    let dir = crate::makepal::shell_dir();
    match src {
        "styles" => STYLES.get_or_init(|| {
            let list = dir.as_ref().map(|d| crate::makepal::styles(d)).unwrap_or_default();
            dyn_opts("styles").iter().map(|(id, name)| {
                let st = list.iter().find(|s| matches!(id, Lit::S(i) if s["id"].as_str() == Some(*i))).cloned().unwrap_or_default();
                card_of(name, st["desc"].as_str().unwrap_or(""), &st["colors"], &st)
            }).collect()
        }),
        _ => PALETTES.get_or_init(|| {
            dyn_opts("palettes").iter().map(|(id, name)| {
                let file = match id { Lit::S(n) if !n.is_empty() => dir.as_ref().map(|d| d.join("themes").join(format!("{n}.json"))), _ => None };
                let t: Value = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                let mut c = card_of(if t.is_null() { "Wallpaper or style" } else { name }, t["desc"].as_str().unwrap_or(""), &t["colors"], &Value::Null);
                c.round = 1.0;
                c
            }).collect()
        }),
    }
}

/// a gallery's shape: how many across, a card's height
/// the galleries of layouts drawn small (preflooks.rs): this window's, the control center's
fn small_ones(src: &str) -> Option<usize> { match src { "setwin" => Some(crate::preflooks::LOOKS.len()), "hubwin" => Some(crate::preflooks::HUBS.len()), _ => None } }
fn gallery_grid(src: &str) -> (usize, f32) { if src == "hubwin" { (3, 124.0) } else if src == "setwin" { (crate::preflooks::LOOKS.len(), 112.0) } else if src == "styles" { (3, 124.0) } else { (4, 62.0) } }

/// the order its cards are shown in: the styles as they come; the colour themes dark first, then
/// the light ones under their own heading
fn gallery_order(src: &str) -> (Vec<usize>, usize) {
    if let Some(n) = small_ones(src) { return ((0..n).collect(), n); }
    let cards = gallery(src);
    if src == "styles" { return ((0..cards.len()).collect(), cards.len()); }
    let dark: Vec<usize> = (0..cards.len()).filter(|k| !cards[*k].light).collect();
    let n = dark.len();
    (dark.into_iter().chain((0..cards.len()).filter(|k| cards[*k].light)).collect(), n)
}

/// where each card goes: (its option, x, y, w, h), from the gallery's top-left corner `x`, `y`, `w` wide
fn gallery_boxes(src: &str, x: f32, y: f32, w: f32) -> Vec<(usize, f32, f32, f32, f32)> {
    let (cols, ch) = gallery_grid(src);
    let cw = (w - 8.0 * (cols as f32 - 1.0)) / cols as f32;
    let (order, dark) = gallery_order(src);
    let mut out = Vec::new();
    let mut yy = y + 4.0;
    for (part, list) in [&order[..dark], &order[dark..]].into_iter().enumerate() {
        if list.is_empty() { continue; }
        if part == 1 { yy += 30.0; }
        for (n, k) in list.iter().enumerate() { out.push((*k, x + (n % cols) as f32 * (cw + 8.0), yy + (n / cols) as f32 * (ch + 8.0), cw, ch)); }
        yy += list.len().div_ceil(cols) as f32 * (ch + 8.0);
    }
    out
}

/// its headings ("Light themes") and where
fn gallery_labels(src: &str, y: f32) -> Vec<(&'static str, f32)> {
    let (cols, ch) = gallery_grid(src);
    let (order, dark) = gallery_order(src);
    if src == "styles" || small_ones(src).is_some() || dark == order.len() || dark == 0 { return Vec::new(); }
    vec![("Light themes", y + 4.0 + dark.div_ceil(cols) as f32 * (ch + 8.0) + 14.0)]
}

fn gallery_height(src: &str) -> f32 {
    let (cols, ch) = gallery_grid(src);
    let (order, dark) = gallery_order(src);
    let rows = dark.div_ceil(cols) + (order.len() - dark).div_ceil(cols);
    rows as f32 * (ch + 8.0) + if dark < order.len() && dark > 0 { 30.0 } else { 0.0 } + 10.0
}

/// a card: a little window in its own colours (the wallpaper's, `now`, when it has none), with
/// its corners and outline; the one picked ringed in the accent
#[allow(clippy::too_many_arguments)]
pub(crate) fn gallery_card(p: &mut Painter, pm: &mut PixmapMut, c: &Card, x: f32, y: f32, w: f32, h: f32, s: f32, picked: bool, hover: bool, now: (tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color)) {
    let col = |v: (u8, u8, u8)| crate::draw::c(v.0, v.1, v.2, 255);
    // (the shell's own colours: its card solid. At the panel's opacity (a few per cent under
    // Liquid Glass) the accent ring of the one picked showed through all of it: a pink card with
    // its name all but gone)
    let (base, surf, text, sub, acc) = match c.own { Some(o) => (col(o[0]), col(o[1]), col(o[2]), col(o[3]), col(o[4])), None => { let mut b = now.0; b.set_alpha(1.0); (b, now.1, now.2, now.3, now.4) } };
    // (its own corners, whatever the shell's are now: drawn as a path here, not through the look)
    let r = if c.round <= 0.0 { 0.0 } else { (7.0 * c.round).clamp(2.0, 18.0) };
    let shape = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: tiny_skia::Color| {
        let (x, y, w, h, r) = (x * s, y * s, w * s, h * s, (r * s).min(w * s / 2.0).min(h * s / 2.0));
        let mut pb = tiny_skia::PathBuilder::new();
        if c.chamfer && r > 0.0 {
            let k = r.max(6.0 * s).min(h / 3.0);
            pb.move_to(x + k, y); pb.line_to(x + w, y); pb.line_to(x + w, y + h - k); pb.line_to(x + w - k, y + h); pb.line_to(x, y + h); pb.line_to(x, y + k); pb.close();
        } else if r <= 0.0 {
            pb.move_to(x, y); pb.line_to(x + w, y); pb.line_to(x + w, y + h); pb.line_to(x, y + h); pb.close();
        } else {
            let k = 0.5523 * r;
            pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
            pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
            pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
            pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
        }
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
    };
    // the ring round the one picked (or under the pointer), then its outline, then itself
    if picked { shape(pm, x - 3.0, y - 3.0, w + 6.0, h + 6.0, r + 3.0, now.4); }
    else if hover { shape(pm, x - 2.0, y - 2.0, w + 4.0, h + 4.0, r + 2.0, alpha(now.2, 0.35)); }
    let o = c.outline;
    if o > 0.0 { shape(pm, x, y, w, h, r, alpha(acc, 0.7)); shape(pm, x + o, y + o, w - 2.0 * o, h - 2.0 * o, (r - o).max(0.0), base); }
    else { shape(pm, x, y, w, h, r, base); }
    let pad = 12.0 + if r > 12.0 { 3.0 } else { 0.0 };
    if h > 100.0 {
        // a style: a raised bar with two lines and a button, then its name and what it's like
        shape(pm, x + pad, y + pad, w - 2.0 * pad, 40.0, (r * 0.6).min(12.0), surf);
        shape(pm, x + pad + 10.0, y + pad + 12.0, (w - 2.0 * pad) * 0.34, 5.0, 2.5f32.min(r), text);
        shape(pm, x + pad + 10.0, y + pad + 23.0, (w - 2.0 * pad) * 0.22, 5.0, 2.5f32.min(r), sub);
        shape(pm, x + w - pad - 58.0, y + pad + 10.0, 48.0, 20.0, (r * 0.5).min(10.0), acc);
        p.text_k(pm, c.name, (x + pad) * s, (y + pad + 60.0) * s, 13.5 * s, text, 5);
        let mut d = c.desc.clone();
        while p.width(&d, 11.0 * s) / s > w - 2.0 * pad && d.chars().count() > 3 { d.pop(); }
        if d.chars().count() < c.desc.chars().count() { d.push('…'); }
        p.text_k(pm, &d, (x + pad) * s, (y + pad + 79.0) * s, 11.0 * s, sub, 0);
    } else {
        // a colour theme: its name in its own text colour, its colours as dots
        let mut n = c.name.to_string();
        while p.width(&n, 12.5 * s) / s > w - 2.0 * pad && n.chars().count() > 3 { n.pop(); }
        if n.chars().count() < c.name.chars().count() { n.push('…'); }
        p.text_k(pm, &n, (x + pad) * s, (y + 20.0) * s, 12.5 * s, text, 5);
        if c.dots.is_empty() { p.text_k(pm, "its own colours", (x + pad) * s, (y + 42.0) * s, 10.5 * s, sub, 0); }
        for (k, d) in c.dots.iter().enumerate() {
            let cx = x + pad + 5.0 + k as f32 * 15.0;
            if cx + 6.0 > x + w - pad { break; }
            let mut pb = tiny_skia::PathBuilder::new();
            pb.push_circle(cx * s, (y + 42.0) * s, 5.0 * s);
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(col(*d));
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
        }
    }
}

#[cfg(test)]
mod arr_snap_tests {
    use super::Arr;
    fn two() -> Arr {
        // DP-1 2560×1440 below, DP-2 1920×1080 above it (as this PC), view 0.1 px per px
        Arr { screens: vec![("DP-1".into(), 0.0, 1080.0, 2560.0, 1440.0), ("DP-2".into(), 320.0, 0.0, 1920.0, 1080.0)], view: (0.1, 0.0, 0.0), ..Default::default() }
    }
    #[test]
    fn snaps_near_and_lines_up() {
        let mut a = two();
        a.grab(1, 32.0 + 5.0, 0.0 + 5.0);
        // dragged a little off (preview px): snaps back level, centred over DP-1
        a.moved(32.0 + 5.0 + 1.5, 5.0 - 1.0);
        let g = a.ghost.unwrap();
        assert_eq!((g.0, g.1), (320.0, 0.0));
        assert!(g.2, "within reach: snapped");
        assert_eq!((a.screens[1].1, a.screens[1].2), (320.0, 0.0));
    }
    #[test]
    fn far_follows_then_settles_on_drop() {
        let mut a = two();
        a.grab(1, 37.0, 5.0);
        // far to the right of DP-1, half way down it: follows the pointer
        a.moved(37.0 + 300.0, 5.0 + 150.0);
        let g = a.ghost.unwrap();
        assert!(!g.2);
        assert_eq!(g.0, 2560.0, "beside DP-1");
        a.drop_it();
        // let go: beside DP-1 and lined up with one of its edges or its middle; top-left at 0,0
        let (m, d) = (&a.screens[0], &a.screens[1]);
        assert_eq!(d.1 - m.1, 2560.0);
        assert!([0.0, 1440.0 - 1080.0, (1440.0 - 1080.0) / 2.0].contains(&(d.2 - m.2)), "lined up: {}", d.2 - m.2);
        assert_eq!(a.screens.iter().map(|s| s.1).fold(f32::MAX, f32::min), 0.0);
        assert_eq!(a.screens.iter().map(|s| s.2).fold(f32::MAX, f32::min), 0.0);
    }
}

// ---- sway: Settings' values kept in ~/.config/sway/monolith/settings.json (by niri's names), sway's
// commands made from them in settings.conf there (loaded by the line `monolith sway on` added to
// your config), and each sent to sway as it's set, so it changes at once

pub(crate) fn sway_dir() -> std::path::PathBuf {
    let c = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(c).join("sway/monolith")
}

fn sway_saved() -> serde_json::Map<String, Value> {
    std::fs::read_to_string(sway_dir().join("settings.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// a value as sway takes it: quotes off, nothing that could end the command early
fn sway_word(v: &Value) -> Option<String> {
    let t = match v { Value::Number(n) => n.to_string(), Value::String(t) => t.trim().trim_matches('"').to_string(), Value::Bool(b) => b.to_string(), _ => return None };
    (!t.is_empty() && !t.contains(char::is_whitespace) && !t.contains(['\n', ';', ',', '"', '\'', '{', '}', '[', ']']) || t.split(',').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "_:-.".contains(c)))).then_some(t)
}

fn sway_input(kind: &str, what: &str, v: &str) -> String { format!("input type:{kind} {what} {v}") }

fn onoff(b: bool) -> &'static str { if b { "enabled" } else { "disabled" } }

/// What Settings showed on niri, where Monolith keeps your borders, cursor, keyboard, mouse,
/// gaps and screens (scripts/niri_seed.py)
fn niri_seed() -> Value {
    crate::makepal::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/niri_seed.py")).arg(niri_dir()).stderr(std::process::Stdio::null()).output().ok())
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).filter(Value::is_object).unwrap_or_default()
}

/// Once, on sway and mango: the desktop starts from Settings on niri, where it'd otherwise have
/// its own borders, cursor, keyboard layout and every screen at its preferred mode. Only what isn't
/// set there yet. (DriftWM's and Umbriel's scripts do the same as they make their configs; mango's
/// look is done by its installer step, its screens here.) Called at every tick: runs once, on a thread
pub fn seed_from_niri() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !(crate::sway::here() || crate::mango::here()) || crate::hypr::here() { return; }
    ONCE.call_once(|| { std::thread::spawn(|| { if crate::sway::here() { sway_seed(); } else { mango_seed_screens(); } }); });
}

fn sway_seed() {
    let saved = sway_saved();
    if saved.contains_key("seeded") { return; }
    let n = niri_seed();
    if n.as_object().is_none_or(|o| o.is_empty()) { return; }
    let mut ch: Vec<(String, Value)> = vec![("seeded".into(), Value::Bool(true))];
    let mut add = |k: &str, v: Option<Value>| { if let Some(v) = v.filter(|v| !v.is_null()) { if !saved.contains_key(k) { ch.push((k.to_string(), v)); } } };
    add("layout|gaps", n.get("gap").cloned());
    add("window-rule|geometry-corner-radius", n.get("radius").cloned());
    add("layout/border|on", n.get("border_on").cloned());
    add("layout/border|width", n.get("border_width").cloned());
    add("border:active", n.get("border_active").and_then(|c| c.as_str()).map(|c| Value::from(c.get(..7).unwrap_or(c))));
    add("border:inactive", n.get("border_inactive").and_then(|c| c.as_str()).map(|c| Value::from(c.get(..7).unwrap_or(c))));
    add("cursor|xcursor-theme", n.get("cursor_theme").cloned());
    add("cursor|xcursor-size", n.get("cursor_size").cloned());
    add("input/keyboard/xkb|layout", n.get("kb_layout").cloned());
    add("input/keyboard/xkb|options", n.get("kb_options").cloned());
    add("input/keyboard|repeat-delay", n.get("repeat_delay").cloned());
    add("input/keyboard|repeat-rate", n.get("repeat_rate").cloned());
    add("input/keyboard|numlock", n.get("numlock").cloned());
    add("input/mouse|accel-speed", n.get("mouse_speed").cloned());
    add("input/mouse|flat", n.get("mouse_profile").and_then(|p| p.as_str()).map(|p| Value::Bool(p == "flat")));
    add("input/mouse|natural-scroll", n.get("mouse_natural").cloned());
    add("input/touchpad|tap", n.get("touchpad_tap").cloned());
    add("input/touchpad|natural-scroll", n.get("touchpad_natural").cloned());
    add("input/touchpad|dwt", n.get("touchpad_dwt").cloned());
    add("input/touchpad|accel-speed", n.get("touchpad_speed").cloned());
    for (name, o) in n["outputs"].as_object().into_iter().flatten() {
        let mut e = serde_json::Map::new();
        if o["off"] == true { e.insert("off".into(), Value::Bool(true)); }
        if let Some((size, hz)) = o["mode"].as_str().and_then(|m| m.split_once('@')) { if let Ok(hz) = hz.parse::<f64>() { e.insert("mode".into(), Value::from(format!("{size}@{hz:.3}Hz"))); } }
        if let Some(p) = o["position"].as_array() { if let (Some(x), Some(y)) = (p.first().and_then(Value::as_i64), p.get(1).and_then(Value::as_i64)) { e.insert("x".into(), x.into()); e.insert("y".into(), y.into()); } }
        if let Some(sc) = o["scale"].as_f64() { e.insert("scale".into(), sc.into()); }
        if let Some(t) = o["transform"].as_str() { e.insert("transform".into(), t.into()); }
        if !e.is_empty() { add(&format!("output {name}"), Some(Value::Object(e))); }
    }
    let refs: Vec<(&str, Value)> = ch.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    sway_keep(&refs);
}

/// mango's screens as niri had them, when Settings hasn't set any there yet
fn mango_seed_screens() {
    let d = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/mango/monolith");
    let mark = d.join("niri-screens.done");
    if mark.exists() || !d.is_dir() { return; }
    let saved: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| v["monitors"].clone()).unwrap_or_default();
    if saved.as_array().is_some_and(|a| !a.is_empty()) || saved.as_object().is_some_and(|o| !o.is_empty()) { return; }
    let n = niri_seed();
    let live = outputs();
    let mut ch: Vec<(String, String, Value)> = Vec::new();
    for (name, o) in n["outputs"].as_object().into_iter().flatten() {
        if !live[name.as_str()].is_object() { continue; }
        // (niri's mode may have no refresh rate ("2560x1440"): mango's needs one, the highest the
        // screen has at that size)
        if let Some(m) = o["mode"].as_str() {
            let m = if m.contains('@') { Some(m.to_string()) } else {
                let (w, h) = m.split_once('x').map_or((0, 0), |(w, h)| (w.parse::<i64>().unwrap_or(0), h.parse::<i64>().unwrap_or(0)));
                live[name.as_str()]["modes"].as_array().into_iter().flatten()
                    .filter(|x| x["width"].as_i64() == Some(w) && x["height"].as_i64() == Some(h))
                    .filter_map(|x| x["refresh_rate"].as_f64()).fold(None, |a: Option<f64>, r| Some(a.map_or(r, |a| a.max(r))))
                    .map(|r| format!("{w}x{h}@{:.3}", r / 1000.0))
            };
            if let Some(m) = m { ch.push((name.clone(), "mode".into(), Value::from(m))); }
        }
        if let Some(sc) = o["scale"].as_f64() { ch.push((name.clone(), "scale".into(), Value::from(sc))); }
        if let Some(t) = o["transform"].as_str() { ch.push((name.clone(), "transform".into(), Value::from(t))); }
        if let Some(p) = o["position"].as_array() { if let (Some(x), Some(y)) = (p.first().and_then(Value::as_i64), p.get(1).and_then(Value::as_i64)) { ch.push((name.clone(), "position".into(), Value::from(format!("x={x} y={y}")))); } }
        // (the switch's way: false is off)
        if o["off"] == true { ch.push((name.clone(), "off".into(), Value::Bool(false))); }
    }
    // (one change mango's screens refuse: the others without it, one at a time)
    if !ch.is_empty() && !mango_screens(&ch) {
        for c in &ch { if !mango_screens(std::slice::from_ref(c)) { eprintln!("monolith: niri's screen setting {} {} = {} not taken over on mango", c.0, c.1, c.2); } }
    }
    let _ = std::fs::write(&mark, "Monolith set mango's screens from niri's once; delete this file to do it again\n");
    // (workspaces: mango gives every screen the same number; the main screen's on niri, when
    // Settings hasn't set one on mango)
    let conf: Value = mango_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let most = n["workspaces"].as_object().into_iter().flatten().filter_map(|(_, c)| c.as_i64()).max();
    if conf["tag_num"].as_str().is_none_or(|t| t.trim().is_empty()) { if let Some(c) = most { mango_tags(Some(&c.clamp(1, 31).to_string())); } }
}

/// the commands for what's kept: (for the config file, sent now too)
fn sway_lines(m: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    let b = |k: &str| m.get(k).and_then(Value::as_bool);
    let w = |k: &str| m.get(k).and_then(sway_word);
    if let Some(g) = w("layout|gaps") { out.push(format!("gaps inner {g}")); }
    if crate::sway::fx() { if let Some(r) = w("window-rule|geometry-corner-radius") { out.push(format!("corner_radius {r}")); } }
    // (Settings → Windows → Window opacity: every window as it opens; sway has no unfocused one)
    if let Some(o) = m.get("windows|opacity").and_then(Value::as_f64).filter(|o| *o < 1.0) { out.push(format!("for_window [all] opacity {:.2}", o.clamp(0.1, 1.0))); }
    // (and the apps with one of their own, after it: the last one said counts (#97))
    for a in m.get("windows|opacityApps").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(p), Some(k)) = (a[0].as_str(), a[1].as_f64()) { for how in ["app_id", "class"] { out.push(format!("for_window [{how}=\"{p}\"] opacity {:.2}", k.clamp(0.1, 1.0))); } }
    }
    // (a border: its width, or none when it's turned off)
    let width = w("layout/border|width").unwrap_or_else(|| "2".into());
    match b("layout/border|on") {
        Some(false) => { out.push("default_border none".into()); out.push("default_floating_border none".into()); }
        Some(true) => { out.push(format!("default_border pixel {width}")); out.push(format!("default_floating_border pixel {width}")); }
        None => if m.contains_key("layout/border|width") { out.push(format!("default_border pixel {width}")); out.push(format!("default_floating_border pixel {width}")); },
    }
    for (side, key) in [("focused", "border:active"), ("unfocused", "border:inactive")] {
        if let Some(c) = w(key).filter(|c| c.starts_with('#')) { out.push(format!("client.{side} {c} {c} #ffffff {c} {c}")); }
    }
    for (spec, kind, what) in [("input/keyboard|repeat-delay", "keyboard", "repeat_delay"), ("input/keyboard|repeat-rate", "keyboard", "repeat_rate"),
                               ("input/keyboard/xkb|layout", "keyboard", "xkb_layout"), ("input/keyboard/xkb|options", "keyboard", "xkb_options"),
                               ("input/mouse|accel-speed", "pointer", "pointer_accel"), ("input/touchpad|accel-speed", "touchpad", "pointer_accel")] {
        // (a list ("us,gr"): quoted, or sway reads its comma as the start of another command)
        if let Some(v) = w(spec) { out.push(sway_input(kind, what, &if v.contains(',') { format!("\"{v}\"") } else { v })); }
    }
    for (spec, kind, what) in [("input/keyboard|numlock", "keyboard", "xkb_numlock"), ("input/mouse|natural-scroll", "pointer", "natural_scroll"),
                               ("input/touchpad|tap", "touchpad", "tap"), ("input/touchpad|natural-scroll", "touchpad", "natural_scroll"), ("input/touchpad|dwt", "touchpad", "dwt")] {
        if let Some(v) = b(spec) { out.push(sway_input(kind, what, onoff(v))); }
    }
    if let Some(v) = b("input/mouse|flat") { out.push(sway_input("pointer", "accel_profile", if v { "flat" } else { "adaptive" })); }
    if let Some(t) = w("cursor|xcursor-theme") { out.push(format!("seat * xcursor_theme {t} {}", w("cursor|xcursor-size").unwrap_or_else(|| "24".into()))); }
    // (screens: one line each, what Settings set of it)
    for (k, o) in m.iter().filter(|(k, _)| k.starts_with("output ")) {
        let name = &k[7..];
        if name.is_empty() || name.contains([' ', '"', ';', ',']) { continue; }
        if o["off"] == true { out.push(format!("output {name} disable")); continue; }
        let mut l = format!("output {name} enable");
        if let Some(md) = o["mode"].as_str() { l += &format!(" mode {md}"); }
        if let (Some(x), Some(y)) = (o["x"].as_i64(), o["y"].as_i64()) { l += &format!(" position {x} {y}"); }
        if let Some(s) = o["scale"].as_f64() { l += &format!(" scale {s}"); }
        if let Some(t) = o["transform"].as_str() { l += &format!(" transform {t}"); }
        if let Some(h) = o["hdr"].as_bool() { l += if h { " hdr on" } else { " hdr off" }; }
        out.push(l);
    }
    out
}

/// what's kept, changed: the file written, and the commands sent to sway (the ones `changed` names)
fn sway_keep(changes: &[(&str, Value)]) -> bool {
    let mut m = sway_saved();
    for (k, v) in changes {
        if v.is_null() { m.remove(*k); } else { m.insert((*k).to_string(), v.clone()); }
    }
    let lines = sway_lines(&m);
    let d = sway_dir();
    let _ = std::fs::create_dir_all(&d);
    let ok = std::fs::write(d.join("settings.json"), serde_json::to_string_pretty(&Value::Object(m.clone())).unwrap_or_default()).is_ok()
        && std::fs::write(d.join("settings.conf"), format!("# Made by Monolith's Settings (kept in settings.json next to this file); `monolith sway off` takes it out.\n{}\n", lines.join("\n"))).is_ok();
    // (sent now: the lines for what changed; gaps and borders onto the windows already open too)
    let mut now: Vec<String> = Vec::new();
    for (k, _) in changes {
        let one: serde_json::Map<String, Value> = m.iter().filter(|(x, _)| x.as_str() == *k || (k.starts_with("layout/border") && x.starts_with("layout/border")) || (k.starts_with("cursor") && x.starts_with("cursor"))).map(|(a, b)| (a.clone(), b.clone())).collect();
        for l in sway_lines(&one) {
            if let Some(g) = l.strip_prefix("gaps inner ") { now.push(format!("gaps inner all set {g}")); }
            else if let Some(bd) = l.strip_prefix("default_border ") { now.push(l.clone()); now.push(format!("[all] border {bd}")); }
            else if !now.contains(&l) { now.push(l); }
        }
    }
    for c in now { crate::sway::run(c); }
    ok
}

/// Window opacity on sway: kept (for the windows still to open), and every open window now. `apps`:
/// the ones with their own, [[pattern, opacity]…]; `gone`: patterns that had one until now
pub fn sway_opacity(f: f64, apps: Value, gone: &[String]) -> bool {
    let f = f.clamp(0.1, 1.0);
    // (said to the running sway in this order: every window, the ones off the list, the list)
    crate::sway::run(format!("[all] opacity {f:.2}"));
    if f >= 1.0 && sway_saved().contains_key("windows|opacity") { crate::sway::run("for_window [all] opacity 1.00".into()); }
    let list = apps.as_array().cloned().unwrap_or_default();
    let ok = sway_keep(&[("windows|opacity", if f < 1.0 { Value::from(f) } else { Value::Null })]);
    for p in gone { for how in ["app_id", "class"] { crate::sway::run(format!("for_window [{how}=\"{p}\"] opacity {f:.2}")); } }
    let ok = sway_keep(&[("windows|opacityApps", if list.is_empty() { Value::Null } else { apps })]) && ok;
    for a in &list { if let (Some(p), Some(k)) = (a[0].as_str(), a[1].as_f64()) { for how in ["app_id", "class"] { crate::sway::run(format!("[{how}=\"{p}\"] opacity {k:.2}")); } } }
    ok
}

/// a screen's HDR on sway: kept on its line in settings.conf and sent now
pub fn sway_hdr(name: &str, on: bool) -> bool {
    outputs_forget();
    if name.is_empty() || name.contains([' ', '"', ';', ',']) { return false; }
    let k = format!("output {name}");
    let mut o = sway_saved().get(&k).cloned().filter(Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    o["hdr"] = Value::Bool(on);
    hdr_said(name, Some(on), None);
    sway_keep(&[(k.as_str(), o)])
}

fn sway_key(spec: &str) -> Option<&'static str> {
    Some(match spec {
        "layout|gaps" => "layout|gaps", "layout/border|width" => "layout/border|width",
        "input/keyboard|repeat-delay" => "input/keyboard|repeat-delay", "input/keyboard|repeat-rate" => "input/keyboard|repeat-rate",
        "input/keyboard|numlock" => "input/keyboard|numlock", "input/keyboard/xkb|layout" => "input/keyboard/xkb|layout",
        "input/keyboard/xkb|options" => "input/keyboard/xkb|options", "input/mouse|accel-speed" => "input/mouse|accel-speed",
        "input/mouse|natural-scroll" => "input/mouse|natural-scroll", "input/touchpad|tap" => "input/touchpad|tap",
        "input/touchpad|natural-scroll" => "input/touchpad|natural-scroll", "input/touchpad|dwt" => "input/touchpad|dwt",
        "input/touchpad|accel-speed" => "input/touchpad|accel-speed", "cursor|xcursor-size" => "cursor|xcursor-size", "cursor|xcursor-theme" => "cursor|xcursor-theme",
        // (round corners: SwayFX's alone)
        "window-rule|geometry-corner-radius" if crate::sway::fx() => "window-rule|geometry-corner-radius",
        _ => return None,
    })
}

/// whether a row means something on sway (a niri one only if sway has the like)
fn sway_has(key: &str) -> bool {
    // (no animations in sway; borders one colour a side)
    if key.starts_with("anim:") || matches!(key, "border:active:mode" | "border:inactive:mode" | "border:active:angle" | "border:inactive:angle") { return false; }
    if !is_niri_key(key) { return true; }
    let spec = key.split_once(':').map_or("", |x| x.1);
    sway_key(spec).is_some() || spec.starts_with("output \"") || matches!(key, "niri:layout|gaps" | "niri-flat:input/mouse" | "niri-onoff:layout/border" | "niri-shotdir")
}

fn sway_read(specs: &[String]) -> serde_json::Map<String, Value> {
    let saved = sway_saved();
    let outs = if specs.iter().any(|s| s.starts_with("output \"")) { outputs() } else { Value::Null };
    let mut m = serde_json::Map::new();
    for spec in specs {
        let x = match spec.as_str() {
            "layout/border|on" => if saved.get("layout/border|on") == Some(&Value::Bool(false)) { Value::Null } else { Value::Bool(true) },
            "input/mouse|accel-profile" => if saved.get("input/mouse|flat") == Some(&Value::Bool(true)) { Value::String("\"flat\"".into()) } else { Value::Null },
            s if s.starts_with("output \"") => {
                let (name, what) = s[8..].split_once("\"|").unwrap_or(("", ""));
                if what == "off" && outs[name].is_object() && !outs[name]["logical"].is_object() { Value::Bool(true) } else { Value::Null }
            }
            s => match sway_key(s).and_then(|k| saved.get(k)) {
                Some(Value::Bool(b)) => if *b { Value::Bool(true) } else { Value::Null },
                Some(v) => match sway_word(v) { Some(t) if t.parse::<f64>().is_ok() => Value::String(t), Some(t) => Value::String(format!("\"{t}\"")), None => Value::Null },
                None => Value::Null,
            },
        };
        m.insert(spec.clone(), x);
    }
    m
}

fn sway_write(key: &str, val: &Value) -> bool {
    let on = val.as_bool() == Some(true);
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        "niri-flat:input/mouse" => return sway_keep(&[("input/mouse|flat", Value::Bool(on))]),
        "niri-onoff:layout/border" => return sway_keep(&[("layout/border|on", Value::Bool(on))]),
        "niri-shotdir" => {
            let d = val.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
            if d.contains('\n') { return false; }
            crate::settings::write("capture.folder", Value::String(d));
            return true;
        }
        _ => {}
    }
    if let Some(k) = sway_key(spec) {
        let v = if val.is_boolean() { val.clone() } else if spec == "input/keyboard/xkb|layout" {
            Value::from(val.as_str().unwrap_or("").trim_matches('"').split(',').map(str::trim).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect::<Vec<_>>().join(","))
        } else { match sway_word(val) { Some(t) => Value::from(t), None => return false } };
        // (a switch turned off: kept as off, so sway is told so)
        let v = if key.starts_with("niri-on:") || key.starts_with("niri-off:") || val.is_boolean() { Value::Bool(on) } else { v };
        return sway_keep(&[(k, v)]);
    }
    if let Some(rest) = spec.strip_prefix("output \"") {
        let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
        let what = if key.starts_with("niri-off:") { "off" } else { what };
        return sway_screens(&[(name.to_string(), what.to_string(), val.clone())]);
    }
    false
}

/// screens changed on sway (Settings → Displays): kept, and set now
pub fn sway_screens(changes: &[(String, String, Value)]) -> bool {
    outputs_forget();
    let saved = sway_saved();
    let mut keep: Vec<(String, Value)> = Vec::new();
    for (name, what, val) in changes {
        let k = format!("output {name}");
        let mut o = keep.iter().find(|x| x.0 == k).map(|x| x.1.clone()).or_else(|| saved.get(&k).cloned()).unwrap_or_else(|| serde_json::json!({}));
        let text = val.as_str().unwrap_or("").trim_matches('"').trim().to_string();
        match what.as_str() {
            // (the switch shows the screen on: false is off)
            "off" => o["off"] = Value::Bool(val.as_bool() == Some(false)),
            "mode" => {
                let Some((size, hz)) = text.split_once('@') else { return false };
                let Ok(hz) = hz.parse::<f64>() else { return false };
                if !size.split('x').all(|n| n.parse::<u32>().is_ok()) { return false; }
                o["mode"] = Value::from(format!("{size}@{hz:.3}Hz"));
            }
            "scale" => match val.as_f64().or_else(|| text.parse().ok()) { Some(x) if x > 0.0 && x <= 8.0 => o["scale"] = Value::from(x), _ => return false },
            "transform" => {
                let t = if text.is_empty() { "normal".to_string() } else { text.replace("flipped-", "flipped-") };
                if !["normal", "90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270"].contains(&t.as_str()) { return false; }
                o["transform"] = Value::from(t);
            }
            "position" => {
                let n = |k: &str| text.split_whitespace().find_map(|p| p.strip_prefix(k)).and_then(|x| x.parse::<i64>().ok());
                let (Some(x), Some(y)) = (n("x="), n("y=")) else { return false };
                o["x"] = Value::from(x); o["y"] = Value::from(y);
            }
            _ => return false,
        }
        keep.retain(|x| x.0 != k);
        keep.push((k, o));
    }
    let pairs: Vec<(&str, Value)> = keep.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    sway_keep(&pairs)
}

/// the border sway's windows have outside Desktop mode, as Settings set it ("none", "pixel 2")
pub fn sway_border_now() -> String {
    let m = sway_saved();
    let width = m.get("layout/border|width").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|t| t.parse().ok()))).unwrap_or(2.0);
    match m.get("layout/border|on").and_then(Value::as_bool) {
        Some(true) => format!("pixel {width}"),
        None if m.contains_key("layout/border|width") => format!("pixel {width}"),
        _ => "none".into(),
    }
}

/// a border colour from Settings (one a side on sway)
pub fn sway_border(active: bool, colour: &str) -> bool {
    sway_keep(&[(if active { "border:active" } else { "border:inactive" }, Value::from(colour))])
}

/// the cursor (Settings → Appearance), its theme and size
pub fn sway_cursor(theme: &str, size: f64) -> bool {
    sway_keep(&[("cursor|xcursor-theme", Value::from(theme)), ("cursor|xcursor-size", Value::from(size.round() as i64))])
}

#[cfg(test)]
mod sway_tests {
    #[test]
    fn settings_as_sway_commands() {
        let m: serde_json::Map<String, serde_json::Value> = serde_json::from_value(serde_json::json!({
            "layout|gaps": "12", "layout/border|width": "3", "border:active": "#ff8800", "input/keyboard|repeat-delay": 250,
            "input/keyboard/xkb|layout": "us,gr", "input/touchpad|tap": true, "input/mouse|flat": true, "cursor|xcursor-theme": "Bibata",
            "output DP-1": { "mode": "2560x1440@143.912Hz", "x": 1920, "y": 0, "scale": 1.25 }, "output HDMI-A-1": { "off": true },
            "input/keyboard/xkb|options": "grp:alt_shift_toggle; exec rm"
        })).unwrap();
        let l = super::sway_lines(&m);
        for want in ["gaps inner 12", "default_border pixel 3", "client.focused #ff8800 #ff8800 #ffffff #ff8800 #ff8800", "input type:keyboard repeat_delay 250",
                     "input type:keyboard xkb_layout \"us,gr\"", "input type:touchpad tap enabled", "input type:pointer accel_profile flat", "seat * xcursor_theme Bibata 24",
                     "output DP-1 enable mode 2560x1440@143.912Hz position 1920 0 scale 1.25", "output HDMI-A-1 disable"] {
            assert!(l.iter().any(|x| x == want), "missing {want:?} in {l:#?}");
        }
        // (a value that would run another command: never written)
        assert!(!l.iter().any(|x| x.contains("rm")), "{l:#?}");
    }
}

#[cfg(test)]
mod sway_live_tests {
    /// SWAYSOCK=<a test sway's socket> XDG_CONFIG_HOME=<a scratch folder> cargo test --release -- --ignored sway_settings_live
    #[test]
    #[ignore]
    fn sway_settings_live() {
        if std::env::var_os("SWAYSOCK").is_none() || !std::env::var("XDG_CONFIG_HOME").is_ok_and(|c| c.contains("scratchpad")) { return; }
        let wait = || std::thread::sleep(std::time::Duration::from_millis(600));
        let ask = |t: &str| -> serde_json::Value {
            let out = std::process::Command::new("python3").arg(std::env::var("SWAY_SM").unwrap()).args(["-t", t]).output().unwrap();
            serde_json::from_slice(&out.stdout).unwrap()
        };
        assert!(super::sway_write("niri:layout/border|width", &serde_json::Value::String("5".into())));
        assert!(super::sway_write("niri-onoff:layout/border", &serde_json::Value::Bool(true)));
        wait();
        fn widths(n: &serde_json::Value, out: &mut Vec<i64>) {
            if n["pid"].as_i64().is_some() { out.push(n["current_border_width"].as_i64().unwrap_or(-1)); }
            for k in ["nodes", "floating_nodes"] { for c in n[k].as_array().into_iter().flatten() { widths(c, out); } }
        }
        let mut w = Vec::new(); widths(&ask("get_tree"), &mut w);
        eprintln!("border widths: {w:?}");
        assert!(!w.is_empty() && w.iter().all(|x| *x == 5));
        let name = ask("get_outputs")[0]["name"].as_str().unwrap().to_string();
        assert!(super::sway_screens(&[(name.clone(), "scale".into(), serde_json::Value::from(1.5))]));
        wait();
        assert_eq!(ask("get_outputs")[0]["scale"].as_f64(), Some(1.5));
        assert!(super::sway_screens(&[(name.clone(), "scale".into(), serde_json::Value::from(1.0))]));
        wait();
        let conf = std::fs::read_to_string(super::sway_dir().join("settings.conf")).unwrap();
        eprintln!("{conf}");
        assert!(conf.contains("default_border pixel 5") && conf.contains(&format!("output {name} enable scale 1")));
        // (read back as Settings shows it)
        let r = super::sway_read(&["layout/border|width".to_string(), "layout/border|on".to_string()]);
        assert_eq!(r["layout/border|width"], serde_json::Value::String("5".into()));
        assert_eq!(r["layout/border|on"], serde_json::Value::Bool(true));
    }
}

// ── Umbriel: the niri rows read and written as its config's values ──
// (scripts/umbriel_conf.py keeps them in ~/.config/umbriel/monolith/settings.json and makes
// config.toml again, which Umbriel reads again by itself; `umbriel config validate` checks it
// first, and a value it refuses isn't kept. The screens come from wlr-output-management, as on mango)

/// a niri setting's Umbriel value (dotted, as in its config)
fn umbriel_opt(spec: &str) -> Option<&'static str> {
    Some(match spec {
        "layout/border|width" => "appearance.border_width",
        "layout/border|active-color" => "colors.border.focused",
        "layout/border|inactive-color" => "colors.border.unfocused",
        "window-rule|geometry-corner-radius" => "appearance.corner_radius",
        "input/keyboard|repeat-delay" => "input.keyboard.repeat_delay",
        "input/keyboard|repeat-rate" => "input.keyboard.repeat_rate",
        "input/keyboard|numlock" => "input.keyboard.numlock_toggle",
        "input/keyboard/xkb|layout" => "input.keyboard.layout",
        "input/keyboard/xkb|options" => "input.keyboard.options",
        "input/mouse|accel-speed" => "input.mouse.sensitivity",
        "input/mouse|accel-profile" => "input.mouse.accel_profile",
        "input/mouse|natural-scroll" => "input.mouse.natural_scroll",
        "input/touchpad|tap" => "input.touchpad.tap",
        "input/touchpad|natural-scroll" => "input.touchpad.natural_scroll",
        "input/touchpad|dwt" => "input.touchpad.disable_while_typing",
        "input/touchpad|accel-speed" => "input.touchpad.sensitivity",
        "cursor|xcursor-size" => "input.cursor.size",
        "cursor|xcursor-theme" => "input.cursor.theme",
        "umbriel|super-tap" => "monolith.super_tap",
        "umbriel|layout" => "layout.mode",
        "umbriel|edge-resize" => "input.tiled_edge_resize",
        "umbriel|titlebars" => "appearance.title_bar.mode",
        _ => return None,
    })
}

/// whether a row means something on Umbriel (a niri one only if it has the like)
fn umbriel_has(key: &str) -> bool {
    // (its animations are on or off as a whole; borders one colour a side; Alt+Tab Monolith's)
    if key.starts_with("anim:") || matches!(key, "border:active:mode" | "border:inactive:mode" | "border:active:angle" | "border:inactive:angle") { return false; }
    if !is_niri_key(key) { return true; }
    let spec = key.split_once(':').map_or("", |x| x.1);
    umbriel_opt(spec).is_some() || spec.starts_with("output \"") || matches!(key, "niri:layout|gaps" | "niri-flat:input/mouse" | "niri-off:animations" | "niri-onoff:layout/border" | "niri-shotdir")
}

fn umbriel_script(args: &[&str]) -> Option<String> { hypr_script("umbriel_conf.py", args) }

/// values kept in Monolith's Umbriel settings (JSON each), its config made again
pub fn umbriel_set(pairs: &[(&str, Value)]) -> bool {
    if crate::umbriel::bedrock() { return false; }
    let vals: Vec<String> = pairs.iter().map(|(_, v)| v.to_string()).collect();
    let mut a = vec!["set"];
    for ((k, _), v) in pairs.iter().zip(&vals) { a.push(k); a.push(v); }
    let ok = umbriel_script(&a).is_some_and(|o| o.contains("\"ok\": true"));
    // (Desktop mode sets these two over the config while it's on: what's picked here counts (#64))
    if ok { for (k, _) in pairs.iter().filter(|p| matches!(p.0, "layout.mode" | "appearance.title_bar.mode")) { crate::umbriel::override_conf(k, None); } }
    ok
}

/// Monolith's Umbriel settings as they are (what `umbriel_conf.py read` says)
pub fn umbriel_conf_now() -> Value { umbriel_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }

fn umbriel_read(specs: &[String]) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    // (its config is read by a script, a twentieth of a second: not for a page that only asks
    // about the screens. Bedrock's Displays page waited for it at every click)
    let conf: Value = if specs.iter().all(|s| s.starts_with("output \"")) { Value::Null } else { umbriel_script(&["read"]).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() };
    let outs = if specs.iter().any(|s| s.starts_with("output \"")) { outputs() } else { Value::Null };
    let width = conf["appearance.border_width"].as_f64().unwrap_or(0.0);
    for spec in specs {
        let x = match spec.as_str() {
            "layout|gaps" => conf["layout.gap"].as_f64().map_or(Value::Null, |g| Value::String(format!("{}", g.round()))),
            "layout/border|width" => if width > 0.0 { Value::String(format!("{width}")) } else { Value::Null },
            "layout/border|on" => if width > 0.0 { Value::Bool(true) } else { Value::Null },
            "animations|off" => if conf["animation.enabled"].as_bool() == Some(false) { Value::Bool(true) } else { Value::Null },
            "input/mouse|accel-profile" => if conf["input.mouse.accel_profile"].as_str() == Some("flat") { Value::String("\"flat\"".into()) } else { Value::Null },
            s if s.starts_with("output \"") => {
                let (name, what) = s[8..].split_once("\"|").unwrap_or(("", ""));
                if what == "off" && outs[name].is_object() && !outs[name]["logical"].is_object() { Value::Bool(true) } else { Value::Null }
            }
            s => match umbriel_opt(s).map(|k| &conf[k]) {
                Some(Value::Bool(b)) => if *b { Value::Bool(true) } else { Value::Null },
                Some(Value::Number(n)) => Value::String(n.to_string()),
                Some(Value::String(t)) if !t.is_empty() && t != "none" => Value::String(format!("\"{t}\"")),
                _ => Value::Null,
            },
        };
        m.insert(spec.clone(), x);
    }
    m
}

fn umbriel_write(key: &str, val: &Value) -> bool {
    let on = val.as_bool() == Some(true);
    let spec = key.split_once(':').map_or("", |x| x.1);
    match key {
        "niri:layout|gaps" => return umbriel_set(&[("layout.gap", Value::from(val.as_f64().or_else(|| val.as_str().and_then(|t| t.trim_matches('"').parse().ok())).unwrap_or(16.0).round() as i64))]),
        "niri-flat:input/mouse" => return umbriel_set(&[("input.mouse.accel_profile", Value::from(if on { "flat" } else { "adaptive" }))]),
        // (the switch shows animations on: true is on)
        "niri-off:animations" => return umbriel_set(&[("animation.enabled", Value::from(on))]),
        "niri-onoff:layout/border" => return umbriel_set(&[("appearance.border_width", Value::from(if on { 2 } else { 0 }))]),
        "niri-shotdir" => {
            let d = val.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
            if d.contains('\n') { return false; }
            crate::settings::write("capture.folder", Value::String(d));
            return true;
        }
        _ => {}
    }
    if let Some(o) = umbriel_opt(spec) {
        let v = match (o, val) {
            ("input.keyboard.layout", _) => Value::from(val.as_str().unwrap_or("").trim_matches('"').split(',').map(|x| x.trim()).filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).collect::<Vec<_>>().join(",")),
            // (niri's toggles: true on, null off)
            (_, Value::Null) => Value::Bool(false),
            (_, Value::String(t)) => {
                let t = t.trim_matches('"').to_string();
                match t.parse::<f64>() { Ok(n) => Value::from(n), Err(_) => Value::from(t) }
            }
            (_, v) => v.clone(),
        };
        if v.as_str().is_some_and(|t| t.contains('\n')) { return false; }
        return umbriel_set(&[(o, v)]);
    }
    if let Some(rest) = spec.strip_prefix("output \"") {
        let (name, what) = rest.split_once("\"|").unwrap_or((rest.trim_end_matches('"'), "off"));
        let what = if key.starts_with("niri-off:") { "off" } else { what };
        return umbriel_screens(&[(name.to_string(), what.to_string(), val.clone())]);
    }
    false
}

/// Screens changed on Umbriel (Settings → Displays): kept in its config's [output.NAME] tables,
/// which it applies as it reads the file. Off is its "enabled = false" there
pub fn umbriel_screens(changes: &[(String, String, Value)]) -> bool {
    outputs_forget();
    // (Bedrock: told over wlr-output-management; it applies them at once and keeps them in its
    // outputs.toml)
    if crate::umbriel::bedrock() { return crate::mangoout::configure(changes); }
    let mut args: Vec<String> = vec!["screen".into()];
    for (name, what, val) in changes {
        let text = val.as_str().unwrap_or("").trim_matches('"').trim().to_string();
        let (field, v) = match what.as_str() {
            // (the switch shows the screen on: true is on, false off)
            "off" => ("enabled", Value::Bool(val.as_bool() == Some(true))),
            // ("2560x1440@143.912": Umbriel takes the rate as it is)
            "mode" => {
                let Some((size, hz)) = text.split_once('@') else { return false };
                let Ok(hz) = hz.parse::<f64>() else { return false };
                ("mode", Value::from(format!("{size}@{}", (hz * 1000.0).round() / 1000.0)))
            }
            "scale" => match val.as_f64().or_else(|| text.parse().ok()) { Some(x) if x > 0.0 => ("scale", Value::from(x)), _ => return false },
            "transform" => ("transform", Value::from(if text.is_empty() { "normal".to_string() } else { text })),
            // ("x=1920 y=0")
            "position" => {
                let n = |k: &str| text.split_whitespace().find_map(|p| p.strip_prefix(k)).and_then(|x| x.parse::<i64>().ok());
                let (Some(x), Some(y)) = (n("x="), n("y=")) else { return false };
                ("position", serde_json::json!([x, y]))
            }
            // (how many it keeps; Auto (0): made as they're used)
            "workspaces" => {
                let n = val.as_f64().or_else(|| text.parse().ok()).unwrap_or(0.0).round() as i64;
                ("workspaces", if n <= 0 { Value::from("dynamic") } else { Value::from(n.min(64)) })
            }
            _ => return false,
        };
        args.push(name.clone()); args.push(field.into()); args.push(v.to_string());
    }
    if args.len() == 1 { return true; }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    umbriel_script(&a).is_some_and(|o| o.contains("\"ok\": true"))
}


#[cfg(test)]
mod wm_words_tests {
    #[test]
    fn niri_said_as_the_desktop_it_runs_on() {
        // (sway, by its socket's variable; no other desktop's)
        for v in ["HYPRLAND_INSTANCE_SIGNATURE", "MANGO_INSTANCE_SIGNATURE", "NIRI_SOCKET", "DRIFTWM_SOCKET"] { unsafe { std::env::remove_var(v); } }
        if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_lowercase().contains("drift")) { return; }
        unsafe { if std::env::var_os("SWAYSOCK").is_none() { return; }; }
        if !crate::sway::here() { eprintln!("sway::here() wants more than SWAYSOCK: skipped"); return; }
        let r: &'static super::Row = Box::leak(Box::new(super::Row { page: "Display", key: "", def: super::Lit::Null, icon: "screen_share", title: "Mirror", desc: "niri can't mirror screens yet", ctl: super::Ctl::Info, show: super::Show::Always }));
        assert_eq!(super::wm_words(r).desc, "sway can't mirror screens yet");
        let a: &'static super::Row = Box::leak(Box::new(super::Row { page: "About", key: "", def: super::Lit::Null, icon: "", title: "", desc: "A desktop shell for niri, Hyprland, sway, mango and DriftWM.", ctl: super::Ctl::Info, show: super::Show::Always }));
        assert_eq!(super::wm_words(a).desc, a.desc);
    }
}

/// a colour fully opaque: words in the card's colour on a light pill. At the panel's opacity
/// (a few per cent under Liquid Glass) they were gone
fn solid(c: tiny_skia::Color) -> tiny_skia::Color { let mut x = c; x.set_alpha(1.0); x }

#[cfg(test)]
mod bedrock_anim_tests {
    use super::*;
    #[test]
    fn niri_animations_become_bedrock_times() {
        assert_eq!(bedrock_anim_ms("{ duration-ms 180; curve \"ease-out-expo\"; }"), Some(180));
        assert_eq!(bedrock_anim_ms("{ off; }"), Some(0));
        // (a spring: the time it takes to settle; stiffer is quicker)
        assert_eq!(bedrock_anim_ms("{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"), Some(354));
        assert!(bedrock_anim_ms("{ spring damping-ratio=1.0 stiffness=1500 epsilon=0.0001; }") < bedrock_anim_ms("{ spring damping-ratio=1.0 stiffness=450 epsilon=0.0001; }"));
        assert_eq!(bedrock_anim_ms("nonsense"), None);
    }
    #[test]
    fn every_ready_made_set_gives_bedrock_a_time_for_what_it_has() {
        for (name, set) in ANIM_PRESETS.iter().filter(|(n, _)| *n != "niri") {
            for k in BEDROCK_ANIMS {
                let t = set.iter().find(|(n, _)| n == k).map(|x| x.1).unwrap_or_else(|| panic!("{name} has no {k}"));
                assert!(bedrock_anim_ms(t).is_some_and(|ms| ms > 0), "{name} {k}");
            }
        }
    }
}

#[cfg(test)]
mod bedrock_anim_roundtrip {
    use super::*;
    #[test]
    fn a_set_saved_reads_back_as_that_set() {
        let d = std::env::temp_dir().join(format!("br-anim-{}", std::process::id()));
        std::fs::create_dir_all(d.join("bedrock")).unwrap();
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &d); }
        let set = ANIM_PRESETS.iter().find(|(n, _)| *n == "snappy").unwrap();
        let mut m = serde_json::Map::new();
        for k in BEDROCK_ANIMS { m.insert(k.to_string(), Value::String(set.1.iter().find(|(n, _)| n == k).unwrap().1.to_string())); }
        // (the workspace switch, set from its own page, kept along)
        m.insert("workspace-switch".into(), Value::String("{ off; }".into()));
        let _ = bedrock_anims_save(false, &m);
        let (_, back) = bedrock_anims_load();
        for k in BEDROCK_ANIMS { assert_eq!(back.get(*k), m.get(*k), "{k}"); }
        // (the windows' three go over to Windows & panels at the start, once; the workspace switch stays)
        let took = bedrock_cards_take();
        for k in BEDROCK_ANIMS { assert_eq!(took.iter().find(|x| x.0 == *k).map(|x| x.1.as_str()), m[*k].as_str(), "{k}"); }
        let (_, left) = bedrock_anims_load();
        assert_eq!((left.len(), &left["workspace-switch"]), (1, &m["workspace-switch"]));
        assert!(bedrock_cards_take().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod bedrock_feel_tests {
    #[test]
    fn bounce_and_curve_go_to_bedrock() {
        let e = super::bedrock_anim_ease;
        assert_eq!(e("{ spring damping-ratio=0.6 stiffness=800 epsilon=0.0001; }").as_deref(), Some("spring 0.6"));
        assert_eq!(e("{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }").as_deref(), Some("spring 1"));
        assert_eq!(e("{ duration-ms 180; curve \"ease-out-expo\"; }").as_deref(), Some("ease-out-expo"));
        assert_eq!(e("{ duration-ms 180; curve \"linear\"; }").as_deref(), Some("linear"));
        assert_eq!(e("{ duration-ms 250; curve \"cubic-bezier\" 0.05 0.7 0.1 1; }").as_deref(), Some("bezier 0.05 0.7 0.1 1"));
        assert_eq!(e("{ off; }"), None);
    }
}

#[cfg(test)]
mod key_record_tests {
    use super::*;
    use smithay_client_toolkit::seat::keyboard::Keysym;

    fn rows() -> Vec<&'static Row> {
        let row = |key: &'static str, ctl: Ctl| intern_row(Row { page: "Keybinds", key, def: Lit::S(""), icon: "", title: "t", desc: "d", ctl, show: Show::Always });
        vec![row("bind-cmd", Ctl::FieldBtn { placeholder: "", label: "All apps", icon: "apps" }), row("bind-add", Ctl::Keys), row("bind@b", Ctl::Keys), row("bind@c", Ctl::Keys)]
    }
    fn st() -> Prefs { let mut st = Prefs::new("menus"); st.rows = rows(); st }

    #[test]
    fn keys_while_recording() {
        assert_eq!(rec_key(None, [true, false, false, false]), RecKey::Wait);
        assert_eq!(rec_key(Some("Escape"), [false; 4]), RecKey::Cancel);
        assert_eq!(rec_key(Some("BackSpace"), [false; 4]), RecKey::Clear);
        assert_eq!(rec_key(Some("Delete"), [false; 4]), RecKey::Clear);
        // (with a modifier held they are keys like any other)
        assert_eq!(rec_key(Some("BackSpace"), [true, false, false, false]), RecKey::Keys("Super+BackSpace".into()));
        assert_eq!(rec_key(Some("Escape"), [false, true, false, true]), RecKey::Keys("Ctrl+Shift+Escape".into()));
        assert_eq!(rec_key(Some("B"), [true, false, false, true]), RecKey::Keys("Super+Shift+B".into()));
        assert_eq!(rec_key(Some("F5"), [false; 4]), RecKey::Keys("F5".into()));
        assert_eq!(combo([true, true, true, true], "Return"), "Super+Ctrl+Alt+Shift+Return");
        // (a typing key alone, or with Shift only, is never a shortcut: Enter or Space saved like
        // that opened the app on every press, DriftWM)
        assert_eq!(rec_key(Some("Space"), [false; 4]), RecKey::Bare("Space".into()));
        assert_eq!(rec_key(Some("Return"), [false; 4]), RecKey::Bare("Return".into()));
        assert!(typing_key("Z") && typing_key("Shift+Z") && !typing_key("F6") && !typing_key("Super+Z") && !typing_key("XF86Tools") && !typing_key(""));
        assert_eq!(rec_key(Some("A"), [false, false, false, true]), RecKey::Bare("Shift+A".into()));
        assert_eq!(rec_key(Some("Space"), [true, false, false, false]), RecKey::Keys("Super+Space".into()));
        assert_eq!(rec_key(Some("Space"), [false, false, true, false]), RecKey::Keys("Alt+Space".into()));
        // (keys that are shortcuts by themselves stay so)
        assert_eq!(rec_key(Some("Print"), [false, false, false, true]), RecKey::Keys("Shift+Print".into()));
        assert_eq!(rec_key(Some("XF86AudioMute"), [false; 4]), RecKey::Keys("XF86AudioMute".into()));
        assert_eq!(rec_key(Some("F12"), [false; 4]), RecKey::Keys("F12".into()));
        assert_eq!(rec_key(Some("Find"), [false; 4]), RecKey::Bare("Find".into()));
        // (#85: the buttons at a mouse's side, by themselves too)
        assert_eq!(rec_key(Some("MouseBack"), [false; 4]), RecKey::Keys("MouseBack".into()));
        assert_eq!(rec_key(Some("Mouse9"), [false; 4]), RecKey::Keys("Mouse9".into()));
        assert!(matches!(rec_key(Some("MouseMiddle"), [false; 4]), RecKey::Bare(_)));
        // (each of a mouse's buttons its own where the desktop can; else the 6th and 7th as Linux calls them)
        for n in 6..=16 { assert_eq!(mouse_key(271 + n, 16), Some(format!("Mouse{n}"))); }
        assert_eq!((6..=10).map(|n| mouse_key(271 + n, 8)).collect::<Vec<_>>(), [Some("Mouse6".into()), Some("Mouse7".into()), Some("Mouse8".into()), None, None]);
        assert_eq!((5..=8).map(|n| mouse_key(271 + n, 5)).collect::<Vec<_>>(), [Some("MouseForward".into()), Some("MouseForward".into()), Some("MouseBack".into()), None]);
        assert_eq!(crate::keyspage::nice("Mouse9"), crate::keyspage::nice("mouse:280"));
        assert!(crate::keyspage::nice("Mouse9").contains('9') && crate::keyspage::nice("mouse:287").contains("16"));
        assert_eq!(crate::keyspage::nice("MouseBack"), crate::keyspage::nice("mouse:275"));
    }

    #[test]
    fn a_typing_key_alone_is_not_taken() {
        let mut st = st();
        st.record_new("bind-add");
        // (Space alone: nothing written, still recording, why said on the row)
        assert!(matches!(st.record(57, Keysym::space, [false; 4]), Do::Nothing));
        assert_eq!(st.recording, Some(1));
        assert!(st.bind_msg.as_ref().is_some_and(|m| m.0 == 1 && m.2.contains("typing") && !m.3));
        // (then with Super: taken, the note gone)
        match st.record(57, Keysym::space, [true, false, false, false]) { Do::Write("bind-add", v) => assert_eq!(v["keys"], "Super+Space"), _ => panic!("no write") }
        assert!(st.bind_msg.is_none());
    }

    #[test]
    fn keys_kept_by_the_desktop_are_said() {
        let mut st = st();
        st.record_new("bind-add");
        // (Super held and let go, no key came: the desktop kept it)
        assert!(!st.rec_mods([true, false, false, false]));
        assert!(st.rec_mods([false; 4]));
        assert!(st.bind_msg.as_ref().is_some_and(|m| m.0 == 1 && m.2.contains("Super")));
        assert_eq!(st.recording, Some(1));
        // (Super then a key that came: written, nothing said when Super is let go)
        st.bind_msg = None;
        assert!(!st.rec_mods([true, false, false, false]));
        assert!(matches!(st.record(48, Keysym::from(0x62u32), [true, false, false, false]), Do::Write("bind-add", _)));
        assert!(!st.rec_mods([false; 4]));
        assert!(st.bind_msg.is_none());
        // (not recording: nothing)
        assert!(!st.rec_mods([true, false, false, false]));
        assert!(!st.rec_mods([false; 4]));
        // (one of Monolith's shortcuts ran on the keys: still recording, said)
        st.record_new("bind-add");
        assert!(st.rec_taken());
        assert_eq!(st.recording, Some(1));
        assert!(st.bind_msg.as_ref().is_some_and(|m| m.0 == 1 && !m.3));
        // (the keyboard gone from Settings while recording: it stops, said)
        st.record_new("bind-add");
        assert!(st.rec_focus_lost());
        assert_eq!(st.recording, None);
        assert!(st.bind_msg.as_ref().is_some_and(|m| m.0 == 1));
        // (#85: a mouse's side button is a key; the left one never, the middle one not by itself)
        st.record_new("bind-add");
        assert!(st.record_button(0x110, [false; 4]).is_none() && st.record_button(0x112, [false; 4]).is_none());
        match st.record_button(0x113, [false; 4]) { Some(Do::Write("bind-add", v)) => assert_eq!(v["keys"], "MouseBack"), _ => panic!("no write") }
        assert!(st.record_button(0x113, [false; 4]).is_none());
        // (and Space typed afterwards isn't a shortcut's keys)
        assert!(matches!(st.record(57, Keysym::space, [false; 4]), Do::Nothing));
        assert!(!st.rec_focus_lost());
    }

    #[test]
    fn reveal_scrolls_just_enough() {
        // (in view: stays)
        assert_eq!(reveal_to(100.0, 64.0, 0.0, 500.0), 0.0);
        // (below the view: its bottom 12 over the view's)
        assert_eq!(reveal_to(900.0, 64.0, 0.0, 500.0), 476.0);
        // (above it: its top 12 under the view's top)
        assert_eq!(reveal_to(300.0, 64.0, 2000.0, 500.0), 288.0);
        assert_eq!(reveal_to(4.0, 64.0, 2000.0, 500.0), 0.0);
        // (taller than the view: its top shown)
        assert_eq!(reveal_to(900.0, 800.0, 0.0, 500.0), 900.0);
    }

    #[test]
    fn typing_in_the_search_is_quick() {
        let mut st = st();
        let t = std::time::Instant::now();
        for q in ["d", "do", "doc", "dock", "w", "wal", "wallpaper", "hide the"] { st.query = q.into(); st.find(); }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 8.0;
        eprintln!("one search: {ms:.2} ms");
        assert!(ms < 5.0, "{ms:.1} ms");
    }

    #[test]
    fn a_search_result_goes_to_the_setting() {
        let mut st = st();
        st.query = "hide the pointer".into();
        st.find();
        let (tab, title, _) = st.results.iter().find(|r| r.1.starts_with("Hide the pointer")).cloned().expect("found");
        st.go_to(tab, title);
        assert_eq!(st.tab, tab);
        assert_eq!(st.found.map(|f| f.0), Some(title));
        // (another page: no longer looked for)
        st.go("General");
        assert!(st.found.is_none());
    }

    #[test]
    fn words_are_looked_for_without_their_accents() {
        assert_eq!(plain("Σκιές ΤΟΥ dock"), "σκιεσ του dock");
        assert_eq!(plain("Größe Éclairage İzin"), "grosse eclairage izin");
        assert_eq!(plain("表示する"), "表示する");
    }

    #[test]
    fn a_found_setting_says_when_it_goes_with_another() {
        let l = Prefs::looked_up("tint colour");
        assert!(l.iter().any(|r| r.1 == "Tint colour" && r.2.contains(" · ")), "{l:?}");
        // (one that's there: only its place)
        let l = Prefs::looked_up("warmth");
        assert!(l.iter().any(|r| r.1 == "Warmth" && !r.2.contains(" · ")), "{l:?}");
    }

    #[test]
    fn a_box_pressed_again_keeps_whats_typed() {
        let mut st = st();
        let i = st.rows.iter().position(|r| matches!(r.ctl, Ctl::Field { .. } | Ctl::FieldBtn { .. })).unwrap();
        for hit in [Hit::Field(i), Hit::Row(i)] {
            st.editing = None;
            st.press(hit.clone());
            assert!(st.editing.as_ref().is_some_and(|e| e.0 == i));
            st.editing = Some((i, "half a wo".into()));
            assert!(matches!(st.press(hit), Do::Nothing));
            assert_eq!(st.editing, Some((i, "half a wo".to_string())));
        }
        st.rows.extend(crate::prefs_data::ROWS.iter().find(|r| matches!(r.ctl, Ctl::Number { .. })));
        let n = st.rows.len() - 1;
        st.editing = Some((n, "12".into()));
        st.press(Hit::NumEdit(n));
        assert_eq!(st.editing, Some((n, "12".to_string())));
    }

    #[test]
    fn a_new_shortcut_records_at_once() {
        let mut st = st();
        st.editing = Some((0, "fire".into()));
        st.record_new("bind-add");
        assert_eq!(st.recording, Some(1));
        assert_eq!(st.reveal, Some(1));
        assert!(st.editing.is_none());
        // (Esc: nothing written, no longer recording)
        assert!(matches!(st.record(1, Keysym::Escape, [false; 4]), Do::Nothing));
        assert_eq!(st.recording, None);
        st.rows = rows();
        // (keys pressed: the new shortcut written with them)
        st.record_new("bind-add");
        match st.record(48, Keysym::from(0x62u32), [true, false, false, false]) { Do::Write("bind-add", v) => assert_eq!(v["keys"], "Super+B"), _ => panic!("no write") }
        assert_eq!(st.recording, None);
        st.rows = rows();
        // (Backspace on the new one: nothing to take away, just stops)
        st.record_new("bind-add");
        assert!(matches!(st.record(14, Keysym::BackSpace, [false; 4]), Do::Nothing));
        assert_eq!(st.recording, None);
    }

    #[test]
    fn backspace_takes_the_keys_away() {
        let mut st = st();
        (st.recording, st.rec_from) = (Some(2), Some("Super+B".into()));
        match st.record(14, Keysym::BackSpace, [false; 4]) { Do::Write("bind@b", v) => assert_eq!(v["drop"], "Super+B"), _ => panic!("no drop") }
        // (one more set of keys asked for: nothing to take)
        st.recording = Some(3);
        assert!(matches!(st.record(111, Keysym::Delete, [false; 4]), Do::Nothing));
    }

    #[test]
    fn a_press_elsewhere_stops_recording() {
        let mut st = st();
        st.press(Hit::KeyAdd(2));
        assert_eq!((st.recording, st.rec_from.clone()), (Some(2), None));
        // (on its own row's background: still recording)
        st.press(Hit::Over(2));
        assert_eq!(st.recording, Some(2));
        // (in the box above: typing goes there, not into the shortcut)
        st.press(Hit::Field(0));
        assert_eq!(st.recording, None);
        assert!(st.editing.is_some());
        // (another shortcut's keys: that one records; its box pressed again: stops)
        st.press(Hit::KeyAdd(3));
        st.press(Hit::KeyAdd(2));
        assert_eq!(st.recording, Some(2));
        st.press(Hit::Open(2));
        assert_eq!(st.recording, None);
    }

    /// the Terminal look shows every choice as one line: a press opens its list, one picked is set
    #[test]
    fn a_gallery_opens_as_a_list_in_the_terminal_look() {
        let mut st = Prefs::new("settingswindow");
        st.v = serde_json::json!({ "menus": { "settingsLook": "terminal" } });
        st.rows = rows_of(&st.v, &st.niri, st.file());
        for i in 0..st.rows.len() {
            if !crate::prefterm::plain(st.rows[i]) || opts_of(&st.rows[i].ctl).is_none() { continue; }
            st.press(Hit::Open(i));
            assert_eq!(st.popup, Some(i), "{}", st.rows[i].title);
            assert!(matches!(st.press(Hit::Pick(0)), Do::Write(..) | Do::Unset(_)));
        }
        let i = st.rows.iter().position(|r| r.key == "menus.settingsLook").unwrap();
        assert!(matches!(st.press(Hit::Row(i)), Do::Nothing) && st.popup.is_none());
    }

    #[test]
    fn keys_given_up_are_asked_for_again() {
        let mut st = st();
        (st.recording, st.rec_from) = (Some(2), Some("Super+B".into()));
        match st.record(49, Keysym::from(0x6eu32), [true, false, false, false]) { Do::Write("bind@b", v) => assert_eq!((v["keys"].as_str(), v["from"].as_str()), (Some("Super+N"), Some("Super+B"))), _ => panic!("no write") }
        // (another shortcut's: said, still recording; Replace asks for the same change)
        st.recording = Some(2);
        st.bind_msg = Some((2, "Super+N".into(), "used".into(), true));
        match st.press(Hit::Replace(2)) { Do::Write("bind@b", v) => assert_eq!((v["keys"].as_str(), v["from"].as_str(), v["replace"].as_bool()), (Some("Super+N"), Some("Super+B"), Some(true))), _ => panic!("no replace") }
        // (its own keys put back, one of them taken since: that asked again)
        assert!(matches!(st.press(Hit::Revert(2)), Do::Unset("bind@b")));
        st.bind_msg = Some((2, String::new(), "used".into(), true));
        match st.press(Hit::Replace(2)) { Do::Write("bind@b", v) => assert_eq!((v["restore"].as_bool(), v["replace"].as_bool()), (Some(true), Some(true))), _ => panic!("no restore") }
    }

    #[test]
    fn the_wheel_is_a_key_too() {
        let mut st = st();
        assert!(st.record_wheel(0.0, 1.0, [true, false, false, false]).is_none());
        st.press(Hit::KeyAdd(2));
        // (by itself it scrolls the page)
        assert!(st.record_wheel(0.0, 1.0, [false; 4]).is_none());
        match st.record_wheel(0.0, -1.0, [true, true, false, false]) { Some(Do::Write("bind@b", v)) => assert_eq!(v["keys"], "Super+Ctrl+WheelScrollUp"), _ => panic!("no write") }
        assert_eq!(st.recording, None);
    }

    #[test]
    fn what_the_row_says() {
        let mut st = st();
        st.recording = Some(1);
        assert!(key_hints(&st, 1, "bind-add", None)[0].starts_with("Press the keys now"));
        (st.recording, st.rec_from) = (Some(2), Some("Super+B".into()));
        assert!(key_hints(&st, 2, "bind@b", None)[0].contains("Backspace"));
        // (keys another shortcut has, still recording: which one, and what can be done)
        let said = "Super + B is already used in \u{201c}Browser\u{201d}".to_string();
        st.bind_msg = Some((2, "Super+B".into(), said.clone(), true));
        let h = key_hints(&st, 2, "bind@b", Some(&said));
        assert!(h[0].contains("Browser") && h[0].contains("Replace"));
        // (in your own config: its words as keys.py said them)
        st.bind_msg = Some((2, "Super+B".into(), said.clone(), false));
        assert!(key_hints(&st, 2, "bind@b", Some(&said)).is_empty());
        st.recording = None; st.bind_msg = None;
        assert!(key_hints(&st, 2, "bind@b", None).is_empty());
    }
}

#[cfg(test)]
mod niri_choice_tests {
    use super::*;
    /// a picked option has to be one of the row's own once it's read back (value() takes the quotes
    /// off): with quotes in the options, none showed as picked on Umbriel (#64)
    #[test]
    fn layouts_of_workspaces_read() {
        let (on, l) = rock_layouts_in("# Bedrock's\non = true\n\n[workspaces]\n1 = \"tiling\"\n\"3\" = \"canvas\" # mine\n12 = \"tiling\"\n");
        assert!(on);
        assert_eq!(l.iter().map(|(k, v)| format!("{k}{v}")).collect::<Vec<_>>(), ["1tiling", "3canvas"]);
        assert!(!rock_layouts_in("").0 && !rock_layouts_in("on = false").0);
        // (one changed: the others stay, however they're written (#1271))
        let was = "# mine\non = true\n\n[workspaces]\n1 = 'canvas' # the board\n2 = 'tiling'\n3 = \"Niri\"\n";
        let now = rock_layouts_with(was, "4", &"scrolling".into()).unwrap();
        assert!(now.contains("1 = 'canvas' # the board\n2 = 'tiling'\n") && now.starts_with("# mine"), "{now}");
        assert_eq!(rock_layouts_in(&now).1.iter().map(|(k, v)| format!("{k}{v}")).collect::<Vec<_>>(), ["1canvas", "2tiling", "3scrolling", "4scrolling"]);
        assert_eq!(rock_layouts_in(&rock_layouts_with(&now, "1", &"".into()).unwrap()).1.len(), 3);
        assert_eq!(rock_layouts_in(&rock_layouts_with("workspaces = { 1 = 'canvas' }", "2", &"tiling".into()).unwrap()).1.len(), 2);
        let first = rock_layouts_with("", "on", &true.into()).unwrap();
        assert!(first.starts_with('#') && rock_layouts_in(&first).0 && rock_layouts_in(&rock_layouts_with(&first, "2", &"canvas".into()).unwrap()) == (true, [("2".to_string(), "canvas".to_string())].into()));
        // (a file with a mistake in it isn't written over)
        assert!(rock_layouts_with("on = \n1 'x", "on", &true.into()).is_err() && rock_layouts_with("workspaces = 3", "1", &"canvas".into()).is_err());
    }

    #[test]
    fn options_read_back_as_written() {
        let mut n = 0;
        for r in CUSTOM {
            let (Some(spec), Ctl::Choice(o)) = (r.key.strip_prefix("niri:"), &r.ctl) else { continue };
            if spec.starts_with("output ") { continue; }
            for (l, _) in o.iter() {
                let v = match l.json() { Value::String(t) => Value::String(format!("\"{}\"", t.trim_matches('"'))), v => Value::String(v.to_string()) };
                let niri = [(spec.to_string(), v)].into_iter().collect();
                assert_eq!(value(&Value::Null, &niri, r), l.json(), "{}", r.key);
                n += 1;
            }
        }
        assert!(n >= 7);
    }
}

#[cfg(test)]
mod multi_test {
    use super::*;
    #[test]
    fn the_first_one_picked_comes_alone() {
        let v = serde_json::json!({});
        assert_eq!(multi_toggle(&v, "notifications.muted", "Discord"), serde_json::json!(["Discord"]));
        assert_eq!(multi_toggle(&serde_json::json!({ "notifications": { "muted": ["Discord"] } }), "notifications.muted", "Discord"), serde_json::json!([]));
        assert_eq!(multi_on(&v, "bar.stats"), ["cpu", "temp"]);
    }
}
