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
    /// Desktop mode: this bar is the taskbar (your bar at the taskbar's edge and size, the start
    /// button and your apps in it)
    pub desk: bool,
    /// down a side of the screen: 0 no (along the top or the bottom), 1 the left, 2 the right
    pub side: u8,
}


impl Spec {
    pub fn load() -> Spec { Spec::of(&crate::prefs::load()) }

    /// the edge the taskbar goes to (Desktop mode → Where the taskbar goes): an edge of its own,
    /// where the bar is, or where the dock is (no dock: the bottom)
    pub fn desk_edge(v: &serde_json::Value) -> &'static str {
        let edge = |x: Option<&str>, d: &'static str| match x { Some("top") => "top", Some("bottom") => "bottom", Some("left") => "left", Some("right") => "right", _ => d };
        match v["desktop"]["edge"].as_str().unwrap_or("dock") {
            e @ ("top" | "bottom" | "left" | "right") => edge(Some(e), "bottom"),
            "bar" => edge(v["bar"]["position"].as_str(), "top"),
            _ => if v["dock"]["enabled"].as_bool() != Some(false) { edge(v["dock"]["position"].as_str(), "bottom") } else { "bottom" },
        }
    }

    /// Desktop mode: what stands in for your bar's settings while it's on (the shell's Desk.qml).
    /// Only what a taskbar can't do without: its edge, its size and length, and the start button
    /// and your apps in it (where you put them yourself, else in its middle or at its start, the
    /// bar's own middle modules moved to its right end). Everything else is your bar's
    fn desk_bar(v: &serde_json::Value) -> serde_json::Value {
        let mut b = v["bar"].clone();
        if !b.is_object() { b = serde_json::json!({}); }
        let d = &v["desktop"];
        let zs = crate::barpage::zones(v);
        let names = ["outLeft", "left", "leftMid", "center", "midRight", "right", "outRight", "free"];
        let mut own: Vec<Vec<String>> = (0..8).map(|i| zs.get(i).cloned().unwrap_or_default()).collect();
        let has = |own: &Vec<Vec<String>>, k: &str| own.iter().any(|z| z.iter().any(|m| m == k));
        let (start_in, apps_in) = (has(&own, "start"), has(&own, "taskbar"));
        let free_at = b["freeAt"].clone();
        let mods = if start_in || apps_in {
            // (in your bar: your layout as it is, the other one next to it if it's nowhere)
            for z in own.iter_mut() {
                if !apps_in { if let Some(k) = z.iter().position(|m| m == "start") { z.insert(k + 1, "taskbar".into()); } }
                if !start_in { if let Some(k) = z.iter().position(|m| m == "taskbar") { z.insert(k, "start".into()); } }
            }
            own
        } else {
            // (the modules you put between the zones stay between them, either side of the apps.
            // They went to the right end with the middle ones, so on the taskbar "between" did nothing)
            let wanted: Vec<String> = vec!["start".into(), "taskbar".into()];
            let left: Vec<String> = own[0].iter().chain(own[1].iter()).cloned().collect();
            let right: Vec<String> = own[3].iter().chain(own[7].iter()).chain(own[5].iter()).chain(own[6].iter()).cloned().collect();
            let e = Vec::new;
            if d["appsAt"].as_str() == Some("start") { vec![e(), wanted, own[2].clone(), e(), own[4].clone(), left.into_iter().chain(right).collect(), e(), e()] }
            else { vec![e(), left, own[2].clone(), wanted, own[4].clone(), right, e(), e()] }
        };
        // (its far end: the desktop shown, unless it's switched off or you've put it somewhere yourself)
        let mut mods = mods;
        if d["showDesk"].as_bool() != Some(false) && !mods.iter().any(|z| z.iter().any(|m| m == "showdesk")) { mods[6].push("showdesk".into()); }
        let mut m = serde_json::Map::new();
        for (k, z) in names.iter().zip(mods) { m.insert(k.to_string(), serde_json::Value::Array(z.into_iter().map(serde_json::Value::String).collect())); }
        let style = b["style"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if b["shape"].as_str() == Some("full") { "fill".into() } else { "island".into() });
        // (never set: it fits what's on it, as Bar → Layout shows it)
        let _ = &style;
        let len_mode = match d["lengthMode"].as_str() { Some(x @ ("fit" | "percent" | "px")) => x.to_string(), _ => "fit".into() };
        let o = b.as_object_mut().expect("an object");
        o.insert("modules".into(), serde_json::Value::Object(m));
        o.insert("freeAt".into(), free_at);
        o.insert("position".into(), Spec::desk_edge(v).into());
        o.insert("height".into(), d["height"].as_f64().unwrap_or(48.0).clamp(28.0, 72.0).into());
        o.insert("lengthMode".into(), len_mode.into());
        o.insert("length".into(), d["length"].as_f64().unwrap_or(1.0).clamp(0.2, 1.0).into());
        o.insert("lengthPx".into(), d["lengthPx"].as_f64().unwrap_or(1600.0).max(200.0).into());
        b
    }

    /// the bar's settings out of the settings file's contents
    pub fn of(v: &serde_json::Value) -> Spec {
        let desk = crate::prefs::desk_on(v);
        let stood_in;
        let b = if desk { stood_in = Spec::desk_bar(v); &stood_in } else { &v["bar"] };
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
            side: match s("position", "top").as_str() { "left" => 1, "right" => 2, _ => 0 },
            desk,
            height: n("height", 40.0).clamp(24.0, 96.0) as u32,
            len: if style == "frame" { 1.0 } else { n("length", 1.0) },
            len_px: n("lengthPx", 1200.0),
            min_w: n("minWidth", 460.0),
            show: s("show", "always").to_string(),
            margin: if floats { n("margin", 8.0).clamp(0.0, 600.0) as u32 } else { 0 },
            zones, free,
            gap: n("gap", 2.0).clamp(-20.0, 200.0) as f32,
            section_gap: n("sectionGap", 14.0).clamp(-20.0, 600.0) as f32,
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

    /// along the top of the screen (not the bottom, not down a side)
    pub fn top(&self) -> bool { self.side == 0 && !self.bottom }
    /// along the bottom
    pub fn low(&self) -> bool { self.side == 0 && self.bottom }
    /// its edge, in a word
    pub fn edge(&self) -> &'static str { match self.side { 1 => "left", 2 => "right", _ => if self.bottom { "bottom" } else { "top" } } }
    /// how far from its edge one down a side sits (it floats there, whatever its style; a Frame
    /// one is the frame's side itself, against the edge)
    pub fn side_gap(&self) -> u32 { if self.style == "frame" { 0 } else { self.margin.max(8) } }
    /// the Frame's border width and its inside corners (logical px; Settings → Bar)
    pub fn frame_wr(&self) -> (f32, f32) {
        (self.opts["frameWidth"].as_f64().unwrap_or(8.0).clamp(2.0, 40.0) as f32, self.opts["frameRadius"].as_f64().unwrap_or(20.0).clamp(0.0, 60.0) as f32)
    }

    /// the bar's length on a screen this wide, holding modules this wide (Theme.barWidth)
    /// the bar's box on a screen that big (logical: x, y, w, h), `len` long along its edge
    pub fn place(&self, sw: f32, sh: f32, len: f32) -> [f32; 4] {
        let t = self.height as f32;
        match self.side {
            1 => [self.side_gap() as f32, ((sh - len) / 2.0).round(), t, len],
            2 => [sw - self.side_gap() as f32 - t, ((sh - len) / 2.0).round(), t, len],
            _ => [((sw - len) / 2.0).round(), if self.bottom { sh - self.margin as f32 - t } else { self.margin as f32 }, len, t],
        }
    }

    pub fn width(&self, screen_w: f64, content: f64) -> u32 {
        let room = (screen_w - 2.0 * self.margin as f64).max(100.0);
        let want = match self.len_mode.as_str() { "px" => self.len_px, "percent" => room * self.len, _ => self.min_w.max(content) };
        want.max(content).min(room).round() as u32
    }

    /// a module's option ("ws.hideEmpty", "media.maxWidth"): bar.<that>
    pub fn opt(&self, k: &str) -> &serde_json::Value { k.split('.').fold(&self.opts, |at, part| &at[part]) }
    pub fn on(&self, k: &str, d: bool) -> bool { self.opt(k).as_bool().unwrap_or(d) }
    pub fn num(&self, k: &str, d: f64) -> f32 { self.opt(k).as_f64().unwrap_or(d).clamp(-1e5, 1e5) as f32 }
    pub fn word(&self, k: &str, d: &str) -> String { self.opt(k).as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string() }
    /// the workspaces' style (bar.workspaces)
    /// the workspaces' style: the Christmas style's stockings unless one was picked
    pub fn ws_style(&self) -> String { self.word("workspaces", ws_default()) }

    /// the room it keeps from the windows
    pub fn reserve(&self) -> i32 { (self.height + if self.side != 0 { self.side_gap() } else { self.margin }) as i32 }
}

/// what the modules show
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Data {
    pub cpu: u32, pub mem: u32, pub gpu: u32, pub temp: f32,
    pub notes: usize, pub dnd: bool, pub net: String, pub volume: Option<(f32, bool)>,
    /// the microphone's level and whether it's muted (its own module, #100)
    pub mic: Option<(f32, bool)>,
    pub game: bool, pub night: bool, pub awake: bool, pub osk: bool,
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
    /// the Wi-Fi network's name and strength, how much comes in and goes out (status.rs)
    pub link: crate::status::Link,
    /// which bar this is (a number of its own), and where the pointer is along it (logical; None: not on it)
    pub bar_id: usize, pub hover: Option<f32>,
    /// the taskbar's apps being arranged (one held a second): how many are pinned, the one carried
    /// and how far (px), how far each other one is from its slot, the clock the icons rock by
    pub edit: bool, pub pinned_n: usize, pub drag: Option<(usize, f32)>, pub offs: Vec<f32>, pub wiggle: Option<f32>,
    /// each app's icon size now, of its own (it grows under the pointer and gives when pressed)
    pub zoom: Vec<f32>,
    /// the start button a grid instead of your distribution's logo (desktop.startIcon "grid")
    pub start_grid: bool,
    /// the Now playing module's player (#62; None: nothing to show)
    pub pl: Option<Play>,
}

/// the Now playing module's player (#62): the song of the player followed (media.follow), how far
/// in (0..1), whether it's open (not: the player picked, by name, and no buttons), its cover's key
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Play { pub title: String, pub artist: String, pub playing: bool, pub frac: Option<f32>, pub there: bool, pub art: String }

/// the Now playing module's parts along a bar (logical, #62): the cover's side, the text's room, a
/// button's size; from the module's height, the text's width and whether there are buttons
pub fn play_parts(mh: f32, text_w: f32, there: bool) -> (f32, f32, f32) {
    let c = mh.clamp(16.0, 34.0);
    (c, text_w.max(0.0), if there { c } else { 0.0 })
}
/// the Now playing module's look along a bar (Bar → Now playing → Look): "classic" (today's),
/// "segments" or "record". Anything else: classic
pub fn media_look(spec: &Spec) -> &'static str {
    match spec.opt("media.look").as_str() { Some("segments") => "segments", Some("record") => "record", _ => "classic" }
}
/// the Segments look's parts (logical): the gap at its ends, the song piece's pad before the
/// cover, the cover, the gap to the text, the pad after it, back and next, play, the gap between
/// pieces. From the module's height (34 at most, as drawn; smaller bars: all of it smaller)
pub fn seg_parts(mh: f32) -> (f32, [f32; 8]) {
    let c = mh.clamp(16.0, 34.0);
    let u = c / 34.0;
    (c, [2.0, 3.0 * u, 28.0 * u, 7.0 * u, 10.0 * u, 28.0 * u, 32.0 * u, 2.0])
}
/// the Segments look's length along a bar (logical)
pub fn seg_len(mh: f32, text_w: f32, there: bool) -> f32 {
    let (_, [end, pad, cover, gap, after, side, play, between]) = seg_parts(mh);
    end + pad + cover + if text_w > 0.0 { gap + text_w + after } else { pad } + if there { 3.0 * between + 2.0 * side + play } else { 0.0 } + end
}
/// the Record look's parts (logical): the gap at its ends, the sleeve, how far the disc comes out,
/// the disc, the gap to the text, the gap to the buttons, back and next, play, between buttons
pub fn rec_parts(mh: f32) -> (f32, [f32; 9]) {
    let c = mh.clamp(16.0, 34.0);
    let u = c / 34.0;
    (c, [4.0, 31.0 * u, 16.0 * u, 29.0 * u, 8.0 * u, 8.0 * u, 27.0 * u, 25.0 * u, 4.0 * u])
}
/// the Record look's length along a bar (logical); the disc's room is there whenever a player is
pub fn rec_len(mh: f32, text_w: f32, there: bool) -> f32 {
    let (_, [end, sleeve, out, _, gap, to_keys, side, play, between]) = rec_parts(mh);
    end + sleeve + if there { out } else { 0.0 } + if text_w > 0.0 { gap + text_w } else { 0.0 } + if there { to_keys + 2.0 * side + play + 2.0 * between } else { 0.0 } + end
}

/// the module's length along a bar (logical, #62): its ends, the cover, the text, three buttons
#[cfg(test)]
pub fn play_len(mh: f32, text_w: f32, there: bool) -> f32 {
    let (c, t, b) = play_parts(mh, text_w, there);
    6.0 + c + if t > 0.0 { 8.0 + t } else { 0.0 } + if b > 0.0 { 6.0 + 3.0 * b } else { 0.0 } + 6.0
}

/// how far apart the taskbar's apps are along it (logical): a cell and the gap after it
pub fn slot(spec: &Spec) -> f32 { cell_of(spec) + 4.0 }
/// an app's cell on the taskbar (logical): the bar's thickness less the room round it
fn cell_of(spec: &Spec) -> f32 { (spec.height as f32 - 10.0).clamp(22.0, 56.0) }
/// how many places the app carried from `f` has: a pinned one stays among the pinned ones, an open
/// one that isn't goes anywhere (put among the pinned ones, it's pinned there)
pub fn reach(f: usize, pinned_n: usize, n: usize) -> usize { if f < pinned_n { pinned_n } else { n } }
/// what letting go of an app does
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Landed { Nothing,
    /// a pinned one to another place among them; an open one among the open ones; an open one pinned
    /// at a place (all in the whole list: the pinned ones first, then the open ones)
    Pinned(usize, usize), Open(usize, usize), Pin(usize, usize) }
/// `keys`: what's shown, each one's place in the whole list; the one at `from` of them put at `to`
pub fn landed(keys: &[usize], pinned_n: usize, from: usize, to: usize) -> Landed {
    let (Some(&f), Some(&t)) = (keys.get(from), keys.get(to)) else { return Landed::Nothing };
    if f == t { Landed::Nothing } else if f < pinned_n { if t < pinned_n { Landed::Pinned(f, t) } else { Landed::Nothing } }
    else if t < pinned_n { Landed::Pin(f, t) } else { Landed::Open(f, t) }
}
/// where the app carried lands among the first `pinned_n` (reach)
pub fn drop_index(drag: Option<(usize, f32)>, pinned_n: usize, slot: f32) -> Option<usize> {
    let (f, d) = drag?;
    Some(((f as f32 + d / slot).round().max(0.0) as usize).min(pinned_n.saturating_sub(1)))
}
/// how far (px) app `i` stands aside for the one carried
pub fn shift_for(drag: Option<(usize, f32)>, pinned_n: usize, i: usize, slot: f32) -> f32 {
    let Some((f, _)) = drag else { return 0.0 };
    let Some(t) = drop_index(drag, pinned_n, slot) else { return 0.0 };
    if i >= pinned_n || i == f { 0.0 } else if f < t && i > f && i <= t { -slot } else if t < f && i >= t && i < f { slot } else { 0.0 }
}

/// the taskbar's apps from `at` along the bar (`vert`: down it), `mid` the bar's middle across: a
/// cell each, the open ones marked, the focused one on the selection colour; the one under the
/// pointer grows, the one pressed gives. Arranging: they rock, the pinned ones carry, a cross
/// (off the taskbar) or a pin (kept) at each one's corner, then add and done. How long they are
#[allow(clippy::too_many_arguments)]
fn apps(p: &mut Painter, mut pm: Option<&mut PixmapMut>, spec: &Spec, d: &Data, at: f32, mid: f32, s: f32, vert: bool, hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let (cell, step) = (cell_of(spec) * s, slot(spec) * s);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let sel = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    // (a cell's corner on the picture, from its place along the bar)
    let xy = |a: f32| if vert { (mid - cell / 2.0, a) } else { (a, mid - cell / 2.0) };
    let isz = (cell * 0.64).round();
    let r = 12.0f32.min(cell_of(spec) * 0.3) * s;
    let mut a0 = at;
    for (i, a) in d.apps.iter().enumerate() {
        let carried = d.drag.is_some_and(|(f, _)| f == i);
        let pos = a0 + match d.drag { Some((f, off)) if f == i => off * s, _ => d.offs.get(i).copied().unwrap_or(0.0) * s };
        let (x, y) = xy(pos);
        if let Some(pm) = pm.as_deref_mut() {
            if carried { Painter::pill(pm, x, y, cell, cell, r, hi); }
            else if a.focused && !d.edit { Painter::pill(pm, x, y, cell, cell, r, sel); }
            // (a window of it opened behind the one you're in and waits: its cell in the accent's
            // tint and a long mark, till it's clicked)
            else if a.asking && !d.edit { Painter::pill(pm, x, y, cell, cell, r, tiny_skia::Color::from_rgba(accent.red(), accent.green(), accent.blue(), accent.alpha() * 0.22).unwrap_or(sel)); }
            if a.running {
                let along = if a.focused { cell * 0.32 } else if a.asking { cell * 0.5 } else { cell * 0.1 };
                let tone = if a.focused || a.asking { accent } else { dim };
                // (the mark: under the app; down a side, at its outer side)
                if vert { Painter::pill(pm, if spec.side == 2 { x + cell - 4.0 * s } else { x + 1.0 * s }, y + (cell - along) / 2.0, 3.0 * s, along, 1.5 * s, tone); }
                else { Painter::pill(pm, x + (cell - along) / 2.0, y + cell - 4.0 * s, along, 3.0 * s, 1.5 * s, tone); }
            }
            // (arranging: each icon rocks a little, each a moment after the last; the one carried hangs still)
            let deg = match d.wiggle.filter(|_| !carried) {
                Some(t) => 2.4 * ((t - ((i * 53) % 140) as f32 / 1000.0) / 0.52 * std::f32::consts::TAU).sin(),
                None => 0.0,
            };
            crate::desk::draw_app_icon(pm, a, x + cell / 2.0, y + cell / 2.0, isz, d.zoom.get(i).copied().unwrap_or(1.0), deg);
        }
        // arranging: the cross (a pinned one off) or the pin (an open one kept), at its top right
        if d.edit && !carried {
            let pinned = i < d.pinned_n;
            let b = (cell * 0.4).round();
            let (bx, by) = (x + cell - b + 2.0 * s, y - 2.0 * s);
            if let Some(pm) = pm.as_deref_mut() {
                let (bg, fg) = if pinned { (p.colors.m("error", (160, 160, 160), 1.0), { let mut c = p.colors.card(); c.set_alpha(1.0); c }) } else { (accent, on_accent) };
                Painter::pill(pm, bx, by, b, b, b / 2.0, bg);
                crate::cc::glyph_f(p, pm, if pinned { "close" } else { "push_pin" }, bx + b / 2.0, by + b / 2.0, b * 0.7, fg, 1.0, true);
            }
            // (along the bar: the cell's far end; down a side, its top. Which half across is the
            // press's to check: EDIT_CORNER)
            let (from, to) = if vert { (a0 - 2.0 * s, a0 + b + 2.0 * s) } else { (a0 + cell - b - 2.0 * s, a0 + cell + 4.0 * s) };
            hits.push((from / s, to / s, if pinned { Hit::Unpin(i) } else { Hit::Pin(i) }));
        }
        hits.push((a0 / s, (a0 + step) / s, Hit::App(i)));
        a0 += step;
    }
    if d.edit {
        let (x, y) = xy(a0);
        if let Some(pm) = pm.as_deref_mut() { crate::cc::glyph_f(p, pm, "add", x + cell / 2.0, y + cell / 2.0, cell * 0.5, text, 1.0, true); }
        hits.push((a0 / s, (a0 + step) / s, Hit::Add));
        a0 += step;
        let (x, y) = xy(a0);
        if let Some(pm) = pm.as_deref_mut() {
            Painter::pill(pm, x, y, cell, cell, r, accent);
            crate::cc::glyph_f(p, pm, "check", x + cell / 2.0, y + cell / 2.0, cell * 0.5, on_accent, 1.0, true);
        }
        hits.push((a0 / s, (a0 + step) / s, Hit::Done));
        a0 += step;
    }
    (a0 - at - (step - cell)).max(0.0)
}

/// the start button, its middle at (cx, cy): your distribution's logo, or a grid
fn start_mark(p: &mut Painter, pm: &mut PixmapMut, d: &Data, cx: f32, cy: f32, s: f32) {
    if d.start_grid { crate::cc::glyph_f(p, pm, "apps", cx / s, cy / s, 24.0, p.colors.accent, s, true); return; }
    let g = crate::desk::distro_logo().to_string();
    let gw = p.width_k(&g, 24.0 * s, 4);
    p.text_k(pm, &g, cx - gw / 2.0, cy, 24.0 * s, p.colors.accent, 4);
}

thread_local! {
    /// the modules' lighting up under the pointer, on its way in or out (the shell's Pressable: 220 ms)
    static HOVER: std::cell::RefCell<crate::draw::Motion> = std::cell::RefCell::new(Default::default());
}
/// whether a module's highlight is still fading (another frame wanted)
/// Modules put somewhere else on the bar (Settings → Bar, dragged between its zones) glide to
/// their new place from where they were, a touch past and back, as the shell's did: where each
/// was last drawn (per bar), the arrangement that was, and the ones on their way.
#[derive(Default)]
struct Flip { order: std::collections::HashMap<usize, String>, at: std::collections::HashMap<(usize, String), f32>, go: std::collections::HashMap<(usize, String), (f32, std::time::Instant)>, armed: bool, moving: bool }
thread_local! { static FLIP: std::cell::RefCell<Flip> = std::cell::RefCell::new(Default::default()); }

/// a bar's painting begins: another arrangement than the last time, and its modules glide
fn flip_begin(d: &Data, spec: &Spec) {
    if d.bar_id == usize::MAX { return; }
    let key = format!("{:?}|{:?}|{}", spec.zones, spec.free, spec.len_mode);
    FLIP.with(|f| {
        let mut f = f.borrow_mut();
        f.moving = false;
        let was = f.order.insert(d.bar_id, key.clone());
        f.armed = was.is_some_and(|w| w != key) && crate::draw::animations_on() && crate::draw::anim_speed() > 0.0;
    });
}
fn flip_end() { FLIP.with(|f| f.borrow_mut().armed = false); }
/// a module drawn at `x` (logical): how far from there it is just now, on its way
fn flip_dx(d: &Data, name: &str, x: f32) -> f32 {
    if d.bar_id == usize::MAX { return 0.0; }
    FLIP.with(|f| {
        let mut f = f.borrow_mut();
        let key = (d.bar_id, name.to_string());
        let old = f.at.insert(key.clone(), x);
        if f.armed { if let Some(o) = old { if (o - x).abs() > 1.0 {
            // (one already on its way: from where it is now)
            let now = f.go.get(&key).map_or(0.0, |(from, t0)| from * (1.0 - crate::draw::curve(crate::draw::SPRINGY, (t0.elapsed().as_secs_f32() / crate::draw::ms(420.0).max(0.001)).min(1.0))));
            f.go.insert(key.clone(), (o + now - x, std::time::Instant::now()));
        } } }
        let Some((from, t0)) = f.go.get(&key).copied() else { return 0.0 };
        let dur = crate::draw::ms(420.0);
        let k = if dur <= 0.0 { 1.0 } else { (t0.elapsed().as_secs_f32() / dur).min(1.0) };
        if k >= 1.0 { f.go.remove(&key); return 0.0; }
        f.moving = true;
        from * (1.0 - crate::draw::curve(crate::draw::SPRINGY, k))
    })
}

