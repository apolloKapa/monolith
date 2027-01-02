//! What's shown over a game: the performance overlay (which numbers, in your order, as MangoHud
//! has them) and the keys on screen (the ones you pick, lit as they're pressed, with how many a
//! second). Their settings, what they count and their pictures; their windows and where the numbers
//! and the keys come from: gamehudwin.rs. Settings → Gaming's editors: hudpage.rs.

use crate::catreal::{Kind, Real};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

use crate::draw::{lerp, Painter};

/// `overlay` or `keys` only while game mode is on (else whenever it's switched on)
pub fn only_playing(v: &Value, what: &str) -> bool { v["gaming"][format!("{what}When")].as_str() == Some("game") }
/// … and whether it's to be on the screen now (`game`: game mode is on)
pub fn shown(v: &Value, what: &str, game: bool) -> bool { v["gaming"][what].as_bool() == Some(true) && (game || !only_playing(v, what)) }

// ── the performance overlay ──

/// everything it can show: its id, its name, its icon in the editor
pub const ITEMS: &[(&str, &str, &str)] = &[
    ("fps", "Frame rate", "speed"), ("frametime", "Frame time", "timer"), ("graph", "Frame time graph", "monitoring"),
    ("cpu", "CPU use", "memory"), ("cputemp", "CPU temperature", "device_thermostat"), ("cpuclock", "CPU clock", "speed"), ("cpupower", "CPU power", "bolt"),
    ("gpu", "GPU use", "developer_board"), ("gputemp", "GPU temperature", "device_thermostat"), ("gpuclock", "GPU clock", "speed"), ("gpupower", "GPU power", "bolt"),
    ("gpufan", "GPU fan", "refresh"), ("vram", "Video memory", "developer_board"), ("ram", "Memory", "memory"), ("swap", "Swap", "swap_vert"),
    ("net", "Network speed", "lan"), ("disk", "Disk speed", "hard_drive"), ("battery", "Battery", "battery_full"), ("time", "Clock", "schedule"),
];
/// as it comes: what it always had, and the frame rate where it can be told
pub fn default_items(fps: bool) -> Vec<String> {
    let l: &[&str] = if fps { &["fps", "frametime", "cpu", "cputemp", "gpu", "gputemp", "gpupower"] } else { &["cpu", "cputemp", "gpu", "gputemp", "gpupower"] };
    l.iter().map(|x| x.to_string()).collect()
}

/// the ones shown, in order (one that isn't known, or twice: left out)
pub fn items(v: &Value) -> Vec<String> {
    let Some(l) = v["gaming"]["hud"]["items"].as_array() else { return default_items(crate::umbriel::bedrock()) };
    let mut out: Vec<String> = Vec::new();
    for x in l.iter().filter_map(|x| x.as_str()) { if ITEMS.iter().any(|i| i.0 == x) && !out.iter().any(|o| o == x) { out.push(x.into()); } }
    out
}

