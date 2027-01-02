//! What the Settings pages have beyond plain rows, as the Quickshell shell's pages had it
//! (hub/settings/*.qml): descriptions that say how things are now, and the parts of a page drawn by
//! themselves (a title, a card of facts…). The rows' order is prefs_order.rs; the Bar page's own
//! parts are barpage.rs.

use serde_json::Value;
use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::prefs::{get, Hit, Prefs};

/// what holds the idle times off now: 1 Stay awake, 2 something playing, 0 nothing (setup_idle)
pub static HELD_OFF: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// what the place lookup last said ("Looking…", "Nothing found"), shown after the place
pub static PLACE_SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// your location shown (a place just picked, or Show pressed): since when. Hidden again after three
/// seconds, and at once when the page is left; a redraw never starts it again
static PLACE_SHOWN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const PLACE_SHOWN_FOR: std::time::Duration = std::time::Duration::from_secs(3);
pub fn place_reveal() {
    if let Ok(mut s) = PLACE_SHOWN.lock() { *s = Some(std::time::Instant::now()); }
    // (hidden again when the time's up, without waiting for something else to redraw)
    std::thread::spawn(|| { std::thread::sleep(PLACE_SHOWN_FOR + std::time::Duration::from_millis(50)); redraw(); });
}
pub fn place_hide() { if let Ok(mut s) = PLACE_SHOWN.lock() { *s = None; } }
/// (never while presenting: a recording keeps what was on the screen for a moment)
fn place_shown() -> bool { !crate::notify::presenting() && PLACE_SHOWN.lock().ok().and_then(|s| *s).is_some_and(|t| t.elapsed() < PLACE_SHOWN_FOR) }
/// the Pokes preset's sprite tool (`monolith pokes tool`): None till looked at, "" none
static POKES_TOOL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
pub fn pokes_look() {
    std::thread::spawn(|| {
        let t = std::process::Command::new("monolith").args(["pokes", "tool"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        if let Ok(mut s) = POKES_TOOL.lock() { *s = Some(if t == "none" { String::new() } else { t.rsplit('/').next().unwrap_or("").to_string() }); }
        redraw();
    });
}
fn pokes_tool() -> Option<String> {
    let now = POKES_TOOL.lock().ok().and_then(|s| s.clone());
    if now.is_none() { if let Ok(mut s) = POKES_TOOL.lock() { *s = Some("…".into()); } pokes_look(); }
    now.filter(|t| t != "…")
}
/// no sprite tool yet: the Get button shows
pub fn pokes_missing(_: &Value) -> bool { pokes_tool().is_some_and(|t| t.is_empty()) }
/// a location set (the Show button is there only then)
pub fn place_set(v: &Value) -> bool { get(v, "weather.location").is_object() }

fn num(v: &Value, k: &str, d: f64) -> f64 { get(v, k).as_f64().unwrap_or(d) }
fn word(v: &Value, k: &str, d: &str) -> String { get(v, k).as_str().unwrap_or(d).to_string() }
fn on(v: &Value, k: &str, d: bool) -> bool { get(v, k).as_bool().unwrap_or(d) }
fn times(v: f64) -> String { let x = (100.0 / v).round() / 100.0; if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x}") } }

/// the style in use: its name, whether it's Liquid glass, whether it has an effect of its own
/// the style these settings name (and its set of colours): said at once when another's picked, the
/// shell's own answer comes a moment later
fn style_said(v: &Value) -> String {
    let id = word(v, "theme.style", "material");
    let list = style_list();
    let Some(st) = list.iter().find(|x| x["id"].as_str() == Some(id.as_str())) else { return style_name() };
    let name = st["name"].as_str().unwrap_or("Material");
    let set = word(v, "theme.cyber.colours", "hud");
    match st["schemes"].as_array().and_then(|s| s.iter().find(|x| x["id"].as_str() == Some(set.as_str()))).and_then(|x| x["name"].as_str()) {
        Some(n) => format!("{name}, {}", crate::i18n::tr(n)),
        None => name.to_string(),
    }
}
fn style_name() -> String { crate::draw::style_value("name").as_str().unwrap_or("Material").to_string() }
fn liquid() -> bool { crate::draw::style_value("id").as_str() == Some("liquid") }
fn cyber() -> bool { !crate::draw::look().fx.is_empty() }

/// the first sound player there is (as scripts/play.sh picks)
fn which_player() -> &'static str {
    static P: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    P.get_or_init(|| crate::makepal::shell_dir().and_then(|d| std::process::Command::new("sh").arg(d.join("scripts/play.sh")).arg("which").output().ok())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).map(|s| &*Box::leak(s.into_boxed_str())).unwrap_or("nothing"))
}

/// a row's icon when it follows what's picked (else the row's own)
pub fn icon(page: &str, title: &str, v: &Value) -> Option<&'static str> {
    match (page, title) {
        ("Notifications", "Thrown away") => Some(match word(v, "notifications.throw", "theme").as_str() { "fall" => "sports_baseball", "slide" => "swipe_right", "rip" => "content_cut", _ => "auto_awesome" }),
        ("Menus", "Menus come out of the bar") => Some(if bar_edge(v) == "bottom" { "vertical_align_top" } else { "vertical_align_bottom" }),
        _ => None,
    }
}

/// a row's description from what it's set to now (rows whose value isn't in the settings file)
pub fn desc_of(key: &str, val: &Value) -> Option<String> {
    match key {
        "border:active:mode" | "border:inactive:mode" => Some(if val.as_str() == Some("fade") { "Fades from one colour to the other" } else { "One colour" }.into()),
        "anim:preset" => Some(match val.as_str().unwrap_or("") { "monolith" => "Monolith's: quick and calm", "snappy" => "Snappy: short and fast", "smooth" => "Smooth: slower and gliding", "bouncy" => "Bouncy: things overshoot a little and settle", "niri" => return Some(crate::i18n::trf("{}'s own defaults", &[&crate::prefs::wm_name().unwrap_or("niri")])), _ => "Yours: changed one by one below" }.into()),
        _ => None,
    }
}

/// a row's description when it says how things are now (else the row's own words)
pub fn desc(page: &str, title: &str, v: &Value) -> Option<String> {
    let transparent = liquid() || on(v, "theme.transparency", true);
    Some(match (page, title) {
        ("General", "Location") => {
            let l = get(v, "weather.location");
            let place = if !l.is_object() { "Not set: no weather yet".to_string() }
                else if !place_shown() { crate::i18n::tr(if crate::notify::presenting() { "Set, and hidden while you're presenting" } else { "Set, and hidden: Show below shows it for 3 seconds" }).to_string() }
                else { format!("{}  ·  {:.2}, {:.2}", l["city"].as_str().filter(|c| !c.is_empty()).unwrap_or("Set"), l["latitude"].as_f64().unwrap_or(0.0), l["longitude"].as_f64().unwrap_or(0.0)) };
            let said = PLACE_SAID.lock().map(|s| s.clone()).unwrap_or_default();
            if said.is_empty() { place } else { format!("{place}   ·   {said}") }
        }
        ("Terminal", "No blur here") => (if crate::umbriel::bedrock() { "Bedrock can blur behind it once you've logged out and in again" } else if crate::hypr::here() { "Hyprland blurs behind see-through windows by itself" } else { "This desktop can't blur what's behind a window" }).into(),
        ("Fastfetch", "Deleted presets") => crate::i18n::trf("Monolith's own that you deleted: {}", &[&ff(|f| f.gone.join(", "))]),
        ("Fastfetch", "Pokes") => match pokes_tool() {
            None => "The Pokes preset: a Pokémon beside your system info. Looking for a sprite tool…".into(),
            Some(t) if t.is_empty() => "The Pokes preset: a Pokémon beside your system info. It needs a sprite tool (pokemon-colorscripts, krabby or pokeget): till then it shows your distro's logo".into(),
            Some(t) => crate::i18n::trf("The Pokes preset: a Pokémon beside your system info, drawn by {}. Use it on its card above", &[&t]),
        },
        // (the country said only while the place itself is, or when you picked it)
        ("General", "Public holidays") => match word(v, "calendar.holidays", "auto").as_str() {
            "off" => "The calendars don't mark them".into(),
            "auto" if !place_set(v) => "Marked in the calendars once Location above is set. Or pick a country".into(),
            "auto" => match crate::holidays::country(v) {
                Some(cc) if place_shown() => crate::i18n::trf("Marked in the calendars: {}", &[&crate::i18n::tr(crate::holidays::name(cc))]),
                Some(_) => "Marked in the calendars: those of the country the weather is in".into(),
                None => "Not known for the country the weather is in: pick one to mark its own".into(),
            },
            cc => crate::i18n::trf("Marked in the calendars: {}", &[&crate::i18n::tr(crate::holidays::name(cc))]),
        },
        ("General", "Internet lookups") => if crate::net::off() { "Off: Monolith itself asks the internet nothing: no weather, city, lyrics, covers, GitHub, wallpaper sites, update checks, translation or downloads. Your browser and apps, and updates you start yourself, aren't touched".into() }
            else { "The weather, your city, lyrics, covers, GitHub, wallpaper sites, update checks, translation and downloads. Off: none of them, for privacy: Monolith itself then asks the internet nothing".into() },
        ("General", "Weather refresh" | "Lyrics from the internet") | ("About", "Check automatically") if crate::net::off() => "Not now: Internet lookups are off (Settings → General)".into(),
        ("General", "Weather refresh") => { let n = num(v, "weather.interval", 20.0).round().clamp(1.0, 60.0) as i64; crate::i18n::trf("How often it looks again: every {} {}", &[&(n), &(if n == 1 { "minute" } else { "minutes" })]) }
        ("About", "Check automatically") => { let n = num(v, "updates.interval", 60.0).round().clamp(1.0, 60.0) as i64; crate::i18n::trf("In the background, every {} {}", &[&(n), &(if n == 1 { "minute" } else { "minutes" })]) }
        ("About", "Experimental features") => if on(v, "experimental.enabled", false) { "On: Desktop mode is in Settings → Desktop. Turning this off turns Desktop mode off too".into() } else { "Things still being made, like Desktop mode (a taskbar, a start menu and floating windows)".into() },
        ("Appearance", "Font") => crate::i18n::trf("Used everywhere in the shell{}. + adds fonts from files", &[&(if word(v, "theme.font", "").is_empty() { format!(" ({})", crate::i18n::trf("the style's own, {}", &[&crate::draw::style_value("font").as_str().unwrap_or("JetBrains Mono")])) } else { String::new() })]),
        ("Appearance", "Icons") => { let now = themes_now().icon_theme; crate::i18n::trf("The icon pack apps and the shell use{}. The shell restarts for a moment to load a new one. + adds one from a folder", &[&(if now.is_empty() { String::new() } else { format!(" ({})", crate::i18n::trf("now {}", &[&now])) })]) }
        ("Appearance", "Cursor") => { let now = themes_now().cursor_theme; crate::i18n::trf("Theme and size, for {} and apps{}. + adds one from a folder", &[&crate::prefs::wm_name().unwrap_or("niri"), &(if now.is_empty() { String::new() } else { format!(" ({})", crate::i18n::trf("now {}", &[&now])) })]) }
        ("Animations", "Speed") => { let x = num(v, "theme.animSpeed", 1.0); if (x - 1.0).abs() < 1e-9 { "1 × is normal. Higher is faster, lower is slower".into() } else { crate::i18n::trf("Animations take {} × as long as normal ({})", &[&(times(x)), &(if x > 1.0 { "faster" } else { "slower" })]) } }
        ("Wallpaper", "Pick a wallpaper") => crate::i18n::trf("{} pictures and videos, for every screen", &[&crate::wallpick::list().len()]),
        ("Styles", "Edit colours") => {
            let Some((key, _, _)) = edit_theme(v) else { return None };
            let n = v["theme"]["overrides"][&key].as_object().map_or(0, |o| o.len());
            let adj = ["hue", "saturation", "brightness", "contrast"].iter().any(|a| adjust_of(v, &key, a) != 0.0);
            let pal = palette_name(v);
            let wall = key.starts_with("wallpaper:");
            let name = if wall { crate::i18n::tr("your wallpaper's colours").to_string() } else if pal == "style" { crate::i18n::trf("{}'s colours", &[&style_name()]) } else { crate::i18n::trf("the {} theme", &[&pal]) };
            // (whole sentences, so each language has its own order of words)
            let what = match (adj, n) {
                (false, 0) => crate::i18n::trf("Change {}: its hue, saturation, brightness and contrast, or any single colour", &[&(name)]),
                (true, 0) => crate::i18n::trf("The whole theme adjusted in {}", &[&name]),
                (false, 1) => crate::i18n::trf("1 colour changed in {}", &[&name]),
                (false, n) => crate::i18n::trf("{} colours changed in {}", &[&n, &name]),
                (true, 1) => crate::i18n::trf("The whole theme adjusted and 1 colour changed in {}", &[&name]),
                (true, n) => crate::i18n::trf("The whole theme adjusted and {} colours changed in {}", &[&n, &name]),
            };
            // (the wallpaper's are made again for each new wallpaper: your changes go over them each time)
            if wall { return Some(format!("{what}. {}", crate::i18n::tr("They're made again for each new wallpaper, with your changes laid over them. Dark and light keep their own colours"))); }
            format!("{what}. {}", crate::i18n::tr("Each theme keeps its own changes"))
        }
        ("Styles", "The shell's look") => crate::i18n::trf("Shapes, outlines, shadows and type, with colours to match. Now {}. You can still pick other colours below", &[&style_said(v)]),
        ("Styles", "Where the colours come from") => {
            let pal = palette_name(v);
            let now = match pal.as_str() { "wallpaper" => "your wallpaper".to_string(), "style" => crate::i18n::trf("the {} style", &[&style_name()]), x => crate::i18n::trf("the {} theme", &[&x]) };
            crate::i18n::trf("Now: {}. A colour theme below works with any style", &[&(now)])
        }
        ("Effects", "Transparency") => if liquid() { "Liquid glass is glass: it's always see-through".into() } else if transparent { "The bar, menus, dock and pop-ups are see-through. Off: plain, solid panels".into() } else { "Off: the bar, menus, dock and pop-ups are plain and solid, with no blur".into() },
        ("Effects", "Blur behind panels") => if liquid() { "Off with Liquid glass: it's glass already, and bends and frosts what's behind it by itself".into() }
            else if num(v, "theme.panelOpacity", 1.0) > 0.95 { "Blurs what's behind see-through panels, with any style. Turning it on also sets the opacity to 75 %, or there'd be nothing to see".into() }
            else { "Blurs what's behind the bar, menus, dock and pop-ups, so text on them stays readable".into() },
        ("Effects", "Material") => if liquid() { "Liquid glass is a material of its own".into() } else {
            let own = crate::draw::style_value("material").as_str().map(|m| match m { "concrete" => "concrete", "paper" => "paper", "steel" => "brushed steel", x => x }.to_string()).filter(|m| !m.is_empty());
            crate::i18n::trf("What the bar, menus and dock are made of{}", &[&(own.map(|m| format!(" ({})", crate::i18n::trf("{}'s own: {}", &[&style_name(), &m]))).unwrap_or_default())])
        },
        ("Effects", "Shadows") => if crate::draw::look().hard_shadow > 0.0 { "Your style draws its own hard shadow, in the colour picked here; the rest changes the soft one other styles use".into() } else { "The soft shadow under the bar, menus, the dock, pop-ups and cards".into() },
        ("Fastfetch", "Fastfetch's own colours") => if on(v, "fastfetch.defaultColors", false) { "On: the greeting keeps fastfetch's normal colours (your distribution's logo colours), not the shell's".into() } else { "Off: the greeting takes the shell's colours. On: it keeps fastfetch's normal ones".into() },
        ("MenuOpening", "Opening speed") | ("MenuOpening", "Closing speed") => {
            let (k, what) = if title == "Opening speed" { ("theme.menuInSpeed", "A menu opening takes {} × as long as normal ({})") } else { ("theme.menuOutSpeed", "A menu closing takes {} × as long as normal ({})") };
            let x = num(v, k, 1.0);
            if (x - 1.0).abs() < 1e-9 { "1 × is normal. Higher is faster, lower is slower".into() } else { crate::i18n::trf(what, &[&times(x), &(if x > 1.0 { "faster" } else { "slower" })]) }
        }
        ("MenuOpening", "How menus open") => {
            let a = word(v, "theme.menuAnim", "zoom");
            if cyber() && a != "dynamic" { crate::i18n::trf("{} opens menus its own way. Dynamic replaces that for menus opened from the bar", &[&style_name()]) } else { match a.as_str() {
                "pop" => "A menu springs up from smaller, overshooting a touch, and shrinks back down",
                "slide" => "A menu rises into place, and sinks away",
                "drop" => "A menu comes down into place, and lifts away",
                "fade" => "A menu just fades in, and out",
                "unfold" => "A menu opens out of a thin bright line through its middle, and folds back into it",
                "dynamic" => "A menu grows out of its module on the bar on a spring, a touch past its size, and settles; closing, it goes back into the module. From a click or a keybind, for every menu that has a module on the bar. A menu set to come out of the bar (Where menus open) unrolls out of it with any of these",
                _ => "A menu fades in while growing a little, and shrinks away",
            }.into() }
        }
        ("MenuOpening", "Style effect speed") => {
            let x = num(v, "theme.fxSpeed", 1.0);
            let what = crate::i18n::trf("{}'s own effect (how its menus appear and go)", &[&style_name()]);
            format!("{what}. {}", if (x - 1.0).abs() < 1e-9 { crate::i18n::tr("1 × is normal").to_string() } else { crate::i18n::trf("It takes {} × as long as normal ({})", &[&times(x), &(if x > 1.0 { "faster" } else { "slower" })]) })
        }
        ("Menus", "Floating") => if bar_default(v) == "off" { "Where every menu appears, unless you give it its own place below".into() } else { "Used when Out of the bar is off (and by menus you set to float)".into() },
        ("Menus", t) if t.starts_with("Out of the bar") => { let b = bar_default(v); if b == "off" { "Off: menus float, where the setting below says".into() } else if ["left", "right", "bottom"].contains(&b.as_str()) { crate::i18n::trf("{}, all one shape with it", &[&bar_places(v).into_iter().find(|p| p.0 == b).map(|p| p.2).unwrap_or_default()]) } else { "Menus grow out of the bar, all one shape with it, and move with a little spring".into() } }
        ("Menus", t) if MENUS.iter().any(|m| m.1 == t) => {
            let id = MENUS.iter().find(|m| m.1 == t).map(|m| m.0).unwrap_or("");
            let (b, f) = menu_own(v, id);
            let bar_now = if b == "same" { bar_default(v) } else { b.clone() };
            if b == "same" && f.is_empty() { "Follows the defaults".into() }
            else if bar_now != "off" { "Out of the bar".into() }
            else { crate::i18n::trf("Floats: {}", &[&(FLOAT_PLACES.iter().find(|p| p.0 == if f.is_empty() { word(v, "menus.position", crate::riel::float_default(v, id)) } else { f.clone() }).map_or("the default place", |p| p.1))]) }
        }
        ("Input", "Keyboard languages") => "The layouts you type in. Pick one to add it or take it out (up to four); the first is the one you start in. Switch language with (below) sets the keys that change it".into(),
        ("Apps", "Apps in the launcher") => { let n = get(v, "search.hidden").as_array().map_or(0, |a| a.len()); if n == 0 { "All shown. Switch one off to hide it (it stays installed), or right-click it in the launcher → Hide".into() } else { if n == 1 { "1 app hidden: still installed, just not in the launcher".into() } else { crate::i18n::trf("{} apps hidden: still installed, just not in the launcher", &[&n]) } } }
        ("Software", "Startup apps") => { let n = startup_count(); format!("{}. {}", match n { 0 => crate::i18n::tr("Nothing starts when you log in").to_string(), 1 => crate::i18n::tr("1 app starts when you log in").to_string(), n => crate::i18n::trf("{} apps start when you log in", &[&n]) }, crate::i18n::tr("Search for an app (or show them all) and switch it on")) }
        ("SoundEffects", "How they're played") => { let now = crate::i18n::trf("Now with {}", &[&which_player()]); if word(v, "sounds.player", "auto") == "auto" { format!("{now}. {}", crate::i18n::tr("Automatic: the first sound player found on this system")) } else { now } },
        ("SoundEffects", "Your sounds folder") => crate::i18n::trf("One .wav for each sound; missing ones are silent. Names: {}, notify", &[&(SOUND_EVENTS.iter().map(|e| e.0).collect::<Vec<_>>().join(", "))]),
        ("SoundEffects", "Its sound") => match word(v, "notifications.soundStyle", if word(v, "notifications.soundFile", "").is_empty() { "tone" } else { "file" }).as_str() {
            "tone" => "One of Monolith's tones (urgent ones get an alert)".to_string(),
            "pack" => crate::i18n::trf("The sound pack's chime ({})", &[&(SOUND_PACKS.iter().find(|p| p.0 == word(v, "sounds.pack", "soft")).map_or("Soft", |p| p.1))]),
            "file" => "A sound file of your own".to_string(),
            _ => "The system's message sound (Monolith's tone when it has none)".to_string(),
        },
        ("Notifications", "While an app is fullscreen") => match word(v, "notifications.fullscreen", "other").as_str() { "show" => "They pop up over it as usual", "other" => "They pop up on another screen (with one screen, or all fullscreen: they wait). Urgent ones always show", _ => "They wait, then one summary comes up when you leave fullscreen. Urgent ones always show" }.into(),
        ("Notifications", "Thrown away") => match word(v, "notifications.throw", "theme").as_str() { "fall" => "Swipe one away and it falls down the screen like a thrown ball: as fast as you flicked it, spinning, bouncing off the sides".to_string(), "slide" => "Swipe one away and it slides off to the side".to_string(), "rip" => "Island: pull one and it stretches out of the bar, harder the further you pull, until it rips off; let go and it flies off the way you flung it. Elsewhere it slides off".to_string(), _ => if cyber() { "Swipe one away and it goes the way your style makes things go".to_string() } else { "Swipe one away and it goes the way your style makes things go (this one has no effect of its own, so it slides off)".to_string() } },
        ("Notifications", "Style") => if matches!(bar_edge(v).as_str(), "left" | "right") { "With the bar down a side there's no bar along the top to come out of: they drop in at the top of the screen".into() } else if matches!(word(v, "notifications.style", "island").as_str(), "side" | "corner") { "Side: cards stack at an edge or corner of the screen, like before".into() } else { "Island: they drop out of the bar at the top (a card under a floating bar)".into() },
        ("Desktop", "Desktop widgets") => { let it = get(v, "widgets.items"); let n = it.as_array().map(|a| a.len()).or_else(|| it.as_object().map(|o| o.len())).unwrap_or(5); crate::i18n::trf("{} on your desktops. Opens the editor on the screen you're on", &[&n]) }
        ("Desktop", "Picture widget's picture") => { let f = word(v, "widgets.imagePath", ""); let home = std::env::var("HOME").unwrap_or_default(); format!("{}. {}", if f.is_empty() { crate::i18n::tr("None yet").to_string() } else if !home.is_empty() && f.starts_with(&home) { format!("~{}", &f[home.len()..]) } else { f }, crate::i18n::tr("For picture widgets without their own (pick one per widget in the editor, or drop a picture on it)")) }
        ("WallPlaylist", "Change the wallpaper by itself") | ("WallPlaylist", "From") | ("WallPlaylist", "Favourites") => {
            let favs = get(v, "wallpaper.favourites").as_array().map_or(0, |a| a.len());
            if title == "Favourites" { return Some(crate::i18n::trf("{} starred. Star wallpapers in the picker: the star on a card (on hover), or S on the one in the middle", &[&favs])); }
            let from = word(v, "wallpaper.playlist.from", "pictures");
            let pool = match from.as_str() { "favourites" => favs, f => { let all = crate::wallpick::list(); all.iter().filter(|p| { let live = crate::wall::is_live(&p.to_string_lossy()); match f { "live" => live, "all" => true, _ => !live } }).count() } };
            if title == "From" { return Some(if from == "favourites" && favs == 0 { "No favourites yet: star wallpapers in the picker (the star on a card, or S)".into() } else { crate::i18n::trf("{} wallpapers", &[&pool]) }); }
            if !on(v, "wallpaper.playlist.on", false) { "Off".into() }
            else { format!("{}   ·   {}", if word(v, "wallpaper.playlist.mode", "every") == "times" { crate::i18n::tr("At the times below").to_string() } else { crate::i18n::trf("Every {} min, from {} wallpapers", &[&(num(v, "wallpaper.playlist.minutes", 30.0).round() as i64), &(pool)]) }, crate::i18n::tr("Not during Game mode")) }
        }
        ("Devices", "Microphone level") => { let d = devices_now(); d.mics.iter().find(|m| m.2).or(d.mics.first()).map(|m| m.1.clone()).unwrap_or_else(|| "No microphone".into()) }
        ("Devices", "Look through the camera") => { let c = devices_now().camera; if c.is_empty() { "No camera found".into() } else { c } }
        // (a design that lays the whole screen out has only so much room to grow: the theme holds it there)
        ("Login", "Size") => match word(v, "login.design", "").as_str() {
            "monolith" => "This design always fills the screen: only its corner buttons change size".into(),
            "everyone" | "panels" | "plan" => "This design fills the screen: it can get smaller, not bigger".into(),
            "whereto" => crate::i18n::trf("This design has room up to {} %", &[&110]),
            "slab" => crate::i18n::trf("This design has room up to {} %", &[&115]),
            "ticket" => crate::i18n::trf("This design has room up to {} %", &[&120]),
            _ => "Everything on the login screen, bigger or smaller".into(),
        },
        ("Dock", "Glass") => if liquid() { "The Liquid glass style makes everything glass, the dock too".into() } else { "Liquid glass: the dock as a pane of glass that bends and frosts what's behind it, whatever the style".into() },
        ("Dock", "Icons") => match word(v, "dock.iconStyle", "normal").as_str() { "tinted" => "Every icon in shades of one colour, on dark tiles", "tintedopen" => "In shades of one colour; the apps you have open keep their own colours", "clear" => "Pale, see-through icons on clear glass tiles", "dark" => "A little dimmer, on dark tiles", _ => "As each app made them" }.into(),
        ("WorkspaceSwitch", "Feel") => if word(v, "animations.workspaceSwitch.feel", "smooth") == "bouncy" { "Goes a little past and settles back".into() } else { "Eases in and stops, no bounce".into() },
        ("Menus", "Hanging from the bar") => if word(v, "menus.hangLook", "same") == "under" { "A darker shade than the bar, as if the menu hung from behind it".into() } else { "The bar's own shade: the bar and the menu read as one piece".into() },
        ("Capture", "File type") => match word(v, "capture.format", "png").as_str() { "png" => "PNG: exact, bigger files", "jpg" => "JPEG: small, slightly blurry text", _ => "WebP: small and sharp" }.into(),
        ("Capture", "Editor") => { let e = word(v, "capture.editor", "builtin"); if e == "builtin" { "Monolith's own: pen, highlighter, arrows, boxes, text, numbered steps, pixelate and crop".into() } else { crate::i18n::trf("Opens in {}", &[&(e)]) } }
        ("Idle", "When you're away") => if on(v, "idle.enabled", false) { match HELD_OFF.load(std::sync::atomic::Ordering::Relaxed) {
            1 => "Held off now: Stay awake is on, so nothing locks or sleeps by itself".into(),
            2 => "Held off now: something is playing (Not while playing, below)".into(),
            _ if get(v, "idle.lockAfter").as_f64() == Some(0.0) => "Counting, but nothing locks by itself: Lock after is off".into(),
            _ => "Counting now: lock, dim, turn the screens off and sleep after the times below (playing media and Stay awake hold it off)".into(),
        } } else { "Off: nothing happens when you're away (no lock, the screens stay on, no sleep)".into() },
        ("LockScreen", "Each screen its own lock screen") => if on(v, "lock.perScreen", false) { "Every screen has its own widgets and its own place for the password box (e.g. the clock on one, the password and news on the other)".into() } else { "Off: every screen shows the same lock screen".into() },
        ("LockScreen", "Locking animation") if word(v, "lock.design", "free") == "slab" => "The Slab has its own way in: your desktop breaks up and builds it. Instant skips it".into(),
        ("LockScreen", "Locking animation") if word(v, "lock.design", "free") == "dunes" => "Dunes has its own way in: your desktop turns to sand and blows away. Instant skips it".into(),
        ("LockScreen", "Unlocking animation") if word(v, "lock.design", "free") == "dunes" => "Dunes has its own way out: it all blows away onto your desktop. Instant skips it".into(),
        ("LockScreen", "Unlocking animation") if word(v, "lock.design", "free") == "slab" => "The Slab has its own way out: it splits open onto your desktop. Instant skips it".into(),
        ("LockScreen", "Password box on") => { let s = word(v, "lock.passwordScreen", ""); if s.is_empty() { "Every screen".into() } else { crate::i18n::trf("Only {}. You can type on any screen: the others show the dots and point you to it", &[&(s)]) } }
        ("Idle", "Run a command when you're away") => if on(v, "idle.enabled", false) { "After the time you set; the second command runs when you're back (optional)".into() } else { "These run only while When you're away is on".into() },
        ("Night", "Schedule") => match word(v, "nightlight.schedule", "always").as_str() {
            "sun" => if get(v, "weather.location").is_object() { "From sunset to sunrise where you are" } else { if crate::clockfmt::h12() { "8:00 PM to 7:00 AM until your location is set (General → You & weather)" } else { "20:00 to 07:00 until your location is set (General → You & weather)" } },
            "custom" => "Between the two times below",
            _ => "All day",
        }.into(),
        ("Search", "Favourite apps") if crate::riel::on(v) => "First in the list, with a star, while nothing is typed. Right-click any app in the launcher → Add to favourites".into(),
        ("Search", "Height") => if num(v, "search.height", 0.0) > 0.0 { "The apps' part is always this tall (the whole launcher a little more)".into() } else { "Auto: as tall as the results shown (below), plus the favourites".into() },
        ("Search", "Hide apps from the launcher") => { let n = get(v, "search.hidden").as_array().map_or(0, |a| a.len()); format!("{}. {}", if n == 0 { crate::i18n::tr("None hidden now").to_string() } else { crate::i18n::trf("{} hidden now", &[&n]) }, crate::i18n::tr("Pick which apps show in Apps in the launcher, the next tab (or right-click one in the launcher → Hide)")) }
        ("Profiles", "Save these settings as a profile") => crate::i18n::trf("Everything: style, bar, dock, widgets, menus, sounds… {}", &[&(if on(v, "profiles.withWallpaper", true) { "and the wallpaper" } else { "but not the wallpaper (switching keeps yours)" })]),
        ("SysMon", "Clicking the bar's stats") => if on(v, "sysmon.dropdown", true) { "Drops down live graphs and the busiest apps (end one from there)".into() } else { "Opens the control center's Monitor".into() },
        // (the times in the boxes are 12-hour when the clock is; either way is understood (#72))
        ("Night", "Custom hours") if crate::clockfmt::h12() => "Times like 9:00 PM and 7:00 AM".into(),
        ("Night", "From" | "To") if crate::clockfmt::h12() => "A time like 9:00 PM".into(),
        _ => return None,
    })
}

/// the places a city's name found, to pick from (General → Location): what it says, and the place
pub static FOUND: std::sync::Mutex<Vec<(String, Value)>> = std::sync::Mutex::new(Vec::new());
/// the place search now: each search, pick or dismissal moves it on, and an answer for an older
/// one is let go (a slow one filled the list again after a pick, or wrote over a chosen city, #128)
pub static PLACE_ASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the matches cleared, and any search still out made old
pub fn found_clear() -> u64 {
    if let Ok(mut f) = FOUND.lock() { f.clear(); }
    PLACE_ASK.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}
/// whether a search's answer is still wanted
pub fn place_ask_now(n: u64) -> bool { PLACE_ASK.load(std::sync::atomic::Ordering::SeqCst) == n }
/// asks the Settings window to be drawn again (something it shows arrived from a thread)
pub static REDRAW: std::sync::OnceLock<calloop::channel::Sender<bool>> = std::sync::OnceLock::new();
pub fn redraw() { if let Some(tx) = REDRAW.get() { let _ = tx.send(false); } }
/// a page's own list came in: drawn, and not asked for again. It was, by the settings read again
/// for it: fastfetch and its Pokémon, and the startup apps, ran one after another for as long as
/// their page was open
pub(crate) fn redraw_listed() { if let Some(tx) = REDRAW.get() { let _ = tx.send(true); } }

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
            // (Settings with its pages on top: your name's first letter)
            if let Some(l) = crate::lock::user().chars().next().filter(|c| crate::prefrail::drawn() && c.is_alphanumeric()) {
                let l: String = l.to_uppercase().collect();
                let px = d * 0.4 * s;
                let ink = p.colors.m("on_primary_container", (230, 230, 230), 1.0);
                let w = p.width_k(&l, px, 3);
                p.text_k(pm, &l, cx * s - w / 2.0, cy * s, px, ink, 3);
                return;
            }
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
    /// the changes since yours: each one's title and the rest of its description ("" when none)
    pub newer: bool, pub new_version: String, pub log: Vec<(String, String)>, pub checked: String,
    /// what could be cleaned up; it's being looked at now; asked to look once more after
    pub checks: Vec<Check>, pub looking: bool, look_again: bool,
    /// Experimental features asked for: the warning's up
    pub asking: bool,
}
pub static ABOUT: std::sync::Mutex<Option<About>> = std::sync::Mutex::new(None);
fn about<R>(f: impl FnOnce(&mut About) -> R) -> R { let mut g = ABOUT.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(About::default)) }
pub fn version() -> String { crate::helper::shell_dir().and_then(|d| std::fs::read_to_string(d.join("../version.txt")).ok()).unwrap_or_default().trim().to_string() }

/// looks for a new version now (the card's button, and once when the page opens)
pub fn about_check() {
    // (nothing's asked with Internet lookups off, and the card says so (#70))
    if crate::net::off() { redraw(); return; }
    if about(|a| { if a.state == "checking" { true } else { a.state = "checking".into(); false } }) { return; }
    redraw();
    let n = check_started();
    std::thread::spawn(move || {
        let Some(dir) = crate::helper::shell_dir() else { about(|a| a.state = "idle".into()); redraw(); return };
        let out = crate::net::script(dir.join("scripts/updates.sh")).arg("check").arg(&dir).output();
        // (a check that didn't start, or ended without a code: -1, a failure. It was taken as 0,
        // "Monolith is up to date", and the waiting update's changelog thrown away (#336))
        let (text, code) = out.map(|o| (String::from_utf8_lossy(&o.stdout).to_string(), o.status.code().unwrap_or(-1))).unwrap_or_else(|_| (String::new(), -1));
        about_found(&text, code, n);
    });
}

/// each check's number, in the order they were started (the card's and the bar's checker alike)
static CHECKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the newest check whose answer is shown (held while an answer is taken in, so two can't cross)
static CHECK_SHOWN: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
/// a check starts: its number
pub fn check_started() -> u64 { CHECKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 }
/// whether check `n`'s answer is still news: not once a check started after it has been shown.
/// The card's check and the bar's ran side by side with nothing to tell their answers apart, and
/// the older one ending last put its changelog back, or took the update's dot away (#926). One
/// that couldn't check (`worked` false) doesn't count as shown: an older one's real answer still does
fn still_news(shown: &mut u64, n: u64, worked: bool) -> bool {
    if n < *shown { return false; }
    if worked { *shown = n; }
    true
}

/// what a check said (`text`, its exit `code`), whichever asked (the card, or the bar's checker):
/// About and the bar's dot shown from one answer. Each kept its own, and they disagreed (#337).
/// `n`: the check's number (`check_started`); false when its answer came too late to be shown
pub fn about_found(text: &str, code: i32, n: u64) -> bool {
    {
        let mut shown = CHECK_SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        // (its changes oldest first, from GitHub or a git checkout, #925)
        let (head, lines) = crate::updates::answer(text);
        if !still_news(&mut shown, n, head.is_some() || code == 0) { return false; }
        let now = std::process::Command::new("date").arg("+%H:%M").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        // (only a check that worked says anything: up to date (0), or a version line. Anything
        // else leaves the last answer as it was, and says it couldn't check. "checked" stays the
        // time of the last one that worked: what's still shown is that one's answer, #924)
        if head.is_none() && code != 0 {
            about(|a| { a.state = if code == 2 { "offline".into() } else { "failed".into() }; });
            redraw();
            return true;
        }
        crate::updates::WAITING.store(head.is_some(), std::sync::atomic::Ordering::Relaxed);
        about(|a| {
            a.newer = head.is_some();
            a.new_version = head.as_ref().and_then(|h| h.first().cloned()).unwrap_or_default();
            // (a line: the title, then a tab and the rest with its line breaks written \n)
            a.log = if head.is_some() { lines.iter().map(|l| {
                let (t, b) = l.split_once('\t').unwrap_or((l.as_str(), ""));
                let mut body = String::new();
                let mut it = b.chars();
                while let Some(c) = it.next() { if c == '\\' { match it.next() { Some('n') => body.push('\n'), Some(o) => body.push(o), None => {} } } else { body.push(c); } }
                (t.to_string(), body)
            }).collect() } else { Vec::new() };
            if let Ok(mut u) = LOG_UI.lock() { *u = (Default::default(), false); }
            a.checked = now;
            a.state = "idle".into();
        });
        redraw();
        // (what the update brings, in the changelog card)
        upcoming_found(head.is_some());
        redraw();
        true
    }
}
/// What's new: the changes opened (by place, newest first), and whether all are shown
static LOG_UI: std::sync::Mutex<(std::collections::BTreeSet<usize>, bool)> = std::sync::Mutex::new((std::collections::BTreeSet::new(), false));
/// a change pressed (its number): open or closed; "all": every change shown, or the newest few
pub fn log_toggle(what: &str) {
    let Ok(mut u) = LOG_UI.lock() else { return };
    if what == "all" { u.1 = !u.1; return; }
    if let Ok(i) = what.parse::<usize>() { if !u.0.remove(&i) { u.0.insert(i); } }
}
/// a version of the changelog: its number, its date (may be empty), and its lines: a heading
/// (true) or a change
pub struct Version { pub number: String, pub date: String, pub lines: Vec<(bool, String)> }

/// The changelog (CHANGELOG.md beside the crate, built in: it's this build's own, there with no
/// network and whatever the install has on disk), newest first: "## 0.6.9 (2 December 2026)" a
/// version, "### Fixed" a heading in it, "- …" a change (a line that goes on is joined to it)
pub fn changelog() -> &'static [Version] {
    static LOG: std::sync::OnceLock<Vec<Version>> = std::sync::OnceLock::new();
    LOG.get_or_init(|| parse_changelog(include_str!("../CHANGELOG.md")))
}
/// The changelog of the version waiting on GitHub (what you'd update to), fetched when an update is
/// found and kept in ~/.cache/monolith/update-changelog.md, so Settings → About shows what's coming
/// before you update. None: up to date, or not fetched (offline)
static UPCOMING: std::sync::Mutex<Option<Vec<Version>>> = std::sync::Mutex::new(None);
fn upcoming_file() -> std::path::PathBuf { std::path::PathBuf::from(format!("{}/.cache/monolith/update-changelog.md", std::env::var("HOME").unwrap_or_default())) }

/// an update is waiting (true: its changelog fetched now) or not any more (false: forgotten)
pub fn upcoming_found(newer: bool) {
    if !newer {
        let _ = std::fs::remove_file(upcoming_file());
        if let Ok(mut u) = UPCOMING.lock() { *u = None; }
        return;
    }
    let Some(text) = fetch_upcoming().filter(|t| t.contains("\n## ")) else { return };
    let f = upcoming_file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(&f, &text);
    if let Ok(mut u) = UPCOMING.lock() { *u = Some(parse_changelog(&text)); }
}

/// the changelog as GitHub has it: the upstream branch's in a git checkout, else the branch the
/// install follows (install/source.env, as updates.sh reads it)
fn fetch_upcoming() -> Option<String> {
    let dir = crate::helper::shell_dir()?;
    let git = std::process::Command::new("git").arg("-C").arg(&dir).args(["rev-parse", "--show-prefix"]).output().ok().filter(|o| o.status.success())
        // (Monolith's own checkout, not a home folder kept in git: updates.sh)
        .filter(|_| std::process::Command::new("git").arg("-C").arg(&dir).args(["ls-files", "--error-unmatch", "scripts/updates.sh"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()));
    if let Some(g) = git {
        // (the shell folder's place in the checkout: the changelog is beside it, native/bar)
        let prefix = String::from_utf8_lossy(&g.stdout).trim().trim_end_matches('/').to_string();
        let top = prefix.rsplit_once('/').map_or(String::new(), |(a, _)| format!("{a}/"));
        let o = std::process::Command::new("git").arg("-C").arg(&dir).args(["show", &format!("@{{u}}:{top}native/bar/CHANGELOG.md")]).output().ok()?;
        return o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string());
    }
    let src = std::fs::read_to_string(format!("{}/.local/share/monolith/install/source.env", std::env::var("HOME").unwrap_or_default())).unwrap_or_default();
    let val = |k: &str| src.lines().find_map(|l| l.trim().strip_prefix(&format!("{k}="))).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty());
    let safe = |v: &str| v.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)) && !v.contains("..");
    let slug = val("REPO_SLUG").filter(|v| safe(v)).unwrap_or_else(|| "apolloKapa/monolith".into());
    let branch = val("MONOLITH_BRANCH").filter(|v| safe(v)).unwrap_or_else(|| "main".into());
    let o = crate::net::curl().args(["-fsSL", "--proto", "=https", "--max-time", "20", &format!("https://raw.githubusercontent.com/{slug}/{branch}/monolith/native/bar/CHANGELOG.md")]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

thread_local! {
    /// how each kept picture of the pages is let go (rests)
    static RESTS: std::cell::RefCell<Vec<fn()>> = const { std::cell::RefCell::new(Vec::new()) };
    /// when Settings was last seen open
    static SEEN_OPEN: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}
/// a keeper of pictures says how it's emptied (said each time it's used; noted once)
pub(crate) fn rests(f: fn()) {
    RESTS.with(|r| { let mut r = r.borrow_mut(); if !r.iter().any(|g| *g as usize == f as usize) { r.push(f); } });
}
/// The pages' kept pictures (the wallpaper's previews, the bar's, the logos, the icon samples:
/// ~7 MB after a look through Settings, kept for the rest of the session) let go ten seconds
/// after Settings closed (two minutes until 8.2.7: with the backdrop's, some 30 MB the shell held
/// that long after every look into Settings): opened again right after it's instant, later
/// they're made again as they're shown. Asked once a second; true when something was let go
pub const KEPT_S: u64 = 10;
pub fn kept_idle(open: bool) -> bool {
    if open { SEEN_OPEN.with(|c| c.set(Some(std::time::Instant::now()))); return false; }
    if !SEEN_OPEN.with(|c| c.get()).is_some_and(|t| t.elapsed().as_secs() >= KEPT_S) { return false; }
    SEEN_OPEN.with(|c| c.set(None));
    let all = RESTS.with(|r| r.borrow().clone());
    for f in all { f(); }
    BAR_PREVIEW.with(|c| *c.borrow_mut() = None);
    WALL_NOW.with(|c| *c.borrow_mut() = None);
    crate::prefs::forget_gallery();
    true
}

thread_local! {
    /// the Bar page's preview: the little screen and the strip at real size, and what they were made of
    static BAR_PREVIEW: std::cell::RefCell<Option<(String, Option<std::rc::Rc<tiny_skia::Pixmap>>, Option<std::rc::Rc<tiny_skia::Pixmap>>)>> = const { std::cell::RefCell::new(None) };
    /// the Wallpaper page's picture of the wallpaper, its corners cut (the picture, its size)
    static WALL_NOW: std::cell::RefCell<Option<((String, u32, u32, u32), std::rc::Rc<tiny_skia::Pixmap>)>> = const { std::cell::RefCell::new(None) };
}

/// a version's card on the About page, its notes wrapped to the room there
struct ClRow { i: usize, open: bool, lines: Vec<(bool, Vec<String>)>, h: f32 }
thread_local! {
    static CL_ROWS: std::cell::RefCell<Option<((Vec<usize>, bool, Vec<usize>, u32, u32), std::rc::Rc<Vec<ClRow>>)>> = const { std::cell::RefCell::new(None) };
}

/// how many versions the changelog keeps: the one you have and the 4 before it (and, an update
/// waiting, what it brings above them). Older ones are gone, here and from CHANGELOG.md
const VERSIONS_KEPT: usize = 5;

/// the changelog to show: the update's when one is waiting (with the versions it brings first),
/// else this build's; and how many of the first versions come with the update. Either way only
/// up to the one you have and the 4 before it
fn changelog_shown() -> (Vec<&'static Version>, usize) {
    let (mut log, coming) = changelog_all();
    let have = version();
    let at = log.iter().position(|v| v.number == have).unwrap_or(coming);
    log.truncate(at.max(coming) + VERSIONS_KEPT);
    (log, coming)
}

fn changelog_all() -> (Vec<&'static Version>, usize) {
    use std::sync::OnceLock;
    let mine = changelog();
    // (one kept from an earlier look: read once at the start)
    static LOADED: OnceLock<()> = OnceLock::new();
    LOADED.get_or_init(|| { if let Ok(t) = std::fs::read_to_string(upcoming_file()) { if let Ok(mut u) = UPCOMING.lock() { *u = Some(parse_changelog(&t)); } } });
    let up = UPCOMING.lock().ok().and_then(|u| u.as_ref().map(|v| v.iter().map(|x| (x.number.clone(), x.date.clone(), x.lines.clone())).collect::<Vec<_>>()));
    let Some(up) = up else { return (mine.iter().collect(), 0) };
    // (what's in the update: the versions above the one you have; its list from there on)
    let have = version();
    let Some(at) = up.iter().position(|v| v.0 == have) else { return (mine.iter().collect(), 0) };
    if at == 0 { return (mine.iter().collect(), 0); }
    // (kept for the life of the shell: the card's rows borrow them)
    static KEEP: std::sync::Mutex<Vec<&'static Version>> = std::sync::Mutex::new(Vec::new());
    let mut keep = KEEP.lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<&'static Version> = Vec::new();
    for (n, d, l) in up.into_iter().take(at) {
        let found = keep.iter().copied().find(|k| k.number == n && k.date == d && k.lines == l);
        let v = found.unwrap_or_else(|| { let v: &'static Version = Box::leak(Box::new(Version { number: n, date: d, lines: l })); keep.push(v); v });
        out.push(v);
    }
    out.extend(mine.iter());
    (out, at)
}

fn parse_changelog(text: &str) -> Vec<Version> {
    let mut out: Vec<Version> = Vec::new();
    let plain = |t: &str| t.replace("**", "").replace('`', "");
    for line in text.lines() {
        let l = line.trim_end();
        if let Some(h) = l.strip_prefix("## ") {
            let (number, date) = match h.split_once('(') { Some((n, d)) => (n.trim(), d.trim_end_matches(')').trim()), None => (h.trim(), "") };
            out.push(Version { number: number.to_string(), date: date.to_string(), lines: Vec::new() });
            continue;
        }
        let Some(v) = out.last_mut() else { continue };
        if let Some(h) = l.strip_prefix("### ") { v.lines.push((true, plain(h.trim()))); }
        else if let Some(c) = l.trim_start().strip_prefix("- ") { v.lines.push((false, plain(c.trim()))); }
        else if !l.trim().is_empty() { if let Some(last) = v.lines.last_mut().filter(|x| !x.0) { last.1.push(' '); last.1.push_str(&plain(l.trim())); } }
    }
    out
}
/// the changelog's card: the versions pressed (open ones closed, closed ones opened; the newest
/// starts open), and whether all are shown
static CHANGES_UI: std::sync::Mutex<(std::collections::BTreeSet<usize>, bool)> = std::sync::Mutex::new((std::collections::BTreeSet::new(), false));
pub fn changes_toggle(what: &str) {
    let Ok(mut u) = CHANGES_UI.lock() else { return };
    if what == "all" { u.1 = !u.1; return; }
    if let Ok(i) = what.parse::<usize>() { if !u.0.remove(&i) { u.0.insert(i); } }
}
const VERSIONS_FEW: usize = VERSIONS_KEPT;

/// a small arrow, up or down (the icon font has no "less" one)
fn chevron(pm: &mut tiny_skia::PixmapMut, cx: f32, cy: f32, up: bool, col: tiny_skia::Color, s: f32) {
    let d = if up { -1.0 } else { 1.0 };
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to((cx - 5.0) * s, (cy - 2.5 * d) * s);
    pb.line_to(cx * s, (cy + 2.5 * d) * s);
    pb.line_to((cx + 5.0) * s, (cy - 2.5 * d) * s);
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(col);
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 1.8 * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
}

/// how many changes show before "Show all"
const LOG_FEW: usize = 5;

/// what could be cleaned up, asked again (scripts/cleanup.sh status)
pub fn about_clean() {
    // (asked while a look is on: once more after it, what it saw may be old by then)
    if about(|a| { let was = std::mem::replace(&mut a.looking, true); if was { a.look_again = true; } was }) { return; }
    redraw();
    std::thread::spawn(|| loop {
        about(|a| { a.look_again = false; for c in &mut a.checks { c.state = "look".into(); } });
        redraw();
        look_once();
        if !about(|a| a.look_again) { break; }
    });
}
fn look_once() {
    use std::io::BufRead;
    let child = crate::helper::shell_dir().and_then(|dir| std::process::Command::new("sh").arg(dir.join("scripts/cleanup.sh")).arg("status")
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok());
    let mut seen: Vec<String> = Vec::new();
    if let Some(mut child) = child {
        for l in child.stdout.take().into_iter().flat_map(|o| std::io::BufReader::new(o).lines()).map_while(Result::ok) {
            let Some(c) = Check::of(&l) else { continue };
            if !seen.contains(&c.id) { seen.push(c.id.clone()); }
            about(|a| match a.checks.iter_mut().find(|x| x.id == c.id) {
                // (looked at anew: what it said stays there till its answer)
                Some(x) if c.state == "look" => { x.title = c.title; x.state = c.state; }
                Some(x) => *x = c,
                None => a.checks.push(c),
            });
            redraw();
        }
        let _ = child.wait();
    }
    // (one that isn't there any more is gone; one left without an answer isn't being looked at)
    about(|a| { a.checks.retain(|c| seen.contains(&c.id)); for c in &mut a.checks { if c.state == "look" { c.state = "some".into(); } } a.looking = a.look_again; });
    redraw();
}
/// the page with the list is there: looked at the first time, and when something was cleaned since
fn clean_seen() {
    static LOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    if !LOOKED.swap(true, Relaxed) || CLEANED.swap(false, Relaxed) { about_clean(); }
}
/// a cleaning started (it runs in a terminal): looked at again when the page is opened next, and
/// when it's over
static CLEANED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn about_cleaning(mut child: std::process::Child) {
    CLEANED.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || { let _ = child.wait(); about_clean(); });
}
/// one thing that could be cleaned up, as scripts/cleanup.sh says it
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Check { pub id: String, pub title: String,
    /// look (being looked at), some (there's something to clean), none, list (only a list to see)
    pub state: String,
    /// what it found, its {} still in it, and what goes there
    pub what: String, pub args: Vec<String> }
impl Check {
    fn of(l: &str) -> Option<Check> {
        let mut p = l.split('\t').map(str::to_string);
        let c = Check { id: p.next().filter(|x| !x.is_empty())?, title: p.next()?, state: p.next()?, what: p.next().unwrap_or_default(), args: p.collect() };
        Some(c)
    }
    /// its line under the title
    pub fn says(&self) -> String {
        match self.state.as_str() {
            "look" => crate::i18n::tr("Looking…").to_string(),
            "none" => crate::i18n::tr("Nothing to clean").to_string(),
            _ => { let a: Vec<&dyn std::fmt::Display> = self.args.iter().map(|x| x as &dyn std::fmt::Display).collect(); crate::i18n::trf(&self.what, &a) }
        }
    }
}
#[cfg(test)]
#[test]
fn what_could_be_cleaned_up_is_read() {
    let c = Check::of("distfiles\tSource downloads\tsome\t{} in {}\t3.5G\t/var/cache/distfiles").unwrap();
    assert_eq!((c.id.as_str(), c.says()), ("distfiles", "3.5G in /var/cache/distfiles".to_string()));
    let c = Check::of("depclean\tUnneeded dependencies\tnone").unwrap();
    assert_eq!(c.says(), "Nothing to clean");
    assert_eq!(Check::of("").or(Check::of("x\ty")), None);
}
/// the page's facts, gathered the first time it's shown
pub fn about_open() {
    if about(|a| std::mem::replace(&mut a.asked, true)) { return; }
    about_facts();
    about_check();
}
/// the computer's own facts alone, read once (the "About this computer" window asks nothing online)
pub fn about_facts() {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        // (Linux reads /proc and /sys; OpenBSD and FreeBSD answer through sysctl, dmesg and pciconf)
        let cmd = r#"for f in /etc/os-release /usr/lib/os-release /var/run/os-release; do [ -r "$f" ] && { . "$f"; break; }; done
echo "os=${PRETTY_NAME:-$(uname -sr)}"
echo "kernel=$(uname -sr)"
if [ "$(uname -s)" = Linux ]; then
  cpu=$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2-)
  [ -n "$cpu" ] || cpu=$(grep -m1 -E '^(Hardware|Model)' /proc/cpuinfo | cut -d: -f2-)
  n=$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN)
  mem=$(awk '/MemTotal/{printf "%.0f", $2*1024}' /proc/meminfo)
  gpu=$(lspci 2>/dev/null | grep -i -E ' (vga|3d|display)' | sed 's/^[^:]*:[^:]*: //; s/ (rev [^)]*)$//' | head -3 | tr '\n' '|')
  d=/sys/devices/virtual/dmi/id
  host="$(cat $d/sys_vendor 2>/dev/null) $(cat $d/product_name 2>/dev/null)"
  board="$(cat $d/board_vendor 2>/dev/null) $(cat $d/board_name 2>/dev/null)"
  [ -r /proc/device-tree/model ] && host=$(tr -d '\0' < /proc/device-tree/model)
  boot=$(( $(date +%s) - $(cut -d. -f1 /proc/uptime) ))
else
  cpu=$(sysctl -n hw.model 2>/dev/null); n=$(sysctl -n hw.ncpuonline 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null)
  mem=$(sysctl -n hw.physmem 2>/dev/null)
  host="$(sysctl -n hw.vendor 2>/dev/null) $(sysctl -n hw.product 2>/dev/null)"
  [ -n "${host# }" ] || host="$(kenv -q smbios.system.maker 2>/dev/null) $(kenv -q smbios.system.product 2>/dev/null)"
  board="$(kenv -q smbios.planar.maker 2>/dev/null) $(kenv -q smbios.planar.product 2>/dev/null)"
  gpu=$(pciconf -lv 2>/dev/null | awk -F"'" '/^[a-z]/{v="";d=""} /^ *vendor /{v=$2} /^ *device /{d=$2} /^ *class *= display/{printf "%s %s|", v, d}')
  [ -n "$gpu" ] || gpu=$(dmesg 2>/dev/null | grep -E '^(vga|amdgpu|radeondrm|inteldrm|nvidia)[0-9]+ at ' | sed -n 's/^[^"]*"\([^"]*\)".*/\1/p' | sort -u | head -3 | tr '\n' '|')
  bt=$(sysctl -n kern.boottime 2>/dev/null); b=$(echo "$bt" | sed -n 's/.*sec = \([0-9]*\).*/\1/p'); boot=${b:-$bt}
fi
# (the graphics driver's own name is exact: lspci says "RX 9070/9070 XT/9070 GRE")
T=; command -v timeout >/dev/null 2>&1 && T="timeout 5"
vk=$($T vulkaninfo --summary 2>/dev/null | sed -n 's/^[[:space:]]*deviceName *= *//p' | grep -v -i -E 'llvmpipe|lavapipe|software' | sed 's/ (.*//' | sort -u | head -3 | tr '\n' '|')
[ -n "$vk" ] || vk=$($T glxinfo -B 2>/dev/null | sed -n 's/.*renderer string: //p' | grep -v -i llvmpipe | sed 's/ (.*//' | head -1)
[ -n "$vk" ] && gpu=$vk
echo "cpu=$cpu"; echo "threads=$n"; echo "mem=$mem"; echo "gpu=$gpu"; echo "host=$host"; echo "board=$board"; echo "boot=$boot"
for b in $DESK_BIN; do command -v "$b" >/dev/null 2>&1 || continue
  case $b in hyprctl) v=$(hyprctl version 2>/dev/null | head -1);; mango) v=$(mango -v 2>&1 | head -1);; *) v=$($b --version 2>/dev/null | head -1);; esac
  echo "desk=$v"; break; done"#;
        let desk = wm_key();
        let bins = match desk { "hyprland" => "hyprctl Hyprland", "mango" => "mango", "driftwm" => "driftwm", "umbriel" => "umbriel", "bedrock" => "bedrock", "sway" => "sway", _ => "niri" };
        let out = std::process::Command::new("sh").args(["-c", cmd]).env("DESK_BIN", bins).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let mut info: std::collections::HashMap<String, String> = out.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect();
        tidy_specs(&mut info, desk);
        about(|a| a.info = info);
        redraw();
    });
}
/// the raw facts made readable: the processor and graphics names without their trademark marks
/// and code names, memory in GiB, the computer's maker and model (not a placeholder the maker left
/// in), the desktop's own name and version
fn tidy_specs(info: &mut std::collections::HashMap<String, String>, desk: &str) {
    let squash = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(c) = info.get("cpu").cloned() {
        let mut c = c.replace("(R)", "").replace("(r)", "").replace("(TM)", "").replace("(tm)", "");
        if let Some(i) = c.find(" @ ") { c.truncate(i); }
        for cut in [" with Radeon Graphics", " w/ Radeon", " Processor", " CPU"] { if let Some(i) = c.find(cut) { c.replace_range(i..i + cut.len(), ""); } }
        // ("8-Core", "Eight-Core": the threads say it)
        let c = c.split_whitespace().filter(|w| !w.to_ascii_lowercase().ends_with("-core")).collect::<Vec<_>>().join(" ");
        info.insert("cpu".into(), c);
    }
    if let Some(g) = info.get("gpu").cloned() {
        let all: Vec<String> = g.split('|').map(gpu_name).filter(|n| !n.is_empty()).collect();
        info.insert("gpu".into(), all.join("|"));
    }
    if let Some(b) = info.get("mem").and_then(|m| m.parse::<f64>().ok()) { info.insert("mem".into(), format!("{:.1} GiB", b / 1073741824.0)); }
    let junk = |t: &str| { let l = t.to_ascii_lowercase(); t.trim().is_empty() || ["o.e.m", "default string", "system product name", "system manufacturer", "to be filled", "not applicable", "unknown", "type1productconfigid"].iter().any(|j| l.contains(j)) };
    let host = info.get("host").map(|h| squash(h)).filter(|h| !junk(h)).or_else(|| info.get("board").map(|h| squash(h)).filter(|h| !junk(h)));
    match host {
        // ("ASUS ASUS TUF…": a maker said twice)
        Some(h) => { let w: Vec<&str> = h.split_whitespace().collect(); let h = if w.len() > 1 && w[1].starts_with(w[0]) { w[1..].join(" ") } else { h }; info.insert("host".into(), h.replace("ASUSTeK COMPUTER INC.", "ASUS").replace("Micro-Star International Co., Ltd.", "MSI").replace("Gigabyte Technology Co., Ltd.", "Gigabyte")); }
        None => { info.remove("host"); }
    }
    let name = wm_name(desk);
    let ver = info.get("desk").and_then(|d| d.split_whitespace().map(|w| w.trim_start_matches('v')).find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit())).map(|w| w.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect::<String>()));
    info.insert("desk".into(), match ver { Some(v) => format!("{name} {v}"), None => name.into() });
}
/// a graphics card's name as lspci, pciconf or dmesg give it, made short: "AMD Radeon RX 9070 XT"
pub fn gpu_name(raw: &str) -> String {
    let r = raw.trim();
    if r.is_empty() { return String::new(); }
    let vendor = if r.contains("NVIDIA") || r.contains("nVidia") { "NVIDIA" } else if r.contains("AMD") || r.contains("ATI") || r.contains("Advanced Micro") { "AMD" } else if r.contains("Intel") { "Intel" } else { "" };
    // (the last [...] is the product's own name; [AMD/ATI] is the maker's)
    if let (Some(a), Some(b)) = (r.rfind('['), r.rfind(']')) {
        // (a name cut short by its driver: "[AMD/ATI] Navi 48 [Radeon")
        let inner = r.get(a + 1..b).unwrap_or("");
        if inner != "AMD/ATI" && !inner.is_empty() { return format!("{vendor} {inner}").trim().to_string(); }
    }
    let mut t = r.to_string();
    for (long, short) in [("Advanced Micro Devices, Inc. [AMD/ATI]", "AMD"), ("Advanced Micro Devices, Inc.", "AMD"), ("NVIDIA Corporation", "NVIDIA"), ("Intel Corporation", "Intel"), ("Corporation", "")] { t = t.replace(long, short); }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// how long the computer has been on: "3 days, 4 hours" / "2 hours, 5 min"
fn uptime(boot: &str) -> Option<String> {
    let b: u64 = boot.trim().parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let up = now.checked_sub(b)?;
    let (d, h, m) = (up / 86400, up % 86400 / 3600, up % 3600 / 60);
    let day = |n: u64| crate::i18n::trf(if n == 1 { "{} day" } else { "{} days" }, &[&n]);
    let hour = |n: u64| crate::i18n::trf(if n == 1 { "{} hour" } else { "{} hours" }, &[&n]);
    let min = |n: u64| crate::i18n::trf("{} min", &[&n]);
    Some(if d > 0 { format!("{}, {}", day(d), hour(h)) } else if h > 0 { format!("{}, {}", hour(h), min(m)) } else { min(m) })
}
/// Monolith's logo: its wordmark in block letters, as the installer and fastfetch show it
const WORDMARK: [&str; 6] = [
    "███╗   ███╗ ██████╗ ███╗   ██╗ ██████╗ ██╗     ██╗████████╗██╗  ██╗",
    "████╗ ████║██╔═══██╗████╗  ██║██╔═══██╗██║     ██║╚══██╔══╝██║  ██║",
    "██╔████╔██║██║   ██║██╔██╗ ██║██║   ██║██║     ██║   ██║   ███████║",
    "██║╚██╔╝██║██║   ██║██║╚██╗██║██║   ██║██║     ██║   ██║   ██╔══██║",
    "██║ ╚═╝ ██║╚██████╔╝██║ ╚████║╚██████╔╝███████╗██║   ██║   ██║  ██║",
    "╚═╝     ╚═╝ ╚═════╝ ╚═╝  ╚═══╝ ╚═════╝ ╚══════╝╚═╝   ╚═╝   ╚═╝  ╚═╝",
];
fn wordmark_cols() -> usize { WORDMARK.iter().map(|l| l.chars().count()).max().unwrap_or(1) }
/// the wordmark drawn cell by cell (`cw` wide, twice as tall, as a terminal's): the blocks filled,
/// the box lines (its shadow) as thin double lines; the top half in `top`, the bottom in `bottom`
/// (fastfetch's $1 and $2: the primary and tertiary colours)
fn wordmark(pm: &mut PixmapMut, x: f32, y: f32, cw: f32, top: tiny_skia::Color, bottom: tiny_skia::Color, s: f32) {
    let ch = cw * 2.0;
    let t = (cw * 0.16 * s).max(1.0);
    for (r, line) in WORDMARK.iter().enumerate() {
        let col = if r < 3 { top } else { bottom };
        for (c, g) in line.chars().enumerate() {
            let (cx, cy) = ((x + c as f32 * cw) * s, (y + r as f32 * ch) * s);
            let (w, h) = (cw * s, ch * s);
            // (the double lines: two across, two down, about the cell's middle)
            let (xl, xr) = (cx + w * 0.30, cx + w * 0.70);
            let (yt, yb) = (cy + h * 0.38, cy + h * 0.62);
            let hl = |pm: &mut PixmapMut, a: f32, b: f32, yy: f32| Painter::pill(pm, a, yy - t / 2.0, (b - a).max(t), t, 0.0, col);
            let vl = |pm: &mut PixmapMut, a: f32, b: f32, xx: f32| Painter::pill(pm, xx - t / 2.0, a, t, (b - a).max(t), 0.0, col);
            match g {
                // (on whole pixels: no seams between blocks)
                '█' => { let (x0, y0, x1, y1) = (cx.round(), cy.round(), (cx + w).round(), (cy + h).round()); Painter::pill(pm, x0, y0, x1 - x0, y1 - y0, 0.0, col) }
                '═' => { hl(pm, cx, cx + w, yt); hl(pm, cx, cx + w, yb); }
                '║' => { vl(pm, cy, cy + h, xl); vl(pm, cy, cy + h, xr); }
                '╔' => { hl(pm, xl, cx + w, yt); vl(pm, yt, cy + h, xl); hl(pm, xr, cx + w, yb); vl(pm, yb, cy + h, xr); }
                '╗' => { hl(pm, cx, xr, yt); vl(pm, yt, cy + h, xr); hl(pm, cx, xl, yb); vl(pm, yb, cy + h, xl); }
                '╚' => { vl(pm, cy, yb, xl); hl(pm, xl, cx + w, yb); vl(pm, cy, yt, xr); hl(pm, xr, cx + w, yt); }
                '╝' => { vl(pm, cy, yb, xr); hl(pm, cx, xr, yb); vl(pm, cy, yt, xl); hl(pm, cx, xl, yt); }
                _ => {}
            }
        }
    }
}
/// the About card's spec lines: (label, value), the ones known
// ── Extras: Strata, and Monolith on the other desktops ──

/// what Extras shows, looked up in the background: Strata (installed, its version, folders open in
/// it) and each desktop (its key, and "set up", "new" or "not installed", as new-wm.sh --list says)
#[derive(Clone, Default)]
pub struct Extras {
    at: Option<std::time::Instant>,
    busy: bool,
    pub strata: Option<(bool, String, bool)>,
    /// Vessel: installed, its version
    pub vessel: Option<(bool, String)>,
    /// Chisel, the autoclicker: installed, its version
    pub chisel: Option<(bool, String)>,
    /// Microsoft's fonts (ms-fonts.sh): Microsoft's own files, the free ones, those from a Windows
    pub fonts: Option<[usize; 3]>,
    pub wms: Option<Vec<(String, String)>>,
}
static EXTRAS: std::sync::Mutex<Extras> = std::sync::Mutex::new(Extras { at: None, busy: false, strata: None, vessel: None, chisel: None, fonts: None, wms: None });

/// looked up again (on the page, every few seconds; at once after the terminal it opened closes)
pub fn extras_look(now: bool) {
    {
        let mut e = EXTRAS.lock().unwrap_or_else(|e| e.into_inner());
        if e.busy || (!now && e.at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5))) { return; }
        e.busy = true;
        e.at = Some(std::time::Instant::now());
    }
    std::thread::spawn(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        let own = std::path::PathBuf::from(format!("{home}/.local/bin/strata"));
        let bin = if own.is_file() { Some(own) } else {
            std::env::var("PATH").unwrap_or_default().split(':').map(|d| std::path::Path::new(d).join("strata")).find(|p| p.is_file())
        };
        let strata = match bin {
            Some(b) => {
                let v = std::process::Command::new(&b).arg("--version").stdin(std::process::Stdio::null()).output().ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last().unwrap_or("").to_string()).unwrap_or_default();
                let def = std::process::Command::new("xdg-mime").args(["query", "default", "inode/directory"]).output().ok()
                    .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "strata.desktop");
                (true, v, def)
            }
            None => (false, String::new(), false),
        };
        // (Vessel: Monolith's own install is asked its version. One of your own elsewhere on the
        // PATH is only seen, never run: an old Vessel opened its window for any argument)
        let vown = std::path::PathBuf::from(format!("{home}/.local/bin/vessel"));
        let vessel = if vown.is_file() {
            let v = std::process::Command::new(&vown).arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last().unwrap_or("").to_string()).unwrap_or_default();
            (true, v)
        } else {
            (std::env::var("PATH").unwrap_or_default().split(':').any(|d| !d.is_empty() && std::path::Path::new(d).join("vessel").is_file()), String::new())
        };
        // (Chisel the same: only Monolith's own install is run to ask)
        let cown = std::path::PathBuf::from(format!("{home}/.local/bin/chisel"));
        let chisel = if cown.is_file() {
            let v = std::process::Command::new(&cown).arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last().unwrap_or("").to_string()).unwrap_or_default();
            (true, v)
        } else {
            (std::env::var("PATH").unwrap_or_default().split(':').any(|d| !d.is_empty() && std::path::Path::new(d).join("chisel").is_file()), String::new())
        };
        let fdir = std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{home}/.local/share"));
        let fonts = ["core", "free", "yours"].map(|k| std::fs::read_dir(format!("{fdir}/fonts/monolith-microsoft/{k}")).into_iter().flatten().flatten()
            .filter(|f| matches!(f.path().extension().and_then(|e| e.to_str()), Some("ttf" | "ttc"))).count());
        EXTRAS.lock().unwrap_or_else(|e| e.into_inner()).fonts = Some(fonts);
        let wms = std::process::Command::new("monolith").args(["new", "wm", "--list"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().map(|o| {
            String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| {
                let mut f = l.split('\t');
                let k = f.next()?.trim().to_string();
                let st = f.next()?.trim().to_string();
                (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric())).then_some((k, st))
            }).collect::<Vec<_>>()
        });
        let mut e = EXTRAS.lock().unwrap_or_else(|e| e.into_inner());
        e.strata = Some(strata);
        e.vessel = Some(vessel);
        e.chisel = Some(chisel);
        if wms.as_ref().is_some_and(|w| !w.is_empty()) || e.wms.is_none() { e.wms = wms; }
        e.busy = false;
        drop(e);
        redraw();
    });
}
/// how far a desktop is, as the card last heard (None: not asked yet)
pub fn wm_have(k: &str) -> Option<crate::wmswitch::Have> {
    use crate::wmswitch::Have::*;
    let l = extras_now().wms?;
    Some(match l.iter().find(|x| x.0 == k).map(|x| x.1.as_str()) { Some("set up") => Ready, Some("new") => New, _ => Missing })
}
fn extras_now() -> Extras { EXTRAS.lock().unwrap_or_else(|e| e.into_inner()).clone() }
/// the desktops Monolith is set up on, as far as it's known here: this one, and those the Extras
/// card last heard were ready (the login screen's "Where to?" says "the same in all of them" only
/// when every desktop it lists is one of these)
pub fn ours() -> Vec<String> {
    let mut out = vec![wm_key().to_string()];
    for (k, st) in extras_now().wms.unwrap_or_default() { if st == "set up" && !out.contains(&k) { out.push(k); } }
    out
}

/// one block's height in the About card's band (side by side: the band's; stacked: each's)
fn band_one(side: bool, band: f32) -> f32 { if side { band } else { 44.0 } }

/// the window manager running: its key (Bedrock answers as Umbriel: it's told apart first)
pub(crate) fn wm_key() -> &'static str {
    if crate::umbriel::bedrock() { "bedrock" } else { crate::winalpha::desktop() }
}
pub(crate) fn wm_name(key: &str) -> &'static str {
    match key { "hyprland" => "Hyprland", "mango" => "mango", "driftwm" => "DriftWM", "umbriel" => "Umbriel", "bedrock" => "Bedrock", "sway" => "Sway", _ => "niri" }
}
/// Monolith's logo and each window manager's, as the website shows them
fn logo_svg(key: &str) -> Option<&'static [u8]> {
    Some(match key {
        "monolith" => include_bytes!("../logos/monolith.svg"),
        "niri" => include_bytes!("../logos/niri.svg"),
        "hyprland" => include_bytes!("../logos/hyprland.svg"),
        "sway" => include_bytes!("../logos/sway.svg"),
        "mango" => include_bytes!("../logos/mango.svg"),
        "driftwm" => include_bytes!("../logos/driftwm.svg"),
        "umbriel" => include_bytes!("../logos/umbriel.svg"),
        "strata" => include_bytes!("../logos/strata.svg"),
        "vessel" => include_bytes!("../logos/vessel.svg"),
        "chisel" => include_bytes!("../logos/chisel.svg"),
        "bedrock" => include_bytes!("../logos/bedrock.svg"),
        _ => return None,
    })
}
/// a logo drawn at `px` (kept: drawn once a size)
pub(crate) fn logo_pic(key: &str, px: u32) -> Option<std::rc::Rc<tiny_skia::Pixmap>> {
    thread_local! { static L: std::cell::RefCell<std::collections::HashMap<(String, u32), Option<std::rc::Rc<tiny_skia::Pixmap>>>> = std::cell::RefCell::new(std::collections::HashMap::new()); }
    fn rest() { L.with(|l| l.borrow_mut().clear()); }
    rests(rest);
    L.with(|l| l.borrow_mut().entry((key.to_string(), px)).or_insert_with(|| {
        let tree = resvg::usvg::Tree::from_data(logo_svg(key)?, &resvg::usvg::Options::default()).ok()?;
        let size = tree.size();
        let k = px as f32 / size.width().max(size.height());
        let mut pm = tiny_skia::Pixmap::new(px.max(1), px.max(1))?;
        let (dx, dy) = ((px as f32 - size.width() * k) / 2.0, (px as f32 - size.height() * k) / 2.0);
        resvg::render(&tree, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
        // (the shell's pictures are blue-green-red, as the screen takes them: the logo's own
        // colours turned round to match, else niri's orange came out blue)
        for px in pm.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
        Some(std::rc::Rc::new(pm))
    }).clone())
}

pub(crate) fn spec_rows(a: &About) -> Vec<(&'static str, String)> {
    let g = |k: &str| a.info.get(k).filter(|v| !v.trim().is_empty()).cloned();
    let mut rows: Vec<(&'static str, String)> = Vec::new();
    if let Some(h) = g("host") { rows.push(("Computer", h)); }
    if let Some(c) = g("cpu") {
        let c = match g("threads") { Some(n) => format!("{c} ({})", crate::i18n::trf("{} threads", &[&n])), None => c };
        rows.push(("CPU", c));
    }
    match g("gpu") { Some(gs) => for (i, one) in gs.split('|').filter(|x| !x.is_empty()).enumerate() { rows.push((if i == 0 { "GPU" } else { "" }, one.to_string())); }, None => {} }
    if let Some(m) = g("mem") { rows.push(("Memory", m)); }
    let sc = screens();
    if !sc.is_empty() { rows.push(("Screens", sc.iter().map(|(n, w, h)| format!("{w} × {h} ({n})")).collect::<Vec<_>>().join(" · "))); }
    if let Some(u) = g("boot").and_then(|b| uptime(&b)) { rows.push(("Uptime", u)); }
    if a.info.is_empty() { rows.push(("", "…".into())); }
    rows
}
pub fn about_now() -> About { about(|a| a.clone()) }
pub fn about_ask(on: bool) { about(|a| a.asking = on); }

pub fn tones(p: &Painter) -> (tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color, tiny_skia::Color) {
    let c = &p.colors;
    (c.m("surface_container", (20, 20, 20), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0), c.text, crate::prefrail::dim(c), c.accent)
}
fn fade(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
pub fn wrap(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> { crate::prefs::wrap(p, t, px, room, 40) }
/// a button in a part of a page: drawn, its place answered for; its width
pub fn press(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, label: &str, icon: &str, primary: bool, hit: Hit, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, s: f32) -> f32 {
    let w = crate::prefs::button_w(p, label, icon, s);
    if let Some(pm) = pm {
        let (_, _, highest, text, _, accent) = tones(p);
        let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
        let plain = if crate::prefrail::drawn() { crate::prefrail::button_fill(p) } else { highest };
        let (fill, ink) = if primary { (accent, on_accent) } else { (plain, text) };
        let k = (st.hover.as_ref() == Some(&hit)) as u8 as f32;
        let dn = (st.pressed.as_ref() == Some(&hit)) as u8 as f32;
        crate::prefs::button(p, pm, x, mid, w, label, icon, fill, ink, k, dn, s);
    }
    hits.push((x, mid - 20.0, w, 40.0, hit));
    w
}

/// the button at the right end of a group's name (Clean up: Check again), smaller than a row's own;
/// `right` where it ends. How wide it is
#[allow(clippy::too_many_arguments)]
pub fn head_button(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, right: f32, mid: f32, a: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, s: f32) -> f32 {
    if kind != "small:Clean up" { return 0.0; }
    let (label, hit) = ("Check again", Hit::Set("about:do", "clean-check"));
    let w = p.width_k(label, 12.0 * s, 0) / s + 22.0 + 24.0;
    let x = right - w;
    if let Some(pm) = pm {
        let (_, _, highest, text, _, _) = tones(p);
        let plain = if crate::prefrail::drawn() { crate::prefrail::button_fill(p) } else { highest };
        let over = 0.08 * (st.hover.as_ref() == Some(&hit)) as u8 as f32 + 0.06 * (st.pressed.as_ref() == Some(&hit)) as u8 as f32;
        Painter::pill(pm, x * s, (mid - 14.0) * s, w * s, 28.0 * s, 9.0 * s, fade(crate::draw::lerp(plain, text, over), a));
        crate::cc::glyph_f(p, pm, "refresh", x + 11.0 + 8.0, mid, 15.0, fade(text, a), s, false);
        p.text_k(pm, label, (x + 11.0 + 22.0) * s, mid * s, 12.0 * s, fade(text, a), 0);
    }
    hits.push((x, mid - 16.0, w, 32.0, hit));
    w
}

// ── Dark mode, font & icons (Appearance.qml) ──

/// a colour's code
pub fn hex_of(c: (u8, u8, u8)) -> String { format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2) }
/// a colour picker beside a row's control: the setting it changes, before the control (else
/// after), whether see-through can be picked
pub fn colour_slot(key: &str) -> Option<(&'static str, bool, bool)> {
    match key {
        "border:active:mode" => Some(("border:active:a", false, true)),
        "border:inactive:mode" => Some(("border:inactive:a", false, true)),
        "border:active:solid" => Some(("border:active:a", false, true)),
        "border:inactive:solid" => Some(("border:inactive:a", false, true)),
        "border:active:angle" => Some(("border:active:b", true, true)),
        "border:inactive:angle" => Some(("border:inactive:b", true, true)),
        "dock.badgeColour" => Some(("colour:dock.badgeColour", false, false)),
        "dock.iconTint" => Some(("colour:dock.iconTint", false, false)),
        "icons.colour" => Some(("colour:icons.colour", false, false)),
        "dock.colour" => Some(("colour:dock.colour", false, false)),
        "dock.outlineColour" => Some(("colour:dock.outlineColour", false, false)),
        // (any colour besides the named ones: the picker writes its code in the same setting)
        "theme.shadow.colour" => Some(("colour:theme.shadow.colour", false, false)),
        "bar.vis.colour" => Some(("colour:bar.vis.colour", false, false)),
        "bar.vis.colour2" => Some(("colour:bar.vis.colour2", false, false)),
        "bar.powerColour" => Some(("colour:bar.powerColour", false, false)),
        "gaming.hud.colour" => Some(("colour:gaming.hud.colour", false, false)),
        "gaming.pad.colour" => Some(("colour:gaming.pad.colour", false, false)),
        "gaming.pad.trailColour" => Some(("colour:gaming.pad.trailColour", false, false)),
        // (a second or third power button's own: "bar.powerColour2")
        k if k.strip_prefix("bar.powerColour").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => Some((crate::prefs::intern(&format!("colour:{k}")), false, false)),
        // (a code typed in a box: the picker before it)
        "theme.goodbyeInkHex" => Some(("colour:theme.goodbyeInkHex", true, false)),
        "login.accent" => Some(("colour:login.accent", true, false)),
        _ => None,
    }
}

/// a colour setting's value as a code: a code as it is, a named one (or none: the accent) as the
/// theme shows it now
pub fn colour_code(p: &Painter, v: &str) -> String {
    if v.starts_with('#') && crate::cpick::parse(v).is_some() { return v.to_string(); }
    let c = &p.colors;
    let col = match v {
        "black" => return "#000000".into(),
        "white" => return "#ffffff".into(),
        "ink" | "text" => c.text,
        "red" => c.m("error", (255, 180, 171), 1.0),
        "primary" | "secondary" | "tertiary" => c.m(v, (160, 160, 160), 1.0),
        _ => c.accent,
    };
    // (the palette's colours are in the buffers' order: blue first)
    format!("#{:02x}{:02x}{:02x}", (col.blue() * 255.0).round() as u8, (col.green() * 255.0).round() as u8, (col.red() * 255.0).round() as u8)
}

/// a row with a + after its control (a font from files, an icon pack or a cursor theme from a folder): what it does
pub fn plus(page: &str, title: &str) -> Option<&'static str> {
    match (page, title) { ("Appearance", "Font") => Some("look.addfonts"), ("Appearance", "Cursor") => Some("look.addcursors"), _ => None }
}
/// a row with a small bare button before its control (a sound's Play): its icon and what it does
pub fn before(key: &str) -> Option<(&'static str, &'static str)> {
    if let Some(e) = key.strip_prefix("sndev:") { return SOUND_EVENTS.iter().find(|x| x.0 == e).map(|x| ("play_arrow", crate::prefs::intern(&format!("snd.hear:{}", x.0)))); }
    None
}

// ── Fastfetchlings (Fastfetch.qml): each preset a card with what a terminal would show ──

/// a run of text in a preview line: its words, its colour (None: the text colour), bold
type Run = (String, Option<(u8, u8, u8)>, bool);
#[derive(Clone)]
pub struct FfPreset { pub name: String, pub active: bool, pub image: bool, pub ascii: bool,
    /// its logo is what a command prints (any size): its card keeps one size
    pub command: bool,
    /// the Pokémon its card goes through, one after another (Pokes)
    pub sprites: std::sync::Arc<Vec<tiny_skia::Pixmap>>,
    /// the systems whose logos it shows side by side (fastfetch's names), in order; none: not that
    pub distros: Vec<String>,
    pub size: String, pub lines: Vec<Vec<Run>>, pub path: String, pub pic: Option<std::sync::Arc<tiny_skia::Pixmap>> }
/// the preview's height on a card whose logo a command draws: 27 lines, the tallest sprites whole
const FF_FIXED_H: f32 = 430.0;
/// …and with Pokémon on it: as tall as the other cards, the biggest one (52 x 52) whole
const FF_POKES_H: f32 = 232.0;
const FF_POKE_FOR: f32 = 3.5;
/// how big the Pokémon is in a terminal (`monolith pokes`, pokes_size.py): its name in the settings,
/// and on its button
const POKE_SIZES: [(&str, &str); 4] = [("small", "Small"), ("normal", "Normal"), ("large", "Large"), ("huge", "Huge")];
fn poke_size() -> String {
    crate::prefs::load()["fastfetch"]["pokesSize"].as_str().filter(|z| POKE_SIZES.iter().any(|k| k.0 == *z)).unwrap_or("normal").to_string()
}
/// when the Pokémon began, and the one last drawn (None: none on screen)
static FF_POKE: std::sync::Mutex<(Option<std::time::Instant>, Option<usize>, usize)> = std::sync::Mutex::new((None, None, 0));
fn ff_poke_now(n: usize) -> usize {
    let mut g = FF_POKE.lock().unwrap_or_else(|e| e.into_inner());
    let t = g.0.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32();
    let i = if draw_still() { 0 } else { (t / FF_POKE_FOR) as usize % n.max(1) };
    (g.1, g.2) = (Some(i), n);
    i
}
fn draw_still() -> bool { !crate::draw::animations_on() }
/// a card with Pokémon was on screen when Settings was drawn last, and it's the next one's turn
pub fn ff_poke_due() -> bool {
    let g = FF_POKE.lock().unwrap_or_else(|e| e.into_inner());
    let (Some(t), Some(i), n) = *g else { return false };
    n > 1 && !draw_still() && (t.elapsed().as_secs_f32() / FF_POKE_FOR) as usize % n != i
}
/// Settings about to be drawn: none on screen till one is
pub fn ff_poke_gone() { FF_POKE.lock().unwrap_or_else(|e| e.into_inner()).1 = None; }
/// fastfetch.py's sprites as pictures
fn ff_sprites(v: &Value) -> Vec<tiny_skia::Pixmap> {
    use base64::Engine;
    v.as_array().into_iter().flatten().filter_map(|x| {
        let (w, h) = (x["w"].as_u64()? as u32, x["h"].as_u64()? as u32);
        if w == 0 || h == 0 || w > 200 || h > 200 { return None; }
        let mut px = base64::engine::general_purpose::STANDARD.decode(x["px"].as_str()?).ok()?;
        // (the canvas's order: blue first)
        for q in px.chunks_exact_mut(4) { q.swap(0, 2); }
        tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w, h)?)
    }).collect()
}
/// Reload pressed: the next list asks for a new random Pokémon (else the last one is kept)
pub static FF_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the picture shown beside a preview, read small (#602: only "it has one" was kept)
const FF_PIC: u32 = 192;
#[derive(Default, Clone)]
pub struct Ff { asked: bool, pub loaded: bool, pub list: Vec<FfPreset>, pub pictures: bool, pub armed: Option<(String, std::time::Instant)>,
    /// the preset whose logos are being picked (its card shows the tiles)
    pub picking: Option<String>,
    /// every logo name this fastfetch has (asked once)
    pub known: std::sync::Arc<Vec<String>>,
    /// the preset whose ASCII list is open (its card shows the kept arts)
    pub arting: Option<String>,
    /// the ASCII arts kept: every file picked, until it's deleted
    pub arts: std::sync::Arc<Vec<FfArt>>,
    /// Monolith's own presets that were deleted: they can be brought back
    pub gone: Vec<String> }
/// one of Monolith's own presets was deleted: its row to bring it back shows
pub fn ff_gone(_: &Value) -> bool { ff(|f| !f.gone.is_empty()) }
/// an ASCII art kept in the list: its title, its first lines, the presets showing it
#[derive(Clone, Default)]
pub struct FfArt { pub title: String, pub lines: Vec<String>, pub uses: Vec<String> }
pub static FF: std::sync::Mutex<Option<Ff>> = std::sync::Mutex::new(None);
fn ff<R>(f: impl FnOnce(&mut Ff) -> R) -> R { let mut g = FF.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(|| Ff { pictures: true, ..Default::default() })) }
/// the preview's coloured text out of fastfetch.py's HTML (<span style="color:#…"><b>…</b></span>)
fn ff_parse(html: &str) -> Vec<Vec<Run>> {
    let unesc = |t: &str| t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&amp;", "&");
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    let (mut colours, mut bold): (Vec<Option<(u8, u8, u8)>>, u32) = (Vec::new(), 0);
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>').unwrap_or(r.len());
            let tag = &r[..end];
            if tag.starts_with("span") {
                let c = tag.find("color:#").and_then(|i| tag.get(i + 7..i + 13)).filter(|h| h.is_ascii()).and_then(|h| Some((u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?)));
                colours.push(c);
            } else if tag == "/span" { colours.pop(); }
            else if tag == "b" { bold += 1; } else if tag == "/b" { bold = bold.saturating_sub(1); }
            rest = &r[(end + 1).min(r.len())..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let text = unesc(&rest[..end]);
        let colour = colours.iter().rev().flatten().next().copied();
        for (k, part) in text.split('\n').enumerate() {
            if k > 0 { lines.push(Vec::new()); }
            if !part.is_empty() { if let Some(l) = lines.last_mut() { l.push((part.to_string(), colour, bold > 0)); } }
        }
        rest = &rest[end..];
    }
    while lines.last().is_some_and(|l| l.is_empty()) { lines.pop(); }
    while lines.first().is_some_and(|l| l.is_empty()) { lines.remove(0); }
    lines
}
/// each list asked for: only the newest one's answer is shown. An older, slower one put the old
/// "in use" mark back after a newer pick (#606)
static FF_ASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn ff_load() {
    let n = FF_ASK.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let Some(d) = crate::helper::shell_dir() else { return };
        let own = crate::prefs::load()["fastfetch"]["defaultColors"].as_bool() == Some(true);
        let out = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("list").env("MONOLITH_FF_DEFAULTS", if own { "1" } else { "0" }).env("MONOLITH_FF_FRESH", if FF_FRESH.swap(false, std::sync::atomic::Ordering::SeqCst) { "1" } else { "0" }).stderr(std::process::Stdio::null()).output().map(|o| o.stdout).unwrap_or_default();
        let v: Value = serde_json::from_slice(&out).unwrap_or_default();
        let pic_of = |i: &str| -> Option<std::sync::Arc<tiny_skia::Pixmap>> {
            let i = if let Some(r) = i.strip_prefix("~/") { format!("{}/{r}", std::env::var("HOME").unwrap_or_default()) } else { i.to_string() };
            let px = crate::wall::render(&std::path::PathBuf::from(i), FF_PIC, FF_PIC)?;
            tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(FF_PIC, FF_PIC)?).map(std::sync::Arc::new)
        };
        let list = v.as_array().into_iter().flatten().filter_map(|x| { let img = x["image"].as_str().unwrap_or(""); Some(FfPreset { name: x["name"].as_str()?.to_string(), active: x["active"].as_bool() == Some(true), distros: x["distros"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(String::from)).collect(), image: !img.is_empty(), ascii: x["ascii"].as_bool() == Some(true), command: x["command"].as_bool() == Some(true), sprites: std::sync::Arc::new(ff_sprites(&x["sprites"])), size: x["size"].as_str().unwrap_or("").to_string(), lines: ff_parse(x["html"].as_str().unwrap_or("")), path: x["path"].as_str().unwrap_or("").to_string(), pic: if img.is_empty() { None } else { pic_of(img) } }) }).collect();
        let pics = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("support").output().map(|o| String::from_utf8_lossy(&o.stdout).trim() != "no").unwrap_or(true);
        // (the logos this fastfetch has, for the picker: asked once)
        if ff(|f| f.known.is_empty()) {
            let known: Vec<String> = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("logos").stderr(std::process::Stdio::null()).output().ok()
                .and_then(|o| serde_json::from_slice::<Vec<String>>(&o.stdout).ok()).unwrap_or_default();
            if !known.is_empty() { ff(|f| f.known = std::sync::Arc::new(known)); }
        }
        // (the ASCII arts kept, for their list)
        let arts: Vec<FfArt> = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("asciis").stderr(std::process::Stdio::null()).output().ok()
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default().iter()
            .filter_map(|a| Some(FfArt { title: a["title"].as_str()?.to_string(),
                lines: a["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect(),
                uses: a["uses"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect() })).collect();
        let gone: Vec<String> = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("missing").stderr(std::process::Stdio::null()).output().ok()
            .and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
        if FF_ASK.load(std::sync::atomic::Ordering::SeqCst) != n { return; }
        ff(|f| { f.gone = gone; f.list = list; f.loaded = true; f.pictures = pics; f.arts = std::sync::Arc::new(arts); });
        redraw_listed();
    });
}
/// fastfetch.py with these words, then the presets read again
/// (one at a time, in the order asked: two quick ones wrote the same file and its measuring file
/// together, and could end the wrong way round. And one that failed says so (#601))
pub fn ff_run(args: Vec<String>) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    std::thread::spawn(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = crate::helper::shell_dir() {
            let own = crate::prefs::load()["fastfetch"]["defaultColors"].as_bool() == Some(true);
            let out = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).args(&args).env("MONOLITH_FF_DEFAULTS", if own { "1" } else { "0" }).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).output();
            let why = match &out { Ok(o) if o.status.success() => None, Ok(o) => Some(String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()), Err(e) => Some(e.to_string()) };
            if let Some(why) = why {
                let what = args.first().map(String::as_str).unwrap_or("");
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", &crate::i18n::trf("Fastfetch: that didn't work ({})", &[&what]), &why]).spawn());
            }
        }
        ff_load();
    });
}
/// how many terminal cells a character takes (as fastfetch.py's grid counts them): 0 for an
/// accent that sits on the letter before, 2 for a wide one (CJK, emoji)
fn cell_width(ch: char) -> usize {
    let c = ch as u32;
    if matches!(c, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F | 0x200D | 0xFE0E | 0xFE0F) { return 0; }
    if matches!(c, 0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD) { return 2; }
    1
}
/// fastfetch's name for one of the shell's logos (desk::LOGOS's key), if this fastfetch has it
fn ff_logo_name(key: &str, known: &[String]) -> Option<&'static str> {
    let k = match key { "aosc" => "aoscos", "tux" => "linux", "illumos" => "openindiana", k => crate::desk::LOGOS.iter().find(|l| l.0 == k)?.0 };
    known.iter().any(|n| n == k).then_some(k)
}
/// the logos picker of a preset's card opened, or shut if it's that one's already
pub fn ff_pick(name: &str) { ff(|f| { f.picking = if f.picking.as_deref() == Some(name) { None } else { Some(name.to_string()) }; f.arting = None; }); }
/// the ASCII list of a preset's card opened, or shut if it's that one's already (the logos
/// picker shut: one at a time)
pub fn ff_arts(name: &str) { ff(|f| { f.arting = if f.arting.as_deref() == Some(name) { None } else { Some(name.to_string()) }; f.picking = None; }); }
/// a logo's tile clicked in the picker: in the preset's row of logos if it wasn't (at its end,
/// six at most), out of it if it was; what `fastfetch.py distros` is run with
pub fn ff_toggle_distro(name: &str, logo: &str) -> Option<Vec<String>> {
    ff(|f| {
        let pr = f.list.iter_mut().find(|p| p.name == name)?;
        if let Some(i) = pr.distros.iter().position(|d| d == logo) { pr.distros.remove(i); }
        else if pr.distros.len() < 6 { pr.distros.push(logo.to_string()); }
        else { return None; }
        let mut args = vec!["distros".to_string(), name.to_string()];
        args.extend(pr.distros.iter().cloned());
        Some(args)
    })
}
/// a preset's own file, as the list said it
pub fn ff_path(name: &str) -> Option<String> { ff(|f| f.list.iter().find(|p| p.name == name).map(|p| p.path.clone()).filter(|p| !p.is_empty())) }
/// Delete pressed once: it asks "Sure?" for four seconds
pub fn ff_arm(name: &str) -> bool {
    ff(|f| {
        if f.armed.as_ref().is_some_and(|a| a.0 == name && a.1.elapsed().as_secs() < 4) { f.armed = None; true }
        else { f.armed = Some((name.to_string(), std::time::Instant::now())); false }
    })
}
fn ff_now() -> Ff { if !ff(|f| std::mem::replace(&mut f.asked, true)) { ff_load(); } ff(|f| f.clone()) }

/// the presets as cards: its name and buttons, a picture's size, then what a terminal shows
fn ff_cards(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let f = ff_now();
    let mut pm = pm;
    let (container, _, highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let lowest = stage_fill(p, &st.v);
    if f.list.is_empty() {
        if let Some(pm) = pm { p.text_k(pm, if f.loaded { "No presets yet: New makes one" } else { "Loading the previews…" }, (x + crate::prefrail::in_()) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let mut yy = y;
    for pr in &f.list {
        // (an ASCII logo wider than the box is written smaller till it fits: of four systems'
        // logos side by side only three showed, cut at the box's edge)
        let size = if pr.ascii && !pr.image {
            let widest = pr.lines.iter().map(|l| l.iter().flat_map(|r| r.0.chars()).map(cell_width).sum::<usize>()).max().unwrap_or(0).max(1) as f32;
            ((w - 28.0 - 24.0) / (widest * p.mono_k().1.max(0.3))).clamp(4.0, 11.0)
        } else { 11.0 };
        let lh = 15.0 * size / 11.0;
        // (its logos being picked: the tiles between the buttons and the preview)
        let picking = f.picking.as_deref() == Some(pr.name.as_str());
        // (the row under the buttons that says what its logo is: there while picking too, so the
        // tiles don't move down under the pointer at the first one picked)
        let pic_row = if pr.image || pr.ascii || picking || !pr.sprites.is_empty() { 44.0 } else { 0.0 };
        // (a logo a command draws: one big size always. Each Pokémon is another height, and the
        // card with its buttons moved as they changed)
        let pv_h = if !pr.sprites.is_empty() { FF_POKES_H } else if pr.command { FF_FIXED_H } else { (pr.lines.len() as f32 * lh + 24.0).min(360.0) };
        let tiles: Vec<(&'static str, &'static str, char)> = if picking { crate::desk::LOGOS.iter().filter_map(|l| ff_logo_name(l.0, &f.known).map(|n| (n, l.1, l.2))).collect() } else { Vec::new() };
        let (tw, th, tgap) = (96.0f32, 62.0f32, 6.0f32);
        let tcols = (((w - 28.0) + tgap) / (tw + tgap)).floor().max(2.0) as usize;
        let tcw = ((w - 28.0) - (tcols - 1) as f32 * tgap) / tcols as f32;
        // (its ASCII list open: a tile for each art kept, and one to add a file)
        let arting = f.arting.as_deref() == Some(pr.name.as_str());
        let (aw, ah) = (150.0f32, 112.0f32);
        let acols = (((w - 28.0) + tgap) / (aw + tgap)).floor().max(1.0) as usize;
        let acw = ((w - 28.0) - (acols - 1) as f32 * tgap) / acols as f32;
        let pick_h = if arting { 26.0 + (f.arts.len() + 1).div_ceil(acols) as f32 * (ah + tgap) + 4.0 }
            else if !picking { 0.0 } else if tiles.is_empty() { 30.0 } else { 26.0 + tiles.len().div_ceil(tcols) as f32 * (th + tgap) + 4.0 };
        let card_h = 10.0 + 40.0 + pic_row + pick_h + 8.0 + pv_h + 12.0;
        let name = crate::prefs::intern(&pr.name);
        if let Some(pm) = pm.as_deref_mut() {
            crate::prefs::boxed(pm, x, yy, w, card_h, 16.0, if pr.active { acc_box } else { container }, if pr.active { 2.0 } else { 0.0 }, accent, s);
        }
        // (its buttons, from the right: Delete, Copy, Edit, Picture…, Use)
        let armed = f.armed.as_ref().is_some_and(|a| a.0 == pr.name && a.1.elapsed().as_secs() < 4);
        let mut btns: Vec<(&str, &str, bool, Hit)> = Vec::new();
        if !pr.active { btns.push(("Use", "", true, Hit::Set("ff:use", name))); }
        // (no pictures in this fastfetch: not offered, and said on a card that has one (#599))
        if f.pictures { btns.push((if pr.image { "Change picture" } else { "Picture…" }, "image", false, Hit::Set("ff:picture", name))); }
        // (your own ASCII art from a text file: any fastfetch shows it)
        // (it opens the list of the arts kept: each file picked stays there until it's deleted)
        btns.push((if arting { "Done" } else { "ASCII…" }, "notes", arting, Hit::Set("ff:arts", name)));
        // (the logos of the systems you pick, side by side: fastfetch's own, in their colours)
        btns.push((if picking { "Done" } else { "Distros…" }, "grid_view", picking, Hit::Set("ff:distros", name)));
        btns.push(("Edit", "edit", false, Hit::Set("ff:edit", name)));
        btns.push(("Copy", "content_copy", false, Hit::Set("ff:copy", name)));
        if !pr.active { btns.push((if armed { "Sure?" } else { "Delete" }, "", false, Hit::Set("ff:delete", name))); }
        // (The buttons and the name share the row. Too many to fit beside the name: Edit and Copy
        // are their pictures alone, then Delete too and the long labels short; the name is cut
        // with … only when even that isn't enough. The buttons ran over the name)
        let name_w = p.width_k(&pr.name, 16.0 * s, 5) / s;
        let room = w - 28.0 - 12.0;
        fn short<'a>(tier: u8, label: &'a str, icon: &'a str, hit: &Hit) -> (&'a str, &'a str) {
            let key = match hit { Hit::Set(k, _) => *k, _ => "" };
            match (tier, key) {
                (1.., "ff:edit" | "ff:copy") => ("", icon),
                (2.., "ff:delete") if label == "Delete" => ("", "delete"),
                (2.., "ff:picture") => ("Picture", icon),
                (2.., "ff:arts") if label != "Done" => ("ASCII", icon),
                _ => (label, icon),
            }
        }
        let mut tier = 0u8;
        loop {
            let total: f32 = btns.iter().map(|(l, i, _, h)| { let (l, i) = short(tier, l, i, h); crate::prefs::button_w(p, l, i, s) + 6.0 }).sum::<f32>() - 6.0;
            if total + name_w <= room || tier == 2 { break; }
            tier += 1;
        }
        let btns: Vec<(&str, &str, bool, Hit)> = btns.into_iter().map(|(l, i, prim, h)| { let (l, i) = short(tier, l, i, &h); (l, i, prim, h) }).collect();
        let btns_w: f32 = btns.iter().map(|(l, i, _, _)| crate::prefs::button_w(p, l, i, s) + 6.0).sum::<f32>() - 6.0;
        if let Some(pm) = pm.as_deref_mut() {
            let shown = p.fit(&pr.name, 16.0 * s, 5, (room - btns_w).max(40.0) * s);
            p.text_k(pm, &shown, (x + 14.0) * s, (yy + 10.0 + 20.0) * s, 16.0 * s, if pr.active { p.colors.m("on_primary_container", (230, 230, 240), 1.0) } else { text }, 5);
        }
        let mut bx = x + w - 14.0;
        for (label, icon, primary, hit) in btns.iter().rev() {
            let bw = crate::prefs::button_w(p, label, icon, s);
            bx -= bw;
            if let Some(pm) = pm.as_deref_mut() {
                let hk = (st.hover.as_ref() == Some(hit)) as u8 as f32;
                crate::prefs::button(p, pm, bx, yy + 10.0 + 20.0, bw, label, icon, if *primary { accent } else { highest }, if *primary { on_accent } else { text }, hk, 0.0, s);
            }
            hits.push((bx, yy + 10.0, bw, 40.0, hit.clone()));
            bx -= 6.0;
        }
        // (picking, nothing picked yet: the row says so)
        if picking && !pr.ascii && !pr.image {
            let ry = yy + 10.0 + 40.0 + 4.0 + 20.0;
            if let Some(pm) = pm.as_deref_mut() {
                crate::cc::glyph_f(p, pm, "grid_view", x + 14.0 + 9.0, ry, 18.0, sub, s, false);
                p.text_k(pm, "No logos picked yet: the preset's own logo shows", (x + 14.0 + 26.0) * s, ry * s, 12.0 * s, sub, 0);
            }
        }
        // (your own ASCII art: back to the preset's logo from before)
        if pr.ascii && !pr.image {
            let ry = yy + 10.0 + 40.0 + 4.0 + 20.0;
            if let Some(pm) = pm.as_deref_mut() {
                crate::cc::glyph_f(p, pm, "notes", x + 14.0 + 9.0, ry, 18.0, sub, s, false);
                let kept = f.arts.iter().find(|a| a.uses.iter().any(|u| u == &pr.name)).map(|a| a.title.as_str());
                let what = if let (true, Some(t)) = (pr.distros.is_empty(), kept) { crate::i18n::trf("ASCII art: {}", &[&t]) } else if pr.distros.is_empty() { "Your own ASCII art".to_string() } else {
                    let names: Vec<&str> = pr.distros.iter().map(|d| crate::desk::LOGOS.iter().find(|l| l.0 == d || ff_logo_name(l.0, &f.known) == Some(d.as_str())).map_or(d.as_str(), |l| l.1)).collect();
                    crate::i18n::trf("The logos of {}", &[&names.join(", ")])
                };
                let bw0 = crate::prefs::button_w(p, "Back to text", "text_fields", s);
                let what = p.fit(&what, 12.0 * s, 0, (w - 28.0 - 26.0 - bw0 - 12.0) * s);
                p.text_k(pm, &what, (x + 14.0 + 26.0) * s, ry * s, 12.0 * s, sub, 0);
            }
            let bw = crate::prefs::button_w(p, "Back to text", "text_fields", s);
            let bx = x + w - 14.0 - bw;
            if let Some(pm) = pm.as_deref_mut() { crate::prefs::button(p, pm, bx, ry, bw, "Back to text", "text_fields", highest, text, (st.hover.as_ref() == Some(&Hit::Set("ff:text", name))) as u8 as f32, 0.0, s); }
            hits.push((bx, ry - 20.0, bw, 40.0, Hit::Set("ff:text", name)));
        }
        // (a Pokémon: how big it is)
        if !pr.sprites.is_empty() && !picking && !pr.ascii && !pr.image {
            let ry = yy + 10.0 + 40.0 + 4.0 + 20.0;
            let now = poke_size();
            let n = POKE_SIZES.len();
            let cw = 72.0f32;
            let bx = x + w - 14.0 - n as f32 * (cw + 4.0) + 4.0;
            if let Some(pm) = pm.as_deref_mut() {
                crate::cc::glyph_f(p, pm, "sports_baseball", x + 14.0 + 9.0, ry, 18.0, sub, s, false);
                let what = p.fit(crate::i18n::tr("Pokémon size"), 12.0 * s, 0, (bx - x - 40.0 - 12.0) * s);
                p.text_k(pm, &what, (x + 14.0 + 26.0) * s, ry * s, 12.0 * s, sub, 0);
            }
            for (k, (id, label)) in POKE_SIZES.iter().enumerate() {
                let cx = bx + k as f32 * (cw + 4.0);
                let on = now == *id;
                let hit = Hit::Set("fastfetch.pokesSize", id);
                let over = st.hover.as_ref() == Some(&hit);
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, cx * s, (ry - 16.0) * s, cw * s, 32.0 * s, 10.0 * s, if on { accent } else { highest });
                    if over && !on { Painter::pill(pm, cx * s, (ry - 16.0) * s, cw * s, 32.0 * s, 10.0 * s, crate::draw::c(255, 255, 255, 14)); }
                    let label = p.fit(crate::i18n::tr(label), 11.0 * s, 0, (cw - 8.0) * s);
                    let tw = p.width(&label, 11.0 * s) / s;
                    p.text_k(pm, &label, (cx + (cw - tw) / 2.0) * s, ry * s, 11.0 * s, if on { on_accent } else { text }, 0);
                }
                hits.push((cx, ry - 16.0, cw, 32.0, hit));
            }
        }
        // (a picture logo: its size, and back to the text one)
        if pr.image {
            let ry = yy + 10.0 + 40.0 + 4.0 + 20.0;
            if let Some(pm) = pm.as_deref_mut() {
                crate::cc::glyph_f(p, pm, if f.pictures { "image" } else { "warning" }, x + 14.0 + 9.0, ry, 18.0, sub, s, false);
                p.text_k(pm, if f.pictures { "Picture logo" } else { "This fastfetch can't show pictures: use Back to text" }, (x + 14.0 + 26.0) * s, ry * s, 12.0 * s, sub, 0);
            }
            let bw = crate::prefs::button_w(p, "Back to text", "text_fields", s);
            let bx = x + w - 14.0 - bw;
            if let Some(pm) = pm.as_deref_mut() { crate::prefs::button(p, pm, bx, ry, bw, "Back to text", "text_fields", highest, text, (st.hover.as_ref() == Some(&Hit::Set("ff:text", name))) as u8 as f32, 0.0, s); }
            hits.push((bx, ry - 20.0, bw, 40.0, Hit::Set("ff:text", name)));
            for (k, (id, label)) in [("small", "Small"), ("medium", "Medium"), ("large", "Large")].iter().enumerate().filter(|_| f.pictures) {
                let cw = 72.0;
                let cx = bx - 10.0 - (3 - k) as f32 * (cw + 4.0);
                let on = pr.size == *id;
                let hit = Hit::Set("ff:size", crate::prefs::intern(&format!("{}\u{1f}{id}", pr.name)));
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, cx * s, (ry - 16.0) * s, cw * s, 32.0 * s, 10.0 * s, if on { accent } else { highest });
                    let tw = p.width(label, 11.0 * s) / s;
                    p.text_k(pm, label, (cx + (cw - tw) / 2.0) * s, ry * s, 11.0 * s, if on { on_accent } else { text }, 0);
                }
                hits.push((cx, ry - 16.0, cw, 32.0, hit));
            }
        }
        // (the picker: a tile for each system fastfetch has a logo of; the ones picked lit, with
        // their place in the row)
        if picking {
            let py = yy + 10.0 + 40.0 + pic_row + 4.0;
            let on_box = p.colors.m("on_primary_container", (230, 230, 240), 1.0);
            let high = p.colors.m("surface_container_high", (40, 40, 44), 1.0);
            if let Some(pm) = pm.as_deref_mut() {
                let note = if tiles.is_empty() { "fastfetch isn't installed, or lists no logos" } else if pr.distros.len() >= 6 { "Six at most: click one that's lit to take it out" } else { "Click the systems to show, in the order you want them (click again to take one out)" };
                p.text_k(pm, note, (x + 14.0 + 2.0) * s, (py + 11.0) * s, 11.5 * s, sub, 0);
                let cs: Vec<char> = tiles.iter().map(|t| t.2).collect();
                p.logos_ready(&cs, 22.0 * s);
            }
            for (i, (key, label, g)) in tiles.iter().enumerate() {
                let (cx, cy) = (x + 14.0 + (i % tcols) as f32 * (tcw + tgap), py + 26.0 + (i / tcols) as f32 * (th + tgap));
                let at = pr.distros.iter().position(|d| d == key);
                let hit = Hit::Set("ff:distro", crate::prefs::intern(&format!("{}\u{1f}{key}", pr.name)));
                if let Some(pm) = pm.as_deref_mut() {
                    let hov = st.hover.as_ref() == Some(&hit);
                    crate::prefs::boxed(pm, cx, cy, tcw, th, 12.0, if at.is_some() { acc_box } else if hov { highest } else { high }, if at.is_some() { 2.0 } else { 0.0 }, accent, s);
                    let gs = g.to_string();
                    let px = 22.0 * s;
                    let gw = p.width_k(&gs, px, 4);
                    p.text_k(pm, &gs, (cx + tcw / 2.0) * s - gw / 2.0, (cy + 23.0) * s, px, if at.is_some() { on_box } else { accent }, 4);
                    let l = p.fit(label, 10.5 * s, 0, (tcw - 10.0) * s);
                    let lw = p.width(&l, 10.5 * s);
                    p.text_k(pm, &l, (cx + tcw / 2.0) * s - lw / 2.0, (cy + 48.0) * s, 10.5 * s, if at.is_some() { on_box } else { text }, 0);
                    // (its place in the row, at the tile's corner)
                    if let Some(n) = at {
                        Painter::pill(pm, (cx + tcw - 22.0) * s, (cy + 5.0) * s, 17.0 * s, 17.0 * s, 8.5 * s, accent);
                        let t = (n + 1).to_string();
                        let nw = p.width_k(&t, 10.5 * s, 5);
                        p.text_k(pm, &t, (cx + tcw - 13.5) * s - nw / 2.0, (cy + 13.5) * s, 10.5 * s, on_accent, 5);
                    }
                }
                hits.push((cx, cy, tcw, th, hit));
            }
        }
        // (the ASCII list: "Add a file…" first, then each art kept, the one this preset shows lit;
        // its × deletes it from the list, asked twice)
        if arting {
            let py = yy + 10.0 + 40.0 + pic_row + 4.0;
            let on_box = p.colors.m("on_primary_container", (230, 230, 240), 1.0);
            let high = p.colors.m("surface_container_high", (40, 40, 44), 1.0);
            let red = p.colors.m("error", (220, 90, 90), 1.0);
            if let Some(pm) = pm.as_deref_mut() {
                let note = if f.arts.is_empty() { "No ASCII art kept yet: add a text file, it stays here until you delete it" } else { "Click one to show it. Every file you add stays here until you delete it (×)" };
                p.text_k(pm, note, (x + 14.0 + 2.0) * s, (py + 11.0) * s, 11.5 * s, sub, 0);
            }
            let (mono, cell_k) = p.mono_k();
            for i in 0..=f.arts.len() {
                let (cx, cy) = (x + 14.0 + (i % acols) as f32 * (acw + tgap), py + 26.0 + (i / acols) as f32 * (ah + tgap));
                if i == 0 {
                    let hit = Hit::Set("ff:ascii", name);
                    if let Some(pm) = pm.as_deref_mut() {
                        let hov = st.hover.as_ref() == Some(&hit);
                        crate::prefs::boxed(pm, cx, cy, acw, ah, 12.0, if hov { highest } else { high }, 0.0, accent, s);
                        crate::cc::glyph_f(p, pm, "add", cx + acw / 2.0, cy + ah / 2.0 - 10.0, 26.0, accent, s, false);
                        let l = "Add a file…";
                        let lw = p.width(l, 11.5 * s);
                        p.text_k(pm, l, (cx + acw / 2.0) * s - lw / 2.0, (cy + ah / 2.0 + 18.0) * s, 11.5 * s, text, 0);
                    }
                    hits.push((cx, cy, acw, ah, hit));
                    continue;
                }
                let art = &f.arts[i - 1];
                let on = art.uses.iter().any(|u| u == &pr.name) && pr.ascii;
                let hit = Hit::Set("ff:artuse", crate::prefs::intern(&format!("{}\u{1f}{}", pr.name, art.title)));
                let del = Hit::Set("ff:artdel", crate::prefs::intern(&art.title));
                let armed = f.armed.as_ref().is_some_and(|a| a.0 == format!("art\u{1f}{}", art.title) && a.1.elapsed().as_secs() < 4);
                let (dx, dy, ds) = (cx + acw - 26.0, cy + 4.0, 22.0);
                if let Some(pm) = pm.as_deref_mut() {
                    let hov = st.hover.as_ref() == Some(&hit);
                    crate::prefs::boxed(pm, cx, cy, acw, ah, 12.0, if on { acc_box } else if hov { highest } else { high }, if on { 2.0 } else { 0.0 }, accent, s);
                    // (the art itself in the fixed-width font, as big as fits above its title (11 px
                    // at most, 4 at least: a wide one is cut at the edge), in the middle)
                    let (bw, bh) = (acw - 16.0, ah - 34.0);
                    let rows = art.lines.len().max(1) as f32;
                    let widest = art.lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
                    let size = (bw / (widest * cell_k.max(0.3))).min(bh / (rows * 1.2)).clamp(4.0, 11.0);
                    let (cell, lh) = (cell_k * size, size * 1.2);
                    let cols = (bw / cell).floor().max(1.0) as usize;
                    let shown = ((bh / lh).floor() as usize).max(1);
                    let ox = cx + 8.0 + ((bw - widest.min(cols as f32) * cell) / 2.0).max(0.0);
                    let oy = cy + 8.0 + ((bh - rows.min(shown as f32) * lh) / 2.0).max(0.0);
                    let mut one = [0u8; 4];
                    for (k, line) in art.lines.iter().take(shown).enumerate() {
                        let ly = oy + k as f32 * lh + lh / 2.0;
                        for (c, ch) in line.chars().take(cols).enumerate() {
                            if ch != ' ' && !ch.is_control() { p.text_k(pm, ch.encode_utf8(&mut one), (ox + c as f32 * cell) * s, ly * s, size * s, if on { on_box } else { text }, mono); }
                        }
                    }
                    let l = p.fit(&art.title, 11.0 * s, 0, (acw - 16.0) * s);
                    p.text_k(pm, &l, (cx + 8.0) * s, (cy + ah - 12.0) * s, 11.0 * s, if on { on_box } else { sub }, 0);
                    // (the ×: red once pressed, a second press within four seconds deletes it)
                    let dh = st.hover.as_ref() == Some(&del);
                    if dh || armed || hov {
                        Painter::pill(pm, dx * s, dy * s, ds * s, ds * s, ds / 2.0 * s, if armed { red } else if dh { highest } else { high });
                        crate::cc::glyph_f(p, pm, if armed { "delete" } else { "close" }, dx + ds / 2.0, dy + ds / 2.0, 14.0, if armed { on_accent } else { text }, s, false);
                    }
                }
                // (the × first: it wins over the tile under it)
                hits.push((dx, dy, ds, ds, del));
                hits.push((cx, cy, acw, ah, hit));
            }
        }
        // what a terminal would show, in its colours
        if let Some(pm) = pm.as_deref_mut() {
            let (vx, vy, vw) = (x + 14.0, yy + 10.0 + 40.0 + pic_row + pick_h + 8.0, w - 28.0);
            crate::prefs::boxed(pm, vx, vy, vw, pv_h, 10.0, lowest, 0.0, lowest, s);
            // (as a terminal writes it: every letter in its own cell of one width, in the system's
            // fixed-width font. Written as running text in the shell's font, a logo's lines went
            // out of step with each other wherever that font's letters aren't one width (any font
            // but a fixed-width one), and the text beside the logo with them. A line longer than
            // the box stops at its edge)
            let (mono, cell_k) = p.mono_k();
            let cell = cell_k * size;
            // (its picture where a terminal puts it, the text beside it (#602))
            let pic_w = if let Some(pic) = &pr.pic {
                let side = (pv_h - 24.0).clamp(48.0, 120.0);
                let k = side * s / FF_PIC as f32;
                pm.draw_pixmap(0, 0, pic.as_ref().as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(k, k).post_translate((vx + 12.0) * s, (vy + 12.0) * s), None);
                side + 12.0
            } else if !pr.sprites.is_empty() {
                // (each in the same square, its middle in the middle; whole screen pixels a pixel)
                let side = pv_h - 24.0;
                let seen = (vy + pv_h) * s > 0.0 && vy * s < pm.height() as f32;
                let pic = &pr.sprites[if seen { ff_poke_now(pr.sprites.len()).min(pr.sprites.len() - 1) } else { 0 }];
                let big = pic.width().max(pic.height()) as f32;
                // (Huge fills the box, the others less of it: each size looks different, whatever Pokémon it is)
                let of = match poke_size().as_str() { "small" => 0.44, "large" => 0.8, "huge" => 1.0, _ => 0.62 };
                let k = (side * s / big.max(38.0) * of).max(1.0);
                let at = |v: f32, n: u32| ((v + 12.0 + side / 2.0) * s - n as f32 * k / 2.0).round();
                pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..Default::default() }, tiny_skia::Transform::from_scale(k, k).post_translate(at(vx, pic.width()), at(vy, pic.height())), None);
                side + 20.0
            } else { 0.0 };
            // (beside a Pokémon: the words in the middle of its height)
            let vy = if pr.sprites.is_empty() { vy } else { vy + ((pv_h - 24.0 - pr.lines.len() as f32 * lh) / 2.0).max(0.0) };
            let cols = ((vw - 24.0 - pic_w) / cell).floor().max(1.0) as usize;
            let mut one = [0u8; 4];
            for (k, line) in pr.lines.iter().enumerate() {
                let ly = vy + 12.0 + k as f32 * lh + lh / 2.0;
                if ly + lh / 2.0 > vy + pv_h - 6.0 { break; }
                let mut col_n = 0usize;
                'line: for (t, c, bold) in line {
                    let col = c.map_or(text, |(r, g, b)| crate::draw::c(r, g, b, 255));
                    for ch in t.chars() {
                        // (a terminal's cells: an accent on the letter before, a wide letter two
                        // (#605); bold drawn twice a hair apart, the columns kept (#604))
                        let cw = cell_width(ch);
                        let at = if cw == 0 { col_n.saturating_sub(1) } else { col_n };
                        if at >= cols { break 'line; }
                        if ch != ' ' && !ch.is_control() {
                            let gx = (vx + 12.0 + pic_w + at as f32 * cell) * s;
                            p.text_k(pm, ch.encode_utf8(&mut one), gx, ly * s, size * s, col, mono);
                            if *bold { p.text_k(pm, ch.encode_utf8(&mut one), gx + 0.6 * s, ly * s, size * s, col, mono); }
                        }
                        col_n += cw;
                    }
                }
            }
        }
        yy += card_h + 8.0;
    }
    yy - y - 8.0
}

// ── Style & colours → Edit colours ──

/// the editor open (Edit pressed)
pub static EDITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const SHELL_KEYS: &[(&str, &str)] = &[("base", "Background"), ("mantle", "Cards and panels"), ("surface0", "Rows and tiles"), ("surface1", "Buttons and tracks"), ("surface2", "Raised buttons"), ("text", "Text"), ("subtext0", "Quieter text"), ("mauve", "Accent"), ("red", "Warnings and errors")];
pub const APP_KEYS: &[(&str, &str)] = &[("crust", "Darkest shade"), ("overlay0", "Outlines"), ("overlay1", "Dim lines"), ("overlay2", "Faint text"), ("subtext1", "Second text"), ("maroon", "Deep red"), ("peach", "Orange"), ("yellow", "Yellow"), ("green", "Green"), ("teal", "Teal"), ("sky", "Sky"), ("sapphire", "Sapphire"), ("blue", "Blue"), ("lavender", "Lavender"), ("pink", "Pink"), ("flamingo", "Flamingo"), ("rosewater", "Rosewater")];
/// the wallpaper's colours (matugen's roles), as the shell paints with them, then the rest
pub const WALL_SHELL_KEYS: &[(&str, &str)] = &[("surface", "Background"), ("surface_container_low", "Cards and panels"), ("surface_container", "Rows and tiles"), ("surface_container_highest", "Buttons and tracks"), ("surface_container_high", "Raised buttons"), ("on_surface", "Text"), ("on_surface_variant", "Quieter text"), ("primary", "Accent"), ("on_primary", "Text on the accent"), ("primary_container", "Accent fills"), ("secondary_container", "Selected things"), ("error", "Warnings and errors")];
pub const WALL_APP_KEYS: &[(&str, &str)] = &[("secondary", "Second accent"), ("tertiary", "Third accent"), ("surface_container_lowest", "Darkest shade"), ("outline", "Outlines"), ("outline_variant", "Dim lines"), ("on_primary_container", "Text on accent fills"), ("on_secondary_container", "Text on selected things"), ("error_container", "Warning fills")];
/// the colours shown for a theme's key: the shell's, then the apps'
fn keys_of(key: &str) -> (&'static [(&'static str, &'static str)], &'static [(&'static str, &'static str)]) {
    if key.starts_with("wallpaper:") { (WALL_SHELL_KEYS, WALL_APP_KEYS) } else { (SHELL_KEYS, APP_KEYS) }
}
/// the preview's colours by what they are: background, card, row, button, text, quieter text, accent, warning
fn preview_keys(key: &str) -> [&'static str; 8] {
    if key.starts_with("wallpaper:") { ["surface", "surface_container_low", "surface_container", "surface_container_highest", "on_surface", "on_surface_variant", "primary", "error"] }
    else { ["base", "mantle", "surface0", "surface1", "text", "subtext0", "mauve", "red"] }
}
/// what the editor edits (kept until the settings change)
thread_local! {
    /// each colour's card in Edit colours, where it was last drawn (x, y, w, h)
    pub static SWATCH_AT: std::cell::RefCell<std::collections::HashMap<String, (f32, f32, f32, f32)>> = std::cell::RefCell::new(std::collections::HashMap::new());
}
pub fn swatch_at(k: &str) -> (f32, f32, f32, f32) { SWATCH_AT.with(|m| m.borrow().get(k).copied().unwrap_or((0.0, 0.0, 120.0, 36.0))) }

pub fn edit_theme(v: &Value) -> Option<(String, serde_json::Map<String, Value>, serde_json::Map<String, Value>)> {
    use std::cell::RefCell;
    thread_local! { static K: RefCell<(String, Option<(String, serde_json::Map<String, Value>, serde_json::Map<String, Value>)>)> = const { RefCell::new((String::new(), None)) }; }
    // (dark or light and the wallpaper's colours too: those are made again for a new wallpaper)
    let made = std::fs::metadata(format!("{}/next-palette.json", crate::makepal::state_dir())).and_then(|m| m.modified()).ok();
    let stamp = format!("{}{}{}{}{}{}{:?}", v["theme"]["style"], v["theme"]["palette"], v["theme"]["overrides"], v["theme"]["adjust"], v["theme"]["paletteFlip"], v["theme"]["mode"], made);
    K.with(|k| {
        let mut k = k.borrow_mut();
        if k.0 != stamp { *k = (stamp, crate::helper::shell_dir().and_then(|d| crate::makepal::editing(v, &d))); }
        k.1.clone()
    })
}
/// a colour of the theme being edited as its picker opens with it: its code as the picker writes
/// it, and whether the opacity bar is there (`base`, `raw`: the theme's own colours and as they are now)
pub fn theme_pick_of(base: &serde_json::Map<String, Value>, raw: &serde_json::Map<String, Value>, k: &str) -> (String, bool) {
    let s = |m: &serde_json::Map<String, Value>| m.get(k).and_then(|x| x.as_str()).map(String::from);
    let now = s(raw).unwrap_or_else(|| "#ffffff".into());
    let see = crate::cpick::theme_alpha(s(base).as_deref(), &now);
    (crate::cpick::theme_code(&now), see)
}
pub fn theme_pick(v: &Value, k: &str) -> (String, bool) {
    match edit_theme(v) { Some((_, base, raw)) => theme_pick_of(&base, &raw, k), None => ("#ffffff".into(), false) }
}
/// a theme's colour to paint with, read as the picker reads it: the see-through first (Qt's
/// #aarrggbb) and kept. It was read as #rrggbb and made solid: #80ff0000 was painted as
/// yellow-green, the picker showed see-through red (#979)
fn hexc3(t: &str) -> Option<tiny_skia::Color> { let (r, g, b, a) = crate::cpick::from_theme(t)?; Some(crate::draw::c((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8, (a * 255.0).round() as u8)) }
pub fn adjust_of(v: &Value, key: &str, what: &str) -> f32 { v["theme"]["adjust"][crate::makepal::adjust_key(key)][what].as_f64().unwrap_or(0.0) as f32 }

/// the colours being edited as they will be once let go: a track held (its value laid on), and the
/// colour open in the picker as it is now (both are only kept when let go)
fn live_colours(st: &Prefs, key: &str, raw: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    let mut live = raw.clone();
    if let Some((what, held, ..)) = st.adrag {
        let mut v = st.v.clone();
        let ak = crate::makepal::adjust_key(key);
        let mut adj = v["theme"]["adjust"].as_object().cloned().unwrap_or_default();
        let mut mine = adj.get(ak).and_then(|x| x.as_object()).cloned().unwrap_or_default();
        mine.insert(what.to_string(), serde_json::json!(held.round()));
        adj.insert(ak.to_string(), Value::Object(mine));
        if let Some(t) = v.get_mut("theme").and_then(|t| t.as_object_mut()) { t.insert("adjust".into(), Value::Object(adj)); }
        if let Some((_, _, r)) = crate::helper::shell_dir().and_then(|d| crate::makepal::editing(&v, &d)) { live = r; }
    }
    if let Some(c) = st.cpick.as_ref().filter(|c| c.key.starts_with("ovr:")) { live.insert(c.key[4..].to_string(), Value::String(crate::cpick::code_theme(&c.code()))); }
    live
}

/// how tall the little window in the edited colours is
const PREVIEW_H: f32 = 84.0;
/// a little window in the colours being edited: its background, a card with a row on it, text,
/// quieter text, a button, the accent with its text, a warning
fn preview(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, key: &str, live: &serde_json::Map<String, Value>) {
    let (_, high, highest, text, sub, accent) = tones(p);
    let k = preview_keys(key);
    let col = |n: &str, d: tiny_skia::Color| live.get(n).and_then(|x| x.as_str()).and_then(hexc3).unwrap_or(d);
    let (bg, card, row, button, ink, quiet, acc, warn) = (col(k[0], high), col(k[1], highest), col(k[2], highest), col(k[3], highest), col(k[4], text), col(k[5], sub), col(k[6], accent), col(k[7], accent));
    // (the accent's own ink: the wallpaper's says it, a theme's is black or white, whichever reads)
    let lum = |c: tiny_skia::Color| 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue();
    let on_acc = if key.starts_with("wallpaper:") { col("on_primary", text) } else if lum(acc) > 0.5 { crate::draw::c(24, 24, 28, 255) } else { tiny_skia::Color::WHITE };
    let h = PREVIEW_H;
    rrect(pm, x * s, y * s, w * s, h * s, 16.0 * s, bg);
    // (a card, a row on it: a dot of the accent, a line of text and a quieter one)
    let pad = crate::draw::pad_in(16.0, w, h, 12.0);
    let (cx, cy, cw, ch) = (x + pad, y + pad, ((w - 3.0 * pad) * 0.56).max(60.0), h - 2.0 * pad);
    rrect(pm, cx * s, cy * s, cw * s, ch * s, 12.0 * s, card);
    let rp = crate::draw::pad_in(12.0, cw, ch, 8.0);
    let (rx, ry, rw, rh) = (cx + rp, cy + rp, cw - 2.0 * rp, ch - 2.0 * rp);
    rrect(pm, rx * s, ry * s, rw * s, rh * s, 9.0 * s, row);
    let ip = crate::draw::pad_in(9.0, rw, rh, 8.0);
    let dot = (rh - 2.0 * ip).clamp(8.0, 22.0);
    rrect(pm, (rx + ip) * s, (ry + (rh - dot) / 2.0) * s, dot * s, dot * s, dot / 2.0 * s, acc);
    let tx = rx + ip + dot + 10.0;
    p.text_k(pm, "Aa", tx * s, (ry + rh / 2.0 - 1.0) * s, 13.0 * s, ink, 5);
    let lw = (rx + rw - ip - tx - 34.0).max(0.0);
    rrect(pm, (tx + 30.0) * s, (ry + rh / 2.0 - 7.0) * s, lw * s, 5.0 * s, 2.5 * s, ink);
    rrect(pm, (tx + 30.0) * s, (ry + rh / 2.0 + 3.0) * s, (lw * 0.6) * s, 5.0 * s, 2.5 * s, quiet);
    // (beside it: a button, the accent's button with its text, a warning)
    let bx = cx + cw + pad;
    let bw = (x + w - pad - bx).max(0.0);
    let bh = (ch - 8.0) / 2.0;
    let half = ((bw - 8.0) / 2.0).max(0.0);
    let aw = p.width("Aa", 12.0 * s) / s;
    rrect(pm, bx * s, cy * s, half * s, bh * s, bh / 2.0 * s, button);
    p.text_k(pm, "Aa", (bx + (half - aw) / 2.0) * s, (cy + bh / 2.0 - 1.0) * s, 12.0 * s, ink, 0);
    rrect(pm, (bx + half + 8.0) * s, cy * s, half * s, bh * s, bh / 2.0 * s, acc);
    p.text_k(pm, "Aa", (bx + half + 8.0 + (half - aw) / 2.0) * s, (cy + bh / 2.0 - 1.0) * s, 12.0 * s, on_acc, 5);
    let wy = cy + bh + 8.0;
    rrect(pm, bx * s, (wy + bh / 2.0 - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, warn);
    rrect(pm, (bx + 20.0) * s, (wy + bh / 2.0 - 2.5) * s, ((bw - 20.0) * 0.7).max(0.0) * s, 5.0 * s, 2.5 * s, quiet);
}

/// the whole theme turned at once: the colours as a strip, and hue, saturation, brightness and contrast
fn edit_whole(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let Some((key, base, raw)) = edit_theme(&st.v) else { return 0.0 };
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let adjusted = ["hue", "saturation", "brightness", "contrast"].iter().any(|a| adjust_of(&st.v, &key, a) != 0.0);
    let total = 14.0 + 40.0 + 12.0 + PREVIEW_H + 12.0 + 26.0 + 12.0 + 2.0 * 62.0 + 6.0 + 14.0;
    if let Some(pm) = pm.as_deref_mut() {
        let (ow, oc) = crate::draw::outline(text, accent);
        crate::prefs::boxed(pm, x, y, w, total, 22.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
        crate::cc::glyph_f(p, pm, "tune", x + 16.0 + 10.0, y + 14.0 + 20.0, 20.0, accent, s, false);
        p.text_k(pm, "The whole theme", (x + 16.0 + 30.0) * s, (y + 14.0 + 12.0) * s, 13.0 * s, text, 5);
        p.text_k(pm, "Turns every colour at once. A colour you set yourself below stays as you set it", (x + 16.0 + 30.0) * s, (y + 14.0 + 30.0) * s, 11.0 * s, sub, 0);
    }
    if adjusted {
        let bw = crate::prefs::button_w(p, "Reset", "undo", s);
        let bx = x + w - 16.0 - bw;
        let hit = Hit::Set("act", "colours.resetadjust");
        if let Some(pm) = pm.as_deref_mut() { crate::prefs::button(p, pm, bx, y + 14.0 + 20.0, bw, "Reset", "undo", highest, text, (st.hover.as_ref() == Some(&hit)) as u8 as f32, 0.0, s); }
        hits.push((bx, y + 14.0, bw, 40.0, hit));
    }
    // (the colours as they will be: a colour being picked, or a track being held, shown before it's let go)
    let live = live_colours(st, &key, &raw);
    // (a little window in them, then every colour as a strip)
    let py = y + 14.0 + 40.0 + 12.0;
    if let Some(pm) = pm.as_deref_mut() { preview(p, pm, x + 16.0, py, w - 32.0, s, &key, &live); }
    let sy = py + PREVIEW_H + 12.0;
    let (sk, ak) = keys_of(&key);
    let keys: Vec<&str> = sk.iter().chain(ak.iter()).map(|k| k.0).filter(|k| live.get(*k).and_then(|x| x.as_str()).is_some()).collect();
    if let Some(pm) = pm.as_deref_mut() {
        let n = keys.len().max(1) as f32;
        let cw = (w - 32.0) / n;
        for (i, k) in keys.iter().enumerate() {
            if let Some(c) = live.get(*k).and_then(|x| x.as_str()).and_then(hexc3) { Painter::pill(pm, (x + 16.0 + i as f32 * cw) * s, sy * s, (cw + 0.6) * s, 26.0 * s, 0.0, c); }
        }
    }
    // (the four, two across)
    let acc = raw.get(preview_keys(&key)[6]).and_then(|x| x.as_str()).and_then(crate::cpick::from_theme).map(|(r, g, b, _)| crate::cpick::to_hsv(r, g, b).0).unwrap_or(0.66);
    let colw = (w - 32.0 - 28.0) / 2.0;
    let _ = base;
    for (k, (what, label, icon, most, unit)) in [("hue", "Hue", "palette", 180.0f32, "°"), ("saturation", "Saturation", "water_drop", 100.0, "%"), ("brightness", "Brightness", "light_mode", 100.0, "%"), ("contrast", "Contrast", "contrast", 100.0, "%")].iter().enumerate() {
        let (ax, ay) = (x + 16.0 + (k % 2) as f32 * (colw + 28.0), sy + 26.0 + 12.0 + (k / 2) as f32 * 62.0);
        let held = st.adrag.as_ref().filter(|d| d.0 == *what).map(|d| d.1);
        let val = held.unwrap_or_else(|| adjust_of(&st.v, &key, what));
        let on = val != 0.0;
        if let Some(pm) = pm.as_deref_mut() {
            crate::cc::glyph_f(p, pm, icon, ax + 2.0 + 9.0, ay + 4.0 + 9.0, 18.0, if on { accent } else { sub }, s, false);
            p.text_k(pm, label, (ax + 30.0) * s, (ay + 13.0) * s, 13.0 * s, text, if on { 5 } else { 0 });
            let vt = format!("{}{}{}", if val > 0.0 { "+" } else { "" }, val.round() as i64, if *unit == "°" { "°".to_string() } else { format!(" {unit}") });
            let vw = p.width(&vt, 12.0 * s) / s;
            p.text_k(pm, &vt, (ax + colw - 2.0 - vw - if on { 30.0 } else { 0.0 }) * s, (ay + 13.0) * s, 12.0 * s, if on { accent } else { sub }, 0);
            if on { crate::cc::glyph_f(p, pm, "undo", ax + colw - 13.0, ay + 13.0, 16.0, accent, s, false); }
            // (its track: the change it makes, from one end to the other)
            let (tx, ty, tw) = (ax + 2.0, ay + 34.0, colw - 4.0);
            let stops: Vec<tiny_skia::GradientStop> = (0..7).map(|i| {
                let f = i as f32 / 6.0;
                let (r, g, b) = match *what {
                    "hue" => crate::cpick::from_hsv((acc + (f - 0.5)).rem_euclid(1.0), 0.75, 0.75),
                    "saturation" => crate::cpick::from_hsv(acc, f, 0.75),
                    "brightness" => { let l = 0.04 + 0.92 * f; (l, l, l) }
                    _ => { let l = [0.5, 0.47, 0.55, 0.4, 0.68, 0.2, 0.96][i]; (l, l, l) }
                };
                tiny_skia::GradientStop::new(f, crate::draw::c((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, 255))
            }).collect();
            if let (Some(path), Some(sh)) = (tiny_skia::PathBuilder::from_rect(tiny_skia::Rect::from_xywh(tx * s, (ty + 3.0) * s, tw * s, 12.0 * s).unwrap()).into(), tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(tx * s, 0.0), tiny_skia::Point::from_xy((tx + tw) * s, 0.0), stops, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity())) {
                let path: tiny_skia::Path = path;
                let mut paint = tiny_skia::Paint::default(); paint.shader = sh; paint.anti_alias = true;
                let _ = &path;
                if let Some(rp) = round_rect_path(tx * s, (ty + 3.0) * s, tw * s, 12.0 * s, 6.0 * s) { pm.fill_path(&rp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None); }
            }
            Painter::pill(pm, (tx + tw / 2.0 - 0.5) * s, (ty - 3.0) * s, 1.0 * s, 24.0 * s, 0.0, fade(text, 0.35));
            let kx = ((val + most) / (2.0 * most) * tw - 5.0).clamp(0.0, tw - 10.0);
            Painter::pill(pm, (tx + kx) * s, (ty - 2.0) * s, 10.0 * s, 22.0 * s, 5.0 * s, tiny_skia::Color::BLACK);
            Painter::pill(pm, (tx + kx + 1.0) * s, (ty - 1.0) * s, 8.0 * s, 20.0 * s, 4.0 * s, tiny_skia::Color::WHITE);
        }
        if on { hits.push((ax + colw - 26.0, ay, 26.0, 26.0, Hit::Set("adj:reset", what))); }
        hits.push((ax - 4.0, ay + 28.0, colw + 8.0, 30.0, Hit::Set("adj:track", crate::prefs::intern(&format!("{what}\u{1f}{}\u{1f}{}\u{1f}{}", ax + 2.0, colw - 4.0, most)))));
    }
    total
}
pub(crate) fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    // (square corners asked for (Roundness 0): square, as every other box then)
    let r = if crate::draw::look().square { 0.0 } else { r.min(w / 2.0).min(h / 2.0) };
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    pb.finish()
}

/// each colour as a card (its swatch, its name and code; changed: ringed, with an undo), `cols` across
fn edit_colours(p: &mut Painter, pm: Option<&mut PixmapMut>, apps: bool, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let Some((key, base, raw)) = edit_theme(&st.v) else { return 0.0 };
    let overrides = st.v["theme"]["overrides"][&key].clone();
    let (shell_keys, app_keys) = keys_of(&key);
    let raw = live_colours(st, &key, &raw);
    let ok = |k: &str| base.get(k).and_then(|x| x.as_str()).is_some_and(|t| crate::cpick::parse(t).is_some());
    let list: Vec<(String, String)> = if apps {
        let mut l: Vec<(String, String)> = app_keys.iter().filter(|k| ok(k.0)).map(|k| (k.0.to_string(), k.1.to_string())).collect();
        let known: Vec<&str> = shell_keys.iter().chain(app_keys.iter()).map(|k| k.0).collect();
        // (a theme's other colours by their own names; the wallpaper's forty-odd roles only the ones
        // above, so the editor is about as tall for it as for a theme)
        let mut extra: Vec<String> = base.keys().filter(|k| !known.contains(&k.as_str()) && ok(k) && !key.starts_with("wallpaper:")).cloned().collect();
        extra.sort();
        l.extend(extra.into_iter().map(|k| (k.clone(), k)));
        l
    } else { shell_keys.iter().filter(|k| ok(k.0)).map(|k| (k.0.to_string(), k.1.to_string())).collect() };
    if list.is_empty() { return 0.0; }
    let (cols, ch, sw) = if apps { (4usize, 50.0, 28.0) } else { (3, 58.0, 36.0) };
    let cw = (w - 8.0 * (cols - 1) as f32) / cols as f32;
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let top = 26.0;
    if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, if apps { "Other apps: the terminal, GTK and Qt apps" } else { "The shell" }, (x + crate::prefrail::in_()) * s, (y + 6.0 + 10.0) * s, 12.0 * s, sub, 5); }
    for (i, (k, label)) in list.iter().enumerate() {
        let (cx, cy) = (x + (i % cols) as f32 * (cw + 8.0), y + top + (i / cols) as f32 * (ch + 8.0));
        let now = raw.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let changed = !overrides[k.as_str()].is_null();
        let open = st.cpick.as_ref().is_some_and(|c| c.key == crate::prefs::intern(&format!("ovr:{k}")));
        // (where it is, kept beside it for this drawing; the hit names the colour only. Its place
        // in the hit made a new string kept for good at each scroll (#567). Only where it's really
        // drawn, and its open picker kept beside it: a pass that only measured the page put it
        // thousands of points down, the picker opened off the page and a click on a colour did
        // nothing to be seen)
        if pm.is_some() {
            SWATCH_AT.with(|m| { m.borrow_mut().insert(k.clone(), (cx, cy, cw, ch)); });
            if open { if let Some(c) = &mut st.cpick { c.at = (cx, cy, cw, ch); } }
        }
        let hit = Hit::Set("ovr:open", crate::prefs::intern(k));
        if let Some(pm) = pm.as_deref_mut() {
            let (ow, oc) = crate::draw::outline(text, accent);
            crate::prefs::boxed(pm, cx, cy, cw, ch, 12.0, if open || st.hover.as_ref() == Some(&hit) { highest } else { high }, if changed { ow.max(1.0) } else { ow }, if changed { accent } else { oc }, s);
            let sx = cx + if apps { 10.0 } else { 11.0 };
            if let Some(c) = hexc3(&now) {
                // (a see-through one over the picker's checkerboard, as its own swatches are (#979))
                if c.alpha() < 0.999 { let mut line = text; line.set_alpha(text.alpha() * 0.3); crate::cpick::swatch(pm, sx, cy + (ch - sw) / 2.0, sw, (sw / 3.4).min(10.0), c, line, s); }
                else { Painter::pill(pm, sx * s, (cy + (ch - sw) / 2.0) * s, sw * s, sw * s, (sw / 3.4).min(10.0) * s, c); }
            }
            let tx = sx + sw + if apps { 10.0 } else { 12.0 };
            let room = (cx + cw - tx - if changed { 40.0 } else { 10.0 }) * s;
            let mut l = label.clone();
            l = p.fit(&l, 12.0 * s, 5, room);
            p.text_k(pm, &l, tx * s, (cy + ch / 2.0 - 8.0) * s, if apps { 12.0 } else { 13.0 } * s, text, if changed { 5 } else { 0 });
            // (its code as the picker writes it, the see-through last: one code in both places (#979))
            p.text_k(pm, &crate::cpick::theme_code(&now).to_uppercase(), tx * s, (cy + ch / 2.0 + 9.0) * s, 11.0 * s, if changed { accent } else { sub }, 0);
            if changed { crate::cc::glyph_f(p, pm, "undo", cx + cw - 6.0 - 15.0, cy + ch / 2.0, 17.0, accent, s, false); }
        }
        if changed { hits.push((cx + cw - 36.0, cy + ch / 2.0 - 15.0, 30.0, 30.0, Hit::Set("ovr:reset", crate::prefs::intern(k)))); }
        hits.push((cx, cy, cw, ch, hit));
    }
    top + list.len().div_ceil(cols) as f32 * (ch + 8.0) - 8.0
}

// ── Where menus open (Menus.qml) ──

pub const MENUS: &[(&str, &str, &str)] = &[("search", "Launcher (Search)", "search"), ("quick", "Control center", "page_info"), ("notifications", "Notifications", "notifications"),
    ("media", "Media", "music_note"), ("calendar", "Calendar & weather", "calendar_month"), ("sound", "Sound", "volume_up"), ("network", "Network", "wifi"), ("clipboard", "Clipboard", "content_paste"),
    ("windows", "Windows", "select_window"), ("capture", "Capture", "screenshot_region"), ("gaming", "Gaming", "sports_esports"), ("tools", "Tools", "construction"),
    ("wellbeing", "Wellbeing", "self_improvement"), ("keys", "Keybinds", "keyboard_command_key"), ("settings", "Settings", "settings")];
pub const FLOAT_PLACES: &[(&str, &str)] = &[("center", "Middle of the screen"), ("top-center", "Top, under the bar"), ("bottom", "Bottom"), ("left", "Left side"), ("right", "Right side"), ("top-left", "Top left corner"), ("top-right", "Top right corner"), ("bottom-left", "Bottom left corner"), ("bottom-right", "Bottom right corner")];
/// the bar's places for a menu (the bar's own edge left out of the screen's sides)
pub fn bar_places(v: &Value) -> Vec<(&'static str, String, String)> {
    let side = matches!(bar_edge(v).as_str(), "left" | "right");
    let edge = bar_edge(v);
    let frame = word(v, "bar.style", "") == "frame";
    let say = |t: &str| crate::i18n::tr(t).to_string();
    let mut out = vec![("off", "Off: menus float".to_string(), "Menus open where the floating setting below says".to_string()),
        ("start", (if side { "From the bar, top" } else { "From the bar, left" }).to_string(), say(if side { "Grows out of the bar at its top end" } else { "Grows out of the bar at its left end" })),
        ("center", "From the bar, middle".to_string(), say("Grows out of the bar, in the middle")),
        ("end", (if side { "From the bar, bottom" } else { "From the bar, right" }).to_string(), say(if side { "Grows out of the bar at its bottom end" } else { "Grows out of the bar at its right end" }))];
    for (id, name, what) in [("left", "From the left edge", "Slides out of the screen's left side"), ("right", "From the right edge", "Slides out of the screen's right side"), ("bottom", "From the bottom edge", "Slides up out of the screen's bottom"), ("top", "From the top edge", "Slides down out of the screen's top")] {
        if id != edge { out.push((id, name.to_string(), if frame { format!("{}. {}", say(what), say("It comes through the frame")) } else { say(what) })); }
    }
    out
}
/// the edge the bar is at now: in Desktop mode the taskbar's (its own setting, the dock's edge by
/// default), else the bar's. The Menus page drew and named the bar at the top while Desktop mode's
/// taskbar was at the bottom, where the menus really came out of
pub fn bar_edge(v: &Value) -> String {
    if crate::prefs::desk_on(v) { crate::island::Spec::desk_edge(v).to_string() } else { word(v, "bar.position", "top") }
}
/// a menu's own two choices as kept (out of the bar, where it floats): "same" / "" when it follows the defaults
pub fn menu_own(v: &Value, id: &str) -> (String, String) {
    let outs = ["off", "start", "center", "end", "left", "right", "bottom"];
    let own = v["menus"]["positions"][id].as_str().unwrap_or("").to_string();
    let own_bar = v["menus"]["barPlaces"][id].as_str().unwrap_or("").to_string();
    let fl = if !own.is_empty() && own != "top" && !own.starts_with("bar-") { own.clone() } else { String::new() };
    let bar = if own_bar == "same" || outs.contains(&own_bar.as_str()) { own_bar } else if own == "top" { "center".into() } else if let Some(b) = own.strip_prefix("bar-") { b.to_string() } else if !fl.is_empty() { "off".into() } else { "same".into() };
    (bar, fl)
}
/// the bar's thickness in the little screens (parts of the screen across, down)
pub const PREVIEW_BAR: (f32, f32) = (0.07, 0.13);
/// where a menu opens, for the little screen by its row: the bar's edge, the menu's box on a
/// screen 1 × 1 (x, y, w, h), and whether it comes out of the bar (joined to it) or floats
pub fn menu_preview(v: &Value, id: &str) -> (String, (f32, f32, f32, f32), bool) {
    let edge = bar_edge(v);
    let (b, f) = menu_own(v, id);
    let bar_now = if b == "same" { bar_default(v) } else { b };
    // (the bar's thickness and the menu's size, in the screen's own parts across and down)
    let (tx, ty) = PREVIEW_BAR;
    let (w, h) = (0.3, 0.44);
    let side = matches!(edge.as_str(), "left" | "right");
    // (the room the bar leaves)
    let (l0, t0, r0, b0) = (if edge == "left" { tx } else { 0.0 }, if edge == "top" { ty } else { 0.0 }, if edge == "right" { 1.0 - tx } else { 1.0 }, if edge == "bottom" { 1.0 - ty } else { 1.0 });
    if bar_now != "off" {
        let along = |at: &str, lo: f32, hi: f32, size: f32| match at { "start" => lo + 0.04, "end" => hi - size - 0.04, _ => (lo + hi - size) / 2.0 };
        let r = match bar_now.as_str() {
            "start" | "center" | "end" if side => { let y = along(&bar_now, 0.0, 1.0, h); if edge == "left" { (tx, y, w, h) } else { (1.0 - tx - w, y, w, h) } }
            "start" | "center" | "end" => { let x = along(&bar_now, 0.0, 1.0, w); if edge == "bottom" { (x, 1.0 - ty - h, w, h) } else { (x, ty, w, h) } }
            // (out of a side of the screen the bar isn't on)
            "left" => (l0, (t0 + b0 - h) / 2.0, w, h),
            "right" => (r0 - w, (t0 + b0 - h) / 2.0, w, h),
            _ => ((l0 + r0 - w) / 2.0, b0 - h, w, h),
        };
        return (edge, r, true);
    }
    let at = if f.is_empty() { word(v, "menus.position", crate::riel::float_default(v, id)) } else { f };
    let (mx, my) = (0.05, 0.08);
    let (xl, xm, xr) = (l0 + mx, (l0 + r0 - w) / 2.0, r0 - mx - w);
    let (yt, ym, yb) = (t0 + my, (t0 + b0 - h) / 2.0, b0 - my - h);
    let (x, y) = match at.as_str() {
        "top-center" | "top" => (xm, yt), "bottom" => (xm, yb), "left" => (xl, ym), "right" => (xr, ym),
        "top-left" => (xl, yt), "top-right" => (xr, yt), "bottom-left" => (xl, yb), "bottom-right" => (xr, yb),
        _ => (xm, ym),
    };
    (edge, (x, y, w, h), false)
}
pub fn bar_default(v: &Value) -> String {
    let b = word(v, "menus.barPlace", "");
    if ["off", "start", "center", "end", "left", "right", "bottom"].contains(&b.as_str()) { b } else if word(v, "menus.position", "top") == "top" { "center".into() } else { "off".into() }
}

// ── Apps in the launcher (Apps.qml) ──

/// what's typed to find an app, the hidden ones only
pub static APPS_FIND: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub static APPS_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static APPS_NEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// an app came, went or changed: read again
pub fn apps_changed() { APPS_NEW.store(true, std::sync::atomic::Ordering::Relaxed); }
pub fn all_apps() -> Vec<crate::launcher::Entry> {
    use std::cell::RefCell;
    thread_local! { static A: RefCell<Option<(std::time::Instant, Vec<crate::launcher::Entry>)>> = const { RefCell::new(None) }; }
    if APPS_NEW.swap(false, std::sync::atomic::Ordering::Relaxed) { A.with(|a| *a.borrow_mut() = None); }
    A.with(|a| { let mut a = a.borrow_mut(); if a.as_ref().is_none_or(|x| x.0.elapsed().as_secs() > 20) { *a = Some((std::time::Instant::now(), crate::launcher::apps())); } a.as_ref().map(|x| x.1.clone()).unwrap_or_default() })
}
/// every app, each with its icon, what it is, a button to open it and its switch (on: in the launcher)
fn apps_list(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let hidden: Vec<String> = get(&st.v, "search.hidden").as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    let typed = st.rows.iter().position(|r| r.key == "apps:find").and_then(|i| st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone()));
    let q = typed.unwrap_or_else(|| APPS_FIND.lock().map(|x| x.clone()).unwrap_or_default()).trim().to_lowercase();
    let only = APPS_HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
    let list: Vec<crate::launcher::Entry> = all_apps().into_iter().filter(|a| (q.is_empty() || a.name.to_lowercase().contains(&q)) && (!only || hidden.contains(&a.id))).collect();
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    if list.is_empty() {
        if let Some(pm) = pm { p.text_k(pm, if only { "No hidden apps" } else { "No app matches" }, (x + crate::prefrail::in_()) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    // (only the rows in view are drawn: the list can be long. `y` is already where it is on the
    // window, scrolled: counting the scroll in again skipped the rows at the top once the page had
    // scrolled a way down, an empty space where they were)
    let (view0, view1) = (-60.0, pm.as_ref().map_or(1400.0, |m| m.height() as f32 / s) + 60.0);
    for (k, a) in list.iter().enumerate() {
        let yy = y + k as f32 * 60.0;
        let shown = !hidden.contains(&a.id);
        let id = crate::prefs::intern(&a.id);
        hits.push((x + w - 10.0 - 52.0 - 6.0 - 32.0, yy + 10.0, 32.0, 32.0, Hit::Set("app:open", id)));
        hits.push((x, yy, w, 52.0, Hit::Set("app:toggle", id)));
        if yy + 52.0 < view0 || yy > view1 { continue; }
        if let Some(pm) = pm.as_deref_mut() {
            let op = if shown { 1.0 } else { 0.6 };
            crate::prefs::boxed(pm, x, yy, w, 52.0, 12.0, crate::prefrail::card(p, high), 0.0, high, s);
            if let Some(ic) = app_icon(p, &crate::appicons::of(&a.id).unwrap_or_else(|| a.icon.clone()), (26.0 * s).round() as u32) { pm.draw_pixmap(((x + 12.0) * s).round() as i32, ((yy + 13.0) * s).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint { opacity: op, ..Default::default() }, tiny_skia::Transform::identity(), None); }
            let room = (w - 50.0 - 110.0) * s;
            let mut n = a.name.clone();
            n = p.fit(&n, 13.0 * s, 0, room);
            p.text_k(pm, &n, (x + 50.0) * s, (yy + 19.0) * s, 13.0 * s, fade(text, op), 0);
            let mut d = format!("{}{}", if shown { "" } else { crate::i18n::tr("Hidden · ") }, if a.sub.is_empty() { a.id.clone() } else { a.sub.clone() });
            d = p.fit(&d, 10.0 * s, 0, room);
            p.text_k(pm, &d, (x + 50.0) * s, (yy + 35.0) * s, 10.0 * s, fade(sub, op), 0);
            let ob = x + w - 10.0 - 52.0 - 6.0 - 32.0;
            if st.hover.as_ref() == Some(&Hit::Set("app:open", id)) { Painter::pill(pm, ob * s, (yy + 10.0) * s, 32.0 * s, 32.0 * s, 10.0 * s, highest); }
            crate::cc::glyph_f(p, pm, "open_in_new", ob + 16.0, yy + 26.0, 17.0, fade(sub, op), s, false);
            let (tx, mid) = (x + w - 10.0 - 52.0, yy + 26.0);
            if crate::prefrail::drawn() { crate::prefrail::switch(p, pm, tx + 52.0, mid, shown, s); continue; }
            Painter::pill(pm, tx * s, (mid - 16.0) * s, 52.0 * s, 32.0 * s, 16.0 * s, if shown { accent } else { highest });
            let (dd, kx) = if shown { (24.0, tx + 52.0 - 4.0 - 24.0) } else { (16.0, tx + 8.0) };
            Painter::pill(pm, kx * s, (mid - dd / 2.0) * s, dd * s, dd * s, dd / 2.0 * s, if shown { on_accent } else { sub });
        }
    }
    list.len() as f32 * 60.0 - 8.0
}

// ── Startup apps & AppImages (Software.qml) ──

/// the apps (id, name, icon, starts at login) and the AppImages, read on a thread when the page opens
#[derive(Default, Clone)]
pub struct Software { asked: bool, pub apps: Vec<(String, String, String, bool)>, pub images: Vec<crate::appimages::Item>,
    /// the apps whose entry is for other desktops only: not started here, not counted (#724)
    pub elsewhere: Vec<String> }
pub static SOFTWARE: std::sync::Mutex<Option<Software>> = std::sync::Mutex::new(None);
/// all the apps listed, not only the ones that start; what's typed to find one
pub static STARTUP_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static STARTUP_FIND: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
fn software<R>(f: impl FnOnce(&mut Software) -> R) -> R { let mut g = SOFTWARE.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Software::default)) }
pub fn software_load() {
    std::thread::spawn(|| {
        let out: Vec<Value> = crate::helper::shell_dir().and_then(|d| std::process::Command::new("python3").arg(d.join("scripts/startup.py")).arg("apps").stderr(std::process::Stdio::null()).output().ok())
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let apps: Vec<(String, String, String, bool)> = out.iter()
            .filter_map(|a| Some((a["id"].as_str()?.to_string(), a["name"].as_str()?.to_string(), a["icon"].as_str().unwrap_or("").to_string(), a["on"].as_bool() == Some(true)))).collect();
        let elsewhere: Vec<String> = out.iter().filter(|a| a["here"].as_bool() == Some(false)).filter_map(|a| a["id"].as_str().map(str::to_string)).collect();
        let images = crate::appimages::list();
        software(|s| { s.apps = apps; s.images = images; s.elsewhere = elsewhere; });
        redraw_listed();
    });
}
fn software_now() -> Software { if !software(|s| std::mem::replace(&mut s.asked, true)) { software_load(); } software(|s| s.clone()) }
pub fn startup_count() -> usize { let sw = software_now(); sw.apps.iter().filter(|a| a.3 && !sw.elsewhere.contains(&a.0)).count() }

/// an app's icon `px` big (from the icon theme, kept)
pub fn app_icon(p: &Painter, name: &str, px: u32) -> Option<tiny_skia::Pixmap> {
    use std::cell::RefCell;
    thread_local! { static IC: RefCell<Option<crate::icons::Icons>> = const { RefCell::new(None) }; }
    IC.with(|c| { let mut c = c.borrow_mut(); let ic = c.get_or_insert_with(|| crate::icons::Icons::new(&p.colors.text_hex)); if let Some(x) = ic.get(name, px).cloned() { return Some(x); } ic.get("application-x-executable", px).cloned() })
}

/// an app's command for a shortcut: its Exec, the field codes left out (a word with a space quoted)
pub fn app_command(id: &str) -> Option<String> {
    let e = crate::launcher::apps().into_iter().find(|e| e.id == id)?;
    let crate::launcher::Do::Run { exec, .. } = &e.act else { return None };
    let words: Vec<String> = crate::launcher::exec_argv(exec).into_iter().map(|w| if w.chars().any(|c| c.is_whitespace() || "'\"\\$;&|<>()`".contains(c)) { format!("'{}'", w.replace('\'', "'\\''")) } else { w }).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// what's typed in "Add a shortcut" and Enter: the app it names (its id), when it names one: an
/// app's whole name, or the only app the list shows for it. None: it's a command
pub fn bind_pick(typed: &str) -> Option<String> {
    let apps: Vec<(String, String, String)> = all_apps().into_iter().map(|a| (a.id, a.name, a.keywords)).collect();
    bind_pick_in(typed, &apps)
}

/// bind_pick among (id, name, keywords)
fn bind_pick_in(typed: &str, apps: &[(String, String, String)]) -> Option<String> {
    let q = typed.trim().to_lowercase();
    // (a command with its words: never an app's name)
    if q.is_empty() || q.contains(char::is_whitespace) && !apps.iter().any(|a| a.1.to_lowercase() == q) { return None; }
    if let Some(a) = apps.iter().find(|a| a.1.to_lowercase() == q) { return Some(a.0.clone()); }
    let mut found = apps.iter().filter(|a| a.1.to_lowercase().contains(&q) || a.2.to_lowercase().contains(&q) || a.0.to_lowercase().contains(&q));
    match (found.next(), found.next()) { (Some(a), None) => Some(a.0.clone()), _ => None }
}

/// the apps found (or all of them, or the ones that start), each a row with its icon and its switch
fn startup_list(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let sw = software_now();
    // (what's typed: as it's typed)
    let typed = st.rows.iter().position(|r| r.key == "startup:find").and_then(|i| st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone()));
    let f = typed.unwrap_or_else(|| STARTUP_FIND.lock().map(|x| x.clone()).unwrap_or_default()).trim().to_lowercase();
    let all = STARTUP_ALL.load(std::sync::atomic::Ordering::Relaxed);
    let matching: Vec<&(String, String, String, bool)> = sw.apps.iter().filter(|a| if f.is_empty() { all || a.3 } else { a.1.to_lowercase().contains(&f) }).collect();
    let shown = matching.len().min(40);
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    for (k, a) in matching.iter().take(shown).enumerate() {
        let yy = y + k as f32 * 60.0;
        let hit = Hit::Set("su:toggle", crate::prefs::intern(&a.0));
        if let Some(pm) = pm.as_deref_mut() {
            crate::prefs::boxed(pm, x, yy, w, 52.0, 12.0, crate::prefrail::card(p, high), 0.0, high, s);
            if let Some(ic) = app_icon(p, &crate::appicons::of(&a.0).unwrap_or_else(|| a.2.clone()), (28.0 * s).round() as u32) { crate::draw::blit_over(pm, &ic, ((x + 14.0) * s).round() as i32, ((yy + 12.0) * s).round() as i32, None); }
            // (one for other desktops only: said under its name (#724))
            if sw.elsewhere.contains(&a.0) {
                p.text_k(pm, &a.1, (x + 54.0) * s, (yy + 19.0) * s, 13.0 * s, text, if a.3 { 5 } else { 0 });
                p.text_k(pm, "Not started on this desktop: it's set for others only", (x + 54.0) * s, (yy + 36.0) * s, 11.0 * s, sub, 0);
            } else { p.text_k(pm, &a.1, (x + 54.0) * s, (yy + 26.0) * s, 13.0 * s, text, if a.3 { 5 } else { 0 }); }
            // (its switch)
            let (tx, mid) = (x + w - 14.0 - 52.0, yy + 26.0);
            if crate::prefrail::drawn() { crate::prefrail::switch(p, pm, tx + 52.0, mid, a.3, s); continue; }
            Painter::pill(pm, tx * s, (mid - 16.0) * s, 52.0 * s, 32.0 * s, 16.0 * s, if a.3 { accent } else { highest });
            let (d, kx) = if a.3 { (24.0, tx + 52.0 - 4.0 - 24.0) } else { (16.0, tx + 8.0) };
            Painter::pill(pm, kx * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if a.3 { on_accent } else { sub });
        }
        hits.push((x, yy, w, 52.0, hit));
    }
    let mut h = shown as f32 * 60.0;
    if matching.len() > shown {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &crate::i18n::trf("{} more: type part of a name to find them", &[&(matching.len() - shown)]), (x + crate::prefrail::in_()) * s, (y + h + 7.0) * s, 11.0 * s, sub, 0); }
        h += 18.0;
    }
    (h - 8.0).max(0.0)
}

/// the AppImages there are: each with its size, Run, and Add to apps or Remove
fn appimage_list(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let sw = software_now();
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    for (k, it) in sw.images.iter().enumerate() {
        let yy = y + k as f32 * 72.0;
        let file = crate::prefs::intern(&it.file);
        let (run, act) = (Hit::Set("ai:run", file), Hit::Set(if it.added { "ai:remove" } else { "ai:add" }, file));
        let label = if it.added { "Remove" } else { "Add to apps" };
        let (bw1, bw2) = (crate::prefs::button_w(p, "Run", "", s), crate::prefs::button_w(p, label, "", s));
        if let Some(pm) = pm.as_deref_mut() {
            let (ow, oc) = crate::draw::outline(text, accent);
            crate::prefs::boxed(pm, x, yy, w, 64.0, 12.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
            crate::prefs::bubble(p, pm, "deployed_code", x + 31.0, yy + 32.0, 38.0, 14.0, highest, text, s, 0.0, 1.0);
            p.text_k(pm, &it.name, (x + 62.0) * s, (yy + 24.0) * s, 13.0 * s, text, 5);
            p.text_k(pm, &format!("{:.0} MB  ·  {}", it.size as f64 / 1048576.0, crate::i18n::tr(if it.added { "In your apps" } else { "Not in your apps" })), (x + 62.0) * s, (yy + 42.0) * s, 11.0 * s, sub, 0);
            let bx2 = x + w - 14.0 - bw2;
            let bx1 = bx2 - 6.0 - bw1;
            crate::prefs::button(p, pm, bx1, yy + 32.0, bw1, "Run", "", highest, text, (st.hover.as_ref() == Some(&run)) as u8 as f32, 0.0, s);
            crate::prefs::button(p, pm, bx2, yy + 32.0, bw2, label, "", if it.added { highest } else { accent }, if it.added { text } else { on_accent }, (st.hover.as_ref() == Some(&act)) as u8 as f32, 0.0, s);
        }
        let bx2 = x + w - 14.0 - bw2;
        hits.push((bx2 - 6.0 - bw1, yy + 12.0, bw1, 40.0, run));
        hits.push((bx2, yy + 12.0, bw2, 40.0, act));
    }
    (sw.images.len() as f32 * 72.0 - 8.0).max(0.0)
}

// ── Sound effects (SoundEffects.qml) ──

/// the packs: (id, name, what they're like)
pub const SOUND_PACKS: &[(&str, &str, &str)] = &[("soft", "Soft", "Felt ticks and warm, round tones"), ("glass", "Glass", "A struck wine glass, ringing on"), ("pop", "Pop", "Bubbles that rise as they pop"), ("wood", "Wood", "Woodblock knocks and marimba notes, dry"), ("custom", "Your own folder", "Your own .wav files")];
/// the groups of sounds: (id, title)
pub const SOUND_GROUPS: &[(&str, &str)] = &[("clicking", "Clicking around"), ("menus", "Menus and typing"), ("windows", "Windows and apps"), ("notifications", "Notifications"), ("system", "The system")];
/// every sound: (id, group, title, icon, what it's for)
pub const SOUND_EVENTS: &[(&str, &str, &str, &str, &str)] = &[
    ("click", "clicking", "Clicks", "ads_click", "Buttons, rows and tiles in Monolith"),
    ("toggle-on", "clicking", "Switching on", "toggle_on", "A switch going on"),
    ("toggle-off", "clicking", "Switching off", "toggle_off", "A switch going off"),
    ("drop", "clicking", "Dropping", "drag_pan", "Dropping a widget in the widget editor"),
    ("open", "menus", "Opening a menu", "menu_open", "The control center, search, Settings…"),
    ("close", "menus", "Closing a menu", "close", "Any of them going away"),
    ("type", "menus", "Typing", "keyboard", "Each key in Monolith's fields: search, Settings, notes, the lock screen…"),
    ("erase", "menus", "Erasing", "backspace", "Backspace and Delete in those fields"),
    ("window-open", "windows", "A window opening", "open_in_new", "Any app's window appearing"),
    ("window-close", "windows", "A window closing", "close_fullscreen", "Any app's window going away"),
    ("launch", "windows", "Starting an app", "rocket_launch", "From search or the dock"),
    ("workspace", "windows", "Switching workspaces", "view_carousel", "Moving to another workspace"),
    ("dismiss", "notifications", "Dismissing a notification", "notifications_off", "Closing or swiping one away"),
    ("tick", "system", "Volume and brightness steps", "volume_up", "Each step of the keys"),
    ("shutter", "system", "Screenshots", "screenshot_region", "Taking a picture of the screen"),
    ("lock", "system", "Locking", "lock", "The lock screen coming up"),
    ("unlock", "system", "Unlocking", "lock_open", "The right password"),
    ("error", "system", "Something went wrong", "error", "A wrong password, a switch that couldn't change"),
    ("wallpaper", "system", "Wallpaper changes", "wallpaper", "A new wallpaper"),
    ("plug", "system", "Charger plugged in", "power", "Laptops: the charger going in"),
    ("unplug", "system", "Charger unplugged", "power_off", "Laptops: the charger coming out"),
];
fn sound_on(v: &Value, id: &str) -> bool { get(v, &format!("sounds.events.{id}")).as_bool() != Some(false) }

/// the page's rows, in the old page's order (the effects, the pack, then each group of sounds)
pub fn sound_rows(have: &[&'static crate::prefs::Row], v: &Value) -> Vec<&'static crate::prefs::Row> {
    use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};
    let pick = |key: &str| have.iter().find(|r| r.key == key).copied();
    let on = on(v, "sounds.enabled", false);
    let mut out: Vec<&'static Row> = Vec::new();
    let part = |k: String| intern_row(Row { page: "SoundEffects", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(intern(&k)), show: Show::Always });
    out.extend(pick("sounds.enabled"));
    if on { out.extend(pick("sounds.volume")); }
    out.push(intern_row(Row { page: "SoundEffects", key: "sounds.player", def: Lit::S("auto"), icon: "speaker", title: "How they're played", desc: "", ctl: Ctl::Choice(&[(Lit::S("auto"), "Automatic"), (Lit::S("qt"), "Qt's audio"), (Lit::S("system"), "System player")]), show: Show::Always }));
    if on {
        out.push(intern_row(Row { page: "SoundEffects", key: "", def: Lit::Null, icon: "", title: "Sound pack", desc: "", ctl: Ctl::Head, show: Show::Always }));
        out.push(part("snd:packs".into()));
        if word(v, "sounds.pack", "soft") == "custom" { out.extend(pick("sounds.customDir")); }
    }
    for (g, title) in SOUND_GROUPS {
        if !on && *g != "notifications" { continue; }
        out.push(part(format!("snd:head:{g}:{title}")));
        if *g == "notifications" {
            for k in ["notifications.sound", "notifications.soundStyle", "notifications.tone", "notifications.soundFile", "notifications.soundVolume", "notifications.fullscreenSound"] { out.extend(pick(k)); }
        }
        if on {
            for (id, grp, t, icon, what) in SOUND_EVENTS { if grp == g { out.push(intern_row(Row { page: "SoundEffects", key: intern(&format!("sndev:{id}")), def: Lit::B(true), icon, title: t, desc: what, ctl: Ctl::Toggle, show: Show::Always })); } }
        }
    }
    out
}

/// the packs as cards, three across
fn sound_packs(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let cur = word(&st.v, "sounds.pack", "soft");
    let cw = (w - 16.0) / 3.0;
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    for (i, (id, name, what)) in SOUND_PACKS.iter().enumerate() {
        let (cx, cy) = (x + (i % 3) as f32 * (cw + 8.0), y + (i / 3) as f32 * 82.0);
        let on = cur == *id;
        let hit = Hit::Set("snd:pack", id);
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let (ow, oc) = crate::draw::outline(text, accent);
            crate::prefs::boxed(pm, cx, cy, cw, 74.0, 14.0, if on { acc_box } else if hov { crate::draw::lerp(high, highest, 0.55) } else { high }, if on { 2.0 } else { ow }, if on { accent } else { oc }, s);
            crate::cc::glyph_f(p, pm, if on { "check_circle" } else { "graphic_eq" }, cx + 14.0 + 12.0, cy + 37.0, 24.0, if on { accent } else { sub }, s, on);
            p.text_k(pm, name, (cx + 14.0 + 24.0 + 12.0) * s, (cy + 28.0) * s, 13.0 * s, text, 5);
            let mut d = what.to_string();
            let room = (cw - 14.0 - 24.0 - 12.0 - 10.0) * s;
            d = p.fit(&d, 11.0 * s, 0, room);
            p.text_k(pm, &d, (cx + 14.0 + 24.0 + 12.0) * s, (cy + 47.0) * s, 11.0 * s, sub, 0);
        }
        hits.push((cx, cy, cw, 74.0, hit));
    }
    SOUND_PACKS.len().div_ceil(3) as f32 * 82.0 - 8.0
}

/// a group's heading, with All on / All off at its right while the effects are on
fn sound_head(p: &mut Painter, pm: Option<&mut PixmapMut>, g: &str, title: &str, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let sub = tones(p).4;
    let mut pm = pm;
    if let Some(pm) = pm.as_deref_mut() {
        if crate::prefrail::drawn() { crate::prefrail::head_words(p, pm, title, x, y + if crate::prefrail::isl() { 26.0 } else { 20.0 }, w * 0.7, s, sub); }
        else { p.text_k(pm, title, (x + 8.0) * s, (y + 4.0 + 16.0) * s, 12.0 * s, sub, 5); }
    }
    if on(&st.v, "sounds.enabled", false) && SOUND_EVENTS.iter().any(|e| e.1 == g) {
        let any = SOUND_EVENTS.iter().filter(|e| e.1 == g).any(|e| sound_on(&st.v, e.0));
        let hint = if any { "All off" } else { "All on" };
        let hit = Hit::Set("act", crate::prefs::intern(&format!("snd.group:{g}")));
        let tw = p.width(hint, 12.0 * s) / s;
        let bw = tw + 6.0 + 20.0 + 20.0;
        let bx = x + w - bw;
        if let Some(pm) = pm.as_deref_mut() {
            if st.hover.as_ref() == Some(&hit) { Painter::pill(pm, bx * s, (y + 5.0) * s, bw * s, 30.0 * s, 10.0 * s, fade(p.colors.text, 0.06)); }
            p.text_k(pm, hint, (bx + 10.0) * s, (y + 20.0) * s, 12.0 * s, sub, 0);
            crate::cc::glyph_f(p, pm, if any { "toggle_on" } else { "toggle_off" }, bx + 10.0 + tw + 6.0 + 10.0, y + 20.0, 20.0, if any { p.colors.accent } else { sub }, s, false);
        }
        hits.push((bx, y + 5.0, bw, 30.0, hit));
    }
    36.0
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
                crate::prefs::hypr_cursor_theme()
            } else {
                // (niri's config, or mango's: niri_read gives mango's cursor_theme in niri's shape)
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
        let say = |icon: &str, title: &str, body: &str| { crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", icon, title, body]).spawn()); };
        if kind == "fonts" {
            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--multiple", "--separator=\n", "--title=Pick font files (.ttf, .otf)", &format!("--filename={home}/Downloads/"), "--file-filter=Fonts | *.ttf *.otf *.ttc *.TTF *.OTF *.TTC"]).output() else { return };
            let files: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if files.is_empty() { return; }
            let dir = format!("{}/fonts/monolith-added", std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{home}/.local/share")));
            let _ = std::fs::create_dir_all(&dir);
            let n = files.iter().filter(|f| std::path::Path::new(f).file_name().is_some_and(|b| std::fs::copy(f, std::path::Path::new(&dir).join(b)).is_ok())).count();
            let _ = std::process::Command::new("fc-cache").args(["-f", &dir]).status();
            say("preferences-desktop-font", &if n == 1 { "Added a font".to_string() } else { crate::i18n::trf("Added {} fonts", &[&(n)]) }, if n > 0 { "Pick it in Settings → Appearance → Font" } else { "Nothing could be copied" });
            return;
        }
        // (a cursor theme still packed, as a site hands it out: the script unpacks it)
        let (kind, packed) = if kind == "cursorfile" { ("cursors", true) } else { (kind, false) };
        let what = if kind == "icons" { "icon pack" } else { "cursor theme" };
        let Ok(o) = (if packed {
            std::process::Command::new("zenity").args(["--file-selection", "--title=Pick a cursor theme's archive", &format!("--filename={home}/Downloads/"), "--file-filter=Archives | *.tar.gz *.tgz *.tar.xz *.txz *.tar.bz2 *.tar.zst *.tar *.zip"]).output()
        } else {
            std::process::Command::new("zenity").args(["--file-selection", "--directory", &format!("--title=Pick {} folder", if kind == "icons" { "an icon pack's" } else { "a cursor theme's" }), &format!("--filename={home}/Downloads/")]).output()
        }) else { return };
        let d = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if d.is_empty() { return; }
        let Some(dir) = crate::helper::shell_dir() else { return };
        let out = std::process::Command::new("python3").arg(dir.join("scripts/themes.py")).args(["add", kind, &d]).output().map(|o| o.stdout).unwrap_or_default();
        let Ok(r) = serde_json::from_slice::<Value>(&out) else { return };
        if let Some(e) = r["error"].as_str() { say("dialog-warning", &crate::i18n::trf("Couldn't add that {}", &[&(what)]), e); return; }
        let added: Vec<&str> = r["added"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
        if added.is_empty() { return; }
        say(if kind == "icons" { "preferences-desktop-icons" } else { "input-mouse" }, &if added.len() == 1 { crate::i18n::trf("Added {}", &[&(added[0])]) } else { crate::i18n::trf("Added {} {}s", &[&(added.len()), &(what)]) },
            &format!("{} in Settings → Appearance now: pick {} to use it", if added.len() == 1 { "It's" } else { "They're" }, if added.len() == 1 { "it" } else { "one" }));
        themes_load(kind);
    });
}
pub fn themes_set(icon: Option<&str>, cursor: Option<&str>) { themes(|t| { if let Some(i) = icon { t.icon_theme = i.to_string(); } if let Some(c) = cursor { t.cursor_theme = c.to_string(); } }); }
pub(crate) fn themes_open() { if !themes(|t| std::mem::replace(&mut t.asked, true)) { themes_load("both"); } }

/// a sample picture at `px` (kept once drawn)
fn sample(path: &str, px: u32) -> Option<tiny_skia::Pixmap> {
    use std::cell::RefCell;
    thread_local! { static PICS: RefCell<std::collections::HashMap<(String, u32), Option<tiny_skia::Pixmap>>> = RefCell::new(std::collections::HashMap::new()); }
    fn rest() { PICS.with(|c| c.borrow_mut().clear()); }
    rests(rest);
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
        if let Some(pm) = pm { let sub = tones(p).4; p.text_k(pm, "Looking for icon packs…", (x + crate::prefrail::in_()) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let (container, high, _, text, _, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let cw = (w - 8.0) / 2.0;
    let isz = if cursors { 32.0 } else { 30.0 };
    let (group, mut picked) = (if cursors { "cursor theme" } else { "icon theme" }, None);
    for (i, (name, title, samples)) in list.iter().enumerate() {
        let (cx, cy) = (x + (i % 2) as f32 * (cw + 8.0), y + (i / 2) as f32 * 104.0);
        let on = name == cur;
        let hit = Hit::Set(if cursors { "look:cursor" } else { "look:icons" }, crate::prefs::intern(name));
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let t = crate::pick::tile(group, i, on, hov);
            if on { picked = Some((cx, cy, cw, 96.0)); }
            crate::prefs::boxed(pm, cx, cy, cw, 96.0, 14.0, t.fill(high, tones(p).2, acc_box), 0.0, accent, s);
            let pad = crate::draw::pad_in(14.0, cw, 96.0, 14.0);
            p.text_k(pm, title, (cx + pad) * s, (cy + 10.0 + 8.5) * s, 13.0 * s, text, 5);
            if t.k > 0.01 { crate::cc::glyph_f(p, pm, "check_circle", cx + cw - pad - 16.0 + 9.0, cy + 9.0 + 9.0, 18.0 * (0.6 + 0.4 * t.k), fade(accent, t.k), s, true); }
            // (cursors on a light grey, so a dark and a light one both show)
            let tile = if cursors { let (h, g) = (high, (0xa4 as f32 / 255.0, 0xa4 as f32 / 255.0, 0xac as f32 / 255.0)); tiny_skia::Color::from_rgba(h.red() + (g.2 - h.red()) * 0.6, h.green() + (g.1 - h.green()) * 0.6, h.blue() + (g.0 - h.blue()) * 0.6, 1.0).unwrap_or(h) } else { container };
            Painter::pill(pm, (cx + 10.0) * s, (cy + 36.0) * s, (cw - 20.0) * s, 50.0 * s, 12.0 * s, tile);
            // (only as many as the card has room for: a narrow page had them run out of it)
            let samples = &samples[..samples.len().min((((cw - 32.0 + 10.0) / (isz + 10.0)).floor() as usize).max(1))];
            let n = samples.len() as f32;
            let row_w = n * isz + (n - 1.0).max(0.0) * 10.0;
            let px = (isz * s).round() as u32;
            for (k, f) in samples.iter().enumerate() {
                if let Some(pic) = sample(f, px.max(1)) {
                    let ix = ((cx + (cw - row_w) / 2.0 + k as f32 * (isz + 10.0)) * s).round() as i32;
                    let iy = ((cy + 36.0 + (50.0 - isz) / 2.0) * s).round() as i32;
                    crate::draw::blit_over(pm, &pic, ix, iy, None);
                }
            }
        }
        hits.push((cx, cy, cw, 96.0, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, group, picked, (x, y), 14.0, 2.0, accent, s); }
    list.len().div_ceil(2) as f32 * 104.0 - 8.0
}

// ── Animations (Animations.qml) ──

/// niri's window animations: (its name in niri's config, what it's called, what it is, niri's own)
pub const ANIMS: &[(&str, &str, &str, &str)] = &[
    ("window-open", "Window opening", "A new window appearing", "{ duration-ms 150; curve \"ease-out-expo\"; }"),
    ("window-close", "Window closing", "A window going away", "{ duration-ms 150; curve \"ease-out-quad\"; }"),
    ("window-movement", "Windows moving", "Windows sliding to their new places (one closed, moved or added)", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"),
    ("window-resize", "Window resizing", "A window growing or shrinking", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"),
    ("horizontal-view-movement", "Scrolling the windows", "The row of windows sliding left and right", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"),
    ("overview-open-close", "Overview", "The overview zooming out and back in", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }"),
    ("recent-windows-close", "Recent windows switcher", "niri's window switcher closing", "{ spring damping-ratio=1.0 stiffness=800 epsilon=0.001; }"),
    ("screenshot-ui-open", "niri's screenshot screen", "niri's own screenshot tool opening", "{ duration-ms 200; curve \"ease-out-quad\"; }"),
    ("config-notification-open-close", "Config notice", "The note niri shows when its config has an error", "{ spring damping-ratio=0.6 stiffness=1000 epsilon=0.001; }"),
    ("exit-confirmation-open-close", "Quit dialog", "niri's \"really quit?\" dialog", "{ spring damping-ratio=0.6 stiffness=500 epsilon=0.01; }"),
];

/// one animation as niri's config has it: "default" (not set), "off", "spring" or "timed", and its numbers
#[derive(Clone, Debug)]
pub struct Anim { pub mode: &'static str, pub damping: f64, pub stiffness: f64, pub epsilon: f64, pub ms: f64, pub curve: String }

fn after<'a>(t: &'a str, key: &str) -> Option<&'a str> { t.find(key).map(|i| t[i + key.len()..].trim_start()) }
fn lead_num(t: &str) -> Option<f64> { let e = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len()); t[..e].parse().ok() }
/// Bedrock's own for an animation not set in Settings: from config.toml's [look] animation_ms
/// (400 ms when it has none), closing 6/10 of it on its curve; the cards showed niri's 150 ms (#299)
fn bedrock_default(name: &str) -> Option<String> {
    let mut sec = String::new();
    let mut base = 400.0f64;
    for l in std::fs::read_to_string(crate::prefs::main_screen_file().with_file_name("config.toml")).unwrap_or_default().lines() {
        let l = l.split(" #").next().unwrap_or("").trim();
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        if sec != "look" { continue; }
        if let Some((k, x)) = l.split_once('=') { if k.trim() == "animation_ms" { if let Ok(n) = x.trim().parse::<f64>() { base = n.clamp(0.0, 2000.0); } } }
    }
    let spring = |ms: f64| if ms <= 0.0 { "{ off; }".to_string() } else { format!("{{ spring damping-ratio=1.0 stiffness={} epsilon=0.0001; }}", (10000.0 / ms).powi(2).round() as i64) };
    match name {
        "window-open" | "window-movement" | "window-resize" => Some(spring(base)),
        "window-close" => Some(if base <= 0.0 { "{ off; }".into() } else { format!("{{ duration-ms {}; curve \"ease-out-cubic\"; }}", (base * 0.6).round() as i64) }),
        _ => None,
    }
}

/// an animation's own, not set in Settings: Bedrock's there, else niri's
fn anim_default(name: &str) -> String {
    if crate::umbriel::bedrock() { if let Some(d) = bedrock_default(name) { return d; } }
    ANIMS.iter().find(|a| a.0 == name).map_or("", |a| a.3).to_string()
}

pub fn anim_of(name: &str, niri: &serde_json::Map<String, Value>) -> Anim {
    let def = anim_default(name);
    let have = niri.get(&format!("animations|{name}")).filter(|x| !x.is_null()).map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string()));
    let raw = have.clone().unwrap_or_else(|| def.to_string());
    let mut o = Anim { mode: if have.is_some() { "" } else { "default" }, damping: 1.0, stiffness: 800.0, epsilon: 0.0001, ms: 150.0, curve: "ease-out-quad".into() };
    if raw.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "off") { if o.mode.is_empty() { o.mode = "off"; } return o; }
    if let Some(sp) = after(&raw, "spring") {
        if o.mode.is_empty() { o.mode = "spring"; }
        if let Some(d) = after(sp, "damping-ratio=").and_then(lead_num) { o.damping = d; }
        if let Some(x) = after(sp, "stiffness=").and_then(lead_num) { o.stiffness = x; }
        if let Some(e) = after(sp, "epsilon=").and_then(lead_num) { o.epsilon = e; }
        return o;
    }
    if o.mode.is_empty() { o.mode = "timed"; }
    if let Some(m) = after(&raw, "duration-ms").and_then(lead_num) { o.ms = m; }
    if let Some(c) = after(&raw, "curve").and_then(|t| t.strip_prefix('"')).and_then(|t| t.split('"').next()) { o.curve = c.to_string(); }
    o
}
fn anim_springy(name: &str, a: &Anim) -> bool { a.mode == "spring" || (a.mode == "default" && anim_default(name).contains("spring")) }
fn anim_text(o: &Anim) -> String {
    let eps = { let t = format!("{}", o.epsilon); t };
    match o.mode { "off" => "{ off; }".into(), "spring" => format!("{{ spring damping-ratio={:.2} stiffness={} epsilon={eps}; }}", o.damping, o.stiffness.round() as i64), _ => format!("{{ duration-ms {}; curve \"{}\"; }}", o.ms.round() as i64, o.curve) }
}
/// a card's rows: which kind and which part ("anim:<name>:<part>")
fn anim_key(key: &str) -> Option<(&str, &str)> { let rest = key.strip_prefix("anim:")?; if rest == "preset" { return None; } rest.split_once(':') }
pub fn anim_value(key: &str, niri: &serde_json::Map<String, Value>) -> Option<Value> {
    let (name, part) = anim_key(key)?;
    let a = anim_of(name, niri);
    Some(match part { "mode" => Value::String(a.mode.into()), "stiffness" => a.stiffness.into(), "damping" => (((1.0 - a.damping) * 100.0).round()).into(), "ms" => a.ms.into(), _ => Value::String(a.curve) })
}
/// what a change to one of a card's controls makes of the animation: (its name, its new value; None: niri's own again)
pub fn anim_change(key: &str, value: &Value, niri: &serde_json::Map<String, Value>) -> Option<(String, Option<String>)> {
    let (name, part) = anim_key(key)?;
    let mut a = anim_of(name, niri);
    if part == "mode" {
        let m = value.as_str()?;
        if m == "default" { return Some((name.to_string(), None)); }
        a.mode = match m { "spring" => "spring", "timed" => "timed", _ => "off" };
    } else {
        if a.mode == "default" { a.mode = if anim_springy(name, &a) { "spring" } else { "timed" }; }
        match part { "stiffness" => a.stiffness = value.as_f64()?, "damping" => a.damping = 1.0 - value.as_f64()? / 100.0, "ms" => a.ms = value.as_f64()?, "curve" => a.curve = value.as_str()?.to_string(), _ => return None }
    }
    Some((name.to_string(), Some(anim_text(&a))))
}
/// changes waiting to go into niri's config (written a moment after the last one, as the page did)
pub static ANIM_PENDING: std::sync::Mutex<Vec<(String, Option<String>)>> = std::sync::Mutex::new(Vec::new());
pub static ANIM_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the window animations mango has (opening, closing, moving and resizing as one)
pub const MANGO_ANIMS: &[&str] = &["window-open", "window-close", "window-movement"];

pub fn anim_flush() {
    let list = ANIM_PENDING.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default();
    if crate::mango::here() {
        for (name, val) in list { crate::prefs::mango_anim(&name, val.as_deref()); }
        return;
    }
    if crate::umbriel::bedrock() {
        for (name, val) in list { crate::prefs::bedrock_anim(&name, val.as_deref()); }
        return;
    }
    let Some(d) = crate::helper::shell_dir() else { return };
    let nd = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
    for (name, val) in list {
        let mut c = std::process::Command::new("python3");
        c.arg(d.join("scripts/niri_conf.py"));
        match &val { Some(v) => { c.args(["set", &nd, "animations", &name, v]); } None => { c.args(["unset", &nd, "animations", &name]); } }
        let _ = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}

/// the cards' rows: each animation's kind, then its numbers (the ones that apply are kept: `keep`)
pub fn anim_rows() -> Vec<&'static crate::prefs::Row> {
    use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};
    const ON: Show = Show::All(&[Show::Niri, Show::NiriLacks("animations|off")]);
    let mut out = Vec::new();
    for (name, title, what, _) in ANIMS {
        let k = |part: &str| intern(&format!("anim:{name}:{part}"));
        out.push(intern_row(Row { page: "Animations", key: k("mode"), def: Lit::Null, icon: "", title, desc: what, ctl: Ctl::Choice(&[(Lit::S("default"), "niri's own"), (Lit::S("spring"), "Spring"), (Lit::S("timed"), "Timed"), (Lit::S("off"), "Off")]), show: ON }));
        out.push(intern_row(Row { page: "Animations", key: k("stiffness"), def: Lit::Null, icon: "", title: "Speed", desc: "", ctl: Ctl::Number { from: 50.0, to: 5000.0, step: 10.0, scale: 1.0, unit: "", zero: "" }, show: ON }));
        out.push(intern_row(Row { page: "Animations", key: k("damping"), def: Lit::Null, icon: "", title: "Bounce", desc: "", ctl: Ctl::Number { from: 0.0, to: 90.0, step: 1.0, scale: 1.0, unit: "%", zero: "" }, show: ON }));
        out.push(intern_row(Row { page: "Animations", key: k("ms"), def: Lit::Null, icon: "", title: "Duration", desc: "", ctl: Ctl::Number { from: 10.0, to: 3000.0, step: 10.0, scale: 1.0, unit: "ms", zero: "" }, show: ON }));
        out.push(intern_row(Row { page: "Animations", key: k("curve"), def: Lit::Null, icon: "", title: "Curve", desc: "", ctl: Ctl::Choice(&[(Lit::S("ease-out-expo"), "Fast, then gentle"), (Lit::S("ease-out-cubic"), "Smooth"), (Lit::S("ease-out-quad"), "Soft"), (Lit::S("linear"), "Even")]), show: ON }));
    }
    out
}
/// a row that only shows for how things are in niri's config (a spring's numbers, a timed one's)
pub fn keep(key: &str, niri: &serde_json::Map<String, Value>) -> bool {
    let Some((name, part)) = anim_key(key) else { return crate::winmove::keep(key) };
    let a = anim_of(name, niri);
    match part { "mode" => true, "stiffness" | "damping" => anim_springy(name, &a), _ => a.mode != "off" && !anim_springy(name, &a) }
}

/// a row laid out by hand inside a card (not a row of its own): where its control goes
pub struct Place {
    /// the card's first line (its box and words are drawn with it); else a line under it
    pub head: bool,
    /// the control: from the page's left edge, how wide; the line's height and how far down the next row starts
    pub x: f32, pub w: f32, pub h: f32, pub top: f32, pub advance: f32,
    /// the whole card's height (a head's)
    pub card: f32,
    /// its words before the control (a line under the head)
    pub label: &'static str,
    /// shown but not to be changed (niri's own): at half strength
    pub dim: bool,
    /// how far from where the row would start its line is (up into a card drawn before it: below 0)
    pub dy: f32,
}
pub fn place(key: &str, niri: &serde_json::Map<String, Value>, pw: f32) -> Option<Place> {
    // (the dock's own roundness: its number on the switch's line, before the switch)
    if key == "dock:radiuspx" { return Some(Place { head: false, x: pw - 14.0 - 52.0 - 12.0 - 240.0, w: 240.0, h: 40.0, top: 0.0, advance: 0.0, card: 0.0, label: "", dim: false, dy: -60.0 }); }
    // (a menu's floating place: on its row's line, beside its other choice)
    if key.starts_with("menufloat:") { return Some(Place { head: false, x: pw - 14.0 - 210.0, w: 210.0, h: 40.0, top: 0.0, advance: 0.0, card: 0.0, label: "", dim: false, dy: -60.0 }); }
    // (a mini bar's controls: inside its card, which was drawn just before them)
    if let Some((i, what)) = mini_key(key) {
        let g = MINI_GEO.with(|g| g.borrow().get(&i).copied()).unwrap_or_default();
        let (top, w, x) = match what { "place" => (g.place, 210.0, pw - 14.0 - 36.0 - 8.0 - 210.0), "show" => (g.show, 250.0, pw - 14.0 - 250.0), "scale" => (g.size, 250.0, pw - 14.0 - 250.0), "offEdge" => (g.edge, 250.0, pw - 14.0 - 250.0), "offSide" => (g.side, 250.0, pw - 14.0 - 250.0), "clear" => (g.clear, 52.0, pw - 14.0 - 52.0), _ => return None };
        return Some(Place { head: false, x, w, h: 40.0, top: 0.0, advance: 0.0, card: 0.0, label: "", dim: false, dy: top - g.h - 8.0 });
    }
    if key.starts_with("animations.moves.") { return crate::winmove::place(key, pw); }
    let (name, part) = anim_key(key)?;
    let a = anim_of(name, niri);
    let sub = a.mode != "off";
    let dim = a.mode == "default";
    let line = pw - 32.0;
    Some(match part {
        "mode" => Place { head: true, x: pw - 16.0 - 220.0, w: 220.0, h: 40.0, top: 12.0, advance: if sub { 60.0 } else { 72.0 }, card: if sub { 108.0 } else { 64.0 }, label: "", dim: false, dy: 0.0 },
        "stiffness" | "ms" => { let w = if part == "ms" { line - 120.0 - 36.0 - 220.0 } else { (line - 120.0 - 36.0) / 2.0 }; Place { head: false, x: 16.0 + 72.0, w, h: 36.0, top: 0.0, advance: 0.0, card: 0.0, label: if part == "ms" { "Length" } else { "Speed" }, dim, dy: 0.0 } }
        _ => { let w = if part == "curve" { 220.0 } else { (line - 120.0 - 36.0) / 2.0 }; Place { head: false, x: pw - 16.0 - w, w, h: 36.0, top: 0.0, advance: 56.0, card: 0.0, label: if part == "curve" { "Curve" } else { "Bounce" }, dim, dy: 0.0 } }
    })
}
/// how menus open, as the page offers it: a style with an effect of its own opens menus its way,
/// so the choice is that or Dynamic; else every way there is. (options, the icon of the one in use)
pub fn menu_anims(v: &Value) -> (Vec<(&'static str, String)>, &'static str) {
    let now = word(v, "theme.menuAnim", "zoom");
    let icon = match now.as_str() { "pop" => "bubble_chart", "slide" => "north", "drop" => "south", "fade" => "gradient", "unfold" => "unfold_more", "dynamic" => "open_in_full", _ => "zoom_out_map" };
    if cyber() { return (vec![("style", format!("{}'s own", style_name())), ("dynamic", "Dynamic".to_string())], icon); }
    (vec![("zoom", "Zoom".into()), ("pop", "Pop".into()), ("slide", "Slide up".into()), ("drop", "Drop down".into()), ("fade", "Fade".into()), ("unfold", "Unfold".into()), ("dynamic", "Dynamic".into())], icon)
}
pub fn has_fx(_: &Value) -> bool { cyber() }
/// the ways workspaces can switch, with the style's own effect when it has one (or it's the one picked)
pub fn ws_styles(v: &Value) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = vec![("slidevert", "Slide up and down".into()), ("slide", "Slide sideways".into()), ("slidefadevert", "Slide and fade".into()), ("fade", "Fade".into())];
    // (Umbriel moves its workspaces one way, along its own axis, and a fade there is of the whole
    // screen, bar and all: no sideways slide, no slide with a fade. One picked on another desktop
    // stays in the list, and slides)
    if crate::umbriel::here() { let now = word(v, "animations.workspaceSwitch.style", "slidevert"); out.retain(|(k, _)| !matches!(*k, "slide" | "slidefadevert") || *k == now); }
    // (every effect, whatever the style; "the style's own" only while it's the one picked, from before)
    if word(v, "animations.workspaceSwitch.style", "slidevert") == "fx" {
        let own = crate::wsfx::style_effect(crate::draw::style_now()["fx"].as_str().unwrap_or(""));
        let name = crate::wsfx::EFFECTS.iter().find(|e| e.0 == own).map_or("Glitch", |e| e.1);
        out.push(("fx", crate::i18n::trf("The style's own ({})", &[&(name)])));
    }
    for (k, n) in crate::wsfx::EFFECTS { out.push((k, n.to_string())); }
    out.push(("off", "Off".into()));
    out
}

/// a slider that reaches only part of its range (the rest by typing): where it ends
pub fn slide_end(key: &str) -> Option<f64> {
    match key {
        "dock:radiuspx" => Some(50.0), "niri-speed:animations" => Some(5.0), "niri:cursor|xcursor-size" => Some(96.0), _ => match anim_key(key) { Some((_, "stiffness")) => Some(2500.0), Some((_, "ms")) => Some(1000.0), _ => None } }
}

// ── Menu opening, Workspace switching (their previews) ──

/// a picture drawn onto the page inside rounded corners (a preview's stage: what's in it is cut off at its edge)
/// The rows between its corners are whole rows of the picture: copied as they are, when the
/// picture has nothing see-through there. Only the rows with a corner in them go through the
/// shape (all of it did, pixel by pixel: a third of each picture of the Bar page)
pub(crate) fn blit_round(pm: &mut PixmapMut, pic: &tiny_skia::Pixmap, x0: f32, y0: f32, r: f32) {
    let (w0, h0) = (pic.width() as f32, pic.height() as f32);
    let r = r.min(w0 / 2.0).min(h0 / 2.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    // (on whole pixels, as the pages put them: the middle rows from `a` to `b` of the canvas)
    // (and wholly on the canvas: at the canvas's own edge the shape's last pixel comes out fainter)
    let whole = x0.fract() == 0.0 && y0.fract() == 0.0 && x0 >= 0.0 && y0 >= 0.0 && x0 + w0 <= cw as f32 && y0 + h0 <= ch as f32;
    let (xi, yi) = (x0 as i32, y0 as i32);
    if !whole { return blit_round_whole(pm, pic, x0, y0, r); }
    let (a, b) = (yi + r.ceil() as i32 + 1, yi + pic.height() as i32 - r.ceil() as i32 - 1);
    let (xa, xb) = (xi, xi + pic.width() as i32);
    let solid = |row: i32| pic.data()[((row - yi) as usize * pic.width() as usize + (xa - xi) as usize) * 4..((row - yi) as usize * pic.width() as usize + (xb - xi) as usize) * 4].chunks_exact(4).all(|p| p[3] == 255);
    if b - a < 8 || xb <= xa || !(a..b).all(solid) { return blit_round_whole(pm, pic, x0, y0, r); }
    blit_round_in(pm, pic, x0, y0, r, 0, a);
    let (pw, n) = (pic.width() as usize, (xb - xa) as usize * 4);
    let data = pm.data_mut();
    for row in a..b {
        let from = ((row - yi) as usize * pw + (xa - xi) as usize) * 4;
        let to = (row as usize * cw as usize + xa as usize) * 4;
        data[to..to + n].copy_from_slice(&pic.data()[from..from + n]);
    }
    blit_round_in(pm, pic, x0, y0, r, b, ch);
}
/// all of it through the shape
fn blit_round_whole(pm: &mut PixmapMut, pic: &tiny_skia::Pixmap, x0: f32, y0: f32, r: f32) {
    let (w0, h0) = (pic.width() as f32, pic.height() as f32);
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x0 + r, y0); pb.line_to(x0 + w0 - r, y0); pb.cubic_to(x0 + w0 - r + k, y0, x0 + w0, y0 + r - k, x0 + w0, y0 + r);
    pb.line_to(x0 + w0, y0 + h0 - r); pb.cubic_to(x0 + w0, y0 + h0 - r + k, x0 + w0 - r + k, y0 + h0, x0 + w0 - r, y0 + h0);
    pb.line_to(x0 + r, y0 + h0); pb.cubic_to(x0 + r - k, y0 + h0, x0, y0 + h0 - r + k, x0, y0 + h0 - r);
    pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0); pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Nearest, 1.0, tiny_skia::Transform::from_translate(x0, y0));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
}
/// the same, only on the canvas's rows from `top` to `bottom`
fn blit_round_in(pm: &mut PixmapMut, pic: &tiny_skia::Pixmap, x0: f32, y0: f32, r: f32, top: i32, bottom: i32) {
    let (w0, h0) = (pic.width() as f32, pic.height() as f32);
    let (cw, ch) = (pm.width(), pm.height() as i32);
    let (top, bottom) = (top.clamp(0, ch), bottom.clamp(0, ch));
    // (no further than the picture reaches)
    let (top, bottom) = (top.max((y0.floor() as i32 - 1).clamp(0, ch)), bottom.min((y0 + h0).ceil() as i32 + 1));
    if bottom <= top { return; }
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x0 + r, y0); pb.line_to(x0 + w0 - r, y0); pb.cubic_to(x0 + w0 - r + k, y0, x0 + w0, y0 + r - k, x0 + w0, y0 + r);
    pb.line_to(x0 + w0, y0 + h0 - r); pb.cubic_to(x0 + w0, y0 + h0 - r + k, x0 + w0 - r + k, y0 + h0, x0 + w0 - r, y0 + h0);
    pb.line_to(x0 + r, y0 + h0); pb.cubic_to(x0 + r - k, y0 + h0, x0, y0 + h0 - r + k, x0, y0 + h0 - r);
    pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0); pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    // (those rows as a canvas of their own, the shape moved up by as many whole pixels)
    let up = top as f32;
    let rows = &mut pm.data_mut()[top as usize * cw as usize * 4..bottom as usize * cw as usize * 4];
    let Some(mut band) = PixmapMut::from_bytes(rows, cw, (bottom - top) as u32) else { return };
    let Some(path) = path.transform(tiny_skia::Transform::from_translate(0.0, -up)) else { return };
    paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Nearest, 1.0, tiny_skia::Transform::from_translate(x0, y0 - up));
    band.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}
#[cfg(test)]
mod blit_round_test {
    use super::*;
    /// the fast way gives the pixels of the whole shape: pictures of many sizes, round and square,
    /// on and half off the canvas, on whole pixels and between them, with see-through parts
    #[test]
    fn rows_copied_are_the_rows_drawn() {
        let ground = || { let mut p = tiny_skia::Pixmap::new(400, 300).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * 7) % 256) as u32; d[3] = a as u8; d[0] = (a * ((i * 3) % 256) as u32 / 255) as u8; d[1] = (a * ((i * 11) % 256) as u32 / 255) as u8; d[2] = (a / 2) as u8; } p };
        let picture = |w: u32, h: u32, holes: bool| { let mut p = tiny_skia::Pixmap::new(w, h).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = if holes && i % 97 < 9 { 120u32 } else { 255 }; d[3] = a as u8; d[0] = (a * ((i * 5) % 256) as u32 / 255) as u8; d[1] = (a * ((i * 13) % 256) as u32 / 255) as u8; d[2] = (a * ((i * 29) % 256) as u32 / 255) as u8; } p };
        let mut n = 0;
        for (w, h) in [(200u32, 120u32), (64, 40), (333, 211), (20, 14), (390, 290), (120, 300)] {
            for r in [0.0f32, 6.0, 12.0, 18.5, 27.0, 400.0] {
                for (x, y) in [(10.0f32, 8.0f32), (0.0, 0.0), (-30.0, -20.0), (250.0, 190.0), (33.5, 20.0), (40.0, 21.25), (-500.0, 10.0), (20.0, 320.0), (3.0, 5.0), (7.0, 0.0)] {
                    for holes in [false, true] {
                        let pic = picture(w, h, holes);
                        let (mut a, mut b) = (ground(), ground());
                        blit_round_whole(&mut a.as_mut(), &pic, x, y, r.min(w as f32 / 2.0).min(h as f32 / 2.0));
                        blit_round(&mut b.as_mut(), &pic, x, y, r);
                        if a.data() != b.data() {
                            let bad: Vec<(usize, usize)> = a.data().chunks_exact(4).zip(b.data().chunks_exact(4)).enumerate().filter(|(_, (p, q))| p != q).map(|(i, _)| (i % 400, i / 400)).collect();
                            let (fx, fy) = bad[0];
                            let i = (fy * 400 + fx) * 4;
                            panic!("{w}x{h} r {r} at {x},{y} holes {holes}: {} pixels differ, the first at {fx},{fy} ({:?} drawn, {:?} here), the last at {:?}", bad.len(), &a.data()[i..i + 4], &b.data()[i..i + 4], bad[bad.len() - 1]);
                        }
                        n += 1;
                    }
                }
            }
        }
        assert_eq!(n, 720);
    }
}
/// (Theme.m("surface_container_lowest", "#101014"): the stand-in while a style's or a theme's colours are in use)
fn stage_fill(p: &Painter, v: &Value) -> tiny_skia::Color { if palette_name(v) != "wallpaper" { crate::draw::c(0x10, 0x10, 0x14, 255) } else { p.colors.m("surface_container_lowest", (0x10, 0x10, 0x14), 1.0) } }

/// the workspace switch's spring, stepped as the page's timer did: (where it is, how fast, where it's going, when it last moved, when it last turned)
#[derive(Clone, Copy)]
struct Swing { p: f32, v: f32, target: f32, last: Option<std::time::Instant>, turned: Option<std::time::Instant> }

// ── Bar → Layout & modules: the live preview (BarPreview.qml) ──

/// the bar as it's drawn now, at `scale` (kept until the settings or the colours change): (its picture, its width in px)
fn bar_picture(p: &mut Painter, v: &Value, screen_w: f64, scale: f32) -> Option<tiny_skia::Pixmap> {
    use std::cell::RefCell;
    // (kept with whether a clock is on it: one that is makes Settings follow the seconds, and the
    // time is part of what it's kept by. Kept by the settings alone, its clock stood still until
    // something else changed, and went every couple of seconds on a busy page)
    thread_local! { static KEPT: RefCell<Vec<(String, Option<tiny_skia::Pixmap>, bool)>> = const { RefCell::new(Vec::new()) }; }
    fn rest() { KEPT.with(|k| k.borrow_mut().clear()); }
    rests(rest);
    let key = format!("{}|{screen_w}|{scale}|{}|{:?}", v["bar"], p.colors.text_hex, crate::stats::clock_parts().0);
    if let Some(x) = KEPT.with(|k| k.borrow().iter().find(|x| x.0 == key).map(|x| (x.1.clone(), x.2))) {
        if x.1 { crate::barclock::SAMPLED.store(true, std::sync::atomic::Ordering::Relaxed); }
        return x.0;
    }
    let sampled_before = crate::barclock::SAMPLED.swap(false, std::sync::atomic::Ordering::Relaxed);
    let spec = crate::island::Spec::of(v);
    let d = crate::island::Data::sample();
    let content = crate::island::content_width(p, &spec, &d, &[]);
    let (w, h) = (((spec.width(screen_w, content) as f32) * scale).round() as u32, ((spec.height as f32) * scale).round() as u32);
    let pic = if w == 0 || h == 0 { None } else {
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        let levels = [0.3, 0.6, 0.9, 0.5, 0.7, 0.4, 0.8, 0.35, 0.55, 0.75, 0.45, 0.65];
        crate::island::paint(p, &mut canvas, w, h, scale, &spec, &d, &[], &levels);
        tiny_skia::Pixmap::from_vec(canvas, tiny_skia::IntSize::from_wh(w, h)?)
    };
    let clocked = crate::barclock::SAMPLED.load(std::sync::atomic::Ordering::Relaxed);
    if sampled_before { crate::barclock::SAMPLED.store(true, std::sync::atomic::Ordering::Relaxed); }
    KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() >= 4 { k.remove(0); } k.push((key, pic.clone(), clocked)); });
    pic
}

/// the wallpaper in a rounded box (a little screen on a card); nothing until its picture is ready
pub(crate) fn wall_thumb(pm: &mut PixmapMut, v: &Value, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32) {
    let wall = crate::wall::still_of(&word(v, "wallpaper.path", ""));
    if wall.is_empty() { return; }
    if let Some(pic) = picture(&wall, (w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32) { blit_round(pm, &pic, (x * s).round(), (y * s).round(), r * s); }
}

// ── Mini bars (MiniBars.qml): a card for each ──

/// where a card's own controls sit, from its top: (its height, the place picker, When it shows, Size, its two distances, Windows keep clear)
#[derive(Clone, Copy, Default)]
struct MiniGeo { h: f32, place: f32, show: f32, size: f32, edge: f32, side: f32, clear: f32 }
thread_local! { static MINI_GEO: std::cell::RefCell<std::collections::HashMap<usize, MiniGeo>> = std::cell::RefCell::new(std::collections::HashMap::new()); }
fn mini_key(key: &str) -> Option<(usize, &str)> { let rest = key.strip_prefix("mini:")?; let (i, what) = rest.split_once(':')?; Some((i.parse().ok()?, what)) }

/// one mini bar's card: its name and bin, its modules as chips to reorder or take out, every
/// module as a chip to add, and room left for its controls (drawn by their rows after it)
/// Mini bars: a big button for each screen, the one whose mini bars are below lit
fn mini_screens(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let screens = crate::prefs::mini_screens();
    if screens.is_empty() { return 0.0; }
    let picked = crate::prefs::mini_pick(&screens);
    let (container, high, _highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_acc_box = p.colors.m("on_primary_container", (230, 230, 240), 1.0);
    let (gap, h) = (12.0, 96.0);
    let n = screens.len() as f32;
    let bw = ((w - gap * (n - 1.0)) / n).max(120.0);
    for (k, (name, what)) in screens.iter().enumerate() {
        let bx = x + k as f32 * (bw + gap);
        let on = *name == picked;
        let hit = Hit::Set("mini:screen", crate::prefs::intern(name));
        let count = st.v["bar"]["minis"].as_array().map_or(0, |a| a.iter().filter(|m| m["screen"].as_str().is_none_or(|x| x.is_empty() || x == name)).count());
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let (ow, oc) = crate::draw::outline(text, accent);
            let t = crate::pick::tile("mini screen", k, on, hov);
            crate::prefs::boxed(pm, bx, y, bw, h, 20.0, t.fill(container, high, acc_box), ow * (1.0 - t.k), oc, s);
            let (fg, fg2) = (crate::draw::lerp(text, on_acc_box, t.k), crate::draw::lerp(sub, on_acc_box, t.k));
            crate::cc::glyph_f(p, pm, "desktop_windows", bx + 20.0 + 16.0, y + h / 2.0, 32.0, crate::draw::lerp(accent, on_acc_box, t.k), s, on);
            let tx = bx + 20.0 + 32.0 + 16.0;
            p.text_k(pm, name, tx * s, (y + h / 2.0 - 14.0) * s, 15.0 * s, fg, 5);
            p.text_k(pm, what, tx * s, (y + h / 2.0 + 6.0) * s, 11.0 * s, fg2, 0);
            let c = if count == 1 { "1 mini bar".to_string() } else { crate::i18n::trf("{} mini bars", &[&count]) };
            p.text_k(pm, &c, tx * s, (y + h / 2.0 + 24.0) * s, 11.0 * s, fg2, 0);
        }
        hits.push((bx, y, bw, h, hit));
    }
    h
}

fn mini_card(p: &mut Painter, pm: Option<&mut PixmapMut>, i: usize, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let m = &st.v["bar"]["minis"][i];
    let mods: Vec<String> = m["modules"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    let inner = w - 28.0;
    let name = |k: &str| crate::barpage::MODS.iter().find(|x| x.0 == k).map_or((k.to_string(), "widgets"), |x| (x.1.to_string(), x.2));
    // (its own modules: a chip each, with ‹ › to move it and × to take it out)
    let chip_w = |p: &mut Painter, k: &str, at: usize, n: usize| -> f32 { let (t, _) = name(k); 12.0 + 16.0 + 4.0 + p.width(&t, 11.0 * s) / s + 4.0 + 24.0 + if at > 0 { 28.0 } else { 0.0 } + if at + 1 < n { 28.0 } else { 0.0 } };
    let mut own_rows = 1;
    { let mut cx = 0.0; for (k, id) in mods.iter().enumerate() { let cw = chip_w(p, id, k, mods.len()); if cx + cw > inner && cx > 0.0 { own_rows += 1; cx = 0.0; } cx += cw + 6.0; } }
    let pill_w = |p: &mut Painter, t: &str| 24.0 + 16.0 + 6.0 + p.width(t, 11.0 * s) / s;
    let mut all_rows = 1;
    { let mut cx = 0.0; for md in crate::barpage::MODS { let cw = pill_w(p, md.1); if cx + cw > inner && cx > 0.0 { all_rows += 1; cx = 0.0; } cx += cw + 6.0; } }
    let own_h = own_rows as f32 * 40.0 - 6.0;
    let all_h = all_rows as f32 * 40.0 - 6.0;
    // (down the card: head 40, its chips, When it shows 40, Size 40, its distances 40 each, the words, every module, the last line 40; 10 between)
    let y_own = 14.0 + 40.0 + 10.0;
    let y_show = y_own + own_h + 10.0;
    let y_size = y_show + 40.0 + 10.0;
    let place = m["place"].as_str().unwrap_or("top-right");
    let (has_edge, has_side) = (place.starts_with("top") || place.starts_with("bottom"), place.ends_with("left") || place.ends_with("right"));
    let y_edge = y_size + 50.0;
    let y_side = y_edge + if has_edge { 50.0 } else { 0.0 };
    let y_words = y_side + if has_side { 50.0 } else { 0.0 };
    let y_all = y_words + 14.0 + 10.0;
    let y_clear = y_all + all_h + 10.0;
    let total = y_clear + 40.0 + 14.0;
    MINI_GEO.with(|g| { g.borrow_mut().insert(i, MiniGeo { h: total, place: 14.0, show: y_show, size: y_size, edge: y_edge, side: y_side, clear: y_clear }); });
    let mut pm = pm;
    let (container, high, highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let (ix, iy) = (x + 14.0, y);
    if let Some(pm) = pm.as_deref_mut() {
        let (ow, oc) = crate::draw::outline(text, accent);
        crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
        crate::cc::glyph_f(p, pm, "view_agenda", ix + 9.0, iy + 14.0 + 20.0, 18.0, accent, s, true);
        p.text_k(pm, &crate::i18n::trf("Mini bar {}", &[&(i + 1)]), (ix + 26.0) * s, (iy + 14.0 + 20.0) * s, 13.0 * s, text, 5);
        p.text_k(pm, "When it shows", ix * s, (iy + y_show + 20.0) * s, 11.0 * s, text, 0);
        p.text_k(pm, "Size", ix * s, (iy + y_size + 20.0) * s, 11.0 * s, text, 0);
        if has_edge { p.text_k(pm, if place.starts_with("top") { "Distance from the top" } else { "Distance from the bottom" }, ix * s, (iy + y_edge + 20.0) * s, 11.0 * s, text, 0); }
        if has_side { p.text_k(pm, "Distance from the side", ix * s, (iy + y_side + 20.0) * s, 11.0 * s, text, 0); }
        p.text_k(pm, "Modules: tap to add or take out", ix * s, (iy + y_words + 7.0) * s, 11.0 * s, sub, 0);
        if mods.iter().any(|k| k == "visualizer") { p.text_k(pm, "The visualiser shows while something plays (Bar → its settings: Show with nothing playing)", ix * s, (iy + y_clear + 20.0) * s, 10.0 * s, sub, 0); }
        let lw = p.width_k("Windows keep clear of it", 11.0 * s, 0) / s;
        p.text_k(pm, "Windows keep clear of it", (x + w - 90.0 - lw) * s, (iy + y_clear + 20.0) * s, 11.0 * s, text, 0);
    }
    // the bin
    {
        let hit = Hit::Set("act", crate::prefs::intern(&format!("mini.remove:{i}")));
        let (bx, by) = (x + w - 14.0 - 36.0, y + 14.0 + 2.0);
        if let Some(pm) = pm.as_deref_mut() {
            if st.hover.as_ref() == Some(&hit) { Painter::pill(pm, bx * s, by * s, 36.0 * s, 36.0 * s, 10.0 * s, fade(danger, 0.15)); }
            crate::cc::glyph_f(p, pm, "delete", bx + 18.0, by + 18.0, 19.0, danger, s, false);
        }
        hits.push((bx, by, 36.0, 36.0, hit));
    }
    // its modules
    if mods.is_empty() {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, "Empty: tap modules below (an empty one isn't shown)", ix * s, (iy + y_own + 17.0) * s, 13.0 * s, sub, 0); }
    } else {
        let (mut cx, mut cy) = (0.0f32, iy + y_own);
        for (k, id) in mods.iter().enumerate() {
            let cw = chip_w(p, id, k, mods.len());
            if cx + cw > inner && cx > 0.0 { cx = 0.0; cy += 40.0; }
            let (t, icon) = name(id);
            let bx = ix + cx;
            if let Some(pm) = pm.as_deref_mut() { Painter::pill(pm, bx * s, cy * s, cw * s, 34.0 * s, 10.0 * s, acc_box); }
            let mut at = bx + 6.0;
            let small = |p: &mut Painter, pm: &mut Option<&mut PixmapMut>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, at: f32, glyph: &str, op: &str, tint: tiny_skia::Color| {
                let hit = Hit::Set("mini:mod", crate::prefs::intern(&format!("{i}:{op}:{id}")));
                if let Some(pm) = pm.as_deref_mut() {
                    if st.hover.as_ref() == Some(&hit) { Painter::pill(pm, at * s, (cy + 5.0) * s, 24.0 * s, 24.0 * s, 12.0 * s, tint); }
                    crate::cc::glyph_f(p, pm, glyph, at + 12.0, cy + 17.0, if glyph == "close" { 15.0 } else { 16.0 }, text, s, false);
                }
                hits.push((at, cy + 5.0, 24.0, 24.0, hit));
            };
            if k > 0 { small(p, &mut pm, hits, at, "chevron_left", "left", fade(text, 0.12)); at += 28.0; }
            if let Some(pm) = pm.as_deref_mut() {
                crate::cc::glyph_f(p, pm, icon, at + 8.0, cy + 17.0, 16.0, text, s, false);
                p.text_k(pm, &t, (at + 20.0) * s, (cy + 17.0) * s, 11.0 * s, text, 0);
            }
            at += 20.0 + p.width(&t, 11.0 * s) / s + 4.0;
            if k + 1 < mods.len() { small(p, &mut pm, hits, at, "chevron_right", "right", fade(text, 0.12)); at += 28.0; }
            small(p, &mut pm, hits, at, "close", "remove", fade(danger, 0.2));
            cx += cw + 6.0;
        }
    }
    // every module: on in the accent with a tick, a tap adds or takes it out
    let (mut cx, mut cy) = (0.0f32, iy + y_all);
    for md in crate::barpage::MODS {
        let cw = pill_w(p, md.1);
        if cx + cw > inner && cx > 0.0 { cx = 0.0; cy += 40.0; }
        let has = mods.iter().any(|k| k == md.0);
        let hit = Hit::Set("mini:mod", crate::prefs::intern(&format!("{i}:{}:{}", if has { "remove" } else { "add" }, md.0)));
        let bx = ix + cx;
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            Painter::pill(pm, bx * s, cy * s, cw * s, 34.0 * s, 10.0 * s, if has { accent } else if hov { high } else { highest });
            let ink = if has { on_accent } else { text };
            crate::cc::glyph_f(p, pm, if has { "check" } else { md.2 }, bx + 12.0 + 8.0, cy + 17.0, 16.0, ink, s, false);
            p.text_k(pm, md.1, (bx + 12.0 + 16.0 + 6.0) * s, (cy + 17.0) * s, 11.0 * s, ink, 0);
        }
        hits.push((bx, cy, cw, 34.0, hit));
        cx += cw + 6.0;
    }
    total
}

// ── Microphone & camera (Devices.qml) ──

/// the microphones (id, name, the one in use) and the first camera's name, read when the page opens
#[derive(Default, Clone)]
pub struct Devices { asked: bool, pub mics: Vec<(String, String, bool)>, pub camera: String }
pub static DEVICES: std::sync::Mutex<Option<Devices>> = std::sync::Mutex::new(None);
fn devices<R>(f: impl FnOnce(&mut Devices) -> R) -> R { let mut g = DEVICES.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Devices::default)) }
pub fn devices_load() {
    std::thread::spawn(|| {
        // (from PipeWire's own list: every real input, and the one in use by its name. `wpctl
        // status` puts an interface's inputs under Filters when it splits its channels (the EVO4
        // does): none of them was listed, so the one in use was never marked)
        let mut mics = pw_mics();
        let out = if mics.is_empty() { std::process::Command::new("wpctl").arg("status").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default() } else { String::new() };
        let (mut audio, mut inside) = (false, false);
        for l in out.lines() {
            if l.starts_with("Audio") { audio = true; continue; }
            if l.starts_with("Video") || l.starts_with("Settings") { audio = false; }
            if !audio { continue; }
            if l.contains("Sources:") { inside = true; continue; }
            if inside {
                let t = l.trim_start_matches(|c: char| c == '│' || c == '├' || c == '└' || c == '─' || c.is_whitespace());
                let (star, t) = match t.strip_prefix('*') { Some(r) => (true, r.trim_start()), None => (false, t) };
                let Some((id, rest)) = t.split_once('.') else { inside = false; continue };
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) { inside = false; continue; }
                let name = rest.split('[').next().unwrap_or("").trim().to_string();
                if !name.is_empty() { mics.push((id.to_string(), name, star)); }
            }
        }
        // (no star: the one PipeWire uses by default)
        if !mics.iter().any(|m| m.2) {
            let def = std::process::Command::new("wpctl").args(["inspect", "@DEFAULT_AUDIO_SOURCE@"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
            let id = def.lines().next().and_then(|l| l.trim().strip_prefix("id ")).and_then(|r| r.split(',').next()).unwrap_or("").to_string();
            for m in &mut mics { m.2 = m.0 == id; }
        }
        let camera = std::fs::read_dir("/sys/class/video4linux").into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path().join("name")).ok()).map(|n| n.trim().to_string()).find(|n| !n.is_empty()).unwrap_or_default();
        devices(|d| { d.mics = mics; d.camera = camera; });
        redraw();
    });
}
/// the inputs (id, name, in use) as PipeWire lists them (pw-dump); none when it can't be asked
fn pw_mics() -> Vec<(String, String, bool)> {
    let Ok(o) = std::process::Command::new("pw-dump").stderr(std::process::Stdio::null()).output() else { return Vec::new() };
    let Ok(Value::Array(all)) = serde_json::from_slice::<Value>(&o.stdout) else { return Vec::new() };
    let def = all.iter().filter(|x| x["props"]["metadata.name"].as_str() == Some("default")).flat_map(|x| x["metadata"].as_array().cloned().unwrap_or_default())
        .find(|m| m["key"].as_str() == Some("default.audio.source")).and_then(|m| m["value"]["name"].as_str().map(String::from)).unwrap_or_default();
    all.iter().filter_map(|x| {
        let p = &x["info"]["props"];
        if p["media.class"].as_str() != Some("Audio/Source") { return None; }
        let name = p["node.name"].as_str().unwrap_or("");
        let label = p["node.description"].as_str().or(p["node.nick"].as_str()).unwrap_or(name).to_string();
        Some((x["id"].as_u64()?.to_string(), label, !def.is_empty() && name == def))
    }).collect()
}
fn devices_now() -> Devices { if !devices(|d| std::mem::replace(&mut d.asked, true)) { devices_load(); } devices(|d| d.clone()) }

// ── Wallpaper (Wallpaper.qml) ──

/// the screens: (name, width, height), set by the shell as it draws Settings
pub static SCREENS: std::sync::Mutex<Vec<(String, u32, u32)>> = std::sync::Mutex::new(Vec::new());
pub fn screens() -> Vec<(String, u32, u32)> { SCREENS.lock().map(|s| s.clone()).unwrap_or_default() }

/// a picture cropped to fill `w` x `h`: made on a thread the first time (None until it's there),
/// the last few kept
static PICS_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// how many of the pages' pictures have come in (they're read off the main thread): something
/// that keeps a drawn page (the welcome tour) draws it again when this has changed
pub fn pictures_gen() -> u64 { PICS_GEN.load(std::sync::atomic::Ordering::Relaxed) }

/// (shared, not copied: a copy of the picture at every call, every frame, for each of the Bar
/// page's six little screens)
pub fn picture(path: &str, w: u32, h: u32) -> Option<std::sync::Arc<tiny_skia::Pixmap>> {
    use std::{sync::atomic::{AtomicUsize, Ordering::SeqCst}, time::Instant};
    struct Pic { key: (String, u32, u32), used: Instant, pic: Option<Option<std::sync::Arc<tiny_skia::Pixmap>>> }
    static PICS: std::sync::Mutex<Vec<Pic>> = std::sync::Mutex::new(Vec::new());
    static READING: AtomicUsize = AtomicUsize::new(0);
    // (one still being made finds its place gone and is dropped)
    fn rest() { PICS.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
    rests(rest);
    let key = (path.to_string(), w, h);
    let mut c = PICS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = c.iter_mut().find(|x| x.key == key) { x.used = Instant::now(); return x.pic.clone().flatten(); }
    // (a few at a time: each reads the whole wallpaper. Asked for at more sizes than were kept (a
    // window being resized), the ones being read were thrown out and begun again at every frame,
    // a hundred at once and gigabytes of memory. The next one in draws the page again, and this
    // one's asked for then)
    if READING.load(SeqCst) >= 4 { return None; }
    // (one still in use keeps its place, however many there are)
    if c.len() >= 8 { if let Some(i) = c.iter().enumerate().filter(|(_, x)| x.used.elapsed().as_secs() >= 2).min_by_key(|(_, x)| x.used).map(|(i, _)| i) { c.remove(i); } }
    c.push(Pic { key: key.clone(), used: Instant::now(), pic: None });
    drop(c);
    READING.fetch_add(1, SeqCst);
    std::thread::spawn(move || {
        // (counted down whatever happens in here, and before the page is drawn again)
        struct Done;
        impl Drop for Done { fn drop(&mut self) { READING.fetch_sub(1, SeqCst); PICS_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed); redraw(); } }
        let _done = Done;
        let pic = crate::wall::render(&std::path::PathBuf::from(&key.0), key.1, key.2).and_then(|px| tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(key.1, key.2)?)).map(std::sync::Arc::new);
        if let Ok(mut c) = PICS.lock() { if let Some(x) = c.iter_mut().find(|x| x.key == key) { x.pic = Some(pic); } }
    });
    None
}

// ── Style & colours (Styles.qml) ──

/// what's typed in "Find a colour theme"
pub static THEME_FILTER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn hexc(v: &Value) -> Option<tiny_skia::Color> {
    let t = v.as_str()?.trim_start_matches('#');
    if t.len() < 6 || !t.is_ascii() { return None; }
    Some(crate::draw::c(u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?, 255))
}
fn lum_of(v: &Value) -> f32 {
    let t = v.as_str().unwrap_or("#000000").trim_start_matches('#');
    let ch = |i: usize| t.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(0) as f32 / 255.0;
    0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
}
/// a plain rounded box, whatever the shell's own corners are (a style's or a theme's little picture)
fn rrect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: tiny_skia::Color) {
    if w <= 0.0 || h <= 0.0 { return; }
    let r = if crate::draw::look().square { 0.0 } else { r.min(w / 2.0).min(h / 2.0).max(0.0) };
    let mut pb = tiny_skia::PathBuilder::new();
    if r <= 0.01 { pb.push_rect(tiny_skia::Rect::from_xywh(x, y, w, h).unwrap_or(tiny_skia::Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap())); }
    else {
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
}

/// the styles, as their files say (read once)
fn style_list() -> std::rc::Rc<Vec<Value>> {
    use std::{cell::RefCell, rc::Rc};
    thread_local! { static L: RefCell<Option<Rc<Vec<Value>>>> = const { RefCell::new(None) }; }
    L.with(|l| l.borrow_mut().get_or_insert_with(|| Rc::new(crate::helper::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default())).clone())
}
/// the colour themes: (name, what it's like, its colours, its apps' colours), read once
/// (handed out as it is kept: a copy of every theme's colours was made for each picture of the page)
fn theme_list() -> std::rc::Rc<Vec<(String, String, Value, Value)>> {
    use std::{cell::RefCell, rc::Rc};
    thread_local! { static L: RefCell<Option<Rc<Vec<(String, String, Value, Value)>>>> = const { RefCell::new(None) }; }
    L.with(|l| l.borrow_mut().get_or_insert_with(|| Rc::new({
        let Some(dir) = crate::helper::shell_dir() else { return Rc::new(Vec::new()) };
        let mut names: Vec<String> = std::fs::read_dir(dir.join("themes")).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from)).filter(|n| n != "Matugen").collect();
        // (as the shell listed them: by name, capitals and small letters together)
        names.sort_by_key(|n| n.to_lowercase());
        names.into_iter().filter_map(|n| {
            let d: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("themes").join(format!("{n}.json"))).ok()?).ok()?;
            Some((n, d["desc"].as_str().unwrap_or("").to_string(), d["colors"].clone(), d["apps"].clone()))
        }).collect()
    })).clone())
}
/// (Look.paletteName: the one picked, else the style's own colours or the wallpaper's)
pub fn palette_name(v: &Value) -> String {
    let p = word(v, "theme.palette", "");
    // ("Matugen", as the old shell kept the wallpaper's colours)
    if p == "Matugen" { return "wallpaper".into(); }
    if !p.is_empty() { return p; }
    let st = crate::draw::style_now();
    if st["colors"].is_object() && st["matugen"].as_bool() != Some(true) { "style".into() } else { "wallpaper".into() }
}

/// whether a part this high at y (page units) falls on the picture at all
fn on_picture(pm: &PixmapMut, y: f32, h: f32, s: f32) -> bool { (y + h) * s >= 0.0 && y * s <= pm.height() as f32 }

/// A card's little window, drawn once and laid from then on for as long as nothing it goes by
/// changed and what's under it is the same, pixel for pixel (kept::over): the picture is the
/// one drawing it again gives. Its half a dozen smooth shapes were drawn anew for every card of
/// every picture: a fifth of each picture of the Style page
#[allow(clippy::too_many_arguments)]
fn style_window_kept(p: &mut Painter, pm: &mut PixmapMut, sty: &Value, x: f32, y: f32, w: f32, h: f32, s: f32) {
    let hs = (sty["hardShadow"].as_f64().unwrap_or(0.0) as f32).max(0.0);
    let (l, t) = ((x * s).floor() as i32, (y * s).floor() as i32);
    let area = (l - 1, t - 1, ((x + w + hs) * s).ceil() as i32 + 1, ((y + h + hs) * s).ceil() as i32 + 1);
    // (all it goes by: the style, the colours it borrows from the theme, its letters' font, its size and where it falls in a pixel)
    let named = palette_name(&crate::settings::current()) != "wallpaper";
    let roles: [u32; 4] = [("surface", (0x16, 0x16, 0x1c)), ("surface_container_high", (0x26, 0x26, 0x2e)), ("primary", (0xb6, 0xc4, 0xff)), ("on_surface", (0xe6, 0xe6, 0xee))].map(|(n, d)| if named { 0 } else { let c = p.colors.m(n, d, 1.0).to_color_u8(); u32::from_le_bytes([c.red(), c.green(), c.blue(), c.alpha()]) });
    let key = ("style window", sty.to_string(), named, roles, crate::draw::look().square, p.fonts_key(), [x * s - l as f32, y * s - t as f32, w, h, s].map(f32::to_bits));
    crate::kept::over_page(pm, key, area, |pm| style_window(p, pm, sty, &sty["colors"], x, y, w, h, s, false));
}

/// a style's little window at (x, y), `w` × `h`: its own background, outline and hard shadow, a tile
/// with "Aa" in its accent and three lines beside it. `whole`: all of its box filled (a piece of a
/// card that comes apart: cut to its shape after), the tile `aa` across it (0 … 1)
#[allow(clippy::too_many_arguments)]
fn style_window(p: &mut Painter, pm: &mut PixmapMut, sty: &Value, pc: &Value, x: f32, y: f32, w: f32, h: f32, s: f32, whole: bool) {
    let named = palette_name(&crate::settings::current()) != "wallpaper";
    // (Theme.m: the wallpaper's role, or its stand-in while a style's or a theme's colours are in use)
    let role = |p: &Painter, name: &str, d: (u8, u8, u8)| if named { crate::draw::c(d.0, d.1, d.2, 255) } else { p.colors.m(name, d, 1.0) };
    let oled = sty["oled"].as_bool() == Some(true);
    let bg = if oled { crate::draw::c(0, 0, 0, 255) } else { hexc(&pc["base"]).unwrap_or_else(|| role(p, "surface", (0x16, 0x16, 0x1c))) };
    let panel = if oled { crate::draw::c(0x14, 0x14, 0x14, 255) } else { hexc(&pc["surface0"]).unwrap_or_else(|| role(p, "surface_container_high", (0x26, 0x26, 0x2e))) };
    let acc = hexc(&pc["mauve"]).unwrap_or_else(|| role(p, "primary", (0xb6, 0xc4, 0xff)));
    let sink = hexc(&pc["text"]).unwrap_or_else(|| role(p, "on_surface", (0xe6, 0xe6, 0xee)));
    let rad = if sty["square"].as_bool() == Some(true) { 0.0 } else { (6.0 * sty["radiusScale"].as_f64().unwrap_or(1.0) as f32).min(14.0) };
    let see = if sty["opaque"].as_bool() == Some(false) && !whole { 0.8 } else { 1.0 };
    if whole {
        // (a piece: its colours to its very edges, a tile and its lines small in the middle of it)
        rrect(pm, x * s, y * s, w * s, h * s, 0.0, bg);
        let (cx, t) = (x + w / 2.0, 26.0);
        rrect(pm, (cx - t / 2.0) * s, y * s + (h - t) / 2.0 * s, t * s, t * s, (rad * 1.2).min(t / 2.0) * s, acc);
        // (two looks with the same main colour are told apart by their others)
        if sty["schemes"].is_array() { for (q, n) in ["mauve", "pink", "green"].iter().enumerate() { if let Some(c) = hexc(&pc[*n]) { rrect(pm, (cx - 13.0 + 9.0 * q as f32) * s, (y + (h + t) / 2.0 + 3.0) * s, 8.0 * s, 2.0 * s, 0.0, c); } } }
        let aw = p.width_k("Aa", 11.0 * s, 3) / s;
        p.text_k(pm, "Aa", (cx - aw / 2.0) * s, (y + h / 2.0) * s, 11.0 * s, bg, 3);
        return;
    }
    let hs = sty["hardShadow"].as_f64().unwrap_or(0.0) as f32;
    if hs > 0.0 { let dark = 0.3 * bg.red() + 0.6 * bg.green() + 0.1 * bg.blue() < 0.5; rrect(pm, (x + hs) * s, (y + hs) * s, w * s, h * s, (rad + 4.0) * s, fade(if dark { tiny_skia::Color::BLACK } else { sink }, see)); }
    let ow = sty["outline"][0].as_f64().unwrap_or(0.0) as f32;
    if ow > 0.0 {
        let oc = match sty["outlineRole"].as_str().unwrap_or("") { "accent" | "accentSoft" => acc, "ink" | "text" => sink, _ => fade(sink, 0.25) };
        rrect(pm, x * s, y * s, w * s, h * s, (rad + 4.0) * s, fade(oc, see));
        rrect(pm, (x + ow) * s, (y + ow) * s, (w - 2.0 * ow) * s, (h - 2.0 * ow) * s, (rad + 4.0 - ow).max(0.0) * s, bg);
    } else { rrect(pm, x * s, y * s, w * s, h * s, (rad + 4.0) * s, fade(bg, see)); }
    // (a tile with "Aa" in the accent, three lines beside it)
    let rx = x + (w - 132.0) / 2.0;
    let my = y + h / 2.0;
    rrect(pm, rx * s, (my - 22.0) * s, 44.0 * s, 44.0 * s, (rad * 1.5).min(22.0) * s, acc);
    let aw = p.width_k("Aa", 17.0 * s, 3) / s;
    p.text_k(pm, "Aa", (rx + (44.0 - aw) / 2.0) * s, my * s, 17.0 * s, bg, 3);
    let lx = rx + 52.0;
    rrect(pm, lx * s, (my - 21.0) * s, 80.0 * s, 10.0 * s, rad.min(5.0) * s, panel);
    rrect(pm, lx * s, (my - 5.0) * s, 56.0 * s, 10.0 * s, rad.min(5.0) * s, panel);
    rrect(pm, lx * s, (my + 11.0) * s, 68.0 * s, 10.0 * s, rad.min(5.0) * s, fade(acc, 0.6));
}

/// one look on a card that comes apart: what a click on it picks ("aqua", "cyberpunk:yellow"), its
/// short name, its style and its colours, whether it's the one in use
struct Piece { pick: String, name: String, sty: Value, colours: Value, on: bool }
/// a card of the gallery: its name, what it's like, whether it's in use, its looks (one: a plain
/// card; more: they lie side by side with a slash between them, and a click takes them apart)
struct StyleCard { id: String, name: String, desc: String, on: bool, pieces: Vec<Piece> }
/// the gallery's cards: styles of one family (Frutiger and Aqua Aero) share one, and a style's sets
/// of colours (Cyberpunk's) are its pieces. `cur`: the style in use, `set`: Cyberpunk's colours in use
fn style_groups(list: &[Value], cur: &str, set: &str) -> Vec<StyleCard> {
    let tx = |v: &Value| v.as_str().unwrap_or("").to_string();
    list.iter().filter(|x| x["family"].is_null()).map(|x| {
        let id = tx(&x["id"]);
        let kin: Vec<&Value> = list.iter().filter(|k| k["family"].as_str() == Some(id.as_str())).collect();
        let mut card = StyleCard { name: tx(&x["name"]), desc: tx(&x["desc"]), on: id == cur, pieces: Vec::new(), id: id.clone() };
        if !kin.is_empty() {
            card.name = tx(&x["familyName"]);
            card.pieces = std::iter::once(x).chain(kin).map(|k| Piece { pick: tx(&k["id"]), name: tx(&k["short"]), sty: k.clone(), colours: k["colors"].clone(), on: k["id"].as_str() == Some(cur) }).collect();
            card.on = card.pieces.iter().any(|k| k.on);
            // (what's in use said under it: "Aqua", else what the two are)
            card.desc = if card.on { list.iter().find(|k| k["id"].as_str() == Some(cur)).map_or(String::new(), |k| tx(&k["desc"])) } else { tx(&x["familyDesc"]) };
        } else if let Some(sets) = x["schemes"].as_array() {
            let used = sets.iter().position(|c| c["id"].as_str() == Some(set)).unwrap_or(0);
            card.pieces = sets.iter().enumerate().map(|(k, c)| Piece { pick: format!("{id}:{}", tx(&c["id"])), name: tx(&c["name"]), sty: x.clone(), colours: c["colors"].clone(), on: card.on && k == used }).collect();
            if card.on { card.desc = tx(&sets[used]["desc"]); }
        }
        card
    }).collect()
}
/// where the slashes between a card's pieces stand: piece `i` of `n` in a box `w` × `h` as its four
/// corners, `gap` between two pieces, the slashes leaning `lean` over their height
fn piece_shape(i: usize, n: usize, w: f32, h: f32, gap: f32, lean: f32) -> [(f32, f32); 4] {
    let at = |k: usize, side: f32| -> (f32, f32) {
        if k == 0 { return (0.0, 0.0); }
        if k == n { return (w, w); }
        let b = w * k as f32 / n as f32 + side * gap / 2.0;
        (b + lean / 2.0, b - lean / 2.0)
    };
    let (l, r) = (at(i, 1.0), at(i + 1, -1.0));
    [(l.0, 0.0), (r.0, 0.0), (r.1, h), (l.1, h)]
}
/// one piece of a card that comes apart, drawn in its colours and cut to its shape: `k` how far
/// apart they are (0: one picture with slashes over it … 1: each by itself with its name on it),
/// `lift` how far this one's up (the pointer on it)
#[allow(clippy::too_many_arguments)]
fn style_piece(p: &mut Painter, pm: &mut PixmapMut, c: &Piece, i: usize, n: usize, (x, y, w, h): (f32, f32, f32, f32), r: f32, s: f32, k: f32, lift: f32) {
    let (pw, ph) = ((w * s).ceil() as u32, (h * s).ceil() as u32);
    let (Some(mut pic), Some(mut mask)) = (tiny_skia::Pixmap::new(pw.max(1), ph.max(1)), tiny_skia::Mask::new(pw.max(1), ph.max(1))) else { return };
    let shape = piece_shape(i, n, w, h, 2.0 + 6.0 * k, h * 0.3).map(|q| (q.0 * s, q.1 * s));
    // (each by itself has round corners of its own along the slashes too; together only the card's)
    let Some(path) = soft_shape(&shape, [r, r, r, r].map(|v| v * s).iter().enumerate().map(|(q, v)| {
        let outer = (i == 0 && (q == 0 || q == 3)) || (i + 1 == n && (q == 1 || q == 2));
        if outer { *v } else { *v * k }
    }).collect::<Vec<_>>().as_slice()) else { return };
    mask.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
    {
        let pm = &mut pic.as_mut();
        // (together: the one little window each would have, so it's one picture in two or three
        // colours; apart: each its own, its name under its tile)
        let slot = w / n as f32;
        let mid = slot * (i as f32 + 0.5);
        if k < 0.999 { style_window(p, pm, &c.sty, &c.colours, 0.0, 0.0, w, h, s, false); }
        if k > 0.001 {
            let Some(mut own) = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)) else { return };
            {
                let o = &mut own.as_mut();
                let bg = hexc(&c.colours["base"]).unwrap_or(p.colors.card());
                rrect(o, 0.0, 0.0, w * s, h * s, 0.0, bg);
                style_window(p, o, &c.sty, &c.colours, mid - slot / 2.0, h / 2.0 - 31.0, slot, 34.0, s, true);
                let ink = hexc(&c.colours["text"]).unwrap_or(p.colors.text);
                // (the piece leans: its middle lies further left down where its name is)
                let room = (slot - 18.0).max(20.0) * s;
                let nx = mid - 0.3 * 18.0;
                let mut px = 12.0;
                let name = crate::i18n::tr(&c.name).to_string();
                while px > 8.5 && p.width_k(&name, px * s, 5) > room { px -= 0.5; }
                let name = p.fit(&name, px * s, 5, room);
                let tw = p.width_k(&name, px * s, 5);
                p.text_k(o, &name, nx * s - tw / 2.0, (h / 2.0 + 18.0) * s, px * s, ink, 5);
                if c.on { let acc = hexc(&c.colours["mauve"]).unwrap_or(p.colors.accent); rrect(o, (nx - 12.6) * s, (h / 2.0 + 30.0) * s, 18.0 * s, 3.0 * s, 1.5 * s, acc); }
            }
            pm.draw_pixmap(0, 0, own.as_ref(), &tiny_skia::PixmapPaint { opacity: k.min(1.0), ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
        if let Some(edge) = hexc(&c.colours["mauve"]).map(|e| fade(e, k * (0.35 + 0.65 * lift.min(1.0)))) { crate::faces::stroke(pm, &path, edge, 2.5 * s); }
    }
    pic.as_mut().apply_mask(&mask);
    crate::draw::blit_over(pm, &pic, (x * s).round() as i32, ((y - 3.0 * lift * k) * s).round() as i32, None);
}
/// a shape with straight sides, each corner rounded by its radius (px)
fn soft_shape(pts: &[(f32, f32)], r: &[f32]) -> Option<tiny_skia::Path> {
    let n = pts.len();
    let mut pb = tiny_skia::PathBuilder::new();
    for i in 0..n {
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let toward = |q: (f32, f32)| { let l = (q.0 - b.0).hypot(q.1 - b.1).max(0.01); let d = r[i].min(l / 2.0); (b.0 + (q.0 - b.0) / l * d, b.1 + (q.1 - b.1) / l * d) };
        let (u, v) = (toward(a), toward(c));
        if i == 0 { pb.move_to(u.0, u.1) } else { pb.line_to(u.0, u.1) }
        pb.quad_to(b.0, b.1, v.0, v.1);
    }
    pb.close();
    pb.finish()
}

thread_local! { /// the card taken apart (its style's id)
    static APART: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }
/// `pick` (a style, or a style and its colours) is a piece of the card that's apart now
pub fn is_piece(pick: &str) -> bool {
    let Some(a) = APART.with(|a| a.borrow().clone()) else { return false };
    let id = pick.split(':').next().unwrap_or(pick);
    id == a || style_list().iter().any(|x| x["id"].as_str() == Some(id) && x["family"].as_str() == Some(a.as_str()))
}
/// a press on a card with several looks: it comes apart (or together again); a press anywhere else
/// puts it together
pub fn style_apart(id: Option<&str>) { APART.with(|a| { let mut a = a.borrow_mut(); *a = if a.as_deref() == id { None } else { id.map(String::from) }; }); }

fn style_cards(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let list = style_list();
    let cur = { let v = word(&st.v, "theme.style", "material"); if list.iter().any(|x| x["id"].as_str() == Some(v.as_str())) { v } else { "material".into() } };
    let groups = style_groups(&list, &cur, &word(&st.v, "theme.cyber.colours", "hud"));
    let open = APART.with(|a| a.borrow().clone());
    let cw = (w - 16.0) / 3.0;
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_ink = crate::draw::lerp(text, acc_box, 0.18);
    for (i, card) in groups.iter().enumerate() {
        let (cx, cy) = (x + (i % 3) as f32 * (cw + 8.0), y + (i / 3) as f32 * 146.0);
        let n = card.pieces.len();
        let apart = n > 1 && open.as_deref() == Some(card.id.as_str());
        let hit = if n > 1 { Hit::Set("style:apart", crate::prefs::intern(&card.id)) } else { Hit::Set("theme.style", crate::prefs::intern(&card.id)) };
        // (only the cards on the picture: a scroll showed a row or two of them, and drew all)
        if let Some(pm) = pm.as_deref_mut().filter(|pm| on_picture(pm, cy, 138.0, s)) {
            let hov = st.hover.as_ref() == Some(&hit);
            let t = crate::pick::tile("style", i, card.on, hov);
            crate::draw::capped(crate::draw::card_corner(16.0, cw, 138.0) * s, || Painter::pill(pm, cx * s, cy * s, cw * s, 138.0 * s, 16.0 * s, t.fill(high, highest, acc_box)));
            // (in from the corners as far as their roundness needs, as the shell's StyleCard)
            // (as far as its corners as drawn need, Roundness and the style on them: the preview and
            // the words keep inside the curve, the preview shorter when the corners take more room)
            let pad = crate::draw::pad_in(16.0, cw, 138.0, 10.0);
            let (bx, by, bw) = (cx + pad, cy + pad.max(10.0), cw - 2.0 * pad);
            let bh = (138.0 - 2.0 * pad - 40.0).clamp(48.0, 74.0);
            let (ny, dy) = (by + bh + 8.0 + 8.5, by + bh + 8.0 + 8.5 + 17.0);
            let k = if n > 1 { st.motion.to(crate::draw::mid("style apart", i), apart as u8 as f32, 320.0, crate::draw::ENTER) } else { 0.0 };
            let words = (1.0 - k * 2.5).max(0.0);
            if words > 0.0 {
                p.text_k(pm, &card.name, (cx + pad) * s, ny * s, 13.0 * s, fade(text, words), 5);
                let room = (cw - 2.0 * pad) * s;
                let d = p.fit(crate::i18n::tr(&card.desc), 10.0 * s, 0, room);
                p.text_k(pm, &d, (cx + pad) * s, dy * s, 10.0 * s, fade(crate::draw::lerp(sub, on_ink, t.k), words), 0);
                if t.k > 0.01 { crate::cc::glyph_f(p, pm, "check_circle", cx + cw - pad - 18.0 + 9.0, ny + 0.5, 18.0 * (0.6 + 0.4 * t.k), fade(accent, words * t.k), s, true); }
            }
            if n > 1 {
                // (apart: they take the whole card, its words gone)
                let h = bh + (cy + 138.0 - pad.max(10.0) - by - bh) * k;
                let r = if crate::draw::look().square || crate::draw::look().chamfer { 0.0 } else { crate::draw::theme_corner(h, 0.0).min(14.0) };
                for (q, piece) in card.pieces.iter().enumerate() {
                    let on = apart && st.hover.as_ref() == Some(&Hit::Set("theme.style", crate::prefs::intern(&piece.pick)));
                    let lift = st.motion.to(crate::draw::mid("style piece", i * 8 + q), on as u8 as f32, 160.0, crate::draw::STANDARD);
                    style_piece(p, pm, piece, q, n, (bx, by, bw, h), r, s, k, lift);
                }
            } else {
                // (the style as the list has it: it was copied whole for every card of every picture)
                static NONE: Value = Value::Null;
                let sty = list.iter().find(|x| x["id"].as_str() == Some(card.id.as_str())).unwrap_or(&NONE);
                style_window_kept(p, pm, sty, bx, by, bw, bh, s);
            }
        }
        if apart {
            // (each piece picks its look: first, the card itself under them puts them together again)
            let slot = cw / n as f32;
            for (q, piece) in card.pieces.iter().enumerate() { hits.push((cx + slot * q as f32, cy, slot, 138.0, Hit::Set("theme.style", crate::prefs::intern(&piece.pick)))); }
        }
        hits.push((cx, cy, cw, 138.0, hit));
    }
    groups.len().div_ceil(3) as f32 * 146.0 - 8.0
}

/// the colour themes, dark ones then light ones, each a little window in its colours (ThemeCard)
fn theme_cards_all(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let all = theme_list();
    // (what's typed, while it's being typed too)
    let typed = st.rows.iter().position(|r| r.key == "look:themefilter").and_then(|i| st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone()));
    let filter = typed.unwrap_or_else(|| THEME_FILTER.lock().map(|f| f.clone()).unwrap_or_default()).to_lowercase();
    let words: Vec<&str> = filter.split_whitespace().collect();
    let shown: Vec<&(String, String, Value, Value)> = all.iter().filter(|t| {
        if words.is_empty() { return true; }
        let hay = format!("{} {} {}", t.0, t.1, if lum_of(&t.2["base"]) < 0.5 { "dark" } else { "light" }).to_lowercase();
        words.iter().all(|w| hay.contains(w))
    }).collect();
    let cur = palette_name(&st.v);
    let (_, high, _, text, sub, accent) = tones(p);
    let mut pm = pm;
    let mut yy = y;
    let matu = words.iter().all(|w| "matugen wallpaper from your wallpaper material you".contains(w));
    if shown.is_empty() && !matu && !words.is_empty() {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &crate::i18n::trf("No colour theme matches \u{201c}{}\u{201d}", &[&filter.trim()]), (x + crate::prefrail::in_()) * s, (yy + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let cw = (w - 24.0) / 4.0;
    let mut picked = None;
    // (colours made from the wallpaper (Matugen): a card of its own, first, the wallpaper behind it)
    if matu {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, "From your wallpaper", (x + crate::prefrail::in_()) * s, (yy + 7.0) * s, 11.0 * s, sub, 0); }
        yy += 14.0 + 8.0;
        let hit = Hit::Set("theme.palette", crate::prefs::intern("wallpaper"));
        // (its wallpaper read ahead, while the card is still further down the page: from the
        // moment the page is measured, which is before any of it is drawn)
        card_picture_soon(&crate::wall::still_of(&matugen_now().0), (cw * s).round() as u32, (92.0 * s).round() as u32);
        if let Some(pm) = pm.as_deref_mut().filter(|_| yy + 92.0 > 0.0 && yy < 1200.0) {
            let hov = st.hover.as_ref() == Some(&hit);
            matugen_card(p, pm, x, yy, cw, cur == "wallpaper", hov, s);
        }
        if cur == "wallpaper" { picked = Some((x, yy, cw, 92.0)); }
        hits.push((x, yy, cw, 92.0, hit));
        yy += 100.0 + 6.0;
    }
    for (part, label) in [(true, "Dark themes"), (false, "Light themes")] {
        let list: Vec<&&(String, String, Value, Value)> = shown.iter().filter(|t| (lum_of(&t.2["base"]) < 0.5) == part).collect();
        if list.is_empty() { continue; }
        if !part && yy > y { yy += 6.0; }
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &format!("{label}  ·  {}", list.len()), (x + crate::prefrail::in_()) * s, (yy + 7.0) * s, 11.0 * s, sub, 0); }
        yy += 14.0 + 8.0;
        for (i, t) in list.iter().enumerate() {
            let (cx, cy) = (x + (i % 4) as f32 * (cw + 8.0), yy + (i / 4) as f32 * 100.0);
            let on = t.0 == cur;
            if on { picked = Some((cx, cy, cw, 92.0)); }
            let hit = Hit::Set("theme.palette", crate::prefs::intern(&t.0));
            if let Some(pm) = pm.as_deref_mut().filter(|_| cy + 92.0 > 0.0 && cy < 1200.0) {
                let k = &t.2;
                let ink = hexc(&k["text"]).unwrap_or(text);
                let hov = st.hover.as_ref() == Some(&hit);
                let mark = crate::pick::tile("colour theme", if part { i + 1 } else { i + 1000 }, on, hov);
                let tk = mark.k;
                crate::prefs::boxed(pm, cx, cy, cw, 92.0, 14.0, hexc(&k["base"]).unwrap_or(high), 1.0, fade(ink, 0.15 + 0.25 * mark.hov), s);
                let pad = crate::draw::pad_in(14.0, cw, 92.0, 12.0);
                let mut name = t.0.clone();
                let room = (cw - 2.0 * pad - 30.0) * s;
                name = p.fit(&name, 13.0 * s, 5, room);
                p.text_k(pm, &name, (cx + pad) * s, (cy + 10.0 + 9.0) * s, 13.0 * s, ink, 5);
                if tk > 0.01 { crate::cc::glyph_f(p, pm, "check_circle", cx + cw - pad - 9.0, cy + 10.0 + 9.0, 18.0 * (0.6 + 0.4 * tk), fade(hexc(&k["mauve"]).unwrap_or(accent), tk), s, true); }
                let a = if t.3.is_object() { &t.3 } else { k };
                let (rx, ry, rw) = (cx + pad, cy + 10.0 + 18.0 + 6.0, cw - 2.0 * pad);
                // (the theme's little picture, ten filled shapes: kept (kept::over), and used again
                // while what's under it is the same pixel for pixel. Scrolling moves it by whole
                // pixels: it's kept by where it lies within a pixel, not by where on the page)
                let low = tones(p).0;
                let bits = |c: tiny_skia::Color| [c.red().to_bits(), c.green().to_bits(), c.blue().to_bits(), c.alpha().to_bits()];
                let key = ("theme picture", &t.0, crate::draw::look().square, [(rx * s).fract().to_bits(), (ry * s).fract().to_bits(), (rw * s).to_bits(), s.to_bits()], bits(low), bits(accent), bits(text));
                let area = ((rx * s).floor() as i32 - 1, (ry * s).floor() as i32 - 1, ((rx + rw) * s).ceil() as i32 + 1, ((ry + 26.0 + 6.0 + 12.0) * s).ceil() as i32 + 1);
                crate::kept::over_page(pm, key, area, |pm| {
                rrect(pm, rx * s, ry * s, rw * s, 26.0 * s, 6.0 * s, hexc(if t.3.is_object() { &a["base"] } else { &a["surface0"] }).unwrap_or(low));
                rrect(pm, (rx + 6.0) * s, (ry + 6.0) * s, 34.0 * s, 14.0 * s, 7.0 * s, hexc(&a["mauve"]).unwrap_or(accent));
                rrect(pm, (rx + 48.0) * s, (ry + 10.5) * s, rw * 0.4 * s, 5.0 * s, 2.5 * s, fade(hexc(&a["text"]).unwrap_or(text), 0.6));
                for (n, name) in ["red", "peach", "yellow", "green", "teal", "blue", "pink"].iter().enumerate() {
                    if let Some(c) = hexc(&k[*name]) { rrect(pm, (rx + n as f32 * 16.0) * s, (ry + 26.0 + 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, c); }
                }
                });
            }
            hits.push((cx, cy, cw, 92.0, hit));
        }
        yy += list.len().div_ceil(4) as f32 * 100.0;
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "colour theme", picked, (x, y), 14.0, 3.0, accent, s); }
    (yy - y - 8.0).max(0.0)
}
pub fn theme_count() -> usize { theme_list().len() }

/// Matugen's colours as it last made them (the shell's state, next-palette.json): the picture it
/// took them from, and seven of them for a card's dots; read again only when the file changes
fn matugen_now() -> (String, Vec<tiny_skia::Color>) {
    use std::cell::RefCell;
    thread_local! { static KEPT: RefCell<Option<(std::time::SystemTime, String, Vec<tiny_skia::Color>)>> = const { RefCell::new(None) }; }
    let state = std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    let path = format!("{state}/monolith/next-palette.json");
    let Some(at) = std::fs::metadata(&path).and_then(|m| m.modified()).ok() else { return (String::new(), Vec::new()) };
    KEPT.with(|k| {
        if let Some((t, img, dots)) = k.borrow().as_ref() { if *t == at { return (img.clone(), dots.clone()); } }
        let v: Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        // (a colour is "#rrggbb", or one per mode: the dark one, else the default)
        let col = |c: &Value| c.as_str().or_else(|| c["dark"]["color"].as_str()).or_else(|| c["default"]["color"].as_str()).or_else(|| c["color"].as_str()).and_then(|h| hexc(&Value::String(h.into())));
        let dots: Vec<tiny_skia::Color> = ["base08", "base09", "base0a", "base0b", "base0c", "base0d", "base0e"].iter().filter_map(|n| col(&v["base16"][*n])).collect();
        let img = v["image"].as_str().unwrap_or_default().to_string();
        *k.borrow_mut() = Some((at, img.clone(), dots.clone()));
        (img, dots)
    })
}

/// a picture `w` x `h` px, cropped to fill, kept for the next frame (the Matugen card's wallpaper)
fn card_picture(path: &str, w: u32, h: u32) -> Option<tiny_skia::Pixmap> { card_picture_or(path, w, h, true) }
/// The same picture, begun on a thread of its own before its card shows: the page's first
/// picture says the card is coming. Reading the wallpaper took about 100 ms in the middle of the
/// scroll that brought the card into view: the page stood still for that long
fn card_picture_soon(path: &str, w: u32, h: u32) { let _ = card_picture_or(path, w, h, false); }
/// `wanted`: the picture itself, waited for if it's still being read. Not wanted: only begun
fn card_picture_or(path: &str, w: u32, h: u32, wanted: bool) -> Option<tiny_skia::Pixmap> {
    use std::cell::RefCell;
    enum Pic { Ready(Option<tiny_skia::Pixmap>), Read(std::thread::JoinHandle<Option<Vec<u8>>>) }
    thread_local! { static KEPT: RefCell<Option<(String, u32, u32, Pic)>> = const { RefCell::new(None) }; }
    fn rest() { KEPT.with(|k| *k.borrow_mut() = None); }
    rests(rest);
    if path.is_empty() || w == 0 || h == 0 { return None; }
    let made = |px: Option<Vec<u8>>| px.and_then(|px| tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w, h)?));
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let same = k.as_ref().is_some_and(|(p, kw, kh, _)| p == path && *kw == w && *kh == h);
        if !same {
            let pic = if wanted { Pic::Ready(made(crate::wall::render(&std::path::PathBuf::from(path), w, h))) } else {
                let at = std::path::PathBuf::from(path);
                match std::thread::Builder::new().name("card picture".into()).spawn(move || crate::wall::render(&at, w, h)) { Ok(t) => Pic::Read(t), Err(_) => return None }
            };
            *k = Some((path.to_string(), w, h, pic));
        }
        if !wanted { return None; }
        // (still being read: waited for, the very picture it would have read here)
        if let Some((_, _, _, pic)) = k.as_mut() {
            if let Pic::Read(_) = pic {
                let Pic::Read(t) = std::mem::replace(pic, Pic::Ready(None)) else { return None };
                *pic = Pic::Ready(made(t.join().ok().flatten()));
            }
            if let Pic::Ready(p) = pic { return p.clone(); }
        }
        None
    })
}

/// the Matugen card: colours made from your wallpaper, the wallpaper itself behind its name
#[allow(clippy::too_many_arguments)]
fn matugen_card(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, cw: f32, on: bool, hov: bool, s: f32) {
    let (_, high, _, text, _, accent) = tones(p);
    let (img, dots) = matugen_now();
    let (ch, r) = (92.0, 14.0);
    Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, r * s, high);
    if let Some(pic) = card_picture(&crate::wall::still_of(&img), (cw * s).round() as u32, (ch * s).round() as u32) {
        if let Some(mut mask) = tiny_skia::Mask::new(pm.width(), pm.height()) {
            crate::draw::pill_mask(&mut mask, cx * s, cy * s, cw * s, ch * s, r * s);
            pm.draw_pixmap((cx * s).round() as i32, (cy * s).round() as i32, pic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), Some(&mask));
        }
        // (darkened under the words and dots, so they read on any picture)
        Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, r * s, tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, if hov { 0.28 } else { 0.38 }).unwrap_or(high));
    }
    let white = tiny_skia::Color::from_rgba(1.0, 1.0, 1.0, 1.0).unwrap_or(text);
    let t = crate::pick::tile("colour theme", 0, on, hov);
    Painter::outlined(pm, cx * s, cy * s, cw * s, ch * s, r * s, tiny_skia::Color::TRANSPARENT, s, fade(white, 0.2 + 0.25 * t.hov));
    let pad = crate::draw::pad_in(14.0, cw, ch, 12.0);
    p.text_k(pm, "Matugen", (cx + pad) * s, (cy + 10.0 + 9.0) * s, 13.0 * s, white, 5);
    if t.k > 0.01 { crate::cc::glyph_f(p, pm, "check_circle", cx + cw - pad - 9.0, cy + 10.0 + 9.0, 18.0 * (0.6 + 0.4 * t.k), fade(accent, t.k), s, true); }
    for (n, c) in dots.iter().enumerate() {
        rrect(pm, (cx + pad + n as f32 * 16.0) * s, (cy + ch - pad - 12.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, *c);
    }
}

thread_local! { static PREVIEW_CAP: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) }; }
/// how tall the bar preview's little screen may be (250 when not said): the welcome tour's bar
/// page gives it the room that's left, so the styles under it always fit
pub fn preview_cap(h: Option<f32>) { PREVIEW_CAP.with(|c| c.set(h)); }

/// a part of a page drawn by itself: its height (drawn too when there's a picture to draw on)
pub fn part(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, x: f32, y: f32, _w: f32, s: f32, _st: &mut Prefs, _hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> Option<f32> {
    // the start button's logo: Automatic, then every logo there is, as tiles to pick from
    if kind == "startlogo" { return Some(start_logos(p, pm, x, y, _w, s, _st, _hits)); }
    // (a second or third power button's: "powerlook:2")
    if let Some(n) = kind.strip_prefix("powerlook") { return Some(power_looks(p, pm, x, y, _w, s, _st, _hits, n.trim_start_matches(':').parse().unwrap_or(1))); }
    if let Some(name) = kind.strip_prefix("profcard:") { return Some(crate::profshot::card(p, pm, name, x, y, _w, s, _st, _hits)); }
    // a line across the page between two of its parts (prefs.rs: with_lines): a hairline, wavy
    // when the dividers are (Styles → Wavy lines), as the one between the sidebar's groups
    if kind == "line" || kind.starts_with("line:") {
        if let Some(pm) = pm { crate::draw::divider(pm, (x + 10.0) * s, (y + 2.5) * s, (_w - 20.0) * s, s, p.colors.hair); }
        return Some(6.0);
    }
    // a few words in small type over a group (a muted Label, 6 in and 8 down)
    if kind == "small:Clean up" {
        if let Some(pm) = pm {
            let c = crate::prefrail::dim(&p.colors);
            p.text_k(pm, &kind[6..], (x + crate::prefrail::in_()) * s, (y + 16.0) * s, 11.0 * s, c, 0);
            head_button(p, Some(pm), kind, x + _w, y + 16.0, 1.0, _st, _hits, s);
        }
        return Some(32.0);
    }
    if let Some(t) = kind.strip_prefix("small:") {
        if let Some(pm) = pm { let c = crate::prefrail::dim(&p.colors); p.text_k(pm, t, (x + crate::prefrail::in_()) * s, (y + 11.0) * s, 11.0 * s, c, 0); }
        return Some(19.0);
    }
    // a group's title in big type (a Label with Theme.sizeTitle, strong)
    if let Some(t) = kind.strip_prefix("title:") {
        let (t, top) = match t.strip_prefix('^') { Some(t) => (t, 10.0), None => (t, 0.0) };
        if let Some(pm) = pm { let c = p.colors.text; p.text_k(pm, t, (x + 4.0) * s, (y + top + 10.0) * s, 16.0 * s, c, 5); }
        return Some(top + 20.0);
    }
    let (x, y, w) = (x, y, _w);
    let (st, hits) = (_st, _hits);
    match kind {
        // the font as it looks: its name, a line in big type, a line of the things a shell shows
        "look:fontpreview" => {
            if let Some(pm) = pm {
                let (container, _, _, text, sub, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, 104.0, 16.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
                let fam = get(&st.v, "theme.font").as_str().filter(|f| !f.is_empty()).map(String::from).or_else(|| crate::draw::style_value("font").as_str().map(String::from)).unwrap_or_else(|| "JetBrains Mono".into());
                p.text_k(pm, &crate::i18n::trf("Preview: {}", &[&(fam)]), (x + 18.0) * s, (y + 21.0) * s, 11.0 * s, sub, 0);
                // (a wide font: a little smaller, so the sentence stays in its box)
                let small = |p: &mut Painter, t: &str, px: f32| { let have = p.width(t, px * s) / s; px * ((w - 36.0) / have.max(1.0)).min(1.0) };
                let line = "The quick brown fox jumps over the lazy dog";
                let px = small(p, line, 26.0);
                p.text_k(pm, line, (x + 18.0) * s, (y + 50.0) * s, px * s, text, 0);
                let line = "Settings  ·  21:47  ·  Wi-Fi on  ·  0123456789  ·  Àéîõü";
                let px = small(p, line, 15.0);
                p.text_k(pm, line, (x + 18.0) * s, (y + 81.0) * s, px * s, sub, 0);
            }
            return Some(104.0);
        }
        "menu:intro" => {
            let t = if crate::settings::is_still(&st.v) { crate::i18n::tr("Animations is off (Speeds & windows), so nothing here moves. Your choices are kept for when it's on") } else if on(&st.v, "theme.animations", true) { "How fast a Monolith menu (the launcher, Settings, the control centre…) opens and closes. Everything else keeps the speed in Speeds & windows. Opening never takes less than 130 ms, closing 100 ms: shorter than that it stops looking like movement. Point at the preview to play it." } else { "Animations are off (Speeds & windows), so menus appear at once." };
            return part(p, pm, &format!("text:{t}"), x, y, w, s, st, hits);
        }
        "ws:intro" if crate::settings::is_still(&st.v) => return part(p, pm, &format!("text:{}", crate::i18n::tr("Animations is off (Speeds & windows), so nothing here moves. Your choices are kept for when it's on")), x, y, w, s, st, hits),
        "ws:intro" => {
            let t = crate::i18n::trf("How workspaces move when you switch between them. Point at the preview to play it.{} The effects (Ripples, Frost, Pencil, Phosphor line, Fold, Dust, Shutter, Sheen, Glitch) slide the workspaces up and down with light over them going the same way; any of them goes with any style.", &[&(if crate::hypr::here() || std::env::var_os("NIRI_SOCKET").is_none() { "" } else { " niri itself only slides workspaces up and down, so the others are drawn by Monolith over your wallpaper: Fade (the new workspace fades in), Slide and fade (it fades in as niri slides it) and Slide sideways (it's uncovered from one side to the other; the old workspace can't be shown leaving). niri's other animations are in Speeds & windows." })]);
            return part(p, pm, &format!("text:{t}"), x, y, w, s, st, hits);
        }
        // (Default apps: the lists read again, for an app installed or removed since they were)
        "defapps:refresh" => {
            let sub = tones(p).4;
            let mid = y + 24.0;
            let hit = Hit::Set("defapps:refresh", "go");
            let bw = crate::prefs::button_w(p, "Refresh", "refresh", s);
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let t = p.fit(&crate::i18n::tr("Installed or removed an app? Refresh the lists"), 12.0 * s, 0, (w - bw - 24.0).max(40.0) * s);
                p.text_k(pm, &t, (x + crate::prefrail::in_()) * s, mid * s, 12.0 * s, sub, 0);
            }
            // (its arrows turn while the lists are read)
            let (turn, on) = crate::prefs::defapps_turn();
            if on {
                st.motion.moving = true;
                let (_, _, highest, text, _, _) = tones(p);
                if let Some(pm) = pm.as_deref_mut() {
                    crate::prefs::button(p, pm, x + w - bw, mid, bw, "", "", highest, text, 0.0, 0.0, s);
                    let tw = p.width_k("Refresh", 13.0 * s, 5) / s;
                    let tx = x + w - bw + (bw - tw - 24.0) / 2.0;
                    crate::prefs::glyph_turn(p, pm, "refresh", tx + 9.0, mid, 18.0, text, s, false, turn, 1.0);
                    p.text_k(pm, "Refresh", (tx + 24.0) * s, mid * s, 13.0 * s, text, 5);
                }
                hits.push((x + w - bw, mid - 20.0, bw, 40.0, hit));
                return Some(48.0);
            }
            press(p, pm.as_deref_mut(), x + w - bw, mid, "Refresh", "refresh", false, hit, st, hits, s);
            return Some(48.0);
        }
        // (Keyboard shortcuts: your keys from before Monolith (the niri config the installer kept),
        // put back with a button, and taken out again with Undo)
        "keys:old" => {
            let o = crate::prefs::old_keys().lock().map(|o| o.clone()).unwrap_or_default();
            let msg = crate::prefs::old_keys_msg().lock().map(|m| m.clone()).unwrap_or_default();
            let (n, from, hypr) = (o["count"].as_u64().unwrap_or(0), o["from"].as_str().unwrap_or("").to_string(), o["hyprland"].as_bool() == Some(true));
            let (text, accent) = (tones(p).3, tones(p).5);
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &crate::i18n::tr("Your shortcuts from before Monolith"), (x + crate::prefrail::in_()) * s, (y + 10.0) * s, 14.0 * s, text, 0); }
            let t = if hypr { crate::i18n::trf("Your old shortcuts are niri's ({}), so they can't be used on Hyprland.", &[&from]) }
                else if n > 0 { crate::i18n::trf("{} shortcuts from the niri config you had before ({}). Where Monolith uses the same keys, your old shortcut gets them (Monolith's keeps its place with no keys), except the launcher, Settings and lock keys.", &[&n.to_string(), &from]) }
                else { String::new() };
            let mut th = 26.0;
            if !t.is_empty() { th += part(p, pm.as_deref_mut(), &format!("text:{t}"), x + 6.0, y + th, w - 12.0, s, st, hits).unwrap_or(0.0); }
            if !msg.is_empty() {
                let lines = wrap(p, &msg, 13.0 * s, (w - 12.0) * s);
                if let Some(pm) = pm.as_deref_mut() { for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + crate::prefrail::in_()) * s, (y + th + 9.0 + i as f32 * 18.0) * s, 13.0 * s, accent, 0); } }
                th += lines.len() as f32 * 18.0;
            }
            let (use_it, undo) = (n > 0 && !hypr, o["undo"].as_bool() == Some(true));
            if !use_it && !undo { return Some(th + 8.0); }
            let mid = y + th + 30.0;
            let mut bx = x + 6.0;
            if use_it { bx += press(p, pm.as_deref_mut(), bx, mid, "Use my old shortcuts", "history", true, Hit::Set("keys:old", "use"), st, hits, s) + 8.0; }
            if undo { press(p, pm.as_deref_mut(), bx, mid, "Undo", "undo", false, Hit::Set("keys:old", "undo"), st, hits, s); }
            return Some(th + 56.0);
        }
        // (Keyboard shortcuts: Monolith's own shortcuts back, asked first; Undo after)
        "keys:reset" => {
            let o = crate::prefs::old_keys().lock().map(|o| o.clone()).unwrap_or_default();
            let msg = crate::prefs::reset_keys_msg().lock().map(|m| m.clone()).unwrap_or_default();
            let ask = crate::prefs::RESET_ASK.load(std::sync::atomic::Ordering::Relaxed);
            let (text, accent) = (tones(p).3, tones(p).5);
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &crate::i18n::tr("Reset to Monolith's shortcuts"), (x + crate::prefrail::in_()) * s, (y + 10.0) * s, 14.0 * s, text, 0); }
            let t = if ask { "Every shortcut you changed, added or took the keys from goes back to Monolith's own. Sure? (Undo can bring yours back.)" }
                else { "Monolith's own shortcuts, as they came, in place of yours. A copy of yours is kept for Undo." };
            let mut th = 26.0 + part(p, pm.as_deref_mut(), &format!("text:{}", crate::i18n::tr(t)), x + 6.0, y + 26.0, w - 12.0, s, st, hits).unwrap_or(0.0);
            if !msg.is_empty() && !ask {
                let lines = wrap(p, &msg, 13.0 * s, (w - 12.0) * s);
                if let Some(pm) = pm.as_deref_mut() { for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + crate::prefrail::in_()) * s, (y + th + 9.0 + i as f32 * 18.0) * s, 13.0 * s, accent, 0); } }
                th += lines.len() as f32 * 18.0;
            }
            let mid = y + th + 30.0;
            let mut bx = x + 6.0;
            if ask {
                bx += press(p, pm.as_deref_mut(), bx, mid, "Reset", "restart_alt", true, Hit::Set("keys:reset", "yes"), st, hits, s) + 8.0;
                press(p, pm.as_deref_mut(), bx, mid, "Cancel", "close", false, Hit::Set("keys:reset", "no"), st, hits, s);
            } else {
                bx += press(p, pm.as_deref_mut(), bx, mid, "Reset to Monolith's shortcuts", "restart_alt", false, Hit::Set("keys:reset", "ask"), st, hits, s) + 8.0;
                if o["reset_undo"].as_bool() == Some(true) { press(p, pm.as_deref_mut(), bx, mid, "Undo", "undo", false, Hit::Set("keys:reset", "undo"), st, hits, s); }
            }
            return Some(th + 56.0);
        }
        // (General: you, at the top: your picture big in a ring, your name, and the picture's
        // buttons. It was a small row under Language)
        "general:me" if crate::prefrail::drawn() => {
            // (the pages on top: lower, a plain thin ring, the buttons at the card's end; under
            // your name when they have no room there)
            let set = st.v["general"]["avatar"].as_str().is_some_and(|a| !a.trim().is_empty());
            let (container, _, highest, text, sub, accent) = tones(p);
            let hair = p.colors.hair;
            let (ow, oc) = crate::draw::outline(text, accent);
            let (ow, oc) = if ow > 0.0 { (ow, oc) } else { (1.0, hair) };
            let (pick, clear) = (Hit::Set("avatar:pick", "pick"), Hit::Set("avatar:clear", "clear"));
            let (d, ring) = (64.0, 73.0);
            let (w1, w2) = (crate::prefs::button_w(p, "Change picture", "image", s), if set { crate::prefs::button_w(p, "Remove", "delete", s) + 8.0 } else { 0.0 });
            let inset = if crate::prefrail::isl() { 4.0 } else { crate::draw::pad_in(18.0, w, 101.0, 20.0) };
            let tx = x + inset + ring + 17.0;
            let end = x + w - inset;
            let beside = end - tx - w1 - w2 - 20.0 >= 200.0;
            let h = if beside { 101.0 } else { 149.0 };
            let (ax, ay) = (x + inset + ring / 2.0, y + 50.5);
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                // (Islands: it's on a piece of its own already)
                if !crate::prefrail::isl() { crate::prefs::boxed(pm, x, y, w, h, 18.0, container, ow, oc, s); }
                let line = if st.hover.as_ref() == Some(&pick) { accent } else { fade(text, 0.3) };
                if let Some(c) = tiny_skia::PathBuilder::from_circle(ax * s, ay * s, (ring - 1.5) / 2.0 * s) {
                    let mut ink = tiny_skia::Paint::default();
                    ink.set_color(line);
                    ink.anti_alias = true;
                    pm.stroke_path(&c, &ink, &tiny_skia::Stroke { width: 1.5 * s, ..Default::default() }, tiny_skia::Transform::identity(), None);
                }
                avatar(p, pm, ax, ay, d, s);
                let room = (if beside { end - w1 - w2 - 20.0 } else { end } - tx).max(40.0) * s;
                let shown = p.fit(&crate::i18n::theirs(&crate::lock::user()), 22.0 * s, 3, room);
                p.text_k(pm, &shown, tx * s, (y + 41.0) * s, 22.0 * s, text, 3);
                let line = p.fit(&crate::i18n::tr("On the lock screen and the login screen"), 12.0 * s, 0, room);
                p.text_k(pm, &line, tx * s, (y + 65.0) * s, 12.0 * s, sub, 0);
            }
            hits.push((ax - ring / 2.0, ay - ring / 2.0, ring, ring, pick.clone()));
            let mid = if beside { ay } else { y + 116.0 };
            let bx = if beside { end - w1 - w2 } else { tx.min(end - w1 - w2) };
            for (bx, bw, label, icon, hit) in [(bx, w1, "Change picture", "image", pick), (bx + w1 + 8.0, w2 - 8.0, "Remove", "delete", clear)] {
                if bw <= 0.0 { continue; }
                if let Some(pm) = pm.as_deref_mut() {
                    let bare = icon == "delete";
                    if bare { crate::prefs::boxed(pm, bx, mid - 19.0, bw, 38.0, 10.0, tiny_skia::Color::TRANSPARENT, ow, oc, s); }
                    let (k, dn) = ((st.hover.as_ref() == Some(&hit)) as u8 as f32, (st.pressed.as_ref() == Some(&hit)) as u8 as f32);
                    crate::prefs::button(p, pm, bx, mid, bw, label, icon, if bare { tiny_skia::Color::TRANSPARENT } else { highest }, text, k, dn, s);
                }
                hits.push((bx, mid - 20.0, bw, 40.0, hit));
            }
            return Some(h);
        }
        "general:me" => {
            let h = 152.0;
            let set = st.v["general"]["avatar"].as_str().is_some_and(|a| !a.trim().is_empty());
            let (container, _, _, text, sub, accent) = tones(p);
            let pick = Hit::Set("avatar:pick", "pick");
            let d = 104.0;
            let (ax, ay) = (x + 24.0 + d / 2.0, y + h / 2.0);
            let hov = st.hover.as_ref() == Some(&pick);
            let tx = x + 24.0 + d + 28.0;
            let name = crate::lock::user();
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, h, 16.0, container, ow, oc, s);
                // (a soft glow of the accent behind, the ring, then the picture)
                for (grow, a) in [(26.0, 0.06), (16.0, 0.10)] {
                    let g = d + grow;
                    Painter::pill(pm, (ax - g / 2.0) * s, (ay - g / 2.0) * s, g * s, g * s, g / 2.0 * s, fade(accent, a));
                }
                let ring = d + if hov { 10.0 } else { 8.0 };
                Painter::pill(pm, (ax - ring / 2.0) * s, (ay - ring / 2.0) * s, ring * s, ring * s, ring / 2.0 * s, accent);
                let gap = d + 3.0;
                Painter::pill(pm, (ax - gap / 2.0) * s, (ay - gap / 2.0) * s, gap * s, gap * s, gap / 2.0 * s, container);
                avatar(p, pm, ax, ay, d, s);
                // (a click on the picture changes it too: a small pencil on it says so)
                let (ex, ey, ed) = (ax + d * 0.34, ay + d * 0.34, 30.0);
                Painter::pill(pm, (ex - ed / 2.0 - 2.0) * s, (ey - ed / 2.0 - 2.0) * s, (ed + 4.0) * s, (ed + 4.0) * s, (ed / 2.0 + 2.0) * s, container);
                Painter::pill(pm, (ex - ed / 2.0) * s, (ey - ed / 2.0) * s, ed * s, ed * s, ed / 2.0 * s, accent);
                crate::cc::glyph_f(p, pm, "edit", ex, ey, 16.0, p.colors.m("on_primary", (0, 0, 0), 1.0), s, false);
                let shown = p.fit(&name, 24.0 * s, 5, (w - (tx - x) - 20.0).max(40.0) * s);
                p.text_k(pm, &shown, tx * s, (y + 44.0) * s, 24.0 * s, text, 5);
                let line = p.fit(&crate::i18n::tr("On the lock screen and the login screen"), 12.0 * s, 0, (w - (tx - x) - 20.0).max(40.0) * s);
                p.text_k(pm, &line, tx * s, (y + 68.0) * s, 12.0 * s, sub, 0);
            }
            hits.push((ax - d / 2.0, ay - d / 2.0, d, d, pick.clone()));
            let mid = y + 108.0;
            let mut bx = tx;
            bx += press(p, pm.as_deref_mut(), bx, mid, "Change picture", "image", true, pick, st, hits, s) + 8.0;
            if set { let _ = press(p, pm.as_deref_mut(), bx, mid, "Remove", "delete", false, Hit::Set("avatar:clear", "clear"), st, hits, s); }
            return Some(h);
        }
        // (what's there: SDDM missing, SDDM without Monolith's theme (a button that sets it up in a
        // terminal, not the whole installer), or set up)
        "login:intro" => {
            use crate::prefs::LoginState;
            let state = crate::prefs::login_state();
            let nixos = std::path::Path::new("/etc/NIXOS").exists();
            let t = match state {
                LoginState::Ready => "The screen where you type your password after the computer starts (SDDM, with Monolith's theme). It follows your desktop by itself: your wallpaper, colours, font, picture and clock. Changes here show the next time you log in.",
                LoginState::NotSetUp if nixos => "On NixOS, Monolith's login screen is set in your system's configuration: programs.monolith.loginScreen.",
                LoginState::NotSetUp => "SDDM is on this computer, but Monolith's login theme isn't set up yet. Set it up opens a terminal that puts the theme in place: it asks first, then your password once. Your other login screen settings stay as they are.",
                LoginState::NoSddm => "Monolith's login screen is a theme for SDDM, which isn't installed on this computer. Install SDDM from your distribution, then press Refresh. The login screen you have now is left alone.",
            };
            let mut pm = pm;
            let th = part(p, pm.as_deref_mut(), &format!("text:{}", crate::i18n::tr(t)), x, y, w, s, st, hits).unwrap_or(0.0);
            if state == LoginState::Ready { return Some(th); }
            let mid = y + th + 30.0;
            let mut bx = x;
            if state == LoginState::NotSetUp && !nixos { bx += press(p, pm.as_deref_mut(), bx, mid, "Set it up", "login", true, Hit::Set("login:do", "setup"), st, hits, s) + 8.0; }
            press(p, pm.as_deref_mut(), bx, mid, "Refresh", "refresh", false, Hit::Set("login:do", "refresh"), st, hits, s);
            return Some(th + 56.0);
        }
        // (no password: what it means, said before it's done. Yes goes to a terminal, which asks for
        // the password once more to change SDDM's rules)
        "login:warn" => {
            use std::sync::atomic::Ordering;
            let on = crate::prefs::login_nopass_can(&st.v) && crate::prefs::login_nopass();
            let asking = !on && crate::prefs::NOPASS_ASK.load(Ordering::Relaxed);
            if !on && !asking { return Some(0.0); }
            let t = if on { "Anyone who can get to this computer can get into it: Enter is enough at the login screen. A keyring with your saved passwords may ask after you log in." }
                else { "Anyone who can get to this computer will be able to get into it: they need only press Enter to have your files, your browser and everything you're signed in to. Think twice on a laptop, or where other people live or work." };
            let px = 12.5;
            let lines = wrap(p, &crate::i18n::tr(t), px * s, (w - 78.0).max(80.0) * s);
            let text_h = lines.len() as f32 * 18.0;
            let h = 28.0 + text_h + if asking { 56.0 } else { 0.0 };
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (_, high, _, text, _, _) = tones(p);
                let red = p.colors.m("error", (220, 90, 90), 1.0);
                crate::prefs::boxed(pm, x, y + 6.0, w, h, 18.0, high, 1.0, fade(red, 0.55), s);
                crate::cc::glyph_f(p, pm, "warning", x + 32.0, y + 6.0 + 14.0 + 9.0, 20.0, red, s, true);
                for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + 58.0) * s, (y + 6.0 + 14.0 + 13.0 + i as f32 * 18.0) * s, px * s, text, 0); }
            }
            if asking {
                let mid = y + 6.0 + 14.0 + text_h + 34.0;
                let mut bx = x + 58.0;
                bx += press(p, pm.as_deref_mut(), bx, mid, "Keep the password", "lock", true, Hit::Set("login:do", "keep"), st, hits, s) + 8.0;
                press(p, pm.as_deref_mut(), bx, mid, "Log in without one", "lock_open", false, Hit::Set("login:do", "nopass"), st, hits, s);
            }
            return Some(h + 14.0);
        }
        // the background picked, as the login screen has it (the pictures login_sync.py makes)
        "term:stage" => {
            if let Some(pm) = pm {
                let shown = crate::wall::still_of(&word(&st.v, "wallpaper.path", ""));
                let wall = picture(&shown, (w * s).round() as u32, (crate::term::STAGE * s).round() as u32);
                crate::term::stage(p, pm, x, y, w, s, &st.v, wall);
            }
            return Some(crate::term::STAGE);
        }
        "term:says" => return part(p, pm, &format!("text:{}", crate::term::says(&st.v)), x, y, w, s, st, hits),
        "lock:designs" => return Some(crate::lockdesign::gallery(p, pm, x, y, w, s, st, hits)),
        "boot:intro" => return Some(crate::bootpage::intro(p, pm, x, y, w, s, st, hits)),
        "boot:stage" => return Some(crate::bootpage::stage(p, pm, x, y, w, s, st, hits)),
        "boot:designs" => return Some(crate::bootpage::designs(p, pm, x, y, w, s, st, hits)),
        "boot:logos" => return Some(crate::bootpage::logos(p, pm, x, y, w, s, st, hits)),
        "login:designs" => {
            if !crate::prefs::login_theme(&st.v) { return Some(0.0); }
            return Some(crate::loginart::gallery(p, pm, x, y, w, s, st, hits));
        }
        "login:stage" => {
            if !crate::prefs::login_theme(&st.v) { return Some(0.0); }
            let look = word(&st.v, "login.background", "wallpaper");
            let file = crate::prefs::login_dir().join(match look.as_str() { "mono" => "wallpaper-mono.jpg", "colours" => "backdrop.jpg", "black" => "backdrop-black.jpg", _ => "wallpaper.jpg" });
            let (pw, ph) = ((w.min(640.0) * s).round().max(1.0) as u32, (w.min(640.0) * 9.0 / 16.0 * s).round().max(1.0) as u32);
            if let Some(pm) = pm {
                type Kept = Option<(std::path::PathBuf, Option<std::time::SystemTime>, u32, Option<tiny_skia::Pixmap>)>;
                thread_local! { static PIC: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(None) }; }
                fn rest() { PIC.with(|c| *c.borrow_mut() = None); }
                rests(rest);
                let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                PIC.with(|c| {
                    let mut c = c.borrow_mut();
                    if !c.as_ref().is_some_and(|k| k.0 == file && k.1 == stamp && k.2 == pw) {
                        let pic = crate::wall::render(&file, pw, ph).and_then(|px| tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(pw, ph)?));
                        *c = Some((file.clone(), stamp, pw, pic));
                    }
                    let (x0, y0) = ((x * s).round(), ((y + 4.0) * s).round());
                    match c.as_ref().and_then(|k| k.3.as_ref()) {
                        Some(pic) => {
                            // (the picture, its shade and the login screen sketched on it: made once
                            // for what's set and laid from then on. They were made again on every
                            // frame of the page, with the six designs below: 15 to 23 ms each)
                            let lv = st.v["login"].clone();
                            let key = format!("stage {} {stamp:?} {pw}x{ph} {lv} {}", file.display(), crate::loginart::looks(p, &st.v));
                            crate::loginart::kept(pm, key, x0 as i32, y0 as i32, pw, ph, |q| {
                            blit_round(q, pic, 0.0, 0.0, 12.0 * s);
                            // (the login screen sketched on it as it's set: the shade, the clock, the
                            // date and your line, the password box where it sits, the corners)
                            let (_, _, _, _, _, accent) = tones(p);
                            
                            let (fw, fh) = (pw as f32, ph as f32);
                            let k = fw / 1920.0;
                            let acc = lv["accent"].as_str().and_then(|h| { let h = h.trim().trim_start_matches('#'); (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten() })
                                .map_or(accent, |c| tiny_skia::Color::from_rgba8((c & 0xff) as u8, (c >> 8 & 0xff) as u8, (c >> 16) as u8, 255));
                            let dim = lv["dim"].as_f64().unwrap_or(50.0).clamp(0.0, 100.0) as f32 / 50.0;
                            // (what the shade is made of: the theme's dark, your accent in it, or black)
                            let ground = match lv["tint"].as_str() {
                                Some("accent") => (0.06 * 0.58 + acc.red() * 0.42, 0.06 * 0.58 + acc.green() * 0.42, 0.07 * 0.58 + acc.blue() * 0.42),
                                Some("black") => (0.0, 0.0, 0.0),
                                _ => (0.06, 0.06, 0.07),
                            };
                            if let (true, Some(mut shade)) = (dim > 0.0, tiny_skia::Pixmap::new(pw, ph)) {
                                // (darker towards the bottom, in bands: the theme's gradient; on a
                                // picture of its own, laid on rounded as the preview is)
                                let n = 24;
                                for i in 0..n {
                                    let t = (i as f32 + 0.5) / n as f32;
                                    let a = if t < 0.55 { 0.18 + (0.32 - 0.18) * t / 0.55 } else { 0.32 + (0.72 - 0.32) * (t - 0.55) / 0.45 };
                                    let band = fh / n as f32;
                                    let mut sk = tiny_skia::Paint::default();
                                    sk.set_color(tiny_skia::Color::from_rgba(ground.0, ground.1, ground.2, (a * dim).min(1.0)).unwrap_or(tiny_skia::Color::BLACK));
                                    let (t0, t1) = ((i as f32 * band).round(), ((i + 1) as f32 * band).round());
                                    if let Some(rc) = tiny_skia::Rect::from_xywh(0.0, t0, fw, t1 - t0) { shade.fill_rect(rc, &sk, tiny_skia::Transform::identity(), None); }
                                }
                                blit_round(q, &shade, 0.0, 0.0, 12.0 * s);
                            }
                            // (darker edges: black, more of it the further from the middle)
                            let edges = lv["vignette"].as_f64().unwrap_or(0.0).clamp(0.0, 100.0) as f32 / 100.0;
                            if let (true, Some(mut vg)) = (edges > 0.0, tiny_skia::Pixmap::new(pw, ph)) {
                                let (cx, cy, far) = (fw / 2.0, fh / 2.0, (fw * fw + fh * fh).sqrt() / 2.0);
                                for (i, px) in vg.data_mut().chunks_exact_mut(4).enumerate() {
                                    let (dx, dy) = ((i as u32 % pw) as f32 - cx, (i as u32 / pw) as f32 - cy);
                                    let t = (((dx * dx + dy * dy).sqrt() / far - 0.33) / 0.67).clamp(0.0, 1.0);
                                    px[3] = (t * t * (3.0 - 2.0 * t) * 0.9 * edges * 255.0) as u8;
                                }
                                blit_round(q, &vg, 0.0, 0.0, 12.0 * s);
                            }
                            let design = lv["design"].as_str().unwrap_or("plain").to_string();
                            crate::loginart::sketch(p, q, 0.0, 0.0, fw, fh, &lv, &design, acc, s);
                            });
                        }
                        None => {
                            let sub = tones(p).4;
                            p.text_k(pm, &crate::i18n::trf("No picture yet: it is made the next time your wallpaper or colours change.", &[]), x * s, (y + 13.0) * s, 13.0 * s, sub, 0);
                        }
                    }
                });
            }
            return Some(ph as f32 / s + 12.0);
        }
        // "Style", and Back to default once another than Island is picked
        "bar:stylehead" => {
            let set = st.v["bar"]["style"].as_str().is_some_and(|x| !x.is_empty() && x != "island");
            let mut pm = pm;
            let (_, _, highest, text, _, accent) = tones(p);
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, "Style", (x + crate::prefrail::in_()) * s, (y + 13.0) * s, 13.0 * s, text, 5); }
            if set {
                let hit = Hit::Set("act", "bar.style.reset");
                let lw = p.width("Back to default", 11.0 * s) / s;
                let (bx, bw) = (x + 6.0 + p.width_k("Style", 13.0 * s, 5) / s + 10.0, lw + 34.0);
                if let Some(pm) = pm.as_deref_mut() {
                    if st.hover.as_ref() == Some(&hit) { Painter::pill(pm, bx * s, y * s, bw * s, 26.0 * s, 10.0 * s, highest); }
                    crate::cc::glyph_f(p, pm, "settings_backup_restore", bx + 17.0 - 2.0 - 7.5 + 7.5, y + 13.0, 15.0, accent, s, false);
                    p.text_k(pm, "Back to default", (bx + 17.0 + 9.0) * s, (y + 13.0) * s, 11.0 * s, accent, 0);
                }
                hits.push((bx, y, bw, 26.0, hit));
            }
            return Some(26.0);
        }
        // the bar as it is, on a little monitor with your wallpaper and at its real size under it
        "bar:preview" => {
            let (sw, sh) = screens().first().map(|x| (x.1.max(1) as f32, x.2.max(1) as f32)).unwrap_or((1920.0, 1080.0));
            let spec = crate::island::Spec::of(&st.v);
            let ih = spec.height as f32;
            let bezel = 7.0;
            let inner_w = (w - 48.0).min((PREVIEW_CAP.with(|c| c.get()).unwrap_or(250.0) * sw / sh).round());
            let (mw, mh) = (inner_w + 2.0 * bezel, (inner_w * sh / sw).round() + 2.0 * bezel);
            let close_h = ih + 40.0;
            let total = 18.0 + mh + 19.0 + 14.0 + close_h + 6.0 + 14.0 + 12.0;
            if let Some(pm) = pm {
                let (container, high, _, text, sub, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 24.0, container, ow, oc, s);
                // the monitor
                let (mx, my) = (x + (w - mw) / 2.0, y + 18.0);
                rrect(pm, mx * s, my * s, mw * s, mh * s, 23.5 * s, crate::draw::c(0x0c, 0x0c, 0x10, 255));
                let (bx, by, bw, bh) = (mx + bezel, my + bezel, mw - 2.0 * bezel, mh - 2.0 * bezel);
                let k = bw / sw;
                let wall = crate::wall::still_of(&word(&st.v, "wallpaper.path", ""));
                let (tw, th) = ((bw * s).round() as u32, (bh * s).round() as u32);
                // (its two pictures kept: nothing on them answers the pointer, and made anew at every
                // frame they took 3 ms of each. Kept by all they're made of: the bar's, the dock's and
                // the wallpaper's settings, the colours, the sizes, the bar's clock, a picture come in)
                let pkey = format!("{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{:?}", st.v["bar"], st.v["dock"], wall, container, high, text, p.colors.frame(), w, s, sw, sh, pictures_gen(), mh, crate::stats::clock_parts().0);
                let kept = BAR_PREVIEW.with(|c| c.borrow().as_ref().filter(|x| x.0 == pkey).map(|x| (x.1.clone(), x.2.clone())));
                let mut made: (Option<std::rc::Rc<tiny_skia::Pixmap>>, Option<std::rc::Rc<tiny_skia::Pixmap>>) = (None, None);
                if let Some(tmp) = kept.as_ref().and_then(|k| k.0.clone()) { blit_round(pm, &tmp, (bx * s).round(), (by * s).round(), 18.0 * s); }
                else if let Some(mut tmp) = tiny_skia::Pixmap::new(tw.max(1), th.max(1)) {
                    tmp.fill(container);
                    if let Some(pic) = picture(&wall, tw.max(1), th.max(1)) { crate::draw::blit_over(&mut tmp.as_mut(), &pic, 0, 0, None); }
                    let mut t = tmp.as_mut();
                    let bottom = spec.bottom;
                    let margin = spec.margin as f32;
                    let bar_room = (ih + 2.0 * margin) * k;
                    let (top_room, bottom_room) = if bottom { (0.0, bar_room) } else { (bar_room, 0.0) };
                    let dock_on = on(&st.v, "dock.enabled", true) && word(&st.v, "dock.position", "bottom") == "bottom";
                    let lowest = stage_fill(p, &st.v);
                    for (fx_, fw_) in [(0.03f32, 0.6f32), (0.65, 0.32)] {
                        let (wx, wy, ww) = (bw * fx_, top_room + 8.0, bw * fw_);
                        let wh = bh - wy - bottom_room - if dock_on && !bottom { 26.0 } else { 10.0 };
                        crate::prefs::boxed(&mut t, wx, wy, ww, wh, (12.0 * k).max(4.0), fade(lowest, 0.9), 1.0, fade(text, 0.12), s);
                        for (i, c) in [(0xffu8, 0x61u8, 0x59u8), (0xff, 0xbd, 0x2e), (0x28, 0xc9, 0x41)].iter().enumerate() { rrect(&mut t, (wx + 7.0 + i as f32 * 8.0) * s, (wy + 6.0) * s, 5.0 * s, 5.0 * s, 2.5 * s, fade(crate::draw::c(c.0, c.1, c.2, 255), 0.85)); }
                        for i in 0..5 {
                            let lw = (if i == 0 { 0.45 } else if i % 2 == 1 { 0.7 } else { 0.55 }) * (ww - 16.0);
                            rrect(&mut t, (wx + 8.0) * s, (wy + 18.0 + i as f32 * 8.0 + if i > 0 { 2.0 } else { 0.0 }) * s, lw * s, (if i == 0 { 5.0 } else { 3.0 }) * s, 1.5 * s, fade(if i == 0 { accent } else { text }, if i == 0 { 0.7 } else { 0.2 }));
                        }
                    }
                    if dock_on && !bottom {
                        let dw = 7.0 * 8.0 + 6.0 * 3.0 + 8.0;
                        let dy = bh - 4.0 - num(&st.v, "dock.margin", 12.0) as f32 * k - 14.0;
                        crate::prefs::boxed(&mut t, (bw - dw) / 2.0, dy, dw, 14.0, 7.0, fade(crate::dock::own_colour(&st.v["dock"]).map_or(p.colors.card(), |c| crate::draw::c(c.0, c.1, c.2, 255)), (num(&st.v, "dock.opacity", 1.0) as f32).max(0.35)), 1.0, fade(text, 0.1), s);
                        for i in 0..7 { rrect(&mut t, ((bw - dw) / 2.0 + 4.0 + i as f32 * 11.0) * s, (dy + 3.0) * s, 8.0 * s, 8.0 * s, 4.0 * s, fade(if i == 2 { accent } else { text }, if i == 2 { 0.9 } else { 0.35 })); }
                    }
                    // (the bar itself, as small as the screen is)
                    if let Some(bar) = bar_picture(p, &st.v, sw as f64, s * k) {
                        let bxp = ((tw as f32 - bar.width() as f32) / 2.0).round() as i32;
                        let byp = if bottom { (th as f32 - (ih + margin) * k * s).round() as i32 } else { (margin * k * s).round() as i32 };
                        crate::draw::blit_over(&mut t, &bar, bxp, byp, None);
                    }
                    let show = word(&st.v, "bar.show", "always");
                    if show != "always" {
                        let label = if show == "dodge" { "Steps aside while a window is where it sits" } else { "Hides until the pointer reaches the edge" };
                        let lw = p.width(label, 10.0 * s) / s + 16.0;
                        Painter::pill(&mut t, (bw - 8.0 - lw) * s, (bh - 8.0 - 22.0) * s, lw * s, 22.0 * s, 11.0 * s, fade(p.colors.frame(), 0.85));
                        p.text_k(&mut t, label, (bw - 8.0 - lw + 8.0) * s, (bh - 8.0 - 11.0) * s, 10.0 * s, text, 0);
                    }
                    blit_round(pm, &tmp, (bx * s).round(), (by * s).round(), 18.0 * s);
                    made.0 = Some(std::rc::Rc::new(tmp));
                }
                // its stand
                let sx = x + w / 2.0;
                rrect(pm, (sx - 17.0) * s, (my + mh) * s, 34.0 * s, 14.0 * s, 0.0, crate::draw::c(0x12, 0x12, 0x18, 255));
                rrect(pm, (sx - 48.0) * s, (my + mh + 14.0) * s, 96.0 * s, 5.0 * s, 2.5 * s, crate::draw::c(0x1c, 0x1c, 0x24, 255));
                // the bar at its real size, on a strip of the wallpaper
                let (cx, cy, cw) = (x + 12.0, my + mh + 19.0 + 14.0, w - 24.0);
                let (tw, th) = ((cw * s).round() as u32, (close_h * s).round() as u32);
                if let Some(tmp) = kept.as_ref().and_then(|k| k.1.clone()) { blit_round(pm, &tmp, (cx * s).round(), (cy * s).round(), 20.0 * s); }
                else if let Some(mut tmp) = tiny_skia::Pixmap::new(tw.max(1), th.max(1)) {
                    tmp.fill(high);
                    // (the wallpaper as wide as the strip: its top, or its bottom under a bar at the bottom)
                    let full_h = ((cw * sh / sw) * s).round() as u32;
                    if let Some(pic) = picture(&wall, tw.max(1), full_h.max(1)) { crate::draw::blit_over(&mut tmp.as_mut(), &pic, 0, if spec.bottom { th as i32 - full_h as i32 } else { 0 }, None); }
                    let mut t = tmp.as_mut();
                    if let Some(bar) = bar_picture(p, &st.v, sw as f64, s) {
                        let fit = if bar.width() as f32 > (cw - 16.0) * s { (cw - 16.0) * s / bar.width() as f32 } else { 1.0 };
                        let bxp = (tw as f32 - bar.width() as f32 * fit) / 2.0;
                        let byp = (spec.margin as f32).min(12.0) * s;
                        t.draw_pixmap(0, 0, bar.as_ref(), &tiny_skia::PixmapPaint { quality: if fit < 1.0 { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest }, ..Default::default() }, tiny_skia::Transform::from_scale(fit, fit).post_translate(bxp.round(), byp.round()), None);
                    }
                    let lw = p.width("Real size", 9.0 * s) / s + 12.0;
                    Painter::pill(&mut t, 5.0 * s, (close_h - 5.0 - 16.0) * s, lw * s, 16.0 * s, 8.0 * s, fade(p.colors.frame(), 0.8));
                    p.text_k(&mut t, "Real size", 11.0 * s, (close_h - 5.0 - 8.0) * s, 9.0 * s, sub, 0);
                    blit_round(pm, &tmp, (cx * s).round(), (cy * s).round(), 20.0 * s);
                    made.1 = Some(std::rc::Rc::new(tmp));
                }
                if kept.is_none() { BAR_PREVIEW.with(|c| *c.borrow_mut() = Some((pkey, made.0, made.1))); }
                crate::cc::glyph_f(p, pm, "visibility", cx + 7.0, cy + close_h + 6.0 + 7.0, 14.0, sub, s, false);
                p.text_k(pm, "A live preview: it changes as you change the settings below", (cx + 20.0) * s, (cy + close_h + 6.0 + 7.0) * s, 10.0 * s, sub, 0);
            }
            return Some(total);
        }
        // the microphones, to pick the one in use
        "dev:mics" => {
            let d = devices_now();
            if d.mics.is_empty() { return Some(0.0); }
            let mut pm = pm;
            let (_, high, highest, text, sub, accent) = tones(p);
            let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
            for (i, (id, name, on_)) in d.mics.iter().enumerate() {
                let yy = y + i as f32 * 56.0;
                let hit = Hit::Set("dev:mic", crate::prefs::intern(id));
                if let Some(pm) = pm.as_deref_mut() {
                    let hov = st.hover.as_ref() == Some(&hit);
                    Painter::pill(pm, x * s, yy * s, w * s, 48.0 * s, 10.0 * s, if *on_ { acc_box } else if hov { highest } else { high });
                    crate::cc::glyph_f(p, pm, if *on_ { "radio_button_checked" } else { "radio_button_unchecked" }, x + 16.0 + 9.5, yy + 24.0, 19.0, if *on_ { accent } else { sub }, s, false);
                    p.text_k(pm, name, (x + 16.0 + 19.0 + 10.0) * s, (yy + 24.0) * s, 13.0 * s, text, if *on_ { 5 } else { 0 });
                }
                hits.push((x, yy, w, 48.0, hit));
            }
            return Some(d.mics.len() as f32 * 56.0 - 8.0);
        }
        k if k.starts_with("mini:card:") => { let i: usize = k[10..].parse().unwrap_or(0); return Some(mini_card(p, pm, i, x, y, w, s, st, hits)); }
        "mini:screens" => return Some(mini_screens(p, pm, x, y, w, s, st, hits)),
        "snd:packs" => return Some(sound_packs(p, pm, x, y, w, s, st, hits)),
        "mic:check" => return Some(crate::miccheck::card(p, pm, x, y, w, s, st, hits)),
        "winapp:found" => return Some(crate::winalpha::found(p, pm, x, y, w, s, st, hits)),
        k if k.starts_with("appicon:") => return Some(crate::appicons::part(k, p, pm, x, y, w, s, st, hits)),
        "su:list" => return Some(startup_list(p, pm, x, y, w, s, st, hits)),
        "bind:apps" => return Some(crate::keyspage::add_list(p, pm, x, y, w, s, st, hits)),
        "apps:list" => return Some(apps_list(p, pm, x, y, w, s, st, hits)),
        "clips:new" => return Some(crate::clipseen::cards(p, pm, x, y, w, s, st, hits)),
        "ff:cards" => return Some(ff_cards(p, pm, x, y, w, s, st, hits)),
        "edit:whole" => return Some(if EDITING.load(std::sync::atomic::Ordering::Relaxed) { edit_whole(p, pm, x, y, w, s, st, hits) } else { 0.0 }),
        "edit:shell" => return Some(if EDITING.load(std::sync::atomic::Ordering::Relaxed) { edit_colours(p, pm, false, x, y, w, s, st, hits) } else { 0.0 }),
        "edit:apps" => return Some(if EDITING.load(std::sync::atomic::Ordering::Relaxed) { edit_colours(p, pm, true, x, y, w, s, st, hits) } else { 0.0 }),
        // (Monitors: the ends of the chosen screen's card; prefs.rs draws it behind its rows)
        "disp:card:start" => return Some(4.0),
        "disp:card:end" => return Some(-4.0),
        "ai:list" => return Some(appimage_list(p, pm, x, y, w, s, st, hits)),
        k if k.starts_with("snd:head:") => { let rest = &k[9..]; let (g, t) = rest.split_once(':').unwrap_or((rest, "")); return Some(sound_head(p, pm, g, t, x, y, w, s, st, hits)); }
        // a paragraph in quiet type across the page (what a page is about)
        k if k.starts_with("text:") => {
            let lines = wrap(p, &k[5..], 13.0 * s, w * s);
            if let Some(pm) = pm { let sub = tones(p).4; for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, x * s, (y + 9.0 + i as f32 * 18.0) * s, 13.0 * s, sub, 0); } }
            return Some(lines.len() as f32 * 18.0);
        }
        // a menu coming and going as you've set it, and turning into another (menustage.rs)
        "menu:stage" => return Some(crate::menustage::stage(p, pm, x, y, w, s, st, hits)),
        "moves:intro" => {
            let t = if !crate::winmove::here() { crate::i18n::tr("These are Bedrock's and Hyprland's. What this desktop has is under Speeds & windows") } else if crate::settings::is_still(&st.v) { crate::i18n::tr("Animations is off (Speeds & windows), so nothing here moves. Your choices are kept for when it's on") } else { crate::i18n::tr("How windows and panels come, go and move: a style, a curve and a length for each. Change one and the preview plays it; point at the preview to see them all. \u{201c}Its own\u{201d} leaves it to the desktop") };
            return part(p, pm, &format!("text:{t}"), x, y, w, s, st, hits);
        }
        "moves:stage" => return Some(if crate::winmove::here() { crate::winmove::stage(p, pm, x, y, w, s, st, hits) } else { 0.0 }),
        // two workspaces switching the way you've set it, while the pointer's on it
        "ws:stage" => {
            use std::cell::Cell;
            thread_local! { static SW: Cell<Swing> = const { Cell::new(Swing { p: 0.0, v: 0.0, target: 0.0, last: None, turned: None }) }; }
            let hit = Hit::Set("noop", "wsstage");
            // (No animations: the first workspace, still)
            let over = st.hover.as_ref() == Some(&hit);
            // (a style while it's pointed at in the list)
            let look = crate::menustage::pointed(st, "animations.workspaceSwitch.style").and_then(|k| ws_styles(&st.v).get(k).map(|x| x.0.to_string()));
            let style = look.clone().unwrap_or_else(|| word(&st.v, "animations.workspaceSwitch.style", "slidevert"));
            let (speed, feel) = (word(&st.v, "animations.workspaceSwitch.speed", "normal"), word(&st.v, "animations.workspaceSwitch.feel", "smooth"));
            // (what you change is played by itself: there and back)
            thread_local! { static AUTO: std::cell::RefCell<(String, u8)> = const { std::cell::RefCell::new((String::new(), 0)) }; }
            let left = AUTO.with(|c| { let mut c = c.borrow_mut(); let key = format!("{style} {speed} {feel}"); if c.0 != key { c.1 = if c.0.is_empty() { 0 } else { 2 }; c.0 = key; } c.1 });
            let hov = (over || look.is_some() || left > 0) && !crate::settings::is_still(&st.v);
            let mut sw = SW.with(|c| c.get());
            let now = std::time::Instant::now();
            if hov && sw.turned.is_none_or(|t| t.elapsed().as_millis() >= 1500) { sw.target = 1.0 - sw.target; sw.turned = Some(now); AUTO.with(|c| { let mut c = c.borrow_mut(); c.1 = c.1.saturating_sub(1); }); sw.last = Some(now); if style == "off" { sw.p = sw.target; sw.v = 0.0; } }
            if !hov { sw.turned = None; }
            let busy = style != "off" && ((sw.p - sw.target).abs() > 0.0005 || sw.v.abs() > 0.0005);
            if busy {
                let k = match speed.as_str() { "relaxed" => 450.0f32, "fast" => 1500.0, "fastest" => 2500.0, _ => 900.0 };
                let c = (if feel == "bouncy" { 0.6 } else { 1.0 }) * 2.0 * k.sqrt();
                let mut t = sw.last.map_or(0.008, |l| now.duration_since(l).as_secs_f32()).min(0.05);
                sw.last = Some(now);
                while t > 0.0 { let dt = t.min(0.002); sw.v += (-k * (sw.p - sw.target) - c * sw.v) * dt; sw.p += sw.v * dt; t -= dt; }
            }
            SW.with(|c| c.set(sw));
            if hov || busy { st.motion.moving = true; }
            if let Some(pm) = pm {
                let (text, sub) = (crate::dusk::ink(), crate::dusk::ink());
                let (sw_, sh_) = ((w * s).round() as u32, (150.0 * s).round() as u32);
                if let Some(mut tmp) = tiny_skia::Pixmap::new(sw_.max(1), sh_.max(1)) {
                    tmp.fill(crate::draw::c(0x06, 0x0a, 0x24, 255));
                    let mut t = tmp.as_mut();
                    let vert = matches!(style.as_str(), "slidevert" | "slidefadevert" | "fx") || crate::wsfx::EFFECTS.iter().any(|e| e.0 == style);
                    // (an effect that's the switch itself: the workspaces fade under it, no slide)
                    let own = crate::wsfx::kind_of(&style, false).is_some_and(|k| k.reveal());
                    let fades = own || matches!(style.as_str(), "fade" | "slidefadevert" | "slidefade");
                    let slides = !own && style != "fade" && style != "off";
                    let jumps = style == "off";
                    let dist = (if vert { 150.0 } else { w }) * if fades { 0.2 } else { 1.0 };
                    for (num, off, fd, tint, seen) in [("1", -sw.p * dist, 1.0 - sw.p, crate::dusk::rose(), !(jumps && sw.p > 0.5)), ("2", (1.0 - sw.p) * dist, sw.p, crate::dusk::violet(), !(jumps && sw.p < 0.5))] {
                        if !seen { continue; }
                        let (ox, oy) = (if vert || !slides { 0.0 } else { off }, if vert && slides { off } else { 0.0 });
                        let a = if fades { fd.clamp(0.0, 1.0) } else { 1.0 };
                        if a < 0.004 { continue; }
                        // (each workspace its own hour: the sunset, and the night after it)
                        let sky = crate::dusk::scene(sw_, sh_, if num == "1" { crate::dusk::Hour::Dusk } else { crate::dusk::Hour::Night });
                        t.draw_pixmap((ox * s).round() as i32, (oy * s).round() as i32, sky.as_ref().as_ref(), &tiny_skia::PixmapPaint { opacity: a, ..Default::default() }, tiny_skia::Transform::identity(), None);
                        let body = crate::dusk::body();
                        crate::prefs::boxed(&mut t, ox + 14.0, oy + 14.0, w * 0.55 - 20.0, 150.0 - 28.0, 8.0, fade(body, a), 1.0, fade(tint, 0.65 * a), s);
                        for (i, c) in [(0xffu8, 0x8fu8, 0xb8u8), (0x9a, 0x6b, 0xff), (0x9f, 0xf0, 0xe6)].iter().enumerate() { Painter::pill(&mut t, (ox + 14.0 + 8.0 + i as f32 * 8.0) * s, (oy + 14.0 + 7.0) * s, 5.0 * s, 5.0 * s, 2.5 * s, fade(crate::draw::c(c.0, c.1, c.2, 255), 0.8 * a)); }
                        crate::prefs::boxed(&mut t, ox + w * 0.55 + 2.0, oy + 14.0, w * 0.45 - 16.0, 150.0 - 28.0, 8.0, fade(body, 0.85 * a), 1.0, fade(crate::dusk::edge(), a), s);
                        let nw = p.width_k(num, 54.0 * s, 5) / s;
                        p.text_k(&mut t, num, (ox + (w - nw) / 2.0) * s, (oy + 75.0) * s, 54.0 * s, fade(text, 0.85 * a), 5);
                    }
                    // (the effect over it, as it plays over a switch)
                    if let Some(kind) = crate::wsfx::kind_of(&style, false).filter(|k| k.light()) {
                        let u = if sw.target >= 0.5 { sw.p } else { 1.0 - sw.p };
                        if u > 0.0005 && u < 0.9995 {
                            let (tw_, th_) = (t.width(), t.height());
                            let mut fxbuf = vec![0u8; (tw_ * th_ * 4) as usize];
                            crate::wsfx::paint(&mut fxbuf, tw_, th_, kind, u.clamp(0.0, 1.0), u * 400.0, if sw.target >= 0.5 { 1.0 } else { -1.0 }, 7.0, None, &p.colors, &[], s * 0.18);
                            if let Some(fx) = tiny_skia::Pixmap::from_vec(fxbuf, tiny_skia::IntSize::from_wh(tw_, th_).unwrap_or(tiny_skia::IntSize::from_wh(1, 1).unwrap())) { crate::draw::blit_over(&mut t, &fx, 0, 0, None); }
                        }
                    }
                    let lw = p.width("Preview", 9.0 * s) / s;
                    p.text_k(&mut t, "Preview", (w - 8.0 - lw) * s, (150.0 - 8.0 - 6.0) * s, 9.0 * s, sub, 0);
                    blit_round(pm, &tmp, (x * s).round(), (y * s).round(), 20.0 * s);
                }
            }
            hits.push((x, y, w, 150.0, hit));
            return Some(150.0);
        }
        // the shell's speed, shown: a pill that glides along its track while the pointer's on it
        "anim:preview" => {
            use std::cell::Cell;
            thread_local! { static SINCE: Cell<Option<std::time::Instant>> = const { Cell::new(None) }; }
            let hit = Hit::Set("noop", "preview");
            let hov = st.hover.as_ref() == Some(&hit);
            let anim_on = on(&st.v, "theme.animations", true) && !crate::settings::is_still(&st.v);
            let speed = num(&st.v, "theme.animSpeed", 1.0).max(0.05) as f32;
            let pad = crate::draw::inset(crate::draw::theme_corner(72.0, 6.0), 12.0);
            let (pw_, far) = (104.0, w - 104.0 - pad);
            let (mut px, mut sc) = (pad, 1.0f32);
            if !anim_on { px = (w - pw_) / 2.0; SINCE.with(|c| c.set(None)); }
            else if hov {
                let t0 = SINCE.with(|c| { if c.get().is_none() { c.set(Some(std::time::Instant::now())); } c.get().unwrap() });
                let (go, up, down, wait) = (700.0 / speed, 120.0 / speed, 320.0 / speed, 450.0);
                let half = go + up + down + wait;
                let t = t0.elapsed().as_secs_f32() * 1000.0 % (2.0 * half);
                let (t1, back) = if t < half { (t, false) } else { (t - half, true) };
                let k = if t1 < go { crate::draw::curve(crate::draw::ENTER, t1 / go) } else { 1.0 };
                px = if back { far + (pad - far) * k } else { pad + (far - pad) * k };
                sc = if t1 < go { 1.0 } else if t1 < go + up { 1.0 + 0.1 * ((t1 - go) / up) } else if t1 < go + up + down { 1.1 - 0.1 * crate::draw::curve(crate::draw::SPRING, (t1 - go - up) / down) } else { 1.0 };
                st.motion.moving = true;
            } else { SINCE.with(|c| c.set(None)); }
            if let Some(pm) = pm {
                let (container, _, highest, text, _, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, 72.0, 16.0, container, ow, oc, s);
                Painter::pill(pm, (x + pad) * s, (y + 33.0) * s, (w - 2.0 * pad) * s, 6.0 * s, 3.0 * s, highest);
                if anim_on { Painter::pill(pm, (x + pad) * s, (y + 33.0) * s, (px + pw_ / 2.0 - pad).max(0.0) * s, 6.0 * s, 3.0 * s, fade(accent, 0.35)); }
                let (bw, bh) = (pw_ * sc, 44.0 * sc);
                Painter::pill(pm, (x + px + (pw_ - bw) / 2.0) * s, (y + 36.0 - bh / 2.0) * s, bw * s, bh * s, 10.0 * s, accent);
                let label = if anim_on { format!("{:.2} ×", speed) } else { "off".to_string() };
                let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
                let tw = p.width_k(&label, 13.0 * s, 5) / s;
                p.text_k(pm, &label, (x + px + (pw_ - tw) / 2.0) * s, (y + 36.0) * s, 13.0 * s, on_accent, 5);
            }
            hits.push((x, y, w, 72.0, hit));
            return Some(72.0);
        }
        // the wallpaper as it is now, with its name; a click opens the picker
        "wall:now" => {
            let h = (w * 9.0 / 16.0 * 0.62).round();
            if let Some(pm) = pm {
                let (container, _, _, text, _, _) = tones(p);
                Painter::pill(pm, x * s, y * s, w * s, h * s, 16.0 * s, container);
                let path = word(&st.v, "wallpaper.path", "");
                let shown = crate::wall::still_of(&path);
                // (the picture inside the card's corners, made once and kept: cut out anew at every
                // frame, with a copy of the picture each time, it took 1.4 ms of each)
                let (pw0, ph0) = ((w * s).round() as u32, (h * s).round() as u32);
                let key = (shown.clone(), pw0, ph0, s.to_bits());
                let kept = WALL_NOW.with(|c| c.borrow().as_ref().filter(|(k, _)| *k == key).map(|(_, px)| px.clone()));
                let kept = kept.or_else(|| {
                    let pic = picture(&shown, pw0, ph0)?;
                    let mut out = tiny_skia::Pixmap::new(pic.width(), pic.height())?;
                    let r = (16.0 * s).min(h * s / 2.0);
                    let (x0, y0, w0, h0) = (0.0f32, 0.0f32, pic.width() as f32, pic.height() as f32);
                    let k = 0.5523 * r;
                    let mut pb = tiny_skia::PathBuilder::new();
                    pb.move_to(x0 + r, y0); pb.line_to(x0 + w0 - r, y0); pb.cubic_to(x0 + w0 - r + k, y0, x0 + w0, y0 + r - k, x0 + w0, y0 + r);
                    pb.line_to(x0 + w0, y0 + h0 - r); pb.cubic_to(x0 + w0, y0 + h0 - r + k, x0 + w0 - r + k, y0 + h0, x0 + w0 - r, y0 + h0);
                    pb.line_to(x0 + r, y0 + h0); pb.cubic_to(x0 + r - k, y0 + h0, x0, y0 + h0 - r + k, x0, y0 + h0 - r);
                    pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0); pb.close();
                    let path = pb.finish()?;
                    let mut paint = tiny_skia::Paint::default();
                    paint.anti_alias = true;
                    paint.shader = tiny_skia::Pattern::new(tiny_skia::Pixmap::as_ref(&pic), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Nearest, 1.0, tiny_skia::Transform::identity());
                    out.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                    let out = std::rc::Rc::new(out);
                    WALL_NOW.with(|c| *c.borrow_mut() = Some((key.clone(), out.clone())));
                    Some(out)
                });
                if let Some(pic) = kept {
                    crate::draw::blit_over(pm, &pic.as_ref(), (x * s).round() as i32, (y * s).round() as i32, None);
                }
                let name = crate::wengine::title_of(std::path::Path::new(&path)).unwrap_or_else(|| path.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("No wallpaper").to_string());
                let live = crate::wall::is_live(&path);
                let mut label = format!("{}{name}", if live { "Live · " } else { "" });
                let room = (w - 44.0) * s;
                label = p.fit(&label, 11.0 * s, 0, room);
                let lw = p.width(&label, 11.0 * s) / s + 20.0;
                Painter::pill(pm, (x + 12.0) * s, (y + h - 12.0 - 28.0) * s, lw * s, 28.0 * s, 14.0 * s, fade(p.colors.frame(), 0.85));
                p.text_k(pm, &label, (x + 22.0) * s, (y + h - 12.0 - 14.0) * s, 11.0 * s, text, 0);
            }
            hits.push((x, y, w, h, Hit::Set("act", "wallpaper.pick")));
            return Some(h);
        }
        "phone:card" => return Some(crate::phone::card(p, pm, x, y, w, s, st, hits)),
        "launcher:looks" => return Some(crate::riel::cards(p, pm, x, y, w, s, st, hits)),
        "look:styles" => return Some(style_cards(p, pm, x, y, w, s, st, hits)),
        "look:themes" => return Some(theme_cards_all(p, pm, x, y, w, s, st, hits)),
        "look:icons" => return Some(theme_cards(p, pm, false, x, y, w, s, st, hits)),
        "look:cursors" => return Some(theme_cards(p, pm, true, x, y, w, s, st, hits)),
        // Extras → Strata: its logo, what it does, whether it's here, and the buttons
        // Extras → Strata, Extras → Vessel: the app with its logo, whether it's installed, and the
        // buttons that install, update, open or remove it (`monolith strata …`, `monolith vessel …`)
        // (Chisel, the autoclicker, is an app of its own as they are: up to 8.2.7 it was a part of the shell)
        "extras:strata" | "extras:vessel" | "extras:chisel" => {
            extras_look(false);
            let e = extras_now();
            let vessel = kind == "extras:vessel";
            let chisel = kind == "extras:chisel";
            let pad = 22.0;
            let (container, _, _, text, sub, accent) = tones(p);
            let room = w - 2.0 * pad - 96.0;
            let about = crate::i18n::tr(if chisel { "An autoclicker. Set the time between two clicks, which button it presses and how often, and where: at the pointer, or at a place you pick on the screen." }
                else if vessel { "Monolith's launcher for the games and apps you have outside Steam: Windows games through Proton or Wine, and native ones, each with its cover, its own prefix and its settings. It follows your theme's colours and style, like Strata, and gets new GE-Proton releases by itself." }
                else { "Monolith's own file manager, in your theme's colours and icons. It converts anything (a song into a video, a video small enough to send, photos into one PDF), opens phones, cameras and archives like folders, finds duplicate files and shows what fills your disk." });
            let lines = wrap(p, &about, 12.5 * s, room * s);
            // (installed, its version, and for Strata whether your folders open in it)
            let found: Option<(bool, String, bool)> = if chisel { e.chisel.clone().map(|(on, v)| (on, v, false)) } else if vessel { e.vessel.clone().map(|(on, v)| (on, v, false)) } else { e.strata.clone() };
            let state = match &found {
                None => crate::i18n::tr("Looking…").to_string(),
                Some((false, _, _)) => crate::i18n::tr("Not installed").to_string(),
                Some((true, v, def)) => {
                    let mut t = if v.is_empty() { crate::i18n::tr("Installed").to_string() } else { crate::i18n::trf("Installed: version {}", &[v]) };
                    if *def { t += &format!("  ·  {}", crate::i18n::tr("your folders open in it")); }
                    t
                }
            };
            let installed = found.as_ref().is_some_and(|x| x.0);
            let note = crate::i18n::tr(match (installed, vessel) {
                (true, _) if chisel => "Update gets the newest build. Remove takes it off this computer; its settings stay.",
                (false, _) if chisel => "Downloads the newest build from Monolith's releases (or builds it, where that can't run) and puts it in your apps. Nothing needs your password.",
                (true, true) => "Update gets the newest build. Remove takes it off this computer; your library, covers, settings and game prefixes stay.",
                (true, false) => "Update gets the newest build. Remove takes it off this computer; its settings stay.",
                (false, true) => "Downloads the newest build from Monolith's releases (or builds it, where that can't run) and puts it in your apps. A library you already have in Vessel is kept. Nothing needs your password.",
                (false, false) => "Downloads the newest build from Monolith's releases (or builds it, where that can't run), makes it the app your folders open in, and Mod+E opens it. Nothing needs your password.",
            });
            let notes = wrap(p, &note, 11.5 * s, (w - 2.0 * pad) * s);
            let text_h = 26.0 + 20.0 + lines.len() as f32 * 18.0 + 10.0 + 20.0;
            let top_h = text_h.max(96.0);
            let total = pad + top_h + 16.0 + 40.0 + 12.0 + notes.len() as f32 * 16.0 + pad;
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
                let lp = (80.0 * s).round() as u32;
                if let Some(pic) = logo_pic(if chisel { "chisel" } else if vessel { "vessel" } else { "strata" }, lp) {
                    crate::draw::blit_over(pm, &pic.as_ref(), ((x + pad) * s).round() as i32, ((y + pad) * s).round() as i32, None);
                }
                let tx = x + pad + 96.0;
                p.text_k(pm, if chisel { "Chisel" } else if vessel { "Vessel" } else { "Strata" }, tx * s, (y + pad + 12.0) * s, 20.0 * s, text, 5);
                p.text_k(pm, &state, tx * s, (y + pad + 34.0) * s, 12.0 * s, if installed { accent } else { sub }, 0);
                for (i, l) in lines.iter().enumerate() {
                    p.text_k(pm, l, tx * s, (y + pad + 58.0 + i as f32 * 18.0) * s, 12.5 * s, text, 0);
                }
                for (i, l) in notes.iter().enumerate() {
                    p.text_k(pm, l, (x + pad) * s, (y + pad + top_h + 16.0 + 40.0 + 12.0 + 8.0 + i as f32 * 16.0) * s, 11.5 * s, sub, 0);
                }
            }
            let mid = y + pad + top_h + 16.0 + 20.0;
            let mut bx = x + pad;
            let (open, put, out) = if chisel { ("chisel-open", "chisel-install", "chisel-remove") } else if vessel { ("vessel-open", "vessel-install", "vessel-remove") } else { ("strata-open", "strata-install", "strata-remove") };
            if installed {
                bx += press(p, pm.as_deref_mut(), bx, mid, if chisel { "Open Chisel" } else if vessel { "Open Vessel" } else { "Open Strata" }, if chisel { "mouse" } else if vessel { "sports_esports" } else { "folder_open" }, true, Hit::Set("extras:do", open), st, hits, s) + 8.0;
                bx += press(p, pm.as_deref_mut(), bx, mid, "Update", "download", false, Hit::Set("extras:do", put), st, hits, s) + 8.0;
                press(p, pm.as_deref_mut(), bx, mid, "Remove", "delete", false, Hit::Set("extras:do", out), st, hits, s);
            } else {
                press(p, pm.as_deref_mut(), bx, mid, if chisel { "Install Chisel" } else if vessel { "Install Vessel" } else { "Install Strata" }, "download", true, Hit::Set("extras:do", put), st, hits, s);
            }
            return Some(total);
        }
        // Extras → Packs: Microsoft's fonts (#99): which there are, and the buttons that put them in
        // or take them out (`monolith fonts …`, in a terminal: it asks about their licence)
        "extras:fonts" => {
            extras_look(false);
            let have = extras_now().fonts;
            let [core, free, yours] = have.unwrap_or([0; 3]);
            let on = core + free + yours > 0;
            let pad = 22.0;
            let (container, _, highest, text, sub, accent) = tones(p);
            let tx = pad + 64.0;
            let room = w - tx - pad;
            let about = wrap(p, &crate::i18n::tr("For documents and web pages made with Office or Windows: they show as they were written, with the same lines and pages. They go in your account only, so nothing needs your password."), 12.5 * s, room * s);
            // (what each group is, its fonts, and whether they're here)
            let groups: [(&str, &str, bool); 3] = [
                ("From Microsoft", "Andale Mono, Arial, Arial Black, Comic Sans MS, Courier New, Georgia, Impact, Times New Roman, Trebuchet MS, Verdana, Webdings", core > 0),
                ("Free fonts of the same width", "Carlito for Calibri, Caladea for Cambria, Selawik for Segoe UI", free > 0),
                ("Only from a Windows of yours", "Calibri, Cambria, Candara, Consolas, Constantia, Corbel, Segoe UI, Tahoma, Lucida Sans, Lucida Console, Microsoft Sans Serif", yours > 0),
            ];
            let lists: Vec<Vec<String>> = groups.iter().map(|g| wrap(p, g.1, 12.0 * s, (w - 2.0 * pad - 34.0) * s)).collect();
            let note = wrap(p, &crate::i18n::tr("Install asks you to agree to Microsoft's licence first. Microsoft doesn't let anyone else hand out the last group: when there's a Windows on this computer, Install offers to copy them from it. For a folder of your own, type this in a terminal: monolith fonts from FOLDER"), 11.5 * s, (w - 2.0 * pad) * s);
            let head_h = (24.0 + 20.0 + about.len() as f32 * 18.0).max(52.0);
            let list_h: f32 = lists.iter().map(|l| 22.0 + l.len() as f32 * 17.0 + 12.0).sum();
            let total = pad + head_h + 14.0 + list_h + 6.0 + 40.0 + 14.0 + note.len() as f32 * 16.0 + pad - 4.0;
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
                Painter::pill(pm, (x + pad) * s, (y + pad) * s, 48.0 * s, 48.0 * s, 16.0 * s, highest);
                crate::cc::glyph_f(p, pm, "text_fields", x + pad + 24.0, y + pad + 24.0, 26.0, accent, s, false);
                p.text_k(pm, "Microsoft fonts", (x + tx) * s, (y + pad + 10.0) * s, 18.0 * s, text, 5);
                let state = match have { None => "Looking…", Some(_) if on => "Installed", Some(_) => "Not installed" };
                p.text_k(pm, state, (x + tx) * s, (y + pad + 31.0) * s, 12.0 * s, if on { accent } else { sub }, 0);
                for (i, l) in about.iter().enumerate() { p.text_k(pm, l, (x + tx) * s, (y + pad + 53.0 + i as f32 * 18.0) * s, 12.5 * s, text, 0); }
                let mut gy = y + pad + head_h + 14.0;
                for (g, l) in groups.iter().zip(&lists) {
                    crate::cc::glyph_f(p, pm, if g.2 { "check_circle" } else { "radio_button_unchecked" }, x + pad + 11.0, gy + 9.0, 19.0, if g.2 { accent } else { sub }, s, g.2);
                    p.text_k(pm, g.0, (x + pad + 34.0) * s, (gy + 9.0) * s, 13.0 * s, text, 5);
                    for (i, t) in l.iter().enumerate() { p.text_k(pm, t, (x + pad + 34.0) * s, (gy + 30.0 + i as f32 * 17.0) * s, 12.0 * s, sub, 0); }
                    gy += 22.0 + l.len() as f32 * 17.0 + 12.0;
                }
                for (i, l) in note.iter().enumerate() { p.text_k(pm, l, (x + pad) * s, (y + total - pad + 4.0 - (note.len() - i) as f32 * 16.0 + 8.0) * s, 11.5 * s, sub, 0); }
            }
            let mid = y + pad + head_h + 14.0 + list_h + 6.0 + 20.0;
            let bx = x + pad;
            let used = press(p, pm.as_deref_mut(), bx, mid, if on { "Install again" } else { "Install fonts" }, "download", !on, Hit::Set("extras:do", "fonts-install"), st, hits, s);
            if on { press(p, pm.as_deref_mut(), bx + used + 8.0, mid, "Remove", "delete", false, Hit::Set("extras:do", "fonts-remove"), st, hits, s); }
            return Some(total);
        }
        // Extras → Other desktops: each desktop with its logo and whether Monolith is on it; the
        // button starts `monolith new wm` (sets Monolith up there, settings carried, installs it)
        "extras:wms" => {
            extras_look(false);
            let e = extras_now();
            let pad = 22.0;
            let (container, _, highest, text, sub, accent) = tones(p);
            let packaged = crate::helper::packaged();
            let intro = crate::i18n::tr(if packaged { "Monolith is part of this system's configuration here (NixOS): its desktops are set there, in programs.monolith." } else { "Your window managers. Click one to switch to it: your windows close, it starts right here without logging out, and your apps open again. Monolith is the same on all of them." });
            let lines = wrap(p, &intro, 12.5 * s, (w - 2.0 * pad) * s);
            let here = wm_key();
            let list: Vec<(String, String)> = e.wms.clone().unwrap_or_default();
            let cols = if w >= 640.0 { 3 } else if w >= 420.0 { 2 } else { 1 };
            let tw = (w - 2.0 * pad - (cols - 1) as f32 * 10.0) / cols as f32;
            let th = 62.0;
            let rows_n = list.len().div_ceil(cols);
            let grid_h = if list.is_empty() { 24.0 } else { rows_n as f32 * (th + 10.0) - 10.0 };
            let total = pad + lines.len() as f32 * 18.0 + 14.0 + grid_h + if packaged { 0.0 } else { 16.0 + 40.0 } + pad;
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
                for (i, l) in lines.iter().enumerate() {
                    p.text_k(pm, l, (x + pad) * s, (y + pad + 9.0 + i as f32 * 18.0) * s, 12.5 * s, text, 0);
                }
                let gy = y + pad + lines.len() as f32 * 18.0 + 14.0;
                if list.is_empty() {
                    let t = crate::i18n::tr(if e.wms.is_none() { "Looking for your desktops…" } else { "Couldn't list your desktops" });
                    p.text_k(pm, &t, (x + pad) * s, (gy + 10.0) * s, 12.0 * s, sub, 0);
                }
                for (i, (k, st_)) in list.iter().enumerate() {
                    let (cx, cy) = (x + pad + (i % cols) as f32 * (tw + 10.0), gy + (i / cols) as f32 * (th + 10.0));
                    let lit_up = k != here && st.hover.as_ref() == Some(&Hit::Set("wm:switch", crate::prefs::intern(k)));
                    Painter::pill(pm, cx * s, cy * s, tw * s, th * s, 14.0 * s, if lit_up { highest } else { fade(highest, 0.7) });
                    let lp = (34.0 * s).round() as u32;
                    if let Some(pic) = logo_pic(k, lp) {
                        crate::draw::blit_over(pm, &pic.as_ref(), ((cx + 14.0) * s).round() as i32, ((cy + th / 2.0) * s - lp as f32 / 2.0).round() as i32, None);
                    }
                    let nx = cx + 60.0;
                    let fit_w = (tw - 70.0).max(20.0) * s;
                    let name = p.fit(wm_name(k), 14.0 * s, 5, fit_w);
                    p.text_k(pm, &name, nx * s, (cy + 22.0) * s, 14.0 * s, text, 5);
                    let (label, lit) = match st_.as_str() {
                        _ if k == here => (crate::i18n::tr("You're on it now"), true),
                        "set up" => (crate::i18n::tr("Click to switch to it"), true),
                        "new" => (crate::i18n::tr("Installed, without Monolith"), false),
                        _ => (crate::i18n::tr("Not installed: can be added"), false),
                    };
                    let label = p.fit(&label, 11.5 * s, 0, fit_w);
                    p.text_k(pm, &label, nx * s, (cy + 42.0) * s, 11.5 * s, if lit { accent } else { sub }, 0);
                }
            }
            // (a click on one goes there: asked first)
            for (i, (k, st_)) in list.iter().enumerate() {
                // (NixOS: only what its configuration has set up)
                if k == here || (packaged && st_ != "set up") { continue; }
                let (cx, cy) = (x + pad + (i % cols) as f32 * (tw + 10.0), y + pad + lines.len() as f32 * 18.0 + 14.0 + (i / cols) as f32 * (th + 10.0));
                hits.push((cx, cy, tw, th, Hit::Set("wm:switch", crate::prefs::intern(k))));
            }
            if !packaged {
                let mid = y + total - pad - 20.0;
                press(p, pm.as_deref_mut(), x + pad, mid, "Set up Monolith on another desktop", "swap_horiz", true, Hit::Set("extras:do", "newwm"), st, hits, s);
            }
            return Some(total);
        }
        // General → Information: Monolith's wordmark and version, then this computer: its distro
        // (logo and name, the kernel under it) and its specs, line by line
        k if k.starts_with("health:") => return crate::heal::card(p, k, x, y, w, pm, st, hits, s),
        "about:pc" => {
            about_open();
            let a = about_now();
            let rows = spec_rows(&a);
            let pad = 20.0;
            let cw = ((w - 2.0 * pad) / wordmark_cols() as f32).min(8.0);
            // (Monolith, the window manager and the system side by side; stacked when narrow)
            let side = w >= 600.0;
            let (head, band, rh) = (cw * 12.0 + 28.0, if side { 44.0 } else { 44.0 * 3.0 + 20.0 }, 24.0);
            let rows_y = pad + head + 33.0 + band + 14.0;
            let total = rows_y + rows.len() as f32 * rh + pad - 6.0;
            if let Some(pm) = pm {
                let (container, _, _, text, sub, accent) = tones(p);
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
                let (lx, ty) = (x + pad, y + pad);
                let top = p.colors.m("primary", (200, 200, 255), 1.0);
                let bottom = p.colors.m("tertiary", (200, 160, 220), 1.0);
                wordmark(pm, lx, ty, cw, top, bottom, s);
                let line = format!("{} · {}", crate::i18n::trf("Version {}", &[&(version())]), crate::i18n::tr("A desktop shell written from scratch in Rust"));
                let line = p.fit(&line, 12.0 * s, 0, (w - 2.0 * pad) * s);
                p.text_k(pm, &line, lx * s, (ty + cw * 12.0 + 18.0) * s, 12.0 * s, sub, 0);
                // (a line between Monolith and the computer)
                let ly = ty + head + 16.0;
                Painter::pill(pm, lx * s, ly * s, (w - 2.0 * pad) * s, (1.0 * s).max(1.0), 0.0, fade(sub, 0.25));
                // Monolith, the window manager, the system: each its logo, its name and a line under it
                let by = ly + 17.0;
                let room = w - 2.0 * pad;
                let cwid = if side { room / 3.0 } else { room };
                let at = |i: usize| if side { (lx + i as f32 * cwid, by) } else { (lx, by + i as f32 * 54.0) };
                let wm = wm_key();
                let desk = a.info.get("desk").cloned().unwrap_or_else(|| wm_name(wm).to_string());
                let wm_ver = desk.strip_prefix(wm_name(wm)).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
                let blocks: [(Option<&str>, String, String); 3] = [
                    (Some("monolith"), "Monolith".to_string(), crate::i18n::tr("The desktop shell").to_string()),
                    (Some(wm), wm_name(wm).to_string(), match &wm_ver { Some(v) => format!("{v} · {}", crate::i18n::tr("Window manager")), None => crate::i18n::tr("Window manager").to_string() }),
                    (None, a.info.get("os").cloned().unwrap_or_else(|| "…".into()), a.info.get("kernel").cloned().unwrap_or_default()),
                ];
                let g = crate::desk::distro_auto();
                p.logos_ready(&[g], 38.0 * s);
                for (i, (logo, name, under)) in blocks.iter().enumerate() {
                    let (bx, byy) = at(i);
                    match logo {
                        Some(k) => {
                            let lp = (38.0 * s).round() as u32;
                            if let Some(pic) = logo_pic(k, lp) {
                                crate::draw::blit_over(pm, &pic.as_ref(), ((bx + 3.0) * s).round() as i32, ((byy + band_one(side, band) / 2.0) * s - lp as f32 / 2.0).round() as i32, None);
                            }
                        }
                        None => {
                            let gs = g.to_string();
                            let gw = p.width_k(&gs, 38.0 * s, 4);
                            p.text_k(pm, &gs, (bx + 22.0) * s - gw / 2.0, (byy + band_one(side, band) / 2.0) * s, 38.0 * s, accent, 4);
                        }
                    }
                    let nx = bx + 54.0;
                    let fit_w = (bx + cwid - nx - 10.0).max(20.0) * s;
                    let n = p.fit(name, 15.0 * s, 5, fit_w);
                    p.text_k(pm, &n, nx * s, (byy + 12.0) * s, 15.0 * s, text, 5);
                    if !under.is_empty() { let u = p.fit(under, 12.0 * s, 0, fit_w); p.text_k(pm, &u, nx * s, (byy + 33.0) * s, 12.0 * s, sub, 0); }
                }
                // the specs
                let col = 120.0_f32.min(w * 0.3);
                for (i, (label, val)) in rows.iter().enumerate() {
                    let my = y + rows_y + i as f32 * rh + rh / 2.0;
                    if !label.is_empty() { p.text_k(pm, label, lx * s, my * s, 12.0 * s, sub, 0); }
                    let val = p.fit(val, 12.5 * s, 0, (w - 2.0 * pad - col) * s);
                    p.text_k(pm, &val, (lx + col) * s, my * s, 12.5 * s, text, 0);
                }
            }
            return Some(total);
        }
        // the version: up to date or a new one, with what's new and the buttons
        "about:update" => {
            if pm.is_some() { clean_seen(); }
            let a = about_now();
            let (_, high, highest, text, _, accent) = tones(p);
            let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
            let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
            let ink = text;
            let mine = version();
            // What's new: a row per change, newest first, its title wrapped; pressed, it opens to the
            // rest of its description. The newest few, then "Show all"
            let (open, all) = LOG_UI.lock().map(|u| (u.0.clone(), u.1)).unwrap_or_default();
            let (lx, lw_) = (x + 18.0, w - 36.0);
            let tw_room = (lw_ - 16.0 - 18.0 - 40.0) * s;
            struct Row { i: usize, title: Vec<String>, body: Vec<Option<String>>, h: f32, has_body: bool, open: bool }
            let mut rows: Vec<Row> = Vec::new();
            if a.newer {
                for (i, (t, b)) in a.log.iter().rev().enumerate() {
                    if !all && i >= LOG_FEW { break; }
                    let title = wrap(p, t, 13.0 * s, tw_room);
                    let has_body = !b.trim().is_empty();
                    let is_open = has_body && open.contains(&i);
                    // (the description: its paragraphs, each wrapped; None between them)
                    let mut body: Vec<Option<String>> = Vec::new();
                    if is_open {
                        for (k, para) in b.split("\n\n").enumerate() {
                            if k > 0 { body.push(None); }
                            let para = para.split('\n').map(str::trim).collect::<Vec<_>>().join(" ");
                            for l in wrap(p, &para, 12.0 * s, (lw_ - 16.0 - 18.0 - 16.0) * s) { body.push(Some(l)); }
                        }
                    }
                    let bh: f32 = body.iter().map(|l| if l.is_some() { 18.0 } else { 8.0 }).sum();
                    let h = 14.0 + title.len() as f32 * 19.0 + if is_open { 8.0 + bh } else { 0.0 } + 10.0;
                    rows.push(Row { i, title, body, h, has_body, open: is_open });
                }
            }
            let more = a.newer && a.log.len() > LOG_FEW;
            let log_h = if rows.is_empty() { 0.0 } else { 44.0 + rows.iter().map(|r| r.h + 4.0).sum::<f32>() + if more { 44.0 } else { 6.0 } };
            // (the buttons: from the right)
            let check_label = if a.state == "checking" { "Checking…" } else if a.newer { "Check again" } else { "Check for updates" };
            let bw2 = if a.newer { crate::prefs::button_w(p, "Update now", "download", s) + 14.0 } else { 0.0 };
            let bw1 = crate::prefs::button_w(p, check_label, "refresh", s);
            // (big, at the top of the page: the badge, the words, the buttons at the end, or under
            // the words where there's no room beside them)
            let off = crate::net::off();
            let head = if a.state == "checking" { "Looking for updates…".to_string() }
                else if a.newer { crate::i18n::trf("A new version is here{}", &[&(if !a.new_version.is_empty() && !["new", "git", mine.as_str()].contains(&a.new_version.as_str()) { format!(": {}", a.new_version) } else { String::new() })]) }
                else if off { crate::i18n::tr("Not looking for updates").to_string() }
                else if a.state == "offline" { "Couldn't reach GitHub".to_string() } else if a.state == "failed" { crate::i18n::tr("Couldn't check for updates").to_string() } else { "Monolith is up to date".to_string() };
            let mut sub_t = crate::i18n::trf("You have {}", &[&(if mine.is_empty() { "?" } else { &mine })]);
            if a.newer && !a.log.is_empty() { sub_t += &format!("  ·  {} {} since", a.log.len(), if a.log.len() == 1 { "change" } else { "changes" }); }
            // (after one that couldn't check: what's shown is from the last one that could, #924)
            if !a.checked.is_empty() { sub_t += &if matches!(a.state.as_str(), "offline" | "failed") { format!("  ·  last checked {}", crate::clockfmt::kept(&a.checked)) } else { format!("  ·  checked {}", crate::clockfmt::kept(&a.checked)) }; }
            if off { sub_t += &format!("  ·  {}", crate::i18n::tr(crate::net::WHERE)); } else if a.state == "offline" { sub_t += "  ·  check your connection"; }
            if a.newer && crate::helper::packaged() { sub_t += &format!("  ·  {}", crate::i18n::tr("It comes with your system's update")); }
            // (Islands: only a new version has a box of its own there)
            let bare = crate::prefisl::on(st) && !a.newer;
            let r = if w < 460.0 { 36.0 } else { 48.0 };
            let edge = if bare { 14.0 } else { 22.0 };
            let tx = x + edge + 2.0 * r + 22.0;
            let all_w = x + w - 18.0 - tx;
            let beside = p.width_k(&head, 28.0 * s, 3) / s + 28.0 + bw1 + bw2 <= all_w;
            let room = if beside { all_w - 28.0 - bw1 - bw2 } else { all_w };
            let hpx = [28.0f32, 25.0, 22.0, 19.0].into_iter().find(|k| p.width_k(&head, k * s, 3) <= room * s).unwrap_or(19.0);
            let head = p.fit(&head, hpx * s, 3, room * s);
            let mut subs = wrap(p, &sub_t, 13.0 * s, room * s);
            subs.truncate(3);
            let words = hpx + 12.0 + subs.len() as f32 * 19.0 + if beside { 0.0 } else { 52.0 };
            let tall = words.max(2.0 * r) + 2.0 * if bare { 14.0 } else { 22.0 };
            // (Islands: its piece adds its own room below)
            let total = tall + if log_h > 0.0 { log_h + 14.0 } else if bare { -8.0 } else { 0.0 };
            let top = y + (tall - words) / 2.0;
            let mid = if beside { y + tall / 2.0 } else { top + words - 20.0 };
            let bx1 = if beside { x + w - 18.0 - bw2 - bw1 } else { tx };
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 18.0, if a.newer { acc_box } else { crate::prefrail::plain(high) }, if a.newer { ow } else { crate::prefrail::edge(ow) }, oc, s);
                let icon = if a.state == "checking" { "refresh" } else if a.newer { "upgrade" } else if off { "cloud_off" } else if a.state == "offline" { "cloud_off" } else if a.state == "failed" { "error" } else { "verified" };
                let turn = if a.state == "checking" { crate::badge::Turn::Fast } else if a.newer || icon == "verified" { crate::badge::Turn::Slow } else { crate::badge::Turn::No };
                let good = turn != crate::badge::Turn::No;
                // (the badge is the scalloped shape itself: in it, only the tick)
                let icon = if icon == "verified" { "check" } else { icon };
                crate::badge::draw(p, pm, "about", x + edge + r, y + tall / 2.0, r, icon, if good { accent } else { highest }, if good { on_accent } else { ink }, turn, s);
                p.text_k(pm, &head, tx * s, (top + hpx / 2.0) * s, hpx * s, ink, 3);
                for (k, l) in subs.iter().enumerate() { p.text_k(pm, l, tx * s, (top + hpx + 12.0 + 9.5 + k as f32 * 19.0) * s, 13.0 * s, fade(ink, 0.75), 0); }
            }
            if log_h > 0.0 {
                let (bx, by, bw) = (lx, y + tall, lw_);
                let sub = fade(ink, 0.72);
                let hair = fade(ink, 0.1);
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, bx * s, by * s, bw * s, log_h * s, 16.0 * s, fade(p.colors.frame(), 0.55));
                    crate::cc::glyph_f(p, pm, "new_releases", bx + 22.0, by + 22.0, 18.0, accent, s, true);
                    p.text_k(pm, "What's new", (bx + 38.0) * s, (by + 22.0) * s, 14.0 * s, ink, 5);
                    let n = format!("{} {}", a.log.len(), if a.log.len() == 1 { "change" } else { "changes" });
                    let nw = p.width(&n, 11.5 * s) / s;
                    p.text_k(pm, &n, (bx + bw - 16.0 - nw) * s, (by + 22.0) * s, 11.5 * s, sub, 0);
                }
                let mut ry = by + 44.0;
                for r in &rows {
                    let hit = Hit::Set("about:log", crate::prefs::intern(&r.i.to_string()));
                    let hov = st.hover.as_ref() == Some(&hit) && r.has_body;
                    if let Some(pm) = pm.as_deref_mut() {
                        if r.open || hov { Painter::pill(pm, (bx + 6.0) * s, ry * s, (bw - 12.0) * s, r.h * s, 12.0 * s, if r.open { fade(highest, 0.8) } else { fade(high, 0.9) }); }
                        else if r.i > 0 { Painter::pill(pm, (bx + 16.0) * s, (ry - 2.0) * s, (bw - 32.0) * s, 1.0 * s, 0.0, hair); }
                        Painter::pill(pm, (bx + 16.0) * s, (ry + 14.0 + 6.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, accent);
                        let mut ty = ry + 14.0 + 9.0;
                        for t in &r.title { p.text_k(pm, t, (bx + 16.0 + 18.0) * s, ty * s, 13.0 * s, ink, if r.open { 5 } else { 0 }); ty += 19.0; }
                        if r.has_body { chevron(pm, bx + bw - 30.0, ry + 14.0 + 9.0, r.open, if hov || r.open { ink } else { sub }, s); }
                        if r.open {
                            let mut by2 = ry + 14.0 + r.title.len() as f32 * 19.0 + 8.0 + 9.0;
                            for l in &r.body { match l { Some(t) => { p.text_k(pm, t, (bx + 16.0 + 18.0) * s, by2 * s, 12.0 * s, sub, 0); by2 += 18.0; } None => by2 += 8.0 } }
                        }
                    }
                    if r.has_body { hits.push((bx + 6.0, ry, bw - 12.0, r.h, hit)); }
                    ry += r.h + 4.0;
                }
                if more {
                    let label = if all { "Show fewer".to_string() } else { crate::i18n::trf("Show all {} changes", &[&(a.log.len())]) };
                    let hit = Hit::Set("about:log", "all");
                    let hov = st.hover.as_ref() == Some(&hit);
                    if let Some(pm) = pm.as_deref_mut() {
                        let lw2 = p.width(&label, 12.5 * s) / s + 40.0;
                        let lx2 = bx + (bw - lw2) / 2.0;
                        Painter::pill(pm, lx2 * s, (ry + 4.0) * s, lw2 * s, 30.0 * s, 15.0 * s, if hov { highest } else { high });
                        chevron(pm, lx2 + 16.0, ry + 19.0, all, ink, s);
                        p.text_k(pm, &label, (lx2 + 28.0) * s, (ry + 19.0) * s, 12.5 * s, ink, 5);
                    }
                    hits.push((bx + 6.0, ry, bw - 12.0, 40.0, hit));
                }
            }
            press(p, pm.as_deref_mut(), bx1, mid, check_label, "refresh", false, Hit::Set("about:do", "check"), st, hits, s);
            if a.newer { press(p, pm.as_deref_mut(), bx1 + bw1 + 14.0, mid, "Update now", "download", true, Hit::Set("about:do", "update"), st, hits, s); }
            return Some(total);
        }
        // the changelog: a row per version, newest first; pressed, it opens to what changed in it
        "about:changelog" => {
            let (log, coming) = changelog_shown();
            if log.is_empty() { return Some(0.0); }
            let (_, high, highest, text, sub, accent) = tones(p);
            let mine = version();
            let (pressed, all) = CHANGES_UI.lock().map(|u| (u.0.clone(), u.1)).unwrap_or_default();
            let room = (w - 2.0 * 12.0 - 16.0 - 18.0 - 16.0) * s;
            // (the versions' notes wrapped once, and again only when what's shown or the room
            // changes: wrapped anew twice at every frame of a scroll, they took 5 ms of it)
            let mut pressed_k: Vec<usize> = pressed.iter().copied().collect();
            pressed_k.sort_unstable();
            let key = (log.iter().map(|v| *v as *const Version as usize).collect::<Vec<_>>(), all, pressed_k, room.to_bits(), s.to_bits());
            let rows: std::rc::Rc<Vec<ClRow>> = CL_ROWS.with(|c| {
                let mut c = c.borrow_mut();
                if let Some((k, r)) = c.as_ref() { if *k == key { return r.clone(); } }
                let mut rows: Vec<ClRow> = Vec::new();
                for (i, v) in log.iter().enumerate() {
                    if !all && i >= VERSIONS_FEW { break; }
                    let open = (i == 0) != pressed.contains(&i);
                    let lines: Vec<(bool, Vec<String>)> = if open { v.lines.iter().map(|(head, t)| (*head, if *head { vec![t.clone()] } else { wrap(p, t, 12.0 * s, room - 14.0 * s) })).collect() } else { Vec::new() };
                    let body: f32 = lines.iter().map(|(head, l)| if *head { 26.0 } else { l.len() as f32 * 17.0 + 5.0 }).sum();
                    rows.push(ClRow { i, open, lines, h: 40.0 + if open { body + 8.0 } else { 0.0 } });
                }
                let rows = std::rc::Rc::new(rows);
                *c = Some((key, rows.clone()));
                rows
            });
            let more = log.len() > VERSIONS_FEW;
            let total = 46.0 + rows.iter().map(|r| r.h + 4.0).sum::<f32>() + if more { 44.0 } else { 8.0 };
            let mut pm = pm;
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(text, accent);
                crate::prefs::boxed(pm, x, y, w, total, 18.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
                crate::cc::glyph_f(p, pm, "history", x + 26.0, y + 24.0, 19.0, accent, s, false);
                p.text_k(pm, "Changelog", (x + 44.0) * s, (y + 24.0) * s, 14.0 * s, text, 5);
                let n = crate::i18n::trf("{} versions", &[&log.len()]);
                let nw = p.width(&n, 11.5 * s) / s;
                p.text_k(pm, &n, (x + w - 18.0 - nw) * s, (y + 24.0) * s, 11.5 * s, sub, 0);
            }
            let (bx, bw) = (x + 12.0, w - 24.0);
            let mut ry = y + 46.0;
            for r in rows.iter() {
                let v = &log[r.i];
                let hit = Hit::Set("about:changes", crate::prefs::intern(&r.i.to_string()));
                let hov = st.hover.as_ref() == Some(&hit);
                if let Some(pm) = pm.as_deref_mut() {
                    if r.open || hov { Painter::pill(pm, bx * s, ry * s, bw * s, r.h * s, 12.0 * s, if r.open { fade(highest, 0.8) } else { fade(highest, 0.45) }); }
                    Painter::pill(pm, (bx + 14.0) * s, (ry + 17.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, accent);
                    let name = crate::i18n::trf("Monolith {}", &[&(v.number)]);
                    let nx = p.text_k(pm, &name, (bx + 32.0) * s, (ry + 20.0) * s, 13.0 * s, text, 5);
                    // (the one you have, and those the update brings: said beside their numbers)
                    if (!mine.is_empty() && mine == v.number) || r.i < coming {
                        let tag = if r.i < coming { "in the update" } else { "installed" };
                        let tw = p.width_k(tag, 10.5 * s, 5) / s;
                        let tx = (nx / s + 10.0).max(bx + 32.0);
                        Painter::pill(pm, tx * s, (ry + 11.0) * s, (tw + 16.0) * s, 18.0 * s, 9.0 * s, fade(accent, 0.2));
                        p.text_k(pm, tag, (tx + 8.0) * s, (ry + 20.0) * s, 10.5 * s, accent, 5);
                    }
                    if !v.date.is_empty() {
                        let dw = p.width(&v.date, 11.5 * s) / s;
                        p.text_k(pm, &v.date, (bx + bw - 44.0 - dw) * s, (ry + 20.0) * s, 11.5 * s, sub, 0);
                    }
                    chevron(pm, bx + bw - 22.0, ry + 20.0, r.open, if hov || r.open { text } else { sub }, s);
                    let mut ly = ry + 40.0;
                    // (only what's on the picture: a long version's notes are mostly out of it)
                    let (top, bottom) = (-20.0, pm.height() as f32 / s + 20.0);
                    for (head, ls) in &r.lines {
                        let lh = if *head { 26.0 } else { ls.len() as f32 * 17.0 + 5.0 };
                        if ly + lh < top || ly > bottom { ly += lh; continue; }
                        if *head {
                            p.text_k(pm, &ls[0], (bx + 32.0) * s, (ly + 14.0) * s, 11.5 * s, accent, 5);
                            ly += 26.0;
                        } else {
                            Painter::pill(pm, (bx + 34.0) * s, (ly + 7.0) * s, 3.0 * s, 3.0 * s, 1.5 * s, sub);
                            for l in ls { p.text_k(pm, l, (bx + 46.0) * s, (ly + 8.5) * s, 12.0 * s, fade(text, 0.86), 0); ly += 17.0; }
                            ly += 5.0;
                        }
                    }
                }
                hits.push((bx, ry, bw, 40.0, hit));
                ry += r.h + 4.0;
            }
            if more {
                let label = if all { "Show fewer".to_string() } else { crate::i18n::trf("Show all {} versions", &[&(log.len())]) };
                let hit = Hit::Set("about:changes", "all");
                let hov = st.hover.as_ref() == Some(&hit);
                if let Some(pm) = pm.as_deref_mut() {
                    let lw2 = p.width(&label, 12.5 * s) / s + 40.0;
                    let lx2 = bx + (bw - lw2) / 2.0;
                    Painter::pill(pm, lx2 * s, (ry + 4.0) * s, lw2 * s, 30.0 * s, 15.0 * s, if hov { highest } else { fade(highest, 0.6) });
                    chevron(pm, lx2 + 16.0, ry + 19.0, all, text, s);
                    p.text_k(pm, &label, (lx2 + 28.0) * s, (ry + 19.0) * s, 12.5 * s, text, 5);
                }
                hits.push((bx, ry, bw, 40.0, hit));
            }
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
        _ => {}
    }
    let (_w, _st, _hits) = (w, st, hits);
    // the places a city's name found, each a row to press (General.qml's Repeater)
    // (the places found drop down under Location's box now: no rows of their own)
    if kind == "found" {
        let list: Vec<(String, Value)> = Vec::new();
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

#[cfg(test)]
mod specs_test {
    use super::*;
    /// the About card's names, as Linux and the BSDs give them, made short and plain
    #[test]
    fn spec_names_read_plainly() {
        assert_eq!(gpu_name("Advanced Micro Devices, Inc. [AMD/ATI] Navi 48 [Radeon RX 9070/9070 XT/9070 GRE]"), "AMD Radeon RX 9070/9070 XT/9070 GRE");
        assert_eq!(gpu_name("NVIDIA Corporation AD104 [GeForce RTX 4070]"), "NVIDIA GeForce RTX 4070");
        assert_eq!(gpu_name("Intel Corporation Raptor Lake-S GT1 [UHD Graphics 770]"), "Intel UHD Graphics 770");
        assert_eq!(gpu_name("Intel Corporation HD Graphics 620"), "Intel HD Graphics 620");
        assert_eq!(gpu_name("AMD Radeon RX 9070 XT"), "AMD Radeon RX 9070 XT");
        let mut i: std::collections::HashMap<String, String> = [("cpu", " AMD Ryzen 7 7800X3D 8-Core Processor"), ("mem", "16381542400"), ("host", "ASUS System Product Name"), ("board", "ASUSTeK COMPUTER INC. ROG STRIX X670E-A GAMING WIFI"), ("desk", "mango 0.19.13(release)"), ("gpu", "a [Radeon X]|")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        tidy_specs(&mut i, "mango");
        assert_eq!(i["cpu"], "AMD Ryzen 7 7800X3D");
        assert_eq!(i["mem"], "15.3 GiB");
        assert_eq!(i["host"], "ASUS ROG STRIX X670E-A GAMING WIFI");
        assert_eq!(i["desk"], "mango 0.19.13");
        assert_eq!(i["gpu"], "Radeon X");
        let mut i: std::collections::HashMap<String, String> = [("cpu", "Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz"), ("host", " "), ("board", " "), ("desk", "")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        tidy_specs(&mut i, "driftwm");
        assert_eq!(i["cpu"], "Intel Core i5-8250U");
        assert!(!i.contains_key("host"));
        assert_eq!(i["desk"], "DriftWM");
    }
}

#[cfg(test)]
mod checks_test {
    use super::still_news;
    /// (#926)
    #[test]
    fn an_older_check_ending_last_does_not_replace_a_newer_answer() {
        // (the bar's check, 1, is still running when the card's, 2, is started and answers)
        let mut shown = 0;
        assert!(still_news(&mut shown, 2, true));
        assert!(!still_news(&mut shown, 1, true), "the older answer is dropped");
        assert!(!still_news(&mut shown, 1, false), "and so is its failure");
        assert_eq!(shown, 2);
        // (in the order they were started: each is shown)
        let mut shown = 0;
        assert!(still_news(&mut shown, 1, true) && still_news(&mut shown, 2, true) && still_news(&mut shown, 2, true));
        // (a newer one that couldn't check says so, and an older one's real answer is still taken)
        let mut shown = 0;
        assert!(still_news(&mut shown, 2, false));
        assert!(still_news(&mut shown, 1, true));
        assert_eq!(shown, 1);
        // (every check has its own number, later ones higher)
        let (a, b) = (super::check_started(), super::check_started());
        assert!(b > a);
    }
}

#[cfg(test)]
mod changelog_test {
    /// the built-in changelog keeps only the newest versions (the one released and the 4 before)
    #[test]
    fn the_changelog_keeps_five_versions() {
        let n = parse_changelog(include_str!("../CHANGELOG.md")).len();
        assert!(n <= super::VERSIONS_KEPT + 1, "CHANGELOG.md has {n} versions: keep the newest {} (and an unreleased one)", super::VERSIONS_KEPT);
    }
    use super::*;
    /// the changelog built in reads as versions, newest first, each with its changes
    #[test]
    fn the_changelog_reads_as_versions_with_their_changes() {
        let v = parse_changelog("# Changelog\n\nwords\n\n## 1.2.0\n\n### New\n- One thing: **bold** and `code`\n  that goes on.\n- Another.\n\n## 1.1.0 (1 May 2026)\n### Fixed\n- A fix.\n");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].number.as_str(), v[0].date.as_str()), ("1.2.0", ""));
        assert_eq!(v[0].lines, vec![(true, "New".to_string()), (false, "One thing: bold and code that goes on.".to_string()), (false, "Another.".to_string())]);
        assert_eq!((v[1].number.as_str(), v[1].date.as_str()), ("1.1.0", "1 May 2026"));
        // (the real one: every version has a number and at least one change, none twice)
        let real = changelog();
        assert!(!real.is_empty());
        for r in real { assert!(r.number.chars().all(|c| c.is_ascii_digit() || c == '.') && r.lines.iter().any(|l| !l.0), "{}", r.number); }
        let mut seen = std::collections::HashSet::new();
        assert!(real.iter().all(|r| seen.insert(&r.number)));
    }
}

/// what the bar's power button can show: the power symbol, the system's logo, the window
/// manager's, Monolith's, then every logo there is (key, name)
pub fn power_choices() -> Vec<(&'static str, String)> {
    let wm = wm_key();
    let mut v: Vec<(&'static str, String)> = vec![("power", "Power symbol".into()), ("distro", "Your system".into()), ("wm", wm_name(wm).to_string()), ("monolith", "Monolith".into())];
    v.extend(crate::desk::LOGOS.iter().map(|l| (l.0, l.1.to_string())));
    v
}

/// one of them drawn, centred on (cx, cy), `size` across: a symbol, a logo letter or a picture
/// (in `col`, or the logo's own colours when `own`)
#[allow(clippy::too_many_arguments)]
pub fn power_mark(p: &mut Painter, pm: &mut PixmapMut, key: &str, cx: f32, cy: f32, size: f32, col: tiny_skia::Color, own: bool) {
    let svg = match key { "monolith" => Some("monolith"), "wm" => Some(wm_key()), _ => None };
    if let Some(k) = svg {
        let px = size.round().max(4.0) as u32;
        if let Some(pic) = logo_pic(k, px) {
            let pic = if own { pic } else { tinted(k, &pic, col) };
            crate::draw::blit_over(pm, &pic.as_ref(), (cx - px as f32 / 2.0).round() as i32, (cy - px as f32 / 2.0).round() as i32, None);
            return;
        }
    }
    let ch = match key {
        "power" => { let g = crate::glyphs::icon("power_settings_new").to_string(); let gw = p.width_k(&g, size * 0.9, 1); p.text_k(pm, &g, cx - gw / 2.0, cy, size * 0.9, col, 1); return; }
        "distro" | "auto" => crate::desk::distro_auto(),
        // (a window manager without a picture of its own: its letter from the logo font, if any)
        "wm" => crate::desk::LOGOS.iter().find(|l| l.0 == wm_key()).map_or_else(crate::desk::distro_auto, |l| l.2),
        k => crate::desk::LOGOS.iter().find(|l| l.0 == k).map_or_else(crate::desk::distro_auto, |l| l.2),
    };
    p.logos_ready(&[ch], size);
    let g = ch.to_string();
    let gw = p.width_k(&g, size, 4);
    p.text_k(pm, &g, cx - gw / 2.0, cy, size, col, 4);
}

/// a logo's picture in one colour: each pixel as solid as it's bright (its brightest the colour
/// whole), so a logo drawn in shades keeps them and a dark backing drops away (kept per colour)
fn tinted(key: &str, pic: &tiny_skia::Pixmap, col: tiny_skia::Color) -> std::rc::Rc<tiny_skia::Pixmap> {
    thread_local! { static T: std::cell::RefCell<std::collections::HashMap<(String, u32, [u8; 4]), std::rc::Rc<tiny_skia::Pixmap>>> = std::cell::RefCell::new(Default::default()); }
    fn rest() { T.with(|t| t.borrow_mut().clear()); }
    rests(rest);
    let c8 = col.to_color_u8();
    let ck = [c8.red(), c8.green(), c8.blue(), c8.alpha()];
    T.with(|t| t.borrow_mut().entry((key.to_string(), pic.width(), ck)).or_insert_with(|| {
        let mut out = pic.clone();
        let lum = |px: &tiny_skia::PremultipliedColorU8| { let a = px.alpha() as f32; if a == 0.0 { 0.0 } else { (0.2126 * px.blue() as f32 + 0.7152 * px.green() as f32 + 0.0722 * px.red() as f32) / a } };
        let most = pic.pixels().iter().map(lum).fold(0.0f32, f32::max).max(0.05);
        for (o, i) in out.pixels_mut().iter_mut().zip(pic.pixels()) {
            let a = (i.alpha() as f32 / 255.0) * (lum(i) / most).clamp(0.0, 1.0) * (ck[3] as f32 / 255.0);
            let pr = |v: u8| (v as f32 * a).round() as u8;
            *o = tiny_skia::PremultipliedColorU8::from_rgba(pr(ck[0]), pr(ck[1]), pr(ck[2]), (a * 255.0).round() as u8).unwrap_or(*o);
        }
        if c8.alpha() == 0 { out.fill(tiny_skia::Color::TRANSPARENT); }
        std::rc::Rc::new(out)
    }).clone())
}

/// the colour the power button is drawn in (Bar → Power button → Its colour), the first one's or
/// another's (`copy`: "power#2" is 2)
pub fn power_colour(p: &Painter, v: &serde_json::Value, copy: usize) -> (tiny_skia::Color, bool) {
    match crate::barpage::power_val(v, "powerColour", copy).as_str().unwrap_or("red") {
        "accent" => (p.colors.accent, false),
        "text" => (p.colors.m("on_surface", (230, 230, 230), 1.0), false),
        "own" => (p.colors.accent, true),
        // (one picked: its code, in the buffers' order)
        t if t.starts_with('#') => (crate::cpick::parse(t).map_or(p.colors.accent, |(r, g, b, _)| tiny_skia::Color::from_rgba(b, g, r, 1.0).unwrap_or(p.colors.accent)), false),
        _ => (p.colors.m("error", (255, 180, 171), 1.0), false),
    }
}

/// Settings → Bar → Power button: a tile for each look, the one picked lit
#[allow(clippy::too_many_arguments)]
fn power_looks(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, copy: usize) -> f32 {
    let (_, high, highest, text, _sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_box = p.colors.m("on_primary_container", (230, 230, 240), 1.0);
    let cur = crate::barpage::power_val(&st.v, "powerLook", copy).as_str().unwrap_or("power").to_string();
    let (col, own) = power_colour(p, &st.v, copy);
    let look_key = crate::prefs::intern(&crate::barpage::power_key("powerLook", copy));
    let all = power_choices();
    let cols = ((w + 8.0) / 104.0).floor().max(3.0) as usize;
    let cw = (w - (cols - 1) as f32 * 8.0) / cols as f32;
    let ch = 78.0;
    let mut picked = None;
    for (i, (key, name)) in all.iter().enumerate() {
        let (cx, cy) = (x + (i % cols) as f32 * (cw + 8.0), y + (i / cols) as f32 * (ch + 8.0));
        let on = cur == *key;
        let hit = Hit::Set(look_key, key);
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let t = crate::pick::tile("power look", i, on, hov);
            if on { picked = Some((cx, cy, cw, ch)); }
            t.draw(pm, (cx, cy, cw, ch), s, |pm| {
            crate::prefs::boxed(pm, cx, cy, cw, ch, 14.0, t.fill(high, highest, acc_box), 0.0, accent, s);
            // (the first four in the colour picked below, as the bar will show them)
            let tint = if i < 4 { col } else { crate::draw::lerp(accent, on_box, t.k) };
            power_mark(p, pm, key, (cx + cw / 2.0) * s, (cy + 30.0) * s, 28.0 * s, tint, own && i < 4);
            let label = p.fit(name, 10.5 * s, 0, (cw - 10.0) * s);
            let lw = p.width(&label, 10.5 * s);
            p.text_k(pm, &label, (cx + cw / 2.0) * s - lw / 2.0, (cy + 62.0) * s, 10.5 * s, crate::draw::lerp(text, on_box, t.k), 0);
            });
        }
        hits.push((cx, cy, cw, ch, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "power look", picked, (x, y), 14.0, 2.0, accent, s); }
    all.len().div_ceil(cols) as f32 * (ch + 8.0) - 8.0
}

/// Settings → Desktop mode (and Dock) → the start button's logo: a tile for each, the one picked lit
#[allow(clippy::too_many_arguments)]
fn start_logos(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let (_, high, highest, text, sub, accent) = tones(p);
    let acc_box = p.colors.m("primary_container", (60, 60, 80), 1.0);
    let on_box = p.colors.m("on_primary_container", (230, 230, 240), 1.0);
    let cur = st.v["desktop"]["startLogo"].as_str().unwrap_or("auto").to_string();
    let auto = crate::desk::distro_auto();
    let all: Vec<(&'static str, &'static str, char)> = std::iter::once(("auto", "Automatic", auto)).chain(crate::desk::LOGOS.iter().copied()).collect();
    if pm.is_some() { let cs: Vec<char> = all.iter().map(|a| a.2).collect(); p.logos_ready(&cs, 28.0 * s); }
    if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, "The start button's logo (on the taskbar and the dock). Hold or right-click the button to come here", (x + crate::prefrail::in_()) * s, (y + 11.0) * s, 11.0 * s, sub, 0); }
    let top = y + 24.0;
    let cols = ((w + 8.0) / 104.0).floor().max(3.0) as usize;
    let cw = (w - (cols - 1) as f32 * 8.0) / cols as f32;
    let ch = 78.0;
    let mut picked = None;
    for (i, (key, name, g)) in all.iter().enumerate() {
        let (cx, cy) = (x + (i % cols) as f32 * (cw + 8.0), top + (i / cols) as f32 * (ch + 8.0));
        let on = cur == *key;
        let hit = Hit::Set("desktop.startLogo", key);
        if let Some(pm) = pm.as_deref_mut() {
            let hov = st.hover.as_ref() == Some(&hit);
            let t = crate::pick::tile("start logo", i, on, hov);
            if on { picked = Some((cx, cy, cw, ch)); }
            t.draw(pm, (cx, cy, cw, ch), s, |pm| {
            crate::prefs::boxed(pm, cx, cy, cw, ch, 14.0, t.fill(high, highest, acc_box), 0.0, accent, s);
            let gs = g.to_string();
            let px = 28.0 * s;
            let gw = p.width_k(&gs, px, 4);
            p.text_k(pm, &gs, (cx + cw / 2.0) * s - gw / 2.0, (cy + 30.0) * s, px, crate::draw::lerp(accent, on_box, t.k), 4);
            let label = p.fit(name, 10.5 * s, 0, (cw - 10.0) * s);
            let lw = p.width(&label, 10.5 * s);
            p.text_k(pm, &label, (cx + cw / 2.0) * s - lw / 2.0, (cy + 62.0) * s, 10.5 * s, crate::draw::lerp(text, on_box, t.k), 0);
            });
        }
        hits.push((cx, cy, cw, ch, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "start logo", picked, (x, top), 14.0, 2.0, accent, s); }
    24.0 + all.len().div_ceil(cols) as f32 * (ch + 8.0) - 8.0
}

#[cfg(test)]
mod bind_pick_tests {
    use super::bind_pick_in;
    fn apps() -> Vec<(String, String, String)> {
        [("firefox", "Firefox", "browser web"), ("org.gnome.Nautilus", "Files", "folder manager"), ("kitty", "kitty", "terminal"), ("foot", "Foot", "terminal"), ("code", "Visual Studio Code", "editor")]
            .iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect()
    }
    #[test]
    fn enter_picks_the_app_it_names() {
        let a = apps();
        assert_eq!(bind_pick_in("firefox", &a).as_deref(), Some("firefox"));
        assert_eq!(bind_pick_in("  FILES ", &a).as_deref(), Some("org.gnome.Nautilus"));
        // (the only one the list shows)
        assert_eq!(bind_pick_in("fire", &a).as_deref(), Some("firefox"));
        assert_eq!(bind_pick_in("studio", &a).as_deref(), Some("code"));
        // (two shown: none picked, it's run as typed)
        assert_eq!(bind_pick_in("terminal", &a), None);
        // (a command with its words, or nothing like an app)
        assert_eq!(bind_pick_in("kitty -e htop", &a), None);
        assert_eq!(bind_pick_in("notify-send hi", &a), None);
        assert_eq!(bind_pick_in("zzz", &a), None);
        assert_eq!(bind_pick_in("", &a), None);
        // (a whole name with a space in it is still that app)
        assert_eq!(bind_pick_in("visual studio code", &a).as_deref(), Some("code"));
    }
}

#[cfg(test)]
mod style_card_tests {
    // (every style and every set of colours can be picked, each once; the ones of a family share a card)
    #[test]
    fn every_look_has_its_place() {
        let list = crate::makepal::styles(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell"));
        assert!(list.len() > 10);
        for (cur, set) in [("material", "hud"), ("aqua", "hud"), ("cyberpunk", "yellow")] {
            let cards = super::style_groups(&list, cur, set);
            assert_eq!(cards.iter().filter(|c| c.on).count(), 1, "{cur}");
            assert_eq!(cards.iter().flat_map(|c| &c.pieces).filter(|p| p.on).count(), (cur != "material") as usize, "{cur}");
            let mut picks: Vec<String> = cards.iter().flat_map(|c| if c.pieces.is_empty() { vec![c.id.clone()] } else { c.pieces.iter().map(|p| p.pick.split(':').next().unwrap().to_string()).collect() }).collect();
            picks.dedup();
            assert_eq!(picks.len(), list.len());
            assert!(cards.iter().all(|c| !c.name.is_empty() && !c.desc.is_empty() && c.pieces.iter().all(|p| !p.name.is_empty() && p.colours["base"].is_string())));
        }
    }
    // (the three Aeros on one card, each in its own colours)
    #[test]
    fn the_aeros_share_a_card() {
        let list = crate::makepal::styles(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell"));
        let cards = super::style_groups(&list, "darkaero", "hud");
        let card = cards.iter().find(|c| c.id == "aero").unwrap();
        assert_eq!(card.pieces.iter().map(|q| (q.pick.as_str(), q.on)).collect::<Vec<_>>(), [("aero", false), ("aqua", false), ("darkaero", true)]);
        let mut p = crate::draw::Painter::new();
        let mut pm = tiny_skia::Pixmap::new(720, 260).unwrap();
        for (i, q) in card.pieces.iter().enumerate() { super::style_piece(&mut p, &mut pm.as_mut(), q, i, 3, (10.0, 10.0, 340.0, 110.0), 12.0, 2.0, 1.0, 0.0); }
        // (light, light, black)
        let at = |x: u32| { let q = pm.pixel(x, 40).unwrap(); q.red() as u32 + q.green() as u32 + q.blue() as u32 };
        assert!(at(100) > 450 && at(360) > 450 && at(600) < 90, "{} {} {}", at(100), at(360), at(600));
        if let Ok(d) = std::env::var("AERO_PNG") { let mut pm = pm.clone(); for q in pm.data_mut().chunks_exact_mut(4) { q.swap(0, 2); } pm.save_png(format!("{d}/style-card.png")).unwrap(); }
    }
    // (the slashed pieces fill the card, side by side, none over another)
    #[test]
    fn pieces_lie_side_by_side() {
        for n in [2, 3] { for i in 0..n - 1 {
            let (a, b) = (super::piece_shape(i, n, 240.0, 80.0, 6.0, 24.0), super::piece_shape(i + 1, n, 240.0, 80.0, 6.0, 24.0));
            assert!((b[0].0 - a[1].0 - 6.0).abs() < 0.01 && (b[3].0 - a[2].0 - 6.0).abs() < 0.01);
        } }
    }
}