/// a mini bar's own lights (it's painted apart from the bar): begun before it's painted, asked after
pub fn hover_begin() { HOVER.with(|h| h.borrow_mut().begin()); }
pub fn hover_fading() -> bool { HOVER.with(|h| h.borrow().moving) }
/// something on the bar moving besides its clock's digits changing (those alone: only their
/// corner is drawn again, #43)
pub fn moving_besides_digits() -> bool { crate::barclock::moving_own() || FLIP.with(|f| f.borrow().moving) || HOVER.with(|h| h.borrow().moving) || WS_MOVE.with(|w| w.borrow().values().any(|m| m.2.elapsed().as_secs_f32() * 1000.0 < m.3)) }
/// a workspace switch drawn part way since last asked (the frame after it is owed: asked only by
/// the time, a move that ended while that frame was being drawn left the label-less mark there)
pub fn drew_moving() -> bool { WS_PART.with(|c| c.replace(false)) }
pub fn hover_moving() -> bool { crate::barclock::moving() || FLIP.with(|f| f.borrow().moving) || HOVER.with(|h| h.borrow().moving) || WS_MOVE.with(|w| w.borrow().values().any(|m| m.2.elapsed().as_secs_f32() * 1000.0 < m.3)) }

thread_local! {
    /// each bar's workspace switch on its way (Bar → Workspaces → Switching animation): the lit
    /// mark's start and end (x, w, logical), when it started, how long it takes
    static WS_PART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WS_MOVE: std::cell::RefCell<std::collections::HashMap<usize, ((f32, f32), (f32, f32), std::time::Instant, f32, u64, (f32, f32), u64)>> = std::cell::RefCell::new(Default::default());
}

impl Data {
    /// something of everything, for Settings' previews: four workspaces (the second open, the first
    /// three with windows), a song, a battery at 72 %…
    pub fn sample() -> Data {
        let (hms, d1, d2) = crate::stats::clock_parts();
        Data { cpu: 12, mem: 48, gpu: 30, temp: 52.0, notes: 2, dnd: false, net: "wifi".into(), volume: Some((0.6, false)), mic: Some((0.8, false)), game: false, night: false, awake: false, osk: false, hms, date: (d1, d2),
            weather: Some(Weather { temp: 18.0, code: 2, day: true, feels: 16.0, city: String::new(), hours: Vec::new(), rain: Vec::new(), days: Vec::new(), ..Default::default() }),
            ws: (1..=4u64).map(|i| crate::niri::Workspace { id: 1_000_000 + i, idx: i, output: None, active: i == 2, focused: i == 2, has_windows: i <= 3 }).collect(),
            title: "Notes — Text editor".into(), media: "Song title".into(), layout: "English (US)".into(), battery: Some((0.72, false)), apps: Vec::new(), tray: 0, vram: 24, gtemp: 55.0,
            artist: "Artist".into(), art: false, app: ("Text editor".into(), "org.gnome.TextEditor".into()), bt: Some((true, 1)), link: crate::status::Link { ssid: "Home".into(), strength: 82, speed: Some((3_600_000, 240_000)) }, bar_id: usize::MAX, hover: None,
            pl: Some(Play { title: "Song title".into(), artist: "Artist".into(), playing: true, frac: Some(0.4), there: true, art: String::new() }), ..Default::default() }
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
thread_local! {
    /// the cover of the player the Now playing module follows (#62)
    static PL_ART: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
}
pub fn set_pl_art(px: Option<&Pixmap>) { PL_ART.with(|a| *a.borrow_mut() = px.cloned()); }

/// a cover in a rounded square (round: a circle) at (x, y), `side` across, cropped to fill (px)
fn cover_at(pm: &mut PixmapMut, art: &Pixmap, x: f32, y: f32, side: f32, r: f32) {
    let sd = side.round().max(1.0) as u32;
    let (Some(mut m), Some(mut tile)) = (tiny_skia::Mask::new(pm.width(), pm.height()), Pixmap::new(sd, sd)) else { return };
    let k = sd as f32 / art.width().min(art.height()).max(1) as f32;
    tile.draw_pixmap(0, 0, art.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
        tiny_skia::Transform::from_row(k, 0.0, 0.0, k, (sd as f32 - art.width() as f32 * k) / 2.0, (sd as f32 - art.height() as f32 * k) / 2.0), None);
    crate::draw::pill_mask(&mut m, x, y, side, side, r);
    pm.draw_pixmap(x.round() as i32, y.round() as i32, tile.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), Some(&m));
}
/// the playing song's cover lent to a drawing (the control center's media card)
pub fn with_art<R>(f: impl FnOnce(Option<&Pixmap>) -> R) -> R { ART.with(|a| f(a.borrow().as_ref())) }

/// the workspaces' style when none was picked: stockings under the Christmas style, else pills
pub fn ws_default() -> &'static str { if crate::draw::look().fx == "christmas" { "stockings" } else { "pills" } }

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
        // (a Christmas stocking hanging from its hook: the one you're on full and in the accent)
        "stockings" => l(if active { 17.0 } else { 14.0 }, if active { 24.0 } else { 21.0 }, 0.0, if active { accent } else if busy { mid } else { alpha(text, 0.2) }, 0.0, false),
        // (four-pointed stars: the one you're on big, in the text's colour, white on a dark bar)
        "stars" => { let z = if active { 19.0 } else if busy { 12.0 } else { 10.0 }; l(z, z, 0.0, if active { text } else if busy { mid } else { alpha(text, 0.28) }, 0.0, false) }
        _ => l(if active { 26.0 } else { 9.0 }, 9.0, 1.0, if active { accent } else if busy { mid } else { faint }, 0.0, false),
    }
}

/// how the lit workspace's mark goes from one to another
const WS_GLIDE: [f32; 4] = [0.3, 0.05, 0.2, 1.0];
/// how far on its way the number it left is gone from it, and the new one begins
const WS_SWAP: f32 = 0.25;
/// a step of its way drawn, `k` of the way there: one that took long is told in the log (a choppy
/// switch can be read back from it)
fn ws_step(bar: usize, k: f32) {
    thread_local! { static LAST: std::cell::Cell<Option<(usize, f32, std::time::Instant, f64)>> = const { std::cell::Cell::new(None) }; }
    let (now, own) = (std::time::Instant::now(), crate::prof::worked_ms());
    if let Some((b, was, t, had)) = LAST.with(|l| l.replace(Some((bar, k, now, own)))) {
        let ms = now.duration_since(t).as_secs_f64() * 1000.0;
        // (only what the shell itself was at work for: behind a fullscreen window the bar isn't drawn,
        // and its next step comes when it's in sight again. Half of these in the log were that, and
        // read as a choppy switch where there was none)
        let own = own - had;
        if b == bar && was < k && ms < 400.0 && own >= 30.0 { crate::prof::slow("a step of the workspace mark", own); }
    }
}

/// a colour part way from one to another (one that's see-through takes the other's hue: it only fades)
fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.001 { return a; }
    if t >= 0.999 { return b; }
    let (a, b) = if a.alpha() <= 0.003 { (alpha(Color::from_rgba(b.red(), b.green(), b.blue(), 1.0).unwrap_or(b), 0.0), b) } else if b.alpha() <= 0.003 { (a, alpha(Color::from_rgba(a.red(), a.green(), a.blue(), 1.0).unwrap_or(a), 0.0)) } else { (a, b) };
    let m = |x: f32, y: f32| (x + (y - x) * t).clamp(0.0, 1.0);
    Color::from_rgba(m(a.red(), b.red()), m(a.green(), b.green()), m(a.blue(), b.blue()), m(a.alpha(), b.alpha())).unwrap_or(b)
}

/// A workspace's mark as it is just now. The shell's pills moved: one swelled under the pointer,
/// gave when clicked, popped in when its workspace appeared, and went from one look to the other
/// (the long open one, the dot) instead of jumping; here they stood still and only the lit mark
/// travelled, the rest jumping to their places under it.
struct WsMark { id: u64, idx: u64, active: bool, busy: bool,
    /// its workspace is gone: it closes up and is left out
    gone: bool,
    /// how long and how thick it is now, how much of it is there (0: not yet, or gone), how far
    /// between its empty and its busy look (0..1)
    along: f32, across: f32, there: f32, kb: f32 }

thread_local! {
    /// each bar's marks as last laid out (id, number, busy), in their order: one that's gone
    /// closes up in its place, a new one opens in its own
    static WS_KNOWN: std::cell::RefCell<std::collections::HashMap<usize, Vec<(u64, u64, bool)>>> = std::cell::RefCell::new(Default::default());
    /// a mark just clicked (by workspace), when
    static WS_TAP: std::cell::RefCell<std::collections::HashMap<u64, std::time::Instant>> = std::cell::RefCell::new(Default::default());
}
thread_local! {
    /// stockings: the workspace each bar had lit last, and when each stocking was set swinging
    /// (by ws_key) and how hard (degrees; the sign is the way it goes first)
    static WS_LIT: std::cell::RefCell<std::collections::HashMap<usize, u64>> = std::cell::RefCell::new(Default::default());
    static WS_SWING: std::cell::RefCell<std::collections::HashMap<usize, (std::time::Instant, f32)>> = std::cell::RefCell::new(Default::default());
}

/// stockings: another workspace lit sets the new one swinging on its hook and the old one too,
/// the other way and less, as if brushed past on the way
fn ws_swing_note(d: &Data, list: &[&crate::niri::Workspace], anim: &str) {
    if !ws_live(d, anim) { return; }
    let Some(now) = list.iter().find(|w| w.active).map(|w| w.id) else { return };
    let was = WS_LIT.with(|l| l.borrow_mut().insert(d.bar_id, now));
    let Some(was) = was.filter(|w| *w != now) else { return };
    // (the way it swings: away from where the light came from)
    let right = list.iter().position(|w| w.id == now) > list.iter().position(|w| w.id == was);
    let dir = if right { 1.0 } else { -1.0 };
    let t = std::time::Instant::now();
    WS_SWING.with(|sw| { let mut sw = sw.borrow_mut(); sw.insert(ws_key(d, now), (t, 24.0 * dir)); sw.insert(ws_key(d, was), (t, -13.0 * dir)); });
}

/// how far a stocking leans just now (degrees): a swing dying away over about a second and a half
fn ws_swing(d: &Data, anim: &str, id: u64) -> f32 {
    if !ws_live(d, anim) { return 0.0; }
    let k = ws_key(d, id);
    WS_SWING.with(|sw| {
        let mut sw = sw.borrow_mut();
        let Some((t0, amp)) = sw.get(&k).copied() else { return 0.0 };
        let dur = crate::draw::ms(1600.0);
        let e = t0.elapsed().as_secs_f32();
        if dur <= 0.0 || e >= dur { sw.remove(&k); return 0.0; }
        HOVER.with(|h| h.borrow_mut().moving = true);
        // (the time as the speed setting has it: its swings as many, quicker or slower)
        let u = e / dur * 1.6;
        amp * (-u / 0.42).exp() * (u * std::f32::consts::TAU * 1.7).sin()
    })
}

/// a Christmas stocking in the box (x, y, w, h), hanging from its hook at the top, leaning `deg`
fn stocking(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, deg: f32, fill: Color, cuff: Color, hook: Color, s: f32) {
    use tiny_skia::{FillRule, Paint, PathBuilder, Stroke, Transform};
    let (px, py) = (x + w * 0.42, y);
    let tf = if deg.abs() > 0.01 { Transform::from_rotate_at(deg, px, py) } else { Transform::identity() };
    let paint = |c: Color| { let mut p = Paint { anti_alias: true, ..Default::default() }; p.set_color(c); p };
    // (the leg down, the heel round, the foot out to its toe)
    let mut b = PathBuilder::new();
    b.move_to(x + w * 0.16, y + h * 0.24);
    b.line_to(x + w * 0.16, y + h * 0.72);
    b.cubic_to(x + w * 0.16, y + h * 0.90, x + w * 0.28, y + h, x + w * 0.48, y + h);
    b.line_to(x + w * 0.78, y + h);
    b.cubic_to(x + w * 1.02, y + h, x + w * 1.02, y + h * 0.68, x + w * 0.78, y + h * 0.68);
    b.line_to(x + w * 0.70, y + h * 0.68);
    b.line_to(x + w * 0.70, y + h * 0.24);
    b.close();
    if let Some(path) = b.finish() { pm.fill_path(&path, &paint(fill), FillRule::Winding, tf, None); }
    // (its fluffy cuff, a little wider than the leg)
    let (cx0, cy0, cw, ch) = (x + w * 0.06, y + h * 0.08, w * 0.74, h * 0.22);
    let r = ch * 0.45;
    let mut c = PathBuilder::new();
    c.move_to(cx0 + r, cy0); c.line_to(cx0 + cw - r, cy0); c.quad_to(cx0 + cw, cy0, cx0 + cw, cy0 + r);
    c.line_to(cx0 + cw, cy0 + ch - r); c.quad_to(cx0 + cw, cy0 + ch, cx0 + cw - r, cy0 + ch);
    c.line_to(cx0 + r, cy0 + ch); c.quad_to(cx0, cy0 + ch, cx0, cy0 + ch - r);
    c.line_to(cx0, cy0 + r); c.quad_to(cx0, cy0, cx0 + r, cy0); c.close();
    if let Some(path) = c.finish() { pm.fill_path(&path, &paint(cuff), FillRule::Winding, tf, None); }
    // (the little loop it hangs from)
    let mut l = PathBuilder::new();
    l.move_to(px, cy0); l.line_to(px, y - h * 0.06);
    if let Some(path) = l.finish() { pm.stroke_path(&path, &paint(hook), &Stroke { width: (1.2 * s).max(1.0), line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tf, None); }
}

/// a four-pointed star in the box around (cx, cy), its sides drawn in, turned `deg`
fn star4(pm: &mut PixmapMut, cx: f32, cy: f32, w: f32, h: f32, deg: f32, fill: Color) {
    use tiny_skia::{FillRule, Paint, PathBuilder, Transform};
    if fill.alpha() <= 0.003 || w < 0.5 || h < 0.5 { return; }
    let (a, b) = (w / 2.0, h / 2.0);
    // (how far from the middle the sides bend to: a small round body, long points)
    const IN: f32 = 0.13;
    let mut p = PathBuilder::new();
    p.move_to(cx, cy - b);
    for (tx, ty, qx, qy) in [(a, 0.0, 1.0, -1.0), (0.0, b, 1.0, 1.0), (-a, 0.0, -1.0, 1.0), (0.0, -b, -1.0, -1.0)] { p.quad_to(cx + qx * a * IN, cy + qy * b * IN, cx + tx, cy + ty); }
    p.close();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(fill);
    let tf = if deg.abs() > 0.01 { Transform::from_rotate_at(deg, cx, cy) } else { Transform::identity() };
    if let Some(path) = p.finish() { pm.fill_path(&path, &paint, FillRule::Winding, tf, None); }
}

/// the lit star on its way from one workspace to another, `k` of the way there (each from its left
/// edge and width): it gives a quarter turn as it goes, which leaves it as it was
#[allow(clippy::too_many_arguments)]
fn star_moving(pm: &mut PixmapMut, anim: &str, (fx, fw): (f32, f32), (tx, tw): (f32, f32), mid: f32, size: f32, k: f32, fill: Color) {
    let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
    let e = ease(k);
    let (a, b) = (fx + fw / 2.0, tx + tw / 2.0);
    let turn = 90.0 * if b < a { -1.0 } else { 1.0 };
    let faded = |t: f32| { let mut c = fill; c.set_alpha(fill.alpha() * t); c };
    match anim {
        "slide" => star4(pm, a + (b - a) * e, mid, size, size, turn * e, fill),
        "bouncy" => {
            let c = 1.70158 * 1.3;
            let t = 1.0 + (c + 1.0) * (k - 1.0).powi(3) + c * (k - 1.0).powi(2);
            star4(pm, a + (b - a) * t, mid, size, size, turn * t, fill);
        }
        "hop" => star4(pm, a + (b - a) * e, mid - (k * std::f32::consts::PI).sin() * size * 0.28, size, size, turn * e, fill),
        "fade" => { star4(pm, a, mid, size, size, 0.0, faded(1.0 - e)); star4(pm, b, mid, size, size, 0.0, faded(e)); }
        // (a shooting star: its front goes first, its back follows, long and thin in between)
        "worm" => {
            let (f, r) = (ease((k * 1.6).min(1.0)), ease(((k - 0.25) / 0.75).clamp(0.0, 1.0)));
            let (f, r) = (a + (b - a) * f, a + (b - a) * r);
            let len = size + (f - r).abs();
            star4(pm, (f + r) / 2.0, mid, len, (size * (size / len).sqrt()).max(size * 0.45), 0.0, fill);
        }
        // (the new one, twinkling on)
        _ => star4(pm, b, mid, size * e, size * e, turn * (1.0 - e), fill),
    }
}

/// a workspace's mark clicked: it gives and bounces back
pub fn ws_tap(id: u64) { if crate::draw::animations_on() { WS_TAP.with(|t| { t.borrow_mut().insert(id, std::time::Instant::now()); }); } }

fn ws_key(d: &Data, id: u64) -> usize { d.bar_id.wrapping_mul(100_003).wrapping_add(id as usize) }
/// whether a bar's marks move (not a preview's, not with the switching animation off)
fn ws_live(d: &Data, anim: &str) -> bool { d.bar_id != usize::MAX && anim != "none" && crate::draw::animations_on() }

/// the marks of `list` as they are now, the ones on their way out among them
fn ws_marks(st: &str, list: &[&crate::niri::Workspace], d: &Data, anim: &str) -> Vec<WsMark> {
    let none = Color::TRANSPARENT;
    let look = |a: bool, b: bool| ws_look(st, a, b, none, none, none, none);
    if !ws_live(d, anim) {
        return list.iter().map(|w| { let l = look(w.active, w.has_windows); WsMark { id: w.id, idx: w.idx, active: w.active, busy: w.has_windows, gone: false, along: l.along, across: l.across, there: 1.0, kb: w.has_windows as u8 as f32 } }).collect();
    }
    use crate::draw::{mid, OUT_CUBIC};
    let dur = match anim { "bouncy" => 520.0, "hop" => 360.0, "fade" => 260.0, "grow" => 300.0, _ => 320.0 };
    let prev = WS_KNOWN.with(|k| k.borrow().get(&d.bar_id).cloned());
    // (a bar's first picture: as they are, nothing opening)
    let first = prev.is_none();
    let prev = prev.unwrap_or_default();
    let mut items: Vec<(u64, u64, bool, bool, bool)> = list.iter().map(|w| (w.id, w.idx, w.active, w.has_windows, false)).collect();
    for (pi, g) in prev.iter().enumerate() {
        if items.iter().any(|it| it.0 == g.0) { continue; }
        let after = prev[..pi].iter().rev().find_map(|q| items.iter().position(|it| it.0 == q.0));
        items.insert(after.map_or(0, |a| a + 1), (g.0, g.1, false, g.2, true));
    }
    let marks: Vec<WsMark> = HOVER.with(|h| {
        let mut h = h.borrow_mut();
        items.into_iter().filter_map(|(id, idx, active, busy, gone)| {
            let l = look(active, busy);
            let k = ws_key(d, id);
            let ids = [mid("wsal", k), mid("wsac", k), mid("wsth", k), mid("wsbz", k), mid("wssc", k)];
            if first { h.set(ids[0], l.along); h.set(ids[2], 1.0); h.set(ids[4], 1.0); }
            let along = if gone { h.to(ids[0], 0.0, 240.0, OUT_CUBIC) } else { h.arrive(ids[0], 0.0, l.along, 0.0, dur, OUT_CUBIC) };
            let across = h.to(ids[1], l.across, dur, OUT_CUBIC);
            let there = if gone { h.to(ids[2], 0.0, 200.0, OUT_CUBIC) } else { h.arrive(ids[2], 0.0, 1.0, 0.0, 180.0, OUT_CUBIC) };
            let kb = h.to(ids[3], busy as u8 as f32, 220.0, OUT_CUBIC);
            if gone && along < 0.4 && there < 0.05 { for i in ids { h.forget(i); } return None; }
            Some(WsMark { id, idx, active, busy, gone, along, across, there, kb })
        }).collect()
    });
    WS_KNOWN.with(|k| { k.borrow_mut().insert(d.bar_id, marks.iter().map(|m| (m.id, m.idx, m.busy)).collect()); });
    marks
}

/// how big a mark is drawn of its own size: popping in, swollen under the pointer, giving to a click
fn ws_scale(d: &Data, anim: &str, m: &WsMark, hovered: bool) -> f32 {
    if !ws_live(d, anim) { return 1.0; }
    let k = ws_key(d, m.id);
    let grow = HOVER.with(|h| h.borrow_mut().arrive(crate::draw::mid("wssc", k), 0.2, if m.gone { 0.2 } else if hovered { 1.18 } else { 1.0 }, 0.0, 280.0, crate::draw::OUT_BACK));
    // (a click: down to 0.78 in 70 ms, back past 1 in 260, the shell's tap)
    let press = WS_TAP.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t0) = t.get(&m.id).copied() else { return 1.0 };
        let (a, b) = (crate::draw::ms(70.0), crate::draw::ms(260.0));
        let e = t0.elapsed().as_secs_f32();
        if a <= 0.0 || e >= a + b { t.remove(&m.id); return 1.0; }
        HOVER.with(|h| h.borrow_mut().moving = true);
        if e < a { let k = e / a; 1.0 - 0.22 * (1.0 - (1.0 - k) * (1.0 - k)) }
        else { let (k, c) = ((e - a) / b - 1.0, 3.0); 0.78 + 0.22 * (1.0 + (c + 1.0) * k * k * k + c * k * k) }
    });
    grow * press
}

thread_local! {
    /// the workspaces' labels as picked (Bar → Workspaces): numbers, letters or Roman numerals, and
    /// their own font ("" the shell's); set before each switcher is drawn
    static WS_LABEL: std::cell::RefCell<(String, String)> = const { std::cell::RefCell::new((String::new(), String::new())) };
}
fn ws_label_set(spec: &Spec) {
    WS_LABEL.with(|l| *l.borrow_mut() = (spec.word("ws.labels", "numbers"), spec.word("ws.font", "")));
    WS_ROUND.with(|r| r.set(spec.on("ws.ownRound", false).then(|| (spec.num("ws.round", 50.0) / 100.0).clamp(0.0, 1.0))));
}
thread_local! {
    /// Bar → Workspaces → Your own corners: how round every mark is (0 square, 1 round), the
    /// style's own when not set
    static WS_ROUND: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}
/// a mark's corner, `w`×`h`, with the style's roundness `own` (its own, or Your own corners)
fn ws_r(w: f32, h: f32, own: f32, s: f32) -> f32 {
    match WS_ROUND.with(|r| r.get()) {
        Some(f) => w.min(h) / 2.0 * f,
        None => if own >= 1.0 { w.min(h) / 2.0 } else { (w.min(h) / 2.0).min(10.0 * s * own) },
    }
}
/// Bar → Workspaces → Lines between them: a thin line in the gap between two marks
fn ws_divider(pm: &mut PixmapMut, along: bool, at: f32, mid: f32, len: f32, s: f32, col: Color) {
    let t = (1.0 * s).max(1.0);
    if along { Painter::pill(pm, (at - t / 2.0).round(), mid - len / 2.0, t, len, 0.0, col); } else { Painter::pill(pm, mid - len / 2.0, (at - t / 2.0).round(), len, t, 0.0, col); }
}
/// workspace `n`'s label in the kind picked: 1 → A, a, or I (past Z: AA, AB…)
pub fn ws_label(kind: &str, n: u32) -> String {
    let letters = |n: u32, base: u8| { let (mut n, mut out) = (n.max(1), Vec::new()); while n > 0 { n -= 1; out.push((base + (n % 26) as u8) as char); n /= 26; } out.iter().rev().collect::<String>() };
    match kind {
        "letters" => letters(n, b'A'),
        "small" => letters(n, b'a'),
        "roman" if (1..4000).contains(&n) => {
            let mut n = n; let mut out = String::new();
            for (v, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] { while n >= v { out.push_str(r); n -= v; } }
            out
        }
        _ => n.to_string(),
    }
}

