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

/// a part of a page drawn by itself: its height (drawn too when there's a picture to draw on)
pub fn part(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, x: f32, y: f32, _w: f32, s: f32, _st: &mut Prefs, _hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> Option<f32> {
    // a group's title in big type (a Label with Theme.sizeTitle, strong)
    if let Some(t) = kind.strip_prefix("title:") {
        if let Some(pm) = pm { let c = p.colors.text; p.text_k(pm, t, (x + 4.0) * s, (y + 12.0) * s, 17.0 * s, c, 5); }
        return Some(24.0);
    }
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
