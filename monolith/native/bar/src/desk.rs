//! Desktop mode, as Monolith draws it with your settings (measured off the Quickshell shell): the
//! taskbar along the bottom (the stats, game mode, your pinned and open apps, the tray, the
//! notifications, network, sound and power), and the mini bars at the top: the workspaces
//! ("lines": a stroke each, the active one tall) on the left, the weather and the clock (the hours,
//! minutes and seconds as round pills, the hours on the accent; the date stacked) on the right.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::{c, Painter};
use crate::glyphs::icon;

pub const H: u32 = 51;          // bar.height
pub const MARGIN: i32 = 11;     // the mini bars' distance from the screen's edges
pub const DOCK_MARGIN: i32 = 9; // the taskbar's from the bottom
const R: f32 = 16.0;            // their corners

/// the mini bars' distance from the top, and their clock's pills: Desktop mode's, or (Desktop mode
/// off) from your bar's height as the shell's BarClock makes them, round((height − 14) × 0.78)
static MINI_TOP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(MARGIN);
static MINI_PILL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(38);
pub fn mini_top() -> i32 { MINI_TOP.load(std::sync::atomic::Ordering::Relaxed) }
pub fn set_minis(island_h: Option<u32>) {
    use std::sync::atomic::Ordering::Relaxed;
    match island_h {
        Some(h) => { MINI_TOP.store(8, Relaxed); MINI_PILL.store((((h as f32) - 14.0) * 0.78).round().max(16.0) as u32, Relaxed); }
        None => { MINI_TOP.store(MARGIN, Relaxed); MINI_PILL.store(38, Relaxed); }
    }
}

/// a bar's pill: your surface at the panel opacity, a light edge (the shell's "solid" look)
pub fn pill(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    // (the surface at the panel opacity; the style's edge, the accent at half; one layer each)
    let (fill, edge) = (p.colors.frame(), with_alpha(p.colors.accent, 128));
    Painter::pill(pm, x, y, w, h, R * s, edge);
    crate::notify::clear_inside(pm, x + s, y + s, w - 2.0 * s, h - 2.0 * s, R * s - s);
    Painter::pill(pm, x + s, y + s, w - 2.0 * s, h - 2.0 * s, R * s - s, fill);
}

