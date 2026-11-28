//! What the Settings pages have beyond plain rows, as the Quickshell shell's pages had it
//! (hub/settings/*.qml): descriptions that say how things are now, and the parts of a page drawn by
//! themselves (a title, a card of facts…). The rows' order is prefs_order.rs; the Bar page's own
//! parts are barpage.rs.

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::prefs::{get, Hit, Prefs};

/// what the place lookup last said ("Looking…", "Nothing found"), shown after the place
pub static PLACE_SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn num(v: &Value, k: &str, d: f64) -> f64 { get(v, k).as_f64().unwrap_or(d) }
fn word(v: &Value, k: &str, d: &str) -> String { get(v, k).as_str().unwrap_or(d).to_string() }
fn on(v: &Value, k: &str, d: bool) -> bool { get(v, k).as_bool().unwrap_or(d) }
fn times(v: f64) -> String { let x = (100.0 / v).round() / 100.0; if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x}") } }

/// the style in use: its name, whether it's Liquid glass, whether it has an effect of its own
fn style_name() -> String { crate::draw::style_value("name").as_str().unwrap_or("Material").to_string() }
fn liquid() -> bool { crate::draw::style_value("id").as_str() == Some("liquid") }
fn cyber() -> bool { !crate::draw::look().fx.is_empty() }

