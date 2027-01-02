//! What a shared theme carries, worked out from the tables Settings itself is made of (prefs_data.rs,
//! prefs.rs, wspec.rs, desk.rs, the colour themes): community.json is written from here, the site
//! has a copy of it. Only built for tests:
//!   MONOLITH_WRITE_CATALOG=1 cargo test catalogue_file_is_current
//! writes it again. `every_appearance_setting_is_decided` fails when a setting is neither in the
//! list nor on the list of what stays home (HOME): a new setting has to be put in one of the two.
use super::*;
use crate::prefs::{Ctl, Lit};
use serde_json::{json, Map, Value};

/// what stays home, always: a key, or a group with everything in it ("capture."). Commands, paths,
/// places, names, accounts, texts, screen names, keys, apps, network, lock and idle, how things
/// behave (not how they look), and what the shell keeps for itself
const HOME: &[&str] = &[
    // (this PC and who uses it)
    "about.", "appicon:", "icons.apps", "apps.", "audio.", "audioprof.", "awake.", "binds.", "calendar.holidays", "clicker.", "clip.", "clips.", "daily.", "defapp:", "device.", "displays.", "eq.", "experimental.", "fastfetch.", "gaming.", "hud.", "pad.", "pad-add", "pad-key", "pad:",
    "general.", "github.", "idle.", "input.", "internet.", "kb:", "launches", "lyrics.files", "lyrics.online", "lyrics.translate", "lyrics.translateTo", "media.", "network.", "nightlight.",
    "notes", "phone.", "profile", "settings.", "software", "status.", "updates.", "weather.", "wellbeing.", "welcome", "hypr.", "niri-", "niri:", "wpctl:", "quick:", "weather:", "wscount:",
    // (what the desktop does, not how it looks)
    "board.", "capture.", "quick.", "sounds.", "sysmon.", "scr", "desk:", "desk.", "lock:", "bind", "menu", "modpreview", "ws:",
    "alttab.hyprDelay", "alttab.hyprShow",
    "bar.battery.low", "bar.clock.hour12", "bar.hiddenScreens", "bar.sound.menu", "bar.sound.scroll", "bar.mic.scroll", "bar.sound.step", "bar.tray.apps", "bar.tray.showIdle", "bar.ws.scroll", "bar.wsBeforeChristmas",
    "bar.style.reset", "bar.modules.reset", "bar.notif.hideEmpty", "bar.bt.hideOff", "bar.net.dropdown",
    "desktop.enabled", "desktop.carpet.enabled", "desktop.doubleClickMs", "desktop.floating", "desktop.icons.enabled", "desktop.icons.home", "desktop.icons.trash", "desktop.icons.items", "desktop.menu", "desktop.newWindows",
    "desktop.noBar", "desktop.sizes", "desktop.snap", "desktop.titlebars", "desktop.was",
    "dock.apps", "dock.badgesOff", "dock.edit", "dock.hiddenScreens", "dock.hideDelay", "dock.maxApps", "dock.onTop", "dock.ownScreen", "dock.pinned", "dock.playerApp", "dock.running", "dock.runningScope",
    "lock.finger", "lock.media", "lock.designWidgets", "lock.designSize", "lock.designAcross", "lock.designDown", "lock.part", "lock.place", "lock.designItems", "lock.now", "lock.passwordScreen", "lock.passwordAt", "lock.perScreen", "lock.preview", "lock.actions",
    "health.", "switch.",
    // (how this computer starts: put in place with root's password, never by a theme)
    "boot.", "boot:",
    "login:", "login.part", "login.autoenter", "login.clearpicture", "login.pickpicture", "login.picture", "login.greeting", "login.face", "login.power", "login.powerSleep", "login.powerRestart", "login.powerOff", "login.name", "login.rest", "login.font", "login.session", "login.sessionName",
    "menus.clickAway", "menus.settingsLook", "menus.hubLook", "menus.hubList", "menus.hubTurn", "menus.hubSong", "menus.hubChip", "menus.hubPillars", "menus.hubWaves", "menus.settingsAs", "menus.size", "menus.islandBack", "menus.desertSky", "menus.forestSky", "menus.islandSolid", "menus.islandBlur", "menus.lookBack", "menus.lookSolid", "menus.lookBlur", "menus.edgeDelay", "menus.edgeHideDelay", "menus.edgeHover", "menus.edgeHoverDesk", "menus.scrollSpeed",
    "notifications.dnd", "notifications.fullscreen", "notifications.fullscreenSound", "notifications.presenting", "notifications.sound", "notifications.soundFile", "notifications.soundStyle",
    "notifications.soundVolume", "notifications.timeout", "notifications.tone", "notifications.muted", "notifications.group", "notifications.preview",
    "osd.enabled", "osd.show",
    "search.look", "search.counts", "search.ring", "search.terminal", "search.emojiPaste", "search.clipWords", "search.ranking", "search.favorites", "search.hidden", "search.engine",
    "sidebar.edit",
    // (your terminal's own config is behind these)
    "terminal.",
    // (how someone needs to see and hear their screen is theirs, whatever the theme)
    "theme.a11y.", "theme.still", "theme.auto", "theme.autoMode", "theme.modeBefore", "theme.autoWhen", "theme.autoLight", "theme.autoDark", "theme.appsFollow", "theme.blurOverFullscreen", "theme.aero.fps",
    // (the picture goes as a picture, never as a path; when it changes and what it costs is yours)
    "wallpaper.browsePreview", "wallpaper.dir", "wallpaper.engineTab", "wallpaper.favourites", "wallpaper.jpg", "wallpaper.liveBattery", "wallpaper.liveEach", "wallpaper.liveFps", "wallpaper.livePause", "wallpaper.livePauseWhen",
    "wallpaper.liveQuality", "wallpaper.liveSound", "wallpaper.liveSpeed", "wallpaper.liveVolume", "wallpaper.logo", "wallpaper.next", "wallpaper.online", "wallpaper.path", "wallpaper.pick", "wallpaper.pickerPos",
    "wallpaper.playlist", "wallpaper.screens", "wallpaper.tab", "wallpaper.view", "wallpaper.wh", "wallpaper.workshop",
    "widgets.github", "widgets.make", "widgets.import", "widgets.desktop", "widgets.lock", "widgets.pickimage", "widgets.clearimage", "widgets.imagePath", "widgets.gridSize", "widgets.addStyle", "widgets.followStyle", "widgets.snap", "widgets.distances",
    "cava.eq", "cava.method", "cava.source", "cava.framerate", "cava.sleepTimer", "cava.channels", "cava.monoOption",
    // (words the source uses for something else)
    "bar.powerColourX", "windows.changed",
    // (which apps you have)
    "windows.appOpacity", "winapp:", "winop:", "windows.apps", "windows.appsFollow", "ownapp:", "hotspot.name", "updates.snapshot", "snap", "lights.on", "lights.deep", "lights.brightness", "lights.skip", "light:", "keysounds.on", "keysounds.pack", "keysounds.folder", "keysounds.volume", "keysounds.up", "keysounds.full", "hotspot.band", "notifications.battery.on", "notifications.battery.own", "notifications.battery.other", "ownapp.", "apprule:", "apprule.",
];

