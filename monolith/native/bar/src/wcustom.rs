//! Your own widget: put together out of pieces (text, icons, pictures, shapes, rings, bars, graphs,
//! buttons) in the widget editor's workbench (widbuild.rs, widbench.rs). A widget keeps its pieces
//! in its opts ("pieces": a list, the first at the bottom); one that has none yet shows its look's
//! (START below). A piece's place is in shares of the widget (x, y, w, h), so it's sized with it.
//! This file is what the pieces are, what they can show, how they're drawn and what a press does.

use crate::faces::{alpha, fill, mix_col, opt_col, opt_num, opt_on, opt_str, stroke, Buttons, Now};
use crate::draw::{mid, Motion, Painter, OUT_CUBIC};
use crate::wspec::{ch, col, dd, ddv, head, o, sl, tg, Ctl, Opt};
use serde_json::{json, Value};
use tiny_skia::{Color, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Point, SpreadMode, Stroke, Transform};

pub const KIND: &str = "custom";
/// a piece's button is BASE + its place in the list; no more pieces than MOST
pub const BASE: u8 = 100;
pub const MOST: usize = 60;

/// the pieces there are: id, name, icon
pub const TYPES: &[(&str, &str, &str)] = &[("text", "Text", "text_fields"), ("icon", "Icon", "star"), ("image", "Picture", "image"), ("shape", "Shape", "category"),
    ("ring", "Ring", "data_usage"), ("bar", "Bar", "horizontal_rule"), ("graph", "Graph", "monitoring"), ("button", "Button", "ads_click")];