/// a mark drawn: `l` long and `t` thick about (cx, cy), in the look it has between empty and busy
#[allow(clippy::too_many_arguments)]
fn ws_draw(p: &mut Painter, pm: &mut PixmapMut, st: &str, m: &WsMark, lit: bool, cx: f32, cy: f32, w: f32, h: f32, sc: f32, s: f32, cols: (Color, Color, Color, Color, Color), small: f32, swing: f32, clear: f32) {
    let (accent, dim, text, high, on_accent) = cols;
    let (la, lb) = (ws_look(st, lit, false, accent, dim, text, high), ws_look(st, lit, true, accent, dim, text, high));
    let fill = alpha(blend(la.fill, lb.fill, m.kb), m.there);
    let edge = (la.edge + (lb.edge - la.edge) * m.kb) * s * sc;
    let (w, h) = (w * sc, h * sc);
    if w < 0.5 || h < 0.5 { return; }
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    if st == "stockings" {
        // (the cuff white on the lit one and a busy one, faint on an empty one)
        // (a light accent: the cuff darker instead, or it was lost in the stocking)
        let light = |c: Color| 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue() > 0.62;
        let cuff = alpha(if lit { if light(accent) { blend(accent, on_accent, 0.55) } else { Color::WHITE } } else { blend(alpha(text, 0.35), alpha(text, 0.8), m.kb) }, m.there);
        stocking(pm, x, y + h * 0.04, w, h * 0.94, swing, fill, cuff, alpha(text, 0.45 * m.there), s);
        return;
    }
    if st == "stars" {
        // (one not lit stays small: the place the lit one is on its way to was big already, a dim
        // star under the bright one)
        let k = if lit { 1.0 } else { (12.0 * s * sc / w.max(h)).min(1.0) };
        star4(pm, cx, cy, w * k, h * k, 0.0, fill);
        return;
    }
    let r = ws_r(w, h, lb.round, s);
    if edge > 0.05 {
        let line = alpha(blend(alpha(text, 0.3), dim, m.kb), m.there);
        // (filled: line and fill in one go, as everywhere; empty: the line alone, the bar inside it)
        if fill.alpha() > 0.003 { Painter::outlined(pm, x, y, w, h, r, fill, edge, line); }
        else { Painter::edge_only(pm, x, y, w, h, r, edge, line); }
    } else if fill.alpha() > 0.003 { Painter::pill(pm, x, y, w, h, r, fill); }
    if lb.num && clear > 0.02 { let ink = if lit { on_accent } else { blend(p.colors.faint, text, m.kb) }; ws_num(p, pm, m, cx, cy, sc, small, alpha(ink, clear)); }
}
/// a workspace's number (or letter, or numeral) on its mark
#[allow(clippy::too_many_arguments)]
fn ws_num(p: &mut Painter, pm: &mut PixmapMut, m: &WsMark, cx: f32, cy: f32, sc: f32, small: f32, ink: Color) {
    if m.there > 0.3 {
        let (kind, font) = WS_LABEL.with(|l| l.borrow().clone());
        let t = ws_label(&kind, m.idx as u32);
        let k = if font.is_empty() { 5 } else { p.font_k(&font, 5) };
        // (a longer label, like VIII, smaller so it still fits its mark)
        let size = small * sc.clamp(0.6, 1.3) * if t.chars().count() > 2 { 0.8 } else { 1.0 };
        let tw = p.width_k(&t, size, k);
        p.text_k(pm, &t, cx - tw / 2.0, cy, size, alpha(ink, m.there), k);
    }
}

const PAD: f32 = 12.0; // Theme.islandPad