/// the window manager's own look: Settings' rows for it (written there, not in next.json) and the
/// keys they travel under ("look.", winlook.rs reads and writes them on every compositor)
const WINDOW_ROWS: &[(&str, &str)] = &[
    ("niri:layout|gaps", "look.gaps"), ("niri-onoff:layout/border", "look.border"), ("niri:layout/border|width", "look.borderWidth"),
    ("niri:window-rule|geometry-corner-radius", "look.corners"), ("niri-on:layout/focus-ring", "look.focusRing"), ("niri:cursor|xcursor-size", "look.cursorSize"),
    ("niri-off:animations", "look.animations"), ("niri-speed:animations", "look.animSpeed"), ("anim:preset", "look.animSet"),
    ("border:active:mode", "look.active"), ("border:active:angle", "look.active"), ("border:active:solid", "look.active"),
    ("border:inactive:mode", "look.inactive"), ("border:inactive:angle", "look.inactive"), ("border:inactive:solid", "look.inactive"),
];
/// rows that show a setting kept under another key
const ALIAS: &[(&str, &str)] = &[("bar:radiuspx", "bar.radius"), ("dock:radiuspx", "dock.radius"), ("menu:anim", "theme.menuAnim"), ("lock:perScreen", "lock.items"), ("look:themefilter", "theme.palette"),
    ("look:icons", "look.icons"), ("look:cursors", "look.cursor"), ("look:cursor", "look.cursor")];

fn at_home(key: &str) -> bool {
    HOME.iter().any(|h| key == *h || key.strip_prefix(h).is_some_and(|r| h.ends_with(['.', ':', '-']) || r.starts_with(['.', ':']) || (*h == "menu" && !key.starts_with("menus.")) || matches!(*h, "scr" | "bind" | "modpreview" | "launches" | "software" | "welcome" | "notes" | "wallpaper.wh" | "wallpaper.playlist" | "wallpaper.online")))
}

fn lits(l: &[(Lit, &str)]) -> Value {
    let v: Vec<Value> = l.iter().map(|x| x.0.json()).collect();
    if v.iter().all(Value::is_string) { Value::Array(v) } else { json!({ "one": v }) }
}

/// what a row of Settings lets in
fn rule_of(c: &Ctl) -> Option<Value> {
    let n = |x: f64| { let x = (x * 1e6).round() / 1e6; if x.fract() == 0.0 { json!(x as i64) } else { json!(x) } };
    Some(match c {
        Ctl::Toggle => json!(true),
        Ctl::Number { from, to, scale, .. } => json!([n(from * scale), n(to * scale)]),
        Ctl::Choice(l) => lits(l),
        _ => return None,
    })
}