pub fn type_of(t: &str) -> (&'static str, &'static str, &'static str) { TYPES.iter().find(|x| x.0 == t).copied().unwrap_or(TYPES[0]) }

/// what a piece can show: id, name, a number too (for rings, bars, graphs and the colour rule)
pub const SHOWS: &[(&str, &str, bool)] = &[("time", "Time", false), ("hours", "Hours", true), ("minutes", "Minutes", true), ("seconds", "Seconds", true), ("ampm", "AM or PM", false),
    ("weekday", "Day of the week", false), ("day", "Day of the month", false), ("month", "Month", false), ("date", "Date", false), ("year", "Year", false),
    ("dayGone", "How much of today is over", true), ("yearGone", "How much of the year is over", true), ("countdown", "Days until a date", false),
    ("cpu", "CPU", true), ("gpu", "GPU", true), ("ram", "Memory", true), ("ramUsed", "Memory in use", false), ("cpuTemp", "CPU temperature", true), ("gpuTemp", "GPU temperature", true),
    ("disk", "Disk", true), ("battery", "Battery", true), ("volume", "Volume", true),
    ("title", "Song", false), ("artist", "Artist", false), ("album", "Album", false), ("songAt", "Where the song is", true), ("songLen", "How long the song is", false),
    ("weather", "Weather: temperature", false), ("feels", "Weather: feels like", false), ("high", "Weather: today's high", false), ("low", "Weather: today's low", false), ("rain", "Weather: chance of rain", true), ("city", "Weather: city", false),
    ("notes", "Notifications waiting", false), ("greeting", "Greeting", false), ("user", "Your name", false), ("screen", "Screen time today", true), ("uptime", "Uptime", false)];

/// what a press on a piece does: id, name
pub const PRESSES: &[(&str, &str)] = &[("", "Nothing"), ("play", "Play or pause"), ("prev", "Previous song"), ("next", "Next song"), ("mute", "Mute"), ("app", "Open an app"), ("link", "Open a link"), ("cmd", "Run a command"),
    ("launcher", "Launcher"), ("quick", "Quick settings"), ("settings", "Settings"), ("notifications", "Notifications"), ("media", "Media"), ("calendar", "Calendar"), ("network", "Network"), ("gaming", "Gaming"), ("tools", "Tools"),
    ("clipboard", "Clipboard"), ("emoji", "Emoji"), ("windows", "Open windows"), ("wallpaper", "Wallpapers"), ("capture", "Screenshot"), ("lock", "Lock the screen"), ("power", "Power menu")];

/// what the pieces are read from
pub struct Facts<'a> { pub hms: (u32, u32, u32), pub user: &'a str, pub sys: crate::widgets::Sys, pub media: &'a crate::widgets::Media, pub volume: f32, pub weather: Option<&'a crate::desk::Weather>, pub notes: usize }
impl<'a> Facts<'a> { fn of(n: &Now<'a>) -> Facts<'a> { Facts { hms: n.hms, user: n.user, sys: n.sys, media: n.media, volume: n.volume, weather: n.weather, notes: n.notes } } }

/// today's screen time and its goal (seconds), read again every half minute
fn screen_time() -> (u64, u64) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(std::time::Instant, (u64, u64))>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() { if at.elapsed().as_secs() < 30 { return *v; } }
    let w = crate::widgets::well();
    let v = (w.total, w.goal);
    *g = Some((std::time::Instant::now(), v));
    v
}
/// days from today to a date written 2026-12-31 (or 12-31: the next one)
fn days_until(d: &str) -> Option<i64> {
    let t = crate::wfaces::today();
    let now = crate::ics::day_of(t.year, t.mon as u32 + 1, t.mday) as i64;
    let v: Vec<i64> = d.trim().split(['-', '/', '.']).map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let real = |y: i64, m: i64, d: i64| (1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= crate::wfaces::month_days(y as i32, m as usize - 1) as i64;
    let day = |y: i64, m: i64, d: i64| crate::ics::day_of(y as i32, m as u32, d as u32) as i64;
    match v[..] {
        [y, m, d] => real(y, m, d).then(|| day(y, m, d) - now),
        // (29 February: the next year that has one)
        [m, d] => (0..9).map(|k| t.year as i64 + k).filter(|y| real(*y, m, d)).map(|y| day(y, m, d) - now).find(|n| *n >= 0),
        _ => None,
    }
}

/// one of SHOWS as it is now: its words, and its number (0 to 100: a share, or degrees)
pub fn read(id: &str, o: &Value, f: &Facts) -> (String, Option<f32>) {
    let none = || "—".to_string();
    let share = |v: f32| (format!("{}%", (v * 100.0).round()), Some(v * 100.0));
    let deg = |v: f32| (format!("{}°", v.round()), None);
    let (h, m, s) = f.hms;
    match id {
        "time" => (crate::clockfmt::hm_as(crate::faces::hour12(o), h, m), None),
        "hours" => (if crate::faces::hour12(o) { format!("{}", crate::clockfmt::twelve(h)) } else { format!("{h:02}") }, Some((h as f32 + m as f32 / 60.0) % 12.0 / 12.0 * 100.0)),
        "minutes" => (format!("{m:02}"), Some((m as f32 + s as f32 / 60.0) / 60.0 * 100.0)),
        "seconds" => (format!("{s:02}"), Some(s as f32 / 60.0 * 100.0)),
        "ampm" => (crate::clockfmt::ap(h).into(), None),
        "weekday" => (crate::wfaces::day(crate::wfaces::today().wday).into(), None),
        "day" => (crate::wfaces::today().mday.to_string(), None),
        "month" => (crate::wfaces::month(crate::wfaces::today().mon).into(), None),
        "date" => { let t = crate::wfaces::today(); (format!("{} {}", t.mday, crate::wfaces::month(t.mon)), None) }
        "year" => (crate::wfaces::today().year.to_string(), None),
        "dayGone" => share((h * 3600 + m * 60 + s) as f32 / 86400.0),
        "yearGone" => { let t = crate::wfaces::today(); let (a, b) = (crate::ics::day_of(t.year, 1, 1) as f32, crate::ics::day_of(t.year + 1, 1, 1) as f32); share((crate::ics::day_of(t.year, t.mon as u32 + 1, t.mday) as f32 - a + h as f32 / 24.0) / (b - a)) }
        "countdown" => (days_until(opt_str(o, "until", "12-31")).map_or_else(none, |d| d.to_string()), None),
        "cpu" => share(f.sys.cpu), "gpu" => share(f.sys.gpu), "ram" => share(f.sys.mem),
        "ramUsed" => (format!("{:.1} GB", f.sys.mem_used as f64 / 1073741824.0), None),
        "cpuTemp" => (crate::stats::temp_text(f.sys.temp, "°"), Some(f.sys.temp)), "gpuTemp" => (crate::stats::temp_text(f.sys.gpu_temp, "°"), Some(f.sys.gpu_temp)),
        "disk" => { let (used, all) = crate::wfaces::disk(); share(if all > 0 { used as f32 / all as f32 } else { 0.0 }) }
        "battery" => { let b = crate::wfaces::battery(); if b.present { share(b.level) } else { (none(), None) } }
        "volume" => share(f.volume),
        "title" => (f.media.title.clone(), None), "artist" => (f.media.artist.clone(), None), "album" => (f.media.album.clone(), None),
        "songAt" => if f.media.title.is_empty() { (String::new(), Some(0.0)) } else { (crate::faces::stamp(f.media.pos), Some(if f.media.len > 0.0 { (f.media.pos / f.media.len * 100.0) as f32 } else { 0.0 })) },
        "songLen" => (if f.media.title.is_empty() { String::new() } else { crate::faces::stamp(f.media.len) }, None),
        "weather" => f.weather.map_or_else(|| (none(), None), |w| deg(w.temp)), "feels" => f.weather.map_or_else(|| (none(), None), |w| deg(w.feels)),
        "high" => f.weather.and_then(|w| w.days.first()).map_or_else(|| (none(), None), |d| deg(d.1)), "low" => f.weather.and_then(|w| w.days.first()).map_or_else(|| (none(), None), |d| deg(d.2)),
        "rain" => f.weather.and_then(|w| w.rain.first()).map_or_else(|| (none(), None), |r| share(*r as f32 / 100.0)),
        "city" => (f.weather.map_or_else(none, |w| w.city.clone()), None),
        "notes" => (f.notes.to_string(), None),
        "greeting" => (crate::i18n::tr(if h < 5 { "Good night" } else if h < 12 { "Good morning" } else if h < 18 { "Good afternoon" } else { "Good evening" }).into(), None),
        "user" => (f.user.into(), None),
        "uptime" => (crate::cc::uptime(), None),
        "screen" => { let (t, goal) = screen_time(); (crate::faces::fmt_short(t), Some(t as f32 / goal.max(3600) as f32 * 100.0)) }
        _ => (String::new(), None),
    }
}
fn has_number(id: &str) -> bool { SHOWS.iter().any(|s| s.0 == id && s.2) }
/// what a piece shows when nothing's been picked
fn shows_of(o: &Value) -> &str { opt_str(o, "shows", match opt_str(o, "t", "") { "ring" | "bar" | "graph" => "cpu", _ => "own" }) }

/// a text piece's words: what it shows between what stands before and after it. Its own words
/// can have anything from SHOWS in them by name, in braces: "CPU {cpu}, {cpuTemp}"
pub fn words(o: &Value, f: &Facts) -> String {
    let src = shows_of(o);
    let t = if src == "own" {
        let own = opt_str(o, "words", "Text");
        let mut out = String::new();
        let mut rest = own;
        while let Some(a) = rest.find('{') {
            out.push_str(&rest[..a]);
            match rest[a..].find('}') {
                Some(b) if SHOWS.iter().any(|s| s.0 == &rest[a + 1..a + b]) => { out.push_str(&read(&rest[a + 1..a + b], o, f).0); rest = &rest[a + b + 1..]; }
                _ => { out.push('{'); rest = &rest[a + 1..]; }
            }
        }
        out.push_str(rest);
        out
    } else { read(src, o, f).0 };
    // (nothing to show, no song: not its "before" alone either)
    let t = if t.is_empty() { t } else { format!("{}{t}{}", opt_str(o, "before", ""), opt_str(o, "after", "")) };
    match opt_str(o, "case", "") { "upper" => t.to_uppercase(), "lower" => t.to_lowercase(), _ => t }
}

/// a piece's rule: its number against where it was set
fn ruled(o: &Value, f: &Facts) -> bool {
    let way = opt_str(o, "rule", "");
    if way.is_empty() { return false; }
    let Some(v) = read(rule_by(o), o, f).1 else { return false };
    let at = opt_num(o, "ruleAt", 80.0) as f32;
    if way == "below" { v < at } else { v > at }
}
fn rule_by(o: &Value) -> &str { let own = opt_str(o, "ruleBy", ""); if !own.is_empty() { own } else { let s = shows_of(o); if has_number(s) { s } else { "cpu" } } }
/// whether a piece is there now
fn there(o: &Value, f: &Facts) -> bool {
    if opt_on(o, "off", false) { return false; }
    let when = match opt_str(o, "when", "") {
        "playing" => f.media.playing && !f.media.title.is_empty(), "song" => !f.media.title.is_empty(), "silent" => f.media.title.is_empty(),
        "charging" => crate::wfaces::battery().charging, "notes" => f.notes > 0,
        "day" => (7..20).contains(&f.hms.0), "night" => !(7..20).contains(&f.hms.0), _ => true };
    when && match opt_str(o, "ruleDo", "colour") { "hide" => !ruled(o, f), "show" => opt_str(o, "rule", "").is_empty() || ruled(o, f), _ => true }
}

// ── what a new widget starts as ──

fn pc(t: &str, x: f32, y: f32, w: f32, h: f32, more: Value) -> Value {
    let mut v = json!({ "t": t, "x": x, "y": y, "w": w, "h": h });
    if let (Some(v), Some(m)) = (v.as_object_mut(), more.as_object()) { for (k, x) in m { v.insert(k.clone(), x.clone()); } }
    v
}
/// a look's pieces: ready-made ones to start from
pub fn start(face: &str) -> Vec<Value> {
    match face {
        "clock" => vec![pc("text", 0.07, 0.12, 0.62, 0.52, json!({ "shows": "time", "weight": "3", "align": "left" })), pc("text", 0.07, 0.68, 0.62, 0.18, json!({ "shows": "own", "words": "{weekday}, {date}", "col": "accent", "align": "left" })),
            pc("icon", 0.76, 0.17, 0.17, 0.34, json!({ "from": "weather" })), pc("text", 0.72, 0.60, 0.25, 0.26, json!({ "shows": "weather", "weight": "5" }))],
        "player" => vec![pc("image", 0.04, 0.12, 0.25, 0.76, json!({ "from": "cover", "cornerPc": 22 })), pc("text", 0.33, 0.13, 0.62, 0.23, json!({ "shows": "title", "weight": "5", "align": "left" })),
            pc("text", 0.33, 0.37, 0.62, 0.16, json!({ "shows": "artist", "align": "left", "alpha": 0.7 })), pc("text", 0.33, 0.24, 0.62, 0.17, json!({ "words": crate::i18n::tr("Nothing playing"), "align": "left", "alpha": 0.7, "when": "silent" })), pc("bar", 0.33, 0.58, 0.62, 0.05, json!({ "shows": "songAt" })),
            pc("button", 0.44, 0.68, 0.1, 0.24, json!({ "icon": "skip_previous", "press": "prev", "bg": "none" })), pc("button", 0.58, 0.66, 0.12, 0.28, json!({ "icon": "play", "press": "play" })), pc("button", 0.74, 0.68, 0.1, 0.24, json!({ "icon": "skip_next", "press": "next", "bg": "none" }))],
        "computer" => { let mut v = Vec::new(); for (i, (id, ic)) in [("cpu", "developer_board"), ("ram", "memory_alt"), ("gpu", "videogame_asset")].iter().enumerate() { let x = 0.04 + i as f32 * 0.32;
            v.push(pc("ring", x, 0.1, 0.28, 0.6, json!({ "shows": id, "arc": "three" }))); v.push(pc("icon", x + 0.09, 0.27, 0.1, 0.24, json!({ "icon": ic }))); v.push(pc("text", x, 0.74, 0.28, 0.16, json!({ "shows": id, "weight": "5" }))); } v }
        "countdown" => vec![pc("text", 0.08, 0.1, 0.84, 0.5, json!({ "shows": "countdown", "until": "12-31", "weight": "3", "col": "accent" })), pc("text", 0.08, 0.64, 0.84, 0.2, json!({ "words": crate::i18n::tr("days to New Year's Eve") }))],
        "buttons" => [("search", "launcher"), ("settings", "settings"), ("screenshot_region", "capture"), ("lock", "lock")].iter().enumerate().map(|(i, (ic, act))| pc("button", 0.035 + i as f32 * 0.2375, 0.14, 0.2175, 0.72, json!({ "icon": ic, "press": act, "bg": if i == 0 { "" } else { "soft" } }))).collect(),
        _ => crate::ownlib::opts(face).and_then(|o| o["pieces"].as_array().cloned()).unwrap_or_default(),
    }
}
/// a widget's pieces: its own, or its look's while it has none
pub fn pieces(opts: &Value, face: &str) -> Vec<Value> { match opts["pieces"].as_array() { Some(l) => l.iter().filter(|p| p.is_object()).take(MOST).cloned().collect(), None => start(face) } }
/// a new piece, near the middle: the size suits its type in a widget w × h
pub fn fresh(t: &str, w: f32, h: f32) -> Value {
    let m = w.min(h);
    let (pw, ph) = match t { "text" => (0.6 * w, 0.24 * h), "bar" => (0.7 * w, (0.08 * h).max(6.0)), "graph" => (0.7 * w, 0.4 * h), "button" => (0.4 * m, 0.4 * m), "image" => (0.5 * m, 0.5 * m), "icon" => (0.35 * m, 0.35 * m), _ => (0.5 * m, 0.5 * m) };
    pc(t, (0.5 - pw / w / 2.0).max(0.0), (0.5 - ph / h / 2.0).max(0.0), (pw / w).min(1.0), (ph / h).min(1.0), match t { "button" => json!({ "icon": "star", "press": "launcher" }), "text" => json!({ "words": "Text" }), _ => json!({}) })
}
pub fn at(o: &Value) -> [f32; 4] { ["x", "y", "w", "h"].map(|k| o[k].as_f64().unwrap_or(0.0) as f32) }
/// a piece's name in the list: what it shows, or what it is
/// {weekday} by its name, for the list of pieces
fn named(w: &str) -> String { let mut t = w.to_string(); for s in SHOWS { t = t.replace(&format!("{{{}}}", s.0), crate::i18n::tr(s.1)); } crate::i18n::theirs(&t) }
pub fn label(o: &Value) -> String {
    let own = opt_str(o, "name", "");
    if !own.is_empty() { return crate::i18n::theirs(own); }
    let t = opt_str(o, "t", "text");
    let shows = |id: &str| SHOWS.iter().find(|s| s.0 == id).map(|s| crate::i18n::tr(s.1).to_string());
    match t {
        "text" if shows_of(o) == "own" => { let w = opt_str(o, "words", "Text"); if w.trim().is_empty() { crate::i18n::tr("Text").into() } else { named(w.lines().next().unwrap_or("")) } }
        "icon" => { let from = opt_str(o, "from", ""); match FROMS.iter().find(|f| f.0 == from && !from.is_empty()) { Some(f) => crate::i18n::tr(f.1).into(), None => { let i = opt_str(o, "icon", "star"); crate::glyphs::names().iter().find(|n| n.0 == i).map_or(crate::i18n::tr("Icon").to_string(), |n| n.1.clone()) } } }
        "text" | "ring" | "bar" | "graph" => shows(shows_of(o)).unwrap_or_default(),
        "button" => { let l = opt_str(o, "label", ""); if !l.is_empty() { crate::i18n::theirs(l) } else { PRESSES.iter().find(|p| p.0 == opt_str(o, "press", "") && !p.0.is_empty()).map_or(crate::i18n::tr("Button"), |p| crate::i18n::tr(p.1)).into() } }
        _ => crate::i18n::tr(type_of(t).1).into(),
    }
}

// ── a piece's settings ──

/// an icon that's always the same, or goes by something
const FROMS: &[(&str, &str)] = &[("", "An icon you pick"), ("weather", "The weather now"), ("battery", "The battery"), ("volume", "The volume"), ("play", "Play or pause")];
const RULES: &[(&str, &str)] = &[("", "Never"), ("above", "When it's above"), ("below", "When it's below")];
pub fn options(o_: &Value) -> Vec<Opt> {
    let t = opt_str(o_, "t", "text");
    let shows = |nums: bool| -> Vec<(String, String)> { let mut l: Vec<(String, String)> = if nums { Vec::new() } else { vec![("own".into(), "Your own words".into())] }; l.extend(SHOWS.iter().filter(|s| !nums || s.2).map(|s| (s.0.to_string(), s.1.to_string()))); l };
    let (src, icons) = (shows_of(o_).to_string(), || o("icon", "Icon", Ctl::Icon));
    let mut v = vec![head(type_of(t).1)];
    match t {
        "text" => {
            v.push(ddv("shows", "What it shows", "own", shows(false)));
            if src == "own" { v.push(o("words", "Words ({cpu}, {time} … put what's shown in between)", Ctl::Text("Text".into()))); }
            else { v.push(o("before", "Before it", Ctl::Text(String::new()))); v.push(o("after", "After it", Ctl::Text(String::new()))); }
            if src == "countdown" || opt_str(o_, "words", "").contains("{countdown}") { v.push(o("until", "The date (2027-06-21, or 12-31 for every year)", Ctl::Text("12-31".into()))); }
            if matches!(src.as_str(), "time" | "hours") || src == "own" && ["{time}", "{hours}"].iter().any(|k| opt_str(o_, "words", "").contains(k)) { v.push(tg("hour12", "12-hour time", crate::clockfmt::h12())); }
            v.push(head("Letters"));
            v.push(o("font", "Font", Ctl::Font));
            v.push(ch("weight", "Weight", "0", &[("0", "Regular"), ("5", "Medium"), ("3", "Bold")]));
            v.push(sl("size", "Size (0: as big as fits)", 0.0, 0.0, 200.0, 1.0));
            v.push(ch("align", "Across", "mid", &[("left", "Left"), ("mid", "Middle"), ("right", "Right")]));
            v.push(ch("alignY", "Up and down", "mid", &[("top", "Top"), ("mid", "Middle"), ("bottom", "Bottom")]));
            v.push(dd("case", "Capital letters", "", &[("", "As they are"), ("upper", "ALL OF THEM"), ("lower", "none of them")]));
            v.push(tg("wrap", "On several lines", false));
            v.push(tg("glow", "Shadow behind the letters", false));
        }
        "icon" => {
            v.push(dd("from", "What it shows", "", FROMS));
            if opt_str(o_, "from", "").is_empty() { v.push(icons()); }
            v.push(tg("filled", "Filled", false));
        }
        "image" => {
            v.push(dd("from", "What it shows", "", &[("", "A picture of yours"), ("cover", "The song's cover"), ("me", "Your profile picture")]));
            if opt_str(o_, "from", "").is_empty() { v.push(o("path", "Picture", Ctl::File)); }
            v.push(ch("fit", "In its box", "fill", &[("fill", "Fills it"), ("whole", "All of it")]));
            v.push(sl("cornerPc", "Rounding (100: a circle)", 20.0, 0.0, 100.0, 1.0));
        }
        "shape" => {
            v.push(dd("shape", "Shape", "box", &[("box", "Rectangle"), ("circle", "Circle"), ("line", "Line"), ("triangle", "Triangle"), ("hexagon", "Hexagon"), ("star", "Star"), ("heart", "Heart")]));
            if opt_str(o_, "shape", "box") == "box" { v.push(sl("cornerPc", "Rounding", 20.0, 0.0, 100.0, 1.0)); }
            v.push(ddv("level", "Filled up to", "", { let mut l = vec![(String::new(), "All of it".to_string())]; l.extend(shows(true)); l }));
        }
        "ring" => {
            v.push(ddv("shows", "What it shows", "cpu", shows(true)));
            v.push(dd("arc", "How much of a circle", "", &[("", "All of it"), ("three", "Three quarters"), ("half", "Half")]));
            v.push(sl("thickPc", "Thickness", 14.0, 1.0, 50.0, 1.0));
            v.push(tg("wavy", "Wavy line", false));
            v.push(tg("flat", "Straight ends", false));
            v.push(tg("back", "The other way round", false));
        }
        "bar" => {
            v.push(ddv("shows", "What it shows", "cpu", shows(true)));
            v.push(dd("way", "Fills from", "left", &[("left", "Left"), ("right", "Right"), ("bottom", "Bottom"), ("top", "Top")]));
            v.push(dd("look", "Look", "", &[("", "Plain"), ("blocks", "Blocks"), ("wavy", "Wavy")]));
            if opt_str(o_, "look", "") == "blocks" { v.push(sl("count", "How many blocks", 12.0, 2.0, 60.0, 1.0)); }
            v.push(sl("cornerPc", "Rounding", 100.0, 0.0, 100.0, 1.0));
        }
        "graph" => {
            v.push(ddv("shows", "What it shows", "cpu", shows(true)));
            v.push(ch("look", "Look", "area", &[("line", "Line"), ("area", "Filled"), ("bars", "Bars")]));
            v.push(sl("last", "Seconds it goes back", 60.0, 10.0, 180.0, 10.0));
            v.push(sl("thickPc", "Line thickness", 4.0, 1.0, 15.0, 1.0));
        }
        _ => {
            v.push(icons());
            v.push(o("label", "Words on it", Ctl::Text(String::new())));
            v.push(o("font", "Font", Ctl::Font));
            v.push(dd("bg", "Behind it", "", &[("", "Its colour"), ("soft", "Its colour, soft"), ("line", "An outline"), ("none", "Nothing")]));
            v.push(sl("cornerPc", "Rounding", 40.0, 0.0, 100.0, 1.0));
        }
    }
    v.push(head("Colours"));
    v.push(col("col", if t == "button" { "Button" } else { "Colour" }));
    if t == "button" { v.push(col("ink", "Icon and words")); }
    if matches!(t, "shape" | "ring" | "bar" | "graph") { v.push(col("col2", "Second colour (it blends into it)")); }
    if matches!(t, "shape") { v.push(sl("gradTurn", "Which way it blends", 90.0, 0.0, 345.0, 15.0)); v.push(sl("linePc", "Outline", 0.0, 0.0, 30.0, 1.0)); if opt_num(o_, "linePc", 0.0) > 0.0 { v.push(col("lineCol", "Outline colour")); v.push(tg("hollow", "Outline alone", false)); } }
    if matches!(t, "ring" | "bar") { v.push(sl("track", "How much the rest of it shows", 0.18, 0.0, 1.0, 0.02)); }
    v.push(sl("alpha", "Opacity", 1.0, 0.05, 1.0, 0.05));
    v.push(head("When pressed"));
    v.push(dd("press", "What it does", "", PRESSES));
    match opt_str(o_, "press", "") {
        "app" => v.push(o("app", "App", Ctl::App)),
        "link" => v.push(o("link", "Link", Ctl::Text(String::new()))),
        "cmd" => {
            v.push(o("cmd", "Command", Ctl::Text(String::new())));
            v.push(dd("cmdIn", "Where it runs", "", &[("", "By itself: a terminal if it needs one"), ("terminal", "In a terminal"), ("alone", "Without a window")]));
        }
        _ => {}
    }
    v.push(head("Changes by itself"));
    v.push(dd("when", "It's there", "", &[("", "Always"), ("song", "While there's a song"), ("playing", "While it plays"), ("silent", "While there's no song"), ("notes", "While notifications wait"), ("charging", "While the battery charges"), ("day", "By day"), ("night", "At night")]));
    v.push(dd("rule", "And a rule of its own", "", RULES));
    if !opt_str(o_, "rule", "").is_empty() {
        v.push(ddv("ruleBy", "It goes by", rule_by(o_), shows(true)));
        v.push(sl("ruleAt", "Above or below (% or degrees)", 80.0, 0.0, 100.0, 1.0));
        v.push(ch("ruleDo", "Then", "colour", &[("colour", "Another colour"), ("hide", "Hide it"), ("show", "Show it")]));
        if opt_str(o_, "ruleDo", "colour") == "colour" { v.push(col("ruleCol", "That colour")); }
    }
    v.push(head("Place"));
    let a = at(o_);
    for (k, (key, name)) in [("x", "From the left"), ("y", "From the top"), ("w", "Width"), ("h", "Height")].into_iter().enumerate() { v.push(sl(key, name, a[k] as f64, if k < 2 { -0.5 } else { 0.01 }, if k < 2 { 1.0 } else { 2.0 }, 0.005)); }
    v.push(sl("turn", "Angle", 0.0, 0.0, 359.0, 1.0));
    v.push(o("name", "Its name in the list", Ctl::Text(String::new())));
    v
}

// ── drawing ──

thread_local! {
    /// rings and bars on their way to a new number, and which widgets still move
    static GO: std::cell::RefCell<(Motion, std::collections::HashMap<String, bool>)> = std::cell::RefCell::new((Motion::default(), Default::default()));
    /// each number a graph shows, a sample a second
    static PAST: std::cell::RefCell<std::collections::HashMap<String, (std::time::Instant, std::collections::VecDeque<f32>)>> = std::cell::RefCell::new(Default::default());
}
pub fn moving(id: &str) -> bool { GO.with(|g| g.borrow().1.get(id).copied().unwrap_or(false)) }

/// what a widget shows now, in short: the same, and it isn't drawn again. Takes a sample for its graphs
pub fn stamp(opts: &Value, face: &str, f: &Facts, hover: Option<u8>, art: Option<&str>) -> String {
    let mut out = format!("cu|{hover:?}|{art:?}");
    for o in pieces(opts, face) {
        if !there(&o, f) { out.push_str("|-"); continue; }
        let t = opt_str(&o, "t", "text");
        match t {
            "text" => { out.push('|'); out.push_str(&words(&o, f)); }
            "ring" | "bar" => out.push_str(&format!("|{:.1}", read(shows_of(&o), &o, f).1.unwrap_or(0.0))),
            "graph" => { let id = shows_of(&o).to_string(); let v = read(&id, &o, f).1.unwrap_or(0.0); let n = sample(&id, v); out.push_str(&format!("|{n:?}")); }
            "shape" => { let l = opt_str(&o, "level", ""); out.push_str(&format!("|{:.1}", if l.is_empty() { 0.0 } else { read(l, &o, f).1.unwrap_or(0.0) })); }
            "icon" | "button" => { out.push('|'); out.push_str(icon_of(&o, f)); }
            _ => out.push('|'),
        }
        if ruled(&o, f) { out.push('!'); }
    }
    out
}
fn sample(id: &str, v: f32) -> std::time::Instant {
    PAST.with(|p| {
        let mut p = p.borrow_mut();
        let now = std::time::Instant::now();
        let e = p.entry(id.to_string()).or_insert_with(|| (now, [v].into()));
        if e.0.elapsed().as_millis() >= 950 { e.0 = now; e.1.push_back(v); while e.1.len() > 181 { e.1.pop_front(); } }
        e.0
    })
}
/// it shows something of the song, or plays one: the players are listened to
pub fn wants_song(opts: &Value, face: &str) -> bool {
    pieces(opts, face).iter().any(|o| matches!(opt_str(o, "shows", ""), "title" | "artist" | "album" | "songAt" | "songLen") || matches!(opt_str(o, "from", ""), "cover" | "play") || matches!(opt_str(o, "press", ""), "play" | "prev" | "next")
        || matches!(opt_str(o, "when", ""), "song" | "playing" | "silent") || opt_str(o, "ruleBy", "") == "songAt" || ["{title}", "{artist}", "{album}", "{songAt}", "{songLen}"].iter().any(|k| opt_str(o, "words", "").contains(k)))
}
/// a button named "play" is a pause while something plays
fn icon_of<'a>(o: &'a Value, f: &Facts) -> &'a str {
    let play = if f.media.playing { "pause" } else { "play_arrow" };
    match opt_str(o, "from", "") {
        "weather" => f.weather.map_or("cloud", |w| crate::desk::weather_icon(w.code, w.day)),
        "battery" => { let b = crate::wfaces::battery(); if b.charging { "battery_charging_full" } else if b.level < 0.15 { "battery_alert" } else { "battery_full" } }
        "volume" => if f.volume <= 0.001 { "volume_off" } else if f.volume < 0.4 { "volume_down" } else { "volume_up" },
        "play" => play,
        _ => match opt_str(o, "icon", if opt_str(o, "t", "") == "button" { "" } else { "star" }) { "play" => play, i => i },
    }
}