fn with_alpha(col: Color, a: u8) -> Color { let mut x = col; x.set_alpha(a as f32 / 255.0); x }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct App { pub id: String, pub icon: String, pub running: bool, pub focused: bool }

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Bottom { pub cpu: u32, pub mem: u32, pub gpu: u32,
    /// the stats shown (bar.stats): icon and text each
    pub stats: Vec<(&'static str, String)>, pub apps: Vec<App>, pub tray: usize, pub notes: usize, pub dnd: bool, pub net: String, pub volume: Option<(f32, bool)>,
    /// arranging (an app held a second): the pinned ones' count, and the one dragged and how far (px)
    pub editing: bool, pub pinned_n: usize, pub drag: Option<(usize, f32)>,
    /// arranging, animated: how far each app is from its slot (px: the ones making room slide
    /// there, a dropped one settles), and how long it's been arranging (s: the icons wiggle)
    pub offs: Vec<f32>, pub wiggle: Option<f32>,
    /// each app's icon size now, of its own (1: as it is; it grows under the pointer and gives
    /// when pressed, gliding there)
    pub zoom: Vec<f32>,
    /// the start button a grid instead of your distribution's logo (desktop.startIcon "grid")
    pub start_grid: bool,
    /// Desktop mode → Apps on the taskbar: at the start (before the stats), else after them in the middle
    pub apps_first: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Media, Stats, Gaming, Start, App(usize), Tray(usize), Notes, Net, Sound, Power, Workspace(u64), Clock, Unpin(usize), Pin(usize), Add, Done, Night, Awake, Shuffle, Keyboard, Title }

/// where the dragged one lands, and how far each other one moves aside (in slots)
pub fn drop_index(b: &Bottom) -> Option<usize> {
    let (f, d) = b.drag?;
    Some(((f as f32 + d / SLOT).round().max(0.0) as usize).min(b.pinned_n.saturating_sub(1)))
}
/// how many slots app `i` stands aside for the one dragged (`f`, `d` px from its slot)
pub fn shift_for(drag: Option<(usize, f32)>, pinned_n: usize, i: usize) -> f32 {
    let Some((f, d)) = drag else { return 0.0 };
    let t = ((f as f32 + d / SLOT).round().max(0.0) as usize).min(pinned_n.saturating_sub(1));
    if i == f || i >= pinned_n { 0.0 } else if f < t && i > f && i <= t { -1.0 } else if f > t && i >= t && i < f { 1.0 } else { 0.0 }
}
/// a slot's width (logical)
pub const SLOT_W: f32 = SLOT;

/// how wide the taskbar is for what's in it (logical)
pub fn bottom_width(p: &mut Painter, b: &Bottom) -> u32 {
    let mut m = Measure::default();
    // (the tray's icons take their room too: measured without them the taskbar was that much too
    // short, and its last ones, the network, the sound and the power button, were cut off its end)
    let tray: Vec<Option<&Pixmap>> = vec![None; b.tray];
    layout(p, b, 1.0, &mut m, None, &tray);
    m.w.ceil() as u32
}

#[derive(Default)]
struct Measure { w: f32 }

const PAD: f32 = 27.0;
const CELL: f32 = 46.0;   // desktop.height 52 less 6
const SLOT: f32 = 50.0;
const ISZ: f32 = 29.0;

/// the taskbar's layout, drawn when `pm` is given; returns its controls (logical x ranges)
fn layout(p: &mut Painter, b: &Bottom, s: f32, m: &mut Measure, mut pm: Option<&mut PixmapMut>, tray: &[Option<&Pixmap>]) -> Vec<(f32, f32, Hit)> {
    let mut hits = Vec::new();
    let mid = H as f32 * s / 2.0;
    let (text, dim) = (p.colors.text, p.colors.dim);
    let tpx = 11.0 * s;
    let mut x = PAD * s;
    // (Apps on the taskbar → At the start: the start button and the apps lead, the stats after them)
    let stats_x = if b.apps_first { None } else { Some(x) };
    if b.apps_first { x = apps_part(p, b, s, mid, x, &mut pm, &mut hits); x += 34.0 * s; }
    if stats_x.is_some() || b.apps_first {
    // the stats: an icon and a number each
    let x_stats = x;
    for (ic, t) in &b.stats {
        if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon(ic).to_string(), x, mid, 14.0 * s, dim, true); }
        x += 18.0 * s;
        let t = t.clone();
        if let Some(pm) = pm.as_deref_mut() { p.text(pm, &t, x, mid, tpx, text, false); }
        x += p.width(&t, tpx) + 10.0 * s;
    }
    hits.push((x_stats / s, x / s, Hit::Stats));
    x += 7.0 * s;
    if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon("sports_esports").to_string(), x, mid, 18.0 * s, text, true); }
    hits.push((x / s - 6.0, x / s + 24.0, Hit::Gaming));
    x += 18.0 * s + 23.0 * s;
    }
    if !b.apps_first { x = apps_part(p, b, s, mid, x, &mut pm, &mut hits); }
    x += 34.0 * s;
    tail(p, b, s, mid, x, m, pm, tray, hits)
}