/// two rows (or two kinds of widget) for one setting: what either lets in
fn both(a: Value, b: Value) -> Value {
    if a == b { return a; }
    let range = |v: &Value| (v[0].is_number() && v[1].is_number()).then(|| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap()));
    if let (Some(x), Some(y)) = (range(&a), range(&b)) {
        return json!([if x.0 <= y.0 { a[0].clone() } else { b[0].clone() }, if x.1 >= y.1 { a[1].clone() } else { b[1].clone() }]);
    }
    let words = |v: &Value| v.as_array().filter(|l| l.iter().all(Value::is_string)).cloned();
    if let (Some(mut x), Some(y)) = (words(&a), words(&b)) { for w in y { if !x.contains(&w) { x.push(w); } } return Value::Array(x); }
    if let (Some(x), Some(y)) = (a["one"].as_array(), b["one"].as_array()) {
        let mut x = x.clone();
        for w in y { if !x.contains(w) { x.push(w.clone()); } }
        return json!({ "one": x });
    }
    if let (Some(x), Some(y)) = (a["colors"].as_array(), b["colors"].as_array()) {
        let mut x = x.clone();
        for w in y { if !x.contains(w) { x.push(w.clone()); } }
        return json!({ "colors": x });
    }
    assert!(a.get("any").is_some() || b.get("any").is_some() || both_sorts(&a) != both_sorts(&b), "two rules that can't be put together: {a} {b}");
    let mut l = a["any"].as_array().cloned().unwrap_or_else(|| vec![a.clone()]);
    for r in b["any"].as_array().cloned().unwrap_or_else(|| vec![b.clone()]) {
        // (of the same sort as one that's there: made wider)
        match l.iter().position(|x| both_sorts(x) == both_sorts(&r)) { Some(i) => { let x = l.remove(i); l.insert(i, both(x, r)); } None => l.push(r) }
    }
    json!({ "any": l })
}
fn both_sorts(v: &Value) -> u8 { if v.is_boolean() { 0 } else if v[0].is_number() { 1 } else if v[0].is_string() { 2 } else if v["one"].is_array() { 3 } else if v["colors"].is_array() { 4 } else { 5 } }

fn colour() -> Value { json!({ "colors": crate::wspec::COLOURS.iter().map(|c| c.0).collect::<Vec<_>>() }) }

/// a widget that may go to others. (Your own widget and the Terminal stay home: they run commands)
fn at_large(kind: &str) -> bool { kind != crate::wcustom::KIND && kind != crate::wterm::KIND }

/// a widget's own settings, over every kind, look and choice there is (some only show with others set)
fn widget_opts() -> (Map<String, Value>, Map<String, Value>) {
    use crate::wspec::{options_for, Ctl as W, KINDS};
    let mut opts: Map<String, Value> = Map::new();
    let mut shared: Map<String, Value> = Map::new();
    // (your own widget stays home: a piece of it can start apps and commands)
    for k in KINDS.iter().filter(|k| at_large(k.id)) { for f in k.faces {
        let mut seen: Vec<String> = Vec::new();
        let mut todo = vec![json!({}), json!({ "shadow": "soft" })];
        while let Some(o) = todo.pop() {
            for op in options_for(k.id, f.id, &o) {
                // (lyrics translated: a request to somebody's server, and into your language)
                if op.key.starts_with("lyricsTranslate") { continue; }
                let rule = match &op.ctl {
                    W::Toggle(_) => json!(true),
                    W::Slider { from, to, .. } => json!([from, to]),
                    W::Dropdown(_, l) | W::Choice(_, l) => {
                        let mut v: Vec<Value> = l.iter().map(|x| json!(x.0)).collect();
                        // (a number picked from a list is kept as one)
                        let nums: Vec<Value> = l.iter().filter_map(|x| x.0.parse::<f64>().ok()).map(|n| if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }).collect();
                        if nums.is_empty() { json!(v) } else { v.extend(nums); json!({ "one": v }) }
                    }
                    W::Colour => colour(),
                    W::Font => json!({ "family": true }),
                    // (words, a file, the apps picked: they stay home)
                    W::Text(_) | W::File | W::Apps | W::App | W::Icon | W::Go(_) | W::Header => continue,
                };
                let (into, key) = match op.key.strip_prefix("store:") { Some(s) => (&mut shared, s.to_string()), None => (&mut opts, op.key.clone()) };
                let old = into.remove(&key);
                into.insert(key, match old { Some(x) => both(x, rule), None => rule });
                // (each choice looked behind once)
                if let W::Dropdown(_, l) | W::Choice(_, l) = &op.ctl { for (v, _) in l {
                    let id = format!("{}={v}", op.key);
                    if !op.key.starts_with("store:") && !seen.contains(&id) { seen.push(id); let mut n = o.clone(); n[&op.key] = json!(v); todo.push(n); }
                } }
            }
        }
    } }
    (opts, shared)
}

fn shell() -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shell") }

/// every colour theme's name, as Settings lists them
fn palettes() -> Vec<String> {
    let mut l: Vec<String> = std::fs::read_dir(shell().join("themes")).unwrap().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from)).collect();
    l.sort();
    l
}

