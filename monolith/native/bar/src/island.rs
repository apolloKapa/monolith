//! The bar when Desktop mode is off, as the shell's island/IslandBar.qml: one bar along the top (or
//! the bottom) with your modules in its zones (Settings → Bar: left, left of the middle, the middle,
//! right of it, right, and "free" ones at their own place along it). Its style: Solid (a floating
//! bar), Island (hanging from the screen's edge), Fill / Frame (the whole edge) or Modular (each
//! zone on a pill of its own); its length fits the modules, a share of the screen, or exact pixels.
//! Each module is the shell's: its padding, its icon at 18 px, the stats' numbers in the small
//! size. The dock (your apps) is its own surface (dock.rs).

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::desk::{Hit, Weather};
use crate::draw::Painter;
use crate::glyphs::icon;

/// the bar's settings
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub style: String,
    pub bottom: bool,
    pub height: u32,
    /// "fit", "percent" or "px", and the share / the pixels
    pub len_mode: String,
    pub len: f64,
    pub len_px: f64,
    pub min_w: f64,
    /// when it shows: "always", "dodge" (out of a window's way), "edge" (away until its edge is touched)
    pub show: String,
    /// the gap from the screen's edge (floating styles)
    pub margin: u32,
    /// outLeft, left, leftMid, center, midRight, right, outRight; free ones at their place (0 … 1)
    pub zones: [Vec<String>; 7],
    pub free: Vec<(String, f64)>,
    pub gap: f32,
    /// between the zones when the bar fits them (bar.sectionGap)
    pub section_gap: f32,
    /// the visualizer with nothing playing too
    pub vis_always: bool,
    pub pills: bool,
    pub opacity: f32,
    pub stats: Vec<String>,
    pub hidden: Vec<String>,
    /// the bar's settings whole: each module's own options (Settings → Bar → its modules)
    pub opts: serde_json::Value,
    /// "°C" or "°F" (General → Temperature units)
    pub unit: &'static str,
}

/// Desktop mode is off: this bar is the one
pub fn on() -> bool { crate::prefs::load()["desktop"]["enabled"].as_bool() != Some(true) }

impl Spec {
    pub fn load() -> Spec { Spec::of(&crate::prefs::load()) }