fn grad(a: Color, b: Option<Color>, bx: [f32; 4], deg: f32) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    let shader = b.and_then(|b| {
        let (cx, cy, r) = (bx[0] + bx[2] / 2.0, bx[1] + bx[3] / 2.0, deg.to_radians());
        let l = (bx[2] * r.cos()).abs() / 2.0 + (bx[3] * r.sin()).abs() / 2.0;
        LinearGradient::new(Point::from_xy(cx - l * r.cos(), cy - l * r.sin()), Point::from_xy(cx + l * r.cos(), cy + l * r.sin()), vec![GradientStop::new(0.0, a), GradientStop::new(1.0, b)], SpreadMode::Pad, Transform::identity())
    });
    match shader { Some(s) => p.shader = s, None => p.set_color(a) }
    p
}
/// a shape filled with one colour going over into another: its outline filled plain, then each pixel's
/// colour from a table (tiny-skia works each one out: a wide shape on the workbench took 35 ms)
fn fill_grad(pm: &mut PixmapMut, q: &Path, a: Color, b: Option<Color>, bx: [f32; 4], deg: f32) {
    let plain = |pm: &mut PixmapMut| pm.fill_path(q, &grad(a, b, bx, deg), tiny_skia::FillRule::Winding, Transform::identity(), None);
    let Some(b) = b else { return plain(pm) };
    let o = q.bounds();
    let (x0, y0) = ((o.left().floor() as i32).max(0), (o.top().floor() as i32).max(0));
    let (x1, y1) = ((o.right().ceil() as i32).min(pm.width() as i32), (o.bottom().ceil() as i32).min(pm.height() as i32));
    if x1 <= x0 || y1 <= y0 { return; }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let Some(mut px) = Pixmap::new(w as u32, h as u32) else { return plain(pm) };
    let white = Paint { anti_alias: true, shader: tiny_skia::Shader::SolidColor(Color::WHITE), ..Default::default() };
    px.fill_path(q, &white, tiny_skia::FillRule::Winding, Transform::from_translate(-x0 as f32, -y0 as f32), None);
    const N: usize = 1024;
    let tones: Vec<[u16; 4]> = (0..N).map(|i| {
        let k = i as f32 / (N - 1) as f32;
        let m = |p: f32, q: f32| p + (q - p) * k;
        let t = m(a.alpha(), b.alpha());
        [m(a.red(), b.red()) * t, m(a.green(), b.green()) * t, m(a.blue(), b.blue()) * t, t].map(|v| (v * 255.0).round() as u16)
    }).collect();
    let turn = deg.to_radians();
    let (cx, cy, dx, dy) = (bx[0] + bx[2] / 2.0, bx[1] + bx[3] / 2.0, turn.cos(), turn.sin());
    let long = ((bx[2] * dx).abs() + (bx[3] * dy).abs()).max(0.001);
    let pw = pm.width() as usize;
    let to = pm.data_mut();
    for y in 0..h {
        let at = |x: f32| (((x + x0 as f32 + 0.5 - cx) * dx + (y as f32 + y0 as f32 + 0.5 - cy) * dy) / long + 0.5) * (N - 1) as f32 + 0.5;
        let (from, step) = (at(0.0), dx / long * (N - 1) as f32);
        let row = &mut to[((y + y0 as usize) * pw + x0 as usize) * 4..][..w * 4];
        for (x, (d, m)) in row.chunks_exact_mut(4).zip(px.data()[y * w * 4..].chunks_exact(4)).enumerate() {
            let cov = m[3] as u32;
            if cov == 0 { continue; }
            let t = &tones[((from + step * x as f32).max(0.0) as usize).min(N - 1)];
            let left = 255 - (t[3] as u32 * cov + 127) / 255;
            for i in 0..4 { d[i] = ((t[i] as u32 * cov + d[i] as u32 * left + 127) / 255).min(255) as u8; }
        }
    }
}
fn poly(cx: f32, cy: f32, pts: impl Iterator<Item = (f32, f32)>) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.enumerate() { if i == 0 { pb.move_to(cx + x, cy + y); } else { pb.line_to(cx + x, cy + y); } }
    pb.close();
    pb.finish()
}
fn round_box(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 { return None; }
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let k = r * 0.5523;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y); p.line_to(x + w - r, y); p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r); p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h); p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r); p.cubic_to(x, y + r - k, x + r - k, y, x + r, y); p.close();
    p.finish()
}
fn shape(kind: &str, b: [f32; 4], corner: f32) -> Option<Path> {
    let [x, y, w, h] = b;
    let (cx, cy, m) = (x + w / 2.0, y + h / 2.0, w.min(h) / 2.0);
    let round = |n: usize, off: f32, f: &dyn Fn(usize) -> f32| -> Vec<(f32, f32)> { (0..n).map(|i| { let a = (i as f32 / n as f32 * 360.0 + off).to_radians(); (a.cos() * w / 2.0 * f(i), a.sin() * h / 2.0 * f(i)) }).collect() };
    match kind {
        "circle" => PathBuilder::from_circle(cx, cy, m),
        "line" => round_box(x, cy - (h / 2.0).min(w * 0.5), w, h.min(w), h),
        "triangle" => poly(cx, cy, [(0.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)].into_iter()),
        "hexagon" => poly(cx, cy, round(6, 0.0, &|_| 1.0).into_iter()),
        "star" => poly(cx, cy, round(10, -90.0, &|i| if i % 2 == 0 { 1.0 } else { 0.45 }).into_iter()),
        "heart" => poly(cx, cy, (0..72).map(|i| { let t = i as f32 / 72.0 * std::f32::consts::TAU; (16.0 * t.sin().powi(3) / 32.0 * w, -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos() + 2.6) / 29.0 * h) }).collect::<Vec<_>>().into_iter()),
        _ => round_box(x, y, w, h, corner),
    }
}
fn corner_of(o: &Value, w: f32, h: f32, d: f64) -> f32 { if crate::draw::look().square { 0.0 } else { w.min(h) / 2.0 * (opt_num(o, "cornerPc", d) as f32 / 100.0).clamp(0.0, 1.0) } }