/// the whole list, as community.json has it
pub fn catalogue() -> Value {
    let mut m: Map<String, Value> = Map::new();
    let put = |m: &mut Map<String, Value>, k: &str, r: Value| { let old = m.remove(k); m.insert(k.to_string(), match old { Some(x) => both(x, r), None => r }); };
    for r in crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM) {
        if let Some((_, k)) = WINDOW_ROWS.iter().find(|w| w.0 == r.key) {
            if !matches!(*k, "look.active" | "look.inactive" | "look.corners" | "look.animSet") { if let Some(x) = rule_of(&r.ctl) { put(&mut m, k, x); } }
            continue;
        }
        if r.key.is_empty() || !r.key.contains('.') || r.key.contains(':') || at_home(r.key) { continue; }
        if let Some(x) = rule_of(&r.ctl) { put(&mut m, r.key, x); }
    }
    let family = json!({ "family": true });
    let hex = json!({ "colors": [""] });
    let words = |l: &[&str]| json!(l);
    // ── kept another way than a row says ──
    let mut own: Vec<(&str, Value)> = vec![
        ("theme.style", Value::Array(crate::makepal::styles(&shell()).iter().filter_map(|s| s["id"].as_str().map(|x| json!(x))).collect())),
        ("theme.palette", Value::Array(["", "style", "wallpaper"].iter().map(|x| x.to_string()).chain(palettes()).map(Value::String).collect())),
        ("theme.paletteFlip", Value::Array(["", "style", "wallpaper"].iter().map(|x| x.to_string()).chain(palettes()).map(Value::String).collect())),
        // (the colours changed by hand, of the theme it's on: Settings → Edit colours)
        ("theme.overrides", json!({ "map": { "map": { "colors": [] }, "key": "role", "max": 80 }, "key": "name", "max": 4 })),
        ("theme.adjust", json!({ "map": { "hue": [-180, 360], "saturation": [-100, 100], "brightness": [-100, 100], "contrast": [-100, 100] }, "key": "name", "max": 4 })),
        ("theme.font", family.clone()),
        ("theme.menuAnim", words(&["zoom", "pop", "slide", "drop", "fade", "unfold", "dynamic"])),
        ("theme.lava.custom", json!({ "swatches": 8 })),
        ("theme.goodbyeInkHex", hex.clone()),
        ("bar.radius", json!({ "any": [[-1, 60], true] })),
        ("dock.radius", json!({ "any": [[-1, 80], true] })),
        ("dock.iconTint", json!({ "any": [true, { "colors": [""] }] })),
        ("icons.colour", json!({ "colors": ["text", "accent"] })),
        ("dock.badgeColour", json!({ "any": [true, { "colors": [""] }] })),
        ("dock.colour", json!({ "any": [true, { "colors": [""] }] })),
        ("theme.cyber.colours", words(&["hud", "yellow", "edgerunners"])),
        ("dock.outlineColour", json!({ "any": [true, { "colors": [""] }] })),
        ("dock.margin", json!([0, 200])),
        ("bar.height", json!([24, 96])),
        ("bar.style", words(&["solid", "island", "frame", "floating", "fill", "modular"])),
        ("bar.shape", words(&["island", "full"])),
        ("bar.look", words(&["solid", "glass"])),
        ("bar.clock.theme", words(&["digital", "pill", "segment", "flip", "dots", "analog", "words", "binary"])),
        ("bar.workspaces", words(&["pills", "dots", "lines", "rings", "squares", "numbers", "numberPills", "bubbles", "stars", "stockings"])),
        ("bar.ws.labels", words(&["numbers", "letters", "small", "roman"])), ("bar.ws.font", family.clone()), ("bar.ws.ownRound", json!(true)), ("bar.ws.round", json!([0, 100])),
        ("bar.ws.dividers", json!(true)), ("bar.ws.hideEmpty", json!(true)), ("bar.ws.gap", json!([-1, 16])),
        ("bar.stats", json!({ "any": [{ "list": ["cpu", "mem", "temp", "gpu", "vram", "gtemp"], "max": 6 }, { "icons": true, "gap": [0, 20] }] })),
        ("bar.media.text", words(&["title", "artist", "both", "none"])), ("bar.media.look", words(&["classic", "segments", "record"])), ("bar.media.maxWidth", json!([60, 600])), ("bar.media.art", json!(true)), ("bar.media.round", json!(true)),
        ("bar.cat.kind", words(&["mouse", "keyboard", "4k", "7k", "own"])), ("bar.cat.fur", words(&["white", "black", "ginger", "grey", "accent", "text"])), ("bar.cat.front", words(&["keyboard", "drums", "none"])), ("bar.cat.sleeps", json!(true)),
        ("bar.sound.sign", json!(true)), ("bar.sound.ring", json!(true)), ("bar.mic.ring", json!(true)), ("bar.mic.number", json!(true)), ("bar.mic.sign", json!(true)),
        ("bar.weather.icon", json!(true)), ("bar.weather.feels", json!(true)), ("bar.weather.unit", json!(true)), ("bar.weather.desc", json!(true)),
        ("bar.title.text", words(&["title", "app", "both"])), ("bar.title.icon", words(&["generic", "app", "none"])), ("bar.title.maxWidth", json!([60, 800])),
        ("notifications.ring", json!(true)), ("bar.notif.count", json!(true)), ("bar.net.name", json!(true)), ("bar.net.speed", json!(true)),
        ("bar.battery.look", words(&["icon", "cell", "ring", "text"])), ("bar.battery.percent", json!(true)), ("bar.battery.pctPlace", words(&["beside", "inside"])),
        ("bar.kb.icon", json!(true)), ("bar.kb.full", json!(true)), ("bar.bt.count", json!(true)), ("bar.tray.size", json!([10, 40])), ("bar.tray.gap", json!([0, 16])),
        ("bar.modules", json!({ "zones": ZONES, "names": mods() })),
        ("dock.modules", json!({ "zones": ["before", "after"], "names": mods() })),
        ("bar.freeAt", json!({ "map": [0, 1], "key": "module", "max": 48 })),
        // (the mini bars; which screen one is on goes as its number, `on`, never its name)
        ("bar.minis", json!({ "each": { "place": ["top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"], "modules": { "list": mods(), "max": 16 },
            "show": ["bar", "always", "dodge", "edge"], "scale": [0.6, 1.6], "offSide": [0, 400], "offEdge": [0, 400], "clear": true, "on": [0, 7] }, "max": 16 })),
        ("desktop.startLogo", Value::Array(std::iter::once("auto").chain(crate::desk::LOGOS.iter().map(|l| l.0)).map(|x| json!(x)).collect())),
        ("sidebar.parts", json!({ "list": crate::sidepanel::Part::ALL.iter().flat_map(|p| [p.id().to_string(), format!("-{}", p.id())]).collect::<Vec<_>>(), "max": 24 })),
        ("lyrics.look", words(&["mask", "list"])), ("calendar.look", words(&["orbit", "grid"])),
        ("animations.workspaceSwitch.style", Value::Array(["slidevert", "slide", "slidefadevert", "fade", "fx", "off"].iter().copied().chain(crate::wsfx::EFFECTS.iter().map(|e| e.0)).map(|x| json!(x)).collect())),
        ("menus.position", Value::Array(crate::pages::FLOAT_PLACES.iter().map(|p| json!(p.0)).chain([json!("top")]).collect())),
        ("menus.barPlace", words(PLACES)),
        ("menus.positions", json!({ "map": Value::Array(crate::pages::FLOAT_PLACES.iter().map(|p| json!(p.0)).chain(["", "top", "bar-start", "bar-center", "bar-end"].map(|x| json!(x))).collect()), "key": "role", "max": 32 })),
        ("menus.barPlaces", json!({ "map": PLACES.iter().copied().chain(["same", ""]).collect::<Vec<_>>(), "key": "role", "max": 32 })),
        ("menus.edgeAt", json!({ "map": [0, 1], "key": "role", "max": 32 })), ("menus.edgeLen", json!({ "map": [0.05, 1], "key": "role", "max": 32 })),
        ("menus.moved", json!({ "map": { "x": [-4000, 4000], "y": [-4000, 4000] }, "key": "role", "max": 32 })),
        // (the login screen's own picture is a file: it stays home, the words picked instead of it go)
        ("login.design", words(&["plain", "orbit", "split", "poster", "card", "terminal", "everyone", "whereto", "monolith", "panels", "ticket", "plan", "slab", "dunes"])), ("login.background", words(&["wallpaper", "mono", "colours", "black"])), ("login.accent", hex.clone()),
        ("login.dunes", words(&["clock", "monolith"])), ("lock.dunes", words(&["clock", "monolith"])),
        ("lock.password", json!({ "x": [0, 1], "y": [0, 1] })),
        // (the lock screen's design: its word; what's switched off in it and where it sits stay yours)
        ("lock.design", Value::Array(crate::lockdesign::DESIGNS.iter().map(|d| json!(d.0)).collect())),
        // ── the window manager's (winlook.rs) ──
        ("look.version", json!({ "one": [2] })),
        ("look.screens", json!({ "each": { "w": [200, 16384], "h": [200, 16384] }, "max": 8 })),
        ("look.gapsOuter", json!([0, 200])), ("look.borderWidth", json!([0, 50])),
        ("look.corners", json!({ "any": [["theme"], [0, 100]] })),
        ("look.active", json!({ "a": { "colors": [] }, "b": { "colors": [""] }, "angle": [0, 360] })), ("look.inactive", json!({ "a": { "colors": [] }, "b": { "colors": [""] }, "angle": [0, 360] })),
        ("look.animSet", words(&["monolith", "snappy", "smooth", "bouncy", "niri"])),
        ("look.cursor", family.clone()), ("look.icons", family.clone()), ("look.desktopMode", json!(true)), ("look.still", json!(true)),
        // (each screen its own lock screen: where the password box is on each)
        ("look.passwordAt", json!({ "each": { "x": [0, 1], "y": [0, 1], "on": [0, 7] }, "max": 8 })),
    ];
    // (how windows and panels move; a curve typed in by hand stays home)
    for g in crate::winmove::GROUPS {
        let k = |f: &str| -> &'static str { crate::prefs::intern(&format!("animations.moves.{}.{f}", g.id)) };
        own.push((k("style"), Value::Array(crate::winmove::STYLES.iter().map(|x| json!(x)).collect())));
        own.push((k("curve"), Value::Array(crate::curves::CURVES.iter().map(|c| json!(c.id)).collect())));
        own.push((k("side"), json!(["", "top", "bottom", "left", "right"])));
        own.push((k("from"), json!([0, 100])));
        own.push((k("ms"), json!([10, 30000])));
    }
    for n in 1..=9 {
        let k = |f: &str| -> &'static str { crate::prefs::intern(&crate::barpage::power_key(f, n)) };
        own.push((k("powerLook"), Value::Array(crate::desk::LOGOS.iter().map(|l| l.0).chain(["power", "distro", "wm", "monolith"]).map(|x| json!(x)).collect())));
        own.push((k("powerColour"), json!({ "colors": ["red", "accent", "text", "own"] })));
        own.push((k("powerSize"), json!([12, 32])));
    }
    for (k, r) in own { m.insert(k.to_string(), r); }
    // ── the widgets, on the desktop and the lock screen ──
    let (opts, shared) = widget_opts();
    for (k, r) in shared { if !at_home(&k) { m.insert(k, r); } }
    let old = |o: &mut Map<String, Value>| for (k, r) in WAS_OPTS() { let was = o.remove(k); o.insert(k.to_string(), match was { Some(x) => both(x, r), None => r }); };
    let mut opts = opts;
    old(&mut opts);
    let kinds: Vec<&str> = crate::wspec::KINDS.iter().map(|k| k.id).filter(|k| at_large(k)).collect();
    let mut faces: Vec<&str> = vec![""];
    for k in crate::wspec::KINDS.iter().filter(|k| at_large(k.id)) { for f in k.faces { if !faces.contains(&f.id) { faces.push(f.id); } } }
    let item = |kinds: Vec<&str>| json!({ "items": { "x": [0, 1], "y": [0, 1], "w": [1, 8192], "h": [1, 8192], "dh": [0, 16384], "on": [0, 7], "type": kinds, "face": faces, "opts": opts } });
    m.insert("widgets.items".into(), item(kinds.iter().copied().filter(|k| crate::widgets::on_desktop(k)).collect()));
    m.insert("lock.items".into(), item(kinds.iter().copied().filter(|k| crate::widgets::on_lock(k)).collect()));
    // ── in themes made before 8.1.0: still read, never written ──
    m.insert("theme.shadow".into(), json!({ "old": true }));
    m.insert("widgets.hidden".into(), json!({ "old": true }));
    // (none let in less than it did: a theme published before has to go on coming in)
    for (k, r) in WAS() { let x = m.remove(k).unwrap(); m.insert(k.to_string(), both(x, r)); }
    let mut keys: Vec<String> = m.keys().cloned().collect();
    keys.sort();
    Value::Object(keys.into_iter().map(|k| { let v = m[&k].clone(); (k, v) }).collect())
}