    /// the bar's settings out of the settings file's contents
    pub fn of(v: &serde_json::Value) -> Spec {
        let b = &v["bar"];
        let s = |k: &str, d: &str| b[k].as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string();
        let n = |k: &str, d: f64| b[k].as_f64().unwrap_or(d);
        let shape = s("shape", "island");
        let style = b["style"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if shape == "full" { "fill".into() } else { "island".into() });
        let full = style != "island";
        let len_mode = if style == "frame" { "percent".to_string() } else { b["lengthMode"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if full { "percent".into() } else { "fit".into() }) };
        let list = |k: &str| -> Vec<String> { b["modules"][k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
        // (nothing set, a fresh install: the shell's default modules, as Settings → Bar shows them;
        // without them the bar was empty)
        let zones: [Vec<String>; 7] = if b["modules"].is_object() { ["outLeft", "left", "leftMid", "center", "midRight", "right", "outRight"].map(list) }
            else { let z = crate::barpage::zones(v); std::array::from_fn(|i| z.get(i).cloned().unwrap_or_default()) };
        let free = list("free").into_iter().map(|m| { let at = b["freeAt"][m.as_str()].as_f64().unwrap_or(0.5); (m, at) }).collect();
        let floats = style == "solid" || style == "modular";
        Spec {
            bottom: s("position", "top") == "bottom",
            height: n("height", 40.0).clamp(24.0, 96.0) as u32,
            len: if style == "frame" { 1.0 } else { n("length", 1.0) },
            len_px: n("lengthPx", 1200.0),
            min_w: n("minWidth", 460.0),
            show: s("show", "always").to_string(),
            margin: if floats { n("margin", 8.0).max(0.0) as u32 } else { 0 },
            zones, free,
            gap: n("gap", 2.0) as f32,
            section_gap: n("sectionGap", 14.0) as f32,
            vis_always: b["vis"]["always"].as_bool() == Some(true),
            pills: b["pills"].as_bool() == Some(true),
            opacity: n("opacity", 1.0).clamp(0.0, 1.0) as f32,
            stats: b["stats"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| vec!["cpu".into(), "temp".into()]),
            hidden: b["hiddenScreens"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect(),
            opts: b.clone(),
            unit: if v["weather"]["unit"].as_str() == Some("imperial") { "°F" } else { "°C" },
            len_mode, style,
        }
    }

    /// the bar's length on a screen this wide, holding modules this wide (Theme.barWidth)
    pub fn width(&self, screen_w: f64, content: f64) -> u32 {
        let room = (screen_w - 2.0 * self.margin as f64).max(100.0);
        let want = match self.len_mode.as_str() { "px" => self.len_px, "percent" => room * self.len, _ => self.min_w.max(content) };
        want.max(content).min(room).round() as u32
    }

    /// a module's option ("ws.hideEmpty", "media.maxWidth"): bar.<that>
    pub fn opt(&self, k: &str) -> &serde_json::Value { k.split('.').fold(&self.opts, |at, part| &at[part]) }
    pub fn on(&self, k: &str, d: bool) -> bool { self.opt(k).as_bool().unwrap_or(d) }
    pub fn num(&self, k: &str, d: f64) -> f32 { self.opt(k).as_f64().unwrap_or(d) as f32 }
    pub fn word(&self, k: &str, d: &str) -> String { self.opt(k).as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string() }
    /// the workspaces' style (bar.workspaces)
    pub fn ws_style(&self) -> String { self.word("workspaces", "pills") }

    /// the room it keeps from the windows
    pub fn reserve(&self) -> i32 { (self.height + self.margin) as i32 }
}

/// what the modules show
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Data {
    pub cpu: u32, pub mem: u32, pub gpu: u32, pub temp: f32,
    pub notes: usize, pub dnd: bool, pub net: String, pub volume: Option<(f32, bool)>,
    pub game: bool, pub night: bool, pub awake: bool,
    pub hms: (u32, u32, u32), pub date: (String, String),
    pub weather: Option<Weather>,
    pub ws: Vec<crate::niri::Workspace>,
    pub title: String, pub media: String, pub layout: String,
    pub battery: Option<(f32, bool)>,
    pub apps: Vec<crate::desk::App>,
    pub tray: usize,
    /// the graphics memory in use (%), the graphics card's temperature
    pub vram: u32, pub gtemp: f32,
    /// the song's artist, whether it has a cover; the focused window's app (its name, its id)
    pub artist: String, pub art: bool, pub app: (String, String),
    /// Bluetooth: on, how many devices are connected (None: no adapter)
    pub bt: Option<(bool, usize)>,
    /// which bar this is (a number of its own), and where the pointer is along it (logical; None: not on it)
    pub bar_id: usize, pub hover: Option<f32>,
}

thread_local! {
    /// the modules' lighting up under the pointer, on its way in or out (the shell's Pressable: 220 ms)
    static HOVER: std::cell::RefCell<crate::draw::Motion> = std::cell::RefCell::new(Default::default());
}
/// whether a module's highlight is still fading (another frame wanted)
pub fn hover_moving() -> bool { crate::barclock::moving() || HOVER.with(|h| h.borrow().moving) || WS_MOVE.with(|w| w.borrow().values().any(|m| m.2.elapsed().as_secs_f32() * 1000.0 < m.3)) }

thread_local! {
    /// each bar's workspace switch on its way (Bar → Workspaces → Switching animation): the lit
    /// mark's start and end (x, w, logical), when it started, how long it takes
    static WS_MOVE: std::cell::RefCell<std::collections::HashMap<usize, ((f32, f32), (f32, f32), std::time::Instant, f32, u64)>> = std::cell::RefCell::new(Default::default());
}

impl Data {
    /// something of everything, for Settings' previews: four workspaces (the second open, the first
    /// three with windows), a song, a battery at 72 %…
    pub fn sample() -> Data {
        let (hms, d1, d2) = crate::stats::clock_parts();
        Data { cpu: 12, mem: 48, gpu: 30, temp: 52.0, notes: 2, dnd: false, net: "wifi".into(), volume: Some((0.6, false)), game: false, night: false, awake: false, hms, date: (d1, d2),
            weather: Some(Weather { temp: 18.0, code: 2, day: true, feels: 16.0, city: String::new(), hours: Vec::new(), rain: Vec::new(), days: Vec::new() }),
            ws: (1..=4u64).map(|i| crate::niri::Workspace { id: 1_000_000 + i, idx: i, output: None, active: i == 2, focused: i == 2, has_windows: i <= 3 }).collect(),
            title: "Notes — Text editor".into(), media: "Song title".into(), layout: "English (US)".into(), battery: Some((0.72, false)), apps: Vec::new(), tray: 0, vram: 24, gtemp: 55.0,
            artist: "Artist".into(), art: false, app: ("Text editor".into(), "org.gnome.TextEditor".into()), bt: Some((true, 1)), bar_id: usize::MAX, hover: None }
    }
}

/// one module by itself, for Settings' previews: drawn from `x` when `pm` is given; its width
#[allow(clippy::too_many_arguments)]
pub fn sample(p: &mut Painter, pm: Option<&mut PixmapMut>, name: &str, x: f32, mid: f32, s: f32, spec: &Spec, d: &Data) -> f32 {
    let levels = [0.3, 0.6, 0.9, 0.5, 0.7, 0.4, 0.8, 0.35, 0.55, 0.75, 0.45, 0.65];
    let mut sp = spec.clone();
    sp.vis_always = true;
    module(p, pm, name, x, mid, s, (spec.height as f32 - 10.0) * s, &sp, d, &[], &levels, &mut Vec::new())
}

thread_local! {
    /// the playing song's cover, for the media module (set when it changes)
    static ART: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
}
pub fn set_art(px: Option<&Pixmap>) { ART.with(|a| *a.borrow_mut() = px.cloned()); }

/// a workspace's mark in a style (the shell's wsLook): how long along the bar, how thick across,
/// how round (1: a pill), its fill, its edge's width, whether it's numbered
struct WsLook { along: f32, across: f32, round: f32, fill: Color, edge: f32, num: bool }
fn ws_look(st: &str, active: bool, busy: bool, accent: Color, mid: Color, text: Color, high: Color) -> WsLook {
    let faint = alpha(text, 0.22);
    let none = Color::TRANSPARENT;
    let l = |along: f32, across: f32, round: f32, fill: Color, edge: f32, num: bool| WsLook { along, across, round, fill, edge, num };
    match st {
        "dots" => l(if active { 11.0 } else { 9.0 }, if active { 11.0 } else { 9.0 }, 1.0, if active { accent } else if busy { mid } else { faint }, 0.0, false),
        "numbers" => l(22.0, 22.0, 1.0, if active { accent } else { none }, 0.0, true),
        "numberPills" => l(if active { 34.0 } else { 20.0 }, 20.0, 1.0, if active { accent } else if busy { high } else { none }, 0.0, true),
        "lines" => l(4.0, if active { 22.0 } else { 14.0 }, 1.0, if active { accent } else if busy { mid } else { faint }, 0.0, false),
        "squares" => l(13.0, 13.0, 0.3, if active { accent } else if busy { mid } else { none }, if active || busy { 0.0 } else { 1.5 }, false),
        "rings" => l(if active { 13.0 } else { 11.0 }, if active { 13.0 } else { 11.0 }, 1.0, if active { accent } else { none }, if active { 0.0 } else if busy { 3.0 } else { 1.5 }, false),
        "bubbles" => l(22.0, 22.0, 1.0, if active { accent } else if busy { high } else { alpha(text, 0.04) }, 0.0, true),
        _ => l(if active { 26.0 } else { 9.0 }, 9.0, 1.0, if active { accent } else if busy { mid } else { faint }, 0.0, false),
    }
}

const PAD: f32 = 12.0; // Theme.islandPad

// ── the shapes as the shell's Theme has them (Roundness and the style) ──
/// Theme.islandRadius: an island's lower corners when open, a short full bar's (half of it)
fn island_radius() -> f32 { let r = crate::draw::radius(); if crate::draw::look().square { 0.0 } else { r + r.min(12.0) } }
/// Theme.barRound: a floating bar's or the island's corners at height `h`
pub fn bar_round(h: f32) -> f32 { let r = crate::draw::radius(); if crate::draw::look().square { 0.0 } else { (h / 2.0).min(r + 8f32.min(r * 2.0 / 3.0)) } }
/// the room inside the bar: more as its corners get rounder (Theme.inset(islandRadius, islandPad))
fn pad() -> f32 { crate::draw::inset(island_radius(), PAD) }
/// the island's ears: the concave curve each side joining it to the screen's edge (logical; none in
/// the other styles, square or cut corners)
pub fn ear(spec: &Spec) -> f32 {
    let l = crate::draw::look();
    if spec.style != "island" || l.square || l.chamfer { return 0.0; }
    (crate::draw::radius() * 5.0 / 3.0).clamp(4.0, 20.0).min(spec.height as f32 / 2.0)
}
/// a Fill bar's corners away from the edge: round when it doesn't reach the screen's sides (logical)
pub fn fill_round(spec: &Spec) -> f32 { if short(spec) { island_radius() / 2.0 } else { 0.0 } }
/// a full-width style that doesn't reach the screen's sides (its lower corners round then)
fn short(spec: &Spec) -> bool { !(spec.len_mode == "percent" && spec.len >= 0.999) }
/// a box with exactly corner `r` (pixels), whatever Roundness adds elsewhere
fn rbox(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
    crate::draw::capped(r.max(0.0), || Painter::pill(pm, x, y, w, h, w.min(h) / 2.0, col));
}
/// an ear: the corner square at (x, y), `e` across, less the quarter circle that curves the bar's
/// side into the edge (`right` the right one, `up` hanging from the top)
fn ear_px(pm: &mut PixmapMut, x: f32, y0: f32, e: f32, right: bool, up: bool, col: Color) {
    if e < 0.5 { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let cp = col.premultiply().to_color_u8();
    let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
    // (the circle's middle: away from the body, on the far side from the edge)
    let (mx, my) = (if right { x + e } else { x }, if up { y0 + e } else { y0 });
    let data = pm.data_mut();
    for py in (y0.floor() as i32).max(0)..((y0 + e).ceil() as i32).min(ch) {
        for px in (x.floor() as i32).max(0)..((x + e).ceil() as i32).min(cw) {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let d = ((fx - mx).powi(2) + (fy - my).powi(2)).sqrt() - e;
            let cov = (d + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 { continue; }
            let k = ((py * cw + px) * 4) as usize;
            let a = (src[3] as f32 * cov) as u32;
            for c in 0..4 { data[k + c] = ((src[c] as f32 * cov) as u32 + data[k + c] as u32 * (255 - a) / 255).min(255) as u8; }
        }
    }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// one module at x (its left end), drawn when `pm` is given; its width. `hits` gets its range
#[allow(clippy::too_many_arguments)]
fn module(p: &mut Painter, mut pm: Option<&mut PixmapMut>, name: &str, x: f32, mid: f32, s: f32, mh: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let small = 11.0 * s;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    // a round icon module (Glyph: 18 px, 7 either side)
    let glyph = |p: &mut Painter, pm: Option<&mut PixmapMut>, ic: &str, on: bool, tint: Color, hit: Hit, hits: &mut Vec<(f32, f32, Hit)>| -> f32 {
        if let Some(pm) = pm { p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, tint, if on { 6 } else { 1 }); }
        hits.push((x / s, (x + 32.0 * s) / s, hit));
        32.0 * s
    };
    let w = match name {
        "stats" => {
            // each: its icon (15 px, dimmed; Bar → System stats → Icons) and number, room kept for
            // "99%" so it doesn't jitter
            let all = [("cpu", "memory", format!("{}%", d.cpu)), ("mem", "data_usage", format!("{}%", d.mem)), ("temp", "thermostat", format!("{}°", d.temp.round())), ("gpu", "videogame_asset", format!("{}%", d.gpu)),
                ("vram", "developer_board", format!("{}%", d.vram)), ("gtemp", "device_thermostat", format!("{}°", d.gtemp.round()))];
            let items: Vec<_> = all.iter().filter(|a| spec.stats.iter().any(|w| w == a.0)).collect();
            let (icons, gap) = (spec.on("stats.icons", true), spec.num("stats.gap", 6.0) * s);
            let mut cx = x + 7.0 * s;
            for (k, (_, ic, t)) in items.iter().enumerate() {
                let room = p.width(&format!("99{}", t.chars().last().unwrap_or('%')), small).max(p.width(t, small)).ceil();
                if icons { if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon(ic).to_string(), cx, mid, 15.0 * s, dim, true); } cx += 18.0 * s; }
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, t, cx, mid, small, text, false); }
                cx += room + if k + 1 < items.len() { gap } else { 0.0 };
            }
            let w = cx - x + 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Stats));
            w
        }
        "gaming" => glyph(p, pm, "sports_esports", d.game, if d.game { accent } else { text }, Hit::Gaming, hits),
        "network" => glyph(p, pm, if d.net.is_empty() { "signal_disconnected" } else { &d.net }, true, text, Hit::Net, hits),
        "power" => glyph(p, pm, "power_settings_new", false, danger, Hit::Power, hits),
        "search" | "cc" => glyph(p, pm, if name == "cc" { "tune" } else { "search" }, false, text, if name == "cc" { Hit::Power } else { Hit::Start }, hits),
        "nightlight" => glyph(p, pm, "nightlight", d.night, if d.night { accent } else { text }, Hit::Night, hits),
        "awake" => glyph(p, pm, "coffee", d.awake, if d.awake { accent } else { text }, Hit::Awake, hits),
        "shuffle" => glyph(p, pm, "shuffle", false, text, Hit::Shuffle, hits),
        "bluetooth" => {
            // (hidden while Bluetooth's off when asked; how many are connected beside it)
            let (on, n) = d.bt.unwrap_or((false, 0));
            if spec.on("bt.hideOff", false) && !on { return 0.0; }
            let ic = if !on { "bluetooth_disabled" } else if n > 0 { "bluetooth_connected" } else { "bluetooth" };
            let mut w = 7.0 * s + 18.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, if on { text } else { dim }, 6); }
            if n > 0 && spec.on("bt.count", true) {
                let t = n.to_string();
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x + w + 6.0 * s, mid, small, text, false); }
                w += 6.0 * s + p.width(&t, small);
            }
            w += 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Net));
            w
        }
        "updates" => glyph(p, pm, "system_update_alt", false, text, Hit::Power, hits),
        "notifications" => {
            let unread = d.notes > 0;
            // (Bar → Notifications: hidden when there are none; the number beside the bell)
            if spec.on("notif.hideEmpty", false) && !unread { return 0.0; }
            let bell = if d.dnd { "notifications_paused" } else if unread { "notifications_unread" } else { "notifications" };
            let mut w = 7.0 * s + 18.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(bell).to_string(), x + 7.0 * s, mid, 18.0 * s, if unread && !d.dnd { accent } else { text }, if unread { 6 } else { 1 }); }
            if unread && spec.on("notif.count", true) {
                let t = d.notes.to_string();
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x + w + 6.0 * s, mid, small, text, false); }
                w += 6.0 * s + p.width(&t, small);
            }
            w += 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Notes));
            w
        }
        "sound" => {
            let (v, muted) = d.volume.unwrap_or((0.0, true));
            let ic = if muted || v == 0.0 { "volume_off" } else if v < 0.4 { "volume_down" } else { "volume_up" };
            // (its number: shown unless switched off, with a % after it when asked)
            let (shown, sign) = (spec.opt("soundPercent").as_bool() != Some(false), if spec.on("sound.sign", false) { "%" } else { "" });
            let t = format!("{}{sign}", (v * 100.0).round());
            if let Some(pm) = pm.as_deref_mut() {
                p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, if muted { dim } else { text }, 6);
                if shown { p.text(pm, &t, x + 31.0 * s, mid, small, text, false); }
            }
            let w = 7.0 * s + 18.0 * s + if shown { 6.0 * s + p.width(&format!("100{sign}"), small).max(p.width(&t, small)).ceil() } else { 0.0 } + 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Sound));
            w
        }
        "tray" => {
            // (icons 16 px in cells 12 bigger, 2 apart: Bar → Tray → Icon size, Space between icons)
            let (size, gap) = (spec.num("tray.size", 16.0).clamp(10.0, 40.0), spec.num("tray.gap", 2.0));
            let cell = (size + 12.0) * s;
            let mut cx = x;
            for (i, t) in tray.iter().enumerate() {
                if let (Some(pm), Some(ic)) = (pm.as_deref_mut(), t) {
                    let k = size * s / ic.width() as f32;
                    pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, cx + 6.0 * s, mid - size * s / 2.0), None);
                }
                hits.push((cx / s, (cx + cell) / s, Hit::Tray(i)));
                cx += cell + if i + 1 < tray.len() { gap * s } else { 0.0 };
            }
            cx - x
        }
        "clock" => {
            // (barclock.rs: the theme and the parts picked in Bar → Clock)
            let _ = mh;
            let o = crate::barclock::Opts::load(&spec.opts);
            let w = crate::barclock::draw(p, pm.as_deref_mut(), x + 9.0 * s, mid, s, spec.height as f32 - 14.0, &o, d.hms, (&d.date.0, &d.date.1), (d.bar_id != usize::MAX).then_some(d.bar_id)) + 18.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Clock));
            w
        }
        "weather" => {
            // (Bar → Weather: its icon, the temperature it feels like, °C / °F after it, what it's like)
            let Some(wt) = &d.weather else { return 0.0 };
            let mut cx = x + 9.0 * s;
            if spec.on("weather.icon", true) {
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon(crate::desk::weather_icon(wt.code, wt.day)).to_string(), cx, mid, 16.0 * s, accent, true); }
                cx += 22.0 * s;
            }
            let t = format!("{}{}", (if spec.on("weather.feels", false) { wt.feels } else { wt.temp }).round(), if spec.on("weather.unit", false) { spec.unit } else { "°" });
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, small, text, false); }
            cx += p.width(&t, small);
            if spec.on("weather.desc", false) {
                let dsc = crate::desk::describe(wt.code);
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, dsc, cx + 6.0 * s, mid, small, dim, false); }
                cx += 6.0 * s + p.width(dsc, small);
            }
            cx += 9.0 * s;
            hits.push((x / s, cx / s, Hit::Clock));
            cx - x
        }
        "workspaces" => {
            // each workspace in the style picked (Bar → Workspaces): pills, dots, numbers, numbered
            // pills, lines, squares, rings or bubbles; the empty ones left out when asked
            let st = spec.ws_style();
            let hide = spec.on("ws.hideEmpty", false);
            let list: Vec<&crate::niri::Workspace> = d.ws.iter().filter(|w| !hide || w.active || w.has_windows).collect();
            let numbered = matches!(st.as_str(), "numbers" | "numberPills" | "bubbles");
            let gap = { let g = spec.num("ws.gap", -1.0); if g >= 0.0 { g } else if numbered { 3.0 } else { 5.0 } } * s;
            let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
            let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
            let mut cx = x + 7.0 * s;
            // (where the lit mark is going: its place and width, worked out first)
            let anim = spec.word("ws.anim", "worm");
            let mut lit_at: Option<(f32, f32, u64)> = None;
            { let mut ax = cx; for (k, wsp) in list.iter().enumerate() { let l = ws_look(&st, wsp.active, wsp.has_windows, accent, dim, text, high); if wsp.active { lit_at = Some((ax, l.along * s, wsp.id)); } ax += l.along * s + if k + 1 < list.len() { gap } else { 0.0 }; } }
            let moving = (anim != "none" && crate::draw::animations_on()).then(|| lit_at).flatten().and_then(|(lx, lw, id)| WS_MOVE.with(|w| {
                let mut w = w.borrow_mut();
                let e = w.entry(d.bar_id).or_insert(((lx, lw), (lx, lw), std::time::Instant::now() - std::time::Duration::from_secs(5), 0.0, id));
                if e.4 != id {
                    // (another one lit: from where the mark is now (part way, if it was still going) to there)
                    let k = (e.2.elapsed().as_secs_f32() * 1000.0 / e.3.max(1.0)).min(1.0);
                    let from = (e.0 .0 + (e.1 .0 - e.0 .0) * k, e.0 .1 + (e.1 .1 - e.0 .1) * k);
                    let ms = crate::draw::ms(match anim.as_str() { "bouncy" => 520.0, "hop" => 360.0, "fade" => 260.0, "grow" => 300.0, _ => 320.0 }) * 1000.0;
                    *e = (from, (lx, lw), std::time::Instant::now(), ms, id);
                }
                // (the same one lit but the marks moved, a workspace added or gone: its place kept up)
                else if (e.1 .0 - lx).abs() > 0.5 || (e.1 .1 - lw).abs() > 0.5 { e.1 = (lx, lw); }
                let k = (e.2.elapsed().as_secs_f32() * 1000.0 / e.3.max(1.0)).min(1.0);
                (k < 1.0).then_some((e.0, e.1, k))
            }));
            for (k, wsp) in list.iter().enumerate() {
                // (the lit one drawn by the switch's animation while it's on its way, below)
                let l = ws_look(&st, wsp.active && moving.is_none(), wsp.has_windows, accent, dim, text, high);
                let (lw, lh) = (l.along * s, l.across * s);
                if let Some(pm) = pm.as_deref_mut() {
                    let r = if l.round >= 1.0 { lw.min(lh) / 2.0 } else { (lw.min(lh) / 2.0).min(10.0 * s * l.round) };
                    if l.edge > 0.0 {
                        Painter::pill(pm, cx, mid - lh / 2.0, lw, lh, r, if wsp.has_windows { dim } else { alpha(text, 0.3) });
                        let e = l.edge * s;
                        Painter::clear_box(pm, cx + e, mid - lh / 2.0 + e, lw - 2.0 * e, lh - 2.0 * e, (r - e).max(0.0));
                        if l.fill.alpha() > 0.003 { Painter::pill(pm, cx + e, mid - lh / 2.0 + e, lw - 2.0 * e, lh - 2.0 * e, (r - e).max(0.0), l.fill); }
                    } else if l.fill.alpha() > 0.003 { Painter::pill(pm, cx, mid - lh / 2.0, lw, lh, r, l.fill); }
                    if l.num {
                        let t = wsp.idx.to_string();
                        let tw = p.width_k(&t, small, 5);
                        p.text_k(pm, &t, cx + (lw - tw) / 2.0, mid, small, if wsp.active { on_accent } else if wsp.has_windows { text } else { p.colors.faint }, 5);
                    }
                }
                hits.push(((cx - 4.0 * s) / s, (cx + lw + 4.0 * s) / s, Hit::Workspace(wsp.id)));
                cx += lw + if k + 1 < list.len() { gap } else { 0.0 };
            }
            // the switch on its way: the lit mark from the one before to this one, as picked
            if let (Some(((fx, fw), (tx, tw), k)), Some(pm)) = (moving, pm.as_deref_mut()) {
                let lit = ws_look(&st, true, true, accent, dim, text, high);
                let lh = lit.across * s;
                let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
                let e = ease(k);
                let r = |w: f32| if lit.round >= 1.0 { w.min(lh) / 2.0 } else { (w.min(lh) / 2.0).min(10.0 * s * lit.round) };
                match anim.as_str() {
                    // a worm: its front goes first, its back follows
                    "worm" => {
                        let (a, b) = (ease((k * 1.6).min(1.0)), ease(((k - 0.25) / 0.75).clamp(0.0, 1.0)));
                        let (fl, fr_) = (fx, fx + fw);
                        let (tl, tr) = (tx, tx + tw);
                        let right = tx > fx;
                        let (l, rr) = if right { (fl + (tl - fl) * b, fr_ + (tr - fr_) * a) } else { (fl + (tl - fl) * a, fr_ + (tr - fr_) * b) };
                        Painter::pill(pm, l, mid - lh / 2.0, (rr - l).max(1.0), lh, r(rr - l), lit.fill);
                    }
                    // sliding over, or past it and back (bouncy)
                    "slide" | "bouncy" => {
                        let t = if anim == "bouncy" { let c = 1.70158 * 1.3; 1.0 + (c + 1.0) * (k - 1.0).powi(3) + c * (k - 1.0).powi(2) } else { e };
                        let (cxx, ww) = (fx + (tx - fx) * t, fw + (tw - fw) * t);
                        Painter::pill(pm, cxx, mid - lh / 2.0, ww, lh, r(ww), lit.fill);
                    }
                    // a hop: up out of the old place and down into the new one
                    "hop" => {
                        let (cxx, ww) = (fx + (tx - fx) * e, fw + (tw - fw) * e);
                        let lift = (k * std::f32::consts::PI).sin() * lh * 0.55;
                        Painter::pill(pm, cxx, mid - lh / 2.0 - lift, ww, lh, r(ww), lit.fill);
                    }
                    // the old one fading out as the new one fades in
                    "fade" => {
                        let mut a = lit.fill; a.set_alpha(a.alpha() * (1.0 - e));
                        let mut b = lit.fill; b.set_alpha(b.alpha() * e);
                        Painter::pill(pm, fx, mid - lh / 2.0, fw, lh, r(fw), a);
                        Painter::pill(pm, tx, mid - lh / 2.0, tw, lh, r(tw), b);
                    }
                    // the new one growing from its middle
                    _ => {
                        let (ww, hh) = (tw * e, lh * (0.4 + 0.6 * e));
                        Painter::pill(pm, tx + (tw - ww) / 2.0, mid - hh / 2.0, ww.max(1.0), hh, r(ww).min(hh / 2.0), lit.fill);
                    }
                }
            }
            cx + 7.0 * s - x
        }
        "title" => {
            // (Bar → Window title: its icon, the title, the app's name or both, and how long)
            if d.title.is_empty() { return 0.0; }
            let what = spec.word("title.text", "title");
            let full = match what.as_str() { "app" => d.app.0.clone(), "both" => format!("{}  ·  {}", d.app.0, d.title), _ => d.title.clone() };
            let max = spec.num("title.maxWidth", 220.0) * s;
            let mut t = full.clone();
            if p.width(&t, small) > max { while p.width(&format!("{t}…"), small) > max && t.chars().count() > 1 { t.pop(); } t.push('…'); }
            let mut cx = x + 9.0 * s;
            match spec.word("title.icon", "generic").as_str() {
                "none" => {}
                "app" => {
                    if let Some(pm) = pm.as_deref_mut() {
                        if let Some(ic) = crate::dock::icon_by_id(&d.app.1, (16.0 * s) as u32) { pm.draw_pixmap(cx.round() as i32, (mid - 8.0 * s).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None); }
                    }
                    cx += 22.0 * s;
                }
                _ => { if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon("select_window").to_string(), cx, mid, 16.0 * s, dim, true); } cx += 22.0 * s; }
            }
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, small, dim, false); }
            cx += p.width(&t, small) + 9.0 * s;
            hits.push((x / s, cx / s, Hit::Title));
            cx - x
        }
        "media" => {
            // (Bar → Media: the cover, round or not; the title, the artist, both or nothing; how long)
            if d.media.is_empty() { return 0.0; }
            let what = spec.word("media.text", "title");
            let full = match what.as_str() { "artist" => d.artist.clone(), "both" => if d.artist.is_empty() { d.media.clone() } else { format!("{}  ·  {}", d.media, d.artist) }, "none" => String::new(), _ => d.media.clone() };
            let max = spec.num("media.maxWidth", 200.0) * s;
            let mut t = full.clone();
            if p.width(&t, small) > max { while p.width(&format!("{t}…"), small) > max && t.chars().count() > 1 { t.pop(); } t.push('…'); }
            let mut cx = x + 9.0 * s;
            let mut first = true;
            if spec.on("media.art", true) {
                if let Some(pm) = pm.as_deref_mut() {
                    let r = if spec.on("media.round", true) { 11.0 } else { 5.0 } * s;
                    Painter::pill(pm, cx, mid - 11.0 * s, 22.0 * s, 22.0 * s, r, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
                    ART.with(|a| if let Some(art) = a.borrow().as_ref() {
                        // (cropped to fill, inside the same corners)
                        let side = (22.0 * s).round() as u32;
                        if let (Some(mut m), Some(mut tile)) = (tiny_skia::Mask::new(pm.width(), pm.height()), Pixmap::new(side.max(1), side.max(1))) {
                            let k = side as f32 / art.width().min(art.height()) as f32;
                            tile.draw_pixmap(0, 0, art.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
                                tiny_skia::Transform::from_row(k, 0.0, 0.0, k, (side as f32 - art.width() as f32 * k) / 2.0, (side as f32 - art.height() as f32 * k) / 2.0), None);
                            let mut bytes = vec![0u8; (pm.width() * pm.height() * 4) as usize];
                            if let Some(mut mp) = PixmapMut::from_bytes(&mut bytes, pm.width(), pm.height()) { Painter::pill(&mut mp, cx, mid - 11.0 * s, 22.0 * s, 22.0 * s, r, Color::WHITE); }
                            for (o, px) in m.data_mut().iter_mut().zip(bytes.chunks_exact(4)) { *o = px[3]; }
                            pm.draw_pixmap(cx.round() as i32, (mid - 11.0 * s).round() as i32, tile.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), Some(&m));
                        }
                    });
                }
                cx += 22.0 * s;
                first = false;
            }
            if !t.is_empty() {
                if !first { cx += 6.0 * s; }
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, small, text, false); }
                cx += p.width(&t, small);
            }
            cx += 9.0 * s;
            hits.push((x / s, cx / s, Hit::Media));
            cx - x
        }
        "visualizer" => {
            // (Bar → Visualiser: how wide and tall, how many bars and how far apart, its resting
            // height, where the bars grow from, its colour)
            if d.media.is_empty() && !spec.vis_always { return 0.0; }
            let n = (spec.num("vis.bars", 9.0) as usize).clamp(3, 64);
            let gap = spec.num("vis.spacing", 2.0).max(0.0);
            let vw = spec.num("vis.width", 46.0).max(n as f32 * 2.0 + (n - 1) as f32 * gap);
            let vh = spec.num("vis.height", 16.0).min(spec.height as f32 - 14.0).max(4.0);
            if let Some(pm) = pm.as_deref_mut() {
                let vals: Vec<f32> = crate::cava::resample(levels, n).iter().map(|v| (v * spec.num("vis.scale", 1.0)).min(1.0)).collect();
                let quiet = vals.iter().all(|v| *v < 0.01);
                let pick = |w: &str| match w {
                    "text" => Some(text), "white" => Some(Color::WHITE), "black" => Some(Color::BLACK),
                    "primary" => Some(p.colors.m("primary", (160, 160, 160), 1.0)),
                    "secondary" => Some(p.colors.m("secondary", (160, 160, 160), 1.0)), "tertiary" => Some(p.colors.m("tertiary", (160, 160, 160), 1.0)),
                    "accent" => Some(accent), _ => None,
                };
                let col = pick(spec.word("vis.colour", "accent").as_str()).unwrap_or(accent);
                let col2 = pick(spec.word("vis.colour2", "").as_str());
                let opts = crate::desk::BarsLook {
                    round: spec.num("vis.roundness", 1.0).clamp(0.0, 1.0),
                    smooth: spec.word("vis.style", "bars") == "smooth",
                    fade_edges: spec.on("vis.fade", true),
                    dim_quiet: spec.on("vis.dynamic", true),
                    blend: col2,
                };
                // (silent: the resting bars a little dimmer)
                let col = alpha(col, if quiet { 0.55 } else { 1.0 });
                crate::desk::bars_look(pm, x / s + 9.0, mid / s, vw, vh, &vals, gap, spec.num("vis.rest", 2.0), col, s, spec.word("vis.anchor", "bottom").as_str(), &opts);
            }
            hits.push((x / s, (x + (vw + 18.0) * s) / s, Hit::Media));
            (vw + 18.0) * s
        }
        "keyboard" => {
            // (Bar → Keyboard: its icon; EN, or the layout's whole name)
            if d.layout.is_empty() { return 0.0; }
            let t: String = if spec.on("kb.full", false) { d.layout.clone() } else { d.layout.chars().take(2).collect::<String>().to_uppercase() };
            let mut cx = x + 9.0 * s;
            if spec.on("kb.icon", true) { if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon("keyboard").to_string(), cx, mid, 16.0 * s, dim, true); } cx += 22.0 * s; }
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &t, cx, mid, small, text, 5); }
            let w = cx + p.width_k(&t, small, 5) + 9.0 * s - x;
            hits.push((x / s, (x + w) / s, Hit::Keyboard));
            w
        }
        "battery" => {
            // (Bar → Battery: an icon, a cell, a ring or the number alone; its percentage beside it
            // or inside; red under "Low at")
            let Some((lv, charging)) = d.battery else { return 0.0 };
            let low = lv < spec.num("battery.low", 20.0) / 100.0;
            let look = spec.word("battery.look", "icon");
            let tone = if low && !charging { danger } else if charging { accent } else { text };
            let show_pct = look == "text" || spec.on("battery.percent", true);
            let inside = show_pct && (look == "cell" || look == "ring") && spec.word("battery.pctPlace", "beside") == "inside";
            let pct = format!("{}", (lv * 100.0).round());
            let frame = { let f = p.colors.frame(); if f.alpha() > 0.5 { Color::from_rgba(f.red(), f.green(), f.blue(), 1.0).unwrap_or(f) } else { Color::BLACK } };
            let mut cx = x + 7.0 * s;
            let mut first = true;
            match look.as_str() {
                "cell" => {
                    let (cw, ch) = (if inside { 32.0 } else { 23.0 } * s, if inside { 17.0 } else { 14.0 } * s);
                    if let Some(pm) = pm.as_deref_mut() {
                        Painter::pill(pm, cx, mid - ch / 2.0, cw, ch, 4.0 * s, alpha(tone, 0.85));
                        Painter::clear_box(pm, cx + 1.6 * s, mid - ch / 2.0 + 1.6 * s, cw - 3.2 * s, ch - 3.2 * s, 2.4 * s);
                        let fw = ((cw - 5.0 * s) * lv.clamp(0.0, 1.0)).max(2.0 * s);
                        Painter::pill(pm, cx + 2.5 * s, mid - ch / 2.0 + 2.5 * s, fw, ch - 5.0 * s, 2.0 * s, tone);
                        Painter::pill(pm, cx + cw + 1.0 * s, mid - 3.0 * s, 2.0 * s, 6.0 * s, 1.0 * s, alpha(tone, 0.85));
                        if inside {
                            // (its number in the tone, and over the filled part in the bar's own colour)
                            let px = 10.0 * s;
                            let tw = p.width_k(&pct, px, 3);
                            let tx = cx + (cw - tw) / 2.0;
                            p.text_k(pm, &pct, tx, mid, px, tone, 3);
                            if let Some(mut layer) = Pixmap::new(pm.width(), pm.height()) {
                                p.text_k(&mut layer.as_mut(), &pct, tx, mid, px, frame, 3);
                                crate::draw::blit_clip(pm, &layer, cx + 2.5 * s, mid - ch / 2.0 + 2.5 * s, fw, ch - 5.0 * s);
                            }
                        } else if charging { p.text_k(pm, &icon("bolt").to_string(), cx + cw / 2.0 - 6.0 * s, mid, 12.0 * s, frame, 6); }
                    }
                    cx += cw + 3.0 * s;
                    first = false;
                }
                "ring" => {
                    let dd = if inside { 24.0 } else { 18.0 } * s;
                    if let Some(pm) = pm.as_deref_mut() {
                        let (rx, ry, r) = (cx + dd / 2.0, mid, dd / 2.0 - 1.8 * s);
                        let stroke = tiny_skia::Stroke { width: 2.6 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                        let mut paint = tiny_skia::Paint::default();
                        paint.anti_alias = true;
                        let mut pb = tiny_skia::PathBuilder::new();
                        pb.push_circle(rx, ry, r);
                        if let Some(path) = pb.finish() { paint.set_color(alpha(text, 0.18)); pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None); }
                        // (the level: an arc from the top, clockwise)
                        let sweep = std::f32::consts::TAU * lv.clamp(0.02, 1.0);
                        let mut pb = tiny_skia::PathBuilder::new();
                        let steps = (sweep / 0.1).ceil().max(2.0) as usize;
                        for i in 0..=steps {
                            let a = -std::f32::consts::FRAC_PI_2 + sweep * i as f32 / steps as f32;
                            let (px_, py_) = (rx + r * a.cos(), ry + r * a.sin());
                            if i == 0 { pb.move_to(px_, py_); } else { pb.line_to(px_, py_); }
                        }
                        if let Some(path) = pb.finish() { paint.set_color(tone); pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None); }
                        if inside {
                            let px = if pct.len() > 2 { 7.0 } else { 9.0 } * s;
                            let tw = p.width_k(&pct, px, 3);
                            p.text_k(pm, &pct, rx - tw / 2.0, mid, px, tone, 3);
                        } else if charging { p.text_k(pm, &icon("bolt").to_string(), rx - 5.5 * s, mid, 11.0 * s, tone, 6); }
                    }
                    cx += dd;
                    first = false;
                }
                "text" => {}
                _ => {
                    let ic = if charging { "battery_charging_full" } else if low { "battery_alert" } else { "battery_full" };
                    if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(ic).to_string(), cx, mid, 18.0 * s, if low && !charging { danger } else { text }, 6); }
                    cx += 18.0 * s;
                    first = false;
                }
            }
            if show_pct && !inside {
                let t = format!("{pct}%");
                if !first { cx += 6.0 * s; }
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, small, if look == "text" { tone } else { text }, false); }
                cx += p.width(&t, small);
            }
            let w = cx + 7.0 * s - x;
            hits.push((x / s, (x + w) / s, Hit::Power));
            w
        }
        "start" => {
            let g = crate::desk::distro_logo().to_string();
            let gw = p.width_k(&g, 24.0 * s, 4);
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &g, x + 9.0 * s, mid, 24.0 * s, accent, 4); }
            hits.push((x / s, (x + gw + 18.0 * s) / s, Hit::Start));
            gw + 18.0 * s
        }
        "taskbar" => {
            // the apps: a cell each, the open ones marked under, the focused one on the selection colour
            let cell = mh;
            let sel = p.colors.m("secondary_container", (79, 79, 79), 1.0);
            let mut cx = x;
            for (i, a) in d.apps.iter().enumerate() {
                if let Some(pm) = pm.as_deref_mut() {
                    if a.focused { Painter::pill(pm, cx, mid - cell / 2.0, cell, cell, 12.0 * s, sel); }
                    if a.running {
                        let along = if a.focused { cell * 0.32 } else { cell * 0.1 };
                        Painter::pill(pm, cx + (cell - along) / 2.0, mid + cell / 2.0 - 4.0 * s, along, 3.0 * s, 1.5 * s, if a.focused { accent } else { dim });
                    }
                    let isz = (cell * 0.62).round();
                    if let Some(ic) = crate::dock::icon_of(a, isz as u32) {
                        pm.draw_pixmap((cx + (cell - isz) / 2.0).round() as i32, (mid - isz / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                    }
                }
                hits.push((cx / s, (cx + cell) / s, Hit::App(i)));
                cx += cell + 4.0 * s;
            }
            (cx - x - 4.0 * s).max(0.0)
        }
        _ => 0.0,
    };
    w
}

