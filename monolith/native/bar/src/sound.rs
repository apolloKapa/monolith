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
pub struct Dev { pub name: String, pub desc: String, pub vol: f32, pub muted: bool,
    /// its picture, and how it's connected ("" where the server doesn't say)
    pub icon: &'static str, pub kind: &'static str }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Stream { pub index: u32, pub app: String, pub media: String, pub vol: f32, pub muted: bool,
    /// it has it paused
    pub corked: bool,
    /// its icon's name (the app's own, else its program's), for the Media page's Apps tab
    pub icon: String }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Data { pub sinks: Vec<Dev>, pub sink: Option<String>, pub source: Option<Dev>, pub streams: Vec<Stream>,
    /// every microphone, and whether the one in use is being listened to
    pub sources: Vec<Dev>, pub listening: bool,
    /// read with wpctl alone (pactl had nothing to say): the output and the microphone only (#942)
    pub basic: bool }

impl Data {
    pub fn current(&self) -> Option<&Dev> { self.sink.as_ref().and_then(|n| self.sinks.iter().find(|d| &d.name == n)) }
    /// the outputs to pick from are offered: more than one, or any at all while none of them is
    /// the one in use ("Pick one below" was said with the only one there not shown, #943)
    pub fn picks(&self) -> bool { self.sinks.len() > 1 || (self.current().is_none() && !self.sinks.is_empty()) }
}

/// the panel's own state, beside what it reads
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Ui {
    /// how far the outputs' rows are scrolled (logical; shown a whole row at a time)
    pub scroll: f32,
    /// the device a slider's drag is on, by its name as the drag began
    pub dev: Option<String>,
    /// More sound settings was pressed and no mixer could be started
    pub no_mixer: bool,
}

/// the output or microphone a level's drag is on, by name, as the drag begins: every step of the
/// drag is for that one. Sent to "the default", a drag begun on the headphones set the speakers
/// once they became the default under it, the panel still showing the headphones (#941)
pub fn drag_dev(d: &Data, lv: Level) -> Option<String> {
    match lv { Level::Out => d.current().map(|c| c.name.clone()), Level::Mic => d.source.as_ref().map(|s| s.name.clone()), Level::App(_) => None }
}

/// the words that set a level, on the device the drag began on
pub fn level_args(lv: Level, dev: Option<&str>, v: f32) -> Vec<String> {
    let pct = format!("{}%", (v * 100.0).round());
    match lv {
        Level::Out => vec!["set-sink-volume".into(), dev.unwrap_or("@DEFAULT_SINK@").into(), pct],
        Level::Mic => vec!["set-source-volume".into(), dev.unwrap_or("@DEFAULT_SOURCE@").into(), pct],
        Level::App(i) => vec!["set-sink-input-volume".into(), i.to_string(), pct],
    }
}

/// what's being dragged isn't in a new reading any more (the output unplugged, the app gone): the
/// drag ends there
pub fn drag_lost(d: &Data, lv: Level, dev: Option<&str>) -> bool {
    match lv {
        Level::Out => dev.is_some_and(|n| !d.sinks.iter().any(|s| s.name == n)),
        Level::Mic => d.source.is_none(),
        Level::App(i) => !d.streams.iter().any(|s| s.index == i),
    }
}