const ZONES: [&str; 8] = ["outLeft", "left", "leftMid", "center", "midRight", "right", "outRight", "free"];
const PLACES: &[&str] = &["off", "start", "center", "end", "left", "right", "bottom"];
fn mods() -> Vec<&'static str> {
    let mut l: Vec<&'static str> = crate::barpage::MODS.iter().map(|m| m.0).collect();
    // (names old themes had: the bar leaves out the ones it doesn't know)
    for x in ["brightness", "cpu", "ram", "disk", "temp", "launcher", "settings", "calendar", "volume", "spacer"] { if !l.contains(&x) { l.push(x); } }
    l
}

/// the ranges before 8.1.0 where they were wider than Settings' own
#[allow(non_snake_case)]
fn WAS() -> Vec<(&'static str, Value)> {
    vec![("theme.radius", json!([0, 40])), ("bar.height", json!([24, 80])), ("dock.size", json!([24, 96])), ("dock.spacing", json!([0, 32])), ("dock.radius", json!([0, 48])), ("bar.frameWidth", json!([0, 40])),
        ("bar.position", json!(["top", "bottom", "left", "right"])), ("dock.position", json!(["top", "bottom", "left", "right"]))]
}
#[allow(non_snake_case)]
fn WAS_OPTS() -> Vec<(&'static str, Value)> {
    let was: Value = serde_json::from_str(include_str!("community_was.json")).unwrap();
    was.as_object().unwrap().iter().map(|(k, v)| (crate::prefs::intern(k), v.clone())).collect()
}