/// what both have: how big, how see-through behind, their colour
#[derive(Clone, PartialEq, Debug)]
pub struct Look { pub size: f32, pub back: f32, pub colour: String }
fn look(g: &Value, back: f64) -> Look {
    Look { size: g["size"].as_f64().unwrap_or(1.0).clamp(0.5, 3.0) as f32, back: g["opacity"].as_f64().unwrap_or(back).clamp(0.0, 1.0) as f32, colour: g["colour"].as_str().unwrap_or("accent").to_string() }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Hud { pub items: Vec<String>, pub line: bool, pub labels: bool, pub look: Look }
impl Hud {
    pub fn of(v: &Value) -> Hud {
        let g = &v["gaming"]["hud"];
        Hud { items: items(v), line: g["layout"].as_str() == Some("line"), labels: g["labels"].as_bool() != Some(false), look: look(g, 0.85) }
    }
    pub fn wants(&self, l: &[&str]) -> bool { self.items.iter().any(|i| l.contains(&i.as_str())) }
}

/// a window's frames: how many a second, the milliseconds of one, the last ones'
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Fps { pub fps: f32, pub ms: f32, pub times: Vec<f32> }

/// the numbers there are now (None: this computer can't tell; the item's left out)
#[derive(Clone, Default, Debug)]
pub struct Now {
    pub fps: Option<Fps>,
    pub cpu: u32, pub cpu_temp: Option<f32>, pub cpu_clock: Option<f32>, pub cpu_watts: Option<f32>,
    pub gpu: Option<u32>, pub gpu_temp: Option<f32>, pub gpu_clock: Option<f32>, pub gpu_watts: Option<f32>, pub gpu_fan: Option<u32>,
    pub vram: Option<(u64, u64)>, pub ram: (u64, u64), pub swap: Option<(u64, u64)>,
    /// bytes a second: down and up; read and written
    pub net: Option<(f64, f64)>, pub disk: Option<(f64, f64)>,
    pub battery: Option<u32>, pub time: String,
}
impl Now {
    /// for the editor's preview: every number there could be
    pub fn sample() -> Now {
        let times = (0..120).map(|i| 6.9 + ((i * 37 % 11) as f32 - 5.0) * 0.12 + if i % 41 == 9 { 6.0 } else { 0.0 }).collect();
        Now { fps: Some(Fps { fps: 144.0, ms: 6.9, times }), cpu: 34, cpu_temp: Some(62.0), cpu_clock: Some(4850.0), cpu_watts: Some(58.0), gpu: Some(97), gpu_temp: Some(64.0), gpu_clock: Some(2780.0),
            gpu_watts: Some(220.0), gpu_fan: Some(1450), vram: Some((7_400_000_000, 16_000_000_000)), ram: (11_800_000_000, 32_000_000_000), swap: Some((200_000_000, 8_000_000_000)),
            net: Some((2_400_000.0, 310_000.0)), disk: Some((48_000_000.0, 1_200_000.0)), battery: Some(83), time: crate::stats::clock() }
    }
}

/// bytes as gigabytes, "7.4"
fn gb(b: u64) -> String { format!("{:.1}", b as f64 / 1_073_741_824.0) }
/// a speed, short
fn rate(b: f64) -> String {
    if b >= 1e9 { format!("{:.1} GB/s", b / 1e9) } else if b >= 1e6 { format!("{:.1} MB/s", b / 1e6) } else { format!("{:.0} kB/s", b / 1e3) }
}

/// one number as written, and the widest it gets: its place stays put as it changes
#[derive(Clone, PartialEq, Debug)]
pub struct Cell { pub text: String, pub room: &'static str, pub main: bool }
/// a line of it: what it's of, its numbers (none: the frame time graph)
#[derive(Clone, PartialEq, Debug)]
pub struct Line { pub label: &'static str, pub cells: Vec<Cell>, pub graph: bool }

/// the lines, in the items' order: the numbers of one thing (the CPU's) on one line, where its first is
pub fn lines(items: &[String], n: &Now) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut put = |label: &'static str, text: Option<String>, room: &'static str, main: bool| {
        let Some(text) = text else { return };
        let c = Cell { text, room, main };
        match out.iter_mut().find(|l| l.label == label && !l.graph) { Some(l) => l.cells.push(c), None => out.push(Line { label, cells: vec![c], graph: false }) }
    };
    let deg = |t: Option<f32>| t.filter(|t| *t > 0.5).map(|t| format!("{t:.0}°C"));
    let mut graph_at = None;
    for (k, it) in items.iter().enumerate() {
        match it.as_str() {
            "fps" => put("FPS", n.fps.as_ref().map(|f| if f.fps > 0.0 { format!("{:.0}", f.fps) } else { "—".into() }), "0000", true),
            "frametime" => put("FPS", n.fps.as_ref().map(|f| if f.ms > 0.0 { format!("{:.1} ms", f.ms) } else { "— ms".into() }), "000.0 ms", false),
            "graph" => if n.fps.is_some() { graph_at = Some(k); },
            "cpu" => put("CPU", Some(format!("{}%", n.cpu)), "100%", true),
            "cputemp" => put("CPU", deg(n.cpu_temp), "100°C", false),
            "cpuclock" => put("CPU", n.cpu_clock.map(|c| format!("{:.2} GHz", c / 1000.0)), "0.00 GHz", false),
            "cpupower" => put("CPU", n.cpu_watts.map(|w| format!("{w:.0} W")), "000 W", false),
            "gpu" => put("GPU", n.gpu.map(|g| format!("{g}%")), "100%", true),
            "gputemp" => put("GPU", deg(n.gpu_temp), "100°C", false),
            "gpuclock" => put("GPU", n.gpu_clock.map(|c| format!("{c:.0} MHz")), "0000 MHz", false),
            "gpupower" => put("GPU", n.gpu_watts.map(|w| format!("{w:.0} W")), "000 W", false),
            "gpufan" => put("GPU", n.gpu_fan.map(|f| format!("{f} rpm")), "0000 rpm", false),
            "vram" => put("VRAM", n.vram.map(|(u, t)| format!("{} / {} GB", gb(u), gb(t))), "00.0 / 00.0 GB", true),
            "ram" => put("RAM", Some(format!("{} / {} GB", gb(n.ram.0), gb(n.ram.1))), "00.0 / 00.0 GB", true),
            "swap" => put("Swap", n.swap.map(|(u, t)| format!("{} / {} GB", gb(u), gb(t))), "00.0 / 00.0 GB", true),
            "net" => put("Net", n.net.map(|(d, u)| format!("↓ {}  ↑ {}", rate(d), rate(u))), "↓ 000.0 MB/s  ↑ 000.0 MB/s", true),
            "disk" => put("Disk", n.disk.map(|(r, w)| format!("R {}  W {}", rate(r), rate(w))), "R 0000.0 MB/s  W 0000.0 MB/s", true),
            "battery" => put("Battery", n.battery.map(|b| format!("{b}%")), "100%", true),
            "time" => put("Time", Some(n.time.clone()), "00:00", true),
            _ => {}
        }
    }
    // (the graph: after the lines of what's before it in the list)
    if let Some(k) = graph_at {
        let before = lines(&items[..k].iter().filter(|i| *i != "graph").cloned().collect::<Vec<_>>(), n).len();
        out.insert(before.min(out.len()), Line { label: "", cells: Vec::new(), graph: true });
    }
    out
}

/// a named or a picked colour, as painted
pub fn ink(p: &Painter, name: &str) -> Color {
    let (r, g, b, _) = crate::cpick::parse(&crate::pages::colour_code(p, name)).unwrap_or((1.0, 1.0, 1.0, 1.0));
    crate::draw::c((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8, 255)
}

const PX: f32 = 13.0;
const LH: f32 = 22.0;
const PAD: f32 = 12.0;
const GRAPH: (f32, f32) = (170.0, 40.0);

struct Laid { w: f32, h: f32, label_w: f32, cols: Vec<f32>, spans: Vec<f32> }
fn lay(p: &mut Painter, h: &Hud, ls: &[Line], k: f32) -> Laid {
    let cell = |p: &mut Painter, c: &Cell| p.width_k(c.room, PX * k, 5).max(p.width_k(&c.text, PX * k, 5));
    let label = |p: &mut Painter, l: &Line| if h.labels && !l.label.is_empty() { p.width_k(l.label, PX * k, 5) + 10.0 * k } else { 0.0 };
    if h.line {
        // side by side
        let spans: Vec<f32> = ls.iter().map(|l| if l.graph { 110.0 * k } else { label(p, l) + l.cells.iter().map(|c| cell(p, c)).sum::<f32>() + (l.cells.len() - 1) as f32 * 10.0 * k }).collect();
        let w = spans.iter().sum::<f32>() + ls.len().saturating_sub(1) as f32 * 22.0 * k + 2.0 * PAD * k;
        return Laid { w, h: 34.0 * k, label_w: 0.0, cols: Vec::new(), spans };
    }
    let label_w = ls.iter().map(|l| label(p, l)).fold(0.0, f32::max);
    // (numbers under each other: a line with one long one (memory) doesn't push the others apart)
    let mut cols: Vec<f32> = Vec::new();
    for l in ls.iter().filter(|l| l.cells.len() > 1) { for (i, c) in l.cells.iter().enumerate() { let w = cell(p, c); if i < cols.len() { cols[i] = cols[i].max(w); } else { cols.push(w); } } }
    let mut w = 0.0f32;
    for l in ls {
        let lw = if l.graph { GRAPH.0 * k } else if l.cells.len() == 1 { label_w + cell(p, &l.cells[0]) } else { label_w + cols[..l.cells.len()].iter().sum::<f32>() + (l.cells.len() - 1) as f32 * 12.0 * k };
        w = w.max(lw);
    }
    let hh = ls.iter().map(|l| if l.graph { GRAPH.1 + 8.0 } else { LH }).sum::<f32>() * k + 2.0 * (PAD - 4.0) * k;
    Laid { w: w + 2.0 * PAD * k, h: hh, label_w, cols, spans: Vec::new() }
}

/// how big it is (logical), for these lines
pub fn hud_size(p: &mut Painter, h: &Hud, ls: &[Line]) -> (u32, u32) {
    let l = lay(p, h, ls, h.look.size);
    ((l.w.ceil() as u32).max(48), (l.h.ceil() as u32).max(28))
}

/// a key's word as it's drawn: only the names of keys are translated (Home was "home folder")
fn cap(l: &str) -> String { if matches!(l, "Home" | "End") { crate::i18n::theirs(l) } else { l.to_string() } }

/// words over a game: with little or nothing behind them, a dark edge keeps them readable on white
fn say(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, px: f32, c: Color, k: u8, bare: bool) {
    if bare {
        let d = (px / 13.0).max(1.0);
        let dark = crate::draw::c(0, 0, 0, 170);
        for (dx, dy) in [(d, d), (-d * 0.6, d * 0.6), (d * 0.6, -d * 0.6)] { p.text_k(pm, t, x + dx, y + dy, px, dark, k); }
    }
    p.text_k(pm, t, x, y, px, c, k);
}

/// the plate behind it, this much there (0 to 1)
pub fn backing(p: &Painter, back: f32) -> Color { p.colors.m("surface_container", (28, 28, 30), back) }

/// it, drawn at (0, 0) of `pm` moved by `at` (all in real pixels; `s` real pixels to a logical one)
pub fn paint_hud(p: &mut Painter, pm: &mut PixmapMut, h: &Hud, ls: &[Line], times: &[f32], at: (f32, f32), s: f32) {
    let k = h.look.size * s;
    let l = lay(p, h, ls, k);
    let bare = h.look.back < 0.45;
    let (ox, oy) = at;
    if h.look.back > 0.005 { Painter::pill(pm, ox, oy, l.w, l.h, 12.0 * k, backing(p, h.look.back)); }
    let (text, accent) = (p.colors.text, ink(p, &h.look.colour));
    let sub = p.colors.m("on_surface_variant", (170, 170, 170), 1.0);
    let side = if bare { text } else { sub };
    let row = |p: &mut Painter, pm: &mut PixmapMut, ln: &Line, x0: f32, y: f32, label_w: f32, cols: &[f32]| {
        let mut x = x0;
        if h.labels && !ln.label.is_empty() { say(p, pm, ln.label, x, y, PX * k, accent, 5, bare); }
        x += label_w;
        for (i, c) in ln.cells.iter().enumerate() {
            say(p, pm, &c.text, x, y, PX * k, if c.main { text } else { side }, if c.main { 5 } else { 0 }, bare);
            x += cols.get(i).copied().unwrap_or(0.0) + if h.line { 10.0 } else { 12.0 } * k;
        }
    };
    if h.line {
        let mut x = ox + PAD * k;
        for (ln, w) in ls.iter().zip(&l.spans) {
            if ln.graph { graph(pm, times, x, oy + 7.0 * k, *w, 20.0 * k, accent, k); }
            else {
                let lw = if h.labels && !ln.label.is_empty() { p.width_k(ln.label, PX * k, 5) + 10.0 * k } else { 0.0 };
                let cols: Vec<f32> = ln.cells.iter().map(|c| p.width_k(c.room, PX * k, 5).max(p.width_k(&c.text, PX * k, 5))).collect();
                row(p, pm, ln, x, oy + l.h / 2.0, lw, &cols);
            }
            x += w + 22.0 * k;
        }
        return;
    }
    let mut y = oy + (PAD - 4.0) * k;
    for ln in ls {
        if ln.graph { graph(pm, times, ox + PAD * k, y + 4.0 * k, l.w - 2.0 * PAD * k, GRAPH.1 * k, accent, k); y += (GRAPH.1 + 8.0) * k; continue; }
        row(p, pm, ln, ox + PAD * k, y + LH * k / 2.0, l.label_w, &l.cols);
        y += LH * k;
    }
}

/// each frame's time as a line: flat is smooth, a peak is a stutter
fn graph(pm: &mut PixmapMut, times: &[f32], x: f32, y: f32, w: f32, h: f32, c: Color, k: f32) {
    let mut base = c; base.set_alpha(0.25);
    Painter::pill_plain(pm, x, y + h - k.max(1.0), w, k.max(1.0), 0.0, base);
    if times.len() < 2 { return; }
    let mean = times.iter().sum::<f32>() / times.len() as f32;
    let top = (mean * 2.5).max(times.iter().copied().fold(0.0, f32::max) * 1.05).max(1.0);
    let mut b = tiny_skia::PathBuilder::new();
    for (i, t) in times.iter().enumerate() {
        let (px, py) = (x + w * i as f32 / (times.len() - 1) as f32, y + h - (t / top).clamp(0.0, 1.0) * (h - 2.0 * k) - k);
        if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
    }
    let Some(path) = b.finish() else { return };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(c);
    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: (1.5 * k).max(1.0), ..Default::default() }, tiny_skia::Transform::identity(), None);
}

// ── the numbers only the overlay asks for, read when they're on it ──

#[derive(Default)]
pub struct Extra { rapl: Option<(u64, Instant)>, net: Option<(u64, u64, Instant)>, disk: Option<(u64, u64, Instant)> }

fn num(p: impl AsRef<std::path::Path>) -> Option<f64> { std::fs::read_to_string(p).ok()?.trim().parse().ok() }

impl Extra {
    pub fn read(&mut self, h: &Hud, st: &crate::stats::Stats, fps: Option<Fps>) -> Now {
        let now = Instant::now();
        let has = |i: &str| h.items.iter().any(|x| x == i);
        let some = |v: f32| (v > 0.0).then_some(v);
        let mut n = Now { fps, cpu: st.cpu, cpu_temp: some(st.temp), gpu: st.gpu_seen.then_some(st.gpu), gpu_temp: some(st.gpu_temp), gpu_clock: some(st.gpu_clock), gpu_watts: some(st.gpu_watts),
            vram: (st.vram_total > 0).then_some((st.vram_used, st.vram_total)), ram: (st.mem_used, st.mem_total), time: crate::stats::clock(), ..Default::default() };
        if has("cpuclock") {
            let l: Vec<f64> = std::fs::read_dir("/sys/devices/system/cpu").into_iter().flatten().flatten().filter_map(|e| num(e.path().join("cpufreq/scaling_cur_freq"))).collect();
            // (the fastest core's: the average of idle ones says little about a game)
            n.cpu_clock = l.into_iter().fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b)))).map(|k| (k / 1000.0) as f32);
        }
        if has("cpupower") {
            let uj = num("/sys/class/powercap/intel-rapl:0/energy_uj").map(|v| v as u64);
            if let (Some(b), Some((a, t))) = (uj, self.rapl) { let secs = t.elapsed().as_secs_f64(); if b > a && secs > 0.05 { n.cpu_watts = Some(((b - a) as f64 / 1e6 / secs) as f32); } }
            self.rapl = uj.map(|v| (v, now));
        }
        if has("gpufan") {
            n.gpu_fan = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter_map(|e| std::fs::read_dir(e.path().join("device/hwmon")).ok()?.flatten().find_map(|m| num(m.path().join("fan1_input")))).map(|f| f as u32).max();
        }
        if has("swap") {
            if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
                let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok());
                if let (Some(t), Some(f)) = (get("SwapTotal:"), get("SwapFree:")) { if t > 0 { n.swap = Some(((t - f.min(t)) * 1024, t * 1024)); } }
            }
        }
        if has("net") {
            if let Ok(s) = std::fs::read_to_string("/proc/net/dev") {
                let (a, b) = net_total(&s);
                if let Some((x, y, t)) = self.net { let d = t.elapsed().as_secs_f64().max(0.05); n.net = Some((a.saturating_sub(x) as f64 / d, b.saturating_sub(y) as f64 / d)); } else { n.net = Some((0.0, 0.0)); }
                self.net = Some((a, b, now));
            }
        }
        if has("disk") {
            if let Ok(s) = std::fs::read_to_string("/proc/diskstats") {
                let (a, b) = disk_total(&s, |d| std::path::Path::new("/sys/block").join(d).exists());
                if let Some((x, y, t)) = self.disk { let d = t.elapsed().as_secs_f64().max(0.05); n.disk = Some((a.saturating_sub(x) as f64 / d, b.saturating_sub(y) as f64 / d)); } else { n.disk = Some((0.0, 0.0)); }
                self.disk = Some((a, b, now));
            }
        }
        if has("battery") {
            n.battery = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|e| e.path())
                .filter(|p| { let r = |f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default(); r("type").trim() == "Battery" && r("scope").trim() != "Device" })
                .find_map(|p| num(p.join("capacity"))).map(|c| c as u32);
        }
        n
    }
}