/// a row's description when it says how things are now (else the row's own words)
pub fn desc(page: &str, title: &str, v: &Value) -> Option<String> {
    let transparent = liquid() || on(v, "theme.transparency", true);
    Some(match (page, title) {
        ("General", "Location") => {
            let l = get(v, "weather.location");
            let place = if l.is_object() { format!("{}  ·  {:.2}, {:.2}", l["city"].as_str().filter(|c| !c.is_empty()).unwrap_or("Set"), l["latitude"].as_f64().unwrap_or(0.0), l["longitude"].as_f64().unwrap_or(0.0)) } else { "Not set: no weather yet".to_string() };
            let said = PLACE_SAID.lock().map(|s| s.clone()).unwrap_or_default();
            if said.is_empty() { place } else { format!("{place}   ·   {said}") }
        }
        ("General", "Weather refresh") => { let n = num(v, "weather.interval", 20.0).round().clamp(1.0, 60.0) as i64; format!("How often it looks again: every {n} {}", if n == 1 { "minute" } else { "minutes" }) }
        ("About", "Check automatically") => { let n = num(v, "updates.interval", 60.0).round().clamp(1.0, 60.0) as i64; format!("In the background, every {n} {}", if n == 1 { "minute" } else { "minutes" }) }
        ("About", "Experimental features") => if on(v, "experimental.enabled", false) { "On: Desktop mode is in Settings → Desktop. Turning this off turns Desktop mode off too".into() } else { "Things still being made, like Desktop mode (a taskbar, a start menu and floating windows)".into() },
        ("Appearance", "Font") => format!("Used everywhere in the shell{}. + adds fonts from files", if word(v, "theme.font", "").is_empty() { format!(" (the style's own, {})", crate::draw::style_value("font").as_str().unwrap_or("JetBrains Mono")) } else { String::new() }),
        ("Appearance", "Icons") => { let now = themes_now().icon_theme; format!("The icon pack apps and the shell use{}. The shell restarts for a moment to load a new one. + adds one from a folder", if now.is_empty() { String::new() } else { format!(" (now {now})") }) }
        ("Appearance", "Cursor") => { let now = themes_now().cursor_theme; format!("Theme and size, for {} and apps{}. + adds one from a folder", if crate::hypr::here() { "Hyprland" } else { "niri" }, if now.is_empty() { String::new() } else { format!(" (now {now})") }) }
        ("Styles", "The shell's look") => format!("Shapes, outlines, shadows and type, with colours to match. Now {}. You can still pick other colours below", style_name()),
        ("Styles", "Where the colours come from") => {
            let pal = word(v, "theme.palette", "");
            let now = match pal.as_str() { "" | "wallpaper" => "your wallpaper".to_string(), "style" => format!("the {} style", style_name()), x => format!("the {x} theme") };
            format!("Now: {now}. A colour theme below works with any style")
        }
        ("Effects", "Transparency") => if liquid() { "Liquid glass is glass: it's always see-through".into() } else if transparent { "The bar, menus, dock and pop-ups are see-through. Off: plain, solid panels".into() } else { "Off: the bar, menus, dock and pop-ups are plain and solid, with no blur".into() },
        ("Effects", "Blur behind panels") => if liquid() { "Off with Liquid glass: it's glass already, and bends and frosts what's behind it by itself".into() }
            else if num(v, "theme.panelOpacity", 1.0) > 0.95 { "Blurs what's behind see-through panels, with any style. Turning it on also sets the opacity to 75 %, or there'd be nothing to see".into() }
            else { "Blurs what's behind the bar, menus, dock and pop-ups, so text on them stays readable".into() },
        ("Effects", "Material") => if liquid() { "Liquid glass is a material of its own".into() } else {
            let own = crate::draw::style_value("material").as_str().map(|m| match m { "concrete" => "concrete", "paper" => "paper", "steel" => "brushed steel", x => x }.to_string()).filter(|m| !m.is_empty());
            format!("What the bar, menus and dock are made of{}", own.map(|m| format!(" ({}'s own: {m})", style_name())).unwrap_or_default())
        },
        ("Effects", "Shadows") => if crate::draw::look().hard_shadow > 0.0 { "Your style draws its own hard shadow; these settings change the soft one other styles use".into() } else { "The soft shadow under the bar, menus, the dock, pop-ups and cards".into() },
        ("Fastfetch", "Fastfetch's own colours") => if on(v, "fastfetch.defaultColors", false) { "On: the greeting keeps fastfetch's normal colours (your distribution's logo colours), not the shell's".into() } else { "Off: the greeting takes the shell's colours. On: it keeps fastfetch's normal ones".into() },
        ("MenuOpening", "Opening speed") | ("MenuOpening", "Closing speed") => {
            let (k, what) = if title == "Opening speed" { ("theme.menuInSpeed", "A menu opening") } else { ("theme.menuOutSpeed", "A menu closing") };
            let x = num(v, k, 1.0);
            if (x - 1.0).abs() < 1e-9 { "1 × is normal. Higher is faster, lower is slower".into() } else { format!("{what} takes {} × as long as normal ({})", times(x), if x > 1.0 { "faster" } else { "slower" }) }
        }
        ("MenuOpening", "How menus open") => {
            let a = word(v, "theme.menuAnim", "zoom");
            if cyber() && a != "dynamic" { format!("{} opens menus its own way. Dynamic replaces that for menus opened from the bar", style_name()) } else { match a.as_str() {
                "pop" => "A menu springs up from smaller, overshooting a touch, and shrinks back down",
                "slide" => "A menu rises into place, and sinks away",
                "drop" => "A menu comes down into place, and lifts away",
                "fade" => "A menu just fades in, and out",
                "unfold" => "A menu opens out of a thin bright line through its middle, and folds back into it",
                "dynamic" => "A menu grows out of its module on the bar on a spring, a touch past its size, and settles; closing, it goes back into the module. From a click or a keybind, for every menu that has a module on the bar. A menu set to come out of the bar floats instead",
                _ => "A menu fades in while growing a little, and shrinks away",
            }.into() }
        }
        ("MenuOpening", "Style effect speed") => {
            let x = num(v, "theme.fxSpeed", 1.0);
            let what = format!("{}'s own effect (how its menus appear and go)", style_name());
            if (x - 1.0).abs() < 1e-9 { format!("{what}. 1 × is normal") } else { format!("{what} takes {} × as long{}", times(x), if x > 1.0 { " (faster)" } else { " (slower)" }) }
        }
        ("Menus", "Hanging from the bar") => if word(v, "menus.hangLook", "same") == "under" { "A darker shade than the bar, as if the menu hung from behind it".into() } else { "The bar's own shade: the bar and the menu read as one piece".into() },
        ("Capture", "File type") => match word(v, "capture.format", "png").as_str() { "png" => "PNG: exact, bigger files", "jpg" => "JPEG: small, slightly blurry text", _ => "WebP: small and sharp" }.into(),
        ("Capture", "Editor") => { let e = word(v, "capture.editor", "builtin"); if e == "builtin" { "Monolith's own: pen, highlighter, arrows, boxes, text, numbered steps, pixelate and crop".into() } else { format!("Opens in {e}") } }
        ("Idle", "When you're away") => if on(v, "idle.enabled", true) { "Lock, dim, turn the screens off and sleep after the times below (playing media and Stay awake hold it off)".into() } else { "Off: nothing happens when you're away (no lock, the screens stay on, no sleep)".into() },
        ("Idle", "Each screen its own lock screen") => if on(v, "lock.perScreen", false) { "Every screen has its own widgets and its own place for the password box (e.g. the clock on one, the password and news on the other)".into() } else { "Off: every screen shows the same lock screen".into() },
        ("Idle", "Password box on") => { let s = word(v, "lock.passwordScreen", ""); if s.is_empty() { "Every screen".into() } else { format!("Only {s}. You can type on any screen: the others show the dots and point you to it") } }
        ("Idle", "Run a command when you're away") => if on(v, "idle.enabled", true) { "After the time you set; the second command runs when you're back (optional)".into() } else { "These run only while When you're away is on".into() },
        ("Night", "Schedule") => match word(v, "nightlight.schedule", "always").as_str() {
            "sun" => if get(v, "weather.location").is_object() { "From sunset to sunrise where you are" } else { "Sunset to sunrise needs your location (General → You & weather)" },
            "custom" => "Between the two times below",
            _ => "All day",
        }.into(),
        ("Search", "Height") => if num(v, "search.height", 0.0) > 0.0 { "The apps' part is always this tall (the whole launcher a little more)".into() } else { "Auto: as tall as the results shown (below), plus the favourites".into() },
        ("Search", "Hide apps from the launcher") => { let n = get(v, "search.hidden").as_array().map_or(0, |a| a.len()); format!("{} hidden now. Pick which apps show in Apps in the launcher, the next tab (or right-click one in the launcher → Hide)", if n == 0 { "No".to_string() } else { n.to_string() }) }
        ("Profiles", "Save these settings as a profile") => format!("Everything: style, bar, dock, widgets, menus, sounds… {}", if on(v, "profiles.withWallpaper", true) { "and the wallpaper" } else { "but not the wallpaper (switching keeps yours)" }),
        ("SysMon", "Clicking the bar's stats") => if on(v, "sysmon.dropdown", true) { "Drops down live graphs and the busiest apps (end one from there)".into() } else { "Opens the control center's Monitor".into() },
        _ => return None,
    })
}

