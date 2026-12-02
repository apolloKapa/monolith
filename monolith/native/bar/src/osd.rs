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
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let o = &v["osd"];
    let top = o["position"].as_str() == Some("top");
    (o["x"].as_f64().unwrap_or(0.5) as f32, o["y"].as_f64().unwrap_or(if top { 0.08 } else { 0.88 }) as f32)
}

/// upright (Settings → OSD → Direction: osd.orientation "vertical")
pub fn vertical() -> bool { crate::prefs::load()["osd"]["orientation"].as_str() == Some("vertical") }
/// its size: 340 x 60 lying down, 64 x 300 upright (status/Osd.qml)
pub fn size() -> (u32, u32) { if vertical() { (64, 300) } else { (W, H) } }

/// a lock light or the radios changed: Caps Lock, Num Lock (on?), airplane mode (every radio off?)
#[derive(Clone, Copy, Debug)]
pub enum Light { Caps(bool), Num(bool), Air(bool) }

/// the keyboard's Caps and Num Lock lights (/sys/class/leds, a look every 250 ms) and airplane mode
/// (every rfkill switch off, every 2 s), as the shell's status/Osd.qml read them: a Light on each
/// change (not at the start: that's no change). Plain file reads on a thread of their own.
pub fn watch_lights(tx: Sender<Light>) {
    std::thread::spawn(move || {
        let led = |end: &str| std::fs::read_dir("/sys/class/leds").ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(end))));
        let (caps_p, num_p) = (led("::capslock"), led("::numlock"));
        let on = |p: &Option<std::path::PathBuf>| p.as_ref().and_then(|p| std::fs::read_to_string(p.join("brightness")).ok()).and_then(|t| t.trim().parse::<u32>().ok()).map(|v| v > 0);
        let air = || {
            let soft: Vec<String> = std::fs::read_dir("/sys/class/rfkill").ok().into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path().join("soft")).ok()).collect();
            (!soft.is_empty()).then(|| soft.iter().all(|t| t.trim() != "0"))
        };
        let (mut c, mut n, mut a) = (on(&caps_p), on(&num_p), air());
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            tick += 1;
            let c2 = on(&caps_p);
            if let (Some(was), Some(now)) = (c, c2) { if was != now && tx.send(Light::Caps(now)).is_err() { return; } }
            c = c2.or(c);
            let n2 = on(&num_p);
            if let (Some(was), Some(now)) = (n, n2) { if was != now && tx.send(Light::Num(now)).is_err() { return; } }
            n = n2.or(n);
            if tick % 8 == 0 {
                let a2 = air();
                if let (Some(was), Some(now)) = (a, a2) { if was != now && tx.send(Light::Air(now)).is_err() { return; } }
                a = a2.or(a);
            }
        }
    });
}

/// whether a kind of flash is wanted (osd.enabled, osd.show.<kind>)
pub fn wanted(kind: &str) -> bool {
    let v: serde_json::Value = (*crate::settings::current()).clone();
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
            // (it ends when the shell does: see balance.rs)
            let mut cmd = Command::new("pactl");
            cmd.arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null());
            unsafe { use std::os::unix::process::CommandExt; cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
            if let Ok(mut child) = cmd.spawn() {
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
/// `layout`: words in place of the level (the keyboard's layout, "Caps Lock on", …) with `icon` in the
/// bubble; upright (`vertical`): the bubble on top, the level filling upwards, the number (or a short
/// word) under it
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, l: Level, layout: Option<&str>, icon: Option<&str>, upright: bool) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let hair = p.colors.hair;
    Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 18.0 * s, crate::draw::rim(hair, p.colors.card()));
    crate::notify::clear_inside(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s);
    Painter::pill(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s, p.colors.card());
    let mid = hf / 2.0;
    let ic = if let Some(i) = icon { i } else if layout.is_some() { "keyboard" } else if l.brightness { if l.volume < 0.34 { "brightness_low" } else if l.volume < 0.67 { "brightness_medium" } else { "brightness_high" } }
        else if l.muted || l.volume <= 0.001 { "volume_off" } else { "volume_up" };
    let accent = p.colors.accent;
    if upright {
        // the bubble on top, the level as a bar filling upwards, under it the number or a short word
        Painter::pill(&mut pm, (wf / 2.0 - 20.0) * s, 12.0 * s, 40.0 * s, 40.0 * s, 14.0 * s, accent);
        crate::cc::glyph_f(p, &mut pm, ic, wf / 2.0, 32.0, 22.0, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
        let (bx, by, bh) = (wf / 2.0 - 5.0, 64.0, hf - 64.0 - 40.0);
        let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        let faint = { let mut c = p.colors.text; c.set_alpha(0.45); c };
        Painter::pill(&mut pm, bx * s, by * s, 10.0 * s, bh * s, 5.0 * s, control);
        let k = if layout.is_some() { 1.0 } else { l.volume.clamp(0.0, 1.0) };
        if k > 0.0 { Painter::pill(&mut pm, bx * s, (by + bh * (1.0 - k)) * s, 10.0 * s, (bh * k).max(10.0) * s, 5.0 * s, if l.muted && layout.is_none() { faint } else { accent }); }
        let word = match layout {
            Some(t) if t.ends_with(" on") => "On".to_string(),
            Some(t) if t.ends_with(" off") => "Off".to_string(),
            Some(t) => t.chars().take(2).collect::<String>().to_uppercase(),
            None => format!("{}", (l.volume.min(1.0) * 100.0).round()),
        };
        let tw = p.width_k(&word, 12.0 * s, 5) / s;
        p.text_k(&mut pm, &word, (wf / 2.0 - tw / 2.0) * s, (hf - 20.0) * s, 12.0 * s, p.colors.text, 5);
    } else {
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
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}