// ── the shapes as the shell's Theme has them (Roundness and the style) ──
/// Theme.islandRadius: an island's lower corners when open, a short full bar's (half of it)
fn island_radius() -> f32 { let r = crate::draw::radius(); if crate::draw::look().square { 0.0 } else if let Some(o) = own_round() { o } else { r + r.min(12.0) } }
/// the bar's own roundness (Bar → Its own roundness: bar.radius; under 0 or not there, the theme's)
pub fn own_round() -> Option<f32> { crate::settings::current()["bar"]["radius"].as_f64().filter(|r| *r >= 0.0).map(|r| r as f32) }
/// a short Fill bar's corners away from its edge: half the island's, or the bar's own roundness
fn fill_r() -> f32 { if crate::draw::look().square { 0.0 } else { own_round().unwrap_or_else(|| island_radius() / 2.0) } }
/// Theme.barRound: a floating bar's or the island's corners at height `h`
pub fn bar_round(h: f32) -> f32 { let r = crate::draw::radius(); if crate::draw::look().square { 0.0 } else if let Some(o) = own_round() { (h / 2.0).min(o) } else { (h / 2.0).min(r + 8f32.min(r * 2.0 / 3.0)) } }
/// how far in from each end the bar's far edge is still its round corner, not yet straight (logical):
/// what comes out of it has its own curves on the straight part
pub fn end_round(spec: &Spec) -> f32 {
    let r = match spec.style.as_str() { "frame" => return 0.0, "fill" => if short(spec) { fill_round(spec) } else { 0.0 }, _ => bar_round(spec.height as f32) };
    crate::draw::smooth_corner(r, spec.height as f32, crate::draw::look().smooth).0.ceil()
}
/// the room inside the bar: more as its corners get rounder (Theme.inset(islandRadius, islandPad))
fn pad() -> f32 { crate::draw::inset(island_radius(), PAD) }
/// the island's ears: the concave curve each side joining it to the screen's edge (logical; none in
/// the other styles, square or cut corners)
pub fn ear(spec: &Spec) -> f32 {
    let l = crate::draw::look();
    if spec.style != "island" || l.square || l.chamfer { return 0.0; }
    // (its own roundness: the curve as big as its corners; none on a square bar)
    if let Some(o) = own_round() { return if o < 0.5 { 0.0 } else { o.clamp(4.0, 20.0).min(spec.height as f32 / 2.0) }; }
    (crate::draw::radius() * 5.0 / 3.0).clamp(4.0, 20.0).min(spec.height as f32 / 2.0)
}
/// a Fill bar's corners away from the edge: round when it doesn't reach the screen's sides (logical)
pub fn fill_round(spec: &Spec) -> f32 { if short(spec) { fill_r() } else { 0.0 } }
/// a full-width style that doesn't reach the screen's sides (its lower corners round then)
/// the bar's outline (Bar → Outline): "style" (the style's own, on the styles that have one),
/// "off", "accent", "text" or "subtle", and its width (logical). With Frame, one picked for the
/// frame before this setting (bar.frameOutline) still counts
pub fn outline_pick(b: &serde_json::Value) -> (String, f32) {
    let frame = b["style"].as_str() == Some("frame");
    let o = b["outline"].as_str().filter(|x| !x.is_empty()).or_else(|| if frame { b["frameOutline"].as_str() } else { None }).unwrap_or("style");
    let w = b["outlineWidth"].as_f64().or_else(|| if frame { b["frameOutlineWidth"].as_f64() } else { None }).unwrap_or(2.0).clamp(1.0, 8.0);
    (o.to_string(), w as f32)
}
/// the outline's colour and width (pixels) on a bar: the style's own (1 px) unless one was picked
fn outline_of(p: &Painter, spec: &Spec, s: f32) -> (Color, f32, bool) {
    let (pick, w) = outline_pick(&spec.opts);
    // (Frame: as strong as the frame's line on the other sides, it goes on from it)
    let tint = |c: Color| alpha(c, if spec.style == "frame" { 1.0 } else { spec.opacity.max(0.4) });
    match pick.as_str() {
        "off" => (Color::TRANSPARENT, 0.0, true),
        "accent" => (tint(p.colors.accent), w * s, true),
        "text" => (tint(p.colors.text), w * s, true),
        "subtle" => (tint(p.colors.hair), w * s, true),
        _ => { let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent); (if ow > 0.0 { tint(oc) } else { Color::TRANSPARENT }, s, false) }
    }
}
/// a bar `w` long with its two ears, never longer than its screen: an island as long as the screen
/// asked for its ears' width on top. Its right end was cut off, and coming from another style as
/// wide as the screen no answer came to the size asked for: the bar kept the old style's picture
pub fn whole_width(w: u32, spec: &Spec, screen_w: f64) -> u32 { (w + (2.0 * ear(spec)).round() as u32).min(screen_w.max(1.0) as u32) }
/// the line along the bar's inner edge, for what comes out of it to carry on round itself: its
/// colour and width (logical), None where that bar has none (paint_with: Island and Fill only have
/// one picked, Solid the style's own too, Modular's pills aren't joined to anything)
pub fn edge_line(p: &Painter, spec: &Spec) -> Option<(Color, f32)> {
    let (c, w, picked) = outline_of(p, spec, 1.0);
    let has = match spec.style.as_str() { "modular" => false, "solid" => true, _ => picked };
    (has && w > 0.0 && c.alpha() > 0.003).then_some((c, w))
}
/// a glass bar's bright edge (Liquid glass), for what comes out of the bar to carry on round itself where
/// the bar has no outline: the bar's glass is open there, and its edge stopped at both sides of a
/// notification that had none. Light, not a colour: notify::draw_line lays it as the glass does (GLOW)
pub fn glass_line(p: &Painter, spec: &Spec) -> Option<(Color, f32)> {
    (crate::draw::look().liquid && spec.style != "modular" && bar_fill(&p.colors, spec).alpha() <= 0.995).then_some((Color::WHITE, crate::notify::GLOW_W))
}
/// a line `wpx` wide along the inside of whatever's drawn on the bar's surface so far (its
/// background, any shape), as far as it goes: the edges marked `solid` (top, bottom, left, right)
/// are the screen's own, the shape carries on past them, so no line runs along them. Worked out
/// once for a shape and size
fn outline_ring(pm: &mut PixmapMut, wpx: f32, col: Color, solid: [bool; 4]) {
    use std::cell::RefCell;
    thread_local! { static RING: RefCell<(u64, Vec<f32>)> = const { RefCell::new((0, Vec::new())) }; }
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    if w == 0 || h == 0 || wpx <= 0.0 || col.alpha() <= 0.003 { return; }
    let data = pm.data_mut();
    let amax = data.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0) as f32;
    if amax <= 0.0 { return; }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        (w, h, wpx.to_bits(), solid).hash(&mut hs);
        data.chunks_exact(4).for_each(|p| p[3].hash(&mut hs));
        hs.finish()
    };
    RING.with(|r| {
        let mut r = r.borrow_mut();
        if r.0 != key || r.1.len() != w * h {
            let cov: Vec<f32> = data.chunks_exact(4).map(|p| (p[3] as f32 / amax).min(1.0)).collect();
            let at = |x: i64, y: i64| -> f32 {
                if y < 0 { return if solid[0] { 1.0 } else { 0.0 }; }
                if y >= h as i64 { return if solid[1] { 1.0 } else { 0.0 }; }
                if x < 0 { return if solid[2] { 1.0 } else { 0.0 }; }
                if x >= w as i64 { return if solid[3] { 1.0 } else { 0.0 }; }
                cov[y as usize * w + x as usize]
            };
            // (the shape worn away by the line's width, round: what's left of it is the inside)
            // (a pixel `d` from one outside is d - ½ from the shape's edge, its middle: in the line
            // when that's under the width. Counted from d itself, every line was half a pixel thin:
            // a 1 px one half as bright as the frame's corners, stroked whole, where they met)
            let k = wpx.ceil() as i64 + 1;
            let disk: Vec<(i64, i64, f32)> = (-k..=k).flat_map(|dy| (-k..=k).map(move |dx| (dx, dy))).filter_map(|(dx, dy)| {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                (d > 0.0 && d < wpx + 1.0).then_some((dx, dy, (wpx + 1.0 - d).min(1.0)))
            }).collect();
            let mut ring = vec![0.0f32; w * h];
            for y in 0..h as i64 {
                for x in 0..w as i64 {
                    let c = cov[y as usize * w + x as usize];
                    if c <= 0.0 { continue; }
                    let mut inner = c;
                    for &(dx, dy, wt) in &disk {
                        let v = 1.0 - wt * (1.0 - at(x + dx, y + dy));
                        if v < inner { inner = v; if inner <= 0.0 { break; } }
                    }
                    ring[y as usize * w + x as usize] = (c - inner.max(0.0)).max(0.0);
                }
            }
            *r = (key, ring);
        }
        let cp = col.premultiply();
        let src = [cp.red() * 255.0, cp.green() * 255.0, cp.blue() * 255.0, cp.alpha() * 255.0];
        for (px, &k) in data.chunks_exact_mut(4).zip(r.1.iter()) {
            if k <= 0.0 { continue; }
            let a = src[3] * k / 255.0;
            for c in 0..4 { px[c] = (src[c] * k + px[c] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8; }
        }
    });
}
/// the outline taken off the bar's columns before `x0` and from `x1` on (Frame: the frame's own
/// corners carry it there): the line's rows along the inner edge (`low`: the bar's top edge, it's at
/// the bottom) painted the bar's fill again
fn clear_line_cols(pm: &mut PixmapMut, x0: i32, x1: i32, fill: Color, ew: f32, low: bool) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let rows = (ew.ceil() as i32 + 1).min(h);
    let ys: Vec<i32> = if low { (0..rows).collect() } else { (h - rows..h).collect() };
    let c = fill.premultiply().to_color_u8();
    // (in the order tiny-skia writes the fill: its colours are already the screen's)
    let px = [c.red(), c.green(), c.blue(), c.alpha()];
    let data = pm.data_mut();
    for y in ys {
        for x in (0..x0.clamp(0, w)).chain(x1.clamp(0, w)..w) {
            let k = ((y * w + x) * 4) as usize;
            data[k..k + 4].copy_from_slice(&px);
        }
    }
}
/// Frame: the start of the frame's inside corners where they meet the bar, drawn on the bar (the
/// strips beside it draw the rest of the same curves; the line runs just inside the frame, next to
/// the open middle, on the bar and the strips alike, so it goes on round the corner unbroken)
fn frame_join(pm: &mut PixmapMut, spec: &Spec, s: f32, col: Color, ew: f32) {
    let (fw, fr) = spec.frame_wr();
    let at = match spec.side { 1 => 2, 2 => 3, _ => spec.bottom as u8 };
    let span = if at < 2 { pm.width() as f32 } else { pm.height() as f32 };
    frame_corners(pm, at, 0.0, span, fw, fr, s, col, ew);
}
/// the frame's two inside corners on a piece of it along one edge (`at`: 0 top, 1 bottom, 2 left,
/// 3 right; the bar, or the strip along the far edge), as much of them as is on it: `off` how far
/// along the edge the piece starts, `span` the screen's length along it (pixels)
#[allow(clippy::too_many_arguments)]
pub fn frame_corners(pm: &mut PixmapMut, at: u8, off: f32, span: f32, fw: f32, fr: f32, s: f32, col: Color, ew: f32) {
    if col.alpha() <= 0.003 || ew <= 0.0 { return; }
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (g, r) = (ew / 2.0, fr * s);
    let (a, b) = (fw * s - g - off, span - (fw * s - g) - off);
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    // (each corner: from its end on a side strip to its end along this piece)
    let mut corner = |p: (f32, f32), q: (f32, f32), cp: (f32, f32), cq: (f32, f32)| {
        pb.move_to(p.0, p.1);
        pb.cubic_to(p.0 + cp.0 * k, p.1 + cp.1 * k, q.0 + cq.0 * k, q.1 + cq.1 * k, q.0, q.1);
    };
    match at {
        0 => {
            let y = h - g;
            corner((a, y + r), (a + r, y), (0.0, -1.0), (-1.0, 0.0));
            corner((b, y + r), (b - r, y), (0.0, -1.0), (1.0, 0.0));
        }
        1 => {
            let y = g;
            corner((a, y - r), (a + r, y), (0.0, 1.0), (-1.0, 0.0));
            corner((b, y - r), (b - r, y), (0.0, 1.0), (1.0, 0.0));
        }
        2 => {
            let x = w - g;
            corner((x + r, a), (x, a + r), (-1.0, 0.0), (0.0, -1.0));
            corner((x + r, b), (x, b - r), (-1.0, 0.0), (0.0, 1.0));
        }
        _ => {
            let x = g;
            corner((x - r, a), (x, a + r), (1.0, 0.0), (0.0, -1.0));
            corner((x - r, b), (x, b - r), (1.0, 0.0), (0.0, 1.0));
        }
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: whole_stroke(ew), ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
}
/// a line's width for tiny-skia's stroke: 1 px and under it draws as a "hairline", its own way,
/// half a pixel off a wider line's place (the frame's corners at 1 px: two curves a pixel apart
/// where one piece of the frame met the next). A hair over, drawn as any other line
pub fn whole_stroke(w: f32) -> f32 { if w > 0.0 && w <= 1.0 { 1.0 + 1.0 / 512.0 } else { w } }
fn short(spec: &Spec) -> bool { !(spec.len_mode == "percent" && spec.len >= 0.999) }
/// a box with exactly corner `r` (pixels), whatever Roundness adds elsewhere
fn rbox(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
    crate::draw::capped(r.max(0.0), || Painter::pill(pm, x, y, w, h, w.min(h) / 2.0, col));
}
/// an ear: the corner square at (x, y), `e` across, less the quarter circle that curves the bar's
/// side into the edge (`right` the right one, `up` hanging from the top)
pub fn ear_px(pm: &mut PixmapMut, x: f32, y0: f32, e: f32, right: bool, up: bool, col: Color) {
    ear_oval_px(pm, x, y0, e, e, right, up, col);
}

/// an ear `ew` wide and `eh` tall (a quarter of an oval): a joined piece's foot flattened as it
/// sinks into the frame, its curves as wide as ever and only less tall
pub fn ear_oval_px(pm: &mut PixmapMut, x: f32, y0: f32, ew: f32, eh: f32, right: bool, up: bool, col: Color) {
    if ew < 0.5 || eh < 0.05 { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let cp = col.premultiply().to_color_u8();
    let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
    // (the circle's middle: away from the body, on the far side from the edge)
    let (mx, my) = (if right { x + ew } else { x }, if up { y0 + eh } else { y0 });
    let data = pm.data_mut();
    let small = ew.min(eh);
    for py in (y0.floor() as i32).max(0)..((y0 + eh).ceil() as i32).min(ch) {
        for px in (x.floor() as i32).max(0)..((x + ew).ceil() as i32).min(cw) {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            // (how far outside the oval, in pixels near enough: the circle's own sum when round)
            let d = if ew == eh { ((fx - mx).powi(2) + (fy - my).powi(2)).sqrt() - ew } else { ((((fx - mx) / ew).powi(2) + ((fy - my) / eh).powi(2)).sqrt() - 1.0) * small };
            let cov = (d + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 { continue; }
            let k = ((py * cw + px) * 4) as usize;
            let a = (src[3] as f32 * cov) as u32;
            for c in 0..4 { data[k + c] = ((src[c] as f32 * cov) as u32 + data[k + c] as u32 * (255 - a) / 255).min(255) as u8; }
        }
    }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a level as a ring about (cx, cy): its track all the way round, `frac` of it from the top,
/// clockwise, round at its ends (the sound's and the microphone's ring, #100)
#[allow(clippy::too_many_arguments)]
fn level_ring(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, frac: f32, col: Color, track: Color) {
    use tiny_skia::{Paint, PathBuilder, Stroke, Transform};
    use std::f32::consts::PI;
    let mut stroke = |a0: f32, a1: f32, col: Color| {
        let mut pb = PathBuilder::new();
        let n = ((a1 - a0).abs() / 0.05).ceil().max(2.0) as usize;
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let (px, py) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default(); paint.set_color(col); paint.anti_alias = true;
            pm.stroke_path(&path, &paint, &Stroke { width: w, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    };
    stroke(0.0, 2.0 * PI, track);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.002 { stroke(-PI / 2.0, -PI / 2.0 + 2.0 * PI * f, col); }
}

/// one module at x (its left end), drawn when `pm` is given; its width. `hits` gets its range
#[allow(clippy::too_many_arguments)]
fn module(p: &mut Painter, mut pm: Option<&mut PixmapMut>, name: &str, x: f32, mid: f32, s: f32, mh: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    // (a second or third of a kind, "power#2": drawn as its kind)
    let id = name;
    let name = crate::barpage::kind_of(name);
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
            let all = [("cpu", "memory", format!("{}%", d.cpu)), ("mem", "data_usage", format!("{}%", d.mem)), ("temp", "thermostat", crate::stats::temp_text(d.temp, "°")), ("gpu", "videogame_asset", format!("{}%", d.gpu)),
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
        // (#91: its signal in four steps; the network's name and the speeds beside it when asked)
        "network" => {
            let ic = net_icon(d);
            let name = if !spec.on("net.name", false) { String::new() } else if d.net == "wifi" { d.link.ssid.clone() } else if d.net == "lan" { crate::i18n::tr("Ethernet").into() } else { String::new() };
            let speed = d.link.speed.filter(|_| spec.on("net.speed", false) && d.net != "signal_disconnected");
            if name.is_empty() && speed.is_none() { return glyph(p, pm, ic, true, text, Hit::Net, hits); }
            let mut w = 7.0 * s + 18.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, text, 6); }
            if !name.is_empty() {
                crate::i18n::as_it_is(|| { let t = p.fit(&name, small, 0, 140.0 * s); if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x + w + 6.0 * s, mid, small, text, false); } w += 6.0 * s + p.width(&t, small); });
            }
            if let Some((down, up)) = speed {
                // (as wide whatever the number: nothing beside it moves)
                let room = p.width("888 KB", small).ceil();
                for (ic, v) in [("arrow_downward", down), ("arrow_upward", up)] {
                    let t = short_rate(v);
                    if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon(ic).to_string(), x + w + 6.0 * s, mid, 12.0 * s, dim, true); p.text(pm, &t, x + w + 20.0 * s, mid, small, text, false); }
                    w += 20.0 * s + room;
                }
            }
            w += 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Net));
            w
        }
        // (its look: Bar → Power button; the symbol in red unless another is picked)
        "power" => {
            // (each one its own: "power#2" reads bar.powerLook2 and the rest, the first one's when unset)
            let v = crate::settings::current();
            let copy = crate::barpage::copy_of(id);
            let pv = |f: &str| crate::barpage::power_val(&v, f, copy).clone();
            let look = pv("powerLook");
            let look = look.as_str().unwrap_or("power");
            // (its size, when one was picked; never taller than the bar)
            let size = pv("powerSize").as_f64().map(|z| (z as f32).clamp(12.0, 32.0).min(spec.height as f32 - 6.0));
            if look == "power" && size.is_none_or(|z| z == 20.0) && pv("powerColour").as_str().unwrap_or("red") == "red" { glyph(p, pm, "power_settings_new", false, danger, Hit::Power, hits) } else {
                let z = size.unwrap_or(if look == "power" { 20.0 } else { 19.0 });
                let w = (z + 12.0).max(32.0) * s;
                if let Some(pm) = pm { let (col, own) = crate::pages::power_colour(p, &v, copy); crate::pages::power_mark(p, pm, look, x + w / 2.0, mid, z * s, col, own); }
                hits.push((x / s, (x + w) / s, Hit::Power));
                w
            }
        }
        "search" | "cc" => glyph(p, pm, if name == "cc" { "tune" } else { "search" }, false, text, if name == "cc" { Hit::Power } else { Hit::Start }, hits),
        "nightlight" => glyph(p, pm, "nightlight", d.night, if d.night { accent } else { text }, Hit::Night, hits),
        "awake" => glyph(p, pm, "coffee", d.awake, if d.awake { accent } else { text }, Hit::Awake, hits),
        "osk" => glyph(p, pm, "keyboard_hide", d.osk, if d.osk { accent } else { text }, Hit::Osk, hits),
        // (the converter and the downloader, each in a menu of its own (#86))
        "convert" => glyph(p, pm, "swap_horiz", false, text, Hit::Convert, hits),
        "download" => glyph(p, pm, "download", false, text, Hit::Download, hits),
        "shuffle" => glyph(p, pm, "shuffle", false, text, Hit::Shuffle, hits),
        // (the bongo cat: taps along with your keys, cat.rs. In Settings' preview it sits still, a paw down)
        "bongocat" => {
            let w = crate::cat::module(p, pm, x, mid, s, mh, d.bar_id == usize::MAX);
            hits.push((x / s, (x + w) / s, Hit::Cat));
            w
        }
        // (the system's logo: a click shows what this computer is (#98))
        "about" => {
            let w = 32.0 * s;
            if let Some(pm) = pm.as_deref_mut() {
                let g = crate::desk::distro_auto().to_string();
                let gw = p.width_k(&g, 18.0 * s, 4);
                p.text_k(pm, &g, x + (w - gw) / 2.0, mid, 18.0 * s, text, 4);
            }
            hits.push((x / s, (x + w) / s, Hit::About));
            w
        }
        // (Desktop mode's taskbar ends in it, as Windows' does: the desktop shown, the windows back)
        "showdesk" => {
            let w = 14.0 * s;
            if let Some(pm) = pm.as_deref_mut() { Painter::pill(pm, (x + w / 2.0 - 1.5 * s).round(), (mid - 8.0 * s).round(), 3.0 * s, 16.0 * s, 1.5 * s, dim); }
            hits.push((x / s, (x + w) / s, Hit::ShowDesk));
            w
        }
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
            // (its own: it opens the Network page on its Bluetooth tab, not on Wi-Fi)
            hits.push((x / s, (x + w) / s, Hit::Bt));
            w
        }
        // (Monolith's updates: the arrow up, in the accent with a dot when a newer one is out; a click
        // opens Settings → Updates & about. Not the tray-with-an-arrow icon: at the bar's size it
        // read as a missing letter's box)
        "updates" => {
            let waiting = crate::updates::WAITING.load(std::sync::atomic::Ordering::Relaxed);
            let w = glyph(p, pm.as_deref_mut(), "upgrade", false, if waiting { accent } else { text }, Hit::Updates, hits);
            if waiting { if let Some(pm) = pm.as_deref_mut() { Painter::pill(pm, x + 22.0 * s, mid - 9.0 * s, 5.0 * s, 5.0 * s, 2.5 * s, accent); } }
            w
        }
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
        "sound" | "mic" => {
            let is_mic = name == "mic";
            let (v, muted) = if is_mic { d.mic } else { d.volume }.unwrap_or((0.0, true));
            let ic = if is_mic { if muted { "mic_off" } else { "mic" } } else if muted || v == 0.0 { "volume_off" } else if v < 0.4 { "volume_down" } else { "volume_up" };
            // (its number: shown unless switched off, with a % after it when asked. Its ring
            // (#100): the level round the icon, in the accent; the microphone's is on from the start)
            let (shown, sign, ring) = if is_mic { (spec.on("mic.number", false), if spec.on("mic.sign", false) { "%" } else { "" }, spec.on("mic.ring", true)) }
                else { (spec.opt("soundPercent").as_bool() != Some(false), if spec.on("sound.sign", false) { "%" } else { "" }, spec.on("sound.ring", false)) };
            let t = format!("{}{sign}", (v * 100.0).round());
            // (the ring as big as the module's height lets it be, 24 at most; the icon smaller, inside it)
            let rd = if ring { (mh - 4.0 * s).min(24.0 * s).max(16.0 * s) } else { 18.0 * s };
            if let Some(pm) = pm.as_deref_mut() {
                if ring {
                    let cx = x + 7.0 * s + rd / 2.0;
                    level_ring(pm, cx, mid, rd / 2.0 - 1.25 * s, 2.0 * s, if muted { 0.0 } else { v }, accent, alpha(text, 0.2));
                    let px = (rd * 0.58).round();
                    p.text_k(pm, &icon(ic).to_string(), cx - px / 2.0, mid, px, if muted { dim } else { text }, 6);
                } else { p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, if muted { dim } else { text }, 6); }
                if shown { p.text(pm, &t, x + 7.0 * s + rd + 6.0 * s, mid, small, text, false); }
            }
            let w = 7.0 * s + rd + if shown { 6.0 * s + p.width(&format!("100{sign}"), small).max(p.width(&t, small)).ceil() } else { 0.0 } + 7.0 * s;
            hits.push((x / s, (x + w) / s, if is_mic { Hit::Mic } else { Hit::Sound }));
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
            // (as wide as the widest it's been this minute: the digits aren't all as wide, and the
            // seconds changing it each second made the island glide to its new width each second,
            // half a second of frames, the bar and the dock drawn 16 times a second at rest (#43))
            let w = {
                thread_local! { static WIDEST: std::cell::RefCell<std::collections::HashMap<usize, (String, f32)>> = std::cell::RefCell::new(std::collections::HashMap::new()); }
                let key = format!("{} {} {} {} {s} {:?}", d.hms.0, d.hms.1, d.date.0, d.date.1, spec.opts);
                WIDEST.with(|m| {
                    let mut m = m.borrow_mut();
                    let e = m.entry(d.bar_id).or_insert_with(|| (key.clone(), w));
                    if e.0 != key { *e = (key, w); } else { e.1 = e.1.max(w); }
                    e.1
                })
            };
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
            ws_label_set(spec);
            let lines = spec.on("ws.dividers", false);
            // (lines between them: room either side of each line)
            let gap = { let g = spec.num("ws.gap", -1.0); if g >= 0.0 { g } else if numbered { 3.0 } else { 5.0 } }.max(if lines { 11.0 } else { 0.0 }) * s;
            let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
            let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
            // (each mark's place along the bar as it is now: one opening or closing takes the room
            // it has so far, and the space after it with it)
            let anim = spec.word("ws.anim", "worm");
            let marks = ws_marks(&st, &list, d, &anim);
            if st == "stockings" { ws_swing_note(d, &list, &anim); }
            let mut slots: Vec<f32> = Vec::with_capacity(marks.len());
            let mut cx = x + 7.0 * s;
            for m in &marks { slots.push(cx); cx += m.along * s + gap * m.there; }
            if !marks.is_empty() { cx -= gap; }
            // (where the lit mark is going: its place and width)
            let lit_at: Option<(f32, f32, u64)> = marks.iter().zip(&slots).find(|(m, _)| m.active && !m.gone).map(|(m, at)| (*at, m.along * s, m.id));
            // (stockings don't slide a light along: the lit one swings on its hook instead)
            // (kept from the switcher's own left edge, not the bar's: a pass that only measures runs
            // at another x, and the mark set off from there, left of the first workspace)
            let moving = (anim != "none" && st != "stockings" && crate::draw::animations_on()).then(|| lit_at).flatten().and_then(|(lx, lw, id)| WS_MOVE.with(|w| {
                let lx = lx - x;
                let mut w = w.borrow_mut();
                let e = w.entry(d.bar_id).or_insert(((lx, lw), (lx, lw), std::time::Instant::now() - std::time::Duration::from_secs(5), 0.0, id, (lx, lw), id));
                if e.4 != id {
                    // (another one lit: from where the mark is now to there. Part way, that's where it was
                    // last drawn: it was reckoned as if it went evenly, and jumped when you went on quickly)
                    let from = if e.2.elapsed().as_secs_f32() * 1000.0 < e.3 { e.5 } else { e.1 };
                    // (whose number it still carries: the one before's, till that has faded)
                    let had = if e.2.elapsed().as_secs_f32() * 1000.0 < e.3 * WS_SWAP { e.6 } else { e.4 };
                    let ms = crate::draw::ms(match anim.as_str() { "bouncy" => 520.0, "hop" => 360.0, "fade" => 260.0, "grow" => 300.0, _ => 360.0 }) * 1000.0;
                    *e = (from, (lx, lw), std::time::Instant::now(), ms, id, from, had);
                }
                // (the same one lit but the marks moved, a workspace added or gone: its place kept up)
                else if (e.1 .0 - lx).abs() > 0.5 || (e.1 .1 - lw).abs() > 0.5 { e.1 = (lx, lw); }
                let k = (e.2.elapsed().as_secs_f32() * 1000.0 / e.3.max(1.0)).min(1.0);
                (k < 1.0).then_some((e.0, e.1, k, e.6))
            }));
            // (one that goes over to its new place: where it is now: its left side, its width, how
            // tall, how far up)
            let gliding: Option<(f32, f32, f32, f32)> = moving.filter(|_| st != "stars" && matches!(anim.as_str(), "worm" | "slide" | "bouncy" | "hop")).map(|((fx, fw), (tx, tw), k, _)| {
                let lh = ws_look(&st, true, true, accent, dim, text, high).across * s;
                let e = crate::draw::curve(WS_GLIDE, k);
                let bounce = { let c = 1.70158 * 1.3; 1.0 + (c + 1.0) * (k - 1.0).powi(3) + c * (k - 1.0).powi(2) };
                let t = if anim == "bouncy" { bounce } else { e };
                let (l, rest) = (x + fx + (tx - fx) * t, fw + (tw - fw) * t);
                let arc = (e * std::f32::consts::PI).sin();
                match anim.as_str() {
                    // (a worm: longer on its way, by half a mark at most. It reached all the way
                    // from the old place to the new: a slab over four workspaces, their numbers in it)
                    "worm" => {
                        let more = ((tx - fx).abs() * 0.3).min(lh.max(rest) * 0.55) * arc;
                        // (a mark taller than it's wide, Lines: thinner the further it's stretched)
                        let thin = lh.min(fw.min(tw).max(lh * 0.3));
                        (l - more / 2.0, rest + more, (lh - more * if rest < lh * 0.6 { 1.0 } else { 0.12 }).clamp(thin, lh), 0.0)
                    }
                    "hop" => (l, rest, lh, (k * std::f32::consts::PI).sin() * lh * 0.55),
                    _ => (l, rest, lh, 0.0),
                }
            });
            let cols = (accent, dim, text, high, on_accent);
            if let (true, Some(pm)) = (lines, pm.as_deref_mut()) {
                // (in the middle of each gap, as much there as the mark after it)
                for k in 1..marks.len() {
                    let (a, b) = (&marks[k - 1], &marks[k]);
                    let end = slots[k - 1] + a.along * s;
                    let there = a.there.min(b.there);
                    if there > 0.02 { ws_divider(pm, true, (end + slots[k]) / 2.0, mid, mh * 0.5, s, alpha(text, 0.25 * there)); }
                }
            }
            for (m, at) in marks.iter().zip(&slots) {
                let lw = m.along * s;
                let over = !m.gone && d.hover.is_some_and(|hx| hx * s >= at - 4.0 * s && hx * s <= at + lw + 4.0 * s);
                let sc = ws_scale(d, &anim, m, over);
                // (the lit one drawn by the switch's animation while it's on its way, below)
                if let Some(pm) = pm.as_deref_mut() { 
                    // (the numbers beside the mark going over them fade as it comes, and are never cut in half by it)
                    let clear = gliding.map_or(1.0, |(l, w, _, _)| { let c = at + lw / 2.0; (((l - c).max(c - l - w) - 5.0 * s) / (7.0 * s)).clamp(0.0, 1.0) });
                    ws_draw(p, pm, &st, m, m.active && moving.is_none(), at + lw / 2.0, mid, lw, m.across * s, sc, s, cols, small, ws_swing(d, &anim, m.id), clear);
                }
                if !m.gone { hits.push(((at - 4.0 * s) / s, (at + lw + 4.0 * s) / s, Hit::Workspace(m.id))); }
            }
            // the switch on its way: the lit mark from the one before to this one, as picked
            if let (Some(((fx, fw), (tx, tw), k, had)), Some(pm)) = (moving, pm.as_deref_mut()) {
                WS_PART.with(|c| c.set(true));
                ws_step(d.bar_id, k);
                let (fx, tx) = (fx + x, tx + x);
                let lit = ws_look(&st, true, true, accent, dim, text, high);
                let lh = lit.across * s;
                // (off gently and in gently: at full speed from its first picture it seemed to jump)
                let ease = |t: f32| crate::draw::curve(WS_GLIDE, t);
                let e = ease(k);
                let r = |w: f32| ws_r(w, lh, lit.round, s);
                // (where the lit mark is drawn, how much of it is there, and the numbers under it)
                let mut on: Vec<([f32; 4], f32)> = Vec::new();
                let mut shown = (fx + (tx - fx) * e, fw + (tw - fw) * e);
                if st == "stars" { star_moving(pm, &anim, (fx, fw), (tx, tw), mid, lh, k, lit.fill); }
                else if let Some((l, w, th, up)) = gliding {
                    Painter::pill(pm, l, mid - th / 2.0 - up, w, th, r(w).min(th / 2.0), lit.fill);
                    shown = (l, w);
                    // (one number in its middle, whole: the one it left, then the one it's going to)
                    if lit.num {
                        let out = 1.0 - (k / WS_SWAP).min(1.0);
                        let come = ((k - WS_SWAP) / WS_SWAP).clamp(0.0, 1.0);
                        for (m, a) in marks.iter().filter_map(|m| if m.active && !m.gone { Some((m, come)) } else if m.id == had { Some((m, out)) } else { None }) {
                            if a > 0.02 { ws_num(p, pm, m, l + w / 2.0, mid - up, ws_scale(d, &anim, m, false), small, alpha(on_accent, a)); }
                        }
                    }
                }
                else { match anim.as_str() {
                    // the old one fading out as the new one fades in
                    "fade" => {
                        let mut a = lit.fill; a.set_alpha(a.alpha() * (1.0 - e));
                        let mut b = lit.fill; b.set_alpha(b.alpha() * e);
                        Painter::pill(pm, fx, mid - lh / 2.0, fw, lh, r(fw), a);
                        Painter::pill(pm, tx, mid - lh / 2.0, tw, lh, r(tw), b);
                        on.push(([fx, mid - lh / 2.0, fw, lh], 1.0 - e));
                        on.push(([tx, mid - lh / 2.0, tw, lh], e));
                    }
                    // the new one growing from its middle
                    _ => {
                        let (ww, hh) = (tw * e, lh * (0.4 + 0.6 * e));
                        Painter::pill(pm, tx + (tw - ww) / 2.0, mid - hh / 2.0, ww.max(1.0), hh, r(ww).min(hh / 2.0), lit.fill);
                        on.push(([tx + (tw - ww) / 2.0, mid - hh / 2.0, ww.max(1.0), hh], 1.0));
                    }
                } }
                // (one that fades or grows where it is: the numbers under it in its own ink, as far as it covers them)
                if lit.num {
                    for ([bx, by, bw, bh], a) in on {
                        let (x0, y0) = (bx.floor(), by.floor());
                        let Some(mut part) = tiny_skia::Pixmap::new((bx + bw - x0).round().max(1.0) as u32, (by + bh - y0).round().max(1.0) as u32) else { continue };
                        for (m, at) in marks.iter().zip(&slots) {
                            let lw = m.along * s;
                            if at + lw < bx || *at > bx + bw { continue; }
                            let over = !m.gone && d.hover.is_some_and(|hx| hx * s >= at - 4.0 * s && hx * s <= at + lw + 4.0 * s);
                            ws_num(p, &mut part.as_mut(), m, at + lw / 2.0 - x0, mid - y0, ws_scale(d, &anim, m, over), small, alpha(on_accent, a));
                        }
                        crate::draw::blit_over(pm, &part, x0 as i32, y0 as i32, None);
                    }
                }
                WS_MOVE.with(|w| if let Some(e) = w.borrow_mut().get_mut(&d.bar_id) { e.5 = (shown.0 - x, shown.1); });
            }
            cx + 7.0 * s - x
        }
        "title" => {
            // (Bar → Window title: its icon, the title, the app's name or both, and how long)
            if d.title.is_empty() { return 0.0; }
            let what = spec.word("title.text", "title");
            let full = match what.as_str() { "app" => d.app.0.clone(), "both" => format!("{}  ·  {}", d.app.0, d.title), _ => d.title.clone() };
            let max = spec.num("title.maxWidth", 220.0) * s;
            // (in one pass: letter by letter, a page's title of thousands stopped the shell for a while)
            let t = p.fit(&full, small, 0, max);
            let mut cx = x + 9.0 * s;
            match spec.word("title.icon", "generic").as_str() {
                "none" => {}
                "app" => {
                    if let Some(pm) = pm.as_deref_mut() {
                        if let Some(ic) = crate::dock::icon_by_id(&d.app.1, (16.0 * s) as u32) { crate::draw::blit_over(pm, &ic, cx.round() as i32, (mid - 8.0 * s).round() as i32, None); }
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
            // (#62: the player followed: its cover (round or not), the title, the artist, both or
            // nothing (two lines when the bar is tall enough), a thin line of how far in, then
            // back, play/pause, next. A click on the cover or the song opens its player card)
            let Some(pl) = &d.pl else { return 0.0 };
            // (Bar → Now playing → Look: Segments or Record in place of today's)
            let look = media_look(spec);
            if look != "classic" { return media_other(p, pm, look, x, mid, s, mh, spec, d, pl, hits); }
            let what = spec.word("media.text", "title");
            let two = what == "both" && mh / s >= 24.0 && !pl.artist.is_empty();
            // (no more than the bar has room for, #62)
            let max = spec.num("media.maxWidth", 200.0).min(PL_CAP.with(|c| c.get())) * s;
            let fit = |p: &mut Painter, t: &str, px: f32| p.fit(t, px, 0, max);
            let title = if pl.title.is_empty() { "Nothing playing".to_string() } else { pl.title.clone() };
            let artist = if pl.there { pl.artist.clone() } else { "Not playing".to_string() };
            // (squeezed past a few letters: no text at all)
            let lines: Vec<(String, f32, Color)> = match if max < 24.0 * s { "none" } else { what.as_str() } {
                "none" => Vec::new(),
                _ if two || !pl.there => vec![(fit(p, &title, small), small, text), (fit(p, &artist, small * 0.88), small * 0.88, dim)],
                "artist" if !artist.is_empty() => vec![(fit(p, &artist, small), small, text)],
                "both" if !artist.is_empty() => vec![(fit(p, &format!("{title}  ·  {artist}"), small), small, text)],
                _ => vec![(fit(p, &title, small), small, text)],
            };
            let tw = lines.iter().map(|l| p.width(&l.0, l.1)).fold(0.0f32, f32::max) / s;
            pl_used(tw);
            let (c, _, btn) = play_parts(mh / s, tw, pl.there);
            let (c, btn) = (c * s, btn * s);
            let mut cx = x + 6.0 * s;
            if let Some(pm) = pm.as_deref_mut() {
                let r = if spec.on("media.round", true) { c / 2.0 } else { (c * 0.24).min(6.0 * s) };
                Painter::pill(pm, cx, mid - c / 2.0, c, c, r, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
                let drawn = pl.there && spec.on("media.art", true) && PL_ART.with(|a| a.borrow().as_ref().map(|art| cover_at(pm, art, cx, mid - c / 2.0, c, r)).is_some());
                if !drawn { p.text_k(pm, &icon("music_note").to_string(), cx + c / 2.0 - 7.0 * s, mid, 14.0 * s, dim, 6); }
            }
            cx += c;
            if tw > 0.0 {
                cx += 8.0 * s;
                if let Some(pm) = pm.as_deref_mut() {
                    let n = lines.len() as f32;
                    for (k, (t, px, col)) in lines.iter().enumerate() {
                        let at = mid + (k as f32 - (n - 1.0) / 2.0) * small * 1.15;
                        p.text(pm, t, cx, at, *px, *col, false);
                    }
                    // (how far in: a thin line along the foot of the cover)
                    if let Some(f) = pl.frac.filter(|_| pl.there) {
                        let f = f + crate::songline::ahead(crate::songline::Of::Dock);
                        let lh = (1.5 * s).max(1.0);
                        let ly = mid + c / 2.0 - lh;
                        Painter::pill(pm, cx, ly, tw * s, lh, lh / 2.0, alpha(dim, 0.3));
                        Painter::pill(pm, cx, ly, (tw * s * f.clamp(0.0, 1.0)).max(lh), lh, lh / 2.0, accent);
                    }
                }
                cx += tw * s;
            }
            hits.push((x / s, cx / s, Hit::Media));
            if btn > 0.0 {
                cx += 6.0 * s;
                for k in 0..3u8 {
                    if let Some(pm) = pm.as_deref_mut() {
                        let name = match k { 0 => "skip_previous", 2 => "skip_next", _ if pl.playing => "pause", _ => "play_arrow" };
                        if k == 1 {
                            let dd = btn * 0.9;
                            Painter::pill(pm, cx + (btn - dd) / 2.0, mid - dd / 2.0, dd, dd, dd / 2.0, accent);
                            crate::cc::glyph_f(p, pm, name, (cx + btn / 2.0) / s, mid / s, (dd / s * 0.6).clamp(12.0, 20.0), p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
                        } else {
                            crate::cc::glyph_f(p, pm, name, (cx + btn / 2.0) / s, mid / s, (btn / s * 0.55).clamp(12.0, 18.0), text, s, true);
                        }
                    }
                    hits.push((cx / s, (cx + btn) / s, Hit::Player(k)));
                    cx += btn;
                }
            }
            cx += 6.0 * s;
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
                let pick = |w: &str| match w {
                    "text" => Some(text), "white" => Some(Color::WHITE), "black" => Some(Color::BLACK),
                    "primary" => Some(p.colors.m("primary", (160, 160, 160), 1.0)),
                    "secondary" => Some(p.colors.m("secondary", (160, 160, 160), 1.0)), "tertiary" => Some(p.colors.m("tertiary", (160, 160, 160), 1.0)),
                    "accent" => Some(accent),
                    // (one picked: its code, in the buffers' order)
                    t if t.starts_with('#') => crate::cpick::parse(t).and_then(|(r, g, b, _)| Color::from_rgba(b, g, r, 1.0)),
                    _ => None,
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
                let (rest, anchor, scale) = (spec.num("vis.rest", 2.0), spec.word("vis.anchor", "bottom"), spec.num("vis.scale", 1.0));
                let (x0, m0) = (x / s + 9.0, mid / s);
                let draw = move |pm: &mut PixmapMut, levels: &[f32]| {
                    let vals: Vec<f32> = crate::cava::resample(levels, n).iter().map(|v| (v * scale).min(1.0)).collect();
                    // (silent: the resting bars a little dimmer, by the last bit of the way down)
                    let col = alpha(col, 0.55 + 0.45 * (vals.iter().fold(0.0f32, |a, v| a.max(*v)) / 0.1).min(1.0));
                    crate::desk::bars_look(pm, x0, m0, vw, vh, &vals, gap, rest, col, s, anchor.as_str(), &opts);
                };
                // (a bar drawn apart: noted, drawn over it with each new set of levels in its box alone)
                if crate::digitfade::recording() { crate::digitfade::note_vis(std::rc::Rc::new(draw), (x + 9.0 * s - 3.0 * s, mid - (vh / 2.0 + 5.0) * s, x + (9.0 + vw + 3.0) * s, mid + (vh / 2.0 + 5.0) * s)); }
                else { draw(pm, levels); }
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
                        Painter::edge_only(pm, cx, mid - ch / 2.0, cw, ch, 4.0 * s, 1.6 * s, alpha(tone, 0.85));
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
                                // (the bar's colour solid: at its opacity, a few per cent under Liquid Glass, the number was gone)
                                p.text_k(&mut layer.as_mut(), &pct, tx, mid, px, { let mut f = frame; f.set_alpha(1.0); f }, 3);
                                crate::draw::blit_clip(pm, &layer, cx + 2.5 * s, mid - ch / 2.0 + 2.5 * s, fw, ch - 5.0 * s);
                            }
                        } else if charging { p.text_k(pm, &icon("bolt").to_string(), cx + cw / 2.0 - 6.0 * s, mid, 12.0 * s, { let mut f = frame; f.set_alpha(1.0); f }, 6); }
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
            let w = if spec.desk { cell_of(spec) + 4.0 } else { 42.0 } * s;
            if let Some(pm) = pm.as_deref_mut() { start_mark(p, pm, d, x + w / 2.0, mid, s); }
            hits.push((x / s, (x + w) / s, Hit::Start));
            w
        }
        "taskbar" => apps(p, pm.as_deref_mut(), spec, d, x, mid, s, false, hits),
        _ => 0.0,
    };
    w
}

/// the Now playing module as Segments or Record (Bar → Now playing → Look), along a top or bottom
/// bar. What moves by itself (the song's line as a wave, the disc turning and sliding) is drawn
/// apart, as the bar's visualiser is: over the kept picture, in its own box alone
#[allow(clippy::too_many_arguments)]
fn media_other(p: &mut Painter, mut pm: Option<&mut PixmapMut>, look: &str, x: f32, mid: f32, s: f32, mh: f32, spec: &Spec, d: &Data, pl: &Play, hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let on = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let square = crate::draw::look().square;
    let seg = look == "segments";
    let c = (mh / s).clamp(16.0, 34.0);
    let u = c / 34.0;
    // (the title a little bigger than the bar's small text, as drawn; never smaller than it)
    let (tpx, small) = ((13.0 * u).max(11.0) * s, 11.0 * s);
    let what = spec.word("media.text", "title");
    let two = what == "both" && c >= 30.0 && !pl.artist.is_empty();
    let max = spec.num("media.maxWidth", 200.0).min(PL_CAP.with(|c| c.get())) * s;
    let fit = |p: &mut Painter, t: &str, px: f32| p.fit(t, px, 0, max);
    let title = if pl.title.is_empty() { "Nothing playing".to_string() } else { pl.title.clone() };
    let artist = if pl.there { pl.artist.clone() } else { "Not playing".to_string() };
    let lines: Vec<(String, f32, Color)> = match if max < 24.0 * s { "none" } else { what.as_str() } {
        "none" => Vec::new(),
        _ if two || (!pl.there && c >= 30.0) => vec![(fit(p, &title, small), small, text), (fit(p, &artist, small * 0.88), small * 0.88, dim)],
        "artist" if !artist.is_empty() && pl.there => vec![(fit(p, &artist, tpx), tpx, text)],
        "both" if !artist.is_empty() && pl.there => vec![(fit(p, &format!("{title}  ·  {artist}"), tpx), tpx, text)],
        _ => vec![(fit(p, &title, tpx), tpx, text)],
    };
    let tw = lines.iter().map(|l| p.width(&l.0, l.1)).fold(0.0f32, f32::max) / s;
    pl_used(tw);
    let frac = pl.frac.filter(|_| pl.there && tw > 0.0);
    let hov = |a: f32, b: f32| d.bar_id != usize::MAX && d.hover.is_some_and(|hx| hx >= a / s && hx <= b / s);
    // (a piece's own shade on the bar: the ink, faint; it follows the bar, solid or see-through)
    let tile = |over: bool| alpha(text, if over { 0.15 } else { 0.08 });
    // the text and the song's line under it; `tx`: where they start (px)
    let words = |p: &mut Painter, pm: &mut PixmapMut, tx: f32| {
        let one = lines.len() == 1 && frac.is_some();
        let n = lines.len() as f32;
        for (k, (t, px, col)) in lines.iter().enumerate() {
            let at = if one { mid - 3.5 * u * s } else { mid + (k as f32 - (n - 1.0) / 2.0) * small * 1.15 - if frac.is_some() { 1.5 * u * s } else { 0.0 } };
            p.text(pm, t, tx, at, *px, *col, false);
        }
        if let Some(f) = frac {
            // (one line: 2 under it, as drawn; two: along the foot, a smaller wave)
            let (ly, amp) = if one { (mid / s + 8.5 * u, 2.2 * u) } else { (mid / s + c / 2.0 - 3.0 * u, 1.2 * u) };
            let (lx, track) = (tx / s, alpha(dim, 0.35));
            let draw = move |pm: &mut PixmapMut, _: &[f32]| crate::songline::thin(pm, crate::songline::Of::Dock, lx, ly, tw, f + crate::songline::ahead(crate::songline::Of::Dock), 1.5, amp, 12.0, 2.4 * u.max(0.8), s, accent, track);
            if crate::digitfade::recording() { crate::digitfade::note_vis(std::rc::Rc::new(draw), (tx - 2.0 * s, (ly - amp - 3.5) * s, tx + (tw + 2.0) * s, (ly + amp + 3.5) * s)); } else { draw(pm, &[]); }
        }
    };
    let glyph_name = |k: u8| match k { 0 => "skip_previous", 2 => "skip_next", _ if pl.playing => "pause", _ => "play_arrow" };
    if seg {
        let (_, [end, pad, cover, gap, after, side, play, between]) = seg_parts(mh / s);
        let (ro, ri) = if square { (0.0, 0.0) } else { (c / 2.0 * s, 5.0 * u * s) };
        let mut cx = x + end * s;
        let song_w = (pad + cover + if tw > 0.0 { gap + tw + after } else { pad }) * s;
        let (top, hh) = (mid - c / 2.0 * s, c * s);
        if let Some(pm) = pm.as_deref_mut() {
            // (alone, with no buttons after it: round at both ends)
            crate::wsegs::seg(pm, cx, top, song_w, hh, if pl.there { [ro, ri, ri, ro] } else { [ro; 4] }, tile(hov(cx, cx + song_w)));
            let (cs, cxx) = (cover * s, cx + pad * s);
            let r = if square { 0.0 } else if spec.on("media.round", true) { cs / 2.0 } else { (cs * 0.24).min(6.0 * s) };
            let drawn = pl.there && spec.on("media.art", true) && PL_ART.with(|a| a.borrow().as_ref().map(|art| cover_at(pm, art, cxx, mid - cs / 2.0, cs, r)).is_some());
            if !drawn {
                crate::draw::exact(|| Painter::pill_plain(pm, cxx, mid - cs / 2.0, cs, cs, r, alpha(text, 0.1)));
                p.text_k(pm, &icon("music_note").to_string(), cxx + cs / 2.0 - 7.0 * s, mid, 14.0 * s, dim, 6);
            }
            if tw > 0.0 { words(p, pm, cx + (pad + cover + gap) * s); }
        }
        hits.push((cx / s, (cx + song_w) / s, Hit::Media));
        cx += song_w;
        if pl.there {
            for k in 0..3u8 {
                cx += between * s;
                let bw = if k == 1 { play } else { side } * s;
                if let Some(pm) = pm.as_deref_mut() {
                    let over = hov(cx, cx + bw);
                    let fill = if k == 1 { if over { crate::draw::lerp(accent, on, 0.12) } else { accent } } else { tile(over) };
                    crate::wsegs::seg(pm, cx, top, bw, hh, if k == 2 { [ri, ro, ro, ri] } else { [ri; 4] }, fill);
                    crate::cc::glyph_f(p, pm, glyph_name(k), (cx + bw / 2.0) / s, mid / s, (if k == 1 { 18.0 } else { 17.0 } * u).max(12.0), if k == 1 { on } else { text }, s, true);
                }
                hits.push((cx / s, (cx + bw) / s, Hit::Player(k)));
                cx += bw;
            }
        }
        return cx + end * s - x;
    }
    // Record: the cover as a sleeve, the disc out of its right side while the song plays
    let (_, [end, sleeve, out, disc, gap, to_keys, side, play, between]) = rec_parts(mh / s);
    let mut cx = x + end * s;
    let (sl, top) = (sleeve * s, mid - sleeve / 2.0 * s);
    if let Some(pm) = pm.as_deref_mut() {
        let r = if square { 0.0 } else { 3.0 * u * s };
        if pl.there {
            // (behind the sleeve's right edge and past it: drawn from the edge on only)
            let (edge, rad, reach) = (cx + sl, disc / 2.0 * s, out * s);
            let (rim, label) = (alpha(text, 0.22), accent);
            let draw = move |pm: &mut PixmapMut, _: &[f32]| {
                let k = crate::songline::out(crate::songline::Of::Dock);
                if k <= 0.01 { return; }
                record_disc(pm, edge + reach * k - rad, mid, rad, crate::songline::record(crate::songline::Of::Dock), rim, label, Some(edge - r.min(2.0 * s)));
            };
            if crate::digitfade::recording() { crate::digitfade::note_vis(std::rc::Rc::new(draw), (edge - 3.0 * s, mid - rad - 2.0 * s, edge + reach + 2.0 * s, mid + rad + 2.0 * s)); } else { draw(pm, &[]); }
        }
        let drawn = pl.there && spec.on("media.art", true) && PL_ART.with(|a| a.borrow().as_ref().map(|art| cover_at(pm, art, cx, top, sl, r)).is_some());
        if !drawn {
            crate::draw::exact(|| Painter::pill_plain(pm, cx, top, sl, sl, r, p.colors.m("surface_container_highest", (42, 42, 42), 1.0)));
            p.text_k(pm, &icon("music_note").to_string(), cx + sl / 2.0 - 7.0 * s, mid, 14.0 * s, dim, 6);
        }
    }
    cx += sl + if pl.there { out * s } else { 0.0 };
    if tw > 0.0 {
        cx += gap * s;
        if let Some(pm) = pm.as_deref_mut() { words(p, pm, cx); }
        cx += tw * s;
    }
    hits.push((x / s, cx / s, Hit::Media));
    if pl.there {
        cx += to_keys * s;
        for k in 0..3u8 {
            let bw = if k == 1 { play } else { side } * s;
            if let Some(pm) = pm.as_deref_mut() {
                let over = hov(cx, cx + bw);
                if k == 1 {
                    // (a rounded square while it plays, a round play button when it doesn't)
                    let r = if square { 0.0 } else if pl.playing { 8.0 * u * s } else { bw / 2.0 };
                    crate::draw::exact(|| Painter::pill_plain(pm, cx, mid - bw / 2.0, bw, bw, r, if over { crate::draw::lerp(accent, on, 0.12) } else { accent }));
                    crate::cc::glyph_f(p, pm, glyph_name(k), (cx + bw / 2.0) / s, mid / s, (16.0 * u).max(11.0), on, s, true);
                } else {
                    if over { crate::draw::exact(|| Painter::pill_plain(pm, cx, mid - bw / 2.0, bw, bw, if square { 0.0 } else { bw / 2.0 }, tile(true))); }
                    crate::cc::glyph_f(p, pm, glyph_name(k), (cx + bw / 2.0) / s, mid / s, (17.0 * u).max(12.0), text, s, true);
                }
            }
            hits.push((cx / s, (cx + bw) / s, Hit::Player(k)));
            cx += bw + if k < 2 { between * s } else { 0.0 };
        }
    }
    cx + end * s - x
}

/// a record (px): black, a rim, two soft sheens that turn with it (`spun`: seconds played, once
/// round in 1.8), a label with its hole. `from`: only what's right of this x is drawn (the rest is
/// behind its sleeve)
pub(crate) fn record_disc(pm: &mut PixmapMut, cx: f32, cy: f32, rad: f32, spun: f64, rim: Color, label: Color, from: Option<f32>) {
    let side = (rad * 2.0).ceil() as u32 + 2;
    let Some(mut layer) = Pixmap::new(side, side) else { return };
    let (ox, oy) = ((cx - rad).floor() - 1.0, (cy - rad).floor() - 1.0);
    let (lx, ly) = (cx - ox, cy - oy);
    {
        let mut lm = layer.as_mut();
        crate::faces::circle(&mut lm, lx, ly, rad, Color::from_rgba8(14, 14, 16, 255));
        let turn = (spun / 1.8).fract() as f32 * std::f32::consts::TAU;
        for half in 0..2 {
            let a = turn + half as f32 * std::f32::consts::PI;
            let mut pb = tiny_skia::PathBuilder::new();
            let (r0, r1, wide) = (rad * 0.4, rad * 0.94, 0.26f32);
            pb.move_to(lx + r0 * (a - wide).cos(), ly + r0 * (a - wide).sin());
            for i in 0..=8 { let t = a - wide + 2.0 * wide * i as f32 / 8.0; pb.line_to(lx + r1 * t.cos(), ly + r1 * t.sin()); }
            for i in (0..=8).rev() { let t = a - wide + 2.0 * wide * i as f32 / 8.0; pb.line_to(lx + r0 * t.cos(), ly + r0 * t.sin()); }
            pb.close();
            if let Some(path) = pb.finish() { crate::faces::fill(&mut lm, &path, Color::from_rgba(1.0, 1.0, 1.0, 0.13).unwrap_or(Color::WHITE)); }
        }
        crate::faces::ring(&mut lm, lx, ly, rad - 0.5, 1.0, rim);
        crate::faces::circle(&mut lm, lx, ly, rad * 0.31, label);
        crate::faces::circle(&mut lm, lx, ly, (rad * 0.07).max(0.8), Color::from_rgba8(14, 14, 16, 255));
        // (the sleeve's shadow on it, soft, where it comes out)
        if let Some(edge) = from {
            let reach = rad * 0.5;
            for i in 0..reach.ceil() as i32 {
                let a = 0.4 * (1.0 - i as f32 / reach).max(0.0).powi(2);
                let col = (edge - ox + i as f32).round() as i32;
                if col < 0 || col >= side as i32 { continue; }
                for row in 0..side as usize {
                    let px = &mut lm.data_mut()[(row * side as usize + col as usize) * 4..][..4];
                    if px[3] == 0 { continue; }
                    for ch in &mut px[..3] { *ch = (*ch as f32 * (1.0 - a)) as u8; }
                }
            }
        }
    }
    let clip = from.map(|e| (e.round() as i32, 0, pm.width() as i32, pm.height() as i32));
    crate::draw::blit_over(pm, &layer, ox as i32, oy as i32, clip);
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
            // (put somewhere else on the bar: on its way there)
            let cx = cx + (flip_dx(d, m, cx / s) * s).round();
            // (a shade off the bar's own colour: in the bar's colour a pill on an opaque bar didn't show)
            // (Now playing as Segments or Record: its own pieces, each lit under the pointer by itself)
            let own = crate::barpage::kind_of(m) == "media" && media_look(spec) != "classic";
            if spec.pills && !own { Painter::pill(pm, cx, mid - mh / 2.0, w, mh, mh / 2.0, p.colors.m("surface_container_high", (40, 40, 44), 0.9)); }
            if !own { hover_pill(p, pm, d, crate::barpage::kind_of(m), cx, mid, w, mh, s); }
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

/// the bar's fill: the theme's colour as it is (Bar background → Solid), or as see-through as the
/// menus are. The Frame's sides, the dock and the menus joined to it have the same
pub fn bar_fill(c: &crate::palette::Colors, spec: &Spec) -> Color {
    let frame = c.frame();
    let solid = spec.word("look", if spec.style == "frame" { "solid" } else { "glass" }) == "solid";
    alpha(if solid { Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame) } else { frame }, spec.opacity)
}
/// the Frame lets what's behind it through (as last drawn)
pub static FRAME_CLEAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the bar's background as its style draws it: its fill, its corner, how far its corners reach past
/// the edge it hangs from (the island's), and whether it has one at all (modular: each zone's own)
pub fn bg_look(p: &Painter, spec: &Spec, s: f32) -> (Color, f32, f32, bool) {
    let fill = bar_fill(&p.colors, spec);
    let r = bar_round(spec.height as f32) * s;
    match spec.style.as_str() {
        "modular" => (fill, r, 0.0, false),
        "solid" => (fill, r, 0.0, true),
        "island" => (fill, r, r, true),
        "fill" if short(spec) => { let r = fill_r() * s; (fill, r, r, true) }
        _ => (fill, 0.0, 0.0, true),
    }
}

/// a piece of what's on the bar: `x0..x1` of its picture (the room up to half way to its
/// neighbours, so the pieces are the whole picture), the module in it, where the module itself
/// is (`a..z`), and which of that kind it is from the left
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece { pub x0: f32, pub x1: f32, pub a: f32, pub z: f32, pub hit: Hit, pub nth: u8 }

/// what's on a bar `w` long, cut into its modules (from what a draw says of where each is)
pub fn pieces(hits: &[(f32, f32, Hit)], w: f32) -> Vec<Piece> {
    let mut v: Vec<(f32, f32, Hit)> = hits.iter().copied().filter(|h| h.1 > h.0).collect();
    v.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut out: Vec<Piece> = Vec::new();
    for (a, z, hit) in v {
        // (one inside another, the workspaces side by side: one piece)
        if let Some(l) = out.last_mut() { if a < l.z - 0.5 { l.z = l.z.max(z); continue; } }
        let nth = out.iter().filter(|p| p.hit == hit).count() as u8;
        out.push(Piece { x0: a, x1: z, a, z, hit, nth });
    }
    let n = out.len();
    for i in 0..n {
        out[i].x0 = if i == 0 { 0.0 } else { (out[i - 1].z + out[i].a) / 2.0 };
        out[i].x1 = if i + 1 == n { w } else { (out[i].z + out[i + 1].a) / 2.0 };
    }
    out
}

/// a piece to draw this frame: columns `x0..x1` of the new picture (`new`) or the old one, each
/// `shift` further along the canvas, only between `clip`, this strong
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide { pub new: bool, pub x0: f32, pub x1: f32, pub shift: f32, pub clip: (f32, f32), pub alpha: f32 }

/// The bar growing or shrinking to a new length (`k` 0 to 1): where each thing on it is now. A
/// module that's on both glides from where it was to where it will be, so it goes with the end of
/// the bar it sits at. One that's new comes in beside its neighbour as room opens for it, and one
/// that's gone fades where it was. `x_old` and `x_new`: where the old and the new picture's left
/// edges are on the canvas. (Everything stood at its new place from the first frame, the bar
/// catching up round it: the modules jumped)
pub fn glide(old: &[Piece], x_old: f32, new: &[Piece], x_new: f32, k: f32) -> Vec<Glide> {
    let k = k.clamp(0.0, 1.0);
    let pair: Vec<Option<usize>> = new.iter().map(|n| old.iter().position(|o| o.hit == n.hit && o.nth == n.nth)).collect();
    // how far a module on both is from its place at the end
    let off = |j: usize| pair[j].map_or(0.0, |i| ((x_old + old[i].a) - (x_new + new[j].a)) * (1.0 - k));
    let (lo_of, hi_of) = (|j: usize| x_new + new[j].z + off(j), |j: usize| x_new + new[j].a + off(j));
    let mut out = Vec::new();
    for (i, o) in old.iter().enumerate() {
        if pair.contains(&Some(i)) { continue; }
        // (its neighbours that stay, in the old order: it goes with the nearer end's, between them)
        let stays = |m: usize| pair.iter().position(|p| *p == Some(m)).map(|j| (m, j));
        let (left, right) = ((0..i).rev().find_map(stays), (i + 1..old.len()).find_map(stays));
        let d = left.or(right).map_or(0.0, |(m, j)| hi_of(j) - (x_old + old[m].a));
        out.push(Glide { new: false, x0: o.a, x1: o.z, shift: x_old + d, clip: (left.map_or(f32::MIN, |(_, j)| lo_of(j)), right.map_or(f32::MAX, |(_, j)| hi_of(j))), alpha: (1.0 - k) * (1.0 - k) });
    }
    for (j, n) in new.iter().enumerate() {
        if pair[j].is_some() { continue; }
        let (left, right) = ((0..j).rev().find(|&m| pair[m].is_some()), (j + 1..new.len()).find(|&m| pair[m].is_some()));
        let d = left.or(right).map_or(0.0, off);
        out.push(Glide { new: true, x0: n.x0, x1: n.x1, shift: x_new + d, clip: (left.map_or(f32::MIN, lo_of), right.map_or(f32::MAX, hi_of)), alpha: k });
    }
    for (j, n) in new.iter().enumerate() {
        if pair[j].is_some() { out.push(Glide { new: true, x0: n.x0, x1: n.x1, shift: x_new + off(j), clip: (f32::MIN, f32::MAX), alpha: 1.0 }); }
    }
    out
}

/// that piece laid on the canvas (`cw` by `ch` px) from its picture (`sw` by `sh`), `oy` rows down,
/// inside `clip` (the bar's body)
#[allow(clippy::too_many_arguments)]
pub fn glide_put(canvas: &mut [u8], cw: i32, ch: i32, src: &[u8], sw: i32, sh: i32, g: &Glide, oy: i32, clip: (i32, i32)) {
    if src.len() < (sw * sh * 4) as usize || canvas.len() < (cw * ch * 4) as usize { return; }
    let fa = (g.alpha.clamp(0.0, 1.0) * 256.0) as u32;
    if fa == 0 { return; }
    let (x0, x1, shift) = ((g.x0.round() as i32).max(0), (g.x1.round() as i32).min(sw), g.shift.round() as i32);
    let lo = clip.0.max(0).max(if g.clip.0 <= -1e9 { i32::MIN } else { g.clip.0.round() as i32 });
    let hi = clip.1.min(cw).min(if g.clip.1 >= 1e9 { i32::MAX } else { g.clip.1.round() as i32 });
    for row in 0..sh {
        let ty = oy + row;
        if ty < 0 || ty >= ch { continue; }
        for col in x0..x1 {
            let tx = shift + col;
            if tx < lo || tx >= hi { continue; }
            let si = ((row * sw + col) * 4) as usize;
            let sa = src[si + 3] as u32 * fa >> 8;
            if sa == 0 { continue; }
            let di = ((ty * cw + tx) * 4) as usize;
            for c in 0..4 { canvas[di + c] = ((src[si + c] as u32 * fa >> 8) + (canvas[di + c] as u32 * (255 - sa) / 255)).min(255) as u8; }
        }
    }
}

#[cfg(test)]
mod label_test {
    /// the workspace labels: numbers, letters (past Z: AA), small letters, Roman numerals
    #[test]
    fn labels() {
        assert_eq!(super::ws_label("numbers", 3), "3");
        assert_eq!(super::ws_label("letters", 1), "A");
        assert_eq!(super::ws_label("letters", 26), "Z");
        assert_eq!(super::ws_label("letters", 27), "AA");
        assert_eq!(super::ws_label("small", 2), "b");
        assert_eq!(super::ws_label("roman", 4), "IV");
        assert_eq!(super::ws_label("roman", 9), "IX");
        assert_eq!(super::ws_label("roman", 14), "XIV");
    }
}

#[cfg(test)]
mod glide_test {
    use super::*;
    // a song starts: the bar grows from 400 to 700 px about its middle. The clock (left end) and the
    // power button (right end) go out with the ends, the song's title comes in between
    #[test]
    fn modules_go_with_the_bar() {
        let old = pieces(&[(20.0, 100.0, Hit::Clock), (300.0, 330.0, Hit::Sound), (340.0, 380.0, Hit::Power)], 400.0);
        let new = pieces(&[(20.0, 100.0, Hit::Clock), (130.0, 420.0, Hit::Media), (600.0, 630.0, Hit::Sound), (640.0, 680.0, Hit::Power)], 700.0);
        assert_eq!((old[0].x0, old[2].x1, new[3].x1), (0.0, 400.0, 700.0));
        assert_eq!(old[1].x0, old[0].x1, "the pieces are the whole picture");
        // (the canvas is 700 wide: the old bar sat at 150, the new one sits at 0)
        let at = |k: f32, hit: Hit| { let g = glide(&old, 150.0, &new, 0.0, k); let p = new.iter().find(|p| p.hit == hit).unwrap(); let m = g.iter().find(|m| m.new && m.x0 == p.x0).copied().unwrap(); (p.a + m.shift, m) };
        assert_eq!(at(0.0, Hit::Clock).0, 170.0, "starts where it stood");
        assert_eq!(at(0.0, Hit::Power).0, 490.0);
        assert_eq!(at(1.0, Hit::Clock).0, 20.0, "ends where it belongs");
        assert_eq!(at(1.0, Hit::Power).0, 640.0);
        let (mid, _) = at(0.5, Hit::Clock);
        assert!(mid > 20.0 && mid < 170.0, "and is on its way between: {mid}");
        // the title: faint at first, held between the clock and the sound button as they part
        let (_, m) = at(0.25, Hit::Media);
        assert!(m.alpha > 0.0 && m.alpha < 0.5);
        let (clock_end, sound_start) = (at(0.25, Hit::Clock).0 + 80.0, at(0.25, Hit::Sound).0);
        assert_eq!(m.clip, (clock_end, sound_start));
        assert_eq!(at(1.0, Hit::Media).1.alpha, 1.0);
        // the song stops: the same backwards, the title fading where it was
        let back = glide(&new, 0.0, &old, 150.0, 0.0);
        let gone = back.iter().find(|m| !m.new).unwrap();
        assert_eq!((gone.x0, gone.x1, gone.shift, gone.alpha), (130.0, 420.0, 0.0, 1.0));
        assert!(glide(&new, 0.0, &old, 150.0, 1.0).iter().all(|m| m.new || m.alpha == 0.0));
    }
}

thread_local! { static OPENINGS: std::cell::RefCell<Vec<(f32, f32)>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// where cards of its own glass hang from the bar drawn next (from and to in its picture, px)
pub fn set_openings(o: Vec<(f32, f32)>) { OPENINGS.with(|c| *c.borrow_mut() = o); }

/// the island's background: `wf` long from `x0`, `hf` tall from `y0`, hanging from its edge of the canvas
/// (its ears each end, inside `wf`). The bar's own, and the one it has while it grows or shrinks
/// to a new length (main.rs, the bar's morph): the same picture, so nothing changes look on the way
pub fn island_bg(pm: &mut PixmapMut, spec: &Spec, (x0, y0): (f32, f32), wf: f32, hf: f32, s: f32, fill: Color) {
    let (w, h) = (pm.width(), pm.height());
    let r = bar_round(hf / s) * s;
    // (whole pixels: the body's side and the ear beside it meet at one, with no seam between)
    let e = (ear(spec) * s).round();
    let (bx, bw) = (x0 + e, wf - 2.0 * e);
    if bw < 2.0 { return; }
    // (hanging from the edge: the corners there square, the others round)
    // (one shape, its edge's corners past the surface: drawn twice, a see-through fill darkened)
    // (Liquid glass: the same shape, ears and all, as glass bending the wallpaper, the fill a tint
    // over it)
    if crate::draw::look().liquid && crate::finish::glass_live() {
        // (the canvas the glass had put back after: in Settings' preview of the bar, the cards
        // drawn after it were taken for another picture and came out flat)
        let was = crate::finish::glass_canvas_now();
        crate::finish::glass_canvas(w, h);
        let gy = if spec.bottom { y0 } else { y0 - 2.0 * r };
        let ears = (e >= 1.0).then_some(crate::finish::Ears { e, edge: if spec.bottom { hf } else { 2.0 * r }.round(), up: !spec.bottom });
        crate::draw::capped(r.max(0.0), || { crate::finish::glass_eared(pm, x0, gy, wf, hf + 2.0 * r, r, 1.0, None, ears); });
        let open = OPENINGS.with(|o| o.borrow().clone());
        if !open.is_empty() { crate::finish::open_rim(pm, &open, (y0 + hf / 2.0).round(), if spec.bottom { y0 } else { y0 + hf }); }
        crate::finish::glass_canvas_back(was);
    }
    // (its corners on the edge two radii past it: a smooth corner's curve runs on further than one
    // radius, and its end dipped into the top rows beside each ear, a sliver the outline then
    // went round, a little V each end)
    if spec.bottom { rbox(pm, bx, y0, bw, hf + 2.0 * r, r, fill); } else { rbox(pm, bx, y0 - 2.0 * r, bw, hf + 2.0 * r, r, fill); }
    let ey = if spec.bottom { y0 + hf - e } else { y0 };
    ear_px(pm, x0, ey, e.ceil(), false, !spec.bottom, fill);
    ear_px(pm, x0 + wf - e.ceil(), ey, e.ceil(), true, !spec.bottom, fill);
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
    flip_begin(d, spec);
    // (Bar background: solid is the theme's colour as it is, see-through follows the menus)
    let fill = bar_fill(&p.colors, spec);
    // (its outline: the style's own round Solid and Modular's pills (none in Material), or the one picked)
    let (edge, ew, picked) = outline_of(p, spec, s);
    // (the corners as the shell's: Theme.barRound for the island, Solid and Modular's pills; a
    // short Fill bar half the island's radius; the island's ears joining it to the edge)
    let r = bar_round(hf / s) * s;
    let e = ear(spec) * s;
    let (bx, bw) = (e, wf - 2.0 * e);
    match spec.style.as_str() {
        _ if !bg => {}
        "modular" => {}
        "solid" => {
            if edge.alpha() <= 0.003 || ew <= 0.0 { rbox(&mut pm, 0.0, 0.0, wf, hf, r, fill); } else {
                rbox(&mut pm, 0.0, 0.0, wf, hf, r, edge);
                crate::notify::clear_inside(&mut pm, ew, ew, wf - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0));
                rbox(&mut pm, ew, ew, wf - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0), fill);
            }
            crate::draw::capped(r.max(0.0), || crate::finish::panel(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, wf.min(hf) / 2.0, s, p.colors.accent));
        }
        "island" => {
            // (hanging from the edge: the corners there square, the others round)
            // (one shape, its edge's corners past the surface: drawn twice, a see-through fill darkened)
            // (Liquid glass: the same shape as glass bending the wallpaper, its ears frosted, the
            // fill a tint over it)
            island_bg(&mut pm, spec, (0.0, 0.0), wf, hf, s, fill);
        }
        "fill" if short(spec) => {
            let r = fill_r() * s;
            // (its corners on the edge two radii past it, as the island's: a smooth corner runs on past one)
            if spec.bottom { rbox(&mut pm, 0.0, 0.0, wf, hf + 2.0 * r, r, fill); } else { rbox(&mut pm, 0.0, -2.0 * r, wf, hf + 2.0 * r, r, fill); }
        }
        _ => {
            if spec.style == "frame" && fill.alpha() < 0.995 { crate::finish::flat(&mut pm, &[crate::finish::Flat::Box(0.0, 0.0, wf, hf, 0.0)], spec.opacity); }
            Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 0.0, fill)
        }
    }
    // (an outline picked for a style that hangs from its edge: along the inside of its shape, not
    // along the screen's edges it meets; Fill and Frame reach the screen's sides too)
    if bg && picked && ew > 0.0 && !matches!(spec.style.as_str(), "solid" | "modular") {
        let wide = spec.style != "island" && !(spec.style == "fill" && short(spec));
        outline_ring(&mut pm, ew, edge, [!spec.bottom, spec.bottom, wide, wide]);
        // (Frame: the frame's side strips carry the line on, round their inside corners, from
        // the border's width and the corner in from each side: the bar's own stops there, it ran
        // on straight to the screen's edge past the curve)
        if spec.style == "frame" {
            let (fw, fr) = spec.frame_wr();
            // (its line kept up to and through the pixel the corner's curve ends in: cut at the
            // nearest edge, that one was cleared and the curve only partly in it, a dim gap)
            let cut = fw * s - ew / 2.0 + fr * s;
            clear_line_cols(&mut pm, cut.floor() as i32, (wf - cut).ceil() as i32, fill, ew, spec.bottom);
            frame_join(&mut pm, spec, s, edge, ew);
        }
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
    PL_CAP.with(|c| c.set(f32::INFINITY));
    PL_USED.with(|c| c.set(0.0));
    let (mut lw, mut cw, mut rw, mut lmw, mut mrw) = (measure(&left), measure(&z[3]), measure(&right), measure(&z[2]), measure(&z[4]));
    let pad = pad() * s;
    // (more on it than its length holds: the player's song cut shorter, so the zones never
    // overlap (a long title put its buttons over the next module's, which then couldn't be clicked))
    let over = zones_over(bw - 2.0 * pad, spec.section_gap * s, [lw, lmw, cw, mrw, rw], spec.len_mode != "fit");
    if over > 0.5 {
        // (cut from the width its text has, not from the widest it may have: a short title was
        // left as it was, "200 less the overlap" being more than it took, and the zones overlapped
        // all the same: the workspaces ran into the player on a 1280 wide screen)
        let has = PL_USED.with(|c| c.get()).min(spec.num("media.maxWidth", 200.0));
        PL_CAP.with(|c| c.set((has - over / s).max(0.0)));
        (lw, cw, rw, lmw, mrw) = (measure(&left), measure(&z[3]), measure(&right), measure(&z[2]), measure(&z[4]));
    }
    let lx = bx + pad;
    let cx = (bx + (bw - cw) / 2.0).round();
    let rx = bx + bw - pad - rw;
    let lmx = (((lx + lw) + (if cw > 0.0 { cx } else { rx })) / 2.0 - lmw / 2.0).round();
    let mrx = (((if cw > 0.0 { cx + cw } else { lx + lw }) + rx) / 2.0 - mrw / 2.0).round();
    // (nothing in the middle: each was put halfway from the left to the right, one on the other)
    let (lmx, mrx) = if cw <= 0.0 && lmw > 0.0 && mrw > 0.0 { let (a, b) = between_both(lx + lw, rx, lmw, mrw); (a.round(), b.round()) } else { (lmx, mrx) };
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
            if edge.alpha() <= 0.003 || ew <= 0.0 { rbox(&mut pm, px0, 0.0, pw, hf, r, fill); } else {
                rbox(&mut pm, px0, 0.0, pw, hf, r, edge);
                crate::notify::clear_inside(&mut pm, px0 + ew, ew, pw - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0));
                rbox(&mut pm, px0 + ew, ew, pw - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0), fill);
            }
        }
        zone(p, Some(&mut pm), mods, x, mid, s, mh, spec, d, tray, levels, &mut hits);
    }
    for (m, at) in &spec.free {
        let mw = module(p, None, m, 0.0, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
        if mw <= 0.0 { continue; }
        let x = (bx + bw * *at as f32 - mw / 2.0).clamp(bx + pad, (bx + bw - pad - mw).max(bx + pad)).round();
        let x = x + (flip_dx(d, m, x / s) * s).round();
        if !(crate::barpage::kind_of(m) == "media" && media_look(spec) != "classic") { hover_pill(p, &mut pm, d, m, x, mid, mw, mh, s); }
        module(p, Some(&mut pm), m, x, mid, s, mh, spec, d, tray, levels, &mut hits);
    }
    flip_end();
    PL_CAP.with(|c| c.set(f32::INFINITY));
    hits
}