/// words in a box: as big as fits it, or at a size, elided
#[allow(clippy::too_many_arguments)]
fn put_words(p: &mut Painter, pm: &mut PixmapMut, b: [f32; 4], t: &str, k: u8, size: f32, ink: Color, o: &Value, s: f32) {
    let [x, y, w, h] = b;
    if t.trim().is_empty() || w < 2.0 || h < 2.0 { return; }
    let line = |p: &Painter, px: f32| { let (a, d) = p.metrics(px, k); a - d };
    let lay = |p: &mut Painter, px: f32| -> Vec<String> { if opt_on(o, "wrap", false) { t.lines().flat_map(|q| crate::faces::wrap_pub(p, q, px, w, k)).collect() } else { vec![t.replace('\n', " ")] } };
    let wrap = opt_on(o, "wrap", false);
    let px = if size > 0.0 { size * s } else if wrap {
        let fits = |p: &mut Painter, px: f32| { let l = lay(p, px); l.len() as f32 * line(p, px) <= h && l.iter().all(|x| p.width_k(x, px, k) <= w + 0.5) };
        let (mut lo, mut hi) = (3.0f32, h / (line(p, 100.0) / 100.0));
        if fits(p, hi) { lo = hi; } else { for _ in 0..11 { let m = (lo + hi) / 2.0; if fits(p, m) { lo = m; } else { hi = m; } } }
        lo
    } else {
        // (one line: a box's height, no smaller than a third of it: past that it's cut with an ellipsis)
        let top = h / (line(p, 100.0) / 100.0);
        let tw = p.width_k(t, top, k).max(1.0);
        if tw > w { (top * w / tw).max(top * 0.5) } else { top }
    };
    let mut lines = lay(p, px);
    let l = line(p, px);
    if wrap { let most = ((h / l + 0.05).floor() as usize).max(1); if lines.len() > most { lines.truncate(most); if let Some(e) = lines.last_mut() { e.push('…'); } } }
    let (asc, _) = p.metrics(px, k);
    let all = lines.len() as f32 * l;
    let top = match opt_str(o, "alignY", "mid") { "top" => y, "bottom" => y + h - all, _ => y + (h - all) / 2.0 };
    for (i, ln) in lines.iter().enumerate() {
        let ln = p.fit(ln, px, k, w + 1.0);
        let tw = p.width_k(&ln, px, k);
        let tx = match opt_str(o, "align", "mid") { "left" => x, "right" => x + w - tw, _ => x + (w - tw) / 2.0 };
        let base = top + i as f32 * l + asc;
        if opt_on(o, "glow", false) { p.text_shadow(pm, &ln, tx, base, px, ink, k, 0.55, 1.5 * s, (px * 0.18).clamp(3.0, 40.0)); } else { p.text_at(pm, &ln, tx, base, px, ink, k); }
    }
}
fn letters(p: &mut Painter, o: &Value) -> u8 { let k = opt_str(o, "weight", "0").parse().unwrap_or(0); let f = opt_str(o, "font", ""); if f.is_empty() { k } else { p.font_k(f, k) } }

