//! The speaker's drop-down (status/SoundDrop.qml): the output playing now (its name, mute, a wavy
//! volume), the other outputs to switch to, the microphone, and each app playing with its own
//! volume. Read from PulseAudio's JSON (pactl, PipeWire's pulse server) while it's open.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::{Color, PixmapMut};

use crate::cc::{edged, glyph, glyph_f, slider};
use crate::draw::Painter;

pub const W: u32 = 460;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Dev { pub name: String, pub desc: String, pub vol: f32, pub muted: bool }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Stream { pub index: u32, pub app: String, pub media: String, pub vol: f32, pub muted: bool }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Data { pub sinks: Vec<Dev>, pub sink: Option<String>, pub source: Option<Dev>, pub streams: Vec<Stream> }

impl Data {
    pub fn current(&self) -> Option<&Dev> { self.sink.as_ref().and_then(|n| self.sinks.iter().find(|d| &d.name == n)) }
}

fn json(args: &[&str]) -> serde_json::Value {
    if !crate::audio::pulse_ok() { return serde_json::Value::Null; }
    Command::new("pactl").arg("-f").arg("json").args(args).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
}
fn text(args: &[&str]) -> String { if !crate::audio::pulse_ok() { return String::new(); } Command::new("pactl").args(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default() }
fn vol(v: &serde_json::Value) -> f32 {
    let n: Vec<f32> = v["volume"].as_object().into_iter().flat_map(|o| o.values()).filter_map(|c| c["value_percent"].as_str()?.trim_end_matches('%').parse::<f32>().ok()).collect();
    if n.is_empty() { 0.0 } else { n.iter().sum::<f32>() / n.len() as f32 / 100.0 }
}

#[cfg(test)]
static READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn read() -> Data {
    #[cfg(test)]
    READS.fetch_add(1, Ordering::Relaxed);
    let dev = |v: &serde_json::Value| Dev { name: v["name"].as_str().unwrap_or("").into(), desc: v["description"].as_str().unwrap_or("").into(), vol: vol(v), muted: v["mute"].as_bool() == Some(true) };
    let sinks: Vec<Dev> = json(&["list", "sinks"]).as_array().into_iter().flatten().map(dev).collect();
    let src_name = text(&["get-default-source"]);
    let source = json(&["list", "sources"]).as_array().into_iter().flatten().find(|v| v["name"].as_str() == Some(src_name.as_str())).map(dev);
    let streams = json(&["list", "sink-inputs"]).as_array().into_iter().flatten().map(|v| {
        let pr = &v["properties"];
        Stream { index: v["index"].as_u64().unwrap_or(0) as u32, app: pr["application.name"].as_str().unwrap_or("App").into(), media: pr["media.name"].as_str().unwrap_or("").into(), vol: vol(v), muted: v["mute"].as_bool() == Some(true) }
    }).collect();
    let sink = Some(text(&["get-default-sink"])).filter(|s| !s.is_empty());
    let d = Data { sinks, sink, source, streams };
    if let Ok(mut l) = LAST.lock() { *l = Some(d.clone()); }
    d
}

/// the last reading, from any thread
static LAST: std::sync::Mutex<Option<Data>> = std::sync::Mutex::new(None);
/// what the panel opens with: the last reading, the watcher bringing the new one. Only the very
/// first open reads here (five pactl runs on the shell's thread each open, #165)
pub fn cached() -> Data { LAST.lock().ok().and_then(|l| l.clone()).unwrap_or_else(read) }

/// read now, then again whenever the sound server says something changed, while `open`. (It was
/// read every second: five pactl runs a second while the panel was open, #43.) With no word from
/// the sound server (no `pactl subscribe`: sndio, OSS, not up yet) it's looked at each second
pub fn watch(tx: Sender<Data>, open: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let said = crate::pulse::listen();
        // (sinks, sources, their streams, the defaults; not clients coming and going, nor what
        // records: those don't change what the panel shows)
        let relevant = |l: &str| (l.contains(" sink") || l.contains(" source") || l.contains(" server") || l.contains(" card")) && !l.contains("source-output");
        let mut last: Option<Data> = None;
        let mut want = true;
        let mut read_at = std::time::Instant::now();
        while open.load(Ordering::Relaxed) {
            // (and every 15 s whatever was said; each second when nothing can be)
            let every = Duration::from_secs(if crate::pulse::running() { 15 } else { 1 });
            let force = REREAD.swap(false, Ordering::Relaxed);
            if want || force || read_at.elapsed() >= every {
                let d = read();
                (want, read_at) = (false, std::time::Instant::now());
                if force || last.as_ref() != Some(&d) { last = Some(d.clone()); if tx.send(d).is_err() { return; } }
            }
            // (100 ms at a time, so a closed panel ends this soon. A slider dragged elsewhere says
            // a lot at once: read once for the lot, a moment after the first word)
            match said.recv_timeout(Duration::from_millis(100)) {
                Ok(l) if relevant(&l) => { std::thread::sleep(Duration::from_millis(60)); while said.try_recv().is_ok() {} want = true; }
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    });
}

/// after something was set: the sound read again and sent even when it looks the same as last
/// time, so the panel shows what the server has (a mute that didn't take, a device not switched:
/// the panel kept showing what was asked (#163); a change missed while a slider was held (#162))
static REREAD: AtomicBool = AtomicBool::new(false);

/// something set (off the main thread). One worker does them in the order they were asked, the
/// slider's many steps for one thing merged into the last: each had a thread of its own, and an
/// earlier value could land after the last one (#164)
pub fn act(args: Vec<String>) {
    static Q: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Vec<String>>>> = std::sync::OnceLock::new();
    let q = Q.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
        std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() { batch.push(more); }
                // (a set-…-volume or -mute for the same thing as a later one: only the later one)
                let key = |a: &Vec<String>| (a.first().is_some_and(|c| c.starts_with("set-") && (c.ends_with("-volume"))).then(|| (a[0].clone(), a.get(1).cloned().unwrap_or_default())));
                let n = batch.len();
                for (i, args) in batch.iter().enumerate() {
                    if let Some(k) = key(args) { if batch[i + 1..n].iter().any(|b| key(b).as_ref() == Some(&k)) { continue; } }
                    // (no pactl, as on OpenBSD: the volume words done on the sound here)
                    if !matches!(crate::audio::backend(), crate::audio::Backend::Wp | crate::audio::Backend::Pa) {
                        if let Some(a) = crate::audio::from_pactl(args) { crate::audio::act(a); }
                        continue;
                    }
                    let _ = Command::new("pactl").args(args).status();
                }
                REREAD.store(true, Ordering::Relaxed);
            }
        });
        std::sync::Mutex::new(tx)
    });
    if let Ok(tx) = q.lock() { let _ = tx.send(args); }
}