/// the start button and the apps (and, arranging, add and done) from `x`; where they end
fn apps_part(p: &mut Painter, b: &Bottom, s: f32, mid: f32, mut x: f32, pm: &mut Option<&mut PixmapMut>, hits: &mut Vec<(f32, f32, Hit)>) -> f32 {
    let (text, dim) = (p.colors.text, p.colors.dim);
    // the start button: your distribution's logo, or a grid (Settings → Desktop mode → Start button)
    let cell = CELL * s;
    if let Some(pm) = pm.as_deref_mut() {
        if b.start_grid {
            crate::cc::glyph_f(p, pm, "apps", (x + cell / 2.0) / s, mid / s, 26.0, p.colors.accent, s, true);
        } else {
            let g = distro_logo().to_string();
            let gw = p.width_k(&g, 27.0 * s, 4);
            p.text_k(pm, &g, x + (cell - gw) / 2.0, mid, 27.0 * s, p.colors.accent, 4);
        }
    }
    hits.push((x / s, x / s + SLOT, Hit::Start));
    x += SLOT * s;
    // the apps: a cell each, the open ones marked under, the focused one on the selection colour
    let sel = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let x_apps = x;
    for (i, a) in b.apps.iter().enumerate() {
        let x_slot = x;
        // (arranging: the dragged one under the pointer, the others making room)
        {
        let x = x + match b.drag { Some((f, d)) if f == i => d * s, _ => b.offs.get(i).copied().unwrap_or(0.0) * s };
        if let Some(pm) = pm.as_deref_mut() {
            if b.editing && b.drag.is_some_and(|(f, _)| f == i) { Painter::pill(pm, x, mid - cell / 2.0, cell, cell, 14.0 * s, hi); }
            else if a.focused && !b.editing { Painter::pill(pm, x, mid - cell / 2.0, cell, cell, 14.0 * s, sel); }
            if a.running {
                let along = if a.focused { cell * 0.32 } else { cell * 0.1 };
                Painter::pill(pm, x + (cell - along) / 2.0, mid + cell / 2.0 - 4.0 * s, along, 3.0 * s, 1.5 * s, if a.focused { p.colors.accent } else { dim });
            }
        }
        if let Some(pm) = pm.as_deref_mut() {
            // (arranging: each icon rocks a little, each a moment after the last, as the shell's
            // did: 2.4 degrees either way, about twice a second; the one carried hangs still)
            let deg = match b.wiggle.filter(|_| b.drag.is_none_or(|(f, _)| f != i)) {
                Some(t) => 2.4 * ((t - ((i * 53) % 140) as f32 / 1000.0) / 0.52 * std::f32::consts::TAU).sin(),
                None => 0.0,
            };
            draw_app_icon(pm, a, x + cell / 2.0, mid, ISZ * s, b.zoom.get(i).copied().unwrap_or(1.0), deg);
        }
        // arranging: the cross (a pinned one off) or the pin (an open one kept), its top right
        if b.editing && b.drag.is_none_or(|(f, _)| f != i) {
            let pinned = i < b.pinned_n;
            let d = (cell * 0.4).round();
            let (bx, by) = (x + cell - d + 2.0 * s, mid - cell / 2.0 - 2.0 * s);
            if let Some(pm) = pm.as_deref_mut() {
                let (bg, fg) = if pinned { (p.colors.m("error", (160, 160, 160), 1.0), p.colors.card()) } else { (p.colors.accent, p.colors.m("on_primary", (0, 0, 0), 1.0)) };
                Painter::pill(pm, bx, by, d, d, d / 2.0, bg);
                crate::cc::glyph_f(p, pm, if pinned { "close" } else { "push_pin" }, bx + d / 2.0, by + d / 2.0, d * 0.7, fg, 1.0, true);
            }
            hits.push(((x_slot + cell - d) / s - 2.0, (x_slot + cell) / s + 4.0, if pinned { Hit::Unpin(i) } else { Hit::Pin(i) }));
        }
        }
        hits.push((x_slot / s, x_slot / s + SLOT, Hit::App(i)));
        x = x_slot + SLOT * s;
    }
    let _ = x_apps;
    // arranging: add apps, and done
    if b.editing {
        if let Some(pm) = pm.as_deref_mut() { crate::cc::glyph_f(p, pm, "add", x + cell / 2.0, mid, cell * 0.5, text, 1.0, true); }
        hits.push((x / s, x / s + SLOT, Hit::Add));
        x += SLOT * s;
        if let Some(pm) = pm.as_deref_mut() {
            Painter::pill(pm, x, mid - cell / 2.0, cell, cell, 14.0 * s, p.colors.accent);
            crate::cc::glyph_f(p, pm, "check", x + cell / 2.0, mid, cell * 0.5, p.colors.m("on_primary", (0, 0, 0), 1.0), 1.0, true);
        }
        hits.push((x / s, x / s + SLOT, Hit::Done));
        x += SLOT * s;
    }
    x
}