thread_local! {
    static PL_CAP: std::cell::Cell<f32> = const { std::cell::Cell::new(f32::INFINITY) };
    /// how wide the player's text was measured with no cap (logical; the widest, with more players than one)
    static PL_USED: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}
/// (a player's text measured: kept while nothing caps it)
fn pl_used(tw: f32) { if PL_CAP.with(|c| c.get()).is_infinite() { PL_USED.with(|c| c.set(c.get().max(tw))); } }

/// where left-of-middle and right-of-middle (`a` and `b` wide) go with nothing in the middle: the
/// room from `from` to `to` left over is the same before, between and after them
pub fn between_both(from: f32, to: f32, a: f32, b: f32) -> (f32, f32) {
    let gap = ((to - from - a - b) / 3.0).max(0.0);
    (from + gap, from + gap + a + gap)
}

/// how much wider the zones (left, left-middle, centre, middle-right, right) are than `room` lets
/// them be without overlapping; `centred`: the centre zone sits in the middle of the bar
pub fn zones_over(room: f32, gap: f32, [l, lm, c, mr, r]: [f32; 5], centred: bool) -> f32 {
    let side = |a: f32, b: f32| a + if b > 0.0 { b + if a > 0.0 { gap } else { 0.0 } } else { 0.0 };
    let ws = [l, lm, c, mr, r];
    let used = ws.iter().filter(|w| **w > 0.0).count();
    let total = ws.iter().sum::<f32>() + used.saturating_sub(1) as f32 * gap - room;
    let (ls, rs) = (side(l, lm), side(r, mr));
    let mid = if centred && c > 0.0 { c - (room - 2.0 * ls.max(rs) - if ls.max(rs) > 0.0 { 2.0 * gap } else { 0.0 }) } else { 0.0 };
    total.max(mid).max(0.0)
}