/// bytes in and out so far, of the cards (not the computer's own loop, nor what goes through a card
/// a second time: bridges, tunnels, containers)
fn net_total(s: &str) -> (u64, u64) {
    let skip = ["lo", "docker", "br-", "veth", "virbr", "tun", "tap", "wg", "bond", "podman"];
    s.lines().filter_map(|l| {
        let (n, r) = l.split_once(':')?;
        if skip.iter().any(|k| n.trim().starts_with(k)) { return None; }
        let f: Vec<u64> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        Some((*f.first()?, *f.get(8)?))
    }).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}
/// bytes read and written so far, of the whole drives (their partitions are in them already, and
/// what's made of them: loops, zram, encrypted ones)
fn disk_total(s: &str, whole: impl Fn(&str) -> bool) -> (u64, u64) {
    s.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let n = *f.get(2)?;
        if ["loop", "ram", "zram", "dm-", "md", "sr"].iter().any(|k| n.starts_with(k)) || !whole(n) { return None; }
        Some((f.get(5)?.parse::<u64>().ok()? * 512, f.get(9)?.parse::<u64>().ok()? * 512))
    }).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

// ── the keys on screen ──

/// a key of it: the kernel's number for it (a mouse button's too), what's written on it, where it is
/// (in keys, from the top left), how wide
#[derive(Clone, PartialEq, Debug)]
pub struct Key { pub code: u32, pub label: String, pub x: f32, pub y: f32, pub w: f32 }

/// the most it shows
pub const MOST: usize = 32;

/// sets to start from: a name, its keys (number, words, place, width)
pub type Preset = (&'static str, &'static str, &'static [(u32, &'static str, f32, f32, f32)]);
pub const PRESETS: &[Preset] = &[
    ("osu", "osu! (Z X)", &[(44, "Z", 0.0, 0.0, 1.0), (45, "X", 1.0, 0.0, 1.0)]),
    ("4k", "4 keys (D F J K)", &[(32, "D", 0.0, 0.0, 1.0), (33, "F", 1.0, 0.0, 1.0), (36, "J", 2.0, 0.0, 1.0), (37, "K", 3.0, 0.0, 1.0)]),
    ("7k", "7 keys (S D F Space J K L)", &[(31, "S", 0.0, 0.0, 1.0), (32, "D", 1.0, 0.0, 1.0), (33, "F", 2.0, 0.0, 1.0), (57, "Space", 3.0, 0.0, 1.5), (36, "J", 4.5, 0.0, 1.0), (37, "K", 5.5, 0.0, 1.0), (38, "L", 6.5, 0.0, 1.0)]),
    ("letters", "The letters", &[(16, "Q", 0.0, 0.0, 1.0), (17, "W", 1.0, 0.0, 1.0), (18, "E", 2.0, 0.0, 1.0), (19, "R", 3.0, 0.0, 1.0), (20, "T", 4.0, 0.0, 1.0), (21, "Y", 5.0, 0.0, 1.0), (22, "U", 6.0, 0.0, 1.0), (23, "I", 7.0, 0.0, 1.0), (24, "O", 8.0, 0.0, 1.0), (25, "P", 9.0, 0.0, 1.0), (30, "A", 0.5, 1.0, 1.0), (31, "S", 1.5, 1.0, 1.0), (32, "D", 2.5, 1.0, 1.0), (33, "F", 3.5, 1.0, 1.0), (34, "G", 4.5, 1.0, 1.0), (35, "H", 5.5, 1.0, 1.0), (36, "J", 6.5, 1.0, 1.0), (37, "K", 7.5, 1.0, 1.0), (38, "L", 8.5, 1.0, 1.0), (44, "Z", 1.0, 2.0, 1.0), (45, "X", 2.0, 2.0, 1.0), (46, "C", 3.0, 2.0, 1.0), (47, "V", 4.0, 2.0, 1.0), (48, "B", 5.0, 2.0, 1.0), (49, "N", 6.0, 2.0, 1.0), (50, "M", 7.0, 2.0, 1.0), (57, "Space", 2.5, 3.0, 5.0)]),
    ("wasd", "WASD and the mouse", &[(17, "W", 1.0, 0.0, 1.0), (30, "A", 0.0, 1.0, 1.0), (31, "S", 1.0, 1.0, 1.0), (32, "D", 2.0, 1.0, 1.0), (57, "Space", 0.0, 2.0, 3.0), (272, "LMB", 3.5, 0.0, 1.0), (273, "RMB", 4.5, 0.0, 1.0)]),
];
pub fn preset(id: &str) -> Vec<Key> { PRESETS.iter().find(|p| p.0 == id).map(|p| p.2.iter().map(|k| Key { code: k.0, label: k.1.into(), x: k.2, y: k.3, w: k.4 }).collect()).unwrap_or_default() }

pub fn mouse_name(code: u32) -> Option<&'static str> { Some(match code { 272 => "LMB", 273 => "RMB", 274 => "MMB", 275 => "M4", 276 => "M5",
    277..=287 => ["M6", "M7", "M8", "M9", "M10", "M11", "M12", "M13", "M14", "M15", "M16"][code as usize - 277], _ => return None }) }

