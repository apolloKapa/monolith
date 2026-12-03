//! The desktop's widgets, where the widget editor put them (widgets.items in the settings: a
//! type, its monitor, where on it as a share of its size, how big): a clock, the greeting, your
//! card, the media playing, today's screen time. One design each (the Quickshell shell has many
//! looks per type; the clock's "stretched" one is kept). Each its own little surface just above the
//! wallpaper, on the compositor's frosted glass; drawn again only when what it shows changes.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::{Pixmap, PixmapMut};

use crate::draw::Painter;

#[derive(Clone, Debug)]
pub struct Spec { pub id: String, pub kind: String, pub face: String, pub screen: String, pub x: f64, pub y: f64, pub w: u32, pub h: u32, pub opts: serde_json::Value, pub dh: f64 }

/// the widgets as placed (the desktop's)
pub fn load() -> Vec<Spec> {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    parse(&v["widgets"]["items"], false)
}

/// the lock screen's widgets, where its password box goes (a share of the screen) and on which screen
pub fn load_lock() -> (Vec<Spec>, Option<(f64, f64)>, String) {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let l = &v["lock"];
    let at = l["password"]["x"].as_f64().zip(l["password"]["y"].as_f64());
    (parse(&l["items"], true), at, l["passwordScreen"].as_str().unwrap_or("").to_string())
}

/// a look this shell draws
pub fn drawn(kind: &str, face: &str) -> bool {
    if face == "dot" && matches!(kind, "clock" | "date" | "weather" | "media" | "cpu" | "ram" | "temp" | "disk" | "battery" | "wellbeing") { return true; }
    if face == "cyber" || kind == "fingerprint" { return true; }
    matches!((kind, face), ("clock", "stretched" | "lumen" | "digital" | "minimal" | "stacked" | "lockscreen" | "analog" | "material" | "materialAnalog")
        | ("date", "full" | "compact") | ("greeting", "text") | ("user", "default") | ("media", "round" | "controls" | "simpleLyrics" | "lyrics")
        | ("media", "full" | "cover" | "card") | ("visualizer", "bars" | "continuous") | ("wellbeing", "card" | "ring" | "week" | "apps") | ("github", "default") | ("usage", "rings" | "bars") | ("weather", "full" | "compact" | "round")
        | ("cpu" | "ram" | "temp" | "disk", "default" | "circle") | ("battery", "default" | "circle" | "cell" | "tall" | "minimal")
        | ("calendar", "month") | ("notes", "default") | ("text", "default") | ("image", "rounded" | "rect" | "round") | ("notifications", "list"))
}
/// a kind the lock screen can show: every one (they're only looked at there: nothing on them is pressed)
pub fn on_lock(_kind: &str) -> bool { true }
/// a kind the desktop shows
pub fn on_desktop(kind: &str) -> bool { kind != "fingerprint" }

