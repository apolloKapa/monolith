//! Settings → Bar → Layout & modules, as the shell's hub/settings/BarLayout.qml and BarStyles.qml:
//! the bar's style as cards, its place, size and look, the modules dragged between the bar's
//! zones, and each module's own settings behind a row of tabs, with the clock's themes and the
//! workspaces' styles shown as they'd look on the bar.

use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::Painter;
use crate::prefs::{get, Btn, Ctl, Hit, Lit, Prefs, Row, Show};

/// the modules: (id, name, icon), as core/barmods.js names them
pub const MODS: &[(&str, &str, &str)] = &[("cc", "Control center", "page_info"), ("search", "Search", "search"), ("clock", "Clock", "schedule"), ("weather", "Weather", "partly_cloudy_day"),
    ("workspaces", "Workspaces", "view_week"), ("media", "Now playing", "music_note"), ("title", "Window title", "title"), ("live", "Running tasks", "radio_button_checked"),
    ("tray", "Tray", "apps"), ("stats", "System stats", "memory"), ("notifications", "Notifications", "notifications"), ("network", "Network", "wifi"), ("sound", "Sound", "volume_up"), ("mic", "Microphone", "mic"),
    ("battery", "Battery", "battery_full"), ("keyboard", "Keyboard layout", "keyboard"), ("gaming", "Game mode", "sports_esports"), ("power", "Power", "power_settings_new"),
    ("updates", "Monolith updates", "upgrade"), ("bluetooth", "Bluetooth", "bluetooth"), ("visualizer", "Visualizer", "graphic_eq"), ("nightlight", "Night light", "nightlight"),
    ("awake", "Stay awake", "coffee"), ("osk", "Virtual keyboard", "keyboard_hide"), ("convert", "Convert", "swap_horiz"), ("download", "Download", "download"), ("shuffle", "Shuffle wallpaper", "shuffle"), ("bongocat", "Bongo cat", "bongocat"), ("about", "About this computer", "info"), ("start", "Start menu", "grid_view"), ("taskbar", "Taskbar apps", "apps")];

const ZONES: [&str; 8] = ["outLeft", "left", "leftMid", "center", "midRight", "right", "outRight", "free"];

/// the modules with settings of their own: (id, name, icon)
const TABS: &[(&str, &str, &str)] = &[("clock", "Clock", "schedule"), ("workspaces", "Workspaces", "view_week"), ("visualizer", "Visualiser", "graphic_eq"), ("stats", "System stats", "memory"),
    ("media", "Now playing", "music_note"), ("sound", "Sound", "volume_up"), ("mic", "Microphone", "mic"), ("weather", "Weather", "partly_cloudy_day"), ("title", "Window title", "title"),
    ("notifications", "Notifications", "notifications"), ("battery", "Battery", "battery_full"), ("keyboard", "Keyboard layout", "keyboard"), ("network", "Network", "wifi"), ("bluetooth", "Bluetooth", "bluetooth"), ("awake", "Stay awake", "coffee"), ("power", "Power button", "power_settings_new"), ("tray", "Tray", "apps"), ("bongocat", "Bongo cat", "bongocat")];