/// the places a city's name found, to pick from (General → Location): what it says, and the place
pub static FOUND: std::sync::Mutex<Vec<(String, Value)>> = std::sync::Mutex::new(Vec::new());
/// asks the Settings window to be drawn again (something it shows arrived from a thread)
pub static REDRAW: std::sync::OnceLock<calloop::channel::Sender<()>> = std::sync::OnceLock::new();
pub fn redraw() { if let Some(tx) = REDRAW.get() { let _ = tx.send(()); } }

/// your picture in a circle (ui/Avatar.qml): the picture, else a person on the accent container
pub fn avatar(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, s: f32) {
    use std::cell::RefCell;
    thread_local! { static PIC: RefCell<(Option<tiny_skia::Pixmap>, Option<std::time::Instant>)> = const { RefCell::new((None, None)) }; }
    let pic = PIC.with(|c| {
        let mut c = c.borrow_mut();
        if c.1.is_none_or(|t| t.elapsed().as_secs() >= 3) { *c = (crate::avatar(), Some(std::time::Instant::now())); }
        c.0.clone()
    });
    let r = d / 2.0 * s;
    let Some(circle) = tiny_skia::PathBuilder::from_circle(cx * s, cy * s, r) else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    match pic {
        Some(pic) => {
            let k = d * s / pic.width() as f32;
            paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, 1.0, tiny_skia::Transform::from_scale(k, k).post_translate(cx * s - r, cy * s - r));
            pm.fill_path(&circle, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
        None => {
            paint.set_color(p.colors.m("primary_container", (60, 70, 90), 1.0));
            pm.fill_path(&circle, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            // (the old shell's icon here came out black whatever the colours: kept as it looked)
            crate::cc::glyph_f(p, pm, "person", cx, cy, d * 0.55, crate::draw::c(0, 0, 0, 255), s, true);
        }
    }
}

// ── Updates & about (About.qml) ──

#[derive(Default, Clone)]
pub struct About {
    /// this PC: os, kernel, cpu, gpu, mem, niri
    pub info: std::collections::HashMap<String, String>,
    asked: bool,
    /// "idle", "checking", "offline"
    pub state: String,
    pub newer: bool, pub new_version: String, pub log: Vec<String>, pub checked: String,
    /// what could be cleaned up: (id, title, what it'd free)
    pub checks: Vec<(String, String, String)>,
    /// Experimental features asked for: the warning's up
    pub asking: bool,
}
pub static ABOUT: std::sync::Mutex<Option<About>> = std::sync::Mutex::new(None);
fn about<R>(f: impl FnOnce(&mut About) -> R) -> R { let mut g = ABOUT.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(About::default)) }
pub fn version() -> String { crate::helper::shell_dir().and_then(|d| std::fs::read_to_string(d.join("../version.txt")).ok()).unwrap_or_default().trim().to_string() }

/// looks for a new version now (the card's button, and once when the page opens)
pub fn about_check() {
    if about(|a| { if a.state == "checking" { true } else { a.state = "checking".into(); false } }) { return; }
    redraw();
    std::thread::spawn(|| {
        let Some(dir) = crate::helper::shell_dir() else { about(|a| a.state = "idle".into()); redraw(); return };
        let out = std::process::Command::new("sh").arg(dir.join("scripts/updates.sh")).arg("check").arg(&dir).output();
        let (text, code) = out.map(|o| (String::from_utf8_lossy(&o.stdout).to_string(), o.status.code().unwrap_or(0))).unwrap_or_default();
        let lines: Vec<String> = text.lines().filter(|l| !l.is_empty()).map(String::from).collect();
        let head: Option<Vec<String>> = lines.first().and_then(|l| l.strip_prefix('@')).map(|h| h.split(' ').map(String::from).collect());
        let now = std::process::Command::new("date").arg("+%H:%M").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        about(|a| {
            a.newer = head.is_some();
            a.new_version = head.as_ref().and_then(|h| h.first().cloned()).unwrap_or_default();
            a.log = if head.is_some() { lines[1..].to_vec() } else { Vec::new() };
            a.checked = now;
            a.state = if code == 2 { "offline".into() } else { "idle".into() };
        });
        redraw();
    });
}
/// what could be cleaned up, asked again (scripts/cleanup.sh status)
pub fn about_clean() {
    std::thread::spawn(|| {
        let Some(dir) = crate::helper::shell_dir() else { return };
        let out = std::process::Command::new("sh").arg(dir.join("scripts/cleanup.sh")).arg("status").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let checks = out.lines().filter(|l| !l.is_empty()).map(|l| { let mut p = l.split('\t'); (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string()) }).collect();
        about(|a| a.checks = checks);
        redraw();
    });
}
/// the page's facts, gathered the first time it's shown
pub fn about_open() {
    if about(|a| std::mem::replace(&mut a.asked, true)) { return; }
    std::thread::spawn(|| {
        let cmd = r#". /etc/os-release; echo "os=$PRETTY_NAME"; echo "kernel=$(uname -r)"; echo "cpu=$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | sed 's/^ *//')"; echo "gpu=$(lspci 2>/dev/null | grep -i -m1 -E 'vga|3d|display' | sed 's/.*: //; s/ (rev.*//')"; echo "mem=$(awk '/MemTotal/{printf "%.0f GB", $2/1048576}' /proc/meminfo)"; echo "niri=$(if [ -n "$HYPRLAND_INSTANCE_SIGNATURE" ]; then hyprctl version 2>/dev/null | head -1 | cut -d' ' -f1-2; else niri --version 2>/dev/null | cut -d' ' -f1-2; fi)""#;
        let out = std::process::Command::new("sh").args(["-c", cmd]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let info = out.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        about(|a| a.info = info);
        redraw();
    });
    about_clean();
    about_check();
}
pub fn about_now() -> About { about(|a| a.clone()) }
pub fn about_ask(on: bool) { about(|a| a.asking = on); }

fn tones(p: &Painter) -> (tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color) {
    let c = &p.colors;
    (c.m("surface_container", (20, 20, 20), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0), c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent)
}
fn fade(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> { crate::prefs::wrap(p, t, px, room, 40) }
/// a button in a part of a page: drawn, its place answered for; its width
fn press(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, label: &str, icon: &str, primary: bool, hit: Hit, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, s: f32) -> f32 {
    let w = crate::prefs::button_w(p, label, icon, s);
    if let Some(pm) = pm {
        let (_, _, highest, text, _, accent) = tones(p);
        let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
        let (fill, ink) = if primary { (accent, on_accent) } else { (highest, text) };
        let k = (st.hover.as_ref() == Some(&hit)) as u8 as f32;
        let dn = (st.pressed.as_ref() == Some(&hit)) as u8 as f32;
        crate::prefs::button(p, pm, x, mid, w, label, icon, fill, ink, k, dn, s);
    }
    hits.push((x, mid - 20.0, w, 40.0, hit));
    w
}

// ── Dark mode, font & icons (Appearance.qml) ──

/// a row with a + after its control (a font from files, an icon pack or a cursor theme from a folder): what it does
pub fn plus(page: &str, title: &str) -> Option<&'static str> {
    match (page, title) { ("Appearance", "Font") => Some("look.addfonts"), ("Appearance", "Cursor") => Some("look.addcursors"), _ => None }
}

#[derive(Default, Clone)]
pub struct Themes {
    asked: bool,
    /// icon packs and cursor themes: (name, title, sample pictures)
    pub icons: Vec<(String, String, Vec<String>)>,
    pub cursors: Vec<(String, String, Vec<String>)>,
    pub icon_theme: String,
    pub cursor_theme: String,
}
pub static THEMES: std::sync::Mutex<Option<Themes>> = std::sync::Mutex::new(None);
fn themes<R>(f: impl FnOnce(&mut Themes) -> R) -> R { let mut g = THEMES.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Themes::default)) }
pub fn themes_now() -> Themes { themes(|t| t.clone()) }
/// the packs and themes looked for again (`kind`: "icons", "cursors", or both)
pub fn themes_load(kind: &'static str) {
    std::thread::spawn(move || {
        let Some(dir) = crate::helper::shell_dir() else { return };
        let list = |what: &str| -> Vec<(String, String, Vec<String>)> {
            let out = std::process::Command::new("python3").arg(dir.join("scripts/themes.py")).arg(what).output().map(|o| o.stdout).unwrap_or_default();
            let v: Value = serde_json::from_slice(&out).unwrap_or_default();
            v.as_array().into_iter().flatten().map(|t| (t["name"].as_str().unwrap_or("").to_string(), t["title"].as_str().unwrap_or("").to_string(), t["samples"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect())).collect()
        };
        if kind != "cursors" {
            let now = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "icon-theme"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().replace('\'', "")).unwrap_or_default();
            let l = list("icons");
            themes(|t| { t.icons = l; t.icon_theme = now; });
            redraw();
        }
        if kind != "icons" {
            let l = list("cursors");
            // (the theme in use: Hyprland's, or niri's config)
            let now = if crate::hypr::here() {
                std::process::Command::new("sh").arg(dir.join("scripts/hypr_cursor.sh")).arg("read").output().map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default()
            } else {
                crate::prefs::niri_read(&["cursor|xcursor-theme".to_string()]).get("cursor|xcursor-theme").and_then(|v| v.as_str().map(|t| t.trim_matches('"').to_string())).unwrap_or_default()
            };
            themes(|t| { t.cursors = l; if !now.is_empty() { t.cursor_theme = now; } });
            redraw();
        }
    });
}
/// a folder picked and added as an icon pack or a cursor theme (scripts/themes.py add), or font
/// files copied into your fonts; said in a notification, as the page did
pub fn themes_add(kind: &'static str) {
    std::thread::spawn(move || {
        let home = std::env::var("HOME").unwrap_or_default();
        let say = |icon: &str, title: &str, body: &str| { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", icon, title, body]).spawn(); };
        if kind == "fonts" {
            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--multiple", "--separator=\n", "--title=Pick font files (.ttf, .otf)", &format!("--filename={home}/Downloads/"), "--file-filter=Fonts | *.ttf *.otf *.ttc *.TTF *.OTF *.TTC"]).output() else { return };
            let files: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if files.is_empty() { return; }
            let dir = format!("{}/fonts/monolith-added", std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{home}/.local/share")));
            let _ = std::fs::create_dir_all(&dir);
            let n = files.iter().filter(|f| std::path::Path::new(f).file_name().is_some_and(|b| std::fs::copy(f, std::path::Path::new(&dir).join(b)).is_ok())).count();
            let _ = std::process::Command::new("fc-cache").args(["-f", &dir]).status();
            say("preferences-desktop-font", &if n == 1 { "Added a font".to_string() } else { format!("Added {n} fonts") }, if n > 0 { "Pick it in Settings → Appearance → Font" } else { "Nothing could be copied" });
            return;
        }
        let what = if kind == "icons" { "icon pack" } else { "cursor theme" };
        let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--directory", &format!("--title=Pick {} folder", if kind == "icons" { "an icon pack's" } else { "a cursor theme's" }), &format!("--filename={home}/Downloads/")]).output() else { return };
        let d = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if d.is_empty() { return; }
        let Some(dir) = crate::helper::shell_dir() else { return };
        let out = std::process::Command::new("python3").arg(dir.join("scripts/themes.py")).args(["add", kind, &d]).output().map(|o| o.stdout).unwrap_or_default();
        let Ok(r) = serde_json::from_slice::<Value>(&out) else { return };
        if let Some(e) = r["error"].as_str() { say("dialog-warning", &format!("Couldn't add that {what}"), e); return; }
        let added: Vec<&str> = r["added"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
        if added.is_empty() { return; }
        say(if kind == "icons" { "preferences-desktop-icons" } else { "input-mouse" }, &if added.len() == 1 { format!("Added {}", added[0]) } else { format!("Added {} {what}s", added.len()) },
            &format!("{} in Settings → Appearance now: pick {} to use it", if added.len() == 1 { "It's" } else { "They're" }, if added.len() == 1 { "it" } else { "one" }));
        themes_load(kind);
    });
}
pub fn themes_set(icon: Option<&str>, cursor: Option<&str>) { themes(|t| { if let Some(i) = icon { t.icon_theme = i.to_string(); } if let Some(c) = cursor { t.cursor_theme = c.to_string(); } }); }
fn themes_open() { if !themes(|t| std::mem::replace(&mut t.asked, true)) { themes_load("both"); } }

/// a sample picture at `px` (kept once drawn)
fn sample(path: &str, px: u32) -> Option<tiny_skia::Pixmap> {
    use std::cell::RefCell;
    thread_local! { static PICS: RefCell<std::collections::HashMap<(String, u32), Option<tiny_skia::Pixmap>>> = RefCell::new(std::collections::HashMap::new()); }
    PICS.with(|c| c.borrow_mut().entry((path.to_string(), px)).or_insert_with(|| crate::icons::file(&std::path::PathBuf::from(path), px)).clone())
}

/// icon packs or cursor themes as cards, two across (Appearance.qml's ThemeCard): its height
fn theme_cards(p: &mut Painter, pm: Option<&mut PixmapMut>, cursors: bool, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    themes_open();
    let t = themes_now();
    let (list, cur) = if cursors { (&t.cursors, t.cursor_theme.as_str()) } else { (&t.icons, t.icon_theme.as_str()) };
    let mut pm = pm;
    if list.is_empty() {
        if cursors { return 0.0; }
        if let Some(pm) = pm { let sub = tones(p).4; p.text_k(pm, "Looking for icon packs…", (x + 6.0) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let (container, high, _, text, _, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let cw = (w - 8.0) / 2.0;
    let isz = if cursors { 32.0 } else { 30.0 };
    for (i, (name, title, samples)) in list.iter().enumerate() {
        let (cx, cy) = (x + (i % 2) as f32 * (cw + 8.0), y + (i / 2) as f32 * 104.0);
        let on = name == cur;
        let hit = Hit::Set(if cursors { "look:cursor" } else { "look:icons" }, crate::prefs::intern(name));
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let fill = if on { acc_box } else if hov { tones(p).2 } else { high };
            crate::prefs::boxed(pm, cx, cy, cw, 96.0, 14.0, fill, if on { 2.0 } else { 0.0 }, accent, s);
            p.text_k(pm, title, (cx + 14.0) * s, (cy + 10.0 + 8.5) * s, 13.0 * s, text, 5);
            if on { crate::cc::glyph_f(p, pm, "check_circle", cx + cw - 14.0 - 16.0 + 9.0, cy + 9.0 + 9.0, 18.0, accent, s, true); }
            // (cursors on a light grey, so a dark and a light one both show)
            let tile = if cursors { let (h, g) = (high, (0xa4 as f32 / 255.0, 0xa4 as f32 / 255.0, 0xac as f32 / 255.0)); tiny_skia::Color::from_rgba(h.red() + (g.2 - h.red()) * 0.6, h.green() + (g.1 - h.green()) * 0.6, h.blue() + (g.0 - h.blue()) * 0.6, 1.0).unwrap_or(h) } else { container };
            Painter::pill(pm, (cx + 10.0) * s, (cy + 36.0) * s, (cw - 20.0) * s, 50.0 * s, 12.0 * s, tile);
            let n = samples.len() as f32;
            let row_w = n * isz + (n - 1.0).max(0.0) * 10.0;
            let px = (isz * s).round() as u32;
            for (k, f) in samples.iter().enumerate() {
                if let Some(pic) = sample(f, px.max(1)) {
                    let ix = ((cx + (cw - row_w) / 2.0 + k as f32 * (isz + 10.0)) * s).round() as i32;
                    let iy = ((cy + 36.0 + (50.0 - isz) / 2.0) * s).round() as i32;
                    pm.draw_pixmap(ix, iy, pic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                }
            }
        }
        hits.push((cx, cy, cw, 96.0, hit));
    }
    list.len().div_ceil(2) as f32 * 104.0 - 8.0
}

/// a part of a page drawn by itself: its height (drawn too when there's a picture to draw on)
pub fn part(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, x: f32, y: f32, _w: f32, s: f32, _st: &mut Prefs, _hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> Option<f32> {
    // a few words in small type over a group (a muted Label, 6 in and 8 down)
    if let Some(t) = kind.strip_prefix("small:") {
        if let Some(pm) = pm { let c = p.colors.m("on_surface_variant", (160, 160, 160), 1.0); p.text_k(pm, t, (x + 6.0) * s, (y + 16.0) * s, 11.0 * s, c, 0); }
        return Some(24.0);
    }
    // a group's title in big type (a Label with Theme.sizeTitle, strong)
    if let Some(t) = kind.strip_prefix("title:") {
        if let Some(pm) = pm { let c = p.colors.text; p.text_k(pm, t, (x + 4.0) * s, (y + 12.0) * s, 17.0 * s, c, 5); }
        return Some(24.0);
    }
    let (x, y, w) = (x, y, _w);
    let (st, hits) = (_st, _hits);
    match kind {
        // the font as it looks: its name, a line in big type, a line of the things a shell shows
        "look:fontpreview" => {
            if let Some(pm) = pm {
                let (container, _, _, text, sub, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, 104.0, 16.0, container, ow, oc, s);
                let fam = get(&st.v, "theme.font").as_str().filter(|f| !f.is_empty()).map(String::from).or_else(|| crate::draw::style_value("font").as_str().map(String::from)).unwrap_or_else(|| "JetBrains Mono".into());
                p.text_k(pm, &format!("Preview: {fam}"), (x + 18.0) * s, (y + 21.0) * s, 11.0 * s, sub, 0);
                p.text_k(pm, "The quick brown fox jumps over the lazy dog", (x + 18.0) * s, (y + 50.0) * s, 26.0 * s, text, 0);
                p.text_k(pm, "Settings  ·  21:47  ·  Wi-Fi on  ·  0123456789  ·  Àéîõü", (x + 18.0) * s, (y + 81.0) * s, 15.0 * s, sub, 0);
            }
            return Some(104.0);
        }
        "look:icons" => return Some(theme_cards(p, pm, false, x, y, w, s, st, hits)),
        "look:cursors" => return Some(theme_cards(p, pm, true, x, y, w, s, st, hits)),
        // this PC: what it is, line by line (a Card, 214 high)
        "about:pc" => {
            about_open();
            if let Some(pm) = pm {
                let (container, _, _, text, sub, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, 214.0, 20.0, container, ow, oc, s);
                let pad = 14.0;
                crate::cc::glyph_f(p, pm, "computer", x + pad + 8.5, y + pad - 2.0 + 11.0, 17.0, accent, s, true);
                p.text_k(pm, "This PC", (x + pad + 17.0 + 7.0) * s, (y + pad - 2.0 + 11.0) * s, 12.0 * s, text, 5);
                let a = about_now();
                for (i, (label, key)) in [("System", "os"), ("Kernel", "kernel"), ("CPU", "cpu"), ("GPU", "gpu"), ("Memory", "mem"), ("Compositor", "niri"), ("Shell", "shell")].iter().enumerate() {
                    let ly = y + pad - 2.0 + 18.0 + 10.0 + i as f32 * 22.0 + 11.0;
                    p.text_k(pm, label, (x + pad) * s, ly * s, 12.0 * s, sub, 0);
                    let val = if *key == "shell" { format!("Monolith {} (native)", version()) } else { a.info.get(*key).cloned().unwrap_or_else(|| "…".into()) };
                    let mut val = val;
                    let room = (w - 2.0 * pad - 140.0) * s;
                    if p.width(&val, 12.0 * s) > room { while !val.is_empty() && p.width(&format!("{val}…"), 12.0 * s) > room { val.pop(); } val.push('…'); }
                    p.text_k(pm, &val, (x + pad + 140.0) * s, ly * s, 12.0 * s, text, 0);
                }
            }
            return Some(214.0);
        }
        // the version: up to date or a new one, with what's new and the buttons
        "about:update" => {
            let a = about_now();
            let (_, high, highest, text, _, accent) = tones(p);
            let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
            let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
            let ink = text;
            let mine = version();
            let log_h = if a.newer && !a.log.is_empty() {
                let mut h = 20.0 + 16.0 + 6.0;
                for l in &a.log { h += wrap(p, l, 11.0 * s, (w - 36.0 - 20.0 - 14.0) * s).len() as f32 * 15.0 + 6.0; }
                (h - 6.0f32).min(220.0)
            } else { 0.0 };
            let total = 36.0 + 52.0 + if log_h > 0.0 { 12.0 + log_h } else { 0.0 };
            // (the buttons: from the right)
            let check_label = if a.state == "checking" { "Checking…" } else if a.newer { "Check again" } else { "Check for updates" };
            let bw2 = if a.newer { crate::prefs::button_w(p, "Update now", "download", s) + 14.0 } else { 0.0 };
            let bw1 = crate::prefs::button_w(p, check_label, "refresh", s);
            let mid = y + 18.0 + 26.0;
            let bx1 = x + w - 18.0 - bw2 - bw1;
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 18.0, if a.newer { acc_box } else { high }, ow, oc, s);
                Painter::pill(pm, (x + 18.0) * s, (y + 18.0) * s, 52.0 * s, 52.0 * s, 10.0 * s, if a.newer { accent } else { highest });
                let icon = if a.state == "checking" { "progress_activity" } else if a.newer { "upgrade" } else if a.state == "offline" { "cloud_off" } else { "verified" };
                crate::cc::glyph_f(p, pm, icon, x + 18.0 + 26.0, y + 18.0 + 26.0, 28.0, if a.newer { on_accent } else { accent }, s, true);
                let head = if a.state == "checking" { "Looking for updates…".to_string() }
                    else if a.newer { format!("A new version is here{}", if !a.new_version.is_empty() && !["new", "git", mine.as_str()].contains(&a.new_version.as_str()) { format!(": {}", a.new_version) } else { String::new() }) }
                    else if a.state == "offline" { "Couldn't reach GitHub".to_string() } else { "Monolith is up to date".to_string() };
                let mut sub_t = format!("You have {}", if mine.is_empty() { "?" } else { &mine });
                if a.newer && !a.log.is_empty() { sub_t += &format!("  ·  {} {} since", a.log.len(), if a.log.len() == 1 { "change" } else { "changes" }); }
                if !a.checked.is_empty() { sub_t += &format!("  ·  checked {}", a.checked); }
                if a.state == "offline" { sub_t += "  ·  check your connection"; }
                let tx = x + 18.0 + 52.0 + 14.0;
                p.text_k(pm, &head, tx * s, (mid - 10.0) * s, 19.0 * s, ink, 3);
                p.text_k(pm, &sub_t, tx * s, (mid + 13.0) * s, 12.0 * s, fade(ink, 0.75), 0);
                if log_h > 0.0 {
                    let (bx, by, bw) = (x + 18.0, y + 18.0 + 52.0 + 12.0, w - 36.0);
                    Painter::pill(pm, bx * s, by * s, bw * s, log_h * s, 16.0 * s, fade(p.colors.frame(), 0.55));
                    p.text_k(pm, "What's new", (bx + 10.0) * s, (by + 10.0 + 7.0) * s, 11.0 * s, ink, 5);
                    let mut ly = by + 10.0 + 16.0 + 6.0;
                    'all: for l in a.log.iter().rev() {
                        let lines = wrap(p, l, 11.0 * s, (bw - 20.0 - 14.0) * s);
                        if ly + 15.0 > by + log_h - 6.0 { break 'all; }
                        Painter::pill(pm, (bx + 10.0) * s, (ly + 5.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, accent);
                        for t in &lines {
                            if ly + 15.0 > by + log_h - 6.0 { break 'all; }
                            p.text_k(pm, t, (bx + 10.0 + 14.0) * s, (ly + 7.5) * s, 11.0 * s, ink, 0);
                            ly += 15.0;
                        }
                        ly += 6.0;
                    }
                }
            }
            press(p, pm.as_deref_mut(), bx1, mid, check_label, "refresh", false, Hit::Set("about:do", "check"), st, hits, s);
            if a.newer { press(p, pm.as_deref_mut(), x + w - 18.0 - bw2 + 14.0, mid, "Update now", "download", true, Hit::Set("about:do", "update"), st, hits, s); }
            return Some(total);
        }
        // Experimental features asked for: what to expect, before they're on
        "about:exp" => {
            if !about_now().asking || on(&st.v, "experimental.enabled", false) { return Some(0.0); }
            let body = "Experimental features are still being worked on. Some parts may not work, may look unfinished, or may change or go away in an update. If something goes wrong, turning them off here puts everything back.";
            let lines = wrap(p, body, 12.0 * s, (w - 32.0) * s);
            let total = 32.0 + 20.0 + 12.0 + lines.len() as f32 * 16.0 + 12.0 + 40.0;
            let warn = crate::draw::c(0xe8, 0xa3, 0x3d, 255);
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (_, _, _, text, sub, _) = tones(p);
                crate::prefs::boxed(pm, x, y, w, total, 22.0, fade(warn, 0.12), 1.0, fade(warn, 0.5), s);
                crate::cc::glyph_f(p, pm, "warning", x + 16.0 + 10.0, y + 16.0 + 10.0, 20.0, warn, s, true);
                p.text_k(pm, "Expect bugs and unfinished things", (x + 16.0 + 30.0) * s, (y + 16.0 + 10.0) * s, 13.0 * s, text, 5);
                for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + 16.0) * s, (y + 16.0 + 20.0 + 12.0 + 8.0 + i as f32 * 16.0) * s, 12.0 * s, sub, 0); }
            }
            let mid = y + total - 16.0 - 20.0;
            let bw = press(p, pm.as_deref_mut(), x + 16.0, mid, "Turn on anyway", "science", true, Hit::Set("about:do", "exp-on"), st, hits, s);
            press(p, pm.as_deref_mut(), x + 16.0 + bw + 8.0, mid, "Cancel", "", false, Hit::Set("about:do", "exp-cancel"), st, hits, s);
            return Some(total);
        }
        // what could be cleaned up, looked at again
        "about:recheck" => {
            press(p, pm, x, y + 20.0, "Check again", "refresh", false, Hit::Set("about:do", "clean-check"), st, hits, s);
            return Some(40.0);
        }
        _ => {}
    }
    let (_w, _st, _hits) = (w, st, hits);
    // the places a city's name found, each a row to press (General.qml's Repeater)
    if kind == "found" {
        let list = FOUND.lock().map(|l| l.clone()).unwrap_or_default();
        if list.is_empty() { return Some(0.0); }
        let mut pm = pm;
        let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
        let highest = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        let (accent, text) = (p.colors.accent, p.colors.text);
        for (i, (label, _)) in list.iter().enumerate() {
            let yy = y + i as f32 * 52.0;
            let hit = Hit::Set("weather:pick", crate::prefs::intern(&i.to_string()));
            if let Some(pm) = pm.as_deref_mut() {
                let hov = _st.hover.as_ref() == Some(&hit);
                Painter::pill(pm, x * s, yy * s, _w * s, 44.0 * s, 10.0 * s, if hov { highest } else { high });
                crate::cc::glyph_f(p, pm, "pin_drop", x + 16.0 + 9.0, yy + 22.0, 18.0, accent, s, false);
                p.text_k(pm, label, (x + 16.0 + 18.0 + 10.0) * s, (yy + 22.0) * s, 13.0 * s, text, 0);
            }
            _hits.push((x, yy, _w, 44.0, hit));
        }
        return Some(list.len() as f32 * 52.0 - 8.0);
    }
    None
}