fn json(args: &[&str]) -> serde_json::Value {
    if !crate::audio::pulse_ok() { return serde_json::Value::Null; }
    Command::new("pactl").env_remove("LC_ALL").env("LC_NUMERIC", "C").arg("-f").arg("json").args(args).output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default()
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
    let dev = |mic: bool| move |v: &serde_json::Value| { let (icon, kind) = looks(v, mic); Dev { name: v["name"].as_str().unwrap_or("").into(), desc: v["description"].as_str().unwrap_or("").into(), vol: vol(v), muted: v["mute"].as_bool() == Some(true), icon, kind } };
    let sinks: Vec<Dev> = json(&["list", "sinks"]).as_array().into_iter().flatten().filter(|v| !v["name"].as_str().is_some_and(crate::eq::ours)).map(dev(false)).collect();
    let src_name = text(&["get-default-source"]);
    let all = json(&["list", "sources"]);
    let source = all.as_array().into_iter().flatten().find(|v| v["name"].as_str() == Some(src_name.as_str()));
    let listening = source.is_some_and(|v| v["state"].as_str() == Some("RUNNING"));
    let source = source.map(dev(true));
    // (an output's own sound can be recorded as well: that's no microphone)
    let sources: Vec<Dev> = all.as_array().into_iter().flatten().filter(|v| v["monitor_source"].as_str().is_none_or(str::is_empty) && v["properties"]["device.class"].as_str() != Some("monitor")).map(dev(true)).collect();
    let streams = json(&["list", "sink-inputs"]).as_array().into_iter().flatten().filter(|v| !v["properties"]["node.name"].as_str().is_some_and(crate::eq::ours)).map(|v| {
        let pr = &v["properties"];
        Stream { index: v["index"].as_u64().unwrap_or(0) as u32, app: pr["application.name"].as_str().unwrap_or("App").into(), media: pr["media.name"].as_str().unwrap_or("").into(), vol: vol(v), muted: v["mute"].as_bool() == Some(true), corked: v["corked"].as_bool() == Some(true),
            icon: ["application.icon_name", "application.id", "application.process.binary", "application.name"].iter().find_map(|k| pr[*k].as_str().filter(|x| !x.is_empty())).unwrap_or("").to_lowercase() }
    }).collect();
    let sink = Some(text(&["get-default-sink"])).filter(|s| !s.is_empty());
    let mut d = Data { sinks, sink, source, streams, sources, listening, basic: false };
    // (pactl not installed, not answering, or not the sound here at all: the output and the
    // microphone as the volume keys have them. The panel said "No output" over a sound that
    // worked, with nothing to set (#942))
    if d.sinks.is_empty() && d.sink.is_none() { d = basic(crate::audio::get(false), crate::audio::get(true), [crate::audio::name(false), crate::audio::name(true)], crate::audio::backend() == crate::audio::Backend::Wp); }
    if let Ok(mut l) = LAST.lock() { *l = Some(d.clone()); }
    d
}

/// the default output's and microphone's names in pactl's words (what `act` is told to set)
const DEFAULTS: [&str; 2] = ["@DEFAULT_SINK@", "@DEFAULT_SOURCE@"];

