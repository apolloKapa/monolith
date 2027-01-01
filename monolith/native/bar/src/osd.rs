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
pub struct Level { pub volume: f32, pub muted: bool, pub brightness: bool, pub mic: bool,
    /// the microphone's level moved, nothing more: the bar's module is drawn again, no pop-up
    pub quiet: bool }

/// where the shell's OSD sits (Settings → OSD: osd.x, osd.y as shares of the room; "bottom" or "top")
pub fn place() -> (f32, f32) {
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let o = &v["osd"];
    let top = o["position"].as_str() == Some("top");
    (o["x"].as_f64().unwrap_or(0.5) as f32, o["y"].as_f64().unwrap_or(if top { 0.08 } else { 0.88 }) as f32)
}

/// upright (Settings → OSD → Direction: osd.orientation "vertical")
pub fn vertical() -> bool { crate::prefs::load()["osd"]["orientation"].as_str() == Some("vertical") }
/// the volume, the microphone and the brightness side by side (osd.orientation "columns", #93)
pub fn columns() -> bool { crate::prefs::load()["osd"]["orientation"].as_str() == Some("columns") }
/// how it's drawn; words have no columns: they lie across
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape { Across, Upright, Columns }
pub fn shape(words: bool) -> Shape { if vertical() { Shape::Upright } else if columns() && !words { Shape::Columns } else { Shape::Across } }
/// its size: 340 x 60 lying down, 64 x 300 upright (status/Osd.qml)
pub fn size(s: Shape) -> (u32, u32) { match s { Shape::Upright => (64, 300), Shape::Across => (W, H), Shape::Columns => (220, 238) } }

/// the microphone as last heard of, and the output's name: what the columns show beside the volume
pub static MIC: std::sync::Mutex<Option<(f32, bool)>> = std::sync::Mutex::new(None);
pub static NAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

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
        // (MONOLITH_TEST_LEDS: a stand-in folder, for the tests)
        let lights = std::env::var_os("MONOLITH_TEST_LEDS").unwrap_or_else(|| "/sys/class/leds".into());
        let led = |end: &str| -> Vec<std::path::PathBuf> { std::fs::read_dir(&lights).ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(end))).collect() };
        let hypr = crate::hypr::here();
        let (mut caps_p, mut num_p) = (led("::capslock"), led("::numlock"));
        let leds = |ps: &Vec<std::path::PathBuf>| -> Option<bool> {
            let v: Vec<bool> = ps.iter().filter_map(|p| std::fs::read_to_string(p.join("brightness")).ok()).filter_map(|t| t.trim().parse::<u32>().ok()).map(|v| v > 0).collect();
            (!v.is_empty()).then(|| v.iter().any(|x| *x))
        };
        let on = |ps: &Vec<std::path::PathBuf>, caps: bool| -> Option<bool> {
            if hypr {
                // (asked only while a pop-up for them is wanted)
                if !wanted("caps") && !wanted("num") { return None; }
                if let Some((_, _, c, n)) = crate::hypr::keyboard() { return Some(if caps { c } else { n }); }
            }
            leds(ps)
        };
        let air = || {
            let soft: Vec<String> = std::fs::read_dir("/sys/class/rfkill").ok().into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path().join("soft")).ok()).collect();
            (!soft.is_empty()).then(|| soft.iter().all(|t| t.trim() != "0"))
        };
        let (mut c, mut n, mut a) = (on(&caps_p, true), on(&num_p, false), air());
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            tick += 1;
            // (a keyboard unplugged and back has other names for them)
            if tick % 8 == 0 { (caps_p, num_p) = (led("::capslock"), led("::numlock")); }
            let c2 = on(&caps_p, true);
            if let (Some(was), Some(now)) = (c, c2) { if was != now && tx.send(Light::Caps(now)).is_err() { return; } }
            c = c2.or(c);
            let n2 = on(&num_p, false);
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
    if crate::audio::backend() != crate::audio::Backend::Wp { let (volume, muted) = crate::audio::get(false)?; return Some(Level { volume, muted, brightness: false, mic: false, quiet: false }); }
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some(Level { volume: s.split_whitespace().nth(1)?.parse().ok()?, muted: s.contains("MUTED"), brightness: false, mic: false, quiet: false })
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