/// a mini bar with any modules (bar.minis): its width for them (logical; 0: nothing to show)
pub fn mini_width(p: &mut Painter, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>]) -> u32 {
    let mh = spec.height as f32 - 10.0;
    let w = zone(p, None, mods, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new());
    if w <= 0.0 { 0 } else { (w + 2.0 * 10.0).ceil() as u32 }
}

/// a mini bar down a side of the screen: its modules one under the other, each as it stands on
/// a bar down a side (the clock's hour over its minutes, a number under its icon, a list down the
/// pill); one that has no such form (a window's title, the visualiser) as it is along a bar, the
/// pill as wide as it needs. Each one's size (across, down) and whether it's the upright form
fn mini_parts_v(p: &mut Painter, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>], s: f32) -> Vec<(String, f32, f32, bool)> {
    let mh = (spec.height as f32 - 10.0) * s;
    mods.iter().filter_map(|m| {
        let h = module_v(p, None, m, 0.0, 0.0, s, spec.height as f32 * s, spec, d, tray, &[], &mut Vec::new());
        if h > 0.0 { return Some((m.clone(), mh, h, true)); }
        let w = module(p, None, m, 0.0, 0.0, s, mh, spec, d, tray, &[], &mut Vec::new());
        (w > 0.0).then(|| (m.clone(), w, mh, false))
    }).collect()
}
const V_PAD: f32 = 8.0;
const V_GAP: f32 = 6.0;

/// its size for what's on it (logical; nothing on it: nothing to show)
pub fn mini_size_v(p: &mut Painter, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>]) -> (u32, u32) {
    let parts = mini_parts_v(p, spec, mods, d, tray, 1.0);
    if parts.is_empty() { return (0, 0); }
    let w = (parts.iter().map(|s| s.1).fold(0.0, f32::max) + 2.0 * V_PAD).ceil().max(spec.height as f32);
    let h = parts.iter().map(|s| s.2).sum::<f32>() + (parts.len() - 1) as f32 * V_GAP + 2.0 * V_PAD;
    (w as u32, h.ceil() as u32)
}

/// its picture: the pill, each module in the middle of its own row. What can be clicked on it:
/// from, to across; from, to down
#[allow(clippy::too_many_arguments)]
pub fn paint_mini_v(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, mods: &[String], d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let mut out = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return out };
    crate::desk::pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mh = (spec.height as f32 - 10.0) * s;
    let (wf, cx) = (w as f32, w as f32 / 2.0);
    let mut y = V_PAD * s;
    for (m, pw, ph, upright) in mini_parts_v(p, spec, mods, d, tray, s) {
        // (its own pill, the light under the pointer (which goes down the mini bar): behind it)
        let bw = if upright { wf - 8.0 * s } else { pw };
        let r = (bw.min(ph) / 2.0).min(12.0 * s);
        if spec.pills { Painter::pill(&mut pm, cx - bw / 2.0, y, bw, ph, r, p.colors.m("surface_container_high", (40, 40, 44), 0.9)); }
        if d.bar_id != usize::MAX && !matches!(m.as_str(), "workspaces" | "tray" | "taskbar") {
            let inside = d.hover.is_some_and(|a| a * s >= y && a * s <= y + ph);
            let k = HOVER.with(|hv| hv.borrow_mut().to(crate::draw::mid("barmod", d.bar_id * 100_000 + 50_000 + y as usize), inside as u8 as f32, 220.0, crate::draw::OUT_CUBIC));
            if k > 0.003 { Painter::pill(&mut pm, cx - bw / 2.0, y, bw, ph, r.min(10.0 * s), alpha(p.colors.m("surface_container_high", (26, 26, 26), 1.0), k)); }
        }
        let mut hits = Vec::new();
        if upright {
            module_v(p, Some(&mut pm), &m, y, cx, s, spec.height as f32 * s, spec, d, tray, levels, &mut hits);
            out.extend(hits.into_iter().map(|(a, z, hit)| (0.0, wf / s, a, z, hit)));
        } else {
            let x = ((wf - pw) / 2.0).max(0.0);
            // (drawn as along a bar: its own light there goes by the pointer's place along, not down)
            let flat = Data { hover: None, bar_id: usize::MAX, ..d.clone() };
            module(p, Some(&mut pm), &m, x, y + mh / 2.0, s, mh, spec, &flat, tray, levels, &mut hits);
            out.extend(hits.into_iter().map(|(a, z, hit)| (a, z, y / s, (y + ph) / s, hit)));
        }
        y += ph + V_GAP * s;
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

// ── down a side of the screen (the taskbar on the left or the right) ──

/// what a module that's an icon and a number shows down a side: its icon (none: only the text),
/// filled in or not, the text, and its colour (1 the accent, 2 dimmed). None: an icon alone, or nothing
fn upright_number(name: &str, spec: &Spec, d: &Data) -> Option<(&'static str, bool, String, u8)> {
    match name {
        // (with its ring it's drawn as along a bar: the ring, and the number beside it)
        "mic" if spec.on("mic.number", false) && !spec.on("mic.ring", true) => {
            let (v, muted) = d.mic.unwrap_or((0.0, true));
            Some((if muted { "mic_off" } else { "mic" }, true, format!("{}{}", (v * 100.0).round(), if spec.on("mic.sign", false) { "%" } else { "" }), if muted { 2 } else { 0 }))
        }
        "sound" if spec.opt("soundPercent").as_bool() != Some(false) && !spec.on("sound.ring", false) => {
            let (v, muted) = d.volume.unwrap_or((0.0, true));
            let ic = if muted || v == 0.0 { "volume_off" } else if v < 0.4 { "volume_down" } else { "volume_up" };
            Some((ic, true, format!("{}{}", (v * 100.0).round(), if spec.on("sound.sign", false) { "%" } else { "" }), if muted { 2 } else { 0 }))
        }
        "notifications" if d.notes > 0 && spec.on("notif.count", true) =>
            Some((if d.dnd { "notifications_paused" } else { "notifications_unread" }, true, d.notes.to_string(), !d.dnd as u8)),
        "bluetooth" if d.bt.is_some_and(|b| b.0 && b.1 > 0) && spec.on("bt.count", true) => Some(("bluetooth_connected", true, d.bt.map_or(0, |b| b.1).to_string(), 0)),
        "keyboard" if !d.layout.is_empty() => {
            let t = if spec.on("kb.full", false) { d.layout.clone() } else { d.layout.chars().take(2).collect::<String>().to_uppercase() };
            Some((if spec.on("kb.icon", true) { "keyboard" } else { "" }, false, t, 0))
        }
        _ => None,
    }
}
/// the network's icon: the cable, the signal in four steps, or none
pub fn net_icon(d: &Data) -> &str {
    if d.net.is_empty() { "signal_disconnected" } else if d.net == "wifi" && d.link.strength > 0 { crate::netpage::bars(d.link.strength) } else { &d.net }
}
/// a speed in a few letters: "0 KB", "812 KB", "3.4 MB", "112 MB"
fn short_rate(v: u32) -> String {
    let k = v as f32 / 1024.0;
    if k < 999.5 { format!("{} KB", k.round()) } else if k < 10188.0 { format!("{:.1} MB", k / 1024.0) } else { format!("{} MB", (k / 1024.0).round()) }
}
/// an arc from the top, clockwise, `f` of the way round
fn level_arc(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, f: f32, col: Color) {
    let sweep = std::f32::consts::TAU * f.clamp(0.0, 1.0);
    if sweep < 0.02 { return; }
    let n = (sweep / 0.1).ceil().max(2.0) as usize;
    let mut pb = tiny_skia::PathBuilder::new();
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + sweep * i as f32 / n as f32;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: w, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
}
/// a module's pill down a side: a step off the bar's colour that shows on a dark one, the clock's
/// with a little of the accent, the power button's of its red
fn pill_v(p: &Painter, name: &str) -> Color {
    let base = p.colors.m("surface_container_high", (40, 40, 44), 1.0);
    let c = match crate::barpage::kind_of(name) {
        "clock" => blend(base, p.colors.accent, 0.16),
        "power" => blend(base, p.colors.m("error", (255, 180, 171), 1.0), 0.14),
        _ => blend(base, p.colors.text, 0.055),
    };
    alpha(c, 0.94)
}
/// what of a bar down a side is its own to draw on: how wide, and its middle across. The line along
/// its inside (Frame) or all round it is left out: laid out over the whole width, everything stood
/// off to the line's side, the pills against it
fn side_inner(p: &Painter, spec: &Spec, wf: f32, s: f32) -> (f32, f32) {
    let (edge, ew, _) = outline_of(p, spec, s);
    let ew = if edge.alpha() > 0.003 { ew } else { 0.0 };
    if spec.style == "frame" { (wf - ew, if spec.side == 1 { (wf - ew) / 2.0 } else { (wf + ew) / 2.0 }) } else { (wf - 2.0 * (ew - s).max(0.0), wf / 2.0) }
}

/// a module on a bar down a side, from `y` down, its middle across at `cx`: drawn when `pm` is
/// given; how tall it is (0: nothing to show). `hits` gets its range along the bar (down it).
/// The ones that are lists (the apps, the tray, the workspaces) go one under the other, the wide
/// ones are stacked (the clock's hour over its minutes, a stat's number under its icon), a title
/// has no room; any other is as it is along a bar, made smaller if it's wider than the bar
#[allow(clippy::too_many_arguments)]
fn module_v(p: &mut Painter, mut pm: Option<&mut PixmapMut>, name: &str, y: f32, cx: f32, s: f32, across: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    // (a second or third of a kind, "power#2": drawn as its kind, with its own settings)
    let id = name;
    let name = crate::barpage::kind_of(name);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let small = 11.0 * s;
    let centred = |p: &mut Painter, pm: Option<&mut PixmapMut>, t: &str, mid: f32, px: f32, col: Color, k: u8| {
        let w = p.width_k(t, px, k);
        if let Some(pm) = pm { p.text_k(pm, t, cx - w / 2.0, mid, px, col, k); }
    };
    match name {
        "title" | "visualizer" => 0.0,
        "taskbar" => apps(p, pm, spec, d, y, cx, s, true, hits),
        "start" => {
            let h = (cell_of(spec) + 4.0) * s;
            if let Some(pm) = pm { start_mark(p, pm, d, cx, y + h / 2.0, s); }
            hits.push((y / s, (y + h) / s, Hit::Start));
            h
        }
        // (its icon alone: a name or two speeds have no room across)
        "network" => {
            let h = 32.0 * s;
            let ic = icon(net_icon(d)).to_string();
            if let Some(pm) = pm.as_deref_mut() { let w = p.width_k(&ic, 18.0 * s, 6); p.text_k(pm, &ic, cx - w / 2.0, y + h / 2.0, 18.0 * s, text, 6); }
            hits.push((y / s, (y + h) / s, Hit::Net));
            h
        }
        "tray" => {
            let (size, gap) = (spec.num("tray.size", 16.0).clamp(10.0, 40.0).min(spec.height as f32 - 12.0), spec.num("tray.gap", 2.0));
            let cell = (size + 12.0) * s;
            let mut cy = y;
            for (i, t) in tray.iter().enumerate() {
                if let (Some(pm), Some(ic)) = (pm.as_deref_mut(), t) {
                    let k = size * s / ic.width() as f32;
                    pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, cx - size * s / 2.0, cy + 6.0 * s), None);
                }
                hits.push((cy / s, (cy + cell) / s, Hit::Tray(i)));
                cy += cell + if i + 1 < tray.len() { gap * s } else { 0.0 };
            }
            cy - y
        }
        "workspaces" => {
            // (each mark turned to lie down the bar: a long pill is long down it; a numbered one as it is)
            let st = spec.ws_style();
            let hide = spec.on("ws.hideEmpty", false);
            let list: Vec<&crate::niri::Workspace> = d.ws.iter().filter(|w| !hide || w.active || w.has_windows).collect();
            let numbered = matches!(st.as_str(), "numbers" | "numberPills" | "bubbles");
            ws_label_set(spec);
            let lines = spec.on("ws.dividers", false);
            let gap = { let g = spec.num("ws.gap", -1.0); if g >= 0.0 { g } else if numbered { 3.0 } else { 5.0 } }.max(if lines { 11.0 } else { 0.0 }) * s;
            let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
            let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
            let anim = spec.word("ws.anim", "worm");
            let marks = ws_marks(&st, &list, d, &anim);
            if st == "stockings" { ws_swing_note(d, &list, &anim); }
            let cols = (accent, dim, text, high, on_accent);
            let mut cy = y + 7.0 * s;
            let mut last: Option<f32> = None;
            for m in &marks {
                if let (true, Some(end), Some(pm)) = (lines, last, pm.as_deref_mut()) { if m.there > 0.02 { ws_divider(pm, false, end + gap * m.there / 2.0, cx, (across - 8.0 * s) * 0.5, s, alpha(text, 0.25 * m.there)); } }
                // (a numbered one as it is, the others turned: long down the bar)
                // (a stocking hangs upright down a side bar too)
                let (lw, lh) = if numbered || st == "stockings" { ((m.along * s).min(across - 8.0 * s), m.across * s) } else { (m.across * s, m.along * s) };
                let cell = if numbered { lh * m.there } else { lh };
                let over = !m.gone && d.hover.is_some_and(|hy| hy * s >= cy - gap / 2.0 && hy * s <= cy + cell + gap / 2.0);
                let sc = ws_scale(d, &anim, m, over);
                if let Some(pm) = pm.as_deref_mut() { ws_draw(p, pm, &st, m, m.active, cx, cy + cell / 2.0, lw, lh, sc, s, cols, small, ws_swing(d, &anim, m.id), 1.0); }
                if !m.gone { hits.push(((cy - gap / 2.0) / s, (cy + cell + gap / 2.0) / s, Hit::Workspace(m.id))); }
                last = Some(cy + cell);
                cy += cell + gap * m.there;
            }
            if !marks.is_empty() { cy -= gap; }
            if marks.is_empty() { 0.0 } else { cy + 7.0 * s - y }
        }
        "clock" => {
            // (the hour over the minutes, the day and the month small under them when the date's on)
            let o = crate::barclock::Opts::load(&spec.opts);
            let hour = if o.h12 { match d.hms.0 % 12 { 0 => 12, h => h } } else { d.hms.0 };
            let px = (across * 0.46).clamp(12.0 * s, 22.0 * s);
            let mut cy = y + 7.0 * s;
            // (each digit fades into the next, as along a bar (still where nothing asks for it: a dock's))
            let digits = |p: &mut Painter, pm: Option<&mut PixmapMut>, tag: u32, n: u32, mid: f32, col: Color| {
                let t = format!("{n:02}");
                let w = p.width_k(&t, px, 5);
                if let Some(pm) = pm { crate::digitfade::text_k(p, pm, tag, &t, cx - w / 2.0, mid, px, col, 5); }
            };
            digits(p, pm.as_deref_mut(), 40, hour, cy + px * 0.5, text);
            cy += px * 1.08;
            digits(p, pm.as_deref_mut(), 41, d.hms.1, cy + px * 0.5, accent);
            cy += px * 1.0 + 2.0 * s;
            // (the seconds, and AM / PM with 12-hour time, small under them: on a side bar they
            // weren't shown at all (#481, #482))
            if o.seconds { centred(p, pm.as_deref_mut(), &format!("{:02}", d.hms.2), cy + px * 0.4, px * 0.7, dim, 5); cy += px * 0.85; }
            if o.h12 { let tiny = 9.0 * s; centred(p, pm.as_deref_mut(), if d.hms.0 < 12 { "AM" } else { "PM" }, cy + tiny * 0.6, tiny, dim, 5); cy += tiny * 1.3; }
            if o.date {
                let tiny = 9.0 * s;
                for part in d.date.1.split(' ') { cy += 1.0 * s; centred(p, pm.as_deref_mut(), part, cy + tiny * 0.6, tiny, dim, 0); cy += tiny * 1.15; }
            }
            cy += 5.0 * s;
            hits.push((y / s, cy / s, Hit::Clock));
            cy - y
        }
        "stats" => {
            let all = [("cpu", "memory", format!("{}%", d.cpu)), ("mem", "data_usage", format!("{}%", d.mem)), ("temp", "thermostat", crate::stats::temp_text(d.temp, "°")), ("gpu", "videogame_asset", format!("{}%", d.gpu)),
                ("vram", "developer_board", format!("{}%", d.vram)), ("gtemp", "device_thermostat", format!("{}°", d.gtemp.round()))];
            let items: Vec<_> = all.iter().filter(|a| spec.stats.iter().any(|w| w == a.0)).collect();
            if items.is_empty() { return 0.0; }
            let icons = spec.on("stats.icons", true);
            // (as big as the widest it may show fits, "99%")
            let tpx = 10.0 * s * ((across - 12.0 * s) / p.width_k("99%", 10.0 * s, 0).max(1.0)).min(1.0);
            let mut cy = y + 5.0 * s;
            for (k, (_, ic, t)) in items.iter().enumerate() {
                if icons { centred(p, pm.as_deref_mut(), &icon(ic).to_string(), cy + 7.5 * s, 15.0 * s, dim, 1); cy += 16.0 * s; }
                centred(p, pm.as_deref_mut(), t, cy + tpx * 0.6, tpx, text, 0);
                cy += tpx * 1.2 + if k + 1 < items.len() { 6.0 * s } else { 0.0 };
            }
            cy += 5.0 * s;
            hits.push((y / s, cy / s, Hit::Stats));
            cy - y
        }
        "weather" => {
            let Some(wt) = &d.weather else { return 0.0 };
            let mut cy = y + 5.0 * s;
            if spec.on("weather.icon", true) { centred(p, pm.as_deref_mut(), &icon(crate::desk::weather_icon(wt.code, wt.day)).to_string(), cy + 8.0 * s, 16.0 * s, accent, 1); cy += 18.0 * s; }
            let t = format!("{}°", (if spec.on("weather.feels", false) { wt.feels } else { wt.temp }).round());
            centred(p, pm.as_deref_mut(), &t, cy + small * 0.6, small, text, 0);
            cy += small * 1.2 + 5.0 * s;
            hits.push((y / s, cy / s, Hit::Clock));
            cy - y
        }
        "media" => {
            // (#62: down a side, the cover and play/pause under it, a rim of the pill round both; how
            // far in the song is, a ring round the cover)
            let Some(pl) = &d.pl else { return 0.0 };
            let edge = if spec.pills { 3.5 * s } else { 0.0 };
            let c = ((across - 8.0 * s - 2.0 * edge) / s).clamp(14.0, 34.0) * s;
            let round = spec.on("media.round", true);
            let ring = if round && pl.there && pl.frac.is_some() && c >= 19.0 * s { 3.0 * s } else { 0.0 };
            let y0 = y + edge;
            if let Some(pm) = pm.as_deref_mut() {
                let cc = c - 2.0 * ring;
                let r = if round { cc / 2.0 } else { (cc * 0.24).min(6.0 * s) };
                Painter::pill(pm, cx - cc / 2.0, y0 + ring, cc, cc, r, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
                let drawn = pl.there && spec.on("media.art", true) && PL_ART.with(|a| a.borrow().as_ref().map(|art| cover_at(pm, art, cx - cc / 2.0, y0 + ring, cc, r)).is_some());
                if !drawn { centred(p, Some(pm), &icon("music_note").to_string(), y0 + c / 2.0, 15.0 * s, accent, 1); }
                if let Some(f) = pl.frac.filter(|_| ring > 0.0) {
                    let (lw, rr) = (1.8 * s, c / 2.0 - 0.9 * s);
                    let f = (f + crate::songline::ahead(crate::songline::Of::Dock)).min(1.0);
                    crate::faces::ring(pm, cx, y0 + c / 2.0, rr, lw, alpha(dim, 0.28));
                    level_arc(pm, cx, y0 + c / 2.0, rr, lw, f, accent);
                }
            }
            hits.push((y / s, (y0 + c) / s, Hit::Media));
            if !pl.there { return c + 2.0 * edge; }
            let by = y0 + c + 4.0 * s;
            if let Some(pm) = pm.as_deref_mut() {
                Painter::pill(pm, cx - c / 2.0, by, c, c, c / 2.0, accent);
                crate::cc::glyph_f(p, pm, if pl.playing { "pause" } else { "play_arrow" }, cx / s, (by + c / 2.0) / s, (c / s * 0.62).clamp(12.0, 20.0), p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
            }
            hits.push(((y0 + c + 2.0 * s) / s, (by + c + edge) / s, Hit::Player(1)));
            c * 2.0 + 4.0 * s + 2.0 * edge
        }
        // (an icon and a number: the number under it. As along a bar they were squeezed into the
        // width, too small to read)
        "sound" | "mic" | "notifications" | "bluetooth" | "keyboard" if upright_number(name, spec, d).is_some() => {
            let Some((ic, lit, t, tint)) = upright_number(name, spec, d) else { return 0.0 };
            let ink = match tint { 1 => accent, 2 => dim, _ => text };
            let tpx = 10.5 * s;
            // (a whole layout's name as big as fits)
            let tw = p.width_k(&t, tpx, 3);
            let tpx = tpx * ((across - 10.0 * s) / tw.max(1.0)).min(1.0);
            let mut cy = y + 6.0 * s;
            if !ic.is_empty() { centred(p, pm.as_deref_mut(), &icon(ic).to_string(), cy + 9.0 * s, 18.0 * s, ink, if lit { 6 } else { 1 }); cy += 20.0 * s; }
            centred(p, pm.as_deref_mut(), &t, cy + 5.5 * s, tpx, if tint == 2 { dim } else { text }, 3);
            cy += 11.0 * s + 6.0 * s;
            hits.push((y / s, cy / s, match name { "sound" => Hit::Sound, "mic" => Hit::Mic, "notifications" => Hit::Notes, "bluetooth" => Hit::Bt, _ => Hit::Keyboard }));
            cy - y
        }
        "battery" if d.battery.is_some() && spec.word("battery.look", "icon") != "text" && spec.on("battery.percent", true) && spec.word("battery.pctPlace", "beside") != "inside" => {
            // (its icon, cell or ring as picked, its number under it)
            let mut bare = spec.clone();
            if !bare.opts["battery"].is_object() { bare.opts["battery"] = serde_json::json!({}); }
            bare.opts["battery"]["percent"] = false.into();
            let mh = 22.0;
            let mw = module(p, None, id, 0.0, 0.0, s, mh * s, &bare, d, tray, &[], &mut Vec::new());
            let mut cy = y + 5.0 * s;
            module(p, pm.as_deref_mut(), id, cx - mw / 2.0, cy + 10.0 * s, s, mh * s, &bare, d, tray, levels, &mut Vec::new());
            cy += 21.0 * s;
            centred(p, pm.as_deref_mut(), &format!("{}", (d.battery.map_or(0.0, |b| b.0) * 100.0).round()), cy + 5.5 * s, 10.5 * s, text, 3);
            cy += 11.0 * s + 6.0 * s;
            hits.push((y / s, cy / s, Hit::Power));
            cy - y
        }
        _ => {
            // (as along a bar, in a row of its own; smaller where it's wider than the bar)
            let mh = 30.0f32.min(spec.height as f32 - 10.0);
            let mw = module(p, None, id, 0.0, 0.0, 1.0, mh, spec, d, tray, &[], &mut Vec::new());
            if mw <= 0.0 { return 0.0; }
            // (one icon: as big as it is along a bar, in a round of its own)
            let one = (28.0..=34.0).contains(&mw);
            let k = if one { 1.0 } else { ((across / s - 8.0) / mw).min(1.0) };
            let (sk, h) = (s * k, if one { (across - 8.0 * s).clamp(24.0 * s, 44.0 * s) } else { mh * s * k.max(0.75) });
            let mut own = Vec::new();
            module(p, pm, id, cx - mw * sk / 2.0, y + h / 2.0, sk, mh * sk, spec, d, tray, levels, &mut own);
            if let Some(hit) = own.first().map(|t| t.2) { hits.push((y / s, (y + h) / s, hit)); }
            h
        }
    }
}

/// a zone's modules one under the other from `y`; how tall they are (drawn when `pm` is given)
#[allow(clippy::too_many_arguments)]
fn zone_v(p: &mut Painter, mut pm: Option<&mut PixmapMut>, mods: &[String], y: f32, cx: f32, s: f32, across: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let mut cy = y;
    let mut first = true;
    for m in mods {
        let h = module_v(p, None, m, cy, cx, s, across, spec, d, tray, levels, &mut Vec::new());
        if h <= 0.0 { continue; }
        if !first { cy += spec.gap.max(2.0) * s; }
        first = false;
        if let Some(pm) = pm.as_deref_mut() {
            let w = across - 8.0 * s;
            let r = (w.min(h) / 2.0).min(22.0 * s);
            if spec.pills { Painter::pill(pm, cx - w / 2.0, cy, w, h, r, pill_v(p, m)); }
            // (lit under the pointer, as along a bar)
            if d.bar_id != usize::MAX && !matches!(crate::barpage::kind_of(m), "workspaces" | "tray" | "taskbar") {
                let inside = d.hover.is_some_and(|a| a * s >= cy && a * s <= cy + h);
                let k = HOVER.with(|hv| hv.borrow_mut().to(crate::draw::mid("barmod", d.bar_id * 100_000 + 50_000 + cy as usize), inside as u8 as f32, 220.0, crate::draw::OUT_CUBIC));
                if k > 0.003 { Painter::pill(pm, cx - w / 2.0, cy, w, h, r, alpha(if spec.pills { p.colors.text } else { p.colors.m("surface_container_high", (26, 26, 26), 1.0) }, if spec.pills { 0.09 * k } else { k })); }
            }
            module_v(p, Some(pm), m, cy, cx, s, across, spec, d, tray, levels, hits);
        }
        cy += h;
    }
    cy - y
}

/// the dock's modules (dock.rs): one after another along it from `at`, their middle across at `mid`;
/// how long they are, in `s`'s px (drawn when `pm` is given). Down a side they're the upright ones,
/// a title and the visualiser left out as on a bar there
#[allow(clippy::too_many_arguments)]
pub fn dock_zone(p: &mut Painter, pm: Option<&mut PixmapMut>, mods: &[String], at: f32, mid: f32, s: f32, vert: bool, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32], hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    if vert { zone_v(p, pm, mods, at, mid, s, (spec.height as f32 - 2.0) * s, spec, d, tray, levels, hits) }
    else { zone(p, pm, mods, at, mid, s, (spec.height as f32 - 10.0) * s, spec, d, tray, levels, hits) }
}