/// an icon as big as its box
fn put_icon(p: &mut Painter, pm: &mut PixmapMut, name: &str, b: [f32; 4], ink: Color, filled: bool) {
    let m = b[2].min(b[3]);
    if m >= 1.0 && !name.is_empty() { crate::cc::glyph_f(p, pm, name, b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, m, ink, 1.0, filled); }
}

/// one piece in its box (px). `v`: its number as it's shown on its way there
#[allow(clippy::too_many_arguments)]
fn piece(p: &mut Painter, pm: &mut PixmapMut, o: &Value, b: [f32; 4], s: f32, n: &Now, f: &Facts, v: f32, lit: bool) {
    let [x, y, w, h] = b;
    let t = opt_str(o, "t", "text");
    let start = if matches!(t, "text" | "icon") { p.colors.text } else { p.colors.accent };
    let red = p.colors.m("error", (255, 120, 110), 1.0);
    let on_rule = opt_str(o, "ruleDo", "colour") == "colour" && ruled(o, f);
    let ink = if on_rule { opt_col(p, o, "ruleCol", red) } else { opt_col(p, o, "col", start) };
    let two = (!on_rule && !opt_str(o, "col2", "").is_empty()).then(|| opt_col(p, o, "col2", ink));
    match t {
        "text" => { let k = letters(p, o); put_words(p, pm, b, &words(o, f), k, opt_num(o, "size", 0.0) as f32, ink, o, s); }
        "icon" => put_icon(p, pm, icon_of(o, f), b, ink, opt_on(o, "filled", false)),
        "image" => {
            let r = corner_of(o, w, h, 20.0);
            let fill_ = opt_str(o, "fit", "fill") == "fill";
            let own;
            let pic: Option<&Pixmap> = match opt_str(o, "from", "") { "cover" => n.art, "me" => n.avatar, _ => { own = crate::wfaces::pic_for(opt_str(o, "path", "").trim_start_matches("file://"), fill_, if fill_ { 11 } else { 12 }, w, h); own.as_ref() } };
            match pic {
                Some(px) => {
                    let (pw, ph) = (px.width() as f32, px.height() as f32);
                    let k = if fill_ { 0.0 } else { (w / pw).min(h / ph) };
                    let (bw, bh) = if fill_ { (w, h) } else { (pw * k, ph * k) };
                    crate::draw::exact(|| crate::wfaces::cover(pm, px, x + (w - bw) / 2.0, y + (h - bh) / 2.0, bw, bh, r.min(bw.min(bh) / 2.0), 1.0));
                }
                // (nothing to show yet: its place, so it can be found)
                None => { if let Some(q) = round_box(x, y, w, h, r) { fill(pm, &q, alpha(ink, 0.14)); } let m = w.min(h) * 0.42; put_icon(p, pm, if opt_str(o, "from", "") == "me" { "account_circle" } else if opt_str(o, "from", "") == "cover" { "music_note" } else { "image" }, [x + (w - m) / 2.0, y + (h - m) / 2.0, m, m], alpha(ink, 0.6), false); }
            }
        }
        "shape" => {
            let line = w.min(h) * (opt_num(o, "linePc", 0.0) as f32 / 100.0).clamp(0.0, 0.5);
            let i = line / 2.0;
            let Some(q) = shape(opt_str(o, "shape", "box"), [x + i, y + i, (w - line).max(0.5), (h - line).max(0.5)], corner_of(o, w - line, h - line, 20.0)) else { return };
            if !(line > 0.0 && opt_on(o, "hollow", false)) {
                if opt_str(o, "level", "").is_empty() { fill_grad(pm, &q, ink, two, b, opt_num(o, "gradTurn", 90.0) as f32); }
                else {
                    // (its shape faint, and filled from the bottom as far as the number says)
                    fill(pm, &q, alpha(ink, 0.18));
                    if let Some(mut px) = Pixmap::new(w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32) {
                        let mut paint = grad(ink, two, [0.0, 0.0, w, h], opt_num(o, "gradTurn", 90.0) as f32);
                        paint.anti_alias = true;
                        px.fill_path(&q, &paint, tiny_skia::FillRule::Winding, Transform::from_translate(-x, -y), None);
                        let cut = ((1.0 - (v / 100.0).clamp(0.0, 1.0)) * h).round() as usize * px.width() as usize * 4;
                        let end = cut.min(px.data().len());
                        px.data_mut()[..end].fill(0);
                        pm.draw_pixmap(0, 0, px.as_ref(), &PixmapPaint::default(), Transform::from_translate(x, y), None);
                    }
                }
            }
            if line > 0.0 { stroke(pm, &q, opt_col(p, o, "lineCol", p.colors.text), line); }
        }
        "ring" => {
            let m = w.min(h);
            let th = (m / 2.0 * (opt_num(o, "thickPc", 14.0) as f32 / 100.0) * 2.0).clamp(0.5, m / 2.0);
            let wavy = opt_on(o, "wavy", false);
            let amp = if wavy { (th * 0.35).min(m * 0.04) } else { 0.0 };
            let r = (m - th) / 2.0 - amp;
            if r <= 0.5 { return; }
            // (part of a circle: open at the bottom; a half stands in the middle of its box)
            let (a0, all) = match opt_str(o, "arc", "") { "three" => (135.0, 270.0), "half" => (180.0, 180.0), _ => (-90.0, 360.0) };
            let (cx, cy) = (x + w / 2.0, y + h / 2.0 + if all == 180.0 { r / 2.0 } else { 0.0 });
            let back = opt_on(o, "back", false);
            let arc = |from: f32, to: f32, amp: f32| -> Option<Path> {
                let mut pb = PathBuilder::new();
                let steps = ((to - from) / 2.0).ceil().max(1.0) as usize;
                let waves = (r * std::f32::consts::TAU / (th * 3.2).max(6.0)).round().max(6.0);
                for i in 0..=steps { let d = from + (to - from) * i as f32 / steps as f32; let rr = r + amp * (d.to_radians() * waves).sin(); let a = (if back { a0 + all - d } else { a0 + d }).to_radians(); let q = (cx + rr * a.cos(), cy + rr * a.sin()); if i == 0 { pb.move_to(q.0, q.1); } else { pb.line_to(q.0, q.1); } }
                pb.finish()
            };
            let cap = if opt_on(o, "flat", false) { LineCap::Butt } else { LineCap::Round };
            let st = Stroke { width: th, line_cap: cap, ..Default::default() };
            let track = opt_num(o, "track", 0.18) as f32;
            if track > 0.003 { if let Some(q) = arc(0.0, all, 0.0) { pm.stroke_path(&q, &grad(alpha(ink, track), None, b, 0.0), &st, Transform::identity(), None); } }
            let to = all * (v / 100.0).clamp(0.0, 1.0);
            if to > 0.2 { if let Some(q) = arc(0.0, to, amp) { pm.stroke_path(&q, &grad(ink, two, b, 90.0), &st, Transform::identity(), None); } }
        }
        "bar" => {
            let way = opt_str(o, "way", "left");
            let across = matches!(way, "left" | "right");
            let k = (v / 100.0).clamp(0.0, 1.0);
            let track = alpha(ink, opt_num(o, "track", 0.18) as f32);
            let r = corner_of(o, w, h, 100.0);
            let deg = match way { "right" => 180.0, "bottom" => 270.0, "top" => 90.0, _ => 0.0 };
            let paint = grad(ink, two, b, deg);
            match opt_str(o, "look", "") {
                "blocks" => {
                    let c = (opt_num(o, "count", 12.0) as usize).clamp(2, 60);
                    let len = if across { w } else { h };
                    let gap = (len / c as f32 * 0.22).min(6.0 * s);
                    let bl = (len - gap * (c - 1) as f32) / c as f32;
                    let on = (k * c as f32).round() as usize;
                    for i in 0..c {
                        let at = i as f32 * (bl + gap);
                        let q = match way { "right" => [x + w - at - bl, y, bl, h], "bottom" => [x, y + h - at - bl, w, bl], "top" => [x, y + at, w, bl], _ => [x + at, y, bl, h] };
                        if let Some(q) = round_box(q[0], q[1], q[2], q[3], corner_of(o, q[2], q[3], 100.0)) { if i < on { pm.fill_path(&q, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); } else { fill(pm, &q, track); } }
                    }
                }
                "wavy" => {
                    // (a line that waves as far as the number goes, straight after it)
                    let (len, wide) = if across { (w, h) } else { (h, w) };
                    let th = (wide * 0.42).max(1.0);
                    let (amp, wl) = ((wide - th) / 2.0, (wide * 2.2).max(8.0));
                    let pt = |d: f32, off: f32| match way { "right" => (x + w - d, y + h / 2.0 + off), "bottom" => (x + w / 2.0 + off, y + h - d), "top" => (x + w / 2.0 + off, y + d), _ => (x + d, y + h / 2.0 + off) };
                    let st = Stroke { width: th, line_cap: LineCap::Round, ..Default::default() };
                    let (a, z) = (th / 2.0, len - th / 2.0);
                    let to = a + (z - a) * k;
                    let path = |from: f32, to: f32, amp: f32| { let mut pb = PathBuilder::new(); let c = ((to - from) / 2.0).ceil().max(1.0) as usize; for i in 0..=c { let d = from + (to - from) * i as f32 / c as f32; let q = pt(d, amp * (d / wl * std::f32::consts::TAU).sin()); if i == 0 { pb.move_to(q.0, q.1); } else { pb.line_to(q.0, q.1); } } pb.finish() };
                    if to + th * 1.4 < z { if let Some(q) = path(to + th * 1.4, z, 0.0) { pm.stroke_path(&q, &grad(track, None, b, 0.0), &st, Transform::identity(), None); } }
                    if k > 0.001 { if let Some(q) = path(a, to, amp) { pm.stroke_path(&q, &paint, &st, Transform::identity(), None); } }
                }
                _ => {
                    if let Some(q) = round_box(x, y, w, h, r) { fill(pm, &q, track); }
                    // (never shorter than its rounding: a dot at the start, nothing at zero)
                    if k > 0.001 { let len = (if across { w } else { h } * k).max(2.0 * r);
                        let q = match way { "right" => [x + w - len, y, len, h], "bottom" => [x, y + h - len, w, len], "top" => [x, y, w, len], _ => [x, y, len, h] };
                        if let Some(q) = round_box(q[0], q[1], q[2], q[3], r) { pm.fill_path(&q, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); } }
                }
            }
        }
        "graph" => {
            let last = (opt_num(o, "last", 60.0) as usize).clamp(10, 180);
            let mut l: Vec<f32> = PAST.with(|q| q.borrow().get(shows_of(o)).map(|e| e.1.iter().rev().take(last + 1).rev().copied().collect()).unwrap_or_default());
            // (in the editor, nothing gathered yet: a line to see it by)
            if n.editing && l.len() < 20 { l = (0..=last).map(|i| 45.0 + 25.0 * (i as f32 * 0.31).sin() + 12.0 * (i as f32 * 0.83).cos()).collect(); }
            if l.is_empty() { l.push(v); }
            let th = (h.min(w) * (opt_num(o, "thickPc", 4.0) as f32 / 100.0)).max(1.0);
            let step = w / last as f32;
            let x0 = x + w - (l.len() - 1) as f32 * step;
            let yy = |v: f32| y + th / 2.0 + (h - th) * (1.0 - (v / 100.0).clamp(0.0, 1.0));
            if opt_str(o, "look", "area") == "bars" {
                let c = (last / 3).clamp(8, 40).min((w / (3.0 * s)).max(4.0) as usize);
                let bw = w / c as f32;
                for i in 0..c {
                    // (the busiest of the samples a bar stands for)
                    let (a, z) = (x + i as f32 * bw, x + (i + 1) as f32 * bw);
                    let v = l.iter().enumerate().filter(|(j, _)| { let q = x0 + *j as f32 * step; q >= a - 0.01 && q <= z + 0.01 }).map(|q| *q.1).fold(-1.0f32, f32::max);
                    if v < 0.0 { continue; }
                    let hh = ((v / 100.0).clamp(0.0, 1.0) * h).max(bw * 0.4);
                    if let Some(q) = round_box(a + bw * 0.14, y + h - hh, bw * 0.72, hh, bw * 0.3) { fill_grad(pm, &q, ink, two, b, 90.0); }
                }
                return;
            }
            let mut pb = PathBuilder::new();
            for (i, v) in l.iter().enumerate() { let q = (x0 + i as f32 * step, yy(*v)); if i == 0 { pb.move_to(q.0, q.1); if l.len() == 1 { pb.line_to(q.0 - 0.1, q.1); } } else { pb.line_to(q.0, q.1); } }
            if opt_str(o, "look", "area") == "area" && l.len() > 1 {
                let mut a = PathBuilder::new();
                a.move_to(x0, y + h); for (i, v) in l.iter().enumerate() { a.line_to(x0 + i as f32 * step, yy(*v)); } a.line_to(x + w, y + h); a.close();
                if let Some(q) = a.finish() { fill_grad(pm, &q, alpha(ink, 0.45), Some(alpha(two.unwrap_or(ink), 0.02)), b, 90.0); }
            }
            if let Some(q) = pb.finish() { pm.stroke_path(&q, &grad(ink, two, b, 0.0), &Stroke { width: th, line_cap: LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None); }
        }
        _ => {
            let bg = opt_str(o, "bg", "");
            let r = corner_of(o, w, h, 40.0);
            // (on its own colour the accent's own ink; else the colour itself)
            let over = p.colors.m("on_primary", (0, 0, 0), 1.0);
            let plain = opt_str(o, "col", "").is_empty() && !on_rule;
            let lum = |c: Color| 0.114 * c.red() + 0.587 * c.green() + 0.299 * c.blue();
            let own = match bg { "" if plain => over, "" => if lum(ink) > 0.55 { crate::draw::c(0, 0, 0, 255) } else { crate::draw::c(255, 255, 255, 255) }, _ if plain => p.colors.text, _ => ink };
            let own = opt_col(p, o, "ink", own);
            let hot = if lit { 1.0 } else { 0.0 };
            if let Some(q) = round_box(x, y, w, h, r) { match bg {
                "" => fill(pm, &q, mix_col(ink, own, 0.14 * hot)),
                "line" => { let lw = (1.5 * s).max(1.0); if hot > 0.0 { fill(pm, &q, alpha(ink, 0.12)); } if let Some(q) = round_box(x + lw / 2.0, y + lw / 2.0, w - lw, h - lw, r) { stroke(pm, &q, ink, lw); } }
                "none" => if hot > 0.0 { fill(pm, &q, alpha(ink, 0.14)) },
                _ => fill(pm, &q, alpha(ink, 0.14 + 0.1 * hot)),
            } }
            let (ic, lb) = (icon_of(o, f), opt_str(o, "label", ""));
            let m = w.min(h);
            if lb.trim().is_empty() { let q = m * 0.56; put_icon(p, pm, ic, [x + (w - q) / 2.0, y + (h - q) / 2.0, q, q], own, true); return; }
            let k = { let f = opt_str(o, "font", ""); if f.is_empty() { 5 } else { p.font_k(f, 5) } };
            // (wide: the icon beside the words; else over them)
            let side = w > h * 1.5;
            let (ib, tb) = if side { let q = h * 0.5; ([x + h * 0.28, y + (h - q) / 2.0, q, q], [x + h * if ic.is_empty() { 0.3 } else { 0.92 }, y + h * 0.26, w - h * if ic.is_empty() { 0.6 } else { 1.2 }, h * 0.48]) }
                else { let q = m * 0.42; ([x + (w - q) / 2.0, y + h * 0.16, q, q], if ic.is_empty() { [x + w * 0.1, y + h * 0.3, w * 0.8, h * 0.4] } else { [x + w * 0.08, y + h * 0.64, w * 0.84, h * 0.22] }) };
            put_icon(p, pm, ic, ib, own, true);
            put_words(p, pm, tb, lb, k, 0.0, own, &json!({ "align": if side && !ic.is_empty() { "left" } else { "mid" } }), s);
        }
    }
}

/// the whole widget: its card, then its pieces from the bottom up; the ones to press (`id`: whose
/// rings and bars these are)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, face: &str, id: &str) -> Buttons {
    crate::i18n::as_it_is(|| paint_all(p, pm, w, h, s, n, face, id))
}
#[allow(clippy::too_many_arguments)]
fn paint_all(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, face: &str, id: &str) -> Buttons {
    let base = crate::draw::theme_corner(80.0, 16.0);
    crate::faces::plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    own_card(p, pm, w, h, s, n, base);
    let f = Facts::of(n);
    let list = pieces(n.o, face);
    let mut out = Buttons::new();
    // (empty: said, not a bare card nobody knows what to do with)
    if list.is_empty() {
        nothing_yet(p, pm, w, h, s);
        return out;
    }
    if !n.editing { GO.with(|g| g.borrow_mut().0.begin()); }
    for (j, o) in list.iter().enumerate() {
        if !there(o, &f) { if !n.editing || opt_on(o, "off", false) { continue; } }
        let a = at(o);
        let b = [a[0] * w, a[1] * h, a[2] * w, a[3] * h];
        if b[2] < 1.0 || b[3] < 1.0 { continue; }
        let goal = goal_of(o, &f);
        // (what counts on, the song and the seconds, starts again from nothing at once)
        let v = if n.editing { goal } else { GO.with(|g| { let mut g = g.borrow_mut(); let m = mid(id, j); if goal < 3.0 && matches!(shows_of(o), "seconds" | "minutes" | "hours" | "songAt") { g.0.set(m, goal); } g.0.to(m, goal, 600.0, OUT_CUBIC) }) };
        let code = BASE + j as u8;
        let press = !opt_str(o, "press", "").is_empty();
        let lit = n.hover == Some(code);
        // (there only at times: faint in the editor, so it can be found)
        let op = (opt_num(o, "alpha", 1.0) as f32).clamp(0.0, 1.0) * if !there(o, &f) { 0.3 } else if press && lit && opt_str(o, "t", "") != "button" { 0.75 } else { 1.0 };
        let turn = opt_num(o, "turn", 0.0) as f32;
        if op >= 0.999 && turn.abs() < 0.05 { piece(p, pm, o, b, s, n, &f, v, lit); }
        else {
            // (on a picture of its own, laid in turned and as strong as it says)
            let room = (8.0 * s).ceil();
            let (ox, oy) = (b[0].floor() - room, b[1].floor() - room);
            let (tw, th) = ((b[2] + 2.0 * room + 2.0).ceil() as u32, (b[3] + 2.0 * room + 2.0).ceil() as u32);
            let Some(mut px) = Pixmap::new(tw, th) else { continue };
            piece(p, &mut px.as_mut(), o, [b[0] - ox, b[1] - oy, b[2], b[3]], s, n, &f, v, lit);
            pm.draw_pixmap(0, 0, px.as_ref(), &PixmapPaint { opacity: op, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_translate(ox, oy).post_concat(Transform::from_rotate_at(turn, b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)), None);
        }
        if press { out.push((b[0] / s, b[1] / s, b[2] / s, b[3] / s, code)); }
    }
    if !n.editing { GO.with(|g| { let mut g = g.borrow_mut(); let m = g.0.moving; g.1.insert(id.to_string(), m); }); }
    out
}

fn goal_of(o: &Value, f: &Facts) -> f32 {
    match opt_str(o, "t", "") { "ring" | "bar" => read(shows_of(o), o, f).1.unwrap_or(0.0), "shape" => { let l = opt_str(o, "level", ""); if l.is_empty() { 0.0 } else { read(l, o, f).1.unwrap_or(0.0) } } "graph" => read(shows_of(o), o, f).1.unwrap_or(0.0), _ => 0.0 }
}
fn own_card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, base: f32) {
    // (a colour of its own over the card's, inside its edge)
    if !opt_str(n.o, "cardCol", "").is_empty() && opt_str(n.o, "background", "blur") != "clear" {
        let r = crate::faces::plate_r(n.o, base, w / s, h / s) * s;
        let a = opt_num(n.o, "cardA", 1.0) as f32;
        let one = alpha(opt_col(p, n.o, "cardCol", p.colors.accent), a);
        let two = (!opt_str(n.o, "cardCol2", "").is_empty()).then(|| alpha(opt_col(p, n.o, "cardCol2", p.colors.accent), a));
        if let Some(q) = round_box(s, s, w - 2.0 * s, h - 2.0 * s, r - s) { fill_grad(pm, &q, one, two, [0.0, 0.0, w, h], opt_num(n.o, "gradTurn", 90.0) as f32); }
    }
}
fn nothing_yet(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32) {
    let q = (w.min(h) * 0.34).min(56.0 * s);
    put_icon(p, pm, "add_circle", [(w - q) / 2.0, h * 0.42 - q / 2.0, q, q], alpha(p.colors.text, 0.5), false);
    put_words(p, pm, [w * 0.08, h * 0.68, w * 0.84, h * 0.14], crate::i18n::tr("Nothing on it yet"), 0, 0.0, alpha(p.colors.text, 0.6), &Value::Null, s);
}

