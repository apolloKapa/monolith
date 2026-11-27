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
pub struct Spec { pub kind: String, pub face: String, pub screen: String, pub x: f64, pub y: f64, pub w: u32, pub h: u32 }

/// the widgets as placed (the desktop's)
pub fn load() -> Vec<Spec> {
    let home = std::env::var("HOME").unwrap_or_default();
    let v: serde_json::Value = std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    v["widgets"]["items"].as_array().into_iter().flatten().filter_map(|i| {
        let kind = i["type"].as_str()?.to_string();
        if !["clock", "greeting", "user", "media", "wellbeing"].contains(&kind.as_str()) { return None; }
        Some(Spec { kind, face: i["face"].as_str().unwrap_or("").into(), screen: i["screen"].as_str().unwrap_or("").into(),
            x: i["x"].as_f64().unwrap_or(0.0), y: i["y"].as_f64().unwrap_or(0.0),
            w: i["w"].as_u64().unwrap_or(300).clamp(80, 1200) as u32, h: i["h"].as_u64().unwrap_or(120).clamp(60, 1000) as u32 })
    }).collect()
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Media { pub playing: bool, pub title: String, pub artist: String, pub art: Option<String>, pub pos: f64, pub len: f64 }

/// the media playing (playerctl), every 2 s while `on`
pub fn watch_media(tx: Sender<Media>, on: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut last = None;
        while on.load(Ordering::Relaxed) {
            let m = Command::new("playerctl").args(["metadata", "--format", "{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}\t{{position}}\t{{mpris:length}}"]).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).map(|s| {
                    let p: Vec<&str> = s.split('\t').collect();
                    let g = |i: usize| p.get(i).copied().unwrap_or("").to_string();
                    Media { playing: g(0) == "Playing", title: g(1), artist: g(2), art: Some(g(3)).filter(|a| a.starts_with("file://")).map(|a| a[7..].to_string()),
                        pos: g(4).parse::<f64>().unwrap_or(0.0) / 1e6, len: g(5).parse::<f64>().unwrap_or(0.0) / 1e6 }
                }).unwrap_or_default();
            if last.as_ref() != Some(&m) { last = Some(m.clone()); if tx.send(m).is_err() { return; } }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// today's screen time: the total and the three apps used most (the shell's wellbeing record)
pub fn screen_time() -> (u64, Vec<(String, u64)>) {
    let home = std::env::var("HOME").unwrap_or_default();
    let Some(v) = std::fs::read_to_string(format!("{home}/.local/state/monolith/next-wellbeing.json")).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { return (0, Vec::new()) };
    let today = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    };
    let mut apps: Vec<(String, u64)> = v["days"][&today].as_object().map(|o| o.iter().map(|(k, s)| (k.clone(), s.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
    apps.retain(|(k, _)| !k.starts_with("xdg-desktop-portal") && k != "niri" && k != "org.quickshell");
    let total = apps.iter().map(|a| a.1).sum();
    apps.sort_by(|a, b| b.1.cmp(&a.1));
    apps.truncate(3);
    (total, apps)
}

fn hm(secs: u64) -> String { let (h, m) = (secs / 3600, secs / 60 % 60); if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") } }

/// your name (the system's full name, else your login name)
pub fn name() -> String {
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() {
            let g = std::ffi::CStr::from_ptr((*pw).pw_gecos).to_string_lossy().split(',').next().unwrap_or("").to_string();
            if !g.is_empty() { return g; }
        }
    }
    crate::lock::user()
}

pub struct Ctx<'a> { pub clock: &'a str, pub date: &'a str, pub media: &'a Media, pub art: Option<&'a Pixmap>, pub hover: Option<u8> }

/// a widget's picture; returns its buttons' boxes (logical: x, y, w, h, which)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, c: &Ctx) -> Vec<(f32, f32, f32, f32, u8)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let mut buttons = Vec::new();
    let card = |pm: &mut PixmapMut, p: &Painter| {
        Painter::pill(pm, 0.0, 0.0, wf, hf, 26.0 * s, p.colors.edge);
        Painter::pill(pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 25.0 * s, p.colors.panel);
    };
    match spec.kind.as_str() {
        "clock" => {
            // no card: the time itself on the wallpaper; "stretched": the hours over the minutes
            let (hh, mm) = c.clock.split_once(':').unwrap_or((c.clock, ""));
            if spec.face == "stretched" {
                let px = hf * 0.44;
                for (i, part) in [hh, mm].iter().enumerate() {
                    let tw = p.width(part, px);
                    p.text(&mut pm, part, (wf - tw) / 2.0, hf * (0.27 + 0.47 * i as f32), px, if i == 0 { text } else { accent }, false);
                }
            } else {
                let px = (hf * 0.42).min(wf / 3.2);
                let tw = p.width(c.clock, px);
                p.text(&mut pm, c.clock, (wf - tw) / 2.0, hf * 0.45, px, text, false);
                let dw = p.width(c.date, px * 0.2);
                p.text(&mut pm, c.date, (wf - dw) / 2.0, hf * 0.45 + px * 0.62, px * 0.2, dim, false);
            }
        }
        "greeting" => {
            card(&mut pm, p);
            let hour: u32 = c.clock.split(':').next().and_then(|h| h.parse().ok()).unwrap_or(12);
            let part = match hour { 5..=11 => "Good morning", 12..=17 => "Good afternoon", 18..=22 => "Good evening", _ => "Good night" };
            let first = name().split_whitespace().next().unwrap_or("").to_string();
            p.text(&mut pm, &format!("{part}, {first}"), 24.0 * s, hf * 0.42, 24.0 * s, text, false);
            p.text(&mut pm, c.date, 24.0 * s, hf * 0.42 + 30.0 * s, 14.0 * s, dim, false);
        }
        "user" => {
            card(&mut pm, p);
            let d = (hf * 0.5).min(84.0 * s);
            let (ax, ay) = (22.0 * s, (hf - d) / 2.0);
            Painter::pill(&mut pm, ax, ay, d, d, d / 2.0, accent);
            let n = name();
            let letter: String = n.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
            let lw = p.width(&letter, d * 0.45);
            p.text(&mut pm, &letter, ax + (d - lw) / 2.0, ay + d / 2.0, d * 0.45, p.colors.ink, false);
            let tx = ax + d + 18.0 * s;
            p.text(&mut pm, &n, tx, hf / 2.0 - 10.0 * s, 20.0 * s, text, false);
            let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
            p.text(&mut pm, &format!("{} · {host}", crate::lock::user()), tx, hf / 2.0 + 16.0 * s, 13.0 * s, dim, false);
        }
        "media" => {
            card(&mut pm, p);
            let m = c.media;
            let pad = 18.0 * s;
            let big = hf > 200.0 * s && spec.face != "controls";
            let art = if big { (hf * 0.45).min(wf * 0.45) } else { hf - 2.0 * pad };
            match c.art {
                Some(a) => {
                    let k = art / a.width().max(a.height()) as f32;
                    pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, pad, pad), None);
                }
                None => { Painter::pill(&mut pm, pad, pad, art, art, 16.0 * s, p.colors.soft); p.text(&mut pm, "\u{e405}", pad + art / 2.0 - art * 0.22, pad + art / 2.0, art * 0.44, dim, true); }
            }
            // (a short one, "controls": the buttons on the right, centred)
            let short = !big && hf < 150.0 * s;
            let (tx, ty, room) = if big { (pad, pad + art + 22.0 * s, wf - 2.0 * pad) }
                else if short { (pad + art + 16.0 * s, hf / 2.0 - 10.0 * s, wf - art - 2.0 * pad - 16.0 * s - 118.0 * s) }
                else { (pad + art + 16.0 * s, pad + 14.0 * s, wf - art - 2.0 * pad - 16.0 * s) };
            let fit = |p: &mut Painter, t: &str, px: f32| { let mut t = t.to_string(); while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); } t };
            let title = if m.title.is_empty() { "Nothing playing".to_string() } else { fit(p, &m.title, 16.0 * s) };
            p.text(&mut pm, &title, tx, ty, 16.0 * s, text, false);
            if !m.artist.is_empty() { let a = fit(p, &m.artist, 13.0 * s); p.text(&mut pm, &a, tx, ty + 22.0 * s, 13.0 * s, dim, false); }
            // its progress, and the buttons
            let by = if big { ty + 52.0 * s } else if short { hf / 2.0 - 16.0 * s } else { hf - pad - 30.0 * s };
            if m.len > 0.0 && !short {
                let bw = room;
                Painter::pill(&mut pm, tx, by - 10.0 * s, bw, 4.0 * s, 2.0 * s, p.colors.softer);
                Painter::pill(&mut pm, tx, by - 10.0 * s, (bw * (m.pos / m.len).clamp(0.0, 1.0) as f32).max(4.0 * s), 4.0 * s, 2.0 * s, accent);
            }
            let mut bx = if short { wf - pad - 3.0 * 32.0 * s - 2.0 * 6.0 * s } else { tx };
            for (ic, i) in [('\u{e045}', 0u8), (if m.playing { '\u{e034}' } else { '\u{e037}' }, 1), ('\u{e044}', 2)] {
                let bsz = 32.0 * s;
                if c.hover == Some(i) { Painter::pill(&mut pm, bx, by, bsz, bsz, bsz / 2.0, p.colors.softer); }
                p.text(&mut pm, &ic.to_string(), bx + 5.0 * s, by + bsz / 2.0, 22.0 * s, text, true);
                buttons.push((bx / s, by / s, bsz / s, bsz / s, i));
                bx += bsz + 6.0 * s;
            }
        }
        "wellbeing" => {
            card(&mut pm, p);
            let (total, apps) = screen_time();
            p.text(&mut pm, "Screen time today", 24.0 * s, 34.0 * s, 14.0 * s, dim, false);
            p.text(&mut pm, &hm(total), 24.0 * s, 72.0 * s, 32.0 * s, text, false);
            let mut y = 116.0 * s;
            let max = apps.first().map_or(1, |a| a.1.max(1));
            for (app, secs) in &apps {
                if y + 28.0 * s > hf { break; }
                let bw = (wf - 48.0 * s) * 0.55;
                p.text(&mut pm, app, 24.0 * s, y, 13.0 * s, text, false);
                let x = wf - 24.0 * s - bw;
                Painter::pill(&mut pm, x, y - 4.0 * s, bw, 8.0 * s, 4.0 * s, p.colors.soft);
                Painter::pill(&mut pm, x, y - 4.0 * s, (bw * *secs as f32 / max as f32).max(8.0 * s), 8.0 * s, 4.0 * s, accent);
                y += 30.0 * s;
            }
        }
        _ => {}
    }
    buttons
}

/// the cover art (a local file), `px` square
pub fn art(path: &str, px: u32) -> Option<Pixmap> {
    let v = crate::wall::render(&std::path::PathBuf::from(path), px, px)?;
    Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(px, px)?)
}
