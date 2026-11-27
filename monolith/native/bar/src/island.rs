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
}

/// Desktop mode is off: this bar is the one
pub fn on() -> bool { crate::prefs::load()["desktop"]["enabled"].as_bool() != Some(true) }

impl Spec {
    pub fn load() -> Spec {
        let v = crate::prefs::load();
        let b = &v["bar"];
        let s = |k: &str, d: &str| b[k].as_str().filter(|x| !x.is_empty()).unwrap_or(d).to_string();
        let n = |k: &str, d: f64| b[k].as_f64().unwrap_or(d);
        let shape = s("shape", "island");
        let style = b["style"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if shape == "full" { "fill".into() } else { "island".into() });
        let full = style != "island";
        let len_mode = if style == "frame" { "percent".to_string() } else { b["lengthMode"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| if full { "percent".into() } else { "fit".into() }) };
        let list = |k: &str| -> Vec<String> { b["modules"][k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
        let zones = ["outLeft", "left", "leftMid", "center", "midRight", "right", "outRight"].map(list);
        let free = list("free").into_iter().map(|m| { let at = b["freeAt"][m.as_str()].as_f64().unwrap_or(0.5); (m, at) }).collect();
        let floats = style == "solid" || style == "modular";
        Spec {
            bottom: s("position", "top") == "bottom",
            height: n("height", 40.0).clamp(24.0, 96.0) as u32,
            len: if style == "frame" { 1.0 } else { n("length", 1.0) },
            len_px: n("lengthPx", 1200.0),
            min_w: n("minWidth", 460.0),
            margin: if floats { n("margin", 8.0).max(0.0) as u32 } else { 0 },
            zones, free,
            gap: n("gap", 2.0) as f32,
            section_gap: n("sectionGap", 14.0) as f32,
            vis_always: b["vis"]["always"].as_bool() == Some(true),
            pills: b["pills"].as_bool() == Some(true),
            opacity: n("opacity", 1.0).clamp(0.0, 1.0) as f32,
            stats: b["stats"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| vec!["cpu".into(), "temp".into()]),
            hidden: b["hiddenScreens"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect(),
            len_mode, style,
        }
    }

    /// the bar's length on a screen this wide, holding modules this wide (Theme.barWidth)
    pub fn width(&self, screen_w: f64, content: f64) -> u32 {
        let room = (screen_w - 2.0 * self.margin as f64).max(100.0);
        let want = match self.len_mode.as_str() { "px" => self.len_px, "percent" => room * self.len, _ => self.min_w.max(content) };
        want.max(content).min(room).round() as u32
    }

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
}

const PAD: f32 = 12.0; // Theme.islandPad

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
            // each: its icon (15 px, dimmed) and number, room kept for "99%" so it doesn't jitter
            let all = [("cpu", "memory", format!("{}%", d.cpu)), ("mem", "data_usage", format!("{}%", d.mem)), ("temp", "thermostat", format!("{}°", d.temp.round())), ("gpu", "videogame_asset", format!("{}%", d.gpu))];
            let items: Vec<_> = all.iter().filter(|a| spec.stats.iter().any(|w| w == a.0)).collect();
            let mut cx = x + 7.0 * s;
            for (k, (_, ic, t)) in items.iter().enumerate() {
                let room = p.width(&format!("99{}", t.chars().last().unwrap_or('%')), small).max(p.width(t, small));
                if let Some(pm) = pm.as_deref_mut() {
                    p.text(pm, &icon(ic).to_string(), cx, mid, 15.0 * s, dim, true);
                    p.text(pm, t, cx + 18.0 * s, mid, small, text, false);
                }
                cx += 18.0 * s + room + if k + 1 < items.len() { 6.0 * s } else { 0.0 };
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
        "bluetooth" => glyph(p, pm, "bluetooth", false, text, Hit::Net, hits),
        "updates" => glyph(p, pm, "system_update_alt", false, text, Hit::Power, hits),
        "notifications" => {
            let unread = d.notes > 0;
            let bell = if d.dnd { "notifications_paused" } else if unread { "notifications_unread" } else { "notifications" };
            let mut w = 7.0 * s + 18.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(bell).to_string(), x + 7.0 * s, mid, 18.0 * s, if unread && !d.dnd { accent } else { text }, if unread { 6 } else { 1 }); }
            if unread {
                let t = d.notes.to_string();
                if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x + w + 6.0 * s, mid, small, dim, false); }
                w += 6.0 * s + p.width(&t, small);
            }
            w += 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Notes));
            w
        }
        "sound" => {
            let (v, muted) = d.volume.unwrap_or((0.0, true));
            let ic = if muted || v == 0.0 { "volume_off" } else if v < 0.4 { "volume_down" } else { "volume_up" };
            let t = format!("{}", (v * 100.0).round());
            if let Some(pm) = pm.as_deref_mut() {
                p.text_k(pm, &icon(ic).to_string(), x + 7.0 * s, mid, 18.0 * s, if muted { dim } else { text }, 6);
                p.text(pm, &t, x + 31.0 * s, mid, small, dim, false);
            }
            let w = 7.0 * s + 18.0 * s + 6.0 * s + p.width("100", small).max(p.width(&t, small)) + 7.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Sound));
            w
        }
        "tray" => {
            // (16 px icons in 28 px cells, 2 apart)
            let mut cx = x;
            for (i, t) in tray.iter().enumerate() {
                if let (Some(pm), Some(ic)) = (pm.as_deref_mut(), t) {
                    let k = 16.0 * s / ic.width() as f32;
                    pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, cx + 6.0 * s, mid - 8.0 * s), None);
                }
                hits.push((cx / s, (cx + 28.0 * s) / s, Hit::Tray(i)));
                cx += 28.0 * s + if i + 1 < tray.len() { 2.0 * s } else { 0.0 };
            }
            cx - x
        }
        "clock" => {
            // the hours, minutes and seconds as round pills (the hours on the accent), the date stacked
            // (BarClock: round((height − 14) × 0.78) tall, a little wider)
            let dd = ((spec.height as f32 - 14.0) * 0.78).round() * s;
            let dw = (dd * 1.1).round();
            let _ = mh;
            let mut cx = x + 9.0 * s;
            for (i, v) in [d.hms.0, d.hms.1, d.hms.2].iter().enumerate() {
                let t = format!("{v:02}");
                if let Some(pm) = pm.as_deref_mut() {
                    Painter::pill(pm, cx, mid - dd / 2.0, dw, dd, dd / 2.0, if i == 0 { accent } else { p.colors.softer });
                    let px = (dd * 0.6).round();
                    let tw = p.width_k(&t, px, 5);
                    p.text_k(pm, &t, cx + (dw - tw) / 2.0, mid, px, if i == 0 { p.colors.ink } else { text }, 5);
                }
                cx += dw + 3.0 * s;
            }
            cx += 6.0 * s;
            let dpx = 10.5 * s;
            let tw = p.width(&d.date.0, dpx).max(p.width(&d.date.1, dpx));
            if let Some(pm) = pm.as_deref_mut() {
                p.text(pm, &d.date.0, cx, mid - 6.0 * s, dpx, dim, false);
                p.text(pm, &d.date.1, cx, mid + 7.0 * s, dpx, dim, false);
            }
            let w = cx + tw + 9.0 * s - x;
            hits.push((x / s, (x + w) / s, Hit::Clock));
            w
        }
        "weather" => {
            let Some(wt) = &d.weather else { return 0.0 };
            let mut cx = x + 9.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon(crate::desk::weather_icon(wt.code, wt.day)).to_string(), cx, mid, 17.0 * s, dim, true); }
            cx += 23.0 * s;
            let t = format!("{}°C", wt.temp.round());
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, 12.0 * s, text, false); }
            cx += p.width(&t, 12.0 * s) + 6.0 * s;
            let dsc = crate::desk::describe(wt.code);
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, dsc, cx, mid, 12.0 * s, dim, false); }
            cx += p.width(dsc, 12.0 * s) + 9.0 * s;
            hits.push((x / s, cx / s, Hit::Clock));
            cx - x
        }
        "workspaces" => {
            // "lines": a stroke each, the active one tall
            let mut cx = x + 9.0 * s;
            for (k, wsp) in d.ws.iter().enumerate() {
                let (lh, col) = if wsp.active { (22.0, text) } else if wsp.has_windows { (12.0, dim) } else { (8.0, p.colors.faint) };
                if let Some(pm) = pm.as_deref_mut() { Painter::pill(pm, cx, mid - lh * s / 2.0, 4.0 * s, lh * s, 2.0 * s, col); }
                hits.push((cx / s - 4.0, cx / s + 8.0, Hit::Workspace(wsp.id)));
                cx += 4.0 * s + if k + 1 < d.ws.len() { 9.0 * s } else { 0.0 };
            }
            cx + 9.0 * s - x
        }
        "title" => {
            if d.title.is_empty() { return 0.0; }
            let mut t = d.title.clone();
            while p.width(&t, 12.0 * s) > 320.0 * s && t.chars().count() > 1 { t.pop(); }
            if t != d.title { t.push('…'); }
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x + 9.0 * s, mid, 12.0 * s, text, false); }
            p.width(&t, 12.0 * s) + 18.0 * s
        }
        "media" => {
            if d.media.is_empty() { return 0.0; }
            let mut t = d.media.clone();
            while p.width(&t, small) > 260.0 * s && t.chars().count() > 1 { t.pop(); }
            if t != d.media { t.push('…'); }
            let mut cx = x + 9.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon("music_note").to_string(), cx, mid, 16.0 * s, dim, true); }
            cx += 22.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, cx, mid, small, text, false); }
            cx += p.width(&t, small) + 9.0 * s;
            hits.push((x / s, cx / s, Hit::Media));
            cx - x
        }
        "visualizer" => {
            if d.media.is_empty() && !spec.vis_always { return 0.0; }
            if let Some(pm) = pm.as_deref_mut() {
                let vals = crate::cava::resample(levels, 9);
                let quiet = vals.iter().all(|v| *v < 0.01);
                crate::desk::bars(pm, x / s + 9.0, mid / s, 46.0, 16.0, &vals, 2.0, 2.0, alpha(accent, if quiet { 0.45 } else { 1.0 }), s);
            }
            hits.push((x / s, (x + 64.0 * s) / s, Hit::Media));
            64.0 * s
        }
        "keyboard" => {
            if d.layout.is_empty() { return 0.0; }
            let t: String = d.layout.chars().take(2).collect::<String>().to_uppercase();
            if let Some(pm) = pm.as_deref_mut() {
                p.text(pm, &icon("keyboard").to_string(), x + 9.0 * s, mid, 16.0 * s, dim, true);
                p.text(pm, &t, x + 31.0 * s, mid, small, text, false);
            }
            let w = 31.0 * s + p.width(&t, small) + 9.0 * s;
            hits.push((x / s, (x + w) / s, Hit::Keyboard));
            w
        }
        "battery" => {
            let Some((lv, charging)) = d.battery else { return 0.0 };
            let ic = if charging { "battery_charging_full" } else if lv > 0.9 { "battery_full" } else if lv > 0.5 { "battery_5_bar" } else if lv > 0.2 { "battery_3_bar" } else { "battery_alert" };
            let t = format!("{}%", (lv * 100.0).round());
            if let Some(pm) = pm.as_deref_mut() {
                p.text(pm, &icon(ic).to_string(), x + 9.0 * s, mid, 18.0 * s, if lv < 0.2 && !charging { danger } else { text }, true);
                p.text(pm, &t, x + 33.0 * s, mid, small, text, false);
            }
            let w = 33.0 * s + p.width(&t, small) + 9.0 * s;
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
            if spec.pills { Painter::pill(pm, cx, mid - mh / 2.0, w, mh, mh / 2.0, alpha(p.colors.frame(), 0.9)); }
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
    (2.0 * PAD + ws.iter().sum::<f32>() + free + used.saturating_sub(1) as f32 * spec.section_gap) as f64
}