/// The widget on the workbench, kept in parts: its card, each piece as a picture of its own, and all
/// of it together. A piece carried or sized changes only where it was and where it is; drawn whole at
/// each step it took 20 to 30 ms, eight frames of a fast screen
pub struct Layers { key: u64, from: u64, pub full: Pixmap, card: Pixmap, list: Vec<Layer>,
    /// some of its pieces are still to be drawn: they come with the next pictures
    pub more: bool }
#[derive(Default)]
struct Layer { key: u64, px: Option<Pixmap>, at: (i32, i32),
    /// from its middle to its picture's corner
    off: (i32, i32) }
/// a picture cut to what's on it, and how far in that begins
fn cut(px: &Pixmap) -> Option<(Pixmap, i32, i32)> {
    let (w, h) = (px.width() as usize, px.height() as usize);
    let row = |y: usize| &px.data()[y * w * 4..(y + 1) * w * 4];
    let some = |y: &usize| row(*y).chunks_exact(4).any(|c| c[3] != 0);
    let (top, low) = ((0..h).find(some)?, (0..h).rev().find(some)?);
    let (mut l, mut r) = (w, 0);
    for y in top..=low {
        if let Some(x) = row(y).chunks_exact(4).position(|c| c[3] != 0) { l = l.min(x); }
        if let Some(x) = row(y).chunks_exact(4).rposition(|c| c[3] != 0) { r = r.max(x); }
    }
    let mut to = Pixmap::new((r + 1 - l) as u32, (low + 1 - top) as u32)?;
    let n = (r + 1 - l) * 4;
    for (k, line) in to.data_mut().chunks_exact_mut(n).enumerate() { line.copy_from_slice(&row(top + k)[l * 4..l * 4 + n]); }
    Some((to, l as i32, top as i32))
}
impl Layer { fn bx(&self) -> [i32; 4] { self.px.as_ref().map_or([0; 4], |p| [self.at.0, self.at.1, p.width() as i32, p.height() as i32]) } }