const SIDE_PAD: f32 = 10.0;

/// the groups of a bar down a side, top to bottom: the start (the two left zones), the one before
/// the middle, the middle, the one after it, the end (the two right zones and the free ones)
fn side_groups(spec: &Spec) -> [Vec<String>; 5] {
    let z = &spec.zones;
    [z[0].iter().chain(z[1].iter()).cloned().collect(), z[2].clone(), z[3].clone(), z[4].clone(),
        spec.free.iter().map(|f| &f.0).chain(z[5].iter()).chain(z[6].iter()).cloned().collect()]
}

/// how long a bar down a side is on a screen this tall (logical): as its length says, never
/// shorter than what's on it, never longer than the screen less a little
pub fn side_len(p: &mut Painter, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], screen_h: f64) -> u32 {
    let (across, _) = side_inner(p, spec, spec.height as f32, 1.0);
    let hs: Vec<f32> = side_groups(spec).iter().map(|g| zone_v(p, None, g, 0.0, 0.0, 1.0, across, spec, d, tray, &[], &mut Vec::new())).collect();
    let used = hs.iter().filter(|h| **h > 0.0).count();
    let content = (2.0 * SIDE_PAD + hs.iter().sum::<f32>() + used.saturating_sub(1) as f32 * spec.section_gap) as f64;
    let room = (screen_h - 2.0 * spec.side_gap() as f64).max(100.0);
    let want = match spec.len_mode.as_str() { "px" => spec.len_px, "percent" => room * spec.len, _ => content };
    want.max(content).min(room).round() as u32
}

/// a bar down a side: a rounded panel off the edge, its groups top to bottom (the start at the
/// top, the end at the bottom, the middle in the middle; one that fits its modules, one after
/// another). What can be clicked on it, along it (down)
#[allow(clippy::too_many_arguments)]
pub fn paint_side(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    HOVER.with(|h| h.borrow_mut().begin());
    let (fill, _, _, _) = bg_look(p, spec, s);
    let (edge, ew, _) = outline_of(p, spec, s);
    let r = bar_round(wf / s) * s;
    if spec.style == "frame" {
        // (Frame down a side: the frame's side, against the edge and the full height; its line
        // along the inside only, between the corners the top and bottom strips round off)
        if fill.alpha() < 0.995 { crate::finish::flat(&mut pm, &[crate::finish::Flat::Box(0.0, 0.0, wf, hf, 0.0)], spec.opacity); }
        Painter::pill_plain(&mut pm, 0.0, 0.0, wf, hf, 0.0, fill);
        if edge.alpha() > 0.003 && ew > 0.0 {
            let (fw, fr) = spec.frame_wr();
            let cut = fw * s - ew / 2.0 + fr * s;
            let x = if spec.side == 1 { wf - ew } else { 0.0 };
            if hf > 2.0 * cut { Painter::pill_plain(&mut pm, x, cut, ew, hf - 2.0 * cut, 0.0, edge); }
            frame_join(&mut pm, spec, s, edge, ew);
        }
    } else if edge.alpha() <= 0.003 || ew <= 0.0 { rbox(&mut pm, 0.0, 0.0, wf, hf, r, fill); } else {
        rbox(&mut pm, 0.0, 0.0, wf, hf, r, edge);
        crate::notify::clear_inside(&mut pm, ew, ew, wf - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0));
        rbox(&mut pm, ew, ew, wf - 2.0 * ew, hf - 2.0 * ew, (r - ew).max(0.0), fill);
    }
    crate::draw::capped(r.max(0.0), || crate::finish::panel(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, wf.min(hf) / 2.0, s, p.colors.accent));
    let groups = side_groups(spec);
    let (across, cx) = side_inner(p, spec, wf, s);
    // (its clock's digits fade as they change; a preview's don't)
    let clock = (d.bar_id != usize::MAX).then(|| crate::digitfade::bar(d.bar_id) ^ (1 << 38));
    // (more on it than the screen is tall: everything a little smaller, so nothing is cut off)
    let full = s;
    let s = {
        let hs: Vec<f32> = groups.iter().map(|g| zone_v(p, None, g, 0.0, cx, s, across, spec, d, tray, levels, &mut Vec::new())).collect();
        let need = 2.0 * SIDE_PAD * s + hs.iter().sum::<f32>() + hs.iter().filter(|h| **h > 0.0).count().saturating_sub(1) as f32 * spec.section_gap * s;
        if need > hf { s * (hf / need).max(0.4) } else { s }
    };
    let hs: Vec<f32> = groups.iter().map(|g| zone_v(p, None, g, 0.0, cx, s, across, spec, d, tray, levels, &mut Vec::new())).collect();
    let pad = SIDE_PAD * s;
    let top = pad;
    let end = hf - pad - hs[4];
    // (the middle in the middle while there's room; pushed along by a long start or end, never under
    // one: the clock lay under the stats)
    let mid = {
        let g = spec.section_gap.min(8.0) * s;
        let lo = top + if hs[0] > 0.0 { hs[0] + g } else { 0.0 } + if hs[1] > 0.0 { hs[1] + g } else { 0.0 };
        let hi = end - hs[2] - if hs[4] > 0.0 { g } else { 0.0 } - if hs[3] > 0.0 { hs[3] + g } else { 0.0 };
        ((hf - hs[2]) / 2.0).min(hi).max(lo).round()
    };
    let before = (((top + hs[0]) + (if hs[2] > 0.0 { mid } else { end })) / 2.0 - hs[1] / 2.0).round();
    let after = (((if hs[2] > 0.0 { mid + hs[2] } else { top + hs[0] }) + end) / 2.0 - hs[3] / 2.0).round();
    let mut at = [top, before, mid, after, end];
    if spec.len_mode == "fit" {
        let used: Vec<usize> = (0..5).filter(|k| hs[*k] > 0.0).collect();
        let total: f32 = used.iter().map(|k| hs[*k]).sum::<f32>() + used.len().saturating_sub(1) as f32 * spec.section_gap * s;
        let mut y = ((hf - total) / 2.0).round();
        for k in used { at[k] = y; y += hs[k] + spec.section_gap * s; }
    }
    for k in 0..5 {
        if hs[k] <= 0.0 { continue; }
        crate::digitfade::scoped(clock, || zone_v(p, Some(&mut pm), &groups[k], at[k], cx, s, across, spec, d, tray, levels, &mut hits));
    }
    // (what's on it is found in the screen's own measure)
    let k = s / full;
    if k < 0.999 { for h in &mut hits { h.0 *= k; h.1 *= k; } }
    hits
}

#[cfg(test)]
mod desk_tests {
    use super::Spec;
    use serde_json::json;

    #[test]
    fn taskbar_edge_follows_the_setting() {
        assert_eq!(Spec::desk_edge(&json!({ "desktop": { "edge": "left" } })), "left");
        assert_eq!(Spec::desk_edge(&json!({ "desktop": { "edge": "bar" }, "bar": { "position": "bottom" } })), "bottom");
        assert_eq!(Spec::desk_edge(&json!({ "desktop": { "edge": "bar" } })), "top");
        // (where the dock is: its edge while it's on, the bottom without one)
        assert_eq!(Spec::desk_edge(&json!({ "dock": { "position": "right" } })), "right");
        assert_eq!(Spec::desk_edge(&json!({ "dock": { "position": "right", "enabled": false } })), "bottom");
        assert_eq!(Spec::desk_edge(&json!({})), "bottom");
    }

    #[test]
    fn taskbar_is_the_bar_with_start_and_apps() {
        let bar = json!({ "modules": { "left": ["clock"], "center": ["media"], "right": ["tray", "power"] }, "position": "top", "height": 36 });
        // (off: the bar as it is)
        let off = Spec::of(&json!({ "bar": bar }));
        assert!(!off.desk && off.side == 0 && !off.bottom && off.height == 36);
        assert_eq!(off.zones[3], vec!["media"]);
        // (on: at the taskbar's edge and size, the start button and the apps in its middle, the
        // bar's own middle at the start of its right end)
        let on = Spec::of(&json!({ "bar": bar, "desktop": { "enabled": true, "edge": "bottom" } }));
        assert!(on.desk && on.bottom && on.side == 0 && on.height == 48);
        assert_eq!(on.zones[1], vec!["clock"]);
        assert_eq!(on.zones[3], vec!["start", "taskbar"]);
        assert_eq!(on.zones[5], vec!["media", "tray", "power"]);
        // (the apps at the start)
        let first = Spec::of(&json!({ "bar": bar, "desktop": { "enabled": true, "appsAt": "start", "edge": "right" } }));
        assert_eq!(first.side, 2);
        assert_eq!(first.zones[1], vec!["start", "taskbar"]);
        assert_eq!(first.zones[5], vec!["clock", "media", "tray", "power"]);
        // (nothing in the middle: the two between never one on the other, each with the same room round it)
        let (a, b) = super::between_both(100.0, 1000.0, 120.0, 60.0);
        assert_eq!((a, b), (340.0, 700.0));
        assert!(a + 120.0 <= b && b + 60.0 <= 1000.0);
        // (between the zones: they stay there, either side of the apps)
        let between = json!({ "modules": { "left": ["clock"], "leftMid": ["weather"], "center": ["media"], "midRight": ["stats"], "right": ["power"] } });
        let b = Spec::of(&json!({ "bar": between, "desktop": { "enabled": true } }));
        assert_eq!((b.zones[2].clone(), b.zones[3].clone(), b.zones[4].clone(), b.zones[5].clone()), (vec!["weather".to_string()], vec!["start".to_string(), "taskbar".to_string()], vec!["stats".to_string()], vec!["media".to_string(), "power".to_string()]));
        // (put in the bar by hand: they stay there, the missing one beside the other)
        let own = json!({ "modules": { "left": ["taskbar", "clock"], "center": [], "right": ["power"] } });
        let kept = Spec::of(&json!({ "bar": own, "desktop": { "enabled": true } }));
        assert_eq!(kept.zones[1], vec!["start", "taskbar", "clock"]);
        assert!(kept.zones[3].is_empty());
    }

    #[test]
    fn carried_app_makes_room() {
        // (the first of four carried a slot and a half along: it lands second, the second steps back)
        assert_eq!(super::drop_index(Some((0, 60.0)), 4, 42.0), Some(1));
        // (a pinned one stays with the pinned ones; an open one goes anywhere, and is pinned there)
        assert_eq!((super::reach(1, 4, 6), super::reach(5, 4, 6)), (4, 6));
        use super::{landed, Landed};
        let all: Vec<usize> = (0..6).collect();
        assert_eq!(landed(&all, 4, 0, 2), Landed::Pinned(0, 2));
        assert_eq!(landed(&all, 4, 5, 1), Landed::Pin(5, 1));
        assert_eq!(landed(&all, 4, 5, 4), Landed::Open(5, 4));
        assert_eq!(landed(&all, 4, 3, 3), Landed::Nothing);
        // (a dock that doesn't show them all: their places in the whole list)
        assert_eq!(landed(&[0, 2, 3, 5], 4, 3, 1), Landed::Pin(5, 2));
        assert_eq!(landed(&[0, 2, 3, 5], 4, 0, 1), Landed::Pinned(0, 2));
        assert_eq!(super::shift_for(Some((0, 60.0)), 4, 1, 42.0), -42.0);
        assert_eq!(super::shift_for(Some((0, 60.0)), 4, 2, 42.0), 0.0);
        assert_eq!(super::shift_for(Some((3, -100.0)), 4, 1, 42.0), 42.0);
    }
}