/// the bar: its background as its style draws it, the zones in their places
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, d: &Data, tray: &[Option<&Pixmap>], levels: &[f32]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    let mh = (spec.height as f32 - 10.0) * s;
    let mid = hf / 2.0;
    let fill = alpha(p.colors.frame(), spec.opacity);
    let edge = alpha(p.colors.accent, 0.5 * spec.opacity.max(0.4));
    let r = (hf / 2.0).min(16.0 * s);
    match spec.style.as_str() {
        "modular" => {}
        "solid" => {
            Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, edge);
            crate::notify::clear_inside(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s);
            Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s, fill);
        }
        "island" => {
            // (hanging from the edge: the corners there square, the others round)
            // (one shape, its edge's corners past the surface: drawn twice, a see-through fill darkened)
            if spec.bottom { Painter::pill(&mut pm, 0.0, 0.0, wf, hf + r, r, fill); } else { Painter::pill(&mut pm, 0.0, -r, wf, hf + r, r, fill); }
        }
        _ => Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 0.0, fill),
    }
    // the zones: the left from the left end, the right to the right end, the middle in the middle,
    // left-of-middle / right-of-middle halfway between (out-left and out-right at the very ends)
    let z = &spec.zones;
    let left: Vec<String> = z[0].iter().chain(z[1].iter()).cloned().collect();
    let right: Vec<String> = z[5].iter().chain(z[6].iter()).cloned().collect();
    let mut measure = |mods: &[String]| zone(p, None, mods, 0.0, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
    let (lw, cw, rw, lmw, mrw) = (measure(&left), measure(&z[3]), measure(&right), measure(&z[2]), measure(&z[4]));
    let pad = PAD * s;
    let lx = pad;
    let cx = ((wf - cw) / 2.0).round();
    let rx = wf - pad - rw;
    let lmx = (((lx + lw) + (if cw > 0.0 { cx } else { rx })) / 2.0 - lmw / 2.0).round();
    let mrx = (((if cw > 0.0 { cx + cw } else { lx + lw }) + rx) / 2.0 - mrw / 2.0).round();
    let mut places = [(&left, lx, lw), (&z[2], lmx, lmw), (&z[3], cx, cw), (&z[4], mrx, mrw), (&right, rx, rw)];
    // (a bar that fits its modules: the zones one after another, the group in the middle)
    if spec.len_mode == "fit" {
        let used: Vec<usize> = (0..places.len()).filter(|k| places[*k].2 > 0.0).collect();
        let total: f32 = used.iter().map(|k| places[*k].2).sum::<f32>() + used.len().saturating_sub(1) as f32 * spec.section_gap * s;
        let mut x = ((wf - total) / 2.0).round();
        for k in used { places[k].1 = x; x += places[k].2 + spec.section_gap * s; }
    }
    for (mods, x, zw) in places {
        if zw <= 0.0 { continue; }
        // (Modular: each zone on its own pill)
        if spec.style == "modular" {
            let (px0, pw) = (x - 8.0 * s, zw + 16.0 * s);
            Painter::pill(&mut pm, px0, 0.0, pw, hf, r, edge);
            crate::notify::clear_inside(&mut pm, px0 + s, s, pw - 2.0 * s, hf - 2.0 * s, r - s);
            Painter::pill(&mut pm, px0 + s, s, pw - 2.0 * s, hf - 2.0 * s, r - s, fill);
        }
        zone(p, Some(&mut pm), mods, x, mid, s, mh, spec, d, tray, levels, &mut hits);
    }
    for (m, at) in &spec.free {
        let mw = module(p, None, m, 0.0, mid, s, mh, spec, d, tray, levels, &mut Vec::new());
        if mw <= 0.0 { continue; }
        let x = (wf * *at as f32 - mw / 2.0).clamp(pad, (wf - pad - mw).max(pad)).round();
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
