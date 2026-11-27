//! The hub: Monolith's quick settings as a native panel under the bar. The time and date, a
//! volume slider, the media playing, and toggles (Wi-Fi, Bluetooth, Do not disturb). Drawn on the
//! CPU like the bar; the frosted glass behind it is the compositor's (ext-background-effect), so
//! it costs nothing here. Its data is read only while it's open.
//! (A prototype: it asks wpctl, playerctl, nmcli and bluetoothctl; the real thing would talk to
//! PipeWire and D-Bus itself.)

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;

pub const W: u32 = 380;
pub const H: u32 = 404;
const NOTE_ROW: u32 = 54;
pub const SHOWN_NOTES: usize = 3;

/// the hub's height: its fixed part, and the notifications kept (up to three shown)
pub fn height(notes: usize) -> u32 { if notes == 0 { H } else { H + 34 + NOTE_ROW * notes.min(SHOWN_NOTES) as u32 } }
pub const OPEN_MS: f32 = 170.0;
pub const CLOSE_MS: f32 = 120.0;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Data {
    pub volume: f32,
    pub muted: bool,
    /// (playing, title, artist)
    pub media: Option<(bool, String, String)>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Volume, Mute, Prev, Play, Next, Toggle(usize), Clear, Note(usize) }

/// a command's answer, given up on after a second (bluetoothctl with no Bluetooth waits for good)
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(cmd).args(args).stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let mut out = String::new();
                use std::io::Read;
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return st.success().then(|| out.trim().to_string());
            }
            Ok(None) if start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(15)),
            _ => { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
}

fn read() -> Data {
    let mut d = Data::default();
    if let Some(v) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        d.volume = v.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        d.muted = v.contains("MUTED");
    }
    if let Some(m) = run("playerctl", &["metadata", "--format", "{{status}}\t{{title}}\t{{artist}}"]) {
        let p: Vec<&str> = m.splitn(3, '\t').collect();
        if p.len() == 3 && !p[1].is_empty() { d.media = Some((p[0] == "Playing", p[1].into(), p[2].into())); }
    }
    d.wifi = run("nmcli", &["radio", "wifi"]).map(|s| s == "enabled");
    let adapter = std::fs::read_dir("/sys/class/bluetooth").map(|mut d| d.next().is_some()).unwrap_or(false);
    d.bluetooth = if !adapter { None } else { run("bluetoothctl", &["show"]) }.filter(|s| s.contains("Powered:")).map(|s| s.contains("Powered: yes"));
    d
}

/// the hub's data, read now and every second while `open` stays true
pub fn watch(tx: Sender<Data>, open: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        while open.load(Ordering::Relaxed) {
            if tx.send(read()).is_err() { return; }
            for _ in 0..10 { if !open.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
        }
    });
}

/// something done (off the main thread: the panel never waits on a command)
pub fn act(cmd: &'static str, args: Vec<String>) {
    std::thread::spawn(move || { let _ = Command::new(cmd).args(&args).status(); });
}

const I_VOL: char = '\u{e050}';      // volume_up
const I_MUTE: char = '\u{e04f}';     // volume_off
const I_NOTE: char = '\u{e405}';     // music_note
const I_PREV: char = '\u{e045}';
const I_PLAY: char = '\u{e037}';
const I_PAUSE: char = '\u{e034}';
const I_NEXT: char = '\u{e044}';
const I_WIFI: char = '\u{e63e}';
const I_WIFI_OFF: char = '\u{e648}';
const I_BT: char = '\u{e1a7}';
const I_BT_OFF: char = '\u{e1a9}';
const I_DND: char = '\u{e7f6}';      // notifications_off
const I_BELL: char = '\u{e7f4}';

fn scale_alpha(col: Color, k: f32) -> Color {
    let mut x = col; x.set_alpha((col.alpha() * k).clamp(0.0, 1.0)); x
}

pub struct View<'a> {
    pub data: &'a Data,
    pub clock: &'a str,
    pub date: &'a str,
    pub dnd: bool,
    pub hover: Option<Hit>,
    /// while dragging the slider: where it is (0..1)
    pub drag: Option<f32>,
    /// the notifications kept, newest first
    pub notes: &'a [crate::notify::Note],
}