/// the frame's line carried round something that comes out of the frame along `edge` (pixels):
/// along the frame's inside edge (`base`, across the whole surface), up the curve into its side at
/// `u0`, round its far corners (radius `r`, `depth` out of the frame), down its other side at `u1`
/// and the curve back (radius `e`), on along the edge. Just inside the shape, `w` wide, as the
/// frame's own line is just inside the frame.
#[allow(clippy::too_many_arguments)]
/// `q`: how tall its curves are for their width (1: round; less as it sinks into the frame, so a
/// shallow piece is a wide soft bump, not a little step with tiny corners)
#[allow(clippy::too_many_arguments)]
pub fn joined_line(pm: &mut PixmapMut, edge: &str, base: f32, u0: f32, u1: f32, depth: f32, r: f32, e: f32, q: f32, w: f32, col: Color) {
    joined_line_of(pm, edge, base, u0, u1, depth, r, (e, e), q, w, col);
}
/// the same with each side's curve its own size (a notification pulled along the bar: the one
/// it's pulled away from drawn out longer)
#[allow(clippy::too_many_arguments)]
pub fn joined_line_of(pm: &mut PixmapMut, edge: &str, base: f32, u0: f32, u1: f32, depth: f32, r: f32, (e0, e1): (f32, f32), q: f32, w: f32, col: Color) {
    if w <= 0.0 || u1 <= u0 { return; }
    let o = -w / 2.0;
    let len = if edge == "left" || edge == "right" { pm.height() as f32 } else { pm.width() as f32 };
    // (never under the line's width: the inner edge of a smaller turn went inside out)
    let r = r.min((u1 - u0) / 2.0).max(0.0).max(w);
    let q = q.clamp(0.0, 1.0);
    // (all but in: the frame's line straight across)
    let flat = depth < 0.25;
    // (along the edge u, out of the frame v: the surface's x, y for each edge)
    let at = |u: f32, v: f32| -> (f32, f32) {
        match edge { "top" => (u, base + v), "left" => (base + v, u), "right" => (base - v, u), _ => (u, base - v) }
    };
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let arc = |pts: &mut Vec<(f32, f32)>, cu: f32, cv: f32, ru: f32, rv: f32, a0: f32, a1: f32| {
        let n = 16;
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            pts.push((cu + ru * a.cos(), cv + rv.max(0.0) * a.sin()));
        }
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    pts.push((-w, o));
    if !flat {
        let (ev0, ev1, rv) = (e0 * q, e1 * q, r * q);
        // (the curve up into its first side: around a middle out beside it, the empty side of it)
        arc(&mut pts, u0 - e0, ev0, e0 - o, ev0 - o, -FRAC_PI_2, 0.0);
        // (up its side, round the far corners, down the other side)
        arc(&mut pts, u0 + r, depth - rv, r + o, rv + o, PI, FRAC_PI_2);
        arc(&mut pts, u1 - r, depth - rv, r + o, rv + o, FRAC_PI_2, 0.0);
        arc(&mut pts, u1 + e1, ev1, e1 - o, ev1 - o, PI, 3.0 * FRAC_PI_2);
    }
    pts.push((len + w, o));
    let mut pb = tiny_skia::PathBuilder::new();
    for (k, (u, v)) in pts.into_iter().enumerate() {
        let (x, y) = at(u, v);
        if k == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: whole_stroke(w), line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
}

/// a joined piece's body (the dock out of the frame): its sides straight out of the frame's inside
/// edge at `base`, from `u0` to `u1` along it, `depth` out, its far corners `r` round; the shape its
/// line goes round (joined_line), its curves into the frame aside
pub fn joined_body(edge: &str, base: f32, u0: f32, u1: f32, depth: f32, r: f32, q: f32) -> Option<tiny_skia::Path> {
    if u1 <= u0 || depth <= 0.0 { return None; }
    let r = r.min((u1 - u0) / 2.0).max(0.0);
    let rv = (r * q.clamp(0.0, 1.0)).min(depth);
    let at = |u: f32, v: f32| -> (f32, f32) {
        match edge { "top" => (u, base + v), "left" => (base + v, u), "right" => (base - v, u), _ => (u, base - v) }
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut pts = vec![(u0, -1.0)];
    for (cu, a0, a1) in [(u0 + r, PI, FRAC_PI_2), (u1 - r, FRAC_PI_2, 0.0)] {
        for i in 0..=16 {
            let a = a0 + (a1 - a0) * i as f32 / 16.0;
            pts.push((cu + r * a.cos(), depth - rv + rv * a.sin()));
        }
    }
    pts.push((u1, -1.0));
    let mut pb = tiny_skia::PathBuilder::new();
    for (k, (u, v)) in pts.into_iter().enumerate() {
        let (x, y) = at(u, v);
        if k == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    pb.close();
    pb.finish()
}

/// a bar's clock and visualiser drawn apart from it (#43) look as the bar drawn at once, and a
/// new set of levels drawn in the visualiser's box alone is the bar drawn at once with them
#[cfg(test)]
mod apart_test {
    use super::*;

    #[test]
    fn a_bar_is_never_longer_than_its_screen() {
        for style in ["island", "frame", "solid", "fill"] {
            let spec = Spec::of(&serde_json::json!({"bar": {"style": style, "lengthMode": "percent", "length": 1}}));
            let w = spec.width(1707.0, 400.0);
            assert!(whole_width(w, &spec, 1707.0) <= 1707, "{style}");
            assert_eq!(whole_width(800, &spec, 1707.0), 800 + (2.0 * ear(&spec)).round() as u32);
        }
    }

    // (#62: Now playing as a player: cover, song, three buttons in order; its width as laid out;
    // the player picked but not open: the cover and its name, no buttons; nothing: not there)
    #[test]
    fn now_playing_is_a_player() {
        let v = serde_json::json!({"bar": {"style": "island", "height": 40, "media": {"text": "none"}}});
        let spec = Spec::of(&v);
        let mut p = Painter::new();
        let mh = 30.0;
        let pl = Play { title: "Song".into(), artist: "Artist".into(), playing: true, frac: Some(0.5), there: true, art: String::new() };
        let d = Data { pl: Some(pl.clone()), ..Default::default() };
        let mut hits = Vec::new();
        let w = module(&mut p, None, "media", 0.0, 20.0, 1.0, mh, &spec, &d, &[], &[], &mut hits);
        assert!((w - play_len(mh, 0.0, true)).abs() < 0.01, "{w}");
        let kinds: Vec<Hit> = hits.iter().map(|h| h.2).collect();
        assert_eq!(kinds, vec![Hit::Media, Hit::Player(0), Hit::Player(1), Hit::Player(2)]);
        assert!(hits.windows(2).all(|x| x[0].1 <= x[1].0 + 0.01), "in a row, apart");
        let d = Data { pl: Some(Play { there: false, ..pl }), ..Default::default() };
        let mut hits = Vec::new();
        module(&mut p, None, "media", 0.0, 20.0, 1.0, mh, &spec, &d, &[], &[], &mut hits);
        assert_eq!(hits.iter().map(|h| h.2).collect::<Vec<_>>(), vec![Hit::Media]);
        let mut hits = Vec::new();
        assert_eq!(module(&mut p, None, "media", 0.0, 20.0, 1.0, mh, &spec, &Data::default(), &[], &[], &mut hits), 0.0);
        // (sizes: the cover never smaller than 16 or bigger than 34)
        assert_eq!(play_parts(8.0, 0.0, true).0, 16.0);
        assert_eq!(play_parts(60.0, 10.0, false), (34.0, 10.0, 0.0));
    }

    // (a short title on a bar a little too short: it gives way too. Only a title near the widest
    // it may be was cut, so with "Song one" the zones overlapped by what was missing)
    #[test]
    fn a_short_song_gives_way_too() {
        let right = ["updates", "gaming", "search", "nightlight", "awake", "shuffle", "network", "power"];
        let bar = |text: &str| Spec::of(&serde_json::json!({"bar": {"style": "island", "lengthMode": "percent", "media": {"text": text}, "modules": {"left": ["search", "clock", "cc"], "center": ["media"], "right": right}}}));
        let pl = Play { title: "Song one".into(), artist: "A".into(), playing: true, frac: Some(0.3), there: true, art: String::new() };
        let d = Data { pl: Some(pl), ..Default::default() };
        let over_at = |spec: &Spec, w: u32| {
            let mut c = vec![0u8; (w * spec.height.max(30) * 4) as usize];
            let mut hits = paint(&mut Painter::new(), &mut c, w, spec.height.max(30), 1.0, spec, &d, &[], &[]);
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            hits.windows(2).map(|x| x[0].1 - x[1].0).fold(0.0f32, f32::max)
        };
        // (wherever the bar holds the player with no text at all, it holds it with this title:
        // cut as far as it takes)
        let (with, none) = (bar("title"), bar("none"));
        let mut tried = 0;
        for w in (520..=1100).step_by(10) {
            if over_at(&none, w) > 0.01 { continue; }
            tried += 1;
            let over = over_at(&with, w);
            assert!(over <= 0.01, "{w} wide: zones overlap by {over}");
        }
        assert!(tried > 10, "no width tried");
    }

    // (#62: a long song on a bar too short for it all: the song cut shorter, nothing over the
    // next module (the player's last button sat on Updates, which then couldn't be clicked))
    #[test]
    fn long_song_never_covers_a_module() {
        let right = ["updates", "gaming", "search", "nightlight", "awake", "shuffle", "network", "power"];
        let v = serde_json::json!({"bar": {"style": "island", "lengthMode": "percent", "modules": {"left": ["search", "clock", "cc"], "center": ["media"], "right": right}}});
        let spec = Spec::of(&v);
        let pl = Play { title: "She Want a Song Like Me (feat. Somebody With a Very Long Name) [Extended Mix]".into(), artist: "A".into(), playing: true, frac: Some(0.3), there: true, art: String::new() };
        let d = Data { pl: Some(pl), ..Default::default() };
        let (w, h) = (760u32, spec.height.max(30));
        let mut c = vec![0u8; (w * h * 4) as usize];
        let mut hits = paint(&mut Painter::new(), &mut c, w, h, 1.0, &spec, &d, &[], &[]);
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(hits.windows(2).all(|x| x[0].1 <= x[1].0 + 0.01), "overlap: {hits:?}");
        let up = hits.iter().find(|h| h.2 == Hit::Updates).expect("updates drawn");
        let mid = (up.0 + up.1) / 2.0;
        assert_eq!(hits.iter().find(|h| mid >= h.0 && mid <= h.1).map(|h| h.2), Some(Hit::Updates));
        assert!(hits.iter().any(|h| h.2 == Hit::Player(2)), "the player still whole");
        // (room enough: nothing cut)
        assert_eq!(zones_over(1000.0, 10.0, [100.0, 0.0, 200.0, 0.0, 100.0], true), 0.0);
        assert_eq!(zones_over(400.0, 10.0, [100.0, 0.0, 200.0, 0.0, 150.0], true), 120.0);
        assert_eq!(zones_over(400.0, 10.0, [100.0, 0.0, 200.0, 0.0, 150.0], false), 70.0);
    }

    #[test]
    fn parts_drawn_apart_are_the_same_bar() {
        let v = serde_json::json!({"bar": {"style": "island", "modules": {"left": ["clock", "visualizer"], "center": [], "right": []}, "vis": {"always": true, "bars": 12}, "clock": {"seconds": true}}});
        let spec = Spec::of(&v);
        let d = Data { hms: (10, 0, 37), media: "A song".into(), bar_id: 5, ..Default::default() };
        let (w, h) = (900u32, spec.height.max(30));
        let n = (w * h * 4) as usize;
        let mut p = Painter::new();
        let lv = |k: usize| (0..24).map(|i| ((i * 37 + k * 11) % 10) as f32 / 10.0).collect::<Vec<f32>>();
        let at_once = |p: &mut Painter, levels: &[f32]| { let mut c = vec![0u8; n]; paint(p, &mut c, w, h, 1.0, &spec, &d, &[], levels); c };
        let _ = at_once(&mut p, &lv(0));
        let a = at_once(&mut p, &lv(0));
        crate::digitfade::record();
        let mut b = vec![0u8; n];
        paint(&mut p, &mut b, w, h, 1.0, &spec, &d, &[], &lv(0));
        let rec = crate::digitfade::recorded();
        assert_eq!(rec.vis.len(), 1, "the visualiser noted");
        assert!(!rec.calls.is_empty(), "the clock noted");
        let base = b.clone();
        rec.replay(&mut p, &mut PixmapMut::from_bytes(&mut b, w, h).unwrap(), &lv(0));
        let differ = |x: &[u8], y: &[u8]| x.iter().zip(y).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
        assert!(differ(&a, &b) < 8, "{} bytes differ", differ(&a, &b));
        // (new levels: the boxes laid back, the parts drawn again)
        let areas = rec.areas(w, h);
        let mut last = b.clone();
        for &(x0, y0, x1, y1) in &areas { for y in y0..y1 { let o = (y * w * 4) as usize; last[o + x0 as usize * 4..o + x1 as usize * 4].copy_from_slice(&base[o + x0 as usize * 4..o + x1 as usize * 4]); } }
        rec.replay(&mut p, &mut PixmapMut::from_bytes(&mut last, w, h).unwrap(), &lv(3));
        let c = at_once(&mut p, &lv(3));
        assert!(differ(&c, &last) < 8, "{} bytes differ with new levels", differ(&c, &last));
        assert!(differ(&a, &c) > 20, "the levels did change the picture");
    }
}

#[cfg(test)]
mod star_test {
    use super::*;
    /// the stars: from the first workspace to the third, in each switching animation. The lit one
    /// ends where it belongs and all of it is inside the bar ($STARS_PNG: the pictures, one
    /// animation a row)
    #[test]
    fn the_star_travels() {
        let (w, h) = (150u32, 38u32);
        let s = 2.0f32;
        let anims = ["worm", "slide", "bouncy", "hop", "fade", "grow", "none"];
        let (cw, ch) = ((w as f32 * s) as u32, (h as f32 * s) as u32);
        let mut sheet = Pixmap::new(cw * 8, ch * anims.len() as u32).unwrap();
        sheet.fill(Color::from_rgba8(0x5a, 0x3d, 0x30, 255));
        let mut off = Vec::new();
        let mut p = Painter::new();
        for (row, anim) in anims.iter().enumerate() {
            let spec = Spec::of(&serde_json::json!({"bar": {"style": "island", "workspaces": "stars", "ws": {"anim": anim}}}));
            let data = |lit: u64| Data { ws: (1..=4u64).map(|i| crate::niri::Workspace { id: 70 + i, idx: i, output: None, active: i == lit, focused: i == lit, has_windows: i <= 3 }).collect(), bar_id: 900 + row, ..Data::sample() };
            let at = |p: &mut Painter, lit: u64| { let mut pm = Pixmap::new(cw, ch).unwrap(); sample_of(p, &mut pm.as_mut(), ch as f32 / 2.0, s, &spec, &data(lit)); pm };
            let mut last = at(&mut p, 1);
            for f in 0..8 {
                let lit = if f == 0 { 1 } else { 3 };
                last = at(&mut p, lit);
                crate::draw::blit_over(&mut sheet.as_mut(), &last, (cw * f) as i32, (ch * row as u32) as i32, None);
                assert!((0..cw).all(|x| last.pixel(x, 0).unwrap().alpha() == 0 && last.pixel(x, ch - 1).unwrap().alpha() == 0), "{anim}: inside the bar");
                if f > 0 { std::thread::sleep(std::time::Duration::from_millis(if f == 7 { 0 } else { 55 })); }
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
            last = { let _ = last; at(&mut p, 3) };
            // (how tall the drawing is in each column: tallest in the third star's)
            let tall = |x: u32| (0..ch).filter(|y| last.pixel(x, *y).unwrap().alpha() > 120).count();
            let best = (0..cw).max_by_key(|x| tall(*x)).unwrap() as f32 / s;
            // (7 in, then two small ones of 12 and their gaps of 5, then half of the big one)
            off.push((*anim, best - (7.0 + 2.0 * 17.0 + 9.5)));
        }
        if let Ok(out) = std::env::var("STARS_PNG") { sheet.save_png(out).unwrap(); }
        assert!(off.iter().all(|o| o.1.abs() < 1.6), "the lit star's place, off by: {off:?}");
    }
    /// on to another workspace while the mark is still on its way: it goes on from where it is
    /// (it jumped), and the numbers it's over are there all the way (they were gone)
    #[test]
    fn the_mark_never_jumps_and_keeps_its_numbers() {
        for (n, anim) in ["worm", "slide", "hop"].into_iter().enumerate() {
            let spec = Spec::of(&serde_json::json!({"bar": {"style": "island", "workspaces": "numbers", "ws": {"anim": anim}}}));
            let mut p = Painter::new();
            p.colors.accent = Color::WHITE;
            let data = |lit: u64| Data { ws: (1..=6u64).map(|i| crate::niri::Workspace { id: 170 + i, idx: i, output: None, active: i == lit, focused: i == lit, has_windows: false, ..Default::default() }).collect(), bar_id: 9100 + n, ..Data::sample() };
            // (the mark's left and right side, and the dark pixels in it: its numbers)
            let mut at = |lit: u64| {
                let mut pm = Pixmap::new(400, 76).unwrap();
                sample_of(&mut p, &mut pm.as_mut(), 38.0, 2.0, &spec, &data(lit));
                let on: Vec<u32> = (0..400).filter(|x| (0..76).filter(|y| { let c = pm.pixel(*x, *y).unwrap(); c.alpha() > 200 && c.red() > 200 }).count() > 12).collect();
                let (a, b) = (on.first().copied().unwrap_or(0), on.last().copied().unwrap_or(0));
                let dark = (a..=b).map(|x| (30..46).filter(|y| { let c = pm.pixel(x, *y).unwrap(); c.alpha() > 200 && c.red() < 90 }).count()).sum::<usize>();
                (a as f32, b as f32, dark)
            };
            let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
            at(1);
            at(5);
            wait(130);
            let was = at(5);
            let now = at(2);
            assert!((was.0 - now.0).abs() < 14.0 && (was.1 - now.1).abs() < 14.0, "{anim}: from {was:?} to {now:?}");
            wait(700);
            let end = at(2);
            assert!(end.2 > 4, "{anim}: its number: {end:?}");
            at(3);
            wait(330);
            let near = at(3);
            assert!(near.2 > 4, "{anim}: its number before it has quite come to rest: {near:?}");
        }
    }
    fn sample_of(p: &mut Painter, pm: &mut PixmapMut, mid: f32, s: f32, spec: &Spec, d: &Data) { module(p, Some(pm), "workspaces", 0.0, mid, s, (spec.height as f32 - 10.0) * s, spec, d, &[], &[], &mut Vec::new()); }
}

/// the bar down a side: laid out in the middle of what its line leaves
#[cfg(test)]
mod side_tests {
    use super::*;
    use serde_json::json;
    fn data() -> Data {
        let mut d = Data::sample();
        d.bar_id = usize::MAX;
        d.net = "signal_wifi_4_bar".into(); d.volume = Some((0.56, false)); d.battery = Some((0.72, false)); d.layout = "English".into();
        d.notes = 3; d.bt = Some((true, 1)); d.hms = (0, 38, 12);
        d
    }
    fn bar(b: serde_json::Value) -> Spec { Spec::of(&json!({ "bar": b })) }
    fn draw(p: &mut Painter, spec: &Spec, d: &Data, h: u32, s: u32) -> (tiny_skia::Pixmap, Vec<(f32, f32, Hit)>) {
        let (w, h) = (spec.height * s, h * s);
        let mut px = tiny_skia::Pixmap::new(w, h).unwrap();
        let hits = paint_side(p, px.data_mut(), w, h, s as f32, spec, d, &[], &[]);
        (px, hits)
    }
    // (#100: the ring makes the sound's module wider by what the ring is wider than the icon, hits
    // go where they did, and the microphone is a module of its own with its own hit)
    #[test]
    fn the_level_ring_and_the_microphone_module() {
        let mut p = Painter::new();
        let d = Data::sample();
        let wide = |p: &mut Painter, b: serde_json::Value, name: &str| { let mut hits = Vec::new(); let w = module(p, None, name, 10.0, 20.0, 1.0, 30.0, &bar(b), &d, &[], &[], &mut hits); (w, hits) };
        let (plain, h0) = wide(&mut p, json!({}), "sound");
        let (ringed, h1) = wide(&mut p, json!({"sound": {"ring": true}}), "sound");
        assert_eq!(ringed - plain, 6.0, "the ring is 24 across, the icon 18");
        assert!(matches!(h0[0].2, Hit::Sound) && matches!(h1[0].2, Hit::Sound));
        let (alone, _) = wide(&mut p, json!({"soundPercent": false, "sound": {"ring": true}}), "sound");
        assert_eq!(alone, 7.0 + 24.0 + 7.0);
        // (in a slim module the ring is smaller, never under 16)
        let mut hits = Vec::new();
        let slim = module(&mut p, None, "sound", 0.0, 9.0, 1.0, 18.0, &bar(json!({"soundPercent": false, "sound": {"ring": true}})), &d, &[], &[], &mut hits);
        assert_eq!(slim, 7.0 + 16.0 + 7.0);
        let (mic, hm) = wide(&mut p, json!({}), "mic");
        assert_eq!(mic, 7.0 + 24.0 + 7.0, "its ring is on from the start, its number off");
        assert!(matches!(hm[0].2, Hit::Mic));
        let (mic_n, _) = wide(&mut p, json!({"mic": {"ring": false, "number": true}}), "mic");
        assert!(mic_n > 7.0 + 18.0 + 7.0);
        // (drawn: the ring's accent is there, three quarters round for the sample's 60 %… of the sound)
        let mut pm = Pixmap::new(80, 40).unwrap();
        let mut hits = Vec::new();
        module(&mut p, Some(&mut pm.as_mut()), "sound", 10.0, 20.0, 1.0, 30.0, &bar(json!({"soundPercent": false, "sound": {"ring": true}})), &d, &[], &[], &mut hits);
        // (the top of the ring: 12 o'clock, where the level starts)
        let top = pm.pixel(10 + 7 + 12, 20 - 11).unwrap();
        assert!(top.alpha() > 100, "nothing drawn where the ring starts");
    }
    // (the line took its room from one side only: everything stood off to it, the pills against it)
    #[test]
    fn a_side_bar_is_centred_beside_its_line() {
        let mut p = Painter::new();
        for (side, line) in [("left", 4.0), ("right", 4.0), ("left", 1.0), ("right", 8.0)] {
            let spec = bar(json!({"style": "frame", "position": side, "outline": "accent", "outlineWidth": line, "pills": true, "modules": {"center": ["search"]}}));
            let (px, _) = draw(&mut p, &spec, &data(), 400, 2);
            let (w, y) = (px.width(), 200 * 2 - 20);
            let at = |x: u32| { let c = px.pixel(x, y).unwrap(); (c.red(), c.green(), c.blue()) };
            let ground = at(if side == "left" { 1 } else { w - 2 });
            let lw = (line * 2.0) as u32;
            let (a, z) = if side == "left" { (0, w - lw) } else { (lw, w) };
            let first = (a..z).find(|x| at(*x) != ground).unwrap();
            let last = (a..z).rev().find(|x| at(*x) != ground).unwrap();
            let (l, r) = (first - a, z - 1 - last);
            assert!(l.abs_diff(r) <= 1 && l >= 4, "{side} {line}: {l} px one side, {r} the other");
        }
    }
    // (nothing runs into the next, and what's clicked lies where it's drawn)
    #[test]
    fn a_side_bar_measures_as_it_draws() {
        let mut p = Painter::new();
        let spec = bar(json!({"style": "solid", "position": "left", "lengthMode": "fit", "pills": true, "modules": {"left": ["cc", "media", "sound"], "center": ["clock"], "right": ["battery", "notifications", "keyboard", "bluetooth", "power"]}}));
        let d = data();
        let long = side_len(&mut p, &spec, &d, &[], 2000.0);
        let (_, hits) = draw(&mut p, &spec, &d, long, 1);
        assert_eq!(hits.len(), 10, "{hits:?}");
        for h in hits.windows(2) { assert!(h[0].1 <= h[1].0 + 0.01, "{h:?}"); }
        assert!(hits.last().unwrap().1 <= long as f32 && hits[0].0 >= 0.0);
    }
    // (a long end pushes the middle along, not over it)
    #[test]
    fn the_middle_keeps_clear_of_a_long_end() {
        let mut p = Painter::new();
        let spec = bar(json!({"style": "frame", "position": "left", "pills": true, "modules": {"left": ["cc"], "center": ["clock"], "right": ["stats", "battery", "keyboard", "bluetooth", "notifications", "network", "sound", "power"]}}));
        let (_, hits) = draw(&mut p, &spec, &data(), 560, 1);
        let mut at: Vec<(f32, f32)> = hits.iter().map(|h| (h.0, h.1)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in at.windows(2) { assert!(w[0].1 <= w[1].0 + 0.6, "{w:?}"); }
        // (with room, it's in the very middle)
        let (_, hits) = draw(&mut p, &spec, &data(), 1400, 1);
        let c = hits.iter().find(|h| matches!(h.2, Hit::Clock)).unwrap();
        assert!(((c.0 + c.1) / 2.0 - 700.0).abs() <= 1.0, "{c:?}");
    }
    /// a sheet of looks to go over by eye: SHEET=file.png cargo test side_sheet -- --ignored
    #[test]
    #[ignore]
    fn side_sheet() {
        let mut p = Painter::new();
        let mods = json!({"left": ["cc", "search", "workspaces", "media"], "center": ["clock"], "right": ["stats", "battery", "keyboard", "bluetooth", "notifications", "network", "sound", "power"]});
        let looks = [json!({"style": "frame", "position": "left", "outline": "accent", "outlineWidth": 4, "pills": true, "gap": 10}), json!({"style": "frame", "position": "right", "outline": "accent", "outlineWidth": 2, "pills": true}),
            json!({"style": "solid", "position": "left", "pills": true, "gap": 6}), json!({"style": "island", "position": "left", "pills": false, "gap": 6}), json!({"style": "frame", "position": "left", "outline": "off", "pills": true, "height": 52, "gap": 8}),
            json!({"style": "frame", "position": "left", "pills": true, "height": 30, "gap": 4})];
        let (s, h) = (2u32, 860u32);
        let mut all = tiny_skia::Pixmap::new(looks.len() as u32 * 80 * s, h * s).unwrap();
        all.fill(Color::from_rgba8(150, 160, 185, 255));
        for (k, l) in looks.iter().enumerate() {
            let mut l = l.clone();
            l["modules"] = mods.clone(); l["workspaces"] = "stars".into(); l["clock"] = json!({"hour12": false});
            let (px, _) = draw(&mut p, &bar(l), &data(), h - 20, s);
            crate::draw::blit_over(&mut all.as_mut(), &px, (k as u32 * 80 * s + 20) as i32, 20, None);
        }
        all.save_png(std::env::var("SHEET").unwrap()).unwrap();
    }
}