/// a module lit under the pointer (the shell's Mod: the raised colour, fading in and out)
#[allow(clippy::too_many_arguments)]
fn hover_pill(p: &mut Painter, pm: &mut PixmapMut, d: &Data, name: &str, cx: f32, mid: f32, w: f32, mh: f32, s: f32) {
    if d.bar_id == usize::MAX || matches!(name, "workspaces" | "tray" | "taskbar") { return; }
    let inside = d.hover.is_some_and(|x| x * s >= cx && x * s <= cx + w);
    let k = HOVER.with(|h| h.borrow_mut().to(crate::draw::mid("barmod", d.bar_id * 100_000 + cx as usize), inside as u8 as f32, 220.0, crate::draw::OUT_CUBIC));
    if k > 0.003 { Painter::pill(pm, cx, mid - mh / 2.0, w, mh, 10.0 * s, alpha(p.colors.m("surface_container_high", (26, 26, 26), 1.0), k)); }
}

/// a zone's modules side by side from x; their width (drawn when `pm` is given)
#[allow(clippy::too_many_arguments)]
fn zone(p: &mut Painter, mut pm: Option<&mut PixmapMut>, mods: &[String], x: f32, mid: f32, s: f32, mh: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let mut cx = x;
    let mut first = true;
    for m in mods {
        // (measured first: a module with nothing to show takes no room, nor a gap)
        let w = module(p, None, m, cx, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
        if w <= 0.0 { continue; }
        if !first { cx += spec.gap * s; }
        first = false;
        if let Some(pm) = pm.as_deref_mut() {
            // (a shade off the bar's own colour: in the bar's colour a pill on an opaque bar didn't show)
            if spec.pills { Painter::pill(pm, cx, mid - mh / 2.0, w, mh, mh / 2.0, p.colors.m("surface_container_high", (40, 40, 44), 0.9)); }
            hover_pill(p, pm, d, m, cx, mid, w, mh, s);
            module(p, Some(pm), m, cx, mid, s, mh, spec, d, tray, levels, hits);
        }
        cx += w;
    }
    cx - x
}

/// how wide the modules are, all zones together, with the room between them (logical)
pub fn content_width(p: &mut Painter, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>]) -> f64 {
    let mh = spec.height as f32 - 10.0;
    let ws: Vec<f32> = spec.zones.iter().map(|z| zone(p, None, z, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new())).collect();
    let free: f32 = spec.free.iter().map(|(m, _)| module(p, None, m, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new())).sum();
    let used = ws.iter().filter(|w| **w > 0.0).count();
    (2.0 * pad() + ws.iter().sum::<f32>() + free + used.saturating_sub(1) as f32 * spec.section_gap) as f64
}