/// the keys as set (never set: four, to start with)
pub fn keys(v: &Value) -> Vec<Key> {
    let Some(m) = v["gaming"]["pad"]["keys"].as_object() else { return preset("4k") };
    let mut l: Vec<Key> = m.iter().filter_map(|(k, v)| {
        let code = k.strip_prefix('k')?.parse().ok()?;
        let f = |n: &str, d: f64, lo: f64, hi: f64| v[n].as_f64().unwrap_or(d).clamp(lo, hi) as f32;
        v.is_object().then(|| Key { code, label: v["l"].as_str().unwrap_or("?").chars().take(12).collect(), x: f("x", 0.0, 0.0, 30.0), y: f("y", 0.0, 0.0, 12.0), w: f("w", 1.0, 1.0, 8.0) })
    }).collect();
    l.sort_by(|a, b| (a.y, a.x, a.code).partial_cmp(&(b.y, b.x, b.code)).unwrap_or(std::cmp::Ordering::Equal));
    l.truncate(MOST);
    l
}
/// as they're kept
pub fn keys_value(l: &[Key]) -> Value {
    Value::Object(l.iter().map(|k| (format!("k{}", k.code), serde_json::json!({ "l": k.label, "x": k.x, "y": k.y, "w": k.w }))).collect())
}
/// one more, after the last one of the first row (there already: as it was)
pub fn with_key(mut l: Vec<Key>, code: u32, label: &str) -> Vec<Key> {
    if l.iter().any(|k| k.code == code) || l.len() >= MOST { return l; }
    let y = l.iter().map(|k| k.y).fold(f32::MAX, f32::min).min(12.0);
    let y = if l.is_empty() { 0.0 } else { y };
    let x = l.iter().filter(|k| (k.y - y).abs() < 1.0).map(|k| k.x + k.w).fold(0.0, f32::max);
    // (no room left beside them: a row of its own under all)
    let (x, y) = if x > 29.0 { (0.0, (l.iter().map(|k| k.y).fold(0.0, f32::max) + 1.0).min(12.0)) } else { (x, y) };
    l.push(Key { code, label: label.chars().take(12).collect(), x, y, w: if label.chars().count() > 5 { 1.5 } else { 1.0 } });
    l
}
/// one of them another key, in its place and as wide. That key is there already: the two change places
pub fn rebind(mut l: Vec<Key>, from: u32, code: u32, label: &str) -> Vec<Key> {
    if from == code { return l; }
    let Some(i) = l.iter().position(|k| k.code == from) else { return l };
    let (was, words) = (l[i].code, l[i].label.clone());
    if let Some(o) = l.iter_mut().find(|k| k.code == code) { o.code = was; o.label = words; }
    l[i].code = code;
    l[i].label = label.chars().take(12).collect();
    l
}
/// moved so the first is at the top left
pub fn tidied(mut l: Vec<Key>) -> Vec<Key> {
    let (x, y) = l.iter().fold((f32::MAX, f32::MAX), |a, k| (a.0.min(k.x), a.1.min(k.y)));
    for k in &mut l { k.x -= x; k.y -= y; }
    l
}

/// the numbers under them
pub const NUMBERS: &[(&str, &str)] = &[("kps", "KPS"), ("max", "Most KPS"), ("avg", "Average KPS"), ("total", "Presses"), ("bpm", "BPM")];

/// the marks that rise from a key: how fast (pixels a second), how high they go and how wide they
/// are (of the key's), all at size 1, their colour ("keys": the keys' own), how strong, whether they
/// fade on the way up, and round ends
#[derive(Clone, PartialEq, Debug)]
pub struct Trail { pub speed: f32, pub high: f32, pub wide: f32, pub colour: String, pub strong: f32, pub fades: bool, pub round: bool }
impl Trail {
    fn of(g: &Value) -> Trail {
        let n = |k: &str, d: f32, lo: f32, hi: f32| g[k].as_f64().map_or(d, |x| x as f32).clamp(lo, hi);
        Trail { speed: n("trailSpeed", 125.0, 25.0, 2000.0), high: n("trailHeight", 150.0, 40.0, 800.0), wide: n("trailWidth", 0.76, 0.05, 1.0), colour: g["trailColour"].as_str().unwrap_or("keys").to_string(),
            strong: n("trailStrong", 0.75, 0.05, 1.0), fades: g["trailFades"].as_bool() != Some(false), round: g["trailRound"].as_bool() == Some(true) }
    }
    /// how long a mark is on its way up
    pub fn takes(&self) -> Duration { Duration::from_secs_f32(self.high / self.speed) }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pad { pub keys: Vec<Key>, pub numbers: Vec<String>, pub under: String, pub trail: Option<Trail>, pub fades: bool, pub look: Look,
    /// the bongo cat behind them (None: not there): Monolith's own, by its fur
    pub cat: Option<String>,
    /// the real one, over them; the keys picked, from left to right (what it has 4 or 7 of are those).
    /// Only the cat: `keys` is empty then
    pub real: Option<Kind>, pub mine: Vec<u32> }
impl Pad {
    pub fn of(v: &Value) -> Pad {
        let g = &v["gaming"]["pad"];
        let numbers = match g["numbers"].as_array() { Some(l) => NUMBERS.iter().map(|n| n.0).filter(|n| l.iter().any(|x| x.as_str() == Some(n))).map(String::from).collect(), None => ["kps", "max", "total"].iter().map(|x| x.to_string()).collect() };
        let on = g["cat"].as_bool() == Some(true);
        let real = Kind::of(g["catKind"].as_str().unwrap_or(crate::cat::PAD_KIND)).filter(|_| on);
        let mut keys = keys(v);
        let mut l: Vec<&Key> = keys.iter().collect();
        l.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap_or(std::cmp::Ordering::Equal));
        let mine = l.iter().map(|k| k.code).collect();
        if real.is_some() && g["catOnly"].as_bool() == Some(true) { keys.clear(); }
        Pad { keys, numbers, under: g["under"].as_str().unwrap_or("count").to_string(), trail: (g["trail"].as_bool() == Some(true)).then(|| Trail::of(g)), fades: g["fade"].as_bool() != Some(false), look: look(g, 0.85),
            cat: (on && real.is_none()).then(|| g["catFur"].as_str().unwrap_or("white").to_string()), real, mine }
    }
    /// every key it's to be told of
    pub fn codes(&self) -> Vec<u32> {
        let mut l: Vec<u32> = if self.real.is_some() || !self.keys.is_empty() { self.mine.clone() } else { Vec::new() };
        if let Some(k) = self.real { for c in crate::catreal::codes(k, &self.mine) { if !l.contains(&c) { l.push(c); } } }
        l
    }
    /// a key down or up: counted if it's one of the keys picked, and the cat's either way. false: nothing new
    pub fn hear(&self, c: &mut Counts, code: u32, down: bool, now: Instant) -> bool {
        let mut new = false;
        if let Some(k) = self.real { c.real.key(k, &self.mine, code, down, now); new = true; }
        if self.mine.contains(&code) { new |= c.key(code, down, now); }
        new
    }
}

/// one key's own: pressed how often, held now, since when it's as it is, its presses of the last
/// second, and the marks it leaves going up (from, to)
#[derive(Clone, Default, Debug)]
pub struct One { pub count: u64, pub down: bool, since: Option<Instant>, last: VecDeque<Instant>, trail: VecDeque<(Instant, Option<Instant>)> }

const FADE: f32 = 0.12;
const SECOND: Duration = Duration::from_secs(1);

/// what's been counted since the start (or Reset)
#[derive(Clone, Default, Debug)]
pub struct Counts { last: VecDeque<Instant>, pub max: usize, pub total: u64, played: Duration, before: Option<Instant>, pub ones: HashMap<u32, One>,
    /// a key goes dark the moment it's let go (Keys fade out when you let go: off)
    pub sharp: bool,
    /// the cat behind the keys, and what was pressed since it was last drawn (which paw goes where is
    /// told by where the keys are)
    cat: crate::cat::Cat, pub real: Real, taps: VecDeque<(u32, bool, Instant)>, born: Option<Instant>, dozed: bool }