/// what one of them shows now, for its picture on the workbench (a graph's line as it was drawn)
fn says(o: &Value, f: &Facts) -> String {
    let n = |l: &str| read(l, o, f).1.unwrap_or(0.0);
    let t = match opt_str(o, "t", "text") {
        "text" => words(o, f),
        "ring" | "bar" => format!("{:.2}", n(shows_of(o))),
        "shape" => { let l = opt_str(o, "level", ""); if l.is_empty() { String::new() } else { format!("{:.2}", n(l)) } }
        "icon" | "button" => icon_of(o, f).to_string(),
        "image" => format!("{}|{}", f.media.title, f.media.artist),
        _ => String::new(),
    };
    if ruled(o, f) { t + "!" } else { t }
}
/// brought up to date; what changed of it (px). `key`: what its card is drawn from, `from`: what
/// its pieces are, beside what each one says
#[allow(clippy::too_many_arguments)]
pub fn layers(p: &mut Painter, keep: &mut Option<Layers>, w: u32, h: u32, s: f32, n: &Now, face: &str, key: u64, from: u64) -> Vec<[i32; 4]> {
    crate::i18n::as_it_is(|| {
        let (wf, hf) = (w as f32, h as f32);
        let mut whole = false;
        let began = std::time::Instant::now();
        if keep.as_ref().is_none_or(|k| k.key != key || k.from != from || (k.full.width(), k.full.height()) != (w, h)) {
            let (Some(mut card), Some(full)) = (Pixmap::new(w, h), Pixmap::new(w, h)) else { return Vec::new() };
            let base = crate::draw::theme_corner(80.0, 16.0);
            crate::faces::plate(p, &mut card.as_mut(), 0.0, 0.0, wf, hf, s, n, base);
            own_card(p, &mut card.as_mut(), wf, hf, s, n, base);
            // (its card changed: the pieces on it are as they were)
            let same = keep.take().filter(|k| k.from == from && (k.full.width(), k.full.height()) == (w, h)).map(|k| k.list);
            *keep = Some(Layers { key, from, full, card, list: same.unwrap_or_default(), more: false });
            whole = true;
        }
        crate::prof::mark("card");
        let Some(k) = keep.as_mut() else { return Vec::new() };
        let all = [0, 0, w as i32, h as i32];
        let list = pieces(n.o, face);
        if list.is_empty() {
            k.full.data_mut().copy_from_slice(k.card.data());
            nothing_yet(p, &mut k.full.as_mut(), wf, hf, s);
            k.list.clear();
            return vec![all];
        }
        let f = Facts::of(n);
        let first = whole || k.list.is_empty();
        k.more = false;
        // (opened: as many as a frame has room for, the rest while it fades in. All at once they
        // held everything up for a tenth of a second)
        let mut made = whole;
        let was: Vec<(u64, [i32; 4])> = k.list.iter().map(|l| (l.key, l.bx())).collect();
        let mut old = std::mem::take(&mut k.list);
        for o in &list {
            let a = at(o);
            let b = [a[0] * wf, a[1] * hf, a[2] * wf, a[3] * hf];
            let here = there(o, &f);
            if !here && opt_on(o, "off", false) || b[2] < 1.0 || b[3] < 1.0 { k.list.push(Layer::default()); continue; }
            let turn = opt_num(o, "turn", 0.0) as f32;
            // (the same wherever it is: moved, its picture stays)
            let id = {
                use std::hash::{Hash, Hasher};
                let mut q = o.clone();
                if let Some(m) = q.as_object_mut() { m.remove("x"); m.remove("y"); m.remove("name"); }
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (q.to_string(), b[2].to_bits(), b[3].to_bits(), here, says(o, &f)).hash(&mut h);
                h.finish() | 1
            };
            let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
            let mid = (cx.round() as i32, cy.round() as i32);
            if let Some(i) = old.iter().position(|l| l.key == id && l.px.is_some()) {
                let mut l = std::mem::take(&mut old[i]);
                l.at = (mid.0 + l.off.0, mid.1 + l.off.1);
                k.list.push(l);
                continue;
            }
            if made && began.elapsed().as_micros() > 4000 { k.more = true; k.list.push(Layer::default()); continue; }
            made = true;
            // (there only at times: faint, so it can be found)
            let op = (opt_num(o, "alpha", 1.0) as f32).clamp(0.0, 1.0) * if here { 1.0 } else { 0.3 };
            // (room for a shadow and thick lines; a whole number of pixels round its middle, so it
            // lands on the screen's own)
            let room = (14.0 * s).ceil();
            let even = |v: f32| ((v / 2.0).ceil() * 2.0) as u32;
            let (tw, th) = (even(b[2] + 2.0 * room), even(b[3] + 2.0 * room));
            let px = Pixmap::new(tw, th).and_then(|mut px| {
                piece(p, &mut px.as_mut(), o, [(tw as f32 - b[2]) / 2.0, (th as f32 - b[3]) / 2.0, b[2], b[3]], s, n, &f, goal_of(o, &f), false);
                if op >= 0.999 && turn.abs() < 0.05 { return Some(px); }
                if turn.abs() < 0.05 { let k = (op * 256.0) as u16; for v in px.data_mut() { *v = ((*v as u16 * k) >> 8) as u8; } return Some(px); }
                let nw = even((tw as f32).hypot(th as f32));
                let nh = nw;
                let mut to = Pixmap::new(nw, nh)?;
                let (mx, my) = (nw as f32 / 2.0, nh as f32 / 2.0);
                to.draw_pixmap(0, 0, px.as_ref(), &PixmapPaint { opacity: op, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
                    Transform::from_translate(mx - tw as f32 / 2.0, my - th as f32 / 2.0).post_concat(Transform::from_rotate_at(turn, mx, my)), None);
                Some(to)
            });
            let half = px.as_ref().map_or((0, 0), |p| (p.width() as i32 / 2, p.height() as i32 / 2));
            let off = |l: i32, t: i32| (l - half.0, t - half.1);
            k.list.push(match px.as_ref().and_then(cut) { Some((px, l, t)) => { let o = off(l, t); Layer { key: id, px: Some(px), at: (mid.0 + o.0, mid.1 + o.1), off: o } } None => Layer { key: id, ..Default::default() } });
        }
        let mut hurt = Vec::new();
        if first { hurt.push(all); } else {
            for j in 0..was.len().max(k.list.len()) {
                let (a, b) = (was.get(j).copied().unwrap_or((0, [0; 4])), k.list.get(j).map_or((0, [0; 4]), |l| (l.key, l.bx())));
                if a != b { hurt.push(a.1); hurt.push(b.1); }
            }
        }
        let hurt: Vec<[i32; 4]> = hurt.into_iter().map(|r| { let (x, y) = (r[0].max(0), r[1].max(0)); [x, y, (r[0] + r[2]).min(all[2]) - x, (r[1] + r[3]).min(all[3]) - y] }).collect();
        let hurt = crate::widpaint::merge(hurt);
        let row = w as usize * 4;
        for r in &hurt {
            for y in r[1] as usize..(r[1] + r[3]) as usize { let o = y * row + r[0] as usize * 4; let to = o + r[2] as usize * 4; k.full.data_mut()[o..to].copy_from_slice(&k.card.data()[o..to]); }
            for l in &k.list { if let Some(px) = &l.px { crate::draw::blit_over(&mut k.full.as_mut(), px, l.at.0, l.at.1, Some((r[0], r[1], r[0] + r[2], r[1] + r[3]))); } }
        }
        hurt
    })
}

// ── a press ──

#[derive(Clone, PartialEq, Debug)]
pub enum Press { Play, Prev, Next, Mute, Lock, Page(String), App(String), Link(String), /// and where it runs (runcmd::run)
    Cmd(String, String) }
pub fn press(opts: &Value, face: &str, code: u8) -> Option<Press> {
    let l = pieces(opts, face);
    let o = l.get(code.checked_sub(BASE)? as usize)?;
    let own = |k: &str| Some(opt_str(o, k, "").trim().to_string()).filter(|t| !t.is_empty());
    Some(match opt_str(o, "press", "") {
        "" => return None,
        "play" => Press::Play, "prev" => Press::Prev, "next" => Press::Next, "mute" => Press::Mute, "lock" => Press::Lock,
        "app" => Press::App(own("app")?), "link" => Press::Link(link(&own("link")?)?), "cmd" => Press::Cmd(own("cmd")?, opt_str(o, "cmdIn", "").into()),
        p if PRESSES.iter().any(|x| x.0 == p) => Press::Page(p.into()),
        _ => return None,
    })
}
/// a link as it's opened: a page (https:// put before one without), or a file or folder of yours
fn link(t: &str) -> Option<String> {
    if t.starts_with('/') { return Some(t.into()); }
    if let Some(r) = t.strip_prefix("~/") { return Some(format!("{}/{r}", std::env::var("HOME").ok()?)); }
    if t.starts_with('-') || t.contains(char::is_whitespace) { return None; }
    match t.split_once("://") { Some((s, _)) => ["http", "https", "steam"].contains(&s.to_lowercase().as_str()).then(|| t.to_string()), None if t.contains('.') => Some(format!("https://{t}")), None => None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a shape's gradient from a table is the one the library works out pixel by pixel
    #[test]
    fn a_gradient_from_a_table_is_the_librarys() {
        for (deg, a, b) in [(90.0, (255, 60, 20, 255), (20, 40, 255, 255)), (0.0, (255, 255, 255, 115), (255, 255, 255, 5)), (37.0, (0, 200, 90, 200), (250, 0, 250, 40))] {
            let (mut one, mut two) = (Pixmap::new(300, 200).unwrap(), Pixmap::new(300, 200).unwrap());
            let bg = crate::draw::c(40, 44, 52, 255);
            one.fill(bg); two.fill(bg);
            let bx = [12.5, 8.25, 260.0, 170.5];
            let q = round_box(bx[0], bx[1], bx[2], bx[3], 30.0).unwrap();
            let (a, b) = (crate::draw::c(a.0, a.1, a.2, a.3), crate::draw::c(b.0, b.1, b.2, b.3));
            one.fill_path(&q, &grad(a, Some(b), bx, deg), tiny_skia::FillRule::Winding, Transform::identity(), None);
            fill_grad(&mut two.as_mut(), &q, a, Some(b), bx, deg);
            let far = one.data().iter().zip(two.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            assert!(far <= 4, "{deg}: {far} apart");
        }
    }
    fn facts(m: &crate::widgets::Media) -> Facts<'_> { Facts { hms: (14, 5, 9), user: "sam", sys: crate::widgets::Sys { cpu: 0.42, mem: 0.6, gpu: 0.1, temp: 71.0, gpu_temp: 0.0, mem_used: 0, mem_total: 0, cpu_avg: 0.0 }, media: m, volume: 0.5, weather: None, notes: 2 } }

    #[test]
    fn the_pieces_icons_are_there() { for t in TYPES { assert_ne!(crate::glyphs::icon(t.2), crate::glyphs::icon("info"), "{}", t.2); } }
    #[test]
    fn words_take_in_what_is_shown() {
        let m = crate::widgets::Media::default();
        let f = facts(&m);
        assert_eq!(words(&json!({ "t": "text", "words": "CPU {cpu} {nope} {", "hour12": false }), &f), "CPU 42% {nope} {");
        assert_eq!(words(&json!({ "t": "text", "shows": "time", "hour12": false, "before": "It's ", "after": "!" }), &f), "It's 14:05!");
        assert_eq!(words(&json!({ "t": "text", "shows": "title", "before": "Now: " }), &f), "", "no song, no bare 'Now:'");
        assert_eq!(words(&json!({ "t": "text", "shows": "user", "case": "upper" }), &f), "SAM");
    }

    #[test]
    fn a_rule_changes_or_hides_a_piece() {
        let m = crate::widgets::Media::default();
        let f = facts(&m);
        let hot = json!({ "t": "ring", "shows": "cpuTemp", "rule": "above", "ruleAt": 70 });
        assert!(ruled(&hot, &f) && there(&hot, &f));
        let mut hide = hot.clone(); hide["ruleDo"] = json!("hide"); assert!(!there(&hide, &f));
        hide["rule"] = json!("below"); assert!(there(&hide, &f));
        assert!(!there(&json!({ "t": "text", "when": "song" }), &f) && there(&json!({ "t": "text", "when": "silent" }), &f) && there(&json!({ "t": "text", "when": "notes" }), &f));
        assert!(!there(&json!({ "t": "text", "off": true }), &f));
    }

    #[test]
    fn a_date_is_counted_to() {
        let t = crate::wfaces::today();
        assert_eq!(days_until(&format!("{}-{}-{}", t.year, t.mon + 1, t.mday)), Some(0));
        assert!(days_until("12-31").is_some_and(|d| (0..366).contains(&d)));
        assert!(days_until("02-29").is_some_and(|d| (0..2923).contains(&d)));
        for bad in ["", "soon", "2026-13-01", "2026-02-30", "1"] { assert_eq!(days_until(bad), None, "{bad}"); }
    }

    #[test]
    fn links_are_pages_and_files_alone() {
        assert_eq!(link("example.org/a").as_deref(), Some("https://example.org/a"));
        for bad in ["javascript:alert(1)", "-x", "a b.c", "data://x", "word"] { assert_eq!(link(bad), None, "{bad}"); }
    }

    /// every type of piece, look and start is drawn, at any size, without a panic, and its settings
    /// are ones the editor has
    #[test]
    fn everything_is_drawn() {
        let mut p = Painter::new();
        let m = crate::widgets::Media { title: "Song".into(), artist: "Somebody".into(), playing: true, pos: 30.0, len: 120.0, ..Default::default() };
        for f in crate::wspec::kind(KIND).unwrap().faces { for (w, h) in [(60, 60), (320, 140), (900, 300)] {
            let mut px = Pixmap::new(w, h).unwrap();
            let o = Value::Null;
            let n = Now { hms: (9, 41, 30), user: "sam", notes: 1, media: &m, art: None, hover: None, avatar: None, volume: 0.4, levels: &[], hold: None, fp: Default::default(), o: &o, frost: false, sys: facts(&m).sys, weather: None, feed: &[], editing: false };
            let hits = paint(&mut p, &mut px.as_mut(), w as f32, h as f32, 1.0, &n, f.id, "x");
            assert!(px.data().iter().any(|b| *b > 0), "{}", f.id);
            assert_eq!(hits.len(), start(f.id).iter().filter(|o| !opt_str(o, "press", "").is_empty()).count());
            for h in hits { assert!(press(&o, f.id, h.4).is_some()); }
        } }
        // (each choice of each drop-down of each type)
        for (t, _, _) in TYPES {
            let base = fresh(t, 300.0, 200.0);
            let mut all = vec![base.clone()];
            for op in options(&base) { if let Ctl::Dropdown(_, l) | Ctl::Choice(_, l) = op.ctl { for (v, _) in l { let mut b = base.clone(); b[&op.key] = json!(v); b["col2"] = json!("secondary"); b["linePc"] = json!(5); all.push(b); } } }
            for b in all {
                let opts = json!({ "pieces": [b] });
                let mut px = Pixmap::new(300, 200).unwrap();
                let n = Now { hms: (9, 41, 30), user: "sam", notes: 1, media: &m, art: None, hover: Some(BASE), avatar: None, volume: 0.4, levels: &[], hold: None, fp: Default::default(), o: &opts, frost: false, sys: facts(&m).sys, weather: None, feed: &[], editing: true };
                paint(&mut p, &mut px.as_mut(), 300.0, 200.0, 1.0, &n, "empty", "y");
                assert!(!options(&b).is_empty());
            }
        }
    }
}