/// the tray, the notifications, network, sound and power from `x`, and the width measured
#[allow(clippy::too_many_arguments)]
fn tail(p: &mut Painter, b: &Bottom, s: f32, mid: f32, mut x: f32, m: &mut Measure, mut pm: Option<&mut PixmapMut>, tray: &[Option<&Pixmap>], mut hits: Vec<(f32, f32, Hit)>) -> Vec<(f32, f32, Hit)> {
    let (text, dim) = (p.colors.text, p.colors.dim);
    let tpx = 11.0 * s;
    let cell = CELL * s;
    let _ = (cell, dim, tpx, text);
    // the tray's icons, then the notifications, network, sound and power
    for (i, t) in tray.iter().enumerate() {
        if let (Some(pm), Some(ic)) = (pm.as_deref_mut(), t) {
            let k = 18.0 * s / ic.width() as f32;
            pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, x, mid - 9.0 * s), None);
        }
        hits.push((x / s - 6.0, x / s + 24.0, Hit::Tray(i)));
        x += 18.0 * s + 16.0 * s;
    }
    let _ = b.tray;
    let bell = if b.dnd { "notifications_paused" } else if b.notes > 0 { "notifications_unread" } else { "notifications" };
    let unread = b.notes > 0;
    for (name, hit, extra) in [(bell, Hit::Notes, if unread { b.notes.to_string() } else { String::new() }), (b.net.as_str(), Hit::Net, String::new()),
        (match b.volume { Some((_, true)) | Some((0.0, _)) | None => "volume_off", Some((v, _)) if v < 0.4 => "volume_down", _ => "volume_up" }, Hit::Sound, b.volume.map(|(v, _)| format!("{}", (v * 100.0).round())).unwrap_or_default())] {
        let x0 = x;
        // (unread notifications: the bell filled, on the accent unless Do not disturb is on)
        let lit = hit == Hit::Notes && unread;
        let col = if lit && !b.dnd { p.colors.accent } else { text };
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &icon(name).to_string(), x, mid, 18.0 * s, col, if lit { 6 } else { 1 }); }
        x += 18.0 * s;
        if !extra.is_empty() {
            x += 7.0 * s;
            if let Some(pm) = pm.as_deref_mut() { p.text(pm, &extra, x, mid, tpx, dim, false); }
            x += p.width(&extra, tpx);
        }
        hits.push((x0 / s - 6.0, x / s + 6.0, hit));
        x += 15.5 * s;
    }
    x += 5.5 * s;
    if let Some(pm) = pm.as_deref_mut() { p.text(pm, &icon("power_settings_new").to_string(), x, mid, 18.0 * s, dim, true); }
    hits.push((x / s - 6.0, x / s + 24.0, Hit::Power));
    x += 18.0 * s + 18.5 * s;
    m.w = x / s;
    hits
}

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// an app's icon (the theme's, a path), kept for the bar
/// an app's icon, its middle at (cx, cy), `px` across times `zoom` (it grows under the pointer:
/// taken from a bigger picture then, so it stays sharp), turned `deg` degrees
pub fn draw_app_icon(pm: &mut PixmapMut, a: &App, cx: f32, cy: f32, px: f32, zoom: f32, deg: f32) {
    if (zoom - 1.0).abs() < 0.004 && deg == 0.0 {
        if let Some(ic) = icon_of(a, px.round() as u32) { crate::draw::blit_over(pm, &ic, (cx - px / 2.0).round() as i32, (cy - px / 2.0).round() as i32, None); }
        return;
    }
    let src = if zoom > 1.0 { (px * 1.3).ceil() } else { px.round() };
    let Some(ic) = icon_of(a, src as u32) else { return };
    let k = px * zoom / ic.width().max(1) as f32;
    let half = ic.width() as f32 * k / 2.0;
    let tr = tiny_skia::Transform::from_scale(k, k).post_translate(cx - half, cy - half).post_rotate_at(deg, cx, cy);
    pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, None);
}

pub fn icon_of(a: &App, px: u32) -> Option<Pixmap> {
    ICONS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() { *c = Some(crate::icons::Icons::new("#ffffff")); }
        let ic = c.as_mut()?;
        ic.get(&a.icon, px).cloned().or_else(|| ic.get(&a.id.to_lowercase(), px).cloned()).or_else(|| ic.get("application-x-executable", px).cloned())
    })
}

pub fn paint_bottom(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, b: &Bottom, tray: &[Option<&Pixmap>]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mut m = Measure::default();
    layout(p, b, s, &mut m, Some(&mut pm), tray)
}

// ── the mini bars ──

