//! The volume pop-up: shown a moment whenever the volume or mute changes (the keys, an app, the
//! hub), from one `pactl subscribe` (PipeWire's PulseAudio side) that says when something changed.
//! (A prototype: the real thing would listen to PipeWire itself.)

use std::process::Command;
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
        // (every keyboard's light: one keyboard can be several devices, a mouse with keys
        // another, and the first one found was often not the one typed on. Lit on any: on.
        // Hyprland says what its main keyboard has, which is what's typed on)
        let led = |end: &str| -> Vec<std::path::PathBuf> { std::fs::read_dir("/sys/class/leds").ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(end))).collect() };
        let hypr = crate::hypr::here();
        let (caps_p, num_p) = (led("::capslock"), led("::numlock"));
        let leds = |ps: &Vec<std::path::PathBuf>| -> Option<bool> {
            let v: Vec<bool> = ps.iter().filter_map(|p| std::fs::read_to_string(p.join("brightness")).ok()).filter_map(|t| t.trim().parse::<u32>().ok()).map(|v| v > 0).collect();
            (!v.is_empty()).then(|| v.iter().any(|x| *x))
        };
        let on = |ps: &Vec<std::path::PathBuf>| -> Option<bool> {
            if hypr {
                // (asked only while a pop-up for them is wanted)
                if !wanted("caps") && !wanted("num") { return None; }
                if let Some((_, _, c, n)) = crate::hypr::keyboard() { return Some(if std::ptr::eq(ps, &caps_p) { c } else { n }); }
            }
            leds(ps)
        };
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
    if crate::audio::backend() != crate::audio::Backend::Wp { let (volume, muted) = crate::audio::get(false)?; return Some(Level { volume, muted, brightness: false }); }
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some(Level { volume: s.split_whitespace().nth(1)?.parse().ok()?, muted: s.contains("MUTED"), brightness: false })
}

/// The level as drawn, on its way to the level set: pulled like a weight on a firm spring that
/// never swings past (critically damped), so a key's 5 % step is slid along instead of jumped,
/// and a held key's run of steps is one even move: its speed is carried from step to step, where
/// starting each step afresh showed as a jolt 25 times a second
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide { pub at: f32, speed: f32 }
impl Glide {
    /// how firm the pull is (a second): a step is nine tenths done in 130 ms
    const PULL: f32 = 30.0;
    pub fn still(at: f32) -> Glide { Glide { at, speed: 0.0 } }
    /// `dt` seconds further towards `to`; whether it's still on its way
    pub fn step(&mut self, to: f32, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        let off = self.at - to;
        let c = self.speed + Self::PULL * off;
        let e = (-Self::PULL * dt).exp();
        self.at = to + (off + c * dt) * e;
        self.speed = (c - Self::PULL * (off + c * dt)) * e;
        if (self.at - to).abs() < 0.0015 && self.speed.abs() < 0.02 { *self = Glide::still(to); return false; }
        true
    }
}

/// a Level each time the output's volume or mute changes (not at the start: that's no change)
pub fn watch(tx: Sender<Level>) {
    let (said, heard) = std::sync::mpsc::channel::<()>();
    // (one listens: a word for each change to an output; the shell's one `pactl subscribe`)
    let lines = crate::pulse::listen();
    std::thread::spawn(move || {
        for line in lines {
            if line.contains("'change'") && line.contains(" sink ") && said.send(()).is_err() { return; }
        }
    });
    // (the other looks, at once: one look for all that was said meanwhile. It used to wait 25 ms
    // and then look, once for every word, one after another: the pop-up moved that much after
    // the key, and a held key (25 steps a second) left it next to no room to keep up)
    std::thread::spawn(move || {
        let mut last = read();
        while heard.recv().is_ok() {
            while heard.try_recv().is_ok() {}
            let mut now = read();
            // (said before it could be read: one more look a moment after)
            if now == last { std::thread::sleep(Duration::from_millis(20)); now = read(); }
            let Some(l) = now else { continue };
            if now != last {
                last = now;
                if tx.send(l).is_err() { return; }
            }
        }
    });
}