/// every setting's name in the source: a text like "bar.opacity" with a group of the settings in front
fn named_in_source() -> Vec<String> {
    let groups: Vec<&str> = "alttab animations apps audio bar board calendar capture cava dock experimental fastfetch gaming general idle input internet launches lock login lyrics media menus nightlight notifications osd phone profile quick search settings sidebar software sounds status sysmon theme updates wallpaper weather wellbeing widgets windows desktop".split(' ').collect();
    let mut out: Vec<String> = Vec::new();
    for f in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap().flatten() {
        let p = f.path();
        if p.extension().and_then(|e| e.to_str()) != Some("rs") || p.file_name().is_some_and(|n| n == "community_rules.rs") { continue; }
        for t in std::fs::read_to_string(p).unwrap().split('"') {
            let t = t.strip_prefix("store:").or_else(|| t.strip_prefix("colour:")).unwrap_or(t).trim_end_matches(['.', '{', '}']);
            let mut parts = t.split('.');
            if !parts.next().is_some_and(|g| groups.contains(&g)) || !t.contains('.') { continue; }
            if !t.split('.').all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) { continue; }
            if t.rsplit('.').next().is_some_and(|e| ["rs", "json", "py", "sh", "toml", "kdl", "png", "jpg", "svg", "txt", "conf", "mp4", "gif", "css", "ini", "reset", "js", "ipc", "desktop", "user"].contains(&e)) { continue; }
            if !out.iter().any(|o| o == t) { out.push(t.to_string()); }
        }
    }
    out.sort();
    out
}