/// the workspaces mini bar's width
pub fn ws_width(n: usize) -> u32 { (24.0 + n.max(1) as f32 * 4.0 + (n.max(1) - 1) as f32 * 9.0).max(40.0) as u32 }

/// a workspace's mark at rest: its height and how lit it is
pub fn ws_look(w: &crate::niri::Workspace) -> (f32, f32) {
    if w.active { (22.0, 1.0) } else if w.has_windows { (12.0, 0.5) } else { (8.0, 0.0) }
}

/// the workspaces' marks; `looks`: each one's height now and how lit it is (0 empty, 0.5 with
/// windows, 1 the one you're on), which glide to where they belong when you switch
pub fn paint_workspaces(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, ws: &[crate::niri::Workspace], looks: &[(f32, f32)]) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    pill(p, &mut pm, 0.0, 0.0, w as f32, h as f32, s);
    let mid = h as f32 / 2.0;
    let n = ws.len().max(1);
    let total = n as f32 * 4.0 * s + (n - 1) as f32 * 9.0 * s;
    let mut x = (w as f32 - total) / 2.0;
    let mut hits = Vec::new();
    let mix = |a: Color, b: Color, k: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(b);
    for (k, wsp) in ws.iter().enumerate() {
        let (lh, tone) = looks.get(k).copied().unwrap_or(ws_look(wsp));
        let col = if tone <= 0.5 { mix(p.colors.faint, p.colors.dim, (tone * 2.0).clamp(0.0, 1.0)) } else { mix(p.colors.dim, p.colors.text, ((tone - 0.5) * 2.0).clamp(0.0, 1.0)) };
        let lh = lh.max(3.0);
        Painter::pill(&mut pm, x, mid - lh * s / 2.0, 4.0 * s, lh * s, 2.0 * s, col);
        hits.push((x / s - 4.0, x / s + 8.0, Hit::Workspace(wsp.id)));
        x += 13.0 * s;
    }
    hits
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Weather { pub temp: f32, pub code: u32, pub day: bool, pub feels: f32, pub city: String,
    /// the next hours: ("15:00", temperature, code)
    pub hours: Vec<(String, f32, u32)>,
    /// each hour's chance of rain (%), and the next days: ("2026-11-28", high, low, code)
    pub rain: Vec<u32>,
    pub days: Vec<(String, f32, f32, u32)> }

pub fn weather_icon(code: u32, day: bool) -> &'static str {
    match code {
        0 => if day { "clear_day" } else { "clear_night" },
        1 | 2 => if day { "partly_cloudy_day" } else { "partly_cloudy_night" },
        3 => "cloud",
        4..=48 => "foggy",
        49..=57 => "rainy_light",
        58..=67 => "rainy",
        68..=77 => "weather_snowy",
        78..=82 => "rainy_heavy",
        83..=86 => "snowing_heavy",
        _ => "thunderstorm",
    }
}
pub fn describe(code: u32) -> &'static str {
    match code { 0 => "Clear", 1 | 2 => "Partly cloudy", 3 => "Cloudy", 4..=48 => "Fog", 49..=57 => "Drizzle", 58..=67 => "Rain", 68..=77 => "Snow", 78..=82 => "Showers", 83..=86 => "Snow showers", _ => "Thunderstorm" }
}