impl Counts {
    /// a key down or up. False: nothing new (a second keyboard's, a repeat)
    pub fn key(&mut self, code: u32, down: bool, now: Instant) -> bool {
        let o = self.ones.entry(code).or_default();
        if o.down == down { return false; }
        o.down = down;
        o.since = Some(now);
        self.taps.push_back((code, down, now));
        while self.taps.len() > 64 { self.taps.pop_front(); }
        if !down { if let Some(t) = o.trail.back_mut() { t.1 = Some(now); } return true; }
        o.count += 1;
        o.last.push_back(now);
        o.trail.push_back((now, None));
        while o.trail.len() > 256 { o.trail.pop_front(); }
        self.total += 1;
        // (the average: over the time played, a pause over two seconds isn't)
        if let Some(b) = self.before { let d = now.duration_since(b); if d < 2 * SECOND { self.played += d; } }
        self.before = Some(now);
        self.last.push_back(now);
        self.max = self.max.max(self.kps(now));
        true
    }
    /// presses in the last second
    pub fn kps(&mut self, now: Instant) -> usize {
        while self.last.front().is_some_and(|t| now.duration_since(*t) >= SECOND) { self.last.pop_front(); }
        self.last.len()
    }
    pub fn key_kps(&mut self, code: u32, now: Instant) -> usize {
        let Some(o) = self.ones.get_mut(&code) else { return 0 };
        while o.last.front().is_some_and(|t| now.duration_since(*t) >= SECOND) { o.last.pop_front(); }
        o.last.len()
    }
    pub fn average(&self) -> f32 { if self.played.as_secs_f32() < 0.2 { 0.0 } else { (self.total.saturating_sub(1)) as f32 / self.played.as_secs_f32() } }
    /// everything let go (the lock screen came, the reader stopped): no key stays lit
    pub fn let_go(&mut self, now: Instant) { self.real.release(None, now); let l: Vec<u32> = self.ones.iter().filter(|o| o.1.down).map(|o| *o.0).collect(); for c in l { self.key(c, false, now); } }
    /// how lit a key is, 0 to 1
    fn lit(&self, code: u32, now: Instant) -> f32 {
        match self.ones.get(&code) { None => 0.0, Some(o) if o.down => 1.0, _ if self.sharp => 0.0, Some(o) => o.since.map_or(0.0, |t| (1.0 - now.duration_since(t).as_secs_f32() / FADE).max(0.0)) }
    }
    /// something on it moves by itself now: a key fading, marks going up (`trail`: how long one is on its way)
    pub fn moving(&mut self, trail: Option<Duration>, now: Instant) -> bool {
        let mut any = false;
        for o in self.ones.values_mut() {
            while o.trail.front().is_some_and(|t| t.1.is_some_and(|e| now.duration_since(e) > trail.unwrap_or(Duration::from_millis(1200)))) { o.trail.pop_front(); }
            any |= !self.sharp && !o.down && o.since.is_some_and(|t| now.duration_since(t).as_secs_f32() < FADE) || trail.is_some() && !o.trail.is_empty();
        }
        any || self.cat.moving(now)
    }
    /// some presses are under a second old: the numbers go down by themselves
    pub fn counting(&mut self, now: Instant) -> bool { self.kps(now) > 0 }
}

/// a key's side, the space between them
const KEY: f32 = 52.0;
const GAP: f32 = 6.0;
const NUM_H: f32 = 46.0;

fn number(id: &str, c: &mut Counts, now: Instant) -> (String, &'static str) {
    match id {
        "kps" => (c.kps(now).to_string(), "KPS"), "max" => (c.max.to_string(), "MAX"), "avg" => (format!("{:.1}", c.average()), "AVG"),
        "bpm" => ((c.kps(now) * 15).to_string(), "BPM"), _ => (c.total.to_string(), "TOTAL"),
    }
}

/// how wide the keys are together, at size 1
fn keys_wide(d: &Pad) -> f32 { d.keys.iter().map(|k| (k.x + k.w) * (KEY + GAP) - GAP).fold(0.0, f32::max) }

/// the keys' own box, the numbers' under it, the whole, all in logical pixels at size 1
fn pad_boxes(d: &Pad) -> (f32, f32, f32, f32, f32) {
    let (gw, gh) = d.keys.iter().fold((0.0f32, 0.0f32), |a, k| (a.0.max((k.x + k.w) * (KEY + GAP) - GAP), a.1.max((k.y + 1.0) * (KEY + GAP) - GAP)));
    let nw = d.numbers.len() as f32 * 66.0 + d.numbers.len().saturating_sub(1) as f32 * GAP;
    let top = d.trail.as_ref().filter(|_| gh > 0.0).map_or(0.0, |t| t.high + GAP).max(if d.cat.is_some() && gh > 0.0 { cat_h(gw) * CAT_UP } else { 0.0 })
        // (the real one: right over the keys too, the marks go up behind it)
        .max(d.real.map_or(0.0, |_| real_w(d) * crate::catreal::TALL + if gh > 0.0 || nw > 0.0 { GAP } else { 0.0 }));
    // (the cat beside a single key: as wide as it is)
    let gw = gw.max(if d.cat.is_some() && gh > 0.0 { cat_h(gw) * crate::cat::WIDE } else { 0.0 }).max(d.real.map_or(0.0, |_| real_w(d)));
    let nh = if d.numbers.is_empty() { 0.0 } else { NUM_H + if gh > 0.0 { GAP } else { 0.0 } };
    (gw, gh, top, gw.max(nw).max(KEY), (top + gh + nh).max(KEY))
}
/// how wide the real cat is over them
fn real_w(d: &Pad) -> f32 { if d.keys.is_empty() { 300.0 } else { keys_wide(d).clamp(200.0, 400.0) } }
/// how tall the cat is behind keys this wide together, and the room over the keys it takes (of that:
/// its ears, its paws up)
fn cat_h(gw: f32) -> f32 { (gw * 0.34).clamp(76.0, 132.0) }
const CAT_UP: f32 = 1.04;
/// the cat's foot (its middle), at size 1: behind the top row's upper edge
fn cat_at(d: &Pad) -> ([f32; 2], f32) { let (_, _, top, w, _) = pad_boxes(d); ([2.0 + w / 2.0, 2.0 + top + 3.0], cat_h(keys_wide(d))) }

pub fn pad_size(d: &Pad) -> (u32, u32) { let (.., w, h) = pad_boxes(d); (((w + 4.0) * d.look.size).ceil() as u32, ((h + 4.0) * d.look.size).ceil() as u32) }

/// where each key is (logical, from the picture's top left)
pub fn pad_keys(d: &Pad) -> Vec<[f32; 4]> {
    let (_, _, top, w, _) = pad_boxes(d);
    let k = d.look.size;
    let x0 = 2.0 + (w - keys_wide(d)) / 2.0;
    d.keys.iter().map(|q| [(x0 + q.x * (KEY + GAP)) * k, (2.0 + top + q.y * (KEY + GAP)) * k, (q.w * (KEY + GAP) - GAP) * k, KEY * k]).collect()
}

/// one mark of the trail, its head `head` and its end `end` above `base` (`high`: where it's gone)
fn mark(pm: &mut PixmapMut, l: &Trail, [x, base, w, high]: [f32; 4], head: f32, end: f32, col: Color) {
    let (up, down) = (head.min(high), end.max(0.0));
    if up - down < 0.5 { return; }
    let (y0, y1) = (base - up, base - down);
    // (round at an end that's there to be seen: square where it leaves the key, and where it's cut off at the top)
    let r = if l.round { (w / 2.0).min((y1 - y0) / 2.0) } else { 0.0 };
    let (a, b) = ((r - (head - high).max(0.0)).max(0.0), r.min(down));
    let mut pb = tiny_skia::PathBuilder::new();
    // (a quarter of a circle's own share)
    const Q: f32 = 0.5523;
    pb.move_to(x, y0 + a);
    pb.cubic_to(x, y0 + a - a * Q, x + r - r * Q, y0, x + r, y0);
    pb.line_to(x + w - r, y0);
    pb.cubic_to(x + w - r + r * Q, y0, x + w, y0 + a - a * Q, x + w, y0 + a);
    pb.line_to(x + w, y1 - b);
    pb.cubic_to(x + w, y1 - b + b * Q, x + w - r + r * Q, y1, x + w - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - r * Q, y1, x, y1 - b + b * Q, x, y1 - b);
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let with = |a: f32| { let mut c = col; c.set_alpha(a); c };
    paint.shader = tiny_skia::Shader::SolidColor(with(l.strong));
    if l.fades {
        let stops = vec![tiny_skia::GradientStop::new(0.0, with(l.strong)), tiny_skia::GradientStop::new(1.0, with(0.0))];
        if let Some(g) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, base), tiny_skia::Point::from_xy(0.0, base - high), stops, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) { paint.shader = g; }
    }
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}

impl Counts {
    /// the cat fell asleep since it was last drawn
    pub fn cat_nods(&self, now: Instant) -> bool { let b = self.born.unwrap_or(now); !self.dozed && self.cat.asleep(b, now) }
}
/// the cat behind the keys as it is now, all at size 1
struct CatNow { foot: [f32; 2], h: f32, coat: crate::cat::Coat, face: crate::cat::Face, paws: [[f32; 2]; 2], lean: f32 }
fn cat_now(p: &Painter, d: &Pad, c: &mut Counts, now: Instant) -> Option<CatNow> {
    let Some(fur) = d.cat.as_ref().filter(|_| !d.keys.is_empty()) else {
        // (its cat switched off part way through a move: at rest from here on, or the keys were
        // drawn again for ever)
        c.taps.clear();
        c.cat = Default::default();
        return None;
    };
    let (foot, h) = cat_at(d);
    let home = crate::cat::HOME.map(|q| [foot[0] + q[0] * h, foot[1] + q[1] * h]);
    let boxes = Pad { look: Look { size: 1.0, ..d.look.clone() }, ..d.clone() };
    let boxes = pad_keys(&boxes);
    for (code, down, at) in std::mem::take(&mut c.taps) {
        if !down { c.cat.release(Some(code), at); continue; }
        let Some(b) = d.keys.iter().position(|q| q.code == code).map(|i| boxes[i]) else { continue };
        // (on the key's upper edge: what's written on it can still be read. A wide one is hit where
        // it's nearest to the paw)
        let side = (b[0] + b[2] / 2.0 > foot[0] + 0.5) as usize;
        // (one key wide: both ends are the same place, and rounding put the second before the first. The
        // shell went down at the first press)
        let lo = b[0] + b[2].min(KEY) / 2.0;
        let hi = (b[0] + b[2] - b[2].min(KEY) / 2.0).max(lo);
        let to = |i: usize| [home[i][0].clamp(lo, hi), b[1] + 1.0];
        c.cat.press(code, Some(side), to, home, at);
    }
    let paws = c.cat.paws(home, now);
    // (keys out of its reach: it moves over to them, no further than the picture goes, and the paw
    // that rests comes along)
    let room = (pad_boxes(d).3 / 2.0 - h * crate::cat::WIDE / 2.0).max(0.0);
    let far = c.cat.slide((((paws[0][0] - home[0][0]) + (paws[1][0] - home[1][0])) * 0.45).clamp(-room, room), now);
    let reach = c.cat.reach(now);
    let paws = [0, 1].map(|i| [paws[i][0] + far * (1.0 - reach[i]), paws[i][1]]);
    let foot = [foot[0] + far, foot[1]];
    let lean = (far / h * 0.6).clamp(-1.0, 1.0);
    let born = *c.born.get_or_insert(now);
    c.dozed = c.cat.asleep(born, now);
    Some(CatNow { foot, h, coat: crate::cat::Coat::of(p, fur), face: c.cat.face(true, born, now), paws, lean })
}

