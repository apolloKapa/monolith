//! The volume pop-up: shown a moment whenever the volume or mute changes (the keys, an app, the
//! hub), from one `pactl subscribe` (PipeWire's PulseAudio side) that says when something changed.
//! (A prototype: the real thing would listen to PipeWire itself.)

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::PixmapMut;

use crate::draw::Painter;

pub const W: u32 = 340;
pub const H: u32 = 60;
pub const SHOW_MS: u64 = 1400;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level { pub volume: f32, pub muted: bool, pub brightness: bool }

/// where the shell's OSD sits (Settings → OSD: osd.x, osd.y as shares of the room; "bottom" or "top")
pub fn place() -> (f32, f32) {
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let o = &v["osd"];
    let top = o["position"].as_str() == Some("top");
    (o["x"].as_f64().unwrap_or(0.5) as f32, o["y"].as_f64().unwrap_or(if top { 0.08 } else { 0.88 }) as f32)
}

/// whether a kind of flash is wanted (osd.enabled, osd.show.<kind>)
pub fn wanted(kind: &str) -> bool {
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    v["osd"]["enabled"].as_bool() != Some(false) && v["osd"]["show"][kind].as_bool() != Some(false)
}

fn read() -> Option<Level> {
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some(Level { volume: s.split_whitespace().nth(1)?.parse().ok()?, muted: s.contains("MUTED"), brightness: false })
}

/// a Level each time the output's volume or mute changes (not at the start: that's no change)
pub fn watch(tx: Sender<Level>) {
    std::thread::spawn(move || {
        let mut last = read();
        loop {
            if let Ok(mut child) = Command::new("pactl").arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                if let Some(out) = child.stdout.take() {
                    for line in BufReader::new(out).lines() {
                        let Ok(line) = line else { break };
                        if !(line.contains("'change'") && line.contains(" sink ")) { continue; }
                        // (a key held down sends a run of these: one look a little after)
                        std::thread::sleep(Duration::from_millis(25));
                        let now = read();
                        if now.is_some() && now != last {
                            last = now;
                            if tx.send(now.unwrap()).is_err() { let _ = child.kill(); return; }
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

/// the card (status/Osd.qml): an accent bubble with the icon, then a wavy level and the number, or
/// (the keyboard's layout) its name
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, l: Level, layout: Option<&str>) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let hair = if p.colors.roles.contains_key("outline_variant") { p.colors.m("outline_variant", (58, 58, 58), 0.55) } else { crate::draw::c(255, 255, 255, 20) };
    Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 18.0 * s, hair);
    crate::notify::clear_inside(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s);
    Painter::pill(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s, p.colors.card());
    let mid = hf / 2.0;
    let ic = if layout.is_some() { "keyboard" } else if l.brightness { if l.volume < 0.34 { "brightness_low" } else if l.volume < 0.67 { "brightness_medium" } else { "brightness_high" } }
        else if l.muted || l.volume <= 0.001 { "volume_off" } else { "volume_up" };
    let accent = p.colors.accent;
    Painter::pill(&mut pm, 10.0 * s, (mid - 20.0) * s, 40.0 * s, 40.0 * s, 14.0 * s, accent);
    crate::cc::glyph_f(p, &mut pm, ic, 30.0, mid, 22.0, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
    if let Some(name) = layout {
        p.text_k(&mut pm, name, 64.0 * s, mid * s, 13.0 * s, p.colors.text, 5);
    } else {
        let pct = format!("{}%", (l.volume.min(1.0) * 100.0).round());
        let tw = p.width_k(&pct, 11.0 * s, 0) / s;
        let (x0, x1) = (64.0, wf - 16.0 - tw - 12.0);
        let faint = { let mut c = p.colors.text; c.set_alpha(0.45); c };
        let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        crate::cc::wavy_line(&mut pm, x0, mid, x1 - x0, l.volume.clamp(0.0, 1.0), s, if l.muted { faint } else { accent }, control);
        p.text_k(&mut pm, &pct, (wf - 16.0 - tw) * s, mid * s, 11.0 * s, p.colors.text, 0);
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}