/// the card (status/Osd.qml): an accent bubble with the icon, then a wavy level and the number, or
/// (the keyboard's layout) its name
/// `layout`: words in place of the level (the keyboard's layout, "Caps Lock on", …) with `icon` in the
/// bubble; upright (`vertical`): the bubble on top, the level filling upwards, the number (or a short
/// word) under it. `at`: the level as drawn, on its way to `l`'s (the number is `l`'s own)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, l: Level, at: f32, layout: Option<&str>, icon: Option<&str>, upright: bool) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let hair = p.colors.hair;
    // (Liquid glass: glass like every menu's own box, clear or tinted and frosted as the Glass
    // settings say. It was a pane under a flat coat of the card's colour: a grey slab, no glass to it)
    let card = p.colors.card();
    if crate::draw::look().liquid && crate::finish::glass_live() {
        Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, 18.0 * s, p.colors.panel, s, crate::draw::rim(p.colors.edge, p.colors.panel));
        crate::finish::glass_pane(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 17.0 * s);
    } else { Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, 18.0 * s, card, s, crate::draw::rim(hair, card)); }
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
        let k = if layout.is_some() { 1.0 } else { at.clamp(0.0, 1.0) };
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
        crate::cc::wavy_line(&mut pm, x0, mid, x1 - x0, at.clamp(0.0, 1.0), s, if l.muted { faint } else { accent }, control);
        p.text_k(&mut pm, &pct, (wf - 16.0 - tw) * s, mid * s, 11.0 * s, p.colors.text, 0);
    }
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}


#[cfg(test)]
mod glide_test {
    use super::Glide;

    /// a key's step is slid to in under a quarter of a second, never past it, never back
    #[test]
    fn a_step_is_slid_to() {
        let mut g = Glide::still(0.50);
        let (mut t, mut before, mut at_130) = (0.0f32, 0.50f32, 0.0f32);
        while g.step(0.55, 1.0 / 240.0) {
            t += 1.0 / 240.0;
            assert!(g.at >= before && g.at <= 0.55, "{} after {}", g.at, before);
            before = g.at;
            if at_130 == 0.0 && t >= 0.13 { at_130 = g.at; }
        }
        assert_eq!(g, Glide::still(0.55));
        assert!(at_130 >= 0.545, "{at_130}");
        assert!(t < 0.25, "{t}");
    }

    /// a held key (a step every 10 pictures of a 240 Hz screen, 42 ms) is one even move: the speed
    /// stays within an eighth of its mean once it's going (a new slide for every step stopped and started 25 times a second),
    /// and it's at rest on the last step a fifth of a second after the key is let go
    #[test]
    fn a_held_key_is_one_move() {
        let mut g = Glide::still(0.2);
        let (mut to, mut speeds) = (0.2f32, Vec::new());
        for frame in 0..168 {
            if frame % 10 == 0 && frame < 120 { to += 0.05; }
            let was = g.at;
            g.step(to, 1.0 / 240.0);
            if (60..120).contains(&frame) { speeds.push((g.at - was) * 240.0); }
            assert!(g.at <= to + 0.0001);
        }
        let mean = speeds.iter().sum::<f32>() / speeds.len() as f32;
        assert!((mean - 1.2).abs() < 0.02, "{mean}");
        for v in &speeds { assert!((v - mean).abs() < mean * 0.125, "{v} of {mean}"); }
        // (frame 120 + 48: 200 ms after the last step)
        assert!((g.at - 0.8).abs() < 0.002, "{}", g.at);
    }

    /// a long wait between two pictures is no leap: a tenth of a second at most is taken
    #[test]
    fn a_late_picture_is_no_leap() {
        let (mut a, mut b) = (Glide::still(0.0), Glide::still(0.0));
        a.step(1.0, 5.0);
        b.step(1.0, 0.1);
        assert_eq!(a, b);
        assert!(a.at < 1.0);
    }
}