/// the panel at `progress` (0 closed .. 1 open): it fades in and slides down a little.
/// Returns where things are, in surface coordinates
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let mut hits = Vec::new();
    let dy = (1.0 - progress) * -12.0 * s;
    let (wf, hf) = (w as f32, h as f32);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let (ink, soft, softer) = (p.colors.ink, p.colors.soft, p.colors.softer);

    // the glass: the compositor blurs what's behind; this is its tint and edge
    Painter::pill(&mut pm, 0.0, dy, wf, hf, 24.0 * s, p.colors.edge);
    Painter::pill(&mut pm, 1.0 * s, dy + 1.0 * s, wf - 2.0 * s, hf - 2.0 * s, 23.0 * s, p.colors.panel);

    let pad = 20.0 * s;
    let inner = wf - 2.0 * pad;
    let mut y = dy + pad;

    // the time and the date
    let tx = p.text(&mut pm, v.clock, pad, y + 20.0 * s, 34.0 * s, text, false);
    let _ = tx;
    p.text(&mut pm, v.date, pad, y + 50.0 * s, 13.5 * s, dim, false);
    y += 74.0 * s;

    // volume: the icon mutes, the bar sets it
    let row = 44.0 * s;
    let mid = y + row / 2.0;
    let icon = if v.data.muted { I_MUTE } else { I_VOL };
    if v.hover == Some(Hit::Mute) { Painter::pill(&mut pm, pad - 6.0 * s, mid - 18.0 * s, 36.0 * s, 36.0 * s, 18.0 * s, soft); }
    p.text(&mut pm, &icon.to_string(), pad, mid, 22.0 * s, if v.data.muted { dim } else { text }, true);
    hits.push((pad - 6.0 * s, mid - 18.0 * s, 36.0 * s, 36.0 * s, Hit::Mute));
    let (sx, sw) = (pad + 40.0 * s, inner - 40.0 * s - 46.0 * s);
    let level = v.drag.unwrap_or(v.data.volume.min(1.0));
    Painter::pill(&mut pm, sx, mid - 5.0 * s, sw, 10.0 * s, 5.0 * s, softer);
    Painter::pill(&mut pm, sx, mid - 5.0 * s, (sw * level).max(10.0 * s), 10.0 * s, 5.0 * s, if v.data.muted { dim } else { accent });
    let knob = if v.hover == Some(Hit::Volume) || v.drag.is_some() { 20.0 } else { 16.0 } * s;
    Painter::pill(&mut pm, sx + sw * level - knob / 2.0, mid - knob / 2.0, knob, knob, knob / 2.0, text);
    hits.push((sx - 8.0 * s, mid - 16.0 * s, sw + 16.0 * s, 32.0 * s, Hit::Volume));
    p.text(&mut pm, &format!("{}%", (level * 100.0).round()), sx + sw + 14.0 * s, mid, 13.5 * s, dim, false);
    y += row + 12.0 * s;

    // the media playing
    let card = 76.0 * s;
    Painter::pill(&mut pm, pad, y, inner, card, 18.0 * s, soft);
    Painter::pill(&mut pm, pad + 12.0 * s, y + 14.0 * s, 48.0 * s, 48.0 * s, 14.0 * s, accent);
    p.text(&mut pm, &I_NOTE.to_string(), pad + 23.0 * s, y + card / 2.0, 26.0 * s, ink, true);
    let (playing, title, artist) = v.data.media.clone().unwrap_or((false, "Nothing playing".into(), String::new()));
    let tx = pad + 72.0 * s;
    let room = inner - 72.0 * s - 112.0 * s;
    let cut = |p: &mut Painter, t: &str, px: f32| {
        let mut t = t.to_string();
        while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); }
        t
    };
    let t1 = cut(p, &title, 14.0 * s);
    p.text(&mut pm, &t1, tx, y + 28.0 * s, 14.0 * s, text, false);
    if !artist.is_empty() { let t2 = cut(p, &artist, 12.5 * s); p.text(&mut pm, &t2, tx, y + 49.0 * s, 12.5 * s, dim, false); }
    let mut bx = pad + inner - 110.0 * s;
    for (ic, hit) in [(I_PREV, Hit::Prev), (if playing { I_PAUSE } else { I_PLAY }, Hit::Play), (I_NEXT, Hit::Next)] {
        if v.hover == Some(hit) { Painter::pill(&mut pm, bx, y + card / 2.0 - 17.0 * s, 34.0 * s, 34.0 * s, 17.0 * s, softer); }
        p.text(&mut pm, &ic.to_string(), bx + 5.0 * s, y + card / 2.0, 24.0 * s, if v.data.media.is_some() { text } else { dim }, true);
        hits.push((bx, y + card / 2.0 - 17.0 * s, 34.0 * s, 34.0 * s, hit));
        bx += 36.0 * s;
    }
    y += card + 12.0 * s;

    // the toggles, two a row
    let tiles: [(char, char, &str, Option<bool>); 3] = [
        (I_WIFI, I_WIFI_OFF, "Wi-Fi", v.data.wifi),
        (I_BT, I_BT_OFF, "Bluetooth", v.data.bluetooth),
        (I_DND, I_BELL, "Do not disturb", Some(v.dnd)),
    ];
    let (tw, th, gap) = ((inner - 10.0 * s) / 2.0, 58.0 * s, 10.0 * s);
    for (i, (on_ic, off_ic, name, state)) in tiles.iter().enumerate() {
        let x = pad + (i % 2) as f32 * (tw + gap);
        let ty = y + (i / 2) as f32 * (th + gap);
        let on = *state == Some(true);
        let hov = v.hover == Some(Hit::Toggle(i));
        let bg = if on { if hov { scale_alpha(accent, 0.88) } else { accent } } else if hov { softer } else { soft };
        Painter::pill(&mut pm, x, ty, tw, th, 18.0 * s, bg);
        let fg = if on { ink } else if state.is_none() { dim } else { text };
        p.text(&mut pm, &(if on || state.is_none() { *on_ic } else { *off_ic }).to_string(), x + 14.0 * s, ty + th / 2.0, 22.0 * s, fg, true);
        p.text(&mut pm, name, x + 46.0 * s, ty + th / 2.0 - 8.0 * s, 13.5 * s, fg, false);
        let sub = match state { None => "Not here", Some(true) => "On", Some(false) => "Off" };
        p.text(&mut pm, sub, x + 46.0 * s, ty + th / 2.0 + 10.0 * s, 12.0 * s, if on { scale_alpha(ink, 0.7) } else { dim }, false);
        hits.push((x, ty, tw, th, Hit::Toggle(i)));
    }
    y += 2.0 * th + gap + 14.0 * s;

    // the notifications kept: the newest three (a click lets one go), and Clear
    if !v.notes.is_empty() {
        let head = format!("Notifications · {}", v.notes.len());
        p.text(&mut pm, &head, pad + 4.0 * s, y + 12.0 * s, 13.0 * s, dim, false);
        let cw = p.width("Clear", 13.0 * s) + 20.0 * s;
        let cx = pad + inner - cw;
        if v.hover == Some(Hit::Clear) { Painter::pill(&mut pm, cx, y, cw, 26.0 * s, 13.0 * s, softer); }
        p.text(&mut pm, "Clear", cx + 10.0 * s, y + 13.0 * s, 13.0 * s, text, false);
        hits.push((cx, y, cw, 26.0 * s, Hit::Clear));
        y += 34.0 * s;
        for (i, n) in v.notes.iter().take(SHOWN_NOTES).enumerate() {
            let rh = (NOTE_ROW as f32 - 6.0) * s;
            Painter::pill(&mut pm, pad, y, inner, rh, 14.0 * s, if v.hover == Some(Hit::Note(i)) { softer } else { soft });
            let room = inner - 28.0 * s;
            let fit = |p: &mut Painter, t: &str, px: f32| { let mut t = t.to_string(); while p.width(&t, px) > room && t.chars().count() > 2 { t.pop(); t.pop(); t.push('…'); } t };
            let top = fit(p, &format!("{} · {}", if n.app.is_empty() { "Notification" } else { &n.app }, n.summary), 13.0 * s);
            p.text(&mut pm, &top, pad + 14.0 * s, y + rh / 2.0 - 8.0 * s, 13.0 * s, text, false);
            if !n.body.is_empty() { let b = fit(p, &n.body, 12.0 * s); p.text(&mut pm, &b, pad + 14.0 * s, y + rh / 2.0 + 10.0 * s, 12.0 * s, dim, false); }
            hits.push((pad, y, inner, rh, Hit::Note(i)));
            y += NOTE_ROW as f32 * s;
        }
    }

    // fading in: everything at `progress` of its strength (the buffer is premultiplied)
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// the panel's frosted area, for the compositor's blur: its rounded shape as rectangles
pub fn blur_rects(w: i32, h: i32, r: i32) -> Vec<(i32, i32, i32, i32)> {
    let mut out = vec![(0, r, w, h - 2 * r)];
    let steps = 6;
    for i in 0..steps {
        let y0 = r * i / steps;
        let y1 = r * (i + 1) / steps;
        // how far in the corner reaches at this height (a circle of radius r)
        let dy = (r - y1) as f32;
        let inset = r - ((r * r) as f32 - dy * dy).max(0.0).sqrt() as i32;
        out.push((inset, y0, w - 2 * inset, y1 - y0));
        out.push((inset, h - y1, w - 2 * inset, y1 - y0));
    }
    out
}