pub(crate) fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the zones' modules as set (the shell's defaults when nothing is)
pub fn zones(v: &Value) -> Vec<Vec<String>> {
    let m = get(v, "bar.modules");
    let list = |k: &str| -> Vec<String> { m[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
    if !m.is_object() {
        let d = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        return vec![vec![], d(&["cc", "search", "clock", "workspaces"]), vec![], d(&["media"]), vec![], d(&["updates", "live", "gaming", "tray", "stats", "notifications", "network", "sound", "battery", "power"]), vec![], vec![]];
    }
    ZONES.iter().map(|z| list(z)).collect()
}

/// the workspaces' tile that's lit: Letters and Roman numerals are Numbers with other labels
fn ws_tile(bar: &Value) -> &str {
    match (bar["workspaces"].as_str().unwrap_or(crate::island::ws_default()), bar["ws"]["labels"].as_str()) {
        ("numbers", Some("letters" | "small")) => "letters",
        ("numbers", Some("roman")) => "roman",
        (st, _) => st,
    }
}
/// what a tile stands for: the style, and its labels when it has its own
pub fn ws_tile_parts(tile: &'static str) -> (&'static str, Option<&'static str>) {
    match tile { "numbers" => ("numbers", Some("numbers")), "letters" => ("numbers", Some("letters")), "roman" => ("numbers", Some("roman")), st => (st, None) }
}
/// a bar's settings as a tile would have them (small letters stay small)
fn ws_tile_spec(bar: &mut Value, tile: &'static str) {
    let (st, labels) = ws_tile_parts(tile);
    bar["workspaces"] = st.into();
    if let Some(l) = labels { if !(l == "letters" && bar["ws"]["labels"] == "small") { bar["ws"]["labels"] = l.into(); } }
}

/// the dock's modules as set (dock.modules): the ones before its apps, the ones after them. Its apps
/// are the dock itself: no second taskbar in it
pub fn dock_zones(v: &Value) -> Vec<Vec<String>> {
    let m = &v["dock"]["modules"];
    ["before", "after"].map(|k| m[k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).filter(|x| !DOCK_NOT.contains(&kind_of(x)) && MODS.iter().any(|q| q.0 == kind_of(x))).map(String::from).collect()).into()
}

/// (a power button's tab says which one too: "power#2")
fn tab_of(v: &Value) -> String { get(v, "settings.barModuleTab").as_str().map(kind_of).filter(|t| TABS.iter().any(|x| x.0 == *t)).unwrap_or("clock").to_string() }

/// the page's rows, in the shell's order (the ones Settings already has, by their setting; the rest made here)
pub fn rows() -> Vec<&'static Row> {
    let v = crate::prefs::load();
    let b = &v["bar"];
    let have = |key: &str| -> Option<&'static Row> { crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM.iter()).find(|r| r.page == "BarLayout" && r.key == key) };
    let make = |r: Row| crate::prefs::intern_row(r);
    let bare = |kind: &str| make(Row { page: "BarLayout", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(crate::prefs::intern(kind)), show: Show::Always });
    let head = |t: &'static str| make(Row { page: "BarLayout", key: "", def: Lit::Null, icon: "", title: t, desc: "", ctl: Ctl::Head, show: Show::Always });
    let toggle = |key: &'static str, d: bool, icon: &'static str, title: &'static str, desc: &'static str| make(Row { page: "BarLayout", key, def: Lit::B(d), icon, title, desc, ctl: Ctl::Toggle, show: Show::Always });
    let number = |key: &'static str, d: f64, lo: f64, hi: f64, unit: &'static str, icon: &'static str, title: &'static str, desc: &'static str|
        make(Row { page: "BarLayout", key, def: Lit::N(d), icon, title, desc, ctl: Ctl::Number { from: lo, to: hi, step: 1.0, scale: 1.0, unit, zero: "" }, show: Show::Always });
    let choice = |key: &'static str, d: &'static str, icon: &'static str, title: &'static str, desc: &'static str, opts: &'static [(Lit, &'static str)]|
        make(Row { page: "BarLayout", key, def: Lit::S(d), icon, title, desc, ctl: Ctl::Choice(opts), show: Show::Always });
    let desk = crate::prefs::desk_on(&v);
    let style = b["style"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if b["shape"].as_str() == Some("full") { "fill".into() } else { "island".into() });
    let frame = style == "frame";
    let len_mode = if frame { "percent".to_string() } else if desk {
        // (the taskbar's own Length: with "Pixels" picked its slider never showed, the bar's default was read instead)
        v["desktop"]["lengthMode"].as_str().filter(|x| !x.is_empty()).unwrap_or("fit").to_string()
    } else { b["lengthMode"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if style == "island" { "fit".into() } else { "percent".into() }) };
    let mut out: Vec<&'static Row> = Vec::new();
    let mut put = |r: Option<&'static Row>| if let Some(r) = r { out.push(r); };
    if desk { put(crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM.iter()).find(|r| r.page == "BarLayout" && r.title == "Desktop mode is on")); }
    put(Some(bare("bar:preview")));
    put(Some(head("Style and place")));
    put(Some(bare("bar:stylehead")));
    put(Some(bare("barstyles")));
    put(have(if desk { "desktop.edge" } else { "bar.position" }));
    put(Some(head("When it shows")));
    put(have("bar.show"));
    put(Some(head("Size and spacing")));
    if style == "solid" || style == "modular" { put(have("bar.margin")); }
    if frame {
        put(have("bar.frameWidth")); put(have("bar.frameRadius"));
    }
    put(Some(number(if desk { "desktop.height" } else { "bar.height" }, 40.0, 28.0, 72.0, "px", "height", "Height", "")));
    // (its corners: the theme's Roundness, or its own. Frame has its border's corners above)
    if !frame { put(have("bar.radius")); if b["radius"].as_f64().is_some_and(|x| x >= 0.0) { put(have("bar:radiuspx")); } }
    if !frame {
        put(have(if desk { "desktop.lengthMode" } else { "bar.lengthMode" }));
        match len_mode.as_str() { "percent" => put(have(if desk { "desktop.length" } else { "bar.length" })), "px" => put(have(if desk { "desktop.lengthPx" } else { "bar.lengthPx" })), _ => put(have("bar.minWidth")) }
    }
    put(Some(head("Look")));
    static LOOKS: &[(Lit, &str)] = &[(Lit::S("solid"), "Solid"), (Lit::S("glass"), "See-through")];
    // (only while the panels are see-through, Effects → Transparency with the opacity under 100 %:
    // with solid panels both choices drew the same bar, a setting that did nothing)
    // (a style with see-through panels of its own, Liquid glass or a non-opaque one, counts too)
    let st = crate::draw::style_now();
    let see_through = st["liquid"].as_bool() == Some(true) || st["opaque"].as_bool() == Some(false)
        || (v["theme"]["transparency"].as_bool() != Some(false) && v["theme"]["panelOpacity"].as_f64().unwrap_or(1.0) < 0.995);
    if see_through {
        put(Some(choice("bar.look", if frame { "solid" } else { "glass" }, "blur_on", if frame { "Frame background" } else { "Bar background" },
            "Solid: the theme's colour as it is. See-through: like the menus, blurred when Effects → Blur is on", LOOKS)));
    }
    // (the outline: every style's, and with Frame the frame's too; one picked for the frame before is kept)
    put(have("bar.outline"));
    if !matches!(crate::island::outline_pick(b).0.as_str(), "style" | "off") { put(have("bar.outlineWidth")); }
    for k in ["bar.opacity", "bar.pills", "bar.gap", "bar.sectionGap"] { put(have(k)); }
    put(crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM.iter()).find(|r| r.page == "BarLayout" && r.title == "Screens with a bar"));
    // the modules: where each one sits
    put(Some(head("Modules")));
    put(Some(bare("zones")));
    static RESET: &[Btn] = &[Btn { label: "Back to the default modules", icon: "restart_alt", act: "bar.modules.reset", primary: false, danger: false }];
    put(Some(make(Row { page: "BarLayout", key: "", def: Lit::Null, icon: "restart_alt", title: "Start over", desc: "The modules the bar comes with, where it comes with them", ctl: Ctl::Buttons(RESET), show: Show::Always })));
    // each module's own settings
    put(Some(head("Module settings")));
    put(Some(bare("note:Pick a module (or click it in the zones above) to see its settings")));
    put(Some(bare("modtabs")));
    let tab = tab_of(&v);
    static LOOK3: &[(Lit, &str)] = &[(Lit::S("classic"), "Classic"), (Lit::S("segments"), "Segments"), (Lit::S("record"), "Vinyl")];
    static TEXT4: &[(Lit, &str)] = &[(Lit::S("title"), "Title"), (Lit::S("artist"), "Artist"), (Lit::S("both"), "Both"), (Lit::S("none"), "None")];
    static TITLE3: &[(Lit, &str)] = &[(Lit::S("title"), "Title"), (Lit::S("app"), "App name"), (Lit::S("both"), "Both")];
    static CAT5: &[(Lit, &str)] = &[(Lit::S("mouse"), "Follows the mouse"), (Lit::S("keyboard"), "Full keyboard"), (Lit::S("4k"), "4 keys"), (Lit::S("7k"), "7 keys"), (Lit::S("own"), "Monolith's own")];
    static FUR6: &[(Lit, &str)] = &[(Lit::S("white"), "White"), (Lit::S("black"), "Black"), (Lit::S("ginger"), "Ginger"), (Lit::S("grey"), "Grey"), (Lit::S("accent"), "Accent"), (Lit::S("text"), "Like the text")];
    static FRONT3: &[(Lit, &str)] = &[(Lit::S("keyboard"), "A keyboard"), (Lit::S("drums"), "Drums"), (Lit::S("none"), "Nothing")];
    static MENU2: &[(Lit, &str)] = &[(Lit::S("canal"), "Canal"), (Lit::S("classic"), "Classic")];
    static ICON3: &[(Lit, &str)] = &[(Lit::S("generic"), "Window"), (Lit::S("app"), "App's icon"), (Lit::S("none"), "None")];
    static BAT4: &[(Lit, &str)] = &[(Lit::S("icon"), "Icon"), (Lit::S("cell"), "Battery"), (Lit::S("ring"), "Ring"), (Lit::S("text"), "Number only")];
    static LABELS4: &[(Lit, &str)] = &[(Lit::S("numbers"), "1 2 3"), (Lit::S("letters"), "A B C"), (Lit::S("small"), "a b c"), (Lit::S("roman"), "I II III")];
    static PLACE2: &[(Lit, &str)] = &[(Lit::S("beside"), "Beside"), (Lit::S("inside"), "Inside")];
    match tab.as_str() {
        "clock" => {
            put(Some(bare("modpreview:clock")));
            put(Some(bare("label:Theme")));
            put(Some(bare("samples:clock")));
            // (a bar down a side has one clock, whatever the theme: said (#481))
            if matches!(b["position"].as_str(), Some("left") | Some("right")) { put(Some(bare("note:On a bar down a side the clock is the hours over the minutes, whatever the theme: the theme shows on a bar along the top or bottom"))); }
            if b["clock"]["theme"].as_str() != Some("words") { put(have("bar.clock.seconds")); }
            // (12-hour time: not for the analog and words clocks, which are 12-hour and show no
            // AM / PM (#482))
            let twelve_here = !matches!(b["clock"]["theme"].as_str(), Some("analog") | Some("words")) || matches!(b["position"].as_str(), Some("left") | Some("right"));
            for k in ["bar.clock.stackTime", "bar.clock.hour12", "bar.clock.date", "bar.clock.dateLayout", "bar.clock.weekday"] { if k != "bar.clock.hour12" || twelve_here { put(have(k)); } }
        }
        "workspaces" => {
            put(Some(bare("note:Shown with four sample workspaces: the second open, the first three with windows")));
            put(Some(bare("samples:ws")));
            put(have("bar.ws.anim"));
            // (the labels: on the numbered looks only)
            if matches!(b["workspaces"].as_str().unwrap_or(crate::island::ws_default()), "numbers" | "numberPills" | "bubbles") {
                put(Some(choice("bar.ws.labels", "numbers", "format_list_numbered", "Labels", "What each workspace is called on the switcher", LABELS4)));
                put(Some(make(Row { page: "BarLayout", key: "bar.ws.font", def: Lit::S(""), icon: "font_download", title: "Label font", desc: "Just for the workspace labels", ctl: Ctl::DynChoice("fonts-own"), show: Show::Always })));
            }
            // (the marks' corners, every style's but the stars and stockings; and lines between them)
            if !matches!(b["workspaces"].as_str().unwrap_or(crate::island::ws_default()), "stars" | "stockings") {
                put(Some(toggle("bar.ws.ownRound", false, "rounded_corner", "Your own corners", "Off: each style's own. On: as square or round as you set it below")));
                if b["ws"]["ownRound"].as_bool() == Some(true) { put(Some(number("bar.ws.round", 50.0, 0.0, 100.0, "%", "rounded_corner", "How round", "0 %: square, 100 %: round"))); }
            }
            put(Some(toggle("bar.ws.dividers", false, "view_column", "Lines between them", "A thin line between each workspace")));
            put(Some(toggle("bar.ws.hideEmpty", false, "filter_alt", "Hide empty workspaces", "Only the ones with windows, and the one you're on")));
            put(Some(toggle("bar.ws.scroll", true, "mouse", "Scroll to switch", "The wheel over the workspaces goes to the next or previous one")));
            put(have("bar.ws.gap"));
        }
        "visualizer" => {
            put(Some(bare("modpreview:visualizer")));
            for k in ["bar.vis.style", "bar.vis.bars", "bar.vis.width", "bar.vis.height", "bar.vis.spacing", "bar.vis.anchor", "bar.vis.roundness", "bar.vis.scale", "bar.vis.rest", "bar.vis.smoothing", "bar.vis.fade", "bar.vis.dynamic", "bar.vis.colour", "bar.vis.colour2", "bar.vis.always"] { put(have(k)); }
            put(crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM.iter()).find(|r| r.page == "BarLayout" && r.title == "What it hears"));
        }
        "stats" => {
            put(Some(bare("modpreview:stats")));
            put(have("bar.stats"));
            put(Some(toggle("bar.stats.icons", true, "image", "Icons", "An icon before each number")));
            put(Some(number("bar.stats.gap", 6.0, 0.0, 20.0, "px", "space_bar", "Space between them", "")));
            put(have("sysmon.dropdown"));
            if crate::gpu::several() { put(have("sysmon.card")); }
        }
        "media" => {
            put(Some(bare("modpreview:media")));
            put(Some(choice("bar.media.look", "classic", "style", "Look", "Segments: joined pieces, one for each job. Vinyl: a disc slides out of the cover and turns while the song plays. The player card opens in the same look. A bar down a side keeps the usual one", LOOK3)));
            put(Some(choice("bar.media.text", "title", "text_fields", "Text", "", TEXT4)));
            put(Some(number("bar.media.maxWidth", 200.0, 60.0, 600.0, "px", "width", "Longest text", "Longer names are cut with …")));
            put(Some(toggle("bar.media.art", true, "album", "Album art", "")));
            put(Some(toggle("bar.media.round", true, "circle", "Round art", "Off: a rounded square")));
            // (#62: the player it follows, shared with the dock's; a click on it brings out its
            // player card, so the hover peek is gone)
            put(Some(make(Row { page: "BarLayout", key: "media.follow", def: Lit::S(""), icon: "queue_music", title: "Which player", desc: "Whatever is playing: the app playing, kept while it's paused. Or always one app (those seen playing are listed). The dock's player follows the same one", ctl: Ctl::DynChoice("players"), show: Show::Always })));
        }
        "sound" => {
            put(Some(bare("modpreview:sound")));
            put(have("bar.soundPercent"));
            put(Some(toggle("bar.sound.ring", false, "data_usage", "Ring around the icon", "The volume as a ring round the icon, in your accent. With Volume number off, the ring alone")));
            put(Some(toggle("bar.sound.sign", false, "percent", "% after the number", "")));
            put(Some(toggle("bar.sound.scroll", true, "mouse", "Scroll to change the volume", "The wheel over the sound icon")));
            put(Some(number("bar.sound.step", 5.0, 1.0, 20.0, "%", "stairs", "Volume step", "How much one wheel notch changes")));
            put(Some(choice("bar.sound.menu", "canal", "equalizer", "Sound menu", "What a click opens. Canal: the ring and the waves, with your microphones and each app. Classic: the one before it", MENU2)));
            put(Some(toggle("audio.overdrive", false, "volume_up", "Louder than 100 %", "Up to 150 % in its menu and with the wheel. It can sound distorted; the volume keys stop at 100 %")));
        }
        "mic" => {
            // (#100: the microphone as a module of its own, with the sound's ring)
            put(Some(bare("modpreview:mic")));
            if !zones(&v).iter().flatten().any(|m| kind_of(m) == "mic") { put(Some(bare("note:The microphone isn't on the bar now: drag it onto it above"))); }
            put(Some(toggle("bar.mic.ring", true, "data_usage", "Ring around the icon", "Its level as a ring round the icon, in your accent")));
            put(Some(toggle("bar.mic.number", false, "mic", "Level number", "Beside the microphone icon")));
            put(Some(toggle("bar.mic.sign", false, "percent", "% after the number", "")));
            put(Some(toggle("bar.mic.scroll", true, "mouse", "Scroll to change the level", "The wheel over the microphone icon. A click mutes it, and again brings it back")));
        }
        "weather" => {
            put(Some(bare("modpreview:weather")));
            if crate::net::off() { put(Some(bare("note:No weather on the bar now: Internet lookups are off (Settings → General)"))); }
            put(Some(toggle("bar.weather.icon", true, "partly_cloudy_day", "Icon", "")));
            put(Some(toggle("bar.weather.feels", false, "thermostat", "Feels-like temperature", "Instead of the measured one")));
            put(Some(toggle("bar.weather.unit", false, "device_thermostat", "Show °C / °F", "Off: just °")));
            put(Some(toggle("bar.weather.desc", false, "short_text", "Description", "Clear, Cloudy, Rain… beside it")));
        }
        "title" => {
            put(Some(bare("modpreview:title")));
            put(Some(choice("bar.title.text", "title", "text_fields", "Text", "", TITLE3)));
            put(Some(choice("bar.title.icon", "generic", "image", "Icon", "", ICON3)));
            put(Some(number("bar.title.maxWidth", 220.0, 60.0, 800.0, "px", "width", "Longest text", "Longer titles are cut with …")));
        }
        "notifications" => {
            put(Some(bare("modpreview:notifications")));
            put(Some(toggle("bar.notif.count", true, "tag", "How many", "The number beside the bell")));
            put(Some(toggle("bar.notif.hideEmpty", false, "visibility_off", "Hide when there are none", "")));
        }
        "battery" => {
            put(Some(bare("modpreview:battery")));
            put(Some(choice("bar.battery.look", "icon", "battery_full", "Look", "Without a battery here, the preview shows one at 72 %", BAT4)));
            let look = b["battery"]["look"].as_str().unwrap_or("icon");
            if look != "text" { put(Some(toggle("bar.battery.percent", true, "percent", "Percentage", ""))); }
            if matches!(look, "cell" | "ring") && b["battery"]["percent"].as_bool() != Some(false) { put(Some(choice("bar.battery.pctPlace", "beside", "format_align_center", "Percentage goes", "In the battery or the ring, or beside it", PLACE2))); }
            put(Some(number("bar.battery.low", 20.0, 5.0, 50.0, "%", "battery_alert", "Low at", "Below this it turns red")));
        }
        "keyboard" => {
            put(Some(bare("modpreview:keyboard")));
            put(Some(toggle("bar.kb.icon", true, "keyboard", "Icon", "")));
            put(Some(toggle("bar.kb.full", false, "text_fields", "Full name", "English (US) instead of EN")));
        }
        "network" => {
            put(Some(bare("modpreview:network")));
            put(Some(toggle("bar.net.name", false, "text_fields", "Network name", "Your Wi-Fi's name beside the icon")));
            put(Some(toggle("bar.net.speed", false, "speed", "Speeds", "How much is coming in and going out")));
            put(have("bar.net.dropdown"));
        }
        "bluetooth" => {
            put(Some(bare("modpreview:bluetooth")));
            put(Some(toggle("bar.bt.count", true, "tag", "Connected devices", "How many, beside the icon")));
            put(Some(toggle("bar.bt.hideOff", false, "visibility_off", "Hide when Bluetooth is off", "")));
            put(have("bar.net.dropdown"));
        }
        "bongocat" => {
            put(Some(bare("modpreview:bongocat")));
            if !zones(&v).iter().flatten().any(|m| kind_of(m) == "bongocat") { put(Some(bare("note:The cat isn't on the bar now: drag Bongo cat onto it above"))); }
            if crate::cat::deaf() { put(Some(bare("note:Not allowed to hear the keys on this desktop: add yourself to the group \"input\" (sudo usermod -aG input $USER), then log out and in. On Bedrock it works as it is"))); }
            put(Some(choice("bar.cat.kind", crate::cat::BAR_KIND, "bongocat", "Which cat", "It taps as you type. It's told that a key was pressed, not which one, and nothing is kept. The cat is StrayRogue's", CAT5)));
            // (Monolith's own can be dressed up)
            if crate::cat::kind().is_none() {
                put(Some(choice("bar.cat.fur", "white", "palette", "Its fur", "", FUR6)));
                put(Some(choice("bar.cat.front", "keyboard", "keyboard", "In front of it", "", FRONT3)));
                put(Some(toggle("bar.cat.sleeps", true, "bedtime", "Falls asleep", "After a minute without a key")));
            }
        }
        "awake" => {
            // (the same switch as Lock & login's: looked for where the cup is, #71)
            if !zones(&v).iter().flatten().any(|m| kind_of(m) == "awake") { put(Some(bare("note:Stay awake isn't on the bar now: drag it onto it above"))); }
            put(Some(toggle(crate::awake::KEY, false, "coffee", "Stay awake from login", "On: Stay awake (the coffee cup on the bar) is switched on each time you log in. Off: only when you click it")));
            if v["idle"]["enabled"].as_bool() != Some(true) { put(Some(bare("note:Nothing locks or sleeps by itself now: When you're away is off (Lock & login)"))); }
        }
        "power" => {
            // (the same settings as Bar → Power button, where the module's own are looked for)
            if !zones(&v).iter().flatten().any(|m| kind_of(m) == "power") { put(Some(bare("note:The power button isn't on the bar now: drag Power onto it above"))); }
            // (two or more on the bar: which one these settings change, each its own. Copy 1 keeps
            // bar.powerLook and the rest, the others bar.powerLook2… and start as the first)
            let names = power_names(&v);
            let n = power_pick(&v);
            if names.len() > 1 {
                let cur = names.iter().find(|x| copy_of(&x.0) == n).map_or("power", |x| x.0.as_str());
                put(Some(make(Row { page: "BarLayout", key: "settings.barModuleTab", def: Lit::S(crate::prefs::intern(cur)), icon: "power_settings_new", title: "Which one",
                    desc: "The bar has more than one power button: each has its own look, colour and size", ctl: Ctl::Choice(crate::prefs::intern_opts(names)), show: Show::Always })));
            }
            put(Some(bare(if n > 1 { crate::prefs::intern(&format!("modpreview:power#{n}")) } else { "modpreview:power" })));
            for k in ["powerColour", "powerSize"] {
                let base = crate::prefs_data::ROWS.iter().find(|r| r.page == "PowerButton" && r.key == power_key(k, 1));
                // (another one's: its own setting, shown as the first one's until it's set)
                put(if n > 1 { base.map(|r| make(Row { key: crate::prefs::intern(&power_key(k, n)), def: lit_of(power_val(&v, k, 1)).unwrap_or(r.def), ..*r })) } else { base });
            }
            put(Some(bare("label:What it shows")));
            put(Some(bare(if n > 1 { crate::prefs::intern(&format!("powerlook:{n}")) } else { "powerlook" })));
        }
        _ => {
            put(Some(number("bar.tray.size", 16.0, 10.0, 40.0, "px", "photo_size_select_small", "Icon size", "How big the apps' icons are")));
            put(Some(number("bar.tray.gap", 2.0, 0.0, 16.0, "px", "space_bar", "Space between icons", "")));
            put(Some(toggle("bar.tray.showIdle", false, "visibility", "Show idle icons", "Apps that say they've nothing to show right now")));
            put(Some(bare("trayorder")));
            static RESET: &[Btn] = &[Btn { label: "Back to the order they come in", icon: "restart_alt", act: "bar.tray.apps.reset", primary: false, danger: false }];
            put(Some(make(Row { page: "BarLayout", key: "", def: Lit::Null, icon: "restart_alt", title: "Start over", desc: "Every app shown, in the order it started", ctl: Ctl::Buttons(RESET), show: Show::Always })));
        }
    }
    out
}

// ── the modules' arrangement: dragged between the bar's zones ──

/// a module being dragged: which, from which zone and place, where the pointer is (the window's),
/// where it was pressed, whether it has moved far enough to be a drag
#[derive(Clone, Debug)]
pub struct ZDrag { pub key: String, pub from: usize, pub index: usize, pub at: (f32, f32), pub start: (f32, f32), pub moved: bool }