/// the clock mini bar: [weather] [hh][mm][ss] date; returns its width when `canvas` is None
pub fn clock_layout(p: &mut Painter, canvas: Option<(&mut [u8], u32, u32)>, s: f32, hms: (u32, u32, u32), date: (&str, &str), weather: Option<&Weather>) -> u32 {
    let mut pm = canvas.and_then(|(cv, w, h)| { cv.fill(0); PixmapMut::from_bytes(cv, w, h) });
    let h = H as f32 * s;
    let mid = h / 2.0;
    let (text, dim) = (p.colors.text, p.colors.dim);
    if let Some(pm) = pm.as_mut() { let w = pm.width() as f32; pill(p, pm, 0.0, 0.0, w, h, s); }
    // (Desktop mode off: the bar's smaller words, as the shell's clock module has them)
    let compact = MINI_PILL.load(std::sync::atomic::Ordering::Relaxed) < 38;
    let (wpx, dpx) = if compact { (11.5 * s, 10.5 * s) } else { (13.0 * s, 12.0 * s) };
    let mut x = 22.0 * s;
    if let Some(wt) = weather {
        if let Some(pm) = pm.as_mut() { p.text(pm, &icon(weather_icon(wt.code, wt.day)).to_string(), x, mid, 17.0 * s, dim, true); }
        x += 22.0 * s;
        let t = format!("{}°C", wt.temp.round());
        // (cold blue, warm amber: the shell's tint of the temperature)
        let tint = if wt.temp < 18.0 { c(176, 214, 245, 255) } else if wt.temp > 26.0 { c(245, 210, 160, 255) } else { text };
        if let Some(pm) = pm.as_mut() { p.text(pm, &t, x, mid, wpx, tint, false); }
        x += p.width(&t, wpx) + 7.0 * s;
        let d = describe(wt.code);
        if let Some(pm) = pm.as_mut() { p.text(pm, d, x, mid, wpx, dim, false); }
        x += p.width(d, wpx) + 20.0 * s;
    }
    let pill_px = MINI_PILL.load(std::sync::atomic::Ordering::Relaxed) as f32;
    let d = pill_px * s;
    // (Desktop mode's pills are round; the bar's are a little wider than tall, BarClock's)
    let dw = if pill_px >= 38.0 { d } else { (d * 1.1).round() };
    let fpx = if pill_px >= 38.0 { 20.0 * s } else { (pill_px * 0.6).round() * s };
    for (i, v) in [hms.0, hms.1, hms.2].iter().enumerate() {
        let t = format!("{v:02}");
        if let Some(pm) = pm.as_mut() {
            Painter::pill(pm, x, mid - d / 2.0, dw, d, d / 2.0, if i == 0 { p.colors.accent } else { p.colors.softer });
            // (the bar's pills: BarClock's bold digits)
            let k = if pill_px >= 38.0 { 0 } else { 5 };
            let tw = p.width_k(&t, fpx, k);
            p.text_k(pm, &t, x + (dw - tw) / 2.0, mid, fpx, if i == 0 { p.colors.ink } else { text }, k);
        }
        x += dw + 3.0 * s;
    }
    x += 9.0 * s;
    let dw = p.width(date.0, dpx).max(p.width(date.1, dpx));
    let off = if compact { 6.0 } else { 8.0 };
    if let Some(pm) = pm.as_mut() {
        p.text(pm, date.0, x, mid - off * s, dpx, dim, false);
        p.text(pm, date.1, x, mid + (off + 1.0) * s, dpx, dim, false);
    }
    x += dw + 22.0 * s;
    (x / s).ceil() as u32
}

/// your distribution's logo (Symbols Nerd Font, as the shell's start button shows it)
pub fn distro_logo() -> char {
    static LOGOS: &[(&str, char)] = &[
    ("gentoo", '\u{f30d}'),
    ("funtoo", '\u{f30d}'),
    ("calculate", '\u{f30d}'),
    ("arch", '\u{f303}'),
    ("archarm", '\u{f303}'),
    ("cachyos", '\u{f385}'),
    ("endeavouros", '\u{f322}'),
    ("manjaro", '\u{f312}'),
    ("garuda", '\u{f337}'),
    ("artix", '\u{f31f}'),
    ("arcolinux", '\u{f346}'),
    ("archcraft", '\u{f345}'),
    ("biglinux", '\u{f347}'),
    ("crystal", '\u{f348}'),
    ("hyperbola", '\u{f33a}'),
    ("parabola", '\u{f340}'),
    ("debian", '\u{f306}'),
    ("raspbian", '\u{f315}'),
    ("ubuntu", '\u{f31b}'),
    ("kubuntu", '\u{f333}'),
    ("neon", '\u{f331}'),
    ("linuxmint", '\u{f30e}'),
    ("pop", '\u{f32a}'),
    ("elementary", '\u{f309}'),
    ("zorin", '\u{f32f}'),
    ("kali", '\u{f327}'),
    ("parrot", '\u{f329}'),
    ("deepin", '\u{f321}'),
    ("mx", '\u{f33f}'),
    ("tails", '\u{f343}'),
    ("trisquel", '\u{f344}'),
    ("vanilla", '\u{f366}'),
    ("puppy", '\u{f341}'),
    ("fedora", '\u{f30a}'),
    ("nobara", '\u{f380}'),
    ("rhel", '\u{f316}'),
    ("centos", '\u{f304}'),
    ("rocky", '\u{f32b}'),
    ("almalinux", '\u{f31d}'),
    ("qubes", '\u{f342}'),
    ("opensuse", '\u{f314}'),
    ("opensuse-tumbleweed", '\u{f314}'),
    ("opensuse-leap", '\u{f314}'),
    ("suse", '\u{f314}'),
    ("nixos", '\u{f313}'),
    ("guix", '\u{f325}'),
    ("void", '\u{f32e}'),
    ("alpine", '\u{f300}'),
    ("postmarketos", '\u{f374}'),
    ("slackware", '\u{f318}'),
    ("mageia", '\u{f310}'),
    ("solus", '\u{f32d}'),
    ("sabayon", '\u{f317}'),
    ("freebsd", '\u{f30c}')
    ];
    let os = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
    let field = |k: &str| os.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim_matches(|c| c == '"' || c == '\'').to_string()).unwrap_or_default();
    let id = field("ID");
    let like = field("ID_LIKE");
    std::iter::once(id.as_str()).chain(like.split_whitespace()).find_map(|i| LOGOS.iter().find(|(k, _)| *k == i).map(|x| x.1)).unwrap_or('\u{f31a}')
}