/// what a word from the sound server asks for: a look at the output, at the microphone, or only at which
/// microphone it is (it came, it went, another one is the default, the server is there at last): no pop-up
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look { Out, Mic, Which }
fn asks(line: &str) -> Option<Look> {
    let change = line.contains("'change'");
    if line.contains(" sink ") { return change.then_some(Look::Out); }
    if line.contains(" source ") { return Some(if change { Look::Mic } else { Look::Which }); }
    line.contains(" server ").then_some(Look::Which)
}

/// what the bar is told of the microphone: `now`, as it was at the last look, whether it was muted when it
/// was last there, and whether a pop-up may say so. At a login the shell is there before the sound server:
/// the first level it hears is news for the bar (it drew "muted", and stayed that way), not for a pop-up
fn mic_news(now: Option<(f32, bool)>, before: Option<(f32, bool)>, was: Option<bool>, loud: bool) -> Option<Level> {
    let (volume, muted) = now.unwrap_or((0.0, true));
    let turned = loud && now.is_some() && was.is_some_and(|w| w != muted);
    (turned || now != before).then_some(Level { volume, muted, brightness: false, mic: true, quiet: !turned })
}

/// a Level each time the output's volume or mute changes (not at the start: that's no change), and
/// the microphone's when it's muted or not any more. (Not each time its level does: a call sets
/// that by itself, all the time)
pub fn watch(tx: Sender<Level>) {
    let (said, heard) = std::sync::mpsc::channel::<Look>();
    // (one listens: a word for each change to an output; the shell's one `pactl subscribe`)
    let lines = crate::pulse::listen();
    std::thread::spawn(move || {
        for line in lines {
            if let Some(l) = asks(&line) { if said.send(l).is_err() { return; } }
        }
    });
    // (the other looks, at once: one look for all that was said meanwhile. It used to wait 25 ms
    // and then look, once for every word, one after another: the pop-up moved that much after
    // the key, and a held key (25 steps a second) left it next to no room to keep up)
    std::thread::spawn(move || {
        let mut last = read();
        let mic = || { let m = crate::audio::get(true); if let Ok(mut g) = MIC.lock() { *g = m; } m };
        let name = || if columns() { let n = crate::audio::name(false); if let Ok(mut g) = NAME.lock() { *g = n; } };
        let mut before = mic();
        let mut quiet = before.map(|m| m.1);
        // (the bar may be drawn already, without it)
        if let Some(l) = mic_news(before, None, None, false) { if tx.send(l).is_err() { return; } }
        name();
        let start = std::time::Instant::now();
        loop {
            // (no answer yet: asked again every second of the first minute, whoever says so or not)
            let first = if before.is_none() && start.elapsed() < Duration::from_secs(60) {
                match heard.recv_timeout(Duration::from_secs(1)) {
                    Ok(l) => l,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Look::Which,
                    Err(_) => return,
                }
            } else { match heard.recv() { Ok(l) => l, Err(_) => return } };
            let (mut out, mut inp, mut loud) = (false, false, false);
            for l in std::iter::once(first).chain(heard.try_iter()) {
                match l { Look::Out => out = true, Look::Mic => { inp = true; loud = true; } Look::Which => inp = true }
            }
            if inp {
                let m = mic();
                if let Some(l) = mic_news(m, before, quiet, loud) { if tx.send(l).is_err() { return; } }
                before = m;
                quiet = m.map(|m| m.1).or(quiet);
            }
            if !out { continue; }
            name();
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
        else if l.mic { if l.muted { "mic_off" } else { "mic" } } else if l.muted || l.volume <= 0.001 { "volume_off" } else { "volume_up" };
    // (past 100 %: the number it is, in the colour that says so. It read 100 there)
    let over = layout.is_none() && !l.muted && l.volume > 1.005;
    let accent = if over { p.colors.m("error", (255, 180, 171), 1.0) } else { p.colors.accent };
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
            Some(t) => short(t),
            None => format!("{}", (l.volume * 100.0).round()),
        };
        let tw = p.width_k(&word, 12.0 * s, 5) / s;
        p.text_k(&mut pm, &word, (wf / 2.0 - tw / 2.0) * s, (hf - 20.0) * s, 12.0 * s, p.colors.text, 5);
    } else {
    Painter::pill(&mut pm, 10.0 * s, (mid - 20.0) * s, 40.0 * s, 40.0 * s, 14.0 * s, accent);
    crate::cc::glyph_f(p, &mut pm, ic, 30.0, mid, 22.0, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
    if let Some(name) = layout {
        let name = p.fit(name, 13.0 * s, 5, (wf - 80.0) * s);
        p.text_k(&mut pm, &name, 64.0 * s, mid * s, 13.0 * s, p.colors.text, 5);
    } else {
        let pct = format!("{}%", (l.volume * 100.0).round());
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

/// how long it takes to grow in and to shrink away
pub const IN_MS: f32 = 340.0;
pub const OUT_MS: f32 = 280.0;
/// how big and how solid it is this far in (0..1): quick at first and settling; the same on its way
/// out, so one turned round goes on from where it was
pub fn zoom_at(way: f32) -> (f32, f32) {
    let e = 1.0 - (1.0 - way.clamp(0.0, 1.0)).powi(3);
    (0.55 + 0.45 * e, (e * 1.25).min(1.0))
}
/// the picture there made this big about its middle, this solid
pub fn zoomed(canvas: &mut [u8], w: u32, h: u32, k: f32, seen: f32) {
    let Some(whole) = tiny_skia::IntSize::from_wh(w, h).and_then(|z| tiny_skia::Pixmap::from_vec(canvas.to_vec(), z)) else { return };
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let to = tiny_skia::Transform::from_translate(w as f32 * (1.0 - k) / 2.0, h as f32 * (1.0 - k) / 2.0).pre_scale(k, k);
    pm.draw_pixmap(0, 0, whole.as_ref(), &tiny_skia::PixmapPaint { opacity: seen, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, to, None);
}
#[cfg(test)]
mod zoom_tests {
    use super::*;
    /// from small and clear to whole, never bigger than its surface, and the same picture at the end
    #[test]
    fn it_grows_in() {
        let mut was = (0.0, -1.0);
        for i in 0..=20 { let z = zoom_at(i as f32 / 20.0); assert!(z.0 > was.0 && z.1 >= was.1 && z.0 <= 1.0, "{z:?}"); was = z; }
        assert_eq!((zoom_at(0.0).1, zoom_at(1.0)), (0.0, (1.0, 1.0)));
        let full = vec![255u8; 40 * 20 * 4];
        let (mut a, mut b) = (full.clone(), full.clone());
        zoomed(&mut a, 40, 20, 0.5, 1.0);
        assert_eq!((a[3], a[(10 * 40 + 20) * 4 + 3]), (0, 255));
        zoomed(&mut b, 40, 20, 1.0, 1.0);
        assert!(b == full);
    }
}

/// one of the columns: its picture, its level (as drawn, and the number), muted
#[derive(Clone, Copy, Debug)]
pub struct Col { pub icon: &'static str, pub at: f32, pub value: f32, pub muted: bool }

/// the columns there are something to say of, and which of them `l` is about
pub fn cols(l: Level, at: f32, volume: Option<(f32, bool)>, mic: Option<(f32, bool)>, bright: Option<f32>) -> (Vec<Col>, usize) {
    let v = if l.mic || l.brightness { volume } else { Some((l.volume, l.muted)) };
    let m = if l.mic { Some((l.volume, l.muted)) } else { mic };
    let b = if l.brightness { Some(l.volume) } else { bright };
    let mut out = Vec::new();
    let mut hot = 0;
    let mut put = |now: bool, c: Col| { if now { hot = out.len(); } out.push(Col { at: if now { at } else { c.value }, ..c }); };
    if let Some((v, q)) = v { put(!l.mic && !l.brightness, Col { icon: crate::canal::vol_icon(v, q), at: v, value: v, muted: q }); }
    if let Some((v, q)) = m { put(l.mic, Col { icon: if q { "mic_off" } else { "mic" }, at: v, value: v, muted: q }); }
    if let Some(v) = b { put(l.brightness, Col { icon: if v < 0.34 { "brightness_low" } else if v < 0.67 { "brightness_medium" } else { "brightness_high" }, at: v, value: v, muted: false }); }
    (out, hot)
}

/// how much of the number shows in the icon's place, `up` ms after it began to and `idle` ms after
/// the level last changed: the icon goes in 100, the number comes in 200, and half a second after
/// it's done moving the icon is back
pub fn number_in(up: f32, idle: f32) -> f32 { ((up - 100.0) / 200.0).clamp(0.0, 1.0).min(1.0 - ((idle - 500.0) / 200.0).clamp(0.0, 1.0)) }

/// the columns (#93): the one that changed bright, its number in its icon's place while it does
#[allow(clippy::too_many_arguments)]
pub fn paint_cols(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, c: &[Col], hot: usize, number: f32, name: Option<&str>) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let (card, hair) = (p.colors.card(), p.colors.hair);
    if crate::draw::look().liquid && crate::finish::glass_live() {
        Painter::outlined(pm, 0.0, 0.0, wf * s, hf * s, 22.0 * s, p.colors.panel, s, crate::draw::rim(p.colors.edge, p.colors.panel));
        crate::finish::glass_pane(pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 21.0 * s);
    } else { Painter::outlined(pm, 0.0, 0.0, wf * s, hf * s, 22.0 * s, card, s, crate::draw::rim(hair, card)); }
    let l = crate::sysdrop::Look::of(p);
    let alpha = crate::sysdrop::alpha;
    const BAR: (f32, f32) = (30.0, 150.0);
    let step = 60.0;
    let (x0, top) = (wf / 2.0 - (c.len() as f32 - 1.0) * step / 2.0, 48.0);
    for (i, v) in c.iter().enumerate() {
        let cx = x0 + i as f32 * step;
        let (now, over) = (i == hot, v.value > 1.005 && !v.muted);
        let col = if v.muted { alpha(l.text, 0.40) } else if over { l.danger } else if now { l.accent } else { alpha(l.accent, 0.55) };
        let k = if now { number } else { 0.0 };
        let ink = if v.muted || over { l.danger } else if now { l.text } else { l.sub };
        if k < 1.0 { crate::cc::glyph_f(p, pm, v.icon, cx, 28.0, 23.0, alpha(ink, 1.0 - k), s, true); }
        if k > 0.0 { let t = format!("{}%", (v.value * 100.0).round()); let tw = crate::cc::tnum_w(p, &t, 13.0 * s, 5); crate::cc::tnum(p, pm, &t, cx * s - tw / 2.0, 28.0 * s, 13.0 * s, alpha(ink, k), 5); }
        Painter::pill(pm, (cx - BAR.0 / 2.0) * s, top * s, BAR.0 * s, BAR.1 * s, BAR.0 / 2.0 * s, l.over);
        let at = v.at.clamp(0.0, 1.0);
        if crate::draw::look().wavy {
            // (kept inside the pill's round ends)
            let (a, b) = (top + 13.0, top + BAR.1 - 13.0);
            let wave = |y: f32| cx + 6.0 * ((b - y) * std::f32::consts::TAU / 31.0).sin();
            let split = b - (b - a) * at;
            let part = |pm: &mut PixmapMut, from: f32, to: f32, c: tiny_skia::Color| {
                if to - from < 0.5 { return; }
                let mut pb = tiny_skia::PathBuilder::new();
                pb.move_to(wave(from) * s, from * s);
                let mut y = from;
                while y + 1.5 < to { y += 1.5; pb.line_to(wave(y) * s, y * s); }
                pb.line_to(wave(to) * s, to * s);
                if let Some(path) = pb.finish() {
                    let mut q = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                    q.set_color(c);
                    pm.stroke_path(&path, &q, &tiny_skia::Stroke { width: 4.0 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
                }
            };
            part(pm, a, split, alpha(l.text, 0.13));
            part(pm, split, b, col);
        } else if at > 0.0 { let bh = (BAR.1 * at).max(BAR.0); Painter::pill(pm, (cx - BAR.0 / 2.0) * s, (top + BAR.1 - bh) * s, BAR.0 * s, bh * s, BAR.0 / 2.0 * s, col); }
    }
    if let Some(n) = name {
        crate::i18n::as_it_is(|| { let n = p.fit(n, 11.0 * s, 0, (wf - 32.0) * s); let tw = p.width_k(&n, 11.0 * s, 0); p.text_k(pm, &n, wf * s / 2.0 - tw / 2.0, (hf - 20.0) * s, 11.0 * s, l.sub, 0); });
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
}

#[cfg(test)]
mod mic_test {
    use super::*;

    /// a login: the bar is there before the sound server. What it hears then reaches the bar, without a pop-up
    #[test]
    fn the_first_level_is_for_the_bar_only() {
        let on = Some((0.8, false));
        assert_eq!(mic_news(None, None, None, false), None);
        let l = mic_news(on, None, None, false).unwrap();
        assert_eq!((l.muted, l.mic, l.quiet), (false, true, true));
        // muted by hand: said; the same again: nothing; only its level: the bar alone
        assert!(!mic_news(Some((0.8, true)), on, Some(false), true).unwrap().quiet);
        assert_eq!(mic_news(on, on, Some(false), true), None);
        assert!(mic_news(Some((0.5, false)), on, Some(false), true).unwrap().quiet);
        // another microphone, muted: the bar shows it, nothing pops up
        assert!(mic_news(Some((0.8, true)), on, Some(false), false).unwrap().quiet);
        // the server went, and came back the same
        assert!(mic_news(None, on, Some(false), false).is_some_and(|l| l.muted && l.quiet));
        assert!(mic_news(on, None, Some(false), false).is_some_and(|l| !l.muted && l.quiet));
    }

    #[test]
    fn the_sound_servers_words() {
        let a = |w: &str| asks(&format!("Event {w}"));
        assert_eq!((a("'change' on sink #56"), a("'new' on sink #56")), (Some(Look::Out), None));
        assert_eq!((a("'change' on source #57"), a("'new' on source #57"), a("'remove' on source #57")), (Some(Look::Mic), Some(Look::Which), Some(Look::Which)));
        assert_eq!(a("'change' on server #0"), Some(Look::Which));
        // (what plays or records, and programs: nothing)
        assert_eq!((a("'change' on sink-input #90"), a("'new' on source-output #91"), a("'new' on client #92")), (None, None, None));
    }
}

#[cfg(test)]
mod cols_test {
    use super::*;

    /// the one that changed is the bright one, whichever are there
    #[test]
    fn the_one_that_changed_is_picked() {
        let l = |mic, brightness| Level { volume: 0.4, muted: false, brightness, mic, quiet: false };
        let of = |l, v, m, b| { let (c, hot) = cols(l, 0.3, v, m, b); (c.len(), hot, c[hot].at, c[hot].value) };
        assert_eq!(of(l(false, false), None, Some((0.7, false)), Some(0.5)), (3, 0, 0.3, 0.4));
        assert_eq!(of(l(true, false), Some((0.7, false)), None, Some(0.5)), (3, 1, 0.3, 0.4));
        assert_eq!(of(l(false, true), Some((0.7, false)), None, None), (2, 1, 0.3, 0.4));
        assert_eq!(of(l(false, true), None, None, None), (1, 0, 0.3, 0.4));
    }

    #[test]
    fn the_number_comes_and_goes() {
        assert_eq!((number_in(0.0, 0.0), number_in(100.0, 0.0), number_in(300.0, 100.0), number_in(900.0, 500.0), number_in(1200.0, 700.0)), (0.0, 0.0, 1.0, 1.0, 0.0));
        // (a held key: it stays)
        assert_eq!(number_in(5000.0, 40.0), 1.0);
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

/// a keyboard's name (or "Capture in 3 s") in a few letters, for the upright one: what tells it from
/// the others of its language ("English (US)": US), or the number
fn short(t: &str) -> String {
    let n: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if t.ends_with(" s") && !n.is_empty() { return n; }
    let of = t.split_once('(').and_then(|(_, r)| r.split_once(')')).map(|(v, _)| v.trim()).filter(|v| (2..=3).contains(&v.chars().count()));
    of.map_or_else(|| t.chars().take(2).collect(), str::to_string).to_uppercase()
}

#[cfg(test)]
mod short_names {
    #[test]
    fn a_keyboard_in_a_few_letters() {
        for (t, w) in [("English (US)", "US"), ("English (UK)", "UK"), ("Greek", "GR"), ("German (no dead keys)", "GE"), ("Capture in 3 s", "3"), ("Ελληνικά", "ΕΛ")] { assert_eq!(super::short(t), w); }
    }
}