#[test]
fn every_appearance_setting_is_decided() {
    let c = catalogue();
    let list = c.as_object().unwrap();
    // (in the list, or part of one there, or a group with some in it)
    let carried = |k: &str| list.keys().any(|x| x == k || k.strip_prefix(x.as_str()).is_some_and(|r| r.starts_with('.')) || x.strip_prefix(k).is_some_and(|r| r.starts_with('.')));
    let mut open: Vec<String> = Vec::new();
    for r in crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM) {
        if r.key.is_empty() || matches!(r.ctl, Ctl::Button { .. } | Ctl::Buttons(_) | Ctl::Head) { continue; }
        let k = ALIAS.iter().chain(WINDOW_ROWS).find(|a| a.0 == r.key).map_or(r.key, |a| a.1);
        if !carried(k) && !at_home(k) { open.push(format!("{} ({})", r.key, r.title)); }
    }
    for k in named_in_source() { if !carried(&k) && !at_home(&k) { open.push(k); } }
    open.sort(); open.dedup();
    assert!(open.is_empty(), "\nSettings a shared theme doesn't know about. How something looks: into community_rules.rs' catalogue(); anything else: onto its HOME list. Then MONOLITH_WRITE_CATALOG=1 cargo test catalogue_file_is_current\n  {}\n", open.join("\n  "));
    // (nothing both)
    for k in list.keys() { assert!(!at_home(k), "{k} is in the list and stays home"); }
}

#[test]
fn catalogue_file_is_current() {
    let c = catalogue();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/community.json");
    let text = serde_json::to_string_pretty(&c).unwrap() + "\n";
    if std::env::var_os("MONOLITH_WRITE_CATALOG").is_some() { std::fs::write(&file, &text).unwrap(); return; }
    let now: Value = serde_json::from_str(include_str!("community.json")).unwrap();
    assert!(now == c, "community.json is behind the settings: MONOLITH_WRITE_CATALOG=1 cargo test catalogue_file_is_current, then backend/catalog.py for the site");
}

/// nothing in the list lets free words through: every rule is a switch, a range, a closed list, a
/// colour, a plain family name, or made of those
#[test]
fn no_rule_takes_free_text() {
    fn ok(r: &Value) -> bool {
        match r {
            Value::Bool(_) => true,
            Value::Array(a) => !a.is_empty() && a.iter().all(|x| x.is_string() || x.is_number()) && a.iter().all(|x| x.as_str().is_none_or(|t| t.len() <= 40 && !t.contains(['/', ':', '$', '<', '\\']))),
            Value::Object(o) => {
                if let Some(x) = o.get("old") { return ok(x); }
                if o.get("family") == Some(&json!(true)) || o.contains_key("swatches") { return o.len() == 1; }
                if let Some(c) = o.get("colors") { return c.as_array().is_some_and(|l| l.iter().all(Value::is_string)); }
                if let Some(c) = o.get("one") { return c.is_array(); }
                if let Some(c) = o.get("any") { return c.as_array().is_some_and(|l| l.iter().all(ok)); }
                if let Some(c) = o.get("items") { return c.as_object().is_some_and(|m| m.values().all(ok)); }
                if o.contains_key("zones") || o.contains_key("list") { return true; }
                if let Some(c) = o.get("each") { return o["max"].is_u64() && ok(c); }
                if let Some(c) = o.get("map") { return o["max"].is_u64() && matches!(o["key"].as_str(), Some("name" | "role" | "module")) && ok(c); }
                o.values().all(ok)
            }
            _ => false,
        }
    }
    for (k, r) in catalogue().as_object().unwrap() { assert!(ok(r), "{k}: {r}"); }
}