// ── the media mini bar (media + visualizer, while a player has something) ──

/// bars (CavaBars, mirrored about the middle): `count` of them in `w`, `minimum` long at rest
#[allow(clippy::too_many_arguments)]
pub fn bars(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32) {
    let n = vals.len().max(1);
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = (v * h * 0.96).clamp(minimum, h);
        let bx = x + i as f32 * (bw + spacing);
        Painter::pill(pm, bx * s, (mid - bh / 2.0) * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s, col);
    }
}

/// the same bars growing from where they're asked to: the bottom, the top, or the middle both ways
#[allow(clippy::too_many_arguments)]
pub fn bars_at(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32, anchor: &str) {
    let n = vals.len().max(1);
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = (v * h * 0.96).clamp(minimum.min(h), h);
        let bx = x + i as f32 * (bw + spacing);
        let by = match anchor { "top" => mid - h / 2.0, "middle" => mid - bh / 2.0, _ => mid + h / 2.0 - bh };
        Painter::pill(pm, bx * s, by * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s, col);
    }
}

/// how the bar's visualiser draws its bars (Bar → Visualiser)
pub struct BarsLook { pub round: f32, pub smooth: bool, pub fade_edges: bool, pub dim_quiet: bool, pub blend: Option<Color> }

/// the bars as the visualiser's settings say: their ends' roundness, one smooth filled shape
/// instead of separate bars, fainter towards the ends, quiet bars dimmer, a second colour blended
/// in across them
#[allow(clippy::too_many_arguments)]
pub fn bars_look(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, h: f32, vals: &[f32], spacing: f32, minimum: f32, col: Color, s: f32, anchor: &str, o: &BarsLook) {
    let n = vals.len().max(1);
    let mix = |a: Color, b: Color, k: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha()).unwrap_or(a);
    // each bar's colour: blended along, fainter at the ends, dimmer when quiet
    let tone = |i: usize, v: f32| {
        let f = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        let mut c = match o.blend { Some(b) => mix(col, b, f), None => col };
        let mut a = c.alpha();
        if o.fade_edges { a *= 0.45 + 0.55 * (1.0 - (f - 0.5).abs() * 2.0).powf(0.6); }
        if o.dim_quiet { a *= 0.55 + 0.45 * v.clamp(0.0, 1.0).sqrt(); }
        c.set_alpha(a.clamp(0.0, 1.0));
        c
    };
    let hgt = |v: f32| (v * h * 0.96).clamp(minimum.min(h), h);
    if o.smooth {
        // one filled shape through the bars' tops, its colour from the first to the last
        let step = w / (n.max(2) - 1) as f32;
        let base = match anchor { "top" => mid - h / 2.0, "middle" => mid, _ => mid + h / 2.0 };
        let top = |i: usize| { let bh = hgt(vals[i]); match anchor { "top" => base + bh, "middle" => mid - bh / 2.0, _ => base - bh } };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(x * s, top(0) * s);
        for i in 1..n {
            let (x0, x1) = (x + (i - 1) as f32 * step, x + i as f32 * step);
            let (y0, y1) = (top(i - 1), top(i));
            let cx = (x0 + x1) / 2.0;
            pb.cubic_to(cx * s, y0 * s, cx * s, y1 * s, x1 * s, y1 * s);
        }
        if anchor == "middle" {
            for i in (0..n).rev() { let bh = hgt(vals[i]); let y = mid + bh / 2.0; let xx = x + i as f32 * step; pb.line_to(xx * s, y * s); }
        } else {
            pb.line_to((x + w) * s, base * s);
            pb.line_to(x * s, base * s);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.anti_alias = true;
            let avg = vals.iter().sum::<f32>() / n as f32;
            let (c0, c1) = (tone(0, avg), tone(n - 1, avg));
            let cm = tone(n / 2, avg);
            match tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(x * s, 0.0), tiny_skia::Point::from_xy((x + w) * s, 0.0),
                vec![tiny_skia::GradientStop::new(0.0, c0), tiny_skia::GradientStop::new(0.5, cm), tiny_skia::GradientStop::new(1.0, c1)], tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                Some(sh) => paint.shader = sh,
                None => paint.set_color(cm),
            }
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
        return;
    }
    let bw = ((w - spacing * (n - 1) as f32) / n as f32).max(1.0);
    for (i, v) in vals.iter().enumerate() {
        let bh = hgt(*v);
        let bx = x + i as f32 * (bw + spacing);
        let by = match anchor { "top" => mid - h / 2.0, "middle" => mid - bh / 2.0, _ => mid + h / 2.0 - bh };
        let r = (bw.min(bh) / 2.0) * o.round;
        Painter::pill_plain(pm, bx * s, by * s, bw * s, bh * s, r * s, tone(i, *v));
    }
}