/// a zone as last drawn: which (8: not on the bar), its box, its chips' boxes
#[derive(Clone, Debug, Default)]
pub struct ZBox { pub zone: usize, pub rect: [f32; 4], pub chips: Vec<[f32; 4]> }

/// a module on the bar as its kind: a second or third of one is kept as "power#2", "power#3"
pub fn kind_of(id: &str) -> &str { id.split('#').next().unwrap_or(id) }
/// which of its kind it is (1 the first)
pub fn copy_of(id: &str) -> usize { id.split_once('#').and_then(|x| x.1.parse().ok()).unwrap_or(1) }

/// a power button's own setting: the first one's as it always was ("bar.powerLook"), another's
/// with its number after ("bar.powerLook2")
pub fn power_key(field: &str, copy: usize) -> String { if copy <= 1 { format!("bar.{field}") } else { format!("bar.{field}{copy}") } }
/// a power button's setting as it draws: its own, else the first one's
pub fn power_val<'a>(v: &'a Value, field: &str, copy: usize) -> &'a Value {
    let b = &v["bar"];
    if copy > 1 { let own = &b[format!("{field}{copy}").as_str()]; if !own.is_null() { return own; } }
    &b[field]
}
/// a setting's value as a row's default (a number or a word)
fn lit_of(x: &Value) -> Option<Lit> {
    if let Some(n) = x.as_f64() { return Some(Lit::N(n)); }
    x.as_str().map(|t| Lit::S(crate::prefs::intern(t)))
}
/// the power buttons on the bar, in the zones' order (left to right)
fn power_ids(v: &Value) -> Vec<(usize, String)> {
    zones(v).into_iter().enumerate().flat_map(|(zi, l)| l.into_iter().filter(|m| kind_of(m) == "power").map(move |m| (zi, m))).collect()
}
/// the power button the page edits: the one picked ("power#2" as the module tab), else the first on the bar
fn power_pick(v: &Value) -> usize {
    let want = get(v, "settings.barModuleTab").as_str().filter(|t| kind_of(t) == "power").map_or(1, copy_of);
    let ids = power_ids(v);
    if ids.is_empty() || ids.iter().any(|(_, m)| copy_of(m) == want) { want } else { copy_of(&ids[0].1) }
}
/// what each power button is called in the choice of which one to change: where it sits, or its
/// chip's name when that says nothing (two in one zone, between, anywhere along)
fn power_names(v: &Value) -> Vec<(String, String)> {
    let ids = power_ids(v);
    // (Power 1, Power 2… in the order they sit on the bar, as the owner asked: not Left / Right)
    ids.iter().enumerate().map(|(i, (_, m))| (m.clone(), crate::i18n::trf("Power {}", &[&(i + 1)]))).collect()
}
/// the kinds there's only one of on the bar (the tray's apps, the taskbar and its start button)
const ONE_ONLY: &[&str] = &["tray", "taskbar", "start"];
/// a new one of a kind: its own name, the kind's own while there's none of it yet
fn fresh_id(z: &[Vec<String>], kind: &str) -> String {
    let used = |id: &str| z.iter().flatten().any(|m| m == id);
    if !used(kind) { return kind.to_string(); }
    (2..).map(|n| format!("{kind}#{n}")).find(|id| !used(id)).unwrap_or_else(|| kind.to_string())
}
/// what's offered to add: every module (as many of each as you like), but the ones there's only
/// one of once it's on the bar
fn pool(z: &[Vec<String>]) -> Vec<String> {
    MODS.iter().filter(|m| !ONE_ONLY.contains(&m.0) || !z.iter().flatten().any(|u| kind_of(u) == m.0)).map(|m| m.0.to_string()).collect()
}
/// a module's own number, for what moves of its chip
fn mod_n(id: &str) -> usize { MODS.iter().position(|m| m.0 == kind_of(id)).unwrap_or(MODS.len()) + 64 * (copy_of(id) - 1) }
fn mod_name(id: &str) -> (&'static str, &'static str) { MODS.iter().find(|m| m.0 == kind_of(id)).map(|m| (m.1, m.2)).unwrap_or(("?", "help")) }
/// its chip's words: its name, and which one it is when there's more than one
fn chip_label(id: &str) -> String {
    let name = crate::i18n::tr(mod_name(id).0).to_string();
    match copy_of(id) { 1 => name, n => format!("{name} {n}") }
}
fn chip_w(p: &mut Painter, id: &str, s: f32) -> f32 { p.width(&chip_label(id), 12.0 * s) / s + 17.0 + 6.0 + 24.0 }

/// chips laid out in rows inside `w`: their places (from 0, 0), and how tall the rows are
fn flow(widths: &[f32], w: f32, gap: f32, row_h: f32) -> (Vec<(f32, f32)>, f32) {
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    for cw in widths {
        if x > 0.0 && x + cw > w { x = 0.0; y += row_h + gap; }
        out.push((x, y));
        x += cw + gap;
    }
    (out, if widths.is_empty() { 0.0 } else { y + row_h })
}

/// where everything in the editor goes, from (0, 0), `w` wide: each zone's box and chips, and how tall it all is
fn layout(p: &mut Painter, v: &Value, w: f32, s: f32) -> (Vec<ZBox>, f32) {
    let z = zones(v);
    let unused = pool(&z);
    let mut boxes = Vec::new();
    let zone_box = |p: &mut Painter, zi: usize, list: &[String], x: f32, y: f32, zw: f32, min_h: f32| -> (ZBox, f32) {
        let ws: Vec<f32> = list.iter().map(|m| chip_w(p, m, s).min(zw - 16.0)).collect();
        let (at, fh) = flow(&ws, zw - 16.0, 6.0, 36.0);
        let h = (fh + 34.0).max(min_h);
        (ZBox { zone: zi, rect: [x, y, zw, h], chips: at.iter().zip(&ws).map(|(a, cw)| [x + 8.0 + a.0, y + 24.0 + a.1, *cw, 36.0]).collect() }, h)
    };
    let mut y = 34.0;
    // outside the bar, left and right
    let half = (w - 8.0) / 2.0;
    let (a, ha) = zone_box(p, 0, &z[0], 0.0, y, half, 64.0);
    let (b, hb) = zone_box(p, 6, &z[6], half + 8.0, y, half, 64.0);
    let zh = ha.max(hb);
    for mut zb in [a, b] { zb.rect[3] = zh; boxes.push(zb); }
    y += zh + 10.0;
    // the bar: left, between, middle, between, right
    let unit = (w - 16.0 - 4.0 * 6.0) / 4.4;
    let mut row = Vec::new();
    let mut x = 8.0;
    for (zi, k) in [(1usize, 1.0f32), (2, 0.7), (3, 1.0), (4, 0.7), (5, 1.0)] {
        let (zb, h) = zone_box(p, zi, &z[zi], x, y + 8.0, unit * k, 64.0);
        x += unit * k + 6.0;
        row.push((zb, h));
    }
    let zh = row.iter().map(|r| r.1).fold(64.0f32, f32::max);
    for (mut zb, _) in row { zb.rect[3] = zh; boxes.push(zb); }
    y += zh + 16.0 + 10.0;
    // anywhere along the bar: each one at its own place
    let fz = &z[7];
    let free_at = get(v, "bar.freeAt");
    let chips = fz.iter().map(|m| { let cw = chip_w(p, m, s); let f = free_at[m.as_str()].as_f64().unwrap_or(0.5) as f32; [(16.0 + (w - 32.0) * f - cw / 2.0).clamp(4.0, w - cw - 4.0), y + 38.0, cw, 36.0] }).collect();
    boxes.push(ZBox { zone: 7, rect: [0.0, y, w, 92.0], chips });
    y += 92.0 + 10.0;
    // not on the bar
    let ws: Vec<f32> = unused.iter().map(|m| chip_w(p, m, s)).collect();
    let (at, fh) = flow(&ws, w - 16.0, 6.0, 36.0);
    let th = fh.max(20.0) + 40.0;
    boxes.push(ZBox { zone: 8, rect: [0.0, y, w, th], chips: at.iter().zip(&ws).map(|(a, cw)| [8.0 + a.0, y + 30.0 + a.1, *cw, 36.0]).collect() });
    (boxes, y + th)
}

/// the modules of a zone as the editor lists them (8: the ones not on the bar)
fn zone_list(v: &Value, zi: usize) -> Vec<String> {
    // (the menus on the screen's edges: 40 and on, edgepage.rs)
    if zi >= crate::hudpage::ON { return crate::hudpage::list(v, zi); }
    if zi >= 40 { return crate::edgepage::list(v, zi); }
    // (the desktop's menu: 20 its tiles, 21 its rows, 28 what's not in it, and always a line to add)
    if zi >= 30 {
        let (shown, hidden) = tray_lists(v);
        return if zi == 30 { shown } else { hidden };
    }
    if zi >= 20 {
        let (t, r) = crate::menu::desk_layout(v);
        return match zi { 20 => t, 21 => r, _ => {
            let mut u: Vec<String> = crate::menu::DESK_ITEMS.iter().map(|d| d.0).filter(|k| !t.iter().chain(&r).any(|x| x == k) && (*k != "clicker" || crate::chisel::installed())).map(String::from).collect();
            u.push("sep".into());
            u
        } };
    }
    if zi >= 10 { let z = dock_zones(v); return if zi < D_ALL { z[zi - 10].clone() } else { dock_pool(&z) }; }
    let z = zones(v);
    if zi < 8 { return z[zi].clone(); }
    pool(&z)
}

/// a chip pressed: maybe the start of a drag
pub fn zone_press(st: &mut Prefs, zone: usize, pos: usize, x: f32, y: f32) {
    let Some(key) = zone_list(&st.v, zone).get(pos).cloned() else { return };
    st.zdrag = Some(ZDrag { key, from: zone, index: pos, at: (x, y), start: (x, y), moved: false });
}

/// the pointer moved with a chip held: a drag once it's gone 6 px; whether to draw again
pub fn zone_move(st: &mut Prefs, x: f32, y: f32) -> bool {
    let Some(d) = &mut st.zdrag else { return false };
    d.at = (x, y);
    if !d.moved && (x - d.start.0).abs() + (y - d.start.1).abs() > 6.0 { d.moved = true; }
    d.moved
}

/// the zone under a point of the window, as last drawn
pub(crate) fn zone_at(st: &Prefs, x: f32, y: f32) -> Option<&ZBox> { st.zgeo.iter().find(|b| x >= b.rect[0] && x <= b.rect[0] + b.rect[2] && y >= b.rect[1] && y <= b.rect[1] + b.rect[3]) }
pub fn zone_over(st: &Prefs) -> Option<usize> { st.zdrag.as_ref().filter(|d| d.moved).and_then(|d| zone_at(st, d.at.0, d.at.1)).map(|b| b.zone) }

/// let go: dropped into the zone under it (or off the bar), or, never moved, a click: that module's settings
pub fn zone_release(st: &mut Prefs) -> crate::prefs::Do {
    use crate::prefs::Do;
    let Some(d) = st.zdrag.take() else { return Do::Nothing };
    if d.from >= crate::hudpage::ON { return crate::hudpage::release(st, d); }
    if d.from >= 40 { return crate::edgepage::release(st, d); }
    if d.from >= 30 { return tray_release(st, d); }
    if d.from >= 20 { return menu_release(st, d); }
    if d.from >= 10 { return dock_release(st, d); }
    if !d.moved {
        let kind = kind_of(&d.key);
        // (a power button's chip: that one's settings, each has its own)
        let tab = if kind == "power" && d.from < 8 { d.key.as_str() } else { kind };
        // (the keyboard's are on the Input page)
        if kind == "osk" { return Do::Write("dock:chip", tab.into()); }
        return if TABS.iter().any(|t| t.0 == kind) { Do::Write("settings.barModuleTab", tab.into()) } else { Do::Nothing };
    }
    let mut z = zones(&st.v);
    let mut free_at = get(&st.v, "bar.freeAt").as_object().cloned().unwrap_or_default();
    let target = zone_at(st, d.at.0, d.at.1).cloned();
    if d.from < 8 && d.index < z[d.from].len() { z[d.from].remove(d.index); }
    // (taken from the box of all of them: a new one, its own name if there's one of it already)
    let key = if d.from == 8 { fresh_id(&z, &d.key) } else { d.key.clone() };
    if target.as_ref().is_none_or(|b| b.zone >= 8) && d.from == 7 { free_at.remove(&d.key); }
    // (let go: its chip glides to its place from where the pointer left it)
    let key = &key;
    {
        if let Some(first) = st.zgeo.first() {
            let (ox, oy) = (first.rect[0], first.rect[1] - 34.0);
            let w = st.zgeo.iter().find(|b| b.zone == d.from).and_then(|b| b.chips.get(d.index)).map_or(100.0, |c| c[2]);
            st.motion.set(crate::draw::mid("chipx", mod_n(&key)), d.at.0 - w / 2.0 - ox);
            st.motion.set(crate::draw::mid("chipy", mod_n(&key)), d.at.1 - 18.0 - oy);
            st.motion.set(crate::draw::mid("chipghost", mod_n(&key)), 0.0);
        }
    }
    let d = ZDrag { key: key.clone(), ..d };
    match &target {
        Some(b) if b.zone == 7 => {
            z[7].push(d.key.clone());
            let f = ((d.at.0 - (b.rect[0] + 16.0)) / (b.rect[2] - 32.0).max(1.0)).clamp(0.0, 1.0);
            free_at.insert(d.key.clone(), serde_json::json!((f as f64 * 1000.0).round() / 1000.0));
        }
        Some(b) if b.zone < 7 => {
            // (its place among them: after every one that's before the pointer, a row at a time)
            let mut i = drop_place(b, d.at);
            if b.zone == d.from && d.index < i { i -= 1; }
            let l = &mut z[b.zone];
            l.insert(i.min(l.len()), d.key.clone());
        }
        _ => { if d.from == 8 { return Do::Nothing; } }
    }
    let mut m = serde_json::Map::new();
    for (k, list) in ZONES.iter().zip(&z) { m.insert(k.to_string(), serde_json::json!(list)); }
    Do::Write("bar:zones", serde_json::json!({ "modules": m, "freeAt": free_at }))
}