/// a whole look from one PC to another and back again, with everything it must and mustn't touch
#[test]
fn a_whole_look_goes_on_and_comes_off() {
    // (its own process: HOME is never changed under other tests)
    let key = "MONOLITH_WHOLE_LOOK";
    if std::env::var_os(key).is_none() {
        let home = std::env::temp_dir().join(format!("monolith-look-test-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "profiles::community::rules::a_whole_look_goes_on_and_comes_off"])
            .env("HOME", &home).env("XDG_CONFIG_HOME", home.join(".config")).env(key, "1").status().unwrap().success();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(ok);
        return;
    }
    assert!(home().starts_with(&*std::env::temp_dir().join("monolith-look-test-").to_string_lossy()));
    fit::PRETEND.set(vec![("eDP-1".into(), 1280, 720)]).unwrap();
    // the author's
    let theirs = json!({"look":{"look.gaps":14,"look.border":true,"look.active":{"a":"#ff8800","b":"","angle":0}},
        "screens":[{"name":"DP-1","w":2560,"h":1440},{"name":"DP-2","w":2560,"h":1440}],
        "data":{"theme":{"style":"fjord","palette":"Nord","overrides":{"Nord":{"accent":"#112233"}}},"bar":{"height":50},"search":{"terminal":"secret"},
        "menus":{"moved":{"control":{"x":200,"y":100}}},
        "widgets":{"items":[{"id":"a","type":"clock","face":"digital","x":0.5,"y":0.5,"w":400,"h":200,"dh":1440,"screen":"DP-1"},{"id":"b","type":"date","face":"","x":0.0,"y":0.0,"w":300,"h":200,"dh":1440,"screen":"DP-2"}]}}});
    let fields = portable_settings(&theirs).unwrap();
    // somebody else's PC, a look of their own on it
    let mine = json!({"theme":{"style":"terminal","radius":3,"palette":"Dracula","overrides":{"Dracula":{"accent":"#445566"},"Nord":{"accent":"#abcdef"}}},"bar":{"height":30,"style":"island"},
        "weather":{"location":"home"},"search":{"terminal":"mine"},"wallpaper":{"path":"/mine.png","mode":"fit"},"widgets":{"items":[{"id":"q","type":"notes","x":0.2,"y":0.2,"w":300,"h":200,"dh":720,"opts":{"text":"mine"}}]}});
    assert!(crate::settings::replace_all(&mine));
    let file = format!("{}/x.monolith.json", home());
    let out = json!({"monolith":"profile","name":"Whole","saved":"","wallpaper":false,"data":{},"community":fields});
    std::fs::write(&file, out.to_string()).unwrap();
    import(&file).unwrap();
    assert_eq!(settings_now().unwrap(), mine, "an import alone changes nothing");
    let said = apply("Community - Whole").unwrap();
    let now = settings_now().unwrap();
    // (theirs is on, what it doesn't name is as Monolith comes)
    assert_eq!((&now["theme"]["style"], &now["bar"]["height"]), (&json!("fjord"), &json!(50)));
    assert!(now["theme"].get("radius").is_none() && now["bar"].get("style").is_none(), "{now}");
    assert_eq!(now["theme"]["overrides"], json!({"Dracula":{"accent":"#445566"},"Nord":{"accent":"#112233"}}));
    // (yours stays yours)
    assert_eq!((&now["weather"], &now["search"], &now["wallpaper"]), (&mine["weather"], &mine["search"], &mine["wallpaper"]));
    assert!(!now.to_string().contains("look."), "{now}");
    // (half the screen: half as big, both on the one there is)
    let rows = now["widgets"]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["screen"] == "eDP-1" && r["dh"] == 720 && r.get("on").is_none()), "{rows:?}");
    assert_eq!(now["menus"]["moved"]["control"], json!({"x":100,"y":50}));
    assert!(list().iter().all(|(n, _)| n == "Community - Whole"), "no profile made of what you had");
    // (back: exactly as it was)
    go_back().unwrap();
    let mut back = settings_now().unwrap();
    drop_path(&mut back, "profile");
    assert_eq!(back, mine);
}

/// a theme from before 8.1.0 still changes only what it names, and what isn't a look is refused
#[test]
fn old_files_and_bad_files() {
    let old = json!({"monolith":"profile","name":"Old","saved":"","wallpaper":false,"data":{"theme":{"style":"fjord"},"bar":{"height":42}},"community":{"theme.style":"fjord","bar.height":42}});
    assert!(!whole(&shared_fields(&old).unwrap()));
    let look = |f: Value| shared_fields(&json!({"monolith":"profile","name":"x","data":{},"community":f}));
    assert!(look(json!({"look.version":2})).is_ok());
    for bad in [json!({"look.version":3}), json!({"look.version":2,"search.terminal":"x"}), json!({"look.version":2,"look.icons":"../x"}), json!({"look.version":2,"look.gaps":"5"}),
        json!({"look.version":2,"look.gaps":1e9}), json!({"look.version":2,"look.active":{"a":"url(x)","b":"","angle":0}}), json!({"look.version":2,"wallpaper.path":"/etc/passwd"}),
        json!({"look.version":2,"look.screens":[{"w":2560,"h":1440,"name":"DP-1"}]}), json!({"bar.height":42})] { assert!(look(bad.clone()).is_err(), "{bad}"); }
}