/// an app's icon by its id alone (a window's app)
pub fn icon_by_id(id: &str, px: u32) -> Option<Pixmap> { icon_of(&App { id: id.to_string(), icon: id.to_lowercase(), running: false, focused: false }, px) }

/// the media mini bar: the cover (turning while it plays), the title, the bars; returns its width
/// when `canvas` is None
#[allow(clippy::too_many_arguments)]
pub fn media_layout(p: &mut Painter, canvas: Option<(&mut [u8], u32, u32)>, s: f32, title: &str, art: Option<&Pixmap>, turn: f32, levels: &[f32]) -> u32 {
    let mut pm = canvas.and_then(|(cv, w, h)| { cv.fill(0); PixmapMut::from_bytes(cv, w, h) });
    let mid = H as f32 / 2.0;
    let mut t = title.to_string();
    while p.width(&t, 11.0 * s) / s > 360.0 && t.chars().count() > 1 { t.pop(); }
    if t != title { t.push('…'); }
    let tw = p.width(&t, 11.0 * s) / s;
    let w = 20.0 + 22.0 + 6.0 + tw + 20.0 + 46.0 + 21.0;
    if let Some(pm) = pm.as_mut() {
        let pw = pm.width() as f32;
        pill(p, pm, 0.0, 0.0, pw, H as f32 * s, s);
        let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        Painter::pill(pm, 20.0 * s, (mid - 11.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, control);
        if let Some(a) = art {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, tiny_skia::PathBuilder::from_circle(31.0 * s, mid * s, 11.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity()); }
            let k = 22.0 * s / a.width().min(a.height()) as f32;
            let tr = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, 20.0 * s, (mid - 11.0) * s).post_rotate_at(turn, 31.0 * s, mid * s);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, mask.as_ref());
        }
        p.text(pm, &t, 48.0 * s, mid * s, 11.0 * s, p.colors.text, false);
        let vals = crate::cava::resample(levels, 9);
        let quiet = vals.iter().all(|v| *v < 0.01);
        let col = with_alpha(p.colors.accent, if quiet { 110 } else { 255 });
        bars(pm, 48.0 + tw + 20.0, mid, 46.0, 16.0, &vals, 2.0, 2.0, col, s);
    }
    w.ceil() as u32
}