/// the bar: its background as its style draws it, the zones in their places
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, Hit)> {
    paint_with(p, canvas, w, h, s, spec, d, tray, levels, true)
}

/// the bar's background as its style draws it: its fill, its corner, how far its corners reach past
/// the edge it hangs from (the island's), and whether it has one at all (modular: each zone's own)
pub fn bg_look(p: &Painter, spec: &Spec, s: f32) -> (Color, f32, f32, bool) {
    let frame = p.colors.frame();
    let look_solid = spec.word("look", if spec.style == "frame" { "solid" } else { "glass" }) == "solid";
    let fill = alpha(if look_solid { Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame) } else { frame }, spec.opacity);
    let r = bar_round(spec.height as f32) * s;
    match spec.style.as_str() {
        "modular" => (fill, r, 0.0, false),
        "solid" => (fill, r, 0.0, true),
        "island" => (fill, r, r, true),
        "fill" if short(spec) => { let r = island_radius() / 2.0 * s; (fill, r, r, true) }
        _ => (fill, 0.0, 0.0, true),
    }
}

/// the bar, with its background or (`bg` false) only what's on it: a style change crossfades
/// what's on the bar over a background moving from one shape to the other
#[allow(clippy::too_many_arguments)]
pub fn paint_with(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], bg: bool) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    let mh = (spec.height as f32 - 10.0) * s;
    let mid = hf / 2.0;
    HOVER.with(|h| h.borrow_mut().begin());
    // (Bar background: solid is the theme's colour as it is, see-through follows the menus)
    let frame = p.colors.frame();
    let look_solid = spec.word("look", if spec.style == "frame" { "solid" } else { "glass" }) == "solid";
    let fill = alpha(if look_solid { Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame) } else { frame }, spec.opacity);
    // (the style's own outline round it: none in Material)
    let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent);
    let edge = if ow > 0.0 { alpha(oc, spec.opacity.max(0.4)) } else { Color::TRANSPARENT };
    // (the corners as the shell's: Theme.barRound for the island, Solid and Modular's pills; a
    // short Fill bar half the island's radius; the island's ears joining it to the edge)
    let r = bar_round(hf / s) * s;
    let e = ear(spec) * s;
    let (bx, bw) = (e, wf - 2.0 * e);
    match spec.style.as_str() {
        _ if !bg => {}
        "modular" => {}
        "solid" => {
            if edge.alpha() <= 0.003 { rbox(&mut pm, 0.0, 0.0, wf, hf, r, fill); } else {
                rbox(&mut pm, 0.0, 0.0, wf, hf, r, edge);
                crate::notify::clear_inside(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0));
                rbox(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), fill);
            }
            crate::draw::capped(r.max(0.0), || crate::finish::panel(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, wf.min(hf) / 2.0, s, p.colors.accent));
        }
        "island" => {
            // (hanging from the edge: the corners there square, the others round)
            // (one shape, its edge's corners past the surface: drawn twice, a see-through fill darkened)
            // (Liquid glass: the same shape as glass bending the wallpaper, its ears frosted, the
            // fill a tint over it)
            if crate::draw::look().liquid && crate::finish::glass_live() {
                crate::finish::glass_canvas(w, h);
                let gy = if spec.bottom { 0.0 } else { -r };
                crate::draw::capped(r.max(0.0), || { crate::finish::glass_card(&mut pm, bx, gy, bw, hf + r, r, 1.0, None); });
                let ey = if spec.bottom { hf - e } else { 0.0 };
                ear_px(&mut pm, 0.0, ey, e.floor(), false, !spec.bottom, Color::WHITE);
                ear_px(&mut pm, wf - e.floor(), ey, e.floor(), true, !spec.bottom, Color::WHITE);
                crate::finish::glass_atop(&mut pm, 0.0, ey, e.floor(), e.ceil());
                crate::finish::glass_atop(&mut pm, wf - e.floor(), ey, e.floor(), e.ceil());
            }
            if spec.bottom { rbox(&mut pm, bx, 0.0, bw, hf + r, r, fill); } else { rbox(&mut pm, bx, -r, bw, hf + r, r, fill); }
            ear_px(&mut pm, 0.0, if spec.bottom { hf - e } else { 0.0 }, e.ceil(), false, !spec.bottom, fill);
            ear_px(&mut pm, wf - e.ceil(), if spec.bottom { hf - e } else { 0.0 }, e.ceil(), true, !spec.bottom, fill);
        }
        "fill" if short(spec) => {
            let r = island_radius() / 2.0 * s;
            if spec.bottom { rbox(&mut pm, 0.0, 0.0, wf, hf + r, r, fill); } else { rbox(&mut pm, 0.0, -r, wf, hf + r, r, fill); }
        }
        _ => Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 0.0, fill),
    }
    // (the Christmas style: lights hung along the bar, under its edge on the screen's side)
    if bg && crate::draw::look().festive && spec.style != "modular" {
        let (lx0, lx1) = if spec.style == "island" { (bx + r, bx + bw - r) } else { (r.max(14.0 * s), wf - r.max(14.0 * s)) };
        let wire = alpha(p.colors.text, 0.35);
        if spec.bottom { crate::finish::bar_lights(&mut pm, lx0, lx1, hf - 13.0 * s, s, wire); } else { crate::finish::bar_lights(&mut pm, lx0, lx1, 1.5 * s, s, wire); }
    }
    // the zones: the left from the left end, the right to the right end, the middle in the middle,
    // left-of-middle / right-of-middle halfway between (out-left and out-right at the very ends)
    let z = &spec.zones;
    let left: Vec<String> = z[0].iter().chain(z[1].iter()).cloned().collect();
    let right: Vec<String> = z[5].iter().chain(z[6].iter()).cloned().collect();
    let mut measure = |mods: &[String]| zone(p, None, mods, 0.0, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
    let (lw, cw, rw, lmw, mrw) = (measure(&left), measure(&z[3]), measure(&right), measure(&z[2]), measure(&z[4]));
    let pad = pad() * s;
    let lx = bx + pad;
    let cx = (bx + (bw - cw) / 2.0).round();
    let rx = bx + bw - pad - rw;
    let lmx = (((lx + lw) + (if cw > 0.0 { cx } else { rx })) / 2.0 - lmw / 2.0).round();
    let mrx = (((if cw > 0.0 { cx + cw } else { lx + lw }) + rx) / 2.0 - mrw / 2.0).round();
    let mut places = [(&left, lx, lw), (&z[2], lmx, lmw), (&z[3], cx, cw), (&z[4], mrx, mrw), (&right, rx, rw)];
    // (a bar that fits its modules: the zones one after another, the group in the middle)
    if spec.len_mode == "fit" {
        let used: Vec<usize> = (0..places.len()).filter(|k| places[*k].2 > 0.0).collect();
        let total: f32 = used.iter().map(|k| places[*k].2).sum::<f32>() + used.len().saturating_sub(1) as f32 * spec.section_gap * s;
        let mut x = (bx + (bw - total) / 2.0).round();
        for k in used { places[k].1 = x; x += places[k].2 + spec.section_gap * s; }
    }
    for (mods, x, zw) in places {
        if zw <= 0.0 { continue; }
        // (Modular: each zone on its own pill)
        if spec.style == "modular" {
            let (px0, pw) = (x - 8.0 * s, zw + 16.0 * s);
            if edge.alpha() <= 0.003 { rbox(&mut pm, px0, 0.0, pw, hf, r, fill); } else {
                rbox(&mut pm, px0, 0.0, pw, hf, r, edge);
                crate::notify::clear_inside(&mut pm, px0 + s, s, pw - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0));
                rbox(&mut pm, px0 + s, s, pw - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), fill);
            }
        }
        zone(p, Some(&mut pm), mods, x, mid, s, mh, spec, d, tray, levels, &mut hits);
    }
    for (m, at) in &spec.free {
        let mw = module(p, None, m, 0.0, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
        if mw <= 0.0 { continue; }
        let x = (bx + bw * *at as f32 - mw / 2.0).clamp(bx + pad, (bx + bw - pad - mw).max(bx + pad)).round();
        hover_pill(p, &mut pm, d, m, x, mid, mw, mh, s);
        module(p, Some(&mut pm), m, x, mid, s, mh, spec, d, tray, levels, &mut hits);
    }
    hits
}