/// what a level is: the output, the microphone, an app (its stream)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level { Out, Mic, App(u32) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Mute, Level(Level), Icon(Level), Outputs, Device(usize), More }

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn icon_of(desc: &str) -> &'static str {
    let d = desc.to_lowercase();
    if d.contains("headphone") || d.contains("headset") { "headphones" } else if d.contains("hdmi") || d.contains("displayport") { "tv" } else { "speaker" }
}

/// the card's height for these (logical)
pub fn height(d: &Data, expanded: bool) -> u32 {
    let mut h = 150.0;
    if d.sinks.len() > 1 { h += 10.0 + 52.0; if expanded { h += d.sinks.len() as f32 * 50.0 - 2.0; } }
    if d.source.is_some() { h += 10.0 + 100.0; }
    if !d.streams.is_empty() { h += 10.0 + 18.0 + d.streams.len() as f32 * 110.0; }
    h += 10.0 + 40.0;
    (h + 2.0 * pad()).min(900.0).ceil() as u32
}

pub struct View<'a> { pub data: &'a Data, pub expanded: bool, pub hover: Option<Hit>, pub drag: Option<(Level, f32)> }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let d = v.data;
    let text_c = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(p.colors.text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    let mut hits = Vec::new();
    edged(pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), edge);
    crate::finish::panel(pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s, s, accent);
    crate::finish::glass_pane(pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    let (x0, cw) = (pad(), wf - 2.0 * pad());
    let mut y = pad();
    let level = |lv: Level, now: f32| match v.drag { Some((l, x)) if l == lv => x, _ => now };
    // the output playing now
    let cur = d.current();
    let muted = cur.is_some_and(|c| c.muted);
    edged(pm, x0, y, cw, 150.0, 20.0, s, selected, edge);
    let (bx, by) = (x0 + 16.0, y + 16.0);
    Painter::pill(pm, bx * s, by * s, 50.0 * s, 50.0 * s, 25.0 * s, accent);
    glyph_f(p, pm, icon_of(cur.map_or("", |c| c.desc.as_str())), bx + 25.0, by + 25.0, 24.0, on_accent, s, true);
    let name = cur.map(|c| c.desc.clone()).unwrap_or_else(|| "No output".into());
    let room = (cw - 16.0 - 50.0 - 12.0 - 10.0 - 72.0 - 12.0 - 44.0 - 14.0) * s;
    let mut nm = name.clone();
    while p.width_k(&nm, 13.0 * s, 5) > room && nm.chars().count() > 1 { nm.pop(); }
    if nm != name { nm.push('…'); }
    p.text_k(pm, &nm, (bx + 62.0) * s, (by + 16.0) * s, 13.0 * s, text_c, 5);
    // (no output there: said once, its controls not offered. It read "Playing here" too (#170))
    p.text_k(pm, if cur.is_none() { "Pick one below" } else if muted { "Muted" } else { "Playing here" }, (bx + 62.0) * s, (by + 34.0) * s, 11.0 * s, sub, 0);
    // (the sound's bars at rest: short ticks)
    let mx = x0 + cw - 14.0 - 44.0;
    let bars_x = mx - 12.0 - 72.0;
    for i in 0..12 { Painter::pill(pm, (bars_x + i as f32 * 6.25) * s, (by + 25.0 - 1.5) * s, 3.25 * s, 3.0 * s, 1.5 * s, alpha(accent, if muted { 0.25 } else { 1.0 })); }
    let hov = v.hover == Some(Hit::Mute);
    Painter::pill(pm, mx * s, (by + 3.0) * s, 44.0 * s, 44.0 * s, 10.0 * s, if muted { accent } else if hov { high } else { control });
    glyph_f(p, pm, if muted { "volume_off" } else { "volume_up" }, mx + 22.0, by + 25.0, 20.0, if muted { on_accent } else { text_c }, s, true);
    if cur.is_some() { hits.push((mx, by + 3.0, 44.0, 44.0, Hit::Mute)); }
    let ov = level(Level::Out, cur.map_or(0.0, |c| c.vol));
    let vi = if muted || ov == 0.0 { "volume_off" } else if ov < 0.4 { "volume_down" } else { "volume_up" };
    let r = slider(p, pm, x0 + 16.0, y + 84.0, cw - 32.0, 50.0, s, vi, ov, muted);
    // (the icon first: the first box a click is in wins, and the slider's has the icon inside it,
    // so a click on the icon set the volume instead of muting (#168))
    if cur.is_some() {
        hits.push((x0 + 16.0, y + 84.0, 50.0, 50.0, Hit::Icon(Level::Out)));
        hits.push((r.0, r.1, r.2, r.3, Hit::Level(Level::Out)));
    }
    y += 150.0;
    // the other outputs
    if d.sinks.len() > 1 {
        y += 10.0;
        let hov = v.hover == Some(Hit::Outputs);
        Painter::pill(pm, x0 * s, y * s, cw * s, 52.0 * s, 18.0 * s, if hov || v.expanded { high } else { container });
        glyph(p, pm, "swap_horiz", x0 + 24.0, y + 26.0, 20.0, sub, s);
        p.text_k(pm, &format!("Output  ·  {} devices", d.sinks.len()), (x0 + 46.0) * s, (y + 26.0) * s, 13.0 * s, text_c, 0);
        glyph(p, pm, if v.expanded { "expand_less" } else { "expand_more" }, x0 + cw - 24.0, y + 26.0, 20.0, sub, s);
        hits.push((x0, y, cw, 52.0, Hit::Outputs));
        y += 52.0;
        if v.expanded {
            for (i, dv) in d.sinks.iter().enumerate() {
                let on = Some(&dv.name) == d.sink.as_ref();
                let hov = v.hover == Some(Hit::Device(i));
                if on || hov { Painter::pill(pm, x0 * s, (y + 2.0) * s, cw * s, 48.0 * s, 18.0 * s, if on { selected } else { container }); }
                glyph_f(p, pm, icon_of(&dv.desc), x0 + 23.5, y + 26.0, 19.0, if on { accent } else { sub }, s, on);
                p.text_k(pm, &dv.desc, (x0 + 45.0) * s, (y + 26.0) * s, 11.0 * s, text_c, if on { 5 } else { 0 });
                if on { glyph_f(p, pm, "check_circle", x0 + cw - 23.0, y + 26.0, 18.0, accent, s, true); }
                hits.push((x0, y + 2.0, cw, 48.0, Hit::Device(i)));
                y += 50.0;
            }
            y -= 2.0;
        }
    }
    // the microphone
    if let Some(src) = &d.source {
        y += 10.0;
        Painter::pill(pm, x0 * s, y * s, cw * s, 100.0 * s, 20.0 * s, high);
        p.text_k(pm, &format!("{}{}", src.desc, if src.muted { "  ·  Muted" } else { "" }), (x0 + 14.0) * s, (y + 12.0 + 7.0) * s, 11.0 * s, sub, 0);
        let r = slider(p, pm, x0 + 14.0, y + 40.0, cw - 28.0, 46.0, s, if src.muted { "mic_off" } else { "mic" }, level(Level::Mic, src.vol), src.muted);
        hits.push((x0 + 14.0, y + 40.0, 46.0, 46.0, Hit::Icon(Level::Mic)));
        hits.push((r.0, r.1, r.2, r.3, Hit::Level(Level::Mic)));
        y += 100.0;
    }
    // the apps playing
    if !d.streams.is_empty() {
        y += 10.0;
        p.text_k(pm, "Apps", (x0 + 6.0) * s, (y + 9.0) * s, 11.0 * s, sub, 5);
        y += 18.0;
        // (room kept at the foot for "More sound settings", and the apps that don't fit said there:
        // past the panel's height they were cut off, the mixer's way in with them (#166))
        let foot = 10.0 + 40.0 + 22.0;
        for (k, st) in d.streams.iter().enumerate() {
            if y + 10.0 + 100.0 > hf - pad() - foot {
                let more = d.streams.len() - k;
                let t = if more == 1 { "1 more app: in More sound settings".to_string() } else { format!("{more} more apps: in More sound settings") };
                p.text_k(pm, &t, (x0 + 6.0) * s, (y + 10.0 + 9.0) * s, 11.0 * s, sub, 0);
                y += 22.0;
                break;
            }
            y += 10.0;
            Painter::pill(pm, x0 * s, y * s, cw * s, 100.0 * s, 20.0 * s, high);
            let label = if st.media.is_empty() { st.app.clone() } else { format!("{}  ·  {}", st.app, st.media) };
            let mut l = label.clone();
            while p.width_k(&l, 11.0 * s, 0) > (cw - 28.0) * s && l.chars().count() > 1 { l.pop(); }
            if l != label { l.push('…'); }
            p.text_k(pm, &l, (x0 + 14.0) * s, (y + 19.0) * s, 11.0 * s, sub, 0);
            let lv = Level::App(st.index);
            let r = slider(p, pm, x0 + 14.0, y + 40.0, cw - 28.0, 46.0, s, if st.muted { "volume_off" } else { "volume_up" }, level(lv, st.vol), st.muted);
            hits.push((x0 + 14.0, y + 40.0, 46.0, 46.0, Hit::Icon(lv)));
            hits.push((r.0, r.1, r.2, r.3, Hit::Level(lv)));
            y += 100.0;
        }
    }
    // more sound settings (the full mixer): always in reach
    y = (y + 10.0).min(hf - pad() - 40.0);
    {
        if v.hover == Some(Hit::More) { Painter::pill(pm, x0 * s, y * s, cw * s, 40.0 * s, 10.0 * s, container); }
        let t = "More sound settings";
        let tw = p.width_k(t, 11.0 * s, 0) / s;
        let cx = x0 + (cw - (18.0 + 8.0 + tw)) / 2.0;
        glyph(p, pm, "tune", cx + 9.0, y + 20.0, 18.0, sub, s);
        p.text_k(pm, t, (cx + 26.0) * s, (y + 20.0) * s, 11.0 * s, sub, 0);
        hits.push((x0, y, cw, 40.0, Hit::More));
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// against the session's own sound server (it only reads): the open panel reads once, then not
/// again while nothing changes (it read each second, #43)
#[cfg(test)]
mod watch_test {
    use super::*;
    #[test]
    #[ignore]
    fn reads_on_change_only() {
        let (tx, _rx) = calloop::channel::channel::<Data>();
        let open = Arc::new(AtomicBool::new(true));
        watch(tx, open.clone());
        std::thread::sleep(Duration::from_secs(4));
        let reads = READS.load(Ordering::Relaxed);
        // (what doesn't change the panel: no read; a sink's change, said many times: one read)
        crate::pulse::say("Event 'new' on client #999");
        crate::pulse::say("Event 'change' on source-output #998");
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(READS.load(Ordering::Relaxed), reads, "a client or a recording isn't read for");
        for _ in 0..20 { crate::pulse::say("Event 'change' on sink #997"); }
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(READS.load(Ordering::Relaxed), reads + 1, "one read for a burst");
        open.store(false, Ordering::Relaxed);
        eprintln!("reads {reads}, pulse running {}", crate::pulse::running());
        assert!(reads <= 2, "read {reads} times in 4 s");
    }
}