/// it, drawn from `at` (real pixels)
pub fn paint_pad(p: &mut Painter, pm: &mut PixmapMut, d: &Pad, c: &mut Counts, now: Instant, at: (f32, f32), s: f32) {
    c.sharp = !d.fades;
    let k = d.look.size * s;
    let (_, gh, top, w, _) = pad_boxes(d);
    let bare = d.look.back < 0.45;
    let (text, accent) = (p.colors.text, ink(p, &d.look.colour));
    let sub = if bare { text } else { p.colors.m("on_surface_variant", (170, 170, 170), 1.0) };
    let back = backing(p, d.look.back);
    // (words on a lit key: whichever of black and white stands out)
    let on = { let l = 0.114 * accent.red() + 0.587 * accent.green() + 0.299 * accent.blue(); if l > 0.55 { crate::draw::c(0, 0, 0, 255) } else { crate::draw::c(255, 255, 255, 255) } };
    // (all of them first: they go up behind the cat, not over its face)
    if d.trail.is_some() { for (q, b) in d.keys.iter().zip(pad_keys(d)) {
        let (x, bw) = (at.0 + b[0] * s, b[2] * s);
        // the marks: up from the key while it's held, on their way after
        if let Some(l) = &d.trail {
            let (base, high) = (at.1 + (2.0 + top - GAP) * k, l.high * k);
            let col = if l.colour == "keys" { accent } else { ink(p, &l.colour) };
            for (from, to) in c.ones.get(&q.code).map(|o| o.trail.clone()).unwrap_or_default() {
                let went = |t: Instant| now.duration_since(t).as_secs_f32() * l.speed * k;
                mark(pm, l, [x + bw * (1.0 - l.wide) / 2.0, base, bw * l.wide, high], went(from), to.map_or(0.0, went), col);
            }
        }
    } }
    if let Some(kind) = d.real { crate::catreal::draw(pm, kind, &mut c.real, (at.0 + (2.0 + (w - real_w(d)) / 2.0) * k, at.1 + (2.0 + top - real_w(d) * crate::catreal::TALL - if gh > 0.0 || !d.numbers.is_empty() { GAP } else { 0.0 }) * k), real_w(d) * k, now, false); }
    // (the cat, behind the keys; its paws over them, after)
    let cat = cat_now(p, d, c, now);
    if let Some(q) = &cat { crate::cat::body(pm, (at.0 + q.foot[0] * k, at.1 + q.foot[1] * k), q.h * k, &q.coat, q.face, q.lean); if q.face == crate::cat::Face::Asleep { crate::cat::zs(p, pm, (at.0 + q.foot[0] * k, at.1 + q.foot[1] * k), q.h * k, text); } }
    for (q, b) in d.keys.iter().zip(pad_keys(d)) {
        let [x, y, bw, bh] = [at.0 + b[0] * s, at.1 + b[1] * s, b[2] * s, b[3] * s];
        let lit = c.lit(q.code, now);
        let fill = if lit > 0.001 { let mut a = accent; a.set_alpha(back.alpha().max(0.9)); lerp(back, a, lit) } else { back };
        let mut edge = accent; edge.set_alpha(0.35 + 0.65 * lit);
        // (pressed: it gives a little)
        let g = 1.5 * k * lit;
        Painter::outlined_plain(pm, x + g, y + g, bw - 2.0 * g, bh - 2.0 * g, 10.0 * k, fill, (1.5 * k).max(1.0), edge);
        let col = lerp(text, on, lit);
        let small = match d.under.as_str() { "count" => c.ones.get(&q.code).map_or(0, |o| o.count).to_string(), "kps" => c.key_kps(q.code, now).to_string(), _ => String::new() };
        let mut px = 17.0 * k;
        let tw = p.width_k(&cap(&q.label), px, 5);
        if tw > bw - 10.0 * k { px *= (bw - 10.0 * k) / tw; }
        let tw = p.width_k(&cap(&q.label), px, 5);
        let mid = y + bh * if small.is_empty() { 0.5 } else { 0.38 };
        say(p, pm, &cap(&q.label), x + (bw - tw) / 2.0, mid, px, col, 5, bare && lit < 0.5);
        if !small.is_empty() {
            let mut px = 11.0 * k;
            let tw = p.width_k(&small, px, 0);
            if tw > bw - 8.0 * k { px *= (bw - 8.0 * k) / tw; }
            let tw = p.width_k(&small, px, 0);
            say(p, pm, &small, x + (bw - tw) / 2.0, y + bh * 0.76, px, lerp(sub, on, lit), 0, bare && lit < 0.5);
        }
    }
    if let Some(q) = &cat { for (i, a) in q.paws.iter().enumerate() { crate::cat::arm(pm, (at.0 + q.foot[0] * k, at.1 + q.foot[1] * k), q.h * k, &q.coat, i, [at.0 + a[0] * k, at.1 + a[1] * k], k); } }
    let n = d.numbers.len() as f32;
    if n == 0.0 { return; }
    let y = at.1 + (2.0 + top + if gh > 0.0 { gh + GAP } else { 0.0 }) * k;
    let each = (w - (n - 1.0) * GAP) / n;
    for (i, id) in d.numbers.iter().enumerate() {
        let (t, name) = number(id, c, now);
        let x = at.0 + (2.0 + i as f32 * (each + GAP)) * k;
        if d.look.back > 0.005 { Painter::pill(pm, x, y, each * k, NUM_H * k, 10.0 * k, back); }
        let mut px = 17.0 * k;
        let tw = p.width_k(&t, px, 5);
        if tw > (each - 8.0) * k { px *= (each - 8.0) * k / tw; }
        let tw = p.width_k(&t, px, 5);
        say(p, pm, &t, x + (each * k - tw) / 2.0, y + 17.0 * k, px, text, 5, bare);
        let tw = p.width_k(name, 9.0 * k, 5);
        say(p, pm, name, x + (each * k - tw) / 2.0, y + 35.0 * k, 9.0 * k, accent, 5, bare);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (#112: switched on for game mode it waits for it; who had it on always keeps it)
    #[test]
    fn only_while_playing() {
        let v = |on: bool, when: &str| serde_json::json!({ "gaming": { "overlay": on, "overlayWhen": when } });
        assert!(!shown(&v(true, "game"), "overlay", false));
        assert!(shown(&v(true, "game"), "overlay", true));
        assert!(shown(&v(true, "always"), "overlay", false));
        assert!(shown(&serde_json::json!({ "gaming": { "overlay": true } }), "overlay", false));
        assert!(!shown(&v(false, "always"), "overlay", true) && !shown(&v(false, "game"), "overlay", true));
    }
    fn at(t0: Instant, ms: u64) -> Instant { t0 + Duration::from_millis(ms) }

    #[test]
    fn keys_are_counted_a_second_at_a_time() {
        let (mut c, t0) = (Counts::default(), Instant::now());
        for i in 0..10u64 { assert!(c.key(32, true, at(t0, i * 100))); assert!(c.key(32, false, at(t0, i * 100 + 40))); }
        assert_eq!((c.kps(at(t0, 940)), c.total, c.max), (10, 10, 10));
        // (held: the repeats and a second keyboard's don't count)
        c.key(33, true, at(t0, 950));
        assert!(!c.key(33, true, at(t0, 960)));
        assert_eq!((c.total, c.max), (11, 11));
        // (a second later: none, but the most stays)
        assert_eq!((c.kps(at(t0, 2100)), c.max), (0, 11));
        assert!((c.average() - 10.0).abs() < 0.8, "{}", c.average());
        // (a long pause isn't time played)
        c.key(32, true, at(t0, 60_000));
        assert!(c.average() > 9.0, "{}", c.average());
        assert_eq!(c.ones[&32].count, 11);
        c.let_go(at(t0, 60_010));
        assert!(!c.ones[&32].down && !c.ones[&33].down);
        assert!(c.moving(None, at(t0, 60_050)));
        assert!(!c.moving(None, at(t0, 60_500)));
        assert!(c.moving(Some(Duration::from_millis(1200)), at(t0, 60_500)));
        assert!(!c.moving(Some(Duration::from_millis(1200)), at(t0, 63_000)));
    }

    /// Keys fade out when you let go, off: dark at once, and nothing left to draw for it
    #[test]
    fn a_key_let_go_fades_or_goes_dark_at_once() {
        assert!(Pad::of(&serde_json::json!({})).fades && !Pad::of(&serde_json::json!({ "gaming": { "pad": { "fade": false } } })).fades);
        for sharp in [false, true] {
            let (mut c, t0) = (Counts { sharp, ..Default::default() }, Instant::now());
            c.key(32, true, t0);
            assert_eq!(c.lit(32, at(t0, 5)), 1.0);
            c.key(32, false, at(t0, 50));
            let l = c.lit(32, at(t0, 60));
            assert!(if sharp { l == 0.0 } else { l > 0.8 && l < 1.0 }, "{l}");
            assert_eq!(c.moving(None, at(t0, 60)), !sharp);
            assert_eq!(c.lit(32, at(t0, 400)), 0.0);
        }
    }

    #[test]
    fn one_things_numbers_share_a_line_in_your_order() {
        let n = Now::sample();
        let l = |x: &[&str]| lines(&x.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &n);
        let got = l(&["gpu", "fps", "cputemp", "gpuclock", "graph", "cpu"]);
        assert_eq!(got.iter().map(|x| (x.label, x.cells.len(), x.graph)).collect::<Vec<_>>(), [("GPU", 2, false), ("FPS", 1, false), ("CPU", 2, false), ("", 0, true)]);
        // (what can't be told is left out, not shown as nothing)
        let bare = Now { ram: (1, 2), ..Default::default() };
        let all: Vec<String> = ITEMS.iter().map(|i| i.0.to_string()).collect();
        assert_eq!(lines(&all, &bare).iter().map(|x| x.label).collect::<Vec<_>>(), ["CPU", "RAM", "Time"]);
        assert_eq!(lines(&all, &n).iter().map(|x| x.cells.len()).sum::<usize>(), ITEMS.len() - 1);
    }

    #[test]
    fn keys_go_in_move_and_come_back_as_kept() {
        let v = serde_json::json!({});
        assert_eq!(keys(&v), preset("4k"));
        let l = with_key(preset("4k"), 57, "Space");
        assert_eq!((l.len(), l[4].x, l[4].y), (5, 4.0, 0.0));
        assert_eq!(with_key(l.clone(), 57, "Space").len(), 5);
        let v = serde_json::json!({ "gaming": { "pad": { "keys": keys_value(&l) } } });
        assert_eq!(keys(&v), l);
        // (none at all is none, not the first four again)
        assert!(keys(&serde_json::json!({ "gaming": { "pad": { "keys": {} } } })).is_empty());
        assert_eq!(with_key(Vec::new(), 272, "LMB")[0].x, 0.0);
        // (one changed: its place kept, its words the new key's; one that's there: they change places)
        let l = rebind(preset("4k"), 32, 30, "A");
        assert_eq!(l.iter().map(|k| (k.code, k.label.as_str(), k.x)).collect::<Vec<_>>(), [(30, "A", 0.0), (33, "F", 1.0), (36, "J", 2.0), (37, "K", 3.0)]);
        let l = rebind(l, 30, 37, "K");
        assert_eq!(l.iter().map(|k| (k.code, k.label.as_str(), k.x)).collect::<Vec<_>>(), [(37, "K", 0.0), (33, "F", 1.0), (36, "J", 2.0), (30, "A", 3.0)]);
        assert_eq!(rebind(l.clone(), 99, 1, "Esc"), l);
        // (nonsense in the file: kept in bounds)
        let v = serde_json::json!({ "gaming": { "pad": { "keys": { "k3": { "x": -9, "y": 1e9, "w": 0 }, "zz": {}, "k4": 5 } } } });
        let l = keys(&v);
        assert_eq!((l.len(), l[0].x, l[0].y, l[0].w), (1, 0.0, 12.0, 1.0));
        assert_eq!(tidied(l)[0].y, 0.0);
        for p in PRESETS { let k = preset(p.0); assert!(!k.is_empty() && k.iter().all(|a| k.iter().filter(|b| b.code == a.code).count() == 1)); }
    }

    #[test]
    fn speeds_leave_out_what_is_counted_twice() {
        let net = "Inter-|   Receive\n face |bytes\n    lo: 900 1 0 0 0 0 0 0 900 1\n  eth0: 100 1 0 0 0 0 0 0 40 1\n veth1: 100 1 0 0 0 0 0 0 40 1\n wlan0: 7 1 0 0 0 0 0 0 2 1\n";
        assert_eq!(net_total(net), (107, 42));
        let disk = " 259 0 nvme0n1 1 0 10 0 1 0 4 0 0 0 0\n 259 1 nvme0n1p1 1 0 10 0 1 0 4 0 0 0 0\n 7 0 loop0 1 0 99 0 1 0 99 0 0 0 0\n";
        assert_eq!(disk_total(disk, |d| !d.contains('p')), (5120, 2048));
    }

    /// a mark is as high as its speed took it, gone at its height, and stays within it
    #[test]
    fn trail_goes_as_fast_as_set() {
        let of = |v: Value| Pad::of(&serde_json::json!({ "gaming": { "pad": v } })).trail;
        assert!(of(serde_json::json!({ "trailSpeed": 500 })).is_none());
        let l = of(serde_json::json!({ "trail": true })).unwrap();
        assert!((l.takes().as_secs_f32() - 1.2).abs() < 0.001);
        assert_eq!(of(serde_json::json!({ "trail": true, "trailSpeed": 0, "trailHeight": 1e9 })).map(|l| (l.speed, l.high)), Some((25.0, 800.0)));
        for round in [false, true] { for fades in [false, true] {
            let l = Trail { round, fades, ..l.clone() };
            let rows = |head: f32, end: f32| {
                let mut pm = tiny_skia::Pixmap::new(60, 200).unwrap();
                mark(&mut pm.as_mut(), &l, [10.0, 180.0, 40.0, 150.0], head, end, Color::WHITE);
                for y in 0..200 { for x in (0..10).chain(50..60) { assert_eq!(pm.pixel(x, y).unwrap().alpha(), 0); } }
                let l: Vec<u32> = (0..200).filter(|y| pm.pixel(30, *y).unwrap().alpha() > 0).collect();
                (l.first().copied(), l.last().copied())
            };
            assert_eq!(rows(50.0, 0.0), (Some(130), Some(179)));
            assert_eq!(rows(90.0, 50.0), (Some(90), Some(129)));
            assert!(rows(900.0, 0.0).0.is_some_and(|y| (30..=33).contains(&y)));
            assert_eq!(rows(300.0, 150.0), (None, None));
        } }
        // (MONOLITH_TRAIL_PIC=file: what they look like, as set four ways)
        if let Ok(f) = std::env::var("MONOLITH_TRAIL_PIC") {
            let mut p = Painter::new();
            let mut pm = tiny_skia::Pixmap::new(1100, 480).unwrap();
            pm.fill(Color::from_rgba8(60, 60, 60, 255));
            for (i, v) in [serde_json::json!({ "trail": true }), serde_json::json!({ "trail": true, "trailRound": true, "trailSpeed": 400, "trailHeight": 300 }),
                serde_json::json!({ "trail": true, "trailRound": true, "trailFades": false, "trailWidth": 0.3, "trailStrong": 1, "trailColour": "#ff3355", "trailHeight": 250 }), serde_json::json!({ "trail": true, "trailWidth": 1, "trailSpeed": 300, "trailFades": false, "trailColour": "white" })].into_iter().enumerate() {
                let d = Pad { keys: preset("wasd"), ..Pad::of(&serde_json::json!({ "gaming": { "pad": v } })) };
                let (mut c, t) = (Counts::default(), Instant::now());
                for (code, a, b) in [(17, 0, 200), (17, 350, 420), (17, 560, 9999), (30, 100, 700), (32, 500, 640), (32, 720, 800)] { c.key(code, true, t + Duration::from_millis(a)); if b < 1000 { c.key(code, false, t + Duration::from_millis(b)); } }
                paint_pad(&mut p, &mut pm.as_mut(), &d, &mut c, t + Duration::from_millis(1000), (10.0 + 270.0 * i as f32, 10.0), 1.0);
            }
            // (blue first in the shell's own buffers)
            for c in pm.data_mut().chunks_exact_mut(4) { c.swap(0, 2); }
            pm.save_png(f).unwrap();
        }
        let (mut c, t) = (Counts::default(), Instant::now());
        c.key(17, true, t); c.key(17, false, t + Duration::from_millis(50));
        let at = |ms| t + Duration::from_millis(ms);
        assert!(c.moving(Some(Duration::from_millis(400)), at(440)) && !c.moving(Some(Duration::from_millis(400)), at(460)));
    }

    /// one key and no numbers, or two nearly on top of each other: pressed, the cat taps it
    #[test]
    fn the_cat_taps_the_only_key() {
        let p = Painter::new();
        let t = Instant::now();
        for (xs, numbers) in [(vec![0.0], vec![]), (vec![0.0], vec!["kps".to_string()]), (vec![0.0, 0.25], vec![]), (vec![0.0, 0.5], vec![]), (vec![0.0, 0.0], vec![])] {
            let mut d = Pad::of(&serde_json::json!({ "gaming": { "pad": { "cat": true, "catKind": "own" } } }));
            d.real = None;
            if d.cat.is_none() { d.cat = Some("black".into()); }
            let one = d.keys[0].clone();
            d.keys = xs.iter().enumerate().map(|(i, x)| super::Key { code: 30 + i as u32, x: *x, y: 0.0, ..one.clone() }).collect();
            d.numbers = numbers;
            let mut c = Counts::default();
            c.key(30, true, t);
            assert!(cat_now(&p, &d, &mut c, t + Duration::from_millis(80)).is_some());
        }
    }

    /// the cat taps the key that's pressed with the paw on its side, on any set of keys, and stays in
    /// the picture (MONOLITH_CATPAD_PIC=file: what it looks like)
    #[test]
    fn the_cat_taps_what_is_pressed() {
        let mut p = Painter::new();
        let mut all = tiny_skia::Pixmap::new(1240, 900).unwrap();
        all.fill(Color::from_rgba8(70, 62, 60, 255));
        let (mut ax, mut ay) = (10.0f32, 10.0f32);
        for (n, set) in PRESETS.iter().enumerate() {
            let d = Pad { keys: preset(set.0), ..Pad::of(&serde_json::json!({ "gaming": { "pad": { "cat": true, "catKind": "own", "catFur": crate::cat::FURS[n % 6].0 } } })) };
            assert!(d.keys.len() <= MOST && d.keys.len() == set.2.len());
            let (w, h) = pad_size(&d);
            let boxes = pad_keys(&d);
            let (foot, _) = cat_at(&d);
            for (i, k) in d.keys.iter().enumerate() {
                let (mut c, t) = (Counts::default(), Instant::now());
                c.key(k.code, true, t);
                let q = cat_now(&p, &d, &mut c, t + Duration::from_millis(80)).unwrap();
                let b = boxes[i];
                let on = |a: [f32; 2]| a[0] >= b[0] && a[0] <= b[0] + b[2] && a[1] >= b[1] && a[1] <= b[1] + b[3];
                let side = (b[0] + b[2] / 2.0 > foot[0] + 0.5) as usize;
                assert!(on(q.paws[side]) && !on(q.paws[1 - side]), "{} {}: {:?} in {b:?}", set.0, k.label, q.paws);
                c.key(k.code, false, t + Duration::from_millis(90));
                assert!(c.moving(None, t + Duration::from_millis(120)));
                // (drawn every 16 ms, as it is: at rest within the second, where it was)
                for i in 6..60u64 { cat_now(&p, &d, &mut c, t + Duration::from_millis(i * 16)); }
                assert!(!c.moving(None, t + Duration::from_millis(960)));
                let q = cat_now(&p, &d, &mut c, t + Duration::from_millis(960)).unwrap();
                assert_eq!(q.foot, foot);
                assert!(!on(q.paws[0]) && !on(q.paws[1]));
            }
            // (two held: a paw each, whichever side they're on)
            let (mut c, t) = (Counts::default(), Instant::now());
            for i in [0, 1] { c.key(d.keys[i].code, true, t); }
            for i in 0..25u64 { cat_now(&p, &d, &mut c, t + Duration::from_millis(i * 16)); }
            let q = cat_now(&p, &d, &mut c, t + Duration::from_millis(400)).unwrap();
            assert!(q.paws[0][0] < q.paws[1][0], "{}: arms crossed", set.0);
            for i in [0, 1] { let b = boxes[i]; assert!(q.paws.iter().any(|a| a[0] >= b[0] && a[0] <= b[0] + b[2]), "{} both", set.0); }
            let mut pm = tiny_skia::Pixmap::new(w + 40, h + 40).unwrap();
            paint_pad(&mut p, &mut pm.as_mut(), &d, &mut c, t + Duration::from_millis(400), (20.0, 20.0), 1.0);
            for y in 0..h + 40 { for x in 0..w + 40 { if x < 18 || x > w + 22 || y < 18 || y > h + 22 { assert!(pm.pixel(x, y).is_some_and(|c| c.alpha() == 0), "{}: ink at {x},{y} of {w}x{h}", set.0); } } }
            if ax + w as f32 + 40.0 > 1240.0 { ax = 10.0; ay += 250.0; }
            all.draw_pixmap(ax as i32, ay as i32, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            ax += w as f32 + 40.0;
        }
        // (switched off: the keys as they were)
        // (the real ones: over them, or alone, and told of the keys they need)
        for (kind, n) in [("4k", 4), ("7k", 4), ("keyboard", 40), ("mouse", 40)] { for only in [false, true] {
            let d = Pad::of(&serde_json::json!({ "gaming": { "pad": { "cat": true, "catKind": kind, "catOnly": only, "numbers": [] } } }));
            assert!(d.real.is_some() && d.cat.is_none() && d.codes().len() >= n && d.keys.is_empty() == only, "{kind}");
            let (w, h) = pad_size(&d);
            let (mut c, t) = (Counts::default(), Instant::now());
            assert!(d.hear(&mut c, 36, true, t) && c.total == 1);
            // (a key that isn't one of those picked isn't counted)
            d.hear(&mut c, 30, true, t);
            assert_eq!(c.total, 1);
            let mut pm = tiny_skia::Pixmap::new(w + 40, h + 40).unwrap();
            paint_pad(&mut p, &mut pm.as_mut(), &d, &mut c, t, (20.0, 20.0), 1.0);
            for y in 0..h + 40 { for x in 0..w + 40 { if x < 18 || x > w + 22 || y < 18 || y > h + 22 { assert!(pm.pixel(x, y).is_some_and(|c| c.alpha() == 0), "{kind}: ink at {x},{y} of {w}x{h}"); } } }
        } }
        let v = |c: bool| Pad { keys: preset("4k"), ..Pad::of(&serde_json::json!({ "gaming": { "pad": { "cat": c, "catKind": "own" } } })) };
        assert!(pad_size(&v(false)).1 < pad_size(&v(true)).1 && v(false).cat.is_none());
        if let Ok(f) = std::env::var("MONOLITH_CATPAD_PIC") { for c in all.data_mut().chunks_exact_mut(4) { c.swap(0, 2); } all.save_png(f).unwrap(); }
    }

    #[test]
    fn drawn_whole_at_every_size() {
        let mut p = Painter::new();
        let all: Vec<String> = ITEMS.iter().map(|i| i.0.to_string()).collect();
        for size in [0.5f32, 1.0, 2.0] { for line in [false, true] { for back in [0.0f32, 1.0] {
            let look = Look { size, back, colour: "accent".into() };
            let h = Hud { items: all.clone(), line, labels: true, look: look.clone() };
            let n = Now::sample();
            let ls = lines(&h.items, &n);
            let (w, hh) = hud_size(&mut p, &h, &ls);
            let mut pm = tiny_skia::Pixmap::new(w + 40, hh + 40).unwrap();
            paint_hud(&mut p, &mut pm.as_mut(), &h, &ls, &n.fps.as_ref().unwrap().times, (20.0, 20.0), 1.0);
            // (nothing outside its own box: a shadow's pixel or two at most)
            let ink = |x: u32, y: u32| pm.pixel(x, y).is_some_and(|c| c.alpha() > 0);
            assert!((0..w + 40).any(|x| (0..hh + 40).any(|y| ink(x, y))));
            for y in 0..hh + 40 { for x in (0..16).chain(w + 24..w + 40) { assert!(!ink(x, y), "{size} {line} {back}: ink at {x},{y} of {w}x{hh}"); } }
            let d = Pad { keys: preset("wasd"), numbers: NUMBERS.iter().map(|x| x.0.to_string()).collect(), under: "count".into(), fades: true, trail: Some(Trail { high: 400.0, wide: 1.0, round: true, fades: false, ..Trail::of(&Value::Null) }), look, cat: None, real: None, mine: Vec::new() };
            let (w, hh) = pad_size(&d);
            let mut pm = tiny_skia::Pixmap::new(w + 40, hh + 40).unwrap();
            let (mut c, t) = (Counts::default(), Instant::now());
            c.key(17, true, t);
            paint_pad(&mut p, &mut pm.as_mut(), &d, &mut c, t + Duration::from_millis(300), (20.0, 20.0), 1.0);
            let ink = |x: u32, y: u32| pm.pixel(x, y).is_some_and(|c| c.alpha() > 0);
            for y in 0..hh + 40 { for x in (0..18).chain(w + 22..w + 40) { assert!(!ink(x, y), "pad {size}: ink at {x},{y}"); } }
        } } }
    }
}