/// a mini bar with any modules (bar.minis): its width for them (logical; 0: nothing to show)
pub fn mini_width(p: &mut Painter, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>]) -> u32 {
    let mh = spec.height as f32 - 10.0;
    let w = zone(p, None, mods, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new());
    if w <= 0.0 { 0 } else { (w + 2.0 * 10.0).ceil() as u32 }
}

/// a mini bar down a side of the screen: its modules one under the other. Its size for them
/// (logical; nothing wide: nothing to show)
pub fn mini_size_v(p: &mut Painter, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>]) -> (u32, u32) {
    let mh = spec.height as f32 - 10.0;
    let ws: Vec<f32> = mods.iter().map(|m| module(p, None, m, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new())).filter(|w| *w > 0.0).collect();
    if ws.is_empty() { return (0, 0); }
    let w = (ws.iter().cloned().fold(0.0, f32::max) + 2.0 * V_PAD).ceil().max(spec.height as f32);
    let h = ws.len() as f32 * mh + (ws.len() - 1) as f32 * V_GAP + 2.0 * V_PAD;
    (w as u32, h.ceil() as u32)
}
const V_PAD: f32 = 8.0;
const V_GAP: f32 = 4.0;

/// its picture: the pill, each module in the middle of its own row. What can be clicked on it:
/// from, to across; from, to down
#[allow(clippy::too_many_arguments)]
pub fn paint_mini_v(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let mut out = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return out };
    crate::desk::pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mh = (spec.height as f32 - 10.0) * s;
    let mut y = V_PAD * s;
    for m in mods {
        let mw = module(p, None, m, 0.0, 0.0, s, mh, spec, d, tray, levels, &mut Vec::new());
        if mw <= 0.0 { continue; }
        let (x, mid) = (((w as f32 - mw) / 2.0).max(0.0), y + mh / 2.0);
        if spec.pills { Painter::pill(&mut pm, x, y, mw, mh, mh / 2.0, p.colors.m("surface_container_high", (40, 40, 44), 0.9)); }
        hover_pill(p, &mut pm, d, m, x, mid, mw, mh, s);
        let mut hits = Vec::new();
        module(p, Some(&mut pm), m, x, mid, s, mh, spec, d, tray, levels, &mut hits);
        out.extend(hits.into_iter().map(|(a, z, hit)| (a, z, y / s, (y + mh) / s, hit)));
        y += mh + V_GAP * s;
    }
    out
}

/// a mini bar's picture: its pill, its modules from the left
#[allow(clippy::too_many_arguments)]
pub fn paint_mini(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    crate::desk::pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mh = (spec.height as f32 - 10.0) * s;
    zone(p, Some(&mut pm), mods, 10.0 * s, h as f32 / 2.0, s, mh, spec, d, tray, levels, &mut hits);
    hits
}