fn parse(items: &serde_json::Value, lock: bool) -> Vec<Spec> {
    items.as_array().into_iter().flatten().filter_map(|i| {
        let kind = i["type"].as_str()?.to_string();
        if !(if lock { on_lock(&kind) } else { on_desktop(&kind) }) { return None; }
        // (its look by the name it has now; one this shell doesn't draw: the kind's first that it does)
        let face = crate::wspec::face_id(&kind, i["face"].as_str().unwrap_or(""));
        if !drawn(&kind, face) { return None; }
        let (w, h) = crate::wspec::size(i);
        Some(Spec { id: i["id"].as_str().unwrap_or("").into(), kind, face: face.into(), screen: i["screen"].as_str().unwrap_or("").into(),
            x: i["x"].as_f64().unwrap_or(0.0), y: i["y"].as_f64().unwrap_or(0.0),
            w: w as u32, h: h as u32, opts: i["opts"].clone(), dh: i["dh"].as_f64().unwrap_or(0.0) })
    }).collect()
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Media { pub playing: bool, pub title: String, pub artist: String, pub art: Option<String>, pub pos: f64, pub len: f64, pub album: String, pub url: String }

/// the media playing (playerctl), every 2 s while `on`
pub fn watch_media(tx: Sender<Media>, on: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut last = None;
        while on.load(Ordering::Relaxed) {
            let m = Command::new("playerctl").args(["metadata", "--format", "{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}\t{{position}}\t{{mpris:length}}\t{{xesam:album}}\t{{xesam:url}}"]).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).map(|s| {
                    let p: Vec<&str> = s.split('\t').collect();
                    let g = |i: usize| p.get(i).copied().unwrap_or("").to_string();
                    Media { playing: g(0) == "Playing", title: g(1), artist: g(2), art: Some(g(3)).filter(|a| a.starts_with("file://")).map(|a| a[7..].to_string()),
                        pos: g(4).parse::<f64>().unwrap_or(0.0) / 1e6, len: g(5).parse::<f64>().unwrap_or(0.0) / 1e6, album: g(6), url: g(7) }
                }).unwrap_or_default();
            if last.as_ref() != Some(&m) { last = Some(m.clone()); if tx.send(m).is_err() { return; } }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// the fingerprint reader as its widget shows it: 0 not listening (no reader, nobody enrolled, not
/// locked), 1 waiting for a finger, 2 a wrong one, 3 the right one; how long it's been so (s);
/// whether there's a reader with a finger of yours
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Fp { pub st: u8, pub t: f32, pub there: bool }

/// the computer's use as the system widgets show it (0..1; bytes; °C)
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sys { pub cpu: f32, pub mem: f32, pub gpu: f32, pub temp: f32, pub gpu_temp: f32, pub mem_used: u64, pub mem_total: u64, pub cpu_avg: f32 }

pub struct Ctx<'a> {
    pub sys: Sys,
    pub weather: Option<&'a crate::desk::Weather>,
    /// the notifications kept (newest last)
    pub feed: &'a [crate::notify::Note],
    /// drawn in the widget editor
    pub editing: bool,
    /// what's behind its card is frosted by the compositor (the desktop, blur on); the editor: false
    pub frost: bool,
    pub media: &'a Media, pub art: Option<&'a Pixmap>, pub hover: Option<u8>, pub notes: usize, pub volume: f32, pub avatar: Option<&'a Pixmap>,
    /// the song's lyrics and the line playing
    pub lyrics: Option<(&'a crate::lyrics::Lyrics, Option<usize>)>,
    /// the sound's bars (cava)
    pub levels: &'a [f32],
    /// the user card's power button held: which, how full, the flash
    pub hold: Option<(u8, f32, f32)>,
    pub fp: Fp }

/// the colour an option names (FaceBase.colorOpt)
/// a widget's picture; returns its buttons' boxes (logical: x, y, w, h, which)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    let hits = paint_face(p, canvas, w, h, s, spec, c);
    // (its opacity, set in the widget editor: the whole picture, premultiplied, times it)
    // (game mode stripping the shell down: solid)
    let a = if crate::settings::lean() { 1.0 } else { spec.opts["opacity"].as_f64().unwrap_or(1.0).clamp(0.05, 1.0) };
    if a < 0.999 { let k = (a * 256.0) as u16; for b in canvas.iter_mut() { *b = ((*b as u16 * k) >> 8) as u8; } }
    hits
}

fn paint_face(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let user = std::env::var("USER").unwrap_or_else(|_| crate::lock::user());
    let now = crate::faces::Now { hms: crate::stats::clock_parts().0, user: &user, notes: c.notes, media: c.media, art: c.art, hover: c.hover, avatar: c.avatar, volume: c.volume, levels: c.levels , hold: c.hold, o: &spec.opts, frost: c.frost, sys: c.sys, weather: c.weather, feed: c.feed, editing: c.editing, fp: c.fp };
    let o = &spec.opts;
    use crate::wfaces as wf_;
    match (spec.kind.as_str(), spec.face.as_str()) {
        ("clock", "lumen") => crate::faces::lumen(p, &mut pm, wf, hf, &now),
        ("clock", "cyber") => crate::wcyber::clock(p, &mut pm, wf, hf, s, &now),
        ("date", "cyber") => crate::wcyber::date(p, &mut pm, wf, hf, s, &now),
        ("weather", "cyber") => crate::wcyber::weather(p, &mut pm, wf, hf, s, &now),
        ("media", "cyber") => return crate::wcyber::music(p, &mut pm, wf, hf, s, &now),
        ("visualizer", "cyber") => crate::wcyber::visualizer(p, &mut pm, wf, hf, s, &now),
        ("calendar", "cyber") => crate::wcyber::calendar(p, &mut pm, wf, hf, s, &now),
        ("usage", "cyber") => crate::wcyber::usage(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk" | "battery"), "cyber") => crate::wcyber::metric(p, &mut pm, wf, hf, s, &now, k),
        ("github", "cyber") => crate::wcyber::github(p, &mut pm, wf, hf, s, &now),
        ("notes", "cyber") => crate::wcyber::notes(p, &mut pm, wf, hf, s, &now),
        ("text", "cyber") => crate::wcyber::words(p, &mut pm, wf, hf, s, &now),
        ("image", "cyber") => crate::wcyber::picture(p, &mut pm, wf, hf, s, &now),
        ("user", "cyber") => crate::wcyber::user(p, &mut pm, wf, hf, s, &now),
        ("greeting", "cyber") => crate::wcyber::greeting(p, &mut pm, wf, hf, s, &now),
        ("notifications", "cyber") => crate::wcyber::notifications(p, &mut pm, wf, hf, s, &now),
        ("wellbeing", "cyber") => { let d = well(); crate::wcyber::wellbeing(p, &mut pm, wf, hf, s, &d, &now) }
        ("fingerprint", "dot") => crate::wdot::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("fingerprint", "cyber") => crate::wcyber::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("fingerprint", _) => wf_::fingerprint(p, &mut pm, wf, hf, s, &now),
        ("clock", "dot") => crate::wdot::clock(p, &mut pm, wf, hf, s, &now),
        ("date", "dot") => crate::wdot::date(p, &mut pm, wf, hf, s, &now),
        ("weather", "dot") => crate::wdot::weather(p, &mut pm, wf, hf, s, &now),
        ("media", "dot") => return crate::wdot::music(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk" | "battery"), "dot") => crate::wdot::metric(p, &mut pm, wf, hf, s, &now, k),
        ("wellbeing", "dot") => { let d = well(); crate::wdot::wellbeing(p, &mut pm, wf, hf, s, &d, &now) }
        ("clock", "digital") => wf_::clock_digital(p, &mut pm, wf, hf, s, &now),
        ("clock", "minimal") => wf_::clock_minimal(p, &mut pm, wf, hf, s, &now),
        ("clock", "stacked") => wf_::clock_stacked(p, &mut pm, wf, hf, s, &now),
        ("clock", "lockscreen") => wf_::clock_lockscreen(p, &mut pm, wf, hf, s, &now),
        ("clock", "analog") => wf_::clock_analog(p, &mut pm, wf, hf, s, &now),
        ("clock", "material") => wf_::clock_material(p, &mut pm, wf, hf, s, &now),
        ("clock", "materialAnalog") => wf_::clock_material_analog(p, &mut pm, wf, hf, s, &now),
        ("date", "compact") => wf_::date_compact(p, &mut pm, wf, hf, s, &now),
        ("date", _) => wf_::date_full(p, &mut pm, wf, hf, s, &now),
        ("usage", "bars") => wf_::usage_bars(p, &mut pm, wf, hf, s, &now),
        ("usage", _) => wf_::usage_rings(p, &mut pm, wf, hf, s, &now),
        (k @ ("cpu" | "ram" | "temp" | "disk"), "circle") => wf_::metric_circle(p, &mut pm, wf, hf, s, &now, k),
        (k @ ("cpu" | "ram" | "temp" | "disk"), _) => wf_::metric_card(p, &mut pm, wf, hf, s, &now, k),
        ("battery", "circle") => wf_::battery_circle(p, &mut pm, wf, hf, s, &now),
        ("battery", "cell") => wf_::battery_cell(p, &mut pm, wf, hf, s, &now),
        ("battery", "tall") => wf_::battery_tall(p, &mut pm, wf, hf, s, &now),
        ("battery", "minimal") => wf_::battery_minimal(p, &mut pm, wf, hf, s, &now),
        ("battery", _) => wf_::battery_bar(p, &mut pm, wf, hf, s, &now),
        ("weather", "compact") => wf_::weather_compact(p, &mut pm, wf, hf, s, &now),
        ("weather", "round") => wf_::weather_round(p, &mut pm, wf, hf, s, &now),
        ("weather", _) => wf_::weather_full(p, &mut pm, wf, hf, s, &now),
        ("calendar", _) => wf_::calendar_month(p, &mut pm, wf, hf, s, &now),
        ("notes", _) => wf_::notes_card(p, &mut pm, wf, hf, s, &now),
        ("text", _) => wf_::text_plain(p, &mut pm, wf, hf, s, &now),
        ("image", f) => wf_::picture(p, &mut pm, wf, hf, s, &now, match f { "round" => 2, "rect" => 1, _ => 0 }),
        ("notifications", _) => wf_::notifications_list(p, &mut pm, wf, hf, s, &now),
        ("clock", _) => { let main = crate::faces::opt_col(p, o, "mainColor", p.colors.text); crate::faces::stretched(p, &mut pm, wf, hf, &now, main) }
        ("greeting", _) => crate::faces::greeting(p, &mut pm, wf, hf, &now),
        ("user", _) => return crate::faces::user(p, &mut pm, wf, hf, s, &now),
        ("media", "round") => return crate::faces::record(p, &mut pm, wf, hf, s, &now),
        ("media", "full") => return wf_::music_full(p, &mut pm, wf, hf, s, &now),
        ("media", "card") => return wf_::music_card(p, &mut pm, wf, hf, s, &now),
        ("media", "cover") => return wf_::music_cover(p, &mut pm, wf, hf, s, &now),
        ("media", "lyrics") => return wf_::music_lyrics(p, &mut pm, wf, hf, s, &now, c.lyrics),
        ("visualizer", f) => wf_::visualizer(p, &mut pm, wf, hf, s, &now, f == "continuous"),
        ("media", "simpleLyrics") => return crate::faces::lyric_lines(p, &mut pm, wf, hf, s, &now, c.lyrics, o["lyricsAlignment"].as_str().unwrap_or("left"), o["lyricsLines"].as_u64().unwrap_or(1) as usize),
        ("media", _) => return crate::faces::controls(p, &mut pm, wf, hf, s, &now),
        ("wellbeing", _) => {
            let d = well();
            let mut icons = |name: &str, px: u32| ICONS.with(|ic| {
                let mut ic = ic.borrow_mut();
                if ic.is_none() { *ic = Some(crate::icons::Icons::new("#ffffff")); }
                ic.as_mut()?.get(name, px).cloned()
            });
            match spec.face.as_str() {
                "ring" => wf_::wellbeing_ring(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
                "week" => wf_::wellbeing_week(p, &mut pm, wf, hf, s, &d, &now),
                "apps" => wf_::wellbeing_apps(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
                _ => crate::faces::wellbeing(p, &mut pm, wf, hf, s, &d, &now, &mut icons),
            }
        }
        ("github", _) => crate::github::paint(p, &mut pm, wf, hf, s, &now),
        _ => {}
    }
    Vec::new()
}

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// the widget gets frosted glass behind it (its Background "blur", when Effects has blur on)
pub fn glass(spec: &Spec) -> bool {
    if !crate::draw::blur_on() { return false; }
    // (a Dot look's card is solid unless its Background says otherwise)
    if spec.face == "dot" { return spec.opts["background"].as_str().unwrap_or(if spec.opts["dotTone"].as_str() == Some("glass") { "blur" } else { "normal" }) == "blur"; }
    crate::wspec::carded(&spec.kind, &spec.face) && spec.opts["background"].as_str().unwrap_or("blur") == "blur"
}
/// the shadow (or glow) a widget casts: its own Shadow setting, else Settings → Desktop's; None
/// when off. Its colour: its own Shadow colour, else the theme's shadow (a glow: the accent)
pub fn shadow_look(p: &crate::draw::Painter, opts: &serde_json::Value) -> Option<crate::shadow::Look> {
    let mode = opts["shadow"].as_str().filter(|m| ["off", "soft", "strong", "glow"].contains(m)).map(String::from)
        .unwrap_or_else(|| crate::settings::get("widgets.shadow").as_str().unwrap_or("off").to_string());
    let far = opts["shadowDistance"].as_f64().map(|d| d.clamp(0.0, 30.0) as f32);
    // (the shell's colours are kept blue first, as the screen's buffers want: turned back, as
    // look_in does, or a red accent's glow came out blue)
    let un = |c: tiny_skia::Color| { let c = c.to_color_u8(); (c.blue(), c.green(), c.red()) };
    crate::shadow::look_in(&p.colors).filter(|_| mode != "off").map(|mut l| {
        if !l.hard { l.alpha = (l.alpha * if mode == "strong" { 1.35 } else { 0.7 }).min(1.0); if mode == "strong" { l.blur *= 1.25; l.dy += 3.0; } }
        // (its own distance; a glow all round it)
        if let Some(d) = far { l.dy = d; }
        if mode == "glow" { l.rgb = un(p.colors.accent); l.alpha = 0.85; l.dy = 0.0; l.dx = 0.0; l.blur = l.blur.max(18.0); l.hard = false; }
        if opts["shadowColor"].as_str().is_some_and(|c| !c.is_empty()) { l.rgb = un(crate::faces::opt_col(p, opts, "shadowColor", p.colors.text)); }
        l
    })
}
/// a widget's picture (`pw` wide, premultiplied) has a card: solid at its four sides' middles
/// (two weren't enough: a line of text from edge to edge was taken for one, and glowed as a box)
pub fn has_card(canvas: &[u8], pw: i32, ph: i32, sc: i32) -> bool {
    let solid = |x: i32, y: i32| canvas.get(((y * pw + x) * 4 + 3) as usize).is_some_and(|a| *a > 24);
    pw > 8 && ph > 8 && solid(2 * sc, ph / 2) && solid(pw - 3 * sc, ph / 2) && solid(pw / 2, 2 * sc) && solid(pw / 2, ph - 3 * sc)
}

/// a widget's picture (`face`, drawn `s` times its logical size) with its shadow or glow round it,
/// for where it's drawn in one with what's behind it (the lock screen, the widget editor): the
/// bigger picture and how far it reaches past the widget on each side (in its pixels). None: it
/// casts none
pub fn with_shadow(p: &crate::draw::Painter, face: &tiny_skia::Pixmap, spec: &Spec, s: f32) -> Option<(tiny_skia::Pixmap, i32)> {
    let l = shadow_look(p, &spec.opts)?;
    let (pw, ph) = (face.width(), face.height());
    let (lw, lh) = (pw as f32 / s, ph as f32 / s);
    let pad = crate::shadow::pad(&l);
    let room = (pad * s).ceil() as i32;
    let mut big = tiny_skia::Pixmap::new(pw + 2 * room as u32, ph + 2 * room as u32)?;
    let (spw, sph) = (((lw + 2.0 * pad) * s).ceil() as u32, ((lh + 2.0 * pad) * s).ceil() as u32);
    let mut sp = tiny_skia::Pixmap::new(spw.max(1), sph.max(1))?;
    if has_card(face.data(), pw as i32, ph as i32, s.round() as i32) {
        crate::shadow::paint(sp.data_mut(), spw.max(1), sph.max(1), 1.0 / s, lw, lh, radius(spec) as f32, pad, &l, 1.0);
    } else {
        let m = crate::shadow::mask_of(face.data(), pw as usize, ph as usize, (s.round() as usize).max(1));
        // (the mask a logical pixel a cell: drawn that size, then stretched to the picture's)
        let (mw, mh) = (((lw + 2.0 * pad).ceil() as u32).max(1), ((lh + 2.0 * pad).ceil() as u32).max(1));
        let mut small = tiny_skia::Pixmap::new(mw, mh)?;
        crate::shadow::paint_mask(small.data_mut(), mw, mh, 1.0, pad, &l, 1.0, &m);
        sp.draw_pixmap(0, 0, small.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(spw as f32 / mw as f32, sph as f32 / mh as f32), None);
    }
    let off = |d: f32| room - (pad * s).round() as i32 + (d * s).round() as i32;
    big.draw_pixmap(off(l.dx), off(l.dy), sp.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    big.draw_pixmap(room, room, face.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    Some((big, room))
}

/// its corners as drawn (for the blur behind it and its shadow: its Rounding, else the look's own,
/// then Roundness and the style on its corner)
pub fn radius(spec: &Spec) -> i32 {
    let small = (spec.h as f32) < 100.0 || (spec.w as f32) < 140.0;
    if spec.face == "dot" { return crate::wdot::radius(spec.w as f32, spec.h as f32).round() as i32; }
    let base = match (spec.kind.as_str(), spec.face.as_str()) {
        ("user", _) => 24.0, ("media", "controls") => 26f32.min((spec.h as f32).min(120.0) / 2.0),
        // (the round ones: their shadow, glow and blur round too, not a rounded square about them)
        ("clock", "analog") | ("cpu" | "ram" | "temp" | "disk" | "battery", "circle") | ("media", "round") | ("wellbeing", "ring") => return (spec.w.min(spec.h) as f32 / 2.0).round() as i32,
        ("cpu" | "ram" | "temp" | "disk", _) => crate::draw::theme_corner(80.0, if small { 10.0 } else { 12.0 }),
        ("battery", _) => crate::draw::theme_corner(80.0, 12.0),
        ("weather", "compact") => crate::draw::theme_corner(80.0, 14.0),
        ("usage" | "calendar" | "notes", _) | ("wellbeing", "week" | "apps") | ("media", "lyrics" | "card") => crate::draw::theme_corner(80.0, 16.0),
        ("media", "full") => crate::draw::theme_corner(80.0, 14.0),
        ("notifications", _) => crate::draw::theme_corner(54.0, 8.0),
        _ => 26.0 };
    let r = crate::faces::plate_r(&spec.opts, base, spec.w as f32, spec.h as f32);
    crate::draw::corner_now(r, spec.w as f32, spec.h as f32).round() as i32
}

/// what's frosted behind the widget, as boxes on its surface: its card, with its corners. Some
/// cards aren't the whole widget: a dial in the middle, a leaning pill, a card for each notification
pub fn blur_shape(spec: &Spec, feed: usize) -> Vec<(i32, i32, i32, i32)> {
    let (w, h) = (spec.w as i32, spec.h as i32);
    match (spec.kind.as_str(), spec.face.as_str()) {
        ("clock", "analog") => { let side = w.min(h); let (ox, oy) = ((w - side) / 2, (h - side) / 2); crate::hub::blur_rects(side, side, side / 2).into_iter().map(|(x, y, ww, hh)| (x + ox, y + oy, ww, hh)).collect() }
        ("notifications", _) => {
            let r = radius(&Spec { h: 54, ..spec.clone() });
            crate::wfaces::notification_rows(w as f32, h as f32, feed).into_iter().flat_map(|(_, ry, _, rh)| crate::hub::blur_rects(w, rh as i32, r).into_iter().map(move |(x, y, ww, hh)| (x, y + ry as i32, ww, hh))).collect()
        }
        ("weather", "round") => {
            // (a row at a time: what of it is inside the leaning pill)
            let (a, b, pw) = crate::wfaces::weather_pill(w as f32, h as f32);
            let r = pw / 2.0 - 1.0;
            (0..h).filter_map(|y| {
                let inside = |x: f32| { let (px, py) = (x + 0.5, y as f32 + 0.5); let (dx, dy) = (b.0 - a.0, b.1 - a.1); let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy).max(0.001)).clamp(0.0, 1.0);
                    let (qx, qy) = (a.0 + dx * t - px, a.1 + dy * t - py); qx * qx + qy * qy <= r * r };
                let x0 = (0..w).find(|x| inside(*x as f32))?;
                let x1 = (x0..w).rev().find(|x| inside(*x as f32))?;
                Some((x0, y, x1 - x0 + 1, 1))
            }).collect()
        }
        _ => crate::hub::blur_rects(w, h, radius(spec)),
    }
}

/// today's screen time as the card shows it: the total, yesterday's, the three apps used most
/// (name, icon), this week a day each (the shell's wellbeing record)
pub fn well() -> crate::faces::Well {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.local/state/monolith/next-wellbeing.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let day_of = |off: i64| unsafe {
        let now = libc::time(std::ptr::null_mut()) + off * 86400;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday), tm.tm_wday)
    };
    let total = |k: &str| v["days"][k].as_object().map(|o| o.values().filter_map(|x| x.as_u64()).sum()).unwrap_or(0u64);
    let (today, wday) = day_of(0);
    let mut apps: Vec<(String, u64)> = v["days"][&today].as_object().map(|o| o.iter().map(|(k, s)| (k.clone(), s.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
    apps.sort_by(|a, b| b.1.cmp(&a.1));
    apps.truncate(5);
    let entries = crate::launcher::apps();
    let top = apps.into_iter().map(|(id, secs)| {
        let e = entries.iter().find(|e| e.id.eq_ignore_ascii_case(&id)).or_else(|| entries.iter().find(|e| e.id.to_lowercase().ends_with(&format!(".{}", id.to_lowercase()))));
        (e.map(|e| e.name.clone()).unwrap_or(id.clone()), e.map(|e| e.icon.clone()).filter(|i| !i.is_empty()).unwrap_or(id.clone()), secs)
    }).collect();
    let back = (wday as i64 + 6) % 7;
    let labels = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
    let week = (0..7).map(|i| { let (k, _) = day_of(i - back); crate::faces::Day { label: labels[i as usize], secs: total(&k), today: i == back, future: i > back } }).collect();
    let goal = {
        let n: serde_json::Value = std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        n["wellbeing"]["goal"].as_u64().unwrap_or(0) * 60
    };
    crate::faces::Well { total: total(&today), yesterday: total(&day_of(-1).0), top, week, goal }
}

/// the cover art (a local file), `px` square
pub fn art(path: &str, px: u32) -> Option<Pixmap> {
    let v = crate::wall::render(&std::path::PathBuf::from(path), px, px)?;
    Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(px, px)?)
}