/// the panel's data from the levels alone (each: how loud, muted), with their names where known:
/// one output, in use, and the microphone. `wp`: PipeWire's, where pactl would show the rest
fn basic(out: Option<(f32, bool)>, mic: Option<(f32, bool)>, names: [Option<String>; 2], wp: bool) -> Data {
    let [out_name, mic_name] = names;
    let dev = |i: usize, level: Option<(f32, bool)>, name: Option<String>, plain: &str| level.map(|(vol, muted)| Dev { name: DEFAULTS[i].into(), desc: name.unwrap_or_else(|| crate::i18n::tr(plain).to_string()), vol, muted, icon: if i == 1 { "mic" } else { "speaker" }, kind: "" });
    let out = dev(0, out, out_name, "Default output");
    Data { sink: out.as_ref().map(|d| d.name.clone()), basic: wp && out.is_some(), sinks: out.into_iter().collect(), source: dev(1, mic, mic_name, "Microphone"), ..Data::default() }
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
                    // (no pactl, as on OpenBSD, or none to answer where the panel was read without
                    // it (#942): the volume words done on the sound here; an app's own level isn't one)
                    if !crate::audio::pulse_ok() || !crate::audio::pactl() || LAST.lock().is_ok_and(|l| l.as_ref().is_some_and(|d| d.basic)) {
                        if let Some(a) = Some(args).filter(|a| !a.first().is_some_and(|v| v.contains("-input-"))).and_then(|a| crate::audio::from_pactl(a)) { crate::audio::act(a); }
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
pub enum Hit { Mute, Level(Level), Icon(Level), Outputs, Device(usize), More,
    /// canal.rs's own: the microphone's button, its list, one of them
    MicMute, Inputs, Source(usize) }

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a device's picture and how it's connected, from what the server says of it
fn looks(v: &serde_json::Value, mic: bool) -> (&'static str, &'static str) {
    let pr = &v["properties"];
    let has = |k: &str| pr[k].as_str().unwrap_or("").to_lowercase();
    let port = v["active_port"].as_str().unwrap_or("").to_lowercase();
    let (bus, form, desc) = (has("device.bus"), has("device.form_factor"), v["description"].as_str().unwrap_or("").to_lowercase());
    let any = |w: &[&str]| w.iter().any(|w| port.contains(w) || form.contains(w) || desc.contains(w));
    let blue = bus == "bluetooth" || has("device.api").starts_with("bluez") || v["name"].as_str().is_some_and(|n| n.starts_with("bluez"));
    let screen = any(&["hdmi", "displayport"]);
    let icon = if mic { if any(&["headset", "headphone", "hands-free"]) { "headphones" } else { "mic" } } else if any(&["headphone", "headset", "hands-free", "earbud"]) { "headphones" } else if screen { "tv" } else { "speaker" };
    (icon, if blue { "Bluetooth" } else if screen { "HDMI" } else if bus == "usb" { "USB" } else if bus == "pci" { "Built-in" } else { "" })
}

fn icon_of(desc: &str) -> &'static str {
    let d = desc.to_lowercase();
    if d.contains("headphone") || d.contains("headset") { "headphones" } else if d.contains("hdmi") || d.contains("displayport") { "tv" } else { "speaker" }
}

/// the panel is never taller than this
const MAX_H: f32 = 900.0;
/// an output's row in the opened list
const ROW: f32 = 50.0;
/// the line under the output that says what pactl would add
const HINT: f32 = 22.0;

/// how many of the outputs' rows show at once: as many as leave room, in a panel at its tallest,
/// for what's under them (the microphone, a word of the apps, More sound settings). The rest are
/// scrolled to. Every one had its row whatever the room, and past some dozen outputs the last
/// rows lay under More sound settings, a click there picking an output (#944)
pub fn rows_fit(d: &Data) -> usize {
    let mut rest = 150.0 + 10.0 + 52.0 + 10.0 + 40.0 + 2.0 * pad();
    if d.basic { rest += HINT; }
    if d.source.is_some() { rest += 10.0 + 100.0; }
    if !d.streams.is_empty() { rest += 10.0 + 18.0 + 22.0; }
    (((MAX_H - rest + 2.0) / ROW).floor().max(1.0)) as usize
}
/// how far the outputs' rows can be scrolled (logical)
pub fn max_scroll(d: &Data) -> f32 { d.sinks.len().saturating_sub(rows_fit(d)) as f32 * ROW }
/// the first row shown, scrolled that far
fn first_row(d: &Data, scroll: f32) -> usize { ((scroll.max(0.0) / ROW).round() as usize).min(d.sinks.len().saturating_sub(rows_fit(d))) }

/// the card's height for these (logical)
pub fn height(d: &Data, expanded: bool) -> u32 {
    let mut h = 150.0;
    if d.basic { h += HINT; }
    if d.picks() { h += 10.0 + 52.0; if expanded { h += d.sinks.len().min(rows_fit(d)) as f32 * ROW - 2.0; } }
    if d.source.is_some() { h += 10.0 + 100.0; }
    if !d.streams.is_empty() { h += 10.0 + 18.0 + d.streams.len() as f32 * 110.0; }
    h += 10.0 + 40.0;
    (h + 2.0 * pad()).min(MAX_H).ceil() as u32
}

pub struct View<'a> { pub data: &'a Data, pub expanded: bool, pub hover: Option<Hit>, pub drag: Option<(Level, f32)>, pub ui: &'a Ui }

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
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(pm) { edged(pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 23.0 * s, s, accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 23.0 * s);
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
    // (and "Pick one below" only with something below to pick, #943)
    p.text_k(pm, if cur.is_none() { if d.sinks.is_empty() { "No sound device found" } else { "Pick one below" } } else if muted { "Muted" } else { "Playing here" }, (bx + 62.0) * s, (by + 34.0) * s, 11.0 * s, sub, 0);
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
    // (read without pactl: what it would add, said once (#942))
    if d.basic {
        let t = if crate::audio::pactl() { "Start pipewire-pulse to switch outputs and set app volumes" } else { "Install pactl to switch outputs and set app volumes" };
        let t = p.fit(t, 11.0 * s, 0, (cw - 12.0) * s);
        p.text_k(pm, &t, (x0 + 6.0) * s, (y + 10.0 + 9.0) * s, 11.0 * s, sub, 0);
        y += HINT;
    }
    // the other outputs
    if d.picks() {
        y += 10.0;
        let hov = v.hover == Some(Hit::Outputs);
        Painter::pill(pm, x0 * s, y * s, cw * s, 52.0 * s, 18.0 * s, if hov || v.expanded { high } else { container });
        glyph(p, pm, "swap_horiz", x0 + 24.0, y + 26.0, 20.0, sub, s);
        p.text_k(pm, &if d.sinks.len() == 1 { "Output  ·  1 device".to_string() } else { format!("Output  ·  {} devices", d.sinks.len()) }, (x0 + 46.0) * s, (y + 26.0) * s, 13.0 * s, text_c, 0);
        glyph(p, pm, if v.expanded { "expand_less" } else { "expand_more" }, x0 + cw - 24.0, y + 26.0, 20.0, sub, s);
        hits.push((x0, y, cw, 52.0, Hit::Outputs));
        y += 52.0;
        if v.expanded {
            // (the rows that fit, from the one scrolled to; more than fit: where they are, at the side (#944))
            let (fit, first) = (rows_fit(d), first_row(d, v.ui.scroll));
            if d.sinks.len() > fit {
                let all = fit as f32 * ROW - 6.0;
                let th = (all * fit as f32 / d.sinks.len() as f32).max(18.0);
                let ty = y + 4.0 + (all - th) * first as f32 / (d.sinks.len() - fit) as f32;
                // (a thin bar, as the Media page's list of outputs has it)
                Painter::pill(pm, (x0 + cw + 3.0) * s, ty * s, 3.0 * s, th * s, 1.5 * s, alpha(text_c, 0.25));
            }
            for (i, dv) in d.sinks.iter().enumerate().skip(first).take(fit) {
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
            // (the line saying how many more only while there are more: the last app had room
            // kept for it as well, and gave its place to "1 more app" in a panel with room for it)
            let foot = if k + 1 < d.streams.len() { foot } else { foot - 22.0 };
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
    // (and nothing else is clicked where it is: whatever reached down there ends at its top, #944)
    hits.retain_mut(|t| { if t.1 + t.3 > y { t.3 = y - t.1; } t.3 > 0.0 });
    {
        if v.hover == Some(Hit::More) { Painter::pill(pm, x0 * s, y * s, cw * s, 40.0 * s, 10.0 * s, container); }
        // (no mixer to open: said here, the panel staying. It closed and nothing came (#945))
        let t = if v.ui.no_mixer { "No mixer app found. Install pavucontrol or pwvucontrol." } else { "More sound settings" };
        // (kept in the panel in a language where it's longer)
        let t = p.fit(t, 11.0 * s, 0, (cw - 18.0 - 8.0 - 16.0) * s);
        let tw = p.width_k(&t, 11.0 * s, 0) / s;
        let cx = x0 + (cw - (18.0 + 8.0 + tw)) / 2.0;
        glyph(p, pm, "tune", cx + 9.0, y + 20.0, 18.0, sub, s);
        p.text_k(pm, &t, (cx + 26.0) * s, (y + 20.0) * s, 11.0 * s, sub, 0);
        hits.push((x0, y, cw, 40.0, Hit::More));
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(n: &str) -> Dev { Dev { name: n.into(), desc: format!("Device {n}"), vol: 0.5, ..Default::default() } }
    /// `n` outputs, the first in use, and a microphone
    /// a device's picture and how it's connected (#93)
    #[test]
    fn a_device_is_told_apart() {
        let v = |name: &str, desc: &str, port: &str, bus: &str| serde_json::json!({ "name": name, "description": desc, "active_port": port, "properties": { "device.bus": bus } });
        assert_eq!(looks(&v("bluez_output.x", "WH-1000XM4", "headphone-output", ""), false), ("headphones", "Bluetooth"));
        assert_eq!(looks(&v("alsa_output.usb", "EVO4", "[Out] Headphones", "usb"), false), ("headphones", "USB"));
        assert_eq!(looks(&v("alsa_output.pci", "Navi 48", "hdmi-output-0", "pci"), false), ("tv", "HDMI"));
        assert_eq!(looks(&v("alsa_output.pci", "Built-in Audio", "analog-output-speaker", "pci"), false), ("speaker", "Built-in"));
        assert_eq!(looks(&v("alsa_input.usb", "Mic", "", "usb"), true), ("mic", "USB"));
        assert_eq!(looks(&serde_json::json!({}), false), ("speaker", ""));
    }

    fn many(n: usize) -> Data { Data { sinks: (0..n).map(|i| dev(&format!("s{i}"))).collect(), sink: Some("s0".into()), source: Some(dev("mic")), ..Default::default() } }
    fn drawn(p: &mut Painter, d: &Data, expanded: bool, ui: &Ui) -> (f32, Vec<(f32, f32, f32, f32, Hit)>) {
        let h = height(d, expanded);
        let mut buf = vec![0u8; (W * h * 4) as usize];
        (h as f32, paint(p, &mut buf, W, h, 1.0, 1.0, &View { data: d, expanded, hover: None, drag: None, ui }))
    }

    /// (#941)
    #[test]
    fn a_drag_stays_on_the_device_it_began_on() {
        let mut d = many(2);
        let on = drag_dev(&d, Level::Out);
        assert_eq!(on.as_deref(), Some("s0"));
        // (the other output becomes the default under the drag: the drag is still the first one's)
        d.sink = Some("s1".into());
        assert_eq!(level_args(Level::Out, on.as_deref(), 0.4), ["set-sink-volume", "s0", "40%"]);
        assert!(!drag_lost(&d, Level::Out, on.as_deref()));
        // (unplugged: the drag ends)
        d.sinks.remove(0);
        assert!(drag_lost(&d, Level::Out, on.as_deref()));
        let mic = drag_dev(&d, Level::Mic);
        assert_eq!(level_args(Level::Mic, mic.as_deref(), 1.0), ["set-source-volume", "mic", "100%"]);
        d.source = None;
        assert!(drag_lost(&d, Level::Mic, mic.as_deref()));
        assert_eq!(drag_dev(&d, Level::App(7)), None);
        assert_eq!(level_args(Level::App(7), None, 0.25), ["set-sink-input-volume", "7", "25%"]);
        assert!(drag_lost(&d, Level::App(7), None));
    }

    /// (#942)
    #[test]
    fn levels_alone_still_make_an_output_and_a_microphone() {
        let d = basic(Some((0.4, false)), Some((0.8, true)), [Some("Built-in Audio".into()), None], true);
        assert_eq!(d.current().map(|c| (c.desc.as_str(), c.vol, c.muted)), Some(("Built-in Audio", 0.4, false)));
        assert!(d.basic && !d.picks() && d.streams.is_empty());
        assert_eq!(d.source.as_ref().map(|m| (m.name.as_str(), m.muted)), Some(("@DEFAULT_SOURCE@", true)));
        // (and its slider's words are ones the sound's own tool is told from)
        let words = level_args(Level::Out, drag_dev(&d, Level::Out).as_deref(), 0.3);
        assert_eq!(crate::audio::from_pactl(&words), Some(crate::audio::Act::Set(false, 0.3)));
        assert!(height(&d, false) > height(&Data { basic: false, ..d.clone() }, false));
        // (no sound at all: no device, and nothing said of pactl; sndio or OSS: nothing either)
        let none = basic(None, None, [None, None], true);
        assert!(none.sinks.is_empty() && none.current().is_none() && none.source.is_none() && !none.basic);
        assert!(!basic(Some((1.0, false)), None, [None, None], false).basic);
    }

    /// (#943)
    #[test]
    fn the_only_output_can_be_picked_when_it_is_not_the_one_in_use() {
        let mut d = many(1);
        assert!(!d.picks());
        let was = height(&d, false);
        d.sink = Some("the one before".into());
        assert!(d.picks() && height(&d, false) > was);
        d.sink = None;
        assert!(d.picks());
        let mut p = Painter::new();
        let (_, hits) = drawn(&mut p, &d, true, &Ui::default());
        assert!(hits.iter().any(|t| t.4 == Hit::Outputs) && hits.iter().any(|t| t.4 == Hit::Device(0)));
        assert!(!hits.iter().any(|t| matches!(t.4, Hit::Mute | Hit::Level(Level::Out))));
        // (none at all: nothing to pick, and no row for it)
        d.sinks.clear();
        assert!(!d.picks());
        assert!(!drawn(&mut p, &d, true, &Ui::default()).1.iter().any(|t| t.4 == Hit::Outputs));
    }

    /// (a look at it: the panel with many outputs scrolled, with no mixer, and read without pactl,
    /// drawn to $SOUND_PNG_DIR)
    #[test]
    #[ignore]
    fn draw_the_sound_panel() {
        let Ok(dir) = std::env::var("SOUND_PNG_DIR") else { return };
        let mut p = Painter::new();
        let mut d = many(14);
        d.streams = vec![Stream { index: 1, app: "Music".into(), media: "A song".into(), vol: 0.6, ..Default::default() }];
        let lone = basic(Some((0.4, false)), Some((0.8, false)), [Some("Built-in Audio Analog Stereo".into()), None], true);
        let unmatched = Data { sink: None, ..many(1) };
        for (name, d, expanded, ui) in [("many", &d, true, Ui { scroll: 150.0, ..Default::default() }), ("no-mixer", &d, false, Ui { no_mixer: true, ..Default::default() }),
            ("basic", &lone, false, Ui::default()), ("unmatched", &unmatched, true, Ui::default())] {
            let s = 2.0;
            let (w, h) = (W * 2, height(d, expanded) * 2);
            let mut buf = vec![0u8; (w * h * 4) as usize];
            paint(&mut p, &mut buf, w, h, s, 1.0, &View { data: d, expanded, hover: None, drag: None, ui: &ui });
            tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(format!("{dir}/sound-{name}.png")).unwrap();
        }
    }

    /// (#944)
    #[test]
    fn a_long_list_of_outputs_never_lies_under_more_sound_settings() {
        let app = |i: u32| Stream { index: i, app: format!("App {i}"), ..Default::default() };
        let mut p = Painter::new();
        for n in [2usize, 9, 14, 40] {
            for apps in [0u32, 3] {
                let mut d = many(n);
                d.streams = (0..apps).map(app).collect();
                let fit = rows_fit(&d).min(n);
                let mut seen = std::collections::BTreeSet::new();
                let mut scroll = 0.0;
                loop {
                    let (h, hits) = drawn(&mut p, &d, true, &Ui { scroll, ..Default::default() });
                    assert!(h <= MAX_H);
                    let more = *hits.iter().find(|t| t.4 == Hit::More).expect("More sound settings is there");
                    assert!(more.1 + more.3 <= h && more.3 == 40.0, "{n} outputs, {apps} apps: its whole button shows");
                    // (a click in its middle is its own: the first box there, as the shell looks)
                    let (cx, cy) = (more.0 + more.2 / 2.0, more.1 + more.3 / 2.0);
                    assert_eq!(hits.iter().find(|t| cx >= t.0 && cx <= t.0 + t.2 && cy >= t.1 && cy <= t.1 + t.3).map(|t| t.4), Some(Hit::More));
                    // (the rows shown are whole and over it)
                    let rows: Vec<&(f32, f32, f32, f32, Hit)> = hits.iter().filter(|t| matches!(t.4, Hit::Device(_))).collect();
                    assert_eq!(rows.len(), fit, "{n} outputs, {apps} apps");
                    for r in &rows { assert!(r.3 == 48.0 && r.1 + r.3 <= more.1, "{n} outputs, {apps} apps: {r:?} over {more:?}"); }
                    seen.extend(rows.iter().filter_map(|t| if let Hit::Device(i) = t.4 { Some(i) } else { None }));
                    if scroll >= max_scroll(&d) { break; }
                    scroll = (scroll + ROW).min(max_scroll(&d));
                }
                // (and every output was reached by scrolling)
                assert_eq!(seen.len(), n, "{n} outputs, {apps} apps");
            }
        }
    }

    /// (beside #944: the last app gave its place to "1 more app" in a panel with room for it)
    #[test]
    fn an_app_with_room_is_shown_not_counted() {
        let mut p = Painter::new();
        for apps in [1u32, 2, 3] {
            let mut d = many(2);
            d.streams = (0..apps).map(|i| Stream { index: i, app: format!("App {i}"), ..Default::default() }).collect();
            let (_, hits) = drawn(&mut p, &d, false, &Ui::default());
            for i in 0..apps { assert!(hits.iter().any(|t| t.4 == Hit::Level(Level::App(i))), "{apps} apps: app {i} is shown"); }
        }
    }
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
