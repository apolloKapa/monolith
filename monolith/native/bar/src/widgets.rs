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
    parse(&v["widgets"]["items"], &["clock", "greeting", "user", "media", "wellbeing", "github"])
}

/// the lock screen's widgets, where its password box goes (a share of the screen) and on which screen
pub fn load_lock() -> (Vec<Spec>, Option<(f64, f64)>, String) {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let l = &v["lock"];
    let at = l["password"]["x"].as_f64().zip(l["password"]["y"].as_f64());
    (parse(&l["items"], &["clock", "usage", "weather", "greeting"]), at, l["passwordScreen"].as_str().unwrap_or("").to_string())
}

fn parse(items: &serde_json::Value, kinds: &[&str]) -> Vec<Spec> {
    items.as_array().into_iter().flatten().filter_map(|i| {
        let kind = i["type"].as_str()?.to_string();
        if !kinds.contains(&kind.as_str()) { return None; }
        Some(Spec { id: i["id"].as_str().unwrap_or("").into(), kind, face: i["face"].as_str().unwrap_or("").into(), screen: i["screen"].as_str().unwrap_or("").into(),
            x: i["x"].as_f64().unwrap_or(0.0), y: i["y"].as_f64().unwrap_or(0.0),
            w: i["w"].as_u64().unwrap_or(300).clamp(80, 1200) as u32, h: i["h"].as_u64().unwrap_or(120).clamp(60, 1000) as u32, opts: i["opts"].clone(), dh: i["dh"].as_f64().unwrap_or(0.0) })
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

pub struct Ctx<'a> { pub media: &'a Media, pub art: Option<&'a Pixmap>, pub hover: Option<u8>, pub notes: usize, pub volume: f32, pub avatar: Option<&'a Pixmap>,
    /// the song's lyrics and the line playing
    pub lyrics: Option<(&'a crate::lyrics::Lyrics, Option<usize>)>,
    /// the sound's bars (cava)
    pub levels: &'a [f32],
    /// the user card's power button held: which, how full, the flash
    pub hold: Option<(u8, f32, f32)> }

/// the colour an option names (FaceBase.colorOpt)
fn color_opt(p: &Painter, v: &serde_json::Value, d: tiny_skia::Color) -> tiny_skia::Color {
    let s = v.as_str().unwrap_or("");
    match s {
        "" => d,
        "text" => p.colors.text,
        "accent" => p.colors.accent,
        "white" => crate::draw::c(255, 255, 255, 255),
        "black" => crate::draw::c(0, 0, 0, 255),
        "primary" => p.colors.m("primary", (208, 208, 208), 1.0),
        "secondary" => p.colors.m("secondary", (255, 255, 255), 1.0),
        "tertiary" => p.colors.m("tertiary", (192, 192, 192), 1.0),
        h if h.starts_with('#') && h.len() >= 7 => {
            let x = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
            crate::draw::c(x(1), x(3), x(5), 255)
        }
        _ => d,
    }
}

/// a widget's picture; returns its buttons' boxes (logical: x, y, w, h, which)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    let hits = paint_face(p, canvas, w, h, s, spec, c);
    // (its opacity, set in the widget editor: the whole picture, premultiplied, times it)
    let a = spec.opts["opacity"].as_f64().unwrap_or(1.0).clamp(0.05, 1.0);
    if a < 0.999 { let k = (a * 256.0) as u16; for b in canvas.iter_mut() { *b = ((*b as u16 * k) >> 8) as u8; } }
    hits
}

fn paint_face(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let user = std::env::var("USER").unwrap_or_else(|_| crate::lock::user());
    let now = crate::faces::Now { hms: crate::stats::clock_parts().0, user: &user, notes: c.notes, media: c.media, art: c.art, hover: c.hover, avatar: c.avatar, volume: c.volume, levels: c.levels , hold: c.hold };
    let o = &spec.opts;
    match (spec.kind.as_str(), spec.face.as_str()) {
        ("clock", "lumen") => crate::faces::lumen(p, &mut pm, wf, hf, &now),
        ("clock", _) => { let main = color_opt(p, &o["mainColor"], p.colors.text); crate::faces::stretched(p, &mut pm, wf, hf, &now, main) }
        ("greeting", _) => crate::faces::greeting(p, &mut pm, wf, hf, &now),
        ("user", _) => return crate::faces::user(p, &mut pm, wf, hf, s, &now, o["radius"].as_f64().unwrap_or(24.0) as f32),
        ("media", "round") => return crate::faces::record(p, &mut pm, wf, hf, s, &now),
        ("media", "simpleLyrics") | ("media", "lyrics") => return crate::faces::lyric_lines(p, &mut pm, wf, hf, s, &now, c.lyrics, o["lyricsAlignment"].as_str().unwrap_or("left"), o["lyricsLines"].as_u64().unwrap_or(1) as usize),
        ("media", _) => return crate::faces::controls(p, &mut pm, wf, hf, s, &now, o["background"].as_str() != Some("clear")),
        ("wellbeing", _) => {
            let d = well();
            let mut icons = |name: &str, px: u32| ICONS.with(|ic| {
                let mut ic = ic.borrow_mut();
                if ic.is_none() { *ic = Some(crate::icons::Icons::new("#ffffff")); }
                ic.as_mut()?.get(name, px).cloned()
            });
            crate::faces::wellbeing(p, &mut pm, wf, hf, s, &d, &mut icons);
        }
        ("github", _) => crate::github::paint(p, &mut pm, wf, hf, s),
        _ => {}
    }
    Vec::new()
}

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// the widget gets frosted glass behind it (the shell's Glass in its "blur" mode)
pub fn glass(spec: &Spec) -> bool {
    // (Effects → Blur behind panels and Transparency count for the widgets too)
    if !crate::draw::blur_on() { return false; }
    match spec.kind.as_str() {
        "wellbeing" => spec.opts["background"].as_str().unwrap_or("blur") == "blur",
        "media" => !["round", "simpleLyrics", "lyrics"].contains(&spec.face.as_str()) && spec.opts["background"].as_str().unwrap_or("blur") == "blur",
        _ => false,
    }
}
/// its corners (for the blur)
/// its corners as drawn (for the blur behind it: Roundness and the style on its own corner, or the
/// blur showed as a frame past a rounder card)
pub fn radius(spec: &Spec) -> i32 {
    let base = match spec.kind.as_str() { "user" => spec.opts["radius"].as_f64().unwrap_or(24.0) as f32, "media" => 26f32.min((spec.h as f32).min(120.0) / 2.0), _ => 26.0 };
    crate::draw::corner_now(base, spec.w as f32, spec.h as f32).round() as i32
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
    apps.truncate(3);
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