// ── drawing ──

pub(crate) struct Tones { pub text: Color, pub sub: Color, pub accent: Color, pub on_accent: Color, pub container: Color, pub high: Color, pub control: Color, pub acc_box: Color, pub on_acc_box: Color, pub frame: Color, pub ring: Color, pub low: Color }
pub(crate) fn tones(p: &Painter) -> Tones {
    let c = &p.colors;
    let f = c.frame();
    Tones { text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), container: c.m("surface_container", (20, 20, 20), 1.0),
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), acc_box: c.m("primary_container", (60, 60, 80), 1.0),
        on_acc_box: if c.roles.contains_key("on_primary_container") { c.m("on_primary_container", (230, 230, 230), 1.0) } else { c.text },
        frame: Color::from_rgba(f.red(), f.green(), f.blue(), 1.0).unwrap_or(f), ring: alpha(c.text, 0.14), low: c.m("surface_container_lowest", (16, 16, 20), 1.0) }
}

pub(crate) fn edged(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color, bw: f32, line: Color, s: f32) {
    Painter::outlined(pm, x * s, y * s, w * s, h * s, r * s, fill, bw * s, line);
}

pub(crate) fn wrap(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> {
    let t = crate::i18n::tr(t);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (sp, w) in crate::i18n::units(t) {
        let next = crate::i18n::join(&cur, (sp, w));
        if p.width(&next, px) > room && !cur.is_empty() { out.push(std::mem::take(&mut cur)); cur = w.to_string(); } else { cur = next; }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// one of the page's own parts (`kind`), drawn at (x, y) `w` wide when `pm` is given; how tall it is
#[allow(clippy::too_many_arguments)]
pub fn part(p: &mut Painter, pm: Option<&mut PixmapMut>, kind: &str, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let mut pm = pm;
    if let Some(h) = crate::hudpage::part(p, pm.as_deref_mut(), kind, x, y, w, s, st, hits) { return h; }
    if let Some(h) = crate::pages::part(p, pm.as_deref_mut(), kind, x, y, w, s, st, hits) { return h; }
    let t = tones(p);
    if let Some(text) = kind.strip_prefix("note:") {
        // (Islands: as big as what the rows say under their names)
        let (px, lh) = if crate::prefrail::isl() { (12.0, 17.0) } else { (10.0, 14.0) };
        let lines = wrap(p, text, px * s, (w - 12.0) * s);
        if let Some(pm) = pm.as_deref_mut() { for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + crate::prefrail::in_()) * s, (y + lh / 2.0 + i as f32 * lh) * s, px * s, t.sub, 0); } }
        return lines.len() as f32 * lh;
    }
    if let Some(text) = kind.strip_prefix("label:") {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, text, (x + crate::prefrail::in_()) * s, (y + 10.0) * s, 13.0 * s, t.text, 5); }
        return 20.0;
    }
    let bar = st.v["bar"].clone();
    let spec = crate::island::Spec::of(&st.v);
    let bar_h = spec.height as f32;
    match kind {
        "barstyles" => {
            // the bar's style: five cards, each a little screen with the bar as that style draws it
            let cur = bar["style"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if bar["shape"].as_str() == Some("full") { "fill".into() } else { "island".into() });
            let cw = ((w - 40.0) / 5.0).floor().max(130.0);
            let per_row = (((w + 10.0) / (cw + 10.0)).floor() as usize).max(1);
            let items: [(&'static str, &str, &str); 5] = [("island", "Island", "One pill hanging from the top"), ("fill", "Fill", "A bar along the top edge"), ("frame", "Frame", "The bar and a border round the screen"),
                ("solid", "Solid", "One floating bar"), ("modular", "Modular", "Each section on its own pill")];
            for (i, (id, name, desc)) in items.iter().enumerate() {
                let (cx, cy) = (x + (i % per_row) as f32 * (cw + 10.0), y + (i / per_row) as f32 * 166.0);
                let on = cur == *id;
                let hit = Hit::Set("bar.style", id);
                let hov = st.hover.as_ref() == Some(&hit);
                if let Some(pm) = pm.as_deref_mut() {
                    let lift = if hov && st.pressed.as_ref() != Some(&hit) { -2.0 } else { 0.0 };
                    let cy = cy + lift;
                    edged(pm, cx, cy, cw, 156.0, 22.0, if on { t.acc_box } else if hov { t.high } else { t.container }, if on { 2.0 } else { 1.0 }, if on { t.accent } else { alpha(t.text, 0.06) }, s);
                    // the little screen: a window, and the bar (a miniature: drawn plain in every style)
                    let _plain = crate::draw::plain();
                    // (in from the corners as far as they need (Roundness): the little screen shorter,
                    // the name and words under it kept inside the curve)
                    let pad = crate::draw::pad_in(22.0, cw, 156.0, 10.0);
                    let (mx, my, mw, mh) = (cx + pad, cy + pad, cw - 2.0 * pad, (156.0 - 2.0 * pad - 46.0).clamp(48.0, 78.0));
                    let ny = my + mh + 16.0;
                    Painter::pill(pm, mx * s, my * s, mw * s, mh * s, 18.0 * s, t.low);
                    crate::pages::wall_thumb(pm, &st.v, mx, my, mw, mh, 14.0, s);
                    let (wx, wy) = (if *id == "frame" { 9.0 } else { 8.0 }, if *id == "island" { 18.0 } else { 22.0 });
                    edged(pm, mx + wx, my + wy, mw - 2.0 * wx, mh - wy - if *id == "frame" { 9.0 } else { 7.0 }, 4.0, t.low, 1.0, alpha(t.text, 0.1), s);
                    for (k, c) in [(255u8, 97u8, 89u8), (255, 189, 46), (40, 201, 65)].iter().enumerate() { Painter::pill(pm, (mx + wx + 5.0 + k as f32 * 6.0) * s, (my + wy + 4.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, crate::draw::c(c.0, c.1, c.2, 204)); }
                    for k in 0..3 { Painter::pill(pm, (mx + wx + 6.0) * s, (my + wy + 13.0 + k as f32 * 6.5) * s, (if k % 2 == 1 { 0.45 } else { 0.65 }) * (mw - 40.0).min(120.0) * s, 2.5 * s, 1.25 * s, alpha(t.text, 0.15)); }
                    // (the marks on the bar: a dot and a line, a line in the middle, three dots)
                    let bits = |pm: &mut PixmapMut, bx: f32, by: f32, bw: f32, bh: f32, part: &str| {
                        let u = bh;
                        if part == "all" || part == "left" {
                            let lx = if part == "all" { bx + u * 0.5 } else { bx + (bw - u * 2.4) / 2.0 };
                            Painter::pill(pm, lx * s, (by + (bh - u * 0.55) / 2.0) * s, u * 0.55 * s, u * 0.55 * s, u * 0.275 * s, t.accent);
                            Painter::pill(pm, (lx + u * 0.8) * s, (by + (bh - u * 0.32) / 2.0) * s, u * 1.6 * s, u * 0.32 * s, u * 0.16 * s, alpha(t.text, 0.75));
                        }
                        if part == "all" || part == "middle" { Painter::pill(pm, (bx + (bw - u * 1.8) / 2.0) * s, (by + (bh - u * 0.32) / 2.0) * s, u * 1.8 * s, u * 0.32 * s, u * 0.16 * s, alpha(t.text, 0.5)); }
                        if part == "all" || part == "right" {
                            let total = 3.0 * u * 0.3 + 2.0 * u * 0.22;
                            let rx = if part == "all" { bx + bw - total - u * 0.5 } else { bx + (bw - total) / 2.0 };
                            for k in 0..3 { Painter::pill(pm, (rx + k as f32 * u * 0.52) * s, (by + (bh - u * 0.3) / 2.0) * s, u * 0.3 * s, u * 0.3 * s, u * 0.15 * s, alpha(t.text, 0.7)); }
                        }
                    };
                    match *id {
                        "island" => { let bw = (mw - 24.0).min(96.0); Painter::pill(pm, (mx + (mw - bw) / 2.0) * s, my * s, bw * s, 14.0 * s, 7.0 * s, t.frame); Painter::pill(pm, (mx + (mw - bw) / 2.0) * s, my * s, bw * s, 7.0 * s, 0.0, t.frame); bits(pm, mx + (mw - bw) / 2.0, my + 2.0, bw, 11.0, "all"); }
                        "fill" | "frame" => {
                            if *id == "frame" { Painter::pill(pm, mx * s, my * s, mw * s, mh * s, 18.0 * s, t.frame); Painter::pill(pm, (mx + 4.0) * s, (my + 14.0) * s, (mw - 8.0) * s, (mh - 18.0) * s, 6.0 * s, t.low);
                                // (the wallpaper inside the border, as on the other cards: the border's fill had covered it, and the middle was black)
                                crate::pages::wall_thumb(pm, &st.v, mx + 4.0, my + 14.0, mw - 8.0, mh - 18.0, 6.0, s);
                                edged(pm, mx + wx, my + wy, mw - 2.0 * wx, mh - wy - 9.0, 4.0, t.low, 1.0, alpha(t.text, 0.1), s);
                                // (the window's buttons and lines again: the border's fill went over the first ones)
                                for (k, c) in [(255u8, 97u8, 89u8), (255, 189, 46), (40, 201, 65)].iter().enumerate() { Painter::pill(pm, (mx + wx + 5.0 + k as f32 * 6.0) * s, (my + wy + 4.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, crate::draw::c(c.0, c.1, c.2, 204)); }
                                for k in 0..3 { Painter::pill(pm, (mx + wx + 6.0) * s, (my + wy + 13.0 + k as f32 * 6.5) * s, (if k % 2 == 1 { 0.45 } else { 0.65 }) * (mw - 40.0).min(120.0) * s, 2.5 * s, 1.25 * s, alpha(t.text, 0.15)); } }
                            else { Painter::pill(pm, mx * s, my * s, mw * s, 28.0 * s, 18.0 * s, t.frame); Painter::pill(pm, mx * s, (my + 14.0) * s, mw * s, 14.0 * s, 0.0, t.low); }
                            bits(pm, mx, my + 2.0, mw, 11.0, "all");
                        }
                        "solid" => { edged(pm, mx + 5.0, my + 5.0, mw - 10.0, 13.0, 6.5, t.frame, 1.0, alpha(t.text, 0.08), s); bits(pm, mx + 6.0, my + 6.0, mw - 12.0, 11.0, "all"); }
                        _ => { for (part, px_, pw_) in [("left", 5.0, 38.0), ("middle", (mw - 30.0) / 2.0, 30.0), ("right", mw - 35.0, 30.0)] { edged(pm, mx + px_, my + 5.0, pw_, 13.0, 6.5, t.frame, 1.0, alpha(t.text, 0.08), s); bits(pm, mx + px_ + 1.0, my + 6.0, pw_ - 2.0, 11.0, part); } }
                    }
                    // (the one picked: its outline alone. A tick in a disc sat over its little screen's corner too)
                    let tx = cx + pad.max(12.0);
                    p.text_k(pm, name, tx * s, ny * s, 12.0 * s, if on { t.on_acc_box } else { t.text }, 5);
                    for (k, l) in wrap(p, desc, 9.0 * s, (cw - 2.0 * pad.max(12.0)) * s).iter().take(2).enumerate() { p.text_k(pm, l, tx * s, (ny + 16.0 + k as f32 * 12.0) * s, 9.0 * s, t.sub, 0); }
                }
                hits.push((cx, cy, cw, 156.0, hit));
            }
            (items.len().div_ceil(per_row)) as f32 * 166.0 - 10.0
        }
        "modtabs" => {
            // the modules with settings of their own: the one shown picked, a dot on those on the bar
            let cur = tab_of(&st.v);
            let used: Vec<String> = zones(&st.v).into_iter().flatten().map(|m| kind_of(&m).to_string()).collect();
            let ws: Vec<f32> = TABS.iter().map(|m| p.width_k(m.1, 12.0 * s, if cur == m.0 { 5 } else { 0 }) / s + 17.0 + 6.0 + if used.iter().any(|u| u == m.0) { 12.0 } else { 0.0 } + 26.0).collect();
            let (at, fh) = flow(&ws, w, 6.0, 36.0);
            for ((m, a), cw) in TABS.iter().zip(&at).zip(&ws) {
                let on = cur == m.0;
                let hit = Hit::Set("settings.barModuleTab", m.0);
                let (cx, cy) = (x + a.0, y + a.1);
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, cx * s, cy * s, cw * s, 36.0 * s, 10.0 * s, if on { t.acc_box } else if st.hover.as_ref() == Some(&hit) { t.control } else { t.high });
                    glyph_f(p, pm, m.2, cx + 13.0 + 8.5, cy + 18.0, 17.0, if on { t.on_acc_box } else { t.accent }, s, on);
                    let end = p.text_k(pm, m.1, (cx + 13.0 + 23.0) * s, (cy + 18.0) * s, 12.0 * s, if on { t.on_acc_box } else { t.text }, if on { 5 } else { 0 }) / s;
                    if used.iter().any(|u| u == m.0) { Painter::pill(pm, (end + 6.0) * s, (cy + 15.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, if on { t.on_acc_box } else { t.accent }); }
                }
                hits.push((cx, cy, *cw, 36.0, hit));
            }
            fh
        }
        "samples:clock" | "samples:ws" => {
            // each theme or style on a little bar, as the module would draw it
            let clock = kind == "samples:clock";
            let opts: &[(&'static str, &str)] = if clock { &[("digital", "Digital"), ("pill", "Pill"), ("segment", "Segment"), ("flip", "Flip"), ("dots", "Dots"), ("analog", "Analog"), ("words", "Words"), ("binary", "Binary")] }
                else { &[("pills", "Pills"), ("dots", "Dots"), ("lines", "Lines"), ("rings", "Rings"), ("squares", "Squares"), ("numbers", "Numbers"), ("letters", "Letters"), ("roman", "Roman numerals"), ("numberPills", "Numbered pill"), ("bubbles", "Bubbles"), ("stars", "Stars"), ("stockings", "Stockings")] };
            let cur = if clock { bar["clock"]["theme"].as_str().unwrap_or("digital").to_string() } else { ws_tile(&bar).to_string() };
            let d = crate::island::Data::sample();
            let specs: Vec<crate::island::Spec> = opts.iter().map(|o| { let mut sp = spec.clone(); if clock { sp.opts["clock"]["theme"] = o.0.into(); } else { ws_tile_spec(&mut sp.opts, o.0); } sp }).collect();
            let module = if clock { "clock" } else { "workspaces" };
            let widths: Vec<f32> = specs.iter().map(|sp| crate::island::sample(p, None, module, 0.0, 0.0, 1.0, sp, &d)).collect();
            let ws: Vec<f32> = widths.iter().map(|mw| (mw + if clock { 44.0 } else { 28.0 }).max(120.0)).collect();
            let ch = bar_h + 46.0;
            let (at, fh) = flow(&ws, w, 8.0, ch);
            for (i, (o, a)) in opts.iter().zip(&at).enumerate() {
                let on = cur == o.0;
                let hit = Hit::Set(if clock { "bar.clock.theme" } else { "ws:tile" }, o.0);
                let (cx, cy, cw) = (x + a.0, y + a.1, ws[i]);
                if let Some(pm) = pm.as_deref_mut() {
                    edged(pm, cx, cy, cw, ch, 10.0, if on { t.acc_box } else if st.hover.as_ref() == Some(&hit) { t.high } else { t.container }, if on { 2.0 } else { 0.0 }, t.accent, s);
                    Painter::pill(pm, (cx + 8.0) * s, (cy + 8.0) * s, (cw - 16.0) * s, bar_h * s, bar_h / 2.0 * s, t.frame);
                    crate::island::sample(p, Some(pm), module, (cx + (cw - widths[i]) / 2.0) * s, (cy + 8.0 + bar_h / 2.0) * s, s, &specs[i], &d);
                    let tw = p.width_k(o.1, 11.0 * s, if on { 5 } else { 0 }) / s;
                    p.text_k(pm, o.1, (cx + (cw - tw) / 2.0) * s, (cy + ch - 16.0) * s, 11.0 * s, if on { t.on_acc_box } else { t.text }, if on { 5 } else { 0 });
                }
                hits.push((cx, cy, cw, ch, hit));
            }
            fh
        }
        "deskmenu" => menu_editor(p, pm, x, y, w, s, st, hits),
        "edgemenus" => crate::edgepage::editor(p, pm, x, y, w, s, st, hits),
        "trayorder" => tray_editor(p, pm, x, y, w, s, st, hits),
        "zones" => {
            let (boxes, h) = layout(p, &st.v, w, s);
            let over = zone_over(st);
            let dragging = st.zdrag.as_ref().filter(|d| d.moved).cloned();
            // (the tray's apps' boxes, on this page too, kept)
            st.zgeo.retain(|b| b.zone >= 30);
            st.zgeo.extend(boxes.iter().map(|b| ZBox { zone: b.zone, rect: [b.rect[0] + x, b.rect[1] + y, b.rect[2], b.rect[3]], chips: b.chips.iter().map(|c| [c[0] + x, c[1] + y, c[2], c[3]]).collect() }));
            if let Some(pm) = pm.as_deref_mut() {
                for (i, l) in wrap(p, "Drag the modules where you want them on the bar. Drag one off the bar to take it away, or from below onto the bar to add it (the same one twice or more: two power buttons, three visualisers). Click one to see its settings.", 11.0 * s, w * s).iter().enumerate() {
                    p.text_k(pm, l, x * s, (y + 8.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0);
                }
                // (the bar itself, behind its five zones)
                if let (Some(a), Some(b)) = (boxes.iter().find(|b| b.zone == 1), boxes.iter().find(|b| b.zone == 5)) {
                    Painter::pill(pm, x * s, (y + a.rect[1] - 8.0) * s, w * s, (a.rect[3] + 16.0) * s, 18.0 * s, t.frame);
                    let _ = b;
                }
            }
            for b in &boxes {
                let (bx, by, bw, bh) = (x + b.rect[0], y + b.rect[1], b.rect[2], b.rect[3]);
                let hot = over == Some(b.zone);
                let list = zone_list(&st.v, b.zone);
                if let Some(pm) = pm.as_deref_mut() {
                    // (lighting up as a module's carried over it, and going out after)
                    let hk = st.motion.to(crate::draw::mid("zonehot", b.zone), hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
                    edged(pm, bx, by, bw, bh, 14.0, crate::draw::lerp(t.container, crate::draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, crate::draw::lerp(t.ring, t.accent, hk), s);
                    let label = match b.zone { 0 => "Outside the bar, left", 6 => "Outside the bar, right", 1 => "Left", 3 => "Middle", 5 => "Right", 2 | 4 => "Between",
                        7 => "Anywhere along the bar: drop a module where you want it, drag it along to move it",
                        _ => if dragging.as_ref().is_some_and(|d| d.from != 8) { "Drop here to take it off the bar" } else { "All modules: drag one onto the bar to add it, as many of each as you like" } };
                    p.text_k(pm, label, (bx + 12.0) * s, (by + if b.zone == 8 { 16.0 } else { 13.0 }) * s, 10.0 * s, t.sub, 0);
                    if b.zone == 7 {
                        // the track, with marks at its quarters
                        Painter::pill(pm, (bx + 16.0) * s, (by + 55.0) * s, (bw - 32.0) * s, 2.0 * s, 1.0 * s, t.ring);
                        for f in [0.25f32, 0.5, 0.75] { let hh = if f == 0.5 { 14.0 } else { 8.0 }; Painter::pill(pm, (bx + 16.0 + (bw - 32.0) * f - 1.0) * s, (by + 56.0 - hh / 2.0) * s, 2.0 * s, hh * s, 1.0 * s, t.ring); }
                    }
                    if list.is_empty() {
                        let msg = if b.zone == 8 { "Everything is on the bar" } else { "Drop modules here" };
                        if b.zone == 8 { p.text_k(pm, msg, (bx + 12.0) * s, (by + 38.0) * s, 11.0 * s, t.sub, 0); }
                        else if !hot { let tw = p.width(msg, 11.0 * s) / s; if tw < bw - 8.0 { p.text_k(pm, msg, (bx + (bw - tw) / 2.0) * s, (by + bh / 2.0 + 8.0) * s, 11.0 * s, t.sub, 0); } }
                    }
                }
                zone_chips(p, pm.as_deref_mut(), b, &list, b.zone == 8, x, y, s, st, &t, dragging.as_ref(), hits);
            }
            h
        }
        "dockzones" => dock_editor(p, pm, x, y, w, s, st, hits),
        _ => {
            // a module by itself on a little bar, twice its size
            let Some(module) = kind.strip_prefix("modpreview:") else { return 0.0 };
            let h = bar_h * 2.0 + 40.0;
            let d = crate::island::Data::sample();
            let mw = crate::island::sample(p, None, module, 0.0, 0.0, 1.0, &spec, &d);
            if let Some(pm) = pm.as_deref_mut() {
                let (ow, oc) = crate::draw::outline(t.text, t.accent);
                edged(pm, x, y, w, h, 16.0, t.container, ow, oc, s);
                if mw > 2.0 {
                    let bw = (mw + 16.0) * 2.0;
                    Painter::pill(pm, (x + (w - bw) / 2.0) * s, (y + 20.0) * s, bw * s, bar_h * 2.0 * s, bar_h * s, t.frame);
                    crate::island::sample(p, Some(pm), module, (x + (w - mw * 2.0) / 2.0) * s, (y + 20.0 + bar_h) * s, s * 2.0, &spec, &d);
                } else { let msg = "Nothing to show right now"; let tw = p.width(msg, 11.0 * s) / s; p.text_k(pm, msg, (x + (w - tw) / 2.0) * s, (y + h / 2.0) * s, 11.0 * s, t.sub, 0); }
                p.text_k(pm, "Twice its real size", (x + 8.0) * s, (y + h - 12.0) * s, 9.0 * s, t.sub, 0);
            }
            h
        }
    }
}

/// a zone's chips (the Bar's editor and the Dock's); `all`: the box of every module there is
#[allow(clippy::too_many_arguments)]
fn zone_chips(p: &mut Painter, mut pm: Option<&mut PixmapMut>, b: &ZBox, list: &[String], all: bool, x: f32, y: f32, s: f32, st: &mut Prefs, t: &Tones, dragging: Option<&ZDrag>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    for (k, (c, id)) in b.chips.iter().zip(list).enumerate() {
        let (mut cx, mut cy, cw) = (x + c[0], y + c[1], c[2]);
        let moving = dragging.is_some_and(|d| d.from == b.zone && d.index == k);
        let hit = Hit::Chip(b.zone, k);
        if let Some(pm) = pm.as_deref_mut() {
            // (put somewhere else, or the ones beside it making room: it glides there,
            // a touch past and back; its place in the editor, so scrolling the page moves it at once)
            // (the box of all of them has its own: the same module's on the bar too)
            let n = mod_n(id) + if all { 5000 } else { 0 };
            cx = x + st.motion.to(crate::draw::mid("chipx", n), c[0], 380.0, crate::draw::SPRINGY);
            cy = y + st.motion.to(crate::draw::mid("chipy", n), c[1], 380.0, crate::draw::SPRINGY);
            // (the one being carried: left faint where it was; under the pointer: lit)
            let a = 1.0 - 0.7 * st.motion.to(crate::draw::mid("chipghost", n), moving as u8 as f32, 140.0, crate::draw::OUT_CUBIC);
            let hov = st.hover.as_ref() == Some(&hit) && dragging.is_none();
            let hk = st.motion.to(crate::draw::mid("chiphov", n), hov as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
            let base = if all { t.control } else { t.high };
            edged(pm, cx, cy, cw, 36.0, 10.0, alpha(crate::draw::lerp(base, crate::draw::lerp(t.high, t.text, 0.08), hk), a), 1.0, alpha(t.ring, a), s);
            glyph_f(p, pm, mod_name(id).1, cx + 12.0 + 8.5, cy + 18.0, 17.0, alpha(t.accent, a), s, false);
            let label = p.fit(&chip_label(id), 12.0 * s, 0, (cw - 12.0 - 23.0 - 10.0) * s);
            p.text_k(pm, &label, (cx + 12.0 + 23.0) * s, (cy + 18.0) * s, 12.0 * s, alpha(t.text, a), 0);
        }
        hits.push((cx, cy, cw, 36.0, hit));
    }
}

// ── the dock's modules (Settings → Dock → Modules): dragged about as the bar's are. Zones 10 before
// the apps, 11 after them, 12 every module there is ──

const D_ALL: usize = 12;
/// what's offered for the dock: the bar's modules, less the apps and the start button, which the dock
/// has itself
fn dock_pool(z: &[Vec<String>]) -> Vec<String> { pool(z).into_iter().filter(|m| !DOCK_NOT.contains(&m.as_str())).collect() }
const DOCK_NOT: &[&str] = &["taskbar", "start"];

fn dock_editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let z = dock_zones(&st.v);
    let all = dock_pool(&z);
    let words = crate::i18n::tr("The bar's modules, on the dock too: drag them before or after your apps, and back here to take them off. They look as they're set up for the bar; click one to see its settings.");
    let lines = wrap(p, words, 11.0 * s, w * s);
    let top = 8.0 + lines.len() as f32 * 15.0;
    // (the dock itself behind its two zones, the apps between them)
    let apps_w = 92.0f32;
    let zw = (w - 16.0 - apps_w - 12.0) / 2.0;
    let mut boxes = Vec::new();
    let mut zh = 64.0f32;
    for (i, l) in z.iter().enumerate() {
        let ws: Vec<f32> = l.iter().map(|m| chip_w(p, m, s).min(zw - 16.0)).collect();
        let (at, fh) = flow(&ws, zw - 16.0, 6.0, 36.0);
        zh = zh.max(fh + 34.0);
        let bx = 8.0 + i as f32 * (zw + apps_w + 12.0);
        boxes.push(ZBox { zone: 10 + i, rect: [bx, top + 8.0, zw, 0.0], chips: at.iter().zip(&ws).map(|(a, cw)| [bx + 8.0 + a.0, top + 32.0 + a.1, *cw, 36.0]).collect() });
    }
    for b in &mut boxes { b.rect[3] = zh; }
    let ay = top + zh + 26.0;
    let ws: Vec<f32> = all.iter().map(|m| chip_w(p, m, s)).collect();
    let (at, fh) = flow(&ws, w - 16.0, 6.0, 36.0);
    let th = fh.max(20.0) + 40.0;
    st.dock_top = top + 8.0;
    boxes.push(ZBox { zone: D_ALL, rect: [0.0, ay, w, th], chips: at.iter().zip(&ws).map(|(a, cw)| [8.0 + a.0, ay + 30.0 + a.1, *cw, 36.0]).collect() });
    let over = zone_over(st);
    let dragging = st.zdrag.as_ref().filter(|d| d.moved).cloned();
    st.zgeo = boxes.iter().map(|b| ZBox { zone: b.zone, rect: [b.rect[0] + x, b.rect[1] + y, b.rect[2], b.rect[3]], chips: b.chips.iter().map(|c| [c[0] + x, c[1] + y, c[2], c[3]]).collect() }).collect();
    if let Some(pm) = pm.as_deref_mut() {
        for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, x * s, (y + 8.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0); }
        Painter::pill(pm, x * s, (y + top) * s, w * s, (zh + 16.0) * s, 18.0 * s, t.frame);
        // (the apps: three stand-ins and their name)
        let (mx, my) = (x + w / 2.0, y + top + 8.0 + zh / 2.0);
        for k in 0..3 { edged(pm, mx - 41.0 + k as f32 * 29.0, my - 20.0, 24.0, 24.0, 8.0, t.high, 1.0, t.ring, s); }
        let l = p.fit(crate::i18n::tr("Your apps"), 10.0 * s, 0, (apps_w - 4.0) * s);
        let tw = p.width(&l, 10.0 * s) / s;
        p.text_k(pm, &l, (mx - tw / 2.0) * s, (my + 16.0) * s, 10.0 * s, t.sub, 0);
    }
    for b in &boxes {
        let (bx, by, bw, bh) = (x + b.rect[0], y + b.rect[1], b.rect[2], b.rect[3]);
        let hot = over == Some(b.zone);
        let list = if b.zone == D_ALL { &all } else { &z[b.zone - 10] };
        if let Some(pm) = pm.as_deref_mut() {
            let hk = st.motion.to(crate::draw::mid("zonehot", b.zone), hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
            edged(pm, bx, by, bw, bh, 14.0, crate::draw::lerp(t.container, crate::draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, crate::draw::lerp(t.ring, t.accent, hk), s);
            let label = crate::i18n::tr(match b.zone { 10 => "Before the apps", 11 => "After the apps",
                _ => if dragging.as_ref().is_some_and(|d| d.from != D_ALL) { "Drop here to take it off the dock" } else { "All modules: drag one onto the dock to add it, as many of each as you like" } });
            let label = p.fit(label, 10.0 * s, 0, (bw - 24.0) * s);
            p.text_k(pm, &label, (bx + 12.0) * s, (by + if b.zone == D_ALL { 16.0 } else { 13.0 }) * s, 10.0 * s, t.sub, 0);
            if list.is_empty() && !hot {
                let msg = crate::i18n::tr("Drop modules here");
                let tw = p.width(msg, 11.0 * s) / s;
                if tw < bw - 8.0 { p.text_k(pm, msg, (bx + (bw - tw) / 2.0) * s, (by + bh / 2.0 + 8.0) * s, 11.0 * s, t.sub, 0); }
            }
        }
        zone_chips(p, pm.as_deref_mut(), b, list, b.zone == D_ALL, x, y, s, st, &t, dragging.as_ref(), hits);
    }
    ay + th
}

/// the place among a zone's chips a drop at (x, y) goes: after every one that's before the pointer,
/// a row at a time
fn drop_place(b: &ZBox, (x, y): (f32, f32)) -> usize {
    b.chips.iter().filter(|c| { let (cx, cy) = (c[0] + c[2] / 2.0, c[1] + c[3] / 2.0); cy < y - c[3] / 2.0 || ((cy - y).abs() <= c[3] / 2.0 && cx < x) }).count()
}

fn dock_release(st: &mut Prefs, d: ZDrag) -> crate::prefs::Do {
    use crate::prefs::Do;
    if !d.moved {
        let kind = kind_of(&d.key);
        let tab = if kind == "power" && d.from < D_ALL { d.key.as_str() } else { kind };
        return if kind == "osk" || TABS.iter().any(|t| t.0 == kind) { Do::Write("dock:chip", tab.into()) } else { Do::Nothing };
    }
    let mut z = dock_zones(&st.v);
    let target = zone_at(st, d.at.0, d.at.1).filter(|b| b.zone < D_ALL).cloned();
    if target.is_none() && d.from == D_ALL { return Do::Nothing; }
    if d.from < D_ALL && d.index < z[d.from - 10].len() { z[d.from - 10].remove(d.index); }
    let key = if d.from == D_ALL { fresh_id(&z, &d.key) } else { d.key.clone() };
    // (let go: its chip glides to its place from where the pointer left it)
    if let (Some(b), Some(g)) = (&target, st.zgeo.iter().find(|b| b.zone == D_ALL)) {
        let w = st.zgeo.iter().find(|b| b.zone == d.from).and_then(|b| b.chips.get(d.index)).map_or(100.0, |c| c[2]);
        let top = st.zgeo.iter().find(|q| q.zone == 10).map_or(b.rect[1], |q| q.rect[1]);
        // (zone 10 sits 8 in, and `lines` and 8 down: the editor's own corner)
        let (ox, oy) = (g.rect[0], top - st.dock_top);
        st.motion.set(crate::draw::mid("chipx", mod_n(&key)), d.at.0 - w / 2.0 - ox);
        st.motion.set(crate::draw::mid("chipy", mod_n(&key)), d.at.1 - 18.0 - oy);
        st.motion.set(crate::draw::mid("chipghost", mod_n(&key)), 0.0);
    }
    if let Some(b) = &target {
        let mut i = drop_place(b, d.at);
        if b.zone == d.from && d.index < i { i -= 1; }
        let l = &mut z[b.zone - 10];
        l.insert(i.min(l.len()), key);
    }
    Do::Write("dock.modules", serde_json::json!({ "before": z[0], "after": z[1] }))
}

// ── the desktop's right-click menu, as it looks: its tiles and rows dragged about (zones 20, 21),
// out of it and into it from what's not in it (28) ──

/// the page: the menu itself to arrange, and a way back to the menu it comes with
pub fn menu_rows() -> Vec<&'static Row> {
    let make = |r: Row| crate::prefs::intern_row(r);
    static RESET: &[Btn] = &[Btn { label: "Back to the default menu", icon: "restart_alt", act: "desktop.menu.reset", primary: false, danger: false }];
    vec![
        make(Row { page: "DeskMenu", key: "", def: Lit::Null, icon: "", title: "Right-click menu", desc: "", ctl: Ctl::Head, show: Show::Always }),
        make(Row { page: "DeskMenu", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom("deskmenu"), show: Show::Always }),
        make(Row { page: "DeskMenu", key: "", def: Lit::Null, icon: "restart_alt", title: "Start over", desc: "The menu Monolith comes with", ctl: Ctl::Buttons(RESET), show: Show::Always }),
    ]
}

/// Desktop → Start button logo: the logos to pick from (pages.rs: start_logos)
pub fn logo_rows() -> Vec<&'static Row> {
    let make = |r: Row| crate::prefs::intern_row(r);
    vec![
        make(Row { page: "StartLogo", key: "", def: Lit::Null, icon: "", title: "Start button logo", desc: "", ctl: Ctl::Head, show: Show::Always }),
        make(Row { page: "StartLogo", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom("startlogo"), show: Show::Always }),
    ]
}

/// a menu item's name and icon (a line between rows: "Divider")
fn menu_name(key: &str) -> (&'static str, &'static str) {
    if key == "sep" { return ("Divider", "horizontal_rule"); }
    crate::menu::desk_item(key).map_or(("?", "help"), |d| (d.1, d.2))
}
/// a menu chip's own number, for its glides (the lines by their place)
fn menu_n(zone: usize, key: &str, k: usize) -> usize {
    if key == "sep" { return 700 + zone * 40 + k; }
    600 + crate::menu::DESK_ITEMS.iter().position(|d| d.0 == key).unwrap_or(0)
}

const MW: f32 = 280.0;
const MTW: f32 = (MW - 24.0 - 18.0) / 4.0;

/// where everything goes, from (0, 0) in `w`: the zones and their chips, the menu's box, how tall
fn menu_layout(p: &mut Painter, v: &Value, w: f32, s: f32) -> (Vec<ZBox>, [f32; 4], f32) {
    let (t, r) = crate::menu::desk_layout(v);
    let top = 52.0;
    let mut boxes = Vec::new();
    // tiles, four to a row
    let trows = t.len().div_ceil(4).max(1) as f32;
    let chips: Vec<[f32; 4]> = (0..t.len()).map(|i| [12.0 + (i % 4) as f32 * (MTW + 6.0), top + (i / 4) as f32 * 66.0, MTW, 60.0]).collect();
    boxes.push(ZBox { zone: 20, rect: [6.0, top - 6.0, MW - 12.0, trows * 66.0 + 6.0], chips });
    // rows under them
    let ry = top + trows * 66.0 + 10.0;
    let mut yy = ry;
    let chips: Vec<[f32; 4]> = r.iter().map(|k| { let h = if k == "sep" { 14.0 } else { 36.0 }; let c = [6.0, yy, MW - 12.0, h]; yy += h; c }).collect();
    let rh = (yy - ry).max(36.0);
    boxes.push(ZBox { zone: 21, rect: [6.0, ry - 4.0, MW - 12.0, rh + 8.0], chips });
    let menu = [0.0, top - 12.0, MW, ry + rh + 12.0 - (top - 12.0)];
    // what's not in it: beside the menu when there's room, else under it
    let unused = zone_list(v, 28);
    let side = w >= MW + 24.0 + 220.0;
    let (tx, ty, tw) = if side { (MW + 24.0, menu[1], w - MW - 24.0) } else { (0.0, menu[1] + menu[3] + 12.0, w) };
    let ws: Vec<f32> = unused.iter().map(|k| (p.width(menu_name(k).0, 12.0 * s) / s + 47.0).min(tw - 16.0)).collect();
    let (at, fh) = flow(&ws, tw - 16.0, 6.0, 36.0);
    let th = (fh + 40.0).max(if side { menu[3] } else { 0.0 });
    boxes.push(ZBox { zone: 28, rect: [tx, ty, tw, th], chips: at.iter().zip(&ws).map(|(a, cw)| [tx + 8.0 + a.0, ty + 30.0 + a.1, *cw, 36.0]).collect() });
    let h = (menu[1] + menu[3]).max(ty + th);
    (boxes, menu, h)
}

/// let go of a menu item: put where it was dropped (its place among the others there), taken out
/// of the menu (dropped on what's not in it), or nothing (a line can't be a tile)
fn menu_release(st: &mut Prefs, d: ZDrag) -> crate::prefs::Do {
    use crate::prefs::Do;
    if !d.moved { return Do::Nothing; }
    let Some(b) = zone_at(st, d.at.0, d.at.1).cloned().filter(|b| b.zone >= 20) else { return Do::Nothing };
    if (b.zone == 20 && d.key == "sep") || (b.zone == 28 && d.from == 28) { return Do::Nothing; }
    let (mut t, mut r) = crate::menu::desk_layout(&st.v);
    match d.from { 20 if d.index < t.len() => { t.remove(d.index); } 21 if d.index < r.len() => { r.remove(d.index); } _ => {} }
    if b.zone != 28 {
        // (its place: after every one before the pointer; rows by height alone, tiles a row at a time)
        let mut i = b.chips.iter().filter(|c| { let (cx, cy) = (c[0] + c[2] / 2.0, c[1] + c[3] / 2.0); if b.zone == 21 { cy < d.at.1 } else { cy < d.at.1 - c[3] / 2.0 || ((cy - d.at.1).abs() <= c[3] / 2.0 && cx < d.at.0) } }).count();
        if b.zone == d.from && d.index < i { i -= 1; }
        let l = if b.zone == 20 { &mut t } else { &mut r };
        l.insert(i.min(l.len()), d.key.clone());
    }
    Do::Write("desktop.menu", serde_json::json!({ "tiles": t, "rows": r }))
}

/// the editor: the menu as it looks (tiles and rows to drag about) and what's not in it
#[allow(clippy::too_many_arguments)]
fn menu_editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let (boxes, menu, h) = menu_layout(p, &st.v, w, s);
    let over = zone_over(st);
    let dragging = st.zdrag.as_ref().filter(|d| d.moved).cloned();
    st.zgeo = boxes.iter().map(|b| ZBox { zone: b.zone, rect: [b.rect[0] + x, b.rect[1] + y, b.rect[2], b.rect[3]], chips: b.chips.iter().map(|c| [c[0] + x, c[1] + y, c[2], c[3]]).collect() }).collect();
    if let Some(pm) = pm.as_deref_mut() {
        for (i, l) in wrap(p, "This is your desktop's right-click menu. Drag tiles and rows to move them, drag one out to take it away, or drag one in from the side to add it. Shut down, Reboot and Log out are held a second to use.", 11.0 * s, w * s).iter().enumerate() {
            p.text_k(pm, l, x * s, (y + 8.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0);
        }
        // (the menu's own box, as it opens on the desktop)
        let panel = p.colors.panel;
        Painter::outlined(pm, (x + menu[0]) * s, (y + menu[1]) * s, menu[2] * s, menu[3] * s, 18.0 * s, panel, s, crate::draw::rim(p.colors.edge, panel));
        let (ry, ty) = (boxes[1].rect[1], boxes[0].rect[1] + boxes[0].rect[3]);
        crate::draw::divider(pm, (x + 14.0) * s, (y + (ty + ry) / 2.0 + 1.0) * s, (MW - 28.0) * s, s, p.colors.soft);
    }
    let red = p.colors.m("error", (255, 110, 110), 1.0);
    for b in &boxes {
        let (bx, by, bw, bh) = (x + b.rect[0], y + b.rect[1], b.rect[2], b.rect[3]);
        let hot = over == Some(b.zone) && !(b.zone == 20 && dragging.as_ref().is_some_and(|d| d.key == "sep"));
        let list = zone_list(&st.v, b.zone);
        if let Some(pm) = pm.as_deref_mut() {
            let hk = st.motion.to(crate::draw::mid("zonehot", b.zone), hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
            if b.zone == 28 {
                edged(pm, bx, by, bw, bh, 14.0, crate::draw::lerp(t.container, crate::draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, crate::draw::lerp(t.ring, t.accent, hk), s);
                let label = if dragging.as_ref().is_some_and(|d| d.from != 28) { "Drop here to take it out of the menu" } else { "Not in the menu (drag one in to add it)" };
                p.text_k(pm, label, (bx + 12.0) * s, (by + 16.0) * s, 10.0 * s, t.sub, 0);
            } else if hk > 0.01 {
                // (a place in the menu lit as something's carried over it)
                Painter::outlined(pm, bx * s, by * s, bw * s, bh * s, 12.0 * s, alpha(t.accent, 0.08 * hk), (1.0 + hk) * s, alpha(t.accent, hk));
            }
            if list.is_empty() && b.zone != 28 {
                let msg = if b.zone == 20 { "Drop items here for tiles" } else { "Drop items here for rows" };
                let tw = p.width(msg, 11.0 * s) / s;
                p.text_k(pm, msg, (bx + (bw - tw) / 2.0) * s, (by + bh / 2.0 + 4.0) * s, 11.0 * s, t.sub, 0);
            }
        }
        for (k, (c, key)) in b.chips.iter().zip(&list).enumerate() {
            let n = menu_n(b.zone, key, k);
            let (mut cx, mut cy, cw, ch) = (x + c[0], y + c[1], c[2], c[3]);
            let moving = dragging.as_ref().is_some_and(|d| d.from == b.zone && d.index == k);
            let hit = Hit::Chip(b.zone, k);
            if let Some(pm) = pm.as_deref_mut() {
                cx = x + st.motion.to(crate::draw::mid("chipx", n), c[0], 380.0, crate::draw::SPRINGY);
                cy = y + st.motion.to(crate::draw::mid("chipy", n), c[1], 380.0, crate::draw::SPRINGY);
                let a = 1.0 - 0.7 * st.motion.to(crate::draw::mid("chipghost", n), moving as u8 as f32, 140.0, crate::draw::OUT_CUBIC);
                let hov = st.hover.as_ref() == Some(&hit) && dragging.is_none();
                let hk = st.motion.to(crate::draw::mid("chiphov", n), hov as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
                let (name, icon) = menu_name(key);
                let off = key == "poweroff";
                match b.zone {
                    20 => {
                        // a tile, as the menu has it
                        let word = crate::menu::desk_item(key).map_or(name, |d| d.3);
                        let body = if off { alpha(red, 0.18 + 0.1 * hk) } else { crate::draw::lerp(p.colors.softer, p.colors.soft, hk) };
                        Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, 12.0 * s, alpha(body, a));
                        glyph_f(p, pm, icon, cx + cw / 2.0, cy + 23.0, 21.0, alpha(if off { red } else { t.text }, a), s, false);
                        let mut px = 10.5 * s;
                        let w0 = p.width_k(word, px, 5);
                        if w0 > (cw - 8.0) * s { px *= ((cw - 8.0) * s / w0).max(0.7); }
                        let ww = p.width_k(word, px, 5);
                        p.text_k(pm, word, (cx + cw / 2.0) * s - ww / 2.0, (cy + 45.0) * s, px, alpha(if off { red } else { t.sub }, a), 5);
                    }
                    21 => {
                        // a row, or a line between rows
                        if hk > 0.01 { Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, 11.0 * s, alpha(p.colors.softer, hk * a)); }
                        if key == "sep" {
                            crate::draw::divider(pm, (cx + 8.0) * s, (cy + ch / 2.0 - 0.5) * s, (cw - 16.0) * s, s, alpha(if hk > 0.01 { t.sub } else { p.colors.soft }, a));
                        } else {
                            glyph_f(p, pm, icon, cx + 20.0, cy + ch / 2.0, 19.0, alpha(if off { red } else { t.sub }, a), s, false);
                            p.text(pm, name, (cx + 42.0) * s, (cy + ch / 2.0) * s, 13.5 * s, alpha(if off { red } else { t.text }, a), false);
                        }
                    }
                    _ => {
                        let base = crate::draw::lerp(t.control, crate::draw::lerp(t.high, t.text, 0.08), hk);
                        edged(pm, cx, cy, cw, ch, 10.0, alpha(base, a), 1.0, alpha(t.ring, a), s);
                        glyph_f(p, pm, icon, cx + 12.0 + 8.5, cy + 18.0, 17.0, alpha(t.accent, a), s, false);
                        let label = p.fit(name, 12.0 * s, 0, (cw - 47.0) * s);
                        p.text_k(pm, &label, (cx + 35.0) * s, (cy + 18.0) * s, 12.0 * s, alpha(t.text, a), 0);
                    }
                }
            }
            hits.push((cx, cy, cw, ch, hit));
        }
    }
    h
}

// ── the tray's apps put in order (30: on the bar, 31: hidden), from the ones there now ──

/// the tray's apps now: on the bar in their order, and hidden
fn tray_lists(v: &Value) -> (Vec<String>, Vec<String>) {
    let hidden: Vec<String> = get(v, "bar.tray.apps")["hidden"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect()).unwrap_or_default();
    let live: Vec<String> = crate::tray::LIVE.lock().map(|l| l.iter().map(|a| a.0.clone()).collect()).unwrap_or_default();
    let mut seen = Vec::new();
    let live: Vec<String> = live.into_iter().filter(|k| { let n = !seen.contains(k); seen.push(k.clone()); n }).collect();
    live.into_iter().partition(|k| !hidden.contains(k))
}
/// an app's name and icon, as the tray has it
fn tray_app(id: &str) -> (String, Option<tiny_skia::Pixmap>) {
    crate::tray::LIVE.lock().ok().and_then(|l| l.iter().find(|a| a.0 == id).map(|a| (a.1.clone(), a.2.clone()))).unwrap_or((id.to_string(), None))
}
fn tray_pic(pm: &mut PixmapMut, pic: Option<&tiny_skia::Pixmap>, x: f32, y: f32, size: f32, s: f32, a: f32) {
    let Some(ic) = pic else { return };
    let k = size * s / ic.width().max(1) as f32;
    pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity: a, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, x * s, y * s), None);
}

/// let go of a tray app: put in its place among the others, or hidden / shown again
fn tray_release(st: &mut Prefs, d: ZDrag) -> crate::prefs::Do {
    use crate::prefs::Do;
    if !d.moved { return Do::Nothing; }
    let Some(b) = zone_at(st, d.at.0, d.at.1).cloned().filter(|b| b.zone >= 30) else { return Do::Nothing };
    let (mut shown, mut hidden) = tray_lists(&st.v);
    match d.from { 30 if d.index < shown.len() => { shown.remove(d.index); } 31 if d.index < hidden.len() => { hidden.remove(d.index); } _ => return Do::Nothing }
    let mut i = b.chips.iter().filter(|c| { let (cx, cy) = (c[0] + c[2] / 2.0, c[1] + c[3] / 2.0); cy < d.at.1 - c[3] / 2.0 || ((cy - d.at.1).abs() <= c[3] / 2.0 && cx < d.at.0) }).count();
    if b.zone == d.from && d.index < i { i -= 1; }
    let l = if b.zone == 30 { &mut shown } else { &mut hidden };
    l.insert(i.min(l.len()), d.key.clone());
    // (apps not running now keep their places after these, and stay hidden if they were)
    let old = get(&st.v, "bar.tray.apps");
    let words = |k: &str| -> Vec<String> { old[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(String::from).collect()).unwrap_or_default() };
    let mut order: Vec<String> = shown.iter().chain(&hidden).cloned().collect();
    order.extend(words("order").into_iter().filter(|k| !shown.contains(k) && !hidden.contains(k)));
    let mut gone: Vec<String> = hidden.clone();
    gone.extend(words("hidden").into_iter().filter(|k| !shown.contains(k) && !hidden.contains(k)));
    // (what else is kept there stays: the apps always shown, and every app it has had)
    let mut all = if old.is_object() { old.clone() } else { serde_json::json!({}) };
    all["order"] = serde_json::json!(order);
    all["hidden"] = serde_json::json!(gone);
    if let Some(a) = all["shown"].as_array_mut() { a.retain(|x| x.as_str().is_none_or(|k| !gone.iter().any(|g| g == k))); }
    Do::Write("bar.tray.apps", all)
}

/// every app the tray has had (bar.tray.apps.known, and the ones in it now): its id, its name and
/// whether it's running; in the order set, the rest by name
fn tray_known(v: &Value) -> Vec<(String, String, bool)> {
    let apps = get(v, "bar.tray.apps");
    let live: Vec<(String, String)> = crate::tray::LIVE.lock().map(|l| l.iter().map(|a| (a.0.clone(), a.1.clone())).collect()).unwrap_or_default();
    let mut all: Vec<(String, String, bool)> = Vec::new();
    for (id, name) in &live { if !all.iter().any(|a| &a.0 == id) { all.push((id.clone(), name.clone(), true)); } }
    if let Some(k) = apps["known"].as_object() {
        for (id, name) in k { if !all.iter().any(|a| &a.0 == id) { all.push((id.clone(), name.as_str().filter(|n| !n.trim().is_empty()).unwrap_or(id).to_string(), false)); } }
    }
    let order: Vec<&str> = apps["order"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    all.sort_by(|a, b| {
        let at = |x: &(String, String, bool)| order.iter().position(|o| *o == x.0).unwrap_or(usize::MAX);
        at(a).cmp(&at(b)).then(b.2.cmp(&a.2)).then(a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    all
}

/// where an app of the tray always is: 0 shown (idle too), 1 as the app says, 2 hidden
fn tray_mode_of(v: &Value, id: &str) -> u8 {
    let apps = get(v, "bar.tray.apps");
    let has = |k: &str| apps[k].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id)));
    if has("hidden") { 2 } else if has("shown") { 0 } else { 1 }
}

/// a click in the list of every app: where one always is, or one that isn't running forgotten
pub fn tray_pick(st: &Prefs, how: &str, id: &str) -> crate::prefs::Do {
    let old = get(&st.v, "bar.tray.apps");
    let mut all = if old.is_object() { old.clone() } else { serde_json::json!({}) };
    let list = |k: &str| -> Vec<String> { old[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter(|x| *x != id).map(String::from).collect()).unwrap_or_default() };
    let (mut shown, mut hidden) = (list("shown"), list("hidden"));
    match how {
        "tray:shown" => shown.push(id.to_string()),
        "tray:hidden" => hidden.push(id.to_string()),
        "tray:forget" => { all["order"] = serde_json::json!(list("order")); if let Some(k) = all["known"].as_object_mut() { k.remove(id); } }
        _ => {}
    }
    all["shown"] = serde_json::json!(shown);
    all["hidden"] = serde_json::json!(hidden);
    crate::prefs::Do::Write("bar.tray.apps", all)
}

/// the list of every app the tray has had, as KDE Plasma's: for each, where it always is. Kept by
/// the app, so it's set once and is so every time the app runs
#[allow(clippy::too_many_arguments)]
fn tray_every(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let all = tray_known(&st.v);
    let idle = get(&st.v, "bar.tray.showIdle").as_bool().unwrap_or(false);
    let mut yy = y;
    if let Some(pm) = pm.as_deref_mut() {
        p.text_k(pm, "Every app", (x + 2.0) * s, (yy + 10.0) * s, 12.5 * s, t.text, 5);
        for (i, l) in wrap(p, "Every app the tray has had. Pick where each one always is: it's remembered, also for the apps that aren't running now.", 11.0 * s, w * s).iter().enumerate() {
            p.text_k(pm, l, x * s, (yy + 30.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0);
        }
    }
    yy += 30.0 + 15.0 * wrap(p, "Every app the tray has had. Pick where each one always is: it's remembered, also for the apps that aren't running now.", 11.0 * s, w * s).len() as f32 + 4.0;
    if all.is_empty() {
        if let Some(pm) = pm.as_deref_mut() { edged(pm, x, yy, w, 44.0, 14.0, t.container, 1.0, t.ring, s); p.text_k(pm, "No app has been in the tray yet", (x + 14.0) * s, (yy + 22.0) * s, 11.5 * s, t.sub, 0); }
        return yy + 44.0 - y;
    }
    const MODES: [(&str, &str); 3] = [("tray:shown", "Shown"), ("tray:auto", "Auto"), ("tray:hidden", "Hidden")];
    let (rh, sw_) = (46.0f32, 74.0f32);
    for (n, (id, name, running)) in all.iter().enumerate() {
        let key = crate::prefs::intern(id);
        let mode = tray_mode_of(&st.v, id);
        let ry = yy + n as f32 * (rh + 6.0);
        let segs_x = x + w - 10.0 - 3.0 * sw_ - if *running { 0.0 } else { 36.0 };
        if let Some(pm) = pm.as_deref_mut() {
            edged(pm, x, ry, w, rh, 14.0, t.container, 1.0, t.ring, s);
            let dim = if *running { 1.0 } else { 0.55 };
            // its icon: the tray's own while it runs, else the app's, else a dot
            let (_, pic) = tray_app(id);
            let pic = pic.or_else(|| crate::desk::icon_of(&crate::desk::App { id: id.clone(), icon: id.clone(), running: false, focused: false, asking: false, badge: 0 }, (22.0 * s).round() as u32));
            match &pic { Some(ic) => tray_pic(pm, Some(ic), x + 14.0, ry + (rh - 22.0) / 2.0, 22.0, s, dim), None => Painter::pill(pm, (x + 19.0) * s, (ry + rh / 2.0 - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, alpha(t.sub, 0.5)) }
            let room = (segs_x - (x + 48.0) - 12.0).max(40.0);
            let label = p.fit(name, 12.5 * s, 0, room * s);
            // (what it does now, under its name)
            let now = if !*running { "Not running" } else { match mode { 0 => "Always on the bar", 2 => "Never on the bar", _ => if idle { "On the bar (idle ones show too)" } else { "On the bar unless it says it's idle" } } };
            p.text_k(pm, &label, (x + 48.0) * s, (ry + 16.0) * s, 12.5 * s, alpha(t.text, dim.max(0.7)), 0);
            let now = p.fit(now, 10.0 * s, 0, room * s);
            p.text_k(pm, &now, (x + 48.0) * s, (ry + 32.0) * s, 10.0 * s, t.sub, 0);
            // the three places, the one it has lit
            edged(pm, segs_x - 3.0, ry + 7.0, 3.0 * sw_ + 6.0, rh - 14.0, 10.0, t.control, 1.0, t.ring, s);
        }
        for (k, (how, word)) in MODES.iter().enumerate() {
            let (bx, by, bw, bh) = (segs_x + k as f32 * sw_, ry + 10.0, sw_, rh - 20.0);
            let hit = Hit::Set(how, key);
            if let Some(pm) = pm.as_deref_mut() {
                let on = mode as usize == k;
                let hov = st.hover.as_ref() == Some(&hit);
                let ok = st.motion.to(crate::draw::mid("trayseg", n * 4 + k), on as u8 as f32, 180.0, crate::draw::OUT_CUBIC);
                let hk = st.motion.to(crate::draw::mid("traysegh", n * 4 + k), (hov && !on) as u8 as f32, 140.0, crate::draw::OUT_CUBIC);
                if ok > 0.01 || hk > 0.01 { Painter::pill(pm, bx * s, by * s, bw * s, bh * s, 8.0 * s, crate::draw::lerp(alpha(t.text, 0.08 * hk), t.acc_box, ok)); }
                let px = 11.0 * s;
                let ww = p.width_k(word, px, if on { 5 } else { 0 });
                p.text_k(pm, word, (bx + bw / 2.0) * s - ww / 2.0, (by + bh / 2.0) * s, px, crate::draw::lerp(t.sub, t.on_acc_box, ok), if on { 5 } else { 0 });
            }
            hits.push((bx, by, bw, bh, hit));
        }
        // (one that isn't running: forgotten, off the list)
        if !*running {
            let (bx, by) = (x + w - 10.0 - 28.0, ry + (rh - 28.0) / 2.0);
            let hit = Hit::Set("tray:forget", key);
            if let Some(pm) = pm.as_deref_mut() {
                let hov = st.hover.as_ref() == Some(&hit);
                let hk = st.motion.to(crate::draw::mid("trayforget", n), hov as u8 as f32, 140.0, crate::draw::OUT_CUBIC);
                Painter::pill(pm, bx * s, by * s, 28.0 * s, 28.0 * s, 9.0 * s, alpha(t.text, 0.05 + 0.07 * hk));
                glyph_f(p, pm, "close", bx + 14.0, by + 14.0, 15.0, crate::draw::lerp(t.sub, t.text, hk), s, false);
            }
            hits.push((bx, by, 28.0, 28.0, hit));
        }
    }
    yy + all.len() as f32 * (rh + 6.0) - 6.0 - y
}

/// the editor: the tray's apps as chips, on the bar in their order, and the hidden ones
#[allow(clippy::too_many_arguments)]
fn tray_editor(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let t = tones(p);
    let (shown, hidden) = tray_lists(&st.v);
    let live: Vec<String> = crate::tray::LIVE.lock().map(|l| l.iter().map(|a| a.0.clone()).collect()).unwrap_or_default();
    let dragging = st.zdrag.as_ref().filter(|d| d.moved).cloned();
    let over = zone_over(st);
    // where everything goes: a box of each, its chips flowed in rows
    let mut boxes: Vec<ZBox> = Vec::new();
    let mut yy = 34.0;
    for (zone, list) in [(30usize, &shown), (31, &hidden)] {
        let ws: Vec<f32> = list.iter().map(|k| (p.width(&tray_app(k).0, 12.0 * s) / s + 47.0).min(w - 32.0)).collect();
        let (at, fh) = flow(&ws, w - 16.0, 6.0, 36.0);
        let bh = fh.max(36.0) + 40.0;
        boxes.push(ZBox { zone, rect: [0.0, yy, w, bh], chips: at.iter().zip(&ws).map(|(a, cw)| [8.0 + a.0, yy + 30.0 + a.1, *cw, 36.0]).collect() });
        yy += bh + 10.0;
    }
    let h = yy - 10.0;
    st.zgeo.retain(|b| b.zone < 30);
    st.zgeo.extend(boxes.iter().map(|b| ZBox { zone: b.zone, rect: [b.rect[0] + x, b.rect[1] + y, b.rect[2], b.rect[3]], chips: b.chips.iter().map(|c| [c[0] + x, c[1] + y, c[2], c[3]]).collect() }));
    if let Some(pm) = pm.as_deref_mut() {
        for (i, l) in wrap(p, "The apps in the tray now. Drag them into the order you want, or down to hide one (it's still running). The list under these has every app, running or not.", 11.0 * s, w * s).iter().enumerate() {
            p.text_k(pm, l, x * s, (y + 8.0 + i as f32 * 15.0) * s, 11.0 * s, t.sub, 0);
        }
    }
    for b in &boxes {
        let (bx, by, bw, bh) = (x + b.rect[0], y + b.rect[1], b.rect[2], b.rect[3]);
        let list = if b.zone == 30 { &shown } else { &hidden };
        if let Some(pm) = pm.as_deref_mut() {
            let hk = st.motion.to(crate::draw::mid("zonehot", b.zone), (over == Some(b.zone)) as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
            edged(pm, bx, by, bw, bh, 14.0, crate::draw::lerp(t.container, crate::draw::lerp(t.container, t.accent, 0.14), hk), 1.0 + hk, crate::draw::lerp(t.ring, t.accent, hk), s);
            let label = if b.zone == 30 { "On the bar, left to right" } else if dragging.as_ref().is_some_and(|d| d.from == 30) { "Drop here to hide it" } else { "Hidden (drag one up to show it again)" };
            p.text_k(pm, label, (bx + 12.0) * s, (by + 16.0) * s, 10.0 * s, t.sub, 0);
            if list.is_empty() {
                let msg = if b.zone == 31 { "Nothing hidden" } else if live.is_empty() { "No apps in the tray right now" } else { "Every app is hidden" };
                p.text_k(pm, msg, (bx + 12.0) * s, (by + 44.0) * s, 11.0 * s, t.sub, 0);
            }
        }
        for (k, (c, id)) in b.chips.iter().zip(list).enumerate() {
            let n = 900 + live.iter().position(|l| l == id).unwrap_or(k);
            let (mut cx, mut cy, cw) = (x + c[0], y + c[1], c[2]);
            let hit = Hit::Chip(b.zone, k);
            let moving = dragging.as_ref().is_some_and(|d| d.from == b.zone && d.index == k);
            if let Some(pm) = pm.as_deref_mut() {
                cx = x + st.motion.to(crate::draw::mid("chipx", n), c[0], 380.0, crate::draw::SPRINGY);
                cy = y + st.motion.to(crate::draw::mid("chipy", n), c[1], 380.0, crate::draw::SPRINGY);
                let a = 1.0 - 0.7 * st.motion.to(crate::draw::mid("chipghost", n), moving as u8 as f32, 140.0, crate::draw::OUT_CUBIC);
                let hov = st.hover.as_ref() == Some(&hit) && dragging.is_none();
                let hk = st.motion.to(crate::draw::mid("chiphov", n), hov as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
                let base = if b.zone == 31 { t.control } else { t.high };
                edged(pm, cx, cy, cw, 36.0, 10.0, alpha(crate::draw::lerp(base, crate::draw::lerp(t.high, t.text, 0.08), hk), a), 1.0, alpha(t.ring, a), s);
                let (name, pic) = tray_app(id);
                let a2 = if b.zone == 31 { a * 0.55 } else { a };
                tray_pic(pm, pic.as_ref(), cx + 12.0, cy + 9.0, 18.0, s, a2);
                let label = p.fit(&name, 12.0 * s, 0, (cw - 47.0) * s);
                p.text_k(pm, &label, (cx + 35.0) * s, (cy + 18.0) * s, 12.0 * s, alpha(if b.zone == 31 { t.sub } else { t.text }, a), 0);
            }
            hits.push((cx, cy, cw, 36.0, hit));
        }
    }
    h + 18.0 + tray_every(p, pm, x, y + h + 18.0, w, s, st, hits)
}

/// the chip being dragged, drawn over everything at the pointer (picked up: it grows into place)
pub fn drag_chip(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut Prefs) {
    let on = st.zdrag.as_ref().is_some_and(|d| d.moved);
    let k = st.motion.to(crate::draw::mid("chiplift", 0), on as u8 as f32, 160.0, crate::draw::OUT_BACK);
    let Some(d) = st.zdrag.as_ref().filter(|d| d.moved) else { return };
    let t = tones(p);
    if d.from >= crate::hudpage::ON { let d = d.clone(); crate::hudpage::carried(p, pm, st, &d, s); return; }
    if d.from >= 40 { let d = d.clone(); crate::edgepage::drag_chip(p, pm, s, k, st, &d); return; }
    if d.from >= 30 {
        // (a tray app: its own icon and name)
        let (name, pic) = tray_app(&d.key);
        let z = (0.86 + 0.14 * k).max(0.5);
        let s = s * z;
        let w = p.width_k(&name, 12.0 * s, 5) / s + 17.0 + 6.0 + 24.0;
        let (x, y) = (d.at.0 / z - w / 2.0, d.at.1 / z - 19.0);
        edged(pm, x, y, w, 38.0, 10.0, t.acc_box, 2.0, t.accent, s);
        tray_pic(pm, pic.as_ref(), x + 12.0, y + 19.0 - 9.0, 18.0, s, 1.0);
        p.text_k(pm, &name, (x + 35.0) * s, (y + 19.0) * s, 12.0 * s, t.on_acc_box, 5);
        return;
    }
    let (name, icon) = if d.from >= 20 { menu_name(&d.key) } else { mod_name(&d.key) };
    // (drawn at its size times z about the pointer)
    let z = (0.86 + 0.14 * k).max(0.5);
    let s = s * z;
    let w = p.width_k(name, 12.0 * s, 5) / s + 17.0 + 6.0 + 24.0;
    let (x, y) = (d.at.0 / z - w / 2.0, d.at.1 / z - 19.0);
    edged(pm, x, y, w, 38.0, 10.0, t.acc_box, 2.0, t.accent, s);
    glyph_f(p, pm, icon, x + 12.0 + 8.5, y + 19.0, 17.0, t.on_acc_box, s, true);
    p.text_k(pm, name, (x + 35.0) * s, (y + 19.0) * s, 12.0 * s, t.on_acc_box, 5);
}

#[cfg(test)]
mod tile_tests {
    use super::*;
    /// each workspace tile, picked, is the one lit after; A B C's small letters light Letters too
    #[test]
    fn a_picked_tile_is_the_lit_one() {
        for t in ["pills", "squares", "numbers", "letters", "roman", "numberPills", "bubbles"] {
            let mut b = serde_json::json!({ "workspaces": "squares", "ws": { "labels": "roman", "anim": "worm" } });
            ws_tile_spec(&mut b, t);
            assert_eq!(ws_tile(&b), t);
            assert_eq!(b["ws"]["anim"], "worm");
        }
        assert_eq!(ws_tile(&serde_json::json!({ "workspaces": "numbers", "ws": { "labels": "small" } })), "letters");
        assert_eq!(ws_tile(&serde_json::json!({ "workspaces": "numbers" })), "numbers");
    }
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    // (the dock's: what isn't a module, or what the dock has itself, is left out)
    #[test]
    fn the_docks_modules() {
        let v = serde_json::json!({ "dock": { "modules": { "before": ["cc", "taskbar", "nonsense", "power#2"], "after": ["clock", "start"] } } });
        assert_eq!(dock_zones(&v), vec![vec!["cc".to_string(), "power#2".into()], vec!["clock".to_string()]]);
        assert_eq!(dock_zones(&serde_json::json!({})), vec![Vec::<String>::new(), vec![]]);
        let all = dock_pool(&dock_zones(&v));
        assert!(all.iter().any(|m| m == "tray") && !all.iter().any(|m| m == "taskbar" || m == "start"));
        assert_eq!(zone_list(&v, 10), vec!["cc", "power#2"]);
        assert_eq!(zone_list(&v, D_ALL), all);
        // (dropped between two chips of a row, and in the row under them)
        let b = ZBox { zone: 11, rect: [0.0; 4], chips: vec![[0.0, 0.0, 50.0, 36.0], [56.0, 0.0, 50.0, 36.0], [0.0, 42.0, 50.0, 36.0]] };
        assert_eq!((drop_place(&b, (52.0, 18.0)), drop_place(&b, (200.0, 18.0)), drop_place(&b, (5.0, 60.0)), drop_place(&b, (200.0, 60.0))), (1, 2, 2, 3));
    }

    #[test]
    fn a_module_can_be_on_the_bar_more_than_once() {
        let z = vec![vec!["power".to_string(), "visualizer".into()], vec!["visualizer#2".into(), "tray".into()]];
        assert_eq!(fresh_id(&z, "power"), "power#2");
        assert_eq!(fresh_id(&z, "visualizer"), "visualizer#3");
        assert_eq!(fresh_id(&z, "clock"), "clock");
        // (the first one gone: the next one new takes its kind's own name again)
        assert_eq!(fresh_id(&[vec!["power#2".to_string()]], "power"), "power");
        let p = pool(&z);
        assert!(p.iter().any(|m| m == "power") && p.iter().any(|m| m == "visualizer"));
        assert!(!p.iter().any(|m| m == "tray"));
        assert_eq!((kind_of("visualizer#3"), copy_of("visualizer#3"), copy_of("power")), ("visualizer", 3, 1));
        assert_ne!(mod_n("power"), mod_n("power#2"));
    }

    #[test]
    fn each_power_button_has_its_own_look() {
        // (the first keeps the keys it always had, the others their own)
        assert_eq!(power_key("powerLook", 1), "bar.powerLook");
        assert_eq!(power_key("powerSize", 2), "bar.powerSize2");
        assert_eq!(power_key("powerColour", 3), "bar.powerColour3");
        let mut v = serde_json::json!({ "bar": { "powerLook": "logo", "powerSize": 24, "powerLook2": "power",
            "modules": { "left": ["power#2", "clock"], "right": ["tray", "power"] } } });
        // (its own when set, else the first one's)
        assert_eq!(power_val(&v, "powerLook", 1), "logo");
        assert_eq!(power_val(&v, "powerLook", 2), "power");
        assert_eq!(power_val(&v, "powerSize", 2), 24);
        assert!(power_val(&v, "powerColour", 2).is_null());
        assert_eq!(power_val(&v, "powerLook", 3), "logo");
        // (named by where they sit, left to right; the one picked is the one edited)
        assert_eq!(power_names(&v), vec![("power#2".to_string(), "Power 1".to_string()), ("power".to_string(), "Power 2".to_string())]);
        assert_eq!(power_pick(&v), 1);
        v["settings"] = serde_json::json!({ "barModuleTab": "power#2" });
        assert_eq!((power_pick(&v), tab_of(&v).as_str()), (2, "power"));
        // (one picked that's gone from the bar: the first there is)
        v["settings"]["barModuleTab"] = "power#5".into();
        assert_eq!(power_pick(&v), 2);
        // (two in one zone: their chips' names)
        v["bar"]["modules"] = serde_json::json!({ "right": ["power", "power#2"] });
        assert_eq!(power_names(&v).into_iter().map(|x| x.0).collect::<Vec<_>>(), vec!["power", "power#2"]);
        assert_ne!(power_names(&v)[0].1, power_names(&v)[1].1);
        assert_eq!(power_pick(&v), 1);
        assert!(crate::pages::colour_slot("bar.powerColour2").is_some_and(|c| c.0 == "colour:bar.powerColour2"));
        assert!(crate::pages::colour_slot("bar.powerColourX").is_none());
    }
}
