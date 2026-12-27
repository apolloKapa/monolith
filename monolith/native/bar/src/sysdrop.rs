//! The stats' drop-down (#89, Alexbyxd's design): the processor and the graphics card with a ring, a
//! shape that grows points as they work harder and their heat; memory with the video memory; the last
//! minute; the disk and the network. A card pressed shows its details where the last minute was, so
//! the menu keeps its size. "More" is the control center's Monitor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_skia::{Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, PixmapMut, Point, SpreadMode, Stroke, Transform};

use crate::cc::{tnum, tnum_w};
use crate::draw::{mid, Motion, Painter, Tween};
use crate::glyphs::icon;
use crate::stats::Stats;

pub const W: u32 = 520;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const GAP: f32 = 8.0;
const HEAD: f32 = 36.0;
const HERO: f32 = 106.0;
const MEM: f32 = 108.0;
const PAST: f32 = 148.0;
const LOW: f32 = 82.0;
/// how tall it is; not `tall`: without the disk and the network (a small screen)
pub fn h(tall: bool) -> u32 { (pad() * 2.0 + HEAD + HERO + MEM + PAST + 3.0 * GAP + if tall { LOW + GAP } else { 0.0 }) as u32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Card { Cpu, Gpu, Memory, Disk, Net }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { More, Card(Card), Back }

/// what the menu remembers while it's open
pub struct State {
    pub tall: bool,
    /// the card whose details show (none: the last minute)
    pub card: Option<Card>,
    /// the details coming in
    k: Tween,
    pub mo: Motion,
    /// when the last reading came: the lines slide on from there
    came: Instant,
    feed: Arc<AtomicBool>,
}

impl State {
    pub fn new(tall: bool, gpu: String) -> State {
        let feed = Arc::new(AtomicBool::new(true));
        read(feed.clone(), gpu);
        State { tall, card: None, k: Tween::at(1.0), mo: Motion::default(), came: Instant::now() - Duration::from_secs(9), feed }
    }
    /// one nobody looks at (the network's menu uses the same window): nothing read for it
    pub fn idle() -> State { State { tall: false, card: None, k: Tween::at(1.0), mo: Motion::default(), came: Instant::now(), feed: Arc::new(AtomicBool::new(false)) } }
    pub fn pick(&mut self, c: Option<Card>) {
        if self.card == c { return; }
        self.card = c;
        self.k = Tween::at(0.0);
        self.k.go(1.0, crate::draw::ms(240.0), crate::draw::OUT_CUBIC);
    }
    /// a press on `c`: its details, or the last minute again
    pub fn press(&mut self, c: Card) { self.pick(if self.card == Some(c) { None } else { Some(c) }) }
    /// Tab and the arrows: the next card, the last minute between the last one and the first
    pub fn step(&mut self, by: i32) {
        let all = [None, Some(Card::Cpu), Some(Card::Gpu), Some(Card::Memory), Some(Card::Disk), Some(Card::Net)];
        let n = if self.tall { 6 } else { 4 };
        let at = all.iter().position(|c| *c == self.card).unwrap_or(0) as i32;
        self.pick(all[(at + by).rem_euclid(n) as usize]);
    }
    /// a new reading's here
    pub fn ticked(&mut self) { self.came = Instant::now(); }
    pub fn moving(&self) -> bool { self.mo.moving || self.k.moving() || self.slide() < 1.0 }
    /// how far the newest reading has slid in
    fn slide(&self) -> f32 {
        let len = crate::draw::ms(500.0);
        if self.mo.instant || len <= 0.0 || crate::draw::reduced_motion() { return 1.0; }
        let u = 1.0 - (self.came.elapsed().as_secs_f32() / len).min(1.0);
        1.0 - u * u * u
    }
}
impl Drop for State { fn drop(&mut self) { self.feed.store(false, Ordering::Relaxed); } }

/// what's read on a thread of its own while the menu's open
#[derive(Default, Clone)]
struct Live { cpu: String, gpu: String, slot: String, threads: usize, m: crate::cc::Mon, disks: Vec<(String, u64, u64)> }
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

fn read(feed: Arc<AtomicBool>, slot: String) {
    std::thread::spawn(move || {
        let put = |f: &mut dyn FnMut(&mut Live)| if let Ok(mut g) = LIVE.lock() { f(g.get_or_insert_with(Live::default)); };
        let named = LIVE.lock().ok().and_then(|g| g.as_ref().map(|l| !l.cpu.is_empty() && l.slot == slot)).unwrap_or(false);
        let mut last = crate::cc::MonLast::default();
        let mut n = 0u32;
        while feed.load(Ordering::Relaxed) {
            let m = crate::cc::mon_read(&mut last, false);
            put(&mut |l| { if !m.cores.is_empty() { l.threads = m.cores.len(); } l.m = m.clone(); });
            if n == 0 && !named {
                let cpu = crate::cc::info().into_iter().find(|i| i.0 == "cpu").map(|i| crate::cc::short_cpu(&i.1)).unwrap_or_default();
                put(&mut |l| l.cpu = cpu.clone());
                let gpu = card_name(&slot);
                put(&mut |l| { l.gpu = gpu.clone(); l.slot = slot.clone(); });
            }
            // (the disks: at the start, then twice a minute)
            if n.is_multiple_of(30) { let d = crate::cc::disks(); put(&mut |l| l.disks = d.clone()); }
            // (the first look has nothing to compare with: another soon after)
            for _ in 0..if n == 0 { 4 } else { 10 } { if !feed.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
            n += 1;
        }
    });
}

/// the graphics card at `slot` ("0000:03:00.0") as people say it: "Radeon RX 9070"
pub(crate) fn card_name(slot: &str) -> String {
    if slot.is_empty() { return String::new(); }
    // (AMD's: the driver's own list says which card it is by the chip and its revision)
    let id = |f: &str| std::fs::read_to_string(format!("/sys/bus/pci/devices/{slot}/{f}")).unwrap_or_default().trim().trim_start_matches("0x").to_string();
    if let Some(n) = std::fs::read_to_string("/usr/share/libdrm/amdgpu.ids").ok().and_then(|t| named_in(&t, &id("device"), &id("revision"))) { return n; }
    let out = std::process::Command::new("lspci").args(["-s", slot]).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    short_gpu(out.lines().next().and_then(|l| l.split_once(": ")).map_or("", |x| x.1))
}
fn named_in(list: &str, chip: &str, rev: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let mut f = l.splitn(3, ',').map(str::trim);
        (f.next()?.eq_ignore_ascii_case(chip) && f.next()?.eq_ignore_ascii_case(rev)).then(|| f.next().map(|n| {
            // ("Radeon RX 9070 XT" lost its end on the card: the XT says which one it is)
            let n = n.trim_start_matches("AMD ");
            n.strip_prefix("Radeon ").filter(|x| x.starts_with("RX ")).unwrap_or(n).to_string()
        })).flatten()
    })
}
fn short_gpu(raw: &str) -> String {
    let raw = raw.split(" (rev ").next().unwrap_or(raw);
    let n = crate::pages::gpu_name(raw);
    // (lspci knows the chip, not the card: "RX 9070/9070 XT/9070 GRE" is each card with it)
    let n = n.trim_start_matches("AMD ").trim_start_matches("NVIDIA ").trim_start_matches("Intel ");
    n.split('/').next().unwrap_or(n).trim().to_string()
}

pub(crate) fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
fn of(a: u64, b: u64) -> String { crate::i18n::trf("{} of {}", &[&crate::cc::bytes(a), &crate::cc::bytes(b)]) }

/// how pointed the shape behind a percentage is: a cookie, a sun from 40 %, a burst from 80 %
fn points(v: f32) -> f32 { if v >= 0.8 { 2.0 } else if v >= 0.4 { 1.0 } else { 0.0 } }

/// that shape, `k` of the way from the cookie (0) over the sun (1) to the burst (2)
fn shape(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, k: f32, fill: Color, rim: Color, s: f32) {
    let (a, b, c) = ((1.0 - k).max(0.0), 1.0 - (k - 1.0).abs().min(1.0), (k - 1.0).max(0.0));
    let mut pb = PathBuilder::new();
    let n = 144;
    for i in 0..n {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        let rr = r * (0.93 + a * 0.085 * (4.0 * t).cos() + b * 0.07 * (8.0 * t).cos() + c * 0.09 * (12.0 * t).cos());
        let (x, y) = ((cx + rr * t.cos()) * s, (cy + rr * t.sin()) * s);
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(fill);
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color(rim);
    pm.stroke_path(&path, &paint, &Stroke { width: 1.2 * s, ..Default::default() }, Transform::identity(), None);
}

/// three quarters of a ring, open at the bottom, `v` of it filled
#[allow(clippy::too_many_arguments)]
fn arc(pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, thick: f32, v: f32, col: Color, track: Color, s: f32) {
    let rad = (d - thick) / 2.0;
    let stroke = Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    for (sweep, c) in [(270.0f32, track), (270.0 * v.clamp(0.0, 1.0), col)] {
        if sweep < 0.5 { continue; }
        let n = ((sweep / 4.0).ceil() as usize).max(2);
        let mut pb = PathBuilder::new();
        for i in 0..=n {
            let a = (135.0 + sweep * i as f32 / n as f32).to_radians();
            let (x, y) = ((cx + rad * a.cos()) * s, (cy + rad * a.sin()) * s);
            if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
        }
        if let Some(path) = pb.finish() { paint.set_color(c); pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None); }
    }
}

/// a level, 6 px thick
#[allow(clippy::too_many_arguments)]
fn bar(pm: &mut PixmapMut, x: f32, cy: f32, w: f32, v: f32, col: Color, track: Color, s: f32) {
    Painter::pill(pm, x * s, (cy - 3.0) * s, w * s, 6.0 * s, 3.0 * s, track);
    if v > 0.0 { Painter::pill(pm, x * s, (cy - 3.0) * s, (w * v.clamp(0.0, 1.0)).max(6.0) * s, 6.0 * s, 3.0 * s, col); }
}

/// the readings of the last minute, 60 of them: what came before the first is as the first
pub(crate) fn minute(vals: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut v: Vec<f32> = vals.collect();
    // (the very first look has nothing to compare with and says 0)
    if v.len() > 1 && v[0] == 0.0 { v.remove(0); }
    let Some(&first) = v.first() else { return Vec::new() };
    let mut out = vec![first; 60usize.saturating_sub(v.len())];
    out.extend(v.iter().rev().take(60).rev());
    out
}

/// a last minute as a line over a fill that fades down, with a dot at now; `top` is the value at its
/// top edge, `k` how far the newest reading has slid in
#[allow(clippy::too_many_arguments)]
pub(crate) fn line(pm: &mut PixmapMut, v: &[f32], (x, y, w, h): (f32, f32, f32, f32), top: f32, k: f32, col: Color, dot: bool, s: f32) {
    if v.len() < 2 { return; }
    let w = if dot { w - 4.0 } else { w };
    let step = w / (v.len() - 1) as f32;
    let up = |val: f32| y + h - 1.0 - (val / top.max(1e-6)).clamp(0.0, 1.0) * (h - 3.0);
    // (the reading before the first goes out at the left as the newest comes in at the right)
    let at = |i: usize| { let px = x + (i as f32 + 1.0 - k) * step; (px, up(v[i])) };
    let last = v.len() - 1;
    // (now: on the right edge, on the line)
    let now = v[last - 1] + (v[last] - v[last - 1]) * k;
    let mut pts: Vec<(f32, f32)> = vec![(x, up(v[0]))];
    pts.extend((0..last).map(at).filter(|p| p.0 > x && p.0 < x + w));
    pts.push((x + w, up(now)));
    let mut area = PathBuilder::new();
    let mut path = PathBuilder::new();
    area.move_to(x * s, (y + h) * s);
    for (i, (a, b)) in pts.iter().enumerate() {
        area.line_to(a * s, b * s);
        if i == 0 { path.move_to(a * s, b * s); } else { path.line_to(a * s, b * s); }
    }
    area.line_to((x + w) * s, (y + h) * s);
    area.close();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    if let (Some(a), Some(g)) = (area.finish(), LinearGradient::new(Point::from_xy(0.0, y * s), Point::from_xy(0.0, (y + h) * s), vec![GradientStop::new(0.0, alpha(col, 0.34)), GradientStop::new(1.0, alpha(col, 0.0))], SpreadMode::Pad, Transform::identity())) {
        paint.shader = g;
        pm.fill_path(&a, &paint, FillRule::Winding, Transform::identity(), None);
    }
    paint.set_color(col);
    if let Some(l) = path.finish() { pm.stroke_path(&l, &paint, &Stroke { width: 1.8 * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None); }
    if dot {
        let (a, b) = pts[pts.len() - 1];
        for (r, c) in [(6.0, alpha(col, 0.25)), (3.2, col)] { Painter::pill(pm, (a - r) * s, (b - r) * s, 2.0 * r * s, 2.0 * r * s, r * s, c); }
    }
}

/// a line's top for what it shows: a quarter at least, so a computer at rest isn't a row of peaks
fn top_of(v: &[f32]) -> f32 { let m = v.iter().copied().fold(0.0, f32::max); ((m * 1.25 * 10.0).ceil() / 10.0).clamp(0.25, 1.0) }
fn pct(v: f32) -> String { format!("{}%", (v * 100.0).round()) }

pub(crate) struct Look { pub text: Color, pub accent: Color, pub second: Color, pub third: Color, pub sub: Color, pub card: Color, pub over: Color, pub track: Color, pub hair: Color, pub edge: Color, pub danger: Color }
impl Look {
    pub fn of(p: &Painter) -> Look {
        let (text, accent) = (p.colors.text, p.colors.accent);
        Look {
            text, accent,
            second: p.colors.m("secondary", (200, 200, 200), 1.0),
            third: p.colors.m("tertiary", (192, 192, 192), 1.0),
            sub: p.colors.m("on_surface_variant", (160, 160, 160), 1.0),
            card: p.colors.m("surface_container_high", (26, 26, 26), 1.0),
            over: p.colors.m("surface_container_highest", (42, 42, 42), 1.0),
            track: alpha(text, 0.12),
            hair: alpha(text, 0.08),
            edge: { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { Color::TRANSPARENT } },
            danger: p.colors.m("error", (255, 180, 171), 1.0),
        }
    }
}

/// a card: its fill, brighter under the pointer, the accent round it while its details show
#[allow(clippy::too_many_arguments)]
pub(crate) fn card(pm: &mut PixmapMut, mo: &mut Motion, l: &Look, (x, y, w, h): (f32, f32, f32, f32), s: f32, id: usize, hot: bool, on: bool) {
    let hk = mo.to(mid("sysh", id), hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
    let ok = mo.to(mid("syso", id), on as u8 as f32, 200.0, crate::draw::OUT_CUBIC);
    Painter::pill(pm, x * s, y * s, w * s, h * s, 16.0 * s, l.edge);
    crate::notify::clear_inside(pm, (x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, 15.0 * s);
    Painter::pill(pm, (x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, 15.0 * s, crate::draw::lerp(l.card, l.over, hk.max(ok * 0.6)));
    if ok > 0.01 { Painter::outlined_plain(pm, x * s, y * s, w * s, h * s, 16.0 * s, Color::TRANSPARENT, 1.5 * s, alpha(l.accent, ok)); }
}

pub(crate) fn right(p: &mut Painter, pm: &mut PixmapMut, t: &str, r: f32, cy: f32, px: f32, col: Color, k: u8, s: f32) -> f32 {
    let w = tnum_w(p, t, px * s, k) / s;
    tnum(p, pm, t, (r - w) * s, cy * s, px * s, col, k);
    r - w
}

/// one line of a last minute: its name and now, the line, the average and the peak
#[allow(clippy::too_many_arguments)]
fn past(p: &mut Painter, pm: &mut PixmapMut, l: &Look, mo: &mut Motion, id: usize, (x, y, w): (f32, f32, f32), name: &str, now: &str, v: &[f32], k: f32, col: Color, a: f32, s: f32) {
    Painter::pill(pm, x * s, (y + 7.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, alpha(col, a));
    let r = right(p, pm, now, x + w, y + 10.0, 17.0, alpha(l.text, a), 5, s);
    let name = p.fit(name, 11.0 * s, 5, (r - x - 18.0).max(0.0) * s);
    p.text_k(pm, &name, (x + 12.0) * s, (y + 10.0) * s, 11.0 * s, alpha(l.sub, a), 5);
    let (gy, gh) = (y + 26.0, 50.0);
    for i in 0..3 { Painter::pill(pm, x * s, (gy + i as f32 * gh / 2.0) * s, w * s, s.max(1.0), 0.0, alpha(l.hair, a)); }
    let top = mo.to(mid("systop", id), top_of(v), 600.0, crate::draw::OUT_CUBIC);
    line(pm, v, (x, gy, w, gh), top, k, alpha(col, a), true, s);
    if v.is_empty() { return; }
    let (avg, peak) = (v.iter().sum::<f32>() / v.len() as f32, v.iter().copied().fold(0.0, f32::max));
    let fy = gy + gh + 14.0;
    let e = p.text_k(pm, "Average", x * s, fy * s, 10.0 * s, alpha(l.sub, a), 0);
    tnum(p, pm, &pct(avg), e + 5.0 * s, fy * s, 10.0 * s, alpha(l.text, a), 5);
    let e = right(p, pm, &pct(peak), x + w, fy, 10.0, alpha(l.text, a), 5, s);
    right(p, pm, crate::i18n::tr("Peak"), e - 5.0, fy, 10.0, alpha(l.sub, a), 0, s);
}

/// names and values under each other, a hairline between them
#[allow(clippy::too_many_arguments)]
fn rows(p: &mut Painter, pm: &mut PixmapMut, l: &Look, (x, y, w): (f32, f32, f32), each: f32, items: &[(&str, String)], a: f32, s: f32) {
    for (i, (name, value)) in items.iter().enumerate() {
        let cy = y + (i as f32 + 0.5) * each;
        if i > 0 { Painter::pill(pm, x * s, (cy - each / 2.0) * s, w * s, s.max(1.0), 0.0, alpha(l.hair, a)); }
        let nw = p.width(name, 11.0 * s) / s;
        let v = p.fit(value, 11.0 * s, 5, (w - nw.min(w * 0.5) - 10.0) * s);
        let vw = tnum_w(p, &v, 11.0 * s, 5) / s;
        tnum(p, pm, &v, (x + w - vw) * s, cy * s, 11.0 * s, alpha(l.text, a), 5);
        let name = p.fit(name, 11.0 * s, 0, (w - vw - 8.0) * s);
        p.text_k(pm, &name, x * s, cy * s, 11.0 * s, alpha(l.sub, a), 0);
    }
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &Stats, hover: Option<Hit>, state: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    let live = LIVE.lock().ok().and_then(|g| g.clone()).unwrap_or_default();
    paint_of(p, canvas, w, h, s, progress, st, hover, state, &live)
}

#[allow(clippy::too_many_arguments)]
fn paint_of(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &Stats, hover: Option<Hit>, state: &mut State, live: &Live) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let (text, accent) = (p.colors.text, p.colors.accent);
    let l = Look::of(p);
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(pm) { crate::cc::edged(pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), l.edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 23.0 * s, s, accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 23.0 * s);
    let slide = state.slide();
    let picked = state.card;
    let dk = if state.mo.instant { 1.0 } else { state.k.now() };
    let mo = &mut state.mo;
    let mut hits = Vec::new();
    let (x0, iw) = (pad(), wf - 2.0 * pad());
    let half = (iw - GAP) / 2.0;
    let is = |c: Card| (hover == Some(Hit::Card(c)), picked == Some(c));
    let ease = crate::draw::OUT_CUBIC;

    // ── its name, More ──
    let mut y = pad();
    let cy = y + 14.0;
    p.text_k(pm, &icon("monitoring").to_string(), (x0 + 4.0) * s, cy * s, 20.0 * s, accent, 1);
    let lw = p.width_k("More", 12.0 * s, 5) / s;
    let mw = lw + 18.0 + 6.0 + 26.0;
    let mx = x0 + iw - mw;
    let hk = mo.to(mid("sysmore", 0), (hover == Some(Hit::More)) as u8 as f32, 160.0, ease);
    Painter::pill(pm, mx * s, (cy - 15.0) * s, mw * s, 30.0 * s, 10.0 * s, crate::draw::lerp(l.card, l.over, hk));
    p.text_k(pm, "More", (mx + 13.0) * s, cy * s, 12.0 * s, text, 5);
    p.text_k(pm, &icon("arrow_forward").to_string(), (mx + 13.0 + lw + 6.0) * s, cy * s, 16.0 * s, l.sub, 1);
    hits.push((mx, cy - 15.0, mw, 30.0, Hit::More));
    let t = p.fit("Performance", 14.0 * s, 5, (mx - x0 - 44.0) * s);
    p.text_k(pm, &t, (x0 + 32.0) * s, cy * s, 14.0 * s, text, 5);
    y += HEAD;

    // ── the processor, the graphics card ──
    let gpu_temp = if st.gpu_temp > 0.0 { Some(st.gpu_temp) } else { None };
    let cpu_temp = if st.temp > 0.5 { Some(st.temp) } else { None };
    for (i, (c, name, model, ic, v, temp, col, hot)) in [
        (Card::Cpu, "CPU", &live.cpu, "memory", Some(st.cpu as f32 / 100.0), cpu_temp, accent, 0.95),
        (Card::Gpu, "GPU", &live.gpu, "videogame_asset", st.gpu_seen.then_some(st.gpu as f32 / 100.0), gpu_temp, l.second, 0.98)].into_iter().enumerate() {
        let x = x0 + i as f32 * (half + GAP);
        let (hot_, on) = is(c);
        card(pm, mo, &l, (x, y, half, HERO), s, i, hot_, on);
        hits.push((x, y, half, HERO, Hit::Card(c)));
        let ip = crate::draw::pad_in(16.0, half, HERO, 14.0);
        let col = if v.is_some_and(|v| v >= hot) { l.danger } else { col };
        let vk = mo.to(mid("sysv", i), v.unwrap_or(0.0), 600.0, ease);
        let (rx, ry) = (x + ip + 27.0, y + 41.0);
        arc(pm, rx, ry, 54.0, 5.0, vk, col, l.track, s);
        crate::cc::glyph(p, pm, ic, rx, ry, 20.0, text, s);
        // (the shape: more points the harder it works)
        let bx = x + half - ip - 24.0;
        let sk = mo.to(mid("syss", i), points(v.unwrap_or(0.0)), 420.0, crate::draw::SPRING);
        shape(pm, bx, ry, 25.0, sk, alpha(col, 0.16), alpha(col, 0.55), s);
        let t = v.map_or("—".to_string(), |_| pct(vk));
        let tw = tnum_w(p, &t, 12.5 * s, 5) / s;
        tnum(p, pm, &t, (bx - tw / 2.0) * s, ry * s, 12.5 * s, text, 5);
        let (tx, room) = (x + ip + 64.0, half - 2.0 * ip - 64.0 - 54.0);
        let named = !model.is_empty();
        p.text_k(pm, name, tx * s, (ry - if named { 8.0 } else { 0.0 }) * s, 13.0 * s, text, 5);
        if named { let m = p.fit(model, 10.0 * s, 0, room * s); p.text_k(pm, &m, tx * s, (ry + 9.0) * s, 10.0 * s, l.sub, 0); }
        // (its heat; no sensor: a dash and an empty line)
        let ty = y + HERO - 19.0;
        let warm = temp.is_some_and(|t| t >= 90.0);
        let tc = if warm { l.danger } else { l.sub };
        p.text_k(pm, &icon(if warm { "warning" } else { "thermostat" }).to_string(), (x + ip) * s, ty * s, 15.0 * s, tc, 1);
        let t = temp.map_or("—".to_string(), |t| format!("{}°", t.round()));
        tnum(p, pm, &t, (x + ip + 20.0) * s, ty * s, 12.0 * s, if warm { l.danger } else if temp.is_some() { text } else { l.sub }, 5);
        let hk = mo.to(mid("syst", i), temp.unwrap_or(0.0) / 100.0, 600.0, ease);
        let hx = x + ip + 54.0;
        bar(pm, hx, ty, x + half - ip - hx, hk, if warm { l.danger } else { alpha(col, 0.85) }, l.track, s);
    }
    y += HERO + GAP;

    // ── memory, the video memory ──
    let vram = (st.vram_total > 0).then(|| st.vram_used as f32 / st.vram_total as f32);
    let mem = st.mem as f32 / 100.0;
    {
        let (hot_, on) = is(Card::Memory);
        card(pm, mo, &l, (x0, y, iw, MEM), s, 2, hot_, on);
        hits.push((x0, y, iw, MEM, Hit::Card(Card::Memory)));
        let ip = crate::draw::pad_in(16.0, iw, MEM, 14.0);
        let col = if mem >= 0.9 { l.danger } else { l.third };
        let vk = mo.to(mid("sysv", 2), mem, 600.0, ease);
        let (rx, ry) = (x0 + ip + 41.0, y + MEM / 2.0 + 2.0);
        arc(pm, rx, ry, 82.0, 7.0, vk, col, l.track, s);
        let t = pct(vk);
        let tw = tnum_w(p, &t, 20.0 * s, 5) / s;
        tnum(p, pm, &t, (rx - tw / 2.0) * s, (ry - 3.0) * s, 20.0 * s, text, 5);
        let u = p.fit("In use", 9.5 * s, 0, 56.0 * s);
        let uw = p.width(&u, 9.5 * s) / s;
        p.text_k(pm, &u, (rx - uw / 2.0) * s, (ry + 14.0) * s, 9.5 * s, l.sub, 0);
        let (tx, r) = (x0 + ip + 82.0 + 20.0, x0 + iw - ip);
        let line_ = |p: &mut Painter, pm: &mut PixmapMut, cy: f32, ic: &str, name: &str, value: &str, col: Color| {
            p.text_k(pm, &icon(ic).to_string(), tx * s, cy * s, 17.0 * s, col, 1);
            let e = right(p, pm, value, r, cy, 12.0, text, 5, s);
            let n = p.fit(name, 12.5 * s, 5, (e - tx - 34.0).max(0.0) * s);
            p.text_k(pm, &n, (tx + 25.0) * s, cy * s, 12.5 * s, text, 5);
        };
        line_(p, pm, y + 28.0, "data_usage", "Memory", &of(st.mem_used, st.mem_total), col);
        Painter::pill(pm, tx * s, (y + 46.0) * s, (r - tx) * s, s.max(1.0), 0.0, l.hair);
        let vc = if vram.is_some_and(|v| v >= 0.9) { l.danger } else { l.second };
        line_(p, pm, y + 64.0, "developer_board", "Video memory", &if vram.is_some() { of(st.vram_used, st.vram_total) } else if st.gpu_inside { crate::i18n::tr("Shared with the memory").to_string() } else { "—".into() }, vc);
        let k = mo.to(mid("sysv", 3), vram.unwrap_or(0.0), 600.0, ease);
        bar(pm, tx, y + 86.0, r - tx, k, vc, l.track, s);
    }
    y += MEM + GAP;

    // ── the last minute, or the picked card's details ──
    {
        Painter::pill(pm, x0 * s, y * s, iw * s, PAST * s, 16.0 * s, l.edge);
        crate::notify::clear_inside(pm, (x0 + 1.0) * s, (y + 1.0) * s, (iw - 2.0) * s, (PAST - 2.0) * s, 15.0 * s);
        Painter::pill(pm, (x0 + 1.0) * s, (y + 1.0) * s, (iw - 2.0) * s, (PAST - 2.0) * s, 15.0 * s, l.card);
        let ip = crate::draw::pad_in(16.0, iw, PAST, 14.0);
        let (x, r, cy) = (x0 + ip, x0 + iw - ip, y + 18.0);
        let m = &live.m;
        let title = match picked { None => "Last minute", Some(Card::Cpu) => "CPU", Some(Card::Gpu) => "GPU", Some(Card::Memory) => "Memory", Some(Card::Disk) => "Storage", Some(Card::Net) => "Network" };
        p.text_k(pm, title, x * s, cy * s, 12.0 * s, alpha(if picked.is_some() { accent } else { text }, dk), 5);
        let tw = p.width_k(title, 12.0 * s, 5) / s;
        if picked.is_some() {
            let hk = mo.to(mid("sysback", 0), (hover == Some(Hit::Back)) as u8 as f32, 160.0, ease);
            if hk > 0.01 { Painter::pill(pm, (r - 22.0) * s, (cy - 12.0) * s, 24.0 * s, 24.0 * s, 8.0 * s, alpha(l.over, hk)); }
            crate::cc::glyph(p, pm, "close", r - 10.0, cy, 16.0, alpha(text, dk), s);
            hits.push((r - 24.0, cy - 14.0, 28.0, 28.0, Hit::Back));
        } else {
            let t = p.fit("Press a card for its details", 10.0 * s, 0, (r - x - tw - 20.0).max(0.0) * s);
            let w = p.width(&t, 10.0 * s) / s;
            p.text_k(pm, &t, (r - w) * s, cy * s, 10.0 * s, alpha(l.sub, dk), 0);
        }
        // (two halves: a line of the last minute, the facts)
        let (top, hw) = (y + 34.0 + (1.0 - dk) * crate::draw::travel(8.0), (r - x - 28.0) / 2.0);
        let (lx, rx) = (x, x + hw + 28.0);
        let each = 26.0;
        let temp = |t: Option<f32>| t.map_or("—".to_string(), |t| format!("{} °C", t.round()));
        let hist = |i: usize| minute(st.hist[i].iter().copied());
        let ghz = |mhz: f32| if mhz <= 0.0 { "—".to_string() } else if mhz >= 1000.0 { format!("{:.1} GHz", mhz / 1000.0) } else { format!("{} MHz", mhz.round()) };
        if !matches!(picked, Some(Card::Disk)) { Painter::pill(pm, (lx + hw + 14.0) * s, (y + 38.0) * s, s.max(1.0), (PAST - 52.0) * s, 0.0, alpha(l.hair, dk)); }
        match picked {
            None => {
                past(p, pm, &l, mo, 0, (lx, top, hw), "CPU", &format!("{}%", st.cpu), &hist(0), slide, accent, dk, s);
                past(p, pm, &l, mo, 2, (rx, top, hw), "Memory", &format!("{}%", st.mem), &hist(2), slide, l.third, dk, s);
            }
            Some(Card::Cpu) => {
                past(p, pm, &l, mo, 0, (lx, top, hw), "Last minute", &format!("{}%", st.cpu), &hist(0), slide, accent, dk, s);
                rows(p, pm, &l, (rx, top, hw), each, &[("Threads", if live.threads > 0 { live.threads.to_string() } else { "—".into() }), ("Clock", ghz(m.mhz)), ("Temperature", temp(cpu_temp)), ("Load", m.load.map_or("—".into(), |v| format!("{:.2}  ·  {:.2}  ·  {:.2}", v[0], v[1], v[2])))], dk, s);
            }
            Some(Card::Gpu) => {
                past(p, pm, &l, mo, 1, (lx, top, hw), "Last minute", &if st.gpu_seen { format!("{}%", st.gpu) } else { "—".into() }, &if st.gpu_seen { hist(1) } else { Vec::new() }, slide, l.second, dk, s);
                rows(p, pm, &l, (rx, top, hw), each, &[("Clock", ghz(st.gpu_clock)), ("Power", if st.gpu_watts > 0.0 { format!("{} W", st.gpu_watts.round()) } else { "—".into() }), ("Temperature", temp(gpu_temp)), ("Video memory", vram.map_or("—".into(), pct))], dk, s);
            }
            Some(Card::Memory) => {
                past(p, pm, &l, mo, 2, (lx, top, hw), "Last minute", &format!("{}%", st.mem), &hist(2), slide, l.third, dk, s);
                let swap = if m.mem[3] > 0 { of(m.mem[3].saturating_sub(m.mem[4]), m.mem[3]) } else { "—".into() };
                let cache = if m.mem[1] > m.mem[2] { crate::cc::bytes(m.mem[1] - m.mem[2]) } else { "—".into() };
                rows(p, pm, &l, (rx, top, hw), each, &[("In use", crate::cc::bytes(st.mem_used)), ("Available", crate::cc::bytes(st.mem_total.saturating_sub(st.mem_used))), ("Cache", cache), ("Swap", swap)], dk, s);
            }
            Some(Card::Disk) => for (i, (name, size, used)) in live.disks.iter().take(4).enumerate() {
                let (cx, cy) = (if i % 2 == 0 { lx } else { rx }, top + (i / 2) as f32 * 52.0 + 8.0);
                let v = *used as f32 / (*size).max(1) as f32;
                let e = right(p, pm, &of(*used, *size), cx + hw, cy, 11.0, alpha(text, dk), 5, s);
                let n = crate::i18n::as_it_is(|| p.fit(name, 11.0 * s, 0, (e - cx - 10.0).max(0.0) * s));
                crate::i18n::as_it_is(|| p.text_k(pm, &n, cx * s, cy * s, 11.0 * s, alpha(l.sub, dk), 0));
                bar(pm, cx, cy + 18.0, hw, v, alpha(if v >= 0.95 { l.danger } else { accent }, dk), alpha(l.track, dk), s);
            },
            Some(Card::Net) => {
                let (dn, up) = m.rate.unwrap_or((0.0, 0.0));
                let peak = m.net.iter().map(|n| n.0.max(n.1)).fold(1024.0, f32::max) * 1.15;
                for (i, (ic, name, now, col)) in [("arrow_downward", "Download", dn, accent), ("arrow_upward", "Upload", up, l.third)].into_iter().enumerate() {
                    let cy = top + 8.0 + i as f32 * 52.0;
                    p.text_k(pm, &icon(ic).to_string(), lx * s, cy * s, 14.0 * s, alpha(col, dk), 1);
                    let e = right(p, pm, &crate::cc::rate(now), lx + hw, cy, 12.0, alpha(text, dk), 5, s);
                    let n = p.fit(name, 11.0 * s, 0, (e - lx - 26.0).max(0.0) * s);
                    p.text_k(pm, &n, (lx + 18.0) * s, cy * s, 11.0 * s, alpha(l.sub, dk), 0);
                    let v = minute(m.net.iter().map(|n| if i == 0 { n.0 } else { n.1 }));
                    line(pm, &v, (lx, cy + 12.0, hw, 26.0), peak, 1.0, alpha(col, dk), false, s);
                }
                let speed = m.link.map_or("—".to_string(), |v| if v >= 1000 { format!("{} Gb/s", (v as f32 / 100.0).round() / 10.0) } else { format!("{v} Mb/s") });
                rows(p, pm, &l, (rx, top, hw), each, &[("Device", if m.iface.is_empty() { "—".into() } else { m.iface.clone() }), ("Speed", speed), ("Received", crate::cc::bytes(m.total.0)), ("Sent", crate::cc::bytes(m.total.1))], dk, s);
            }
        }
    }
    y += PAST + GAP;

    // ── the disk, the network ──
    if state.tall {
        let mo = &mut state.mo;
        let ip = crate::draw::pad_in(16.0, half, LOW, 14.0);
        let (hot_, on) = is(Card::Disk);
        card(pm, mo, &l, (x0, y, half, LOW), s, 4, hot_, on);
        hits.push((x0, y, half, LOW, Hit::Card(Card::Disk)));
        // (the one your files are on, else the system's)
        let d = live.disks.iter().find(|d| d.0 == "/home").or_else(|| live.disks.iter().find(|d| d.0 == "/")).or_else(|| live.disks.first());
        let v = d.map(|d| d.2 as f32 / d.1.max(1) as f32);
        let col = if v.is_some_and(|v| v >= 0.95) { l.danger } else { accent };
        let head = |p: &mut Painter, pm: &mut PixmapMut, x: f32, ic: &str, name: &str, col: Color, room: f32| {
            p.text_k(pm, &icon(ic).to_string(), x * s, (y + 20.0) * s, 17.0 * s, col, 1);
            let n = p.fit(name, 12.5 * s, 5, room * s);
            p.text_k(pm, &n, (x + 25.0) * s, (y + 20.0) * s, 12.5 * s, text, 5);
        };
        let x = x0 + ip;
        let e = right(p, pm, &v.map_or("—".to_string(), pct), x0 + half - ip, y + 20.0, 12.5, text, 5, s);
        head(p, pm, x, "hard_drive", "Storage", col, e - x - 33.0);
        if let Some(d) = d { let t = p.fit(&of(d.2, d.1), 11.0 * s, 0, (half - 2.0 * ip) * s); tnum(p, pm, &t, x * s, (y + 43.0) * s, 11.0 * s, l.sub, 0); }
        let k = mo.to(mid("sysv", 4), v.unwrap_or(0.0), 600.0, ease);
        bar(pm, x, y + 62.0, half - 2.0 * ip, k, col, l.track, s);
        let nx = x0 + half + GAP;
        let (hot_, on) = is(Card::Net);
        card(pm, mo, &l, (nx, y, half, LOW), s, 5, hot_, on);
        hits.push((nx, y, half, LOW, Hit::Card(Card::Net)));
        head(p, pm, nx + ip, "swap_vert", "Network", accent, half - 2.0 * ip - 25.0);
        let peak = live.m.net.iter().map(|n| n.0.max(n.1)).fold(1024.0, f32::max) * 1.15;
        let (dn, up) = live.m.rate.unwrap_or((0.0, 0.0));
        for (i, (ic, now, col)) in [("arrow_downward", dn, accent), ("arrow_upward", up, l.third)].into_iter().enumerate() {
            let cy = y + 43.0 + i as f32 * 20.0;
            p.text_k(pm, &icon(ic).to_string(), (nx + ip) * s, cy * s, 13.0 * s, col, 1);
            tnum(p, pm, &crate::cc::rate(now), (nx + ip + 18.0) * s, cy * s, 11.0 * s, text, 5);
            let v = minute(live.m.net.iter().map(|n| if i == 0 { n.0 } else { n.1 }));
            line(pm, &v, (nx + ip + 88.0, cy - 8.0, half - 2.0 * ip - 88.0, 16.0), peak, 1.0, col, false, s);
        }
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
    #[test]
    fn graphics_cards_are_named_as_people_say_them() {
        assert_eq!(short_gpu("Advanced Micro Devices, Inc. [AMD/ATI] Navi 48 [Radeon RX 9070/9070 XT/9070 GRE] (rev c0)"), "Radeon RX 9070");
        assert_eq!(short_gpu("NVIDIA Corporation AD107M [GeForce RTX 4060 Max-Q / Mobile] (rev a1)"), "GeForce RTX 4060 Max-Q");
        assert_eq!(short_gpu("Intel Corporation Raptor Lake-S GT1 [UHD Graphics 770]"), "UHD Graphics 770");
        assert_eq!(short_gpu(""), "");
        let list = "# list\n1.0.0\n7550,\tC0,\tAMD Radeon RX 9070 XT\n7550,\tC3,\tAMD Radeon RX 9070\n";
        assert_eq!((named_in(list, "7550", "c0").as_deref(), named_in(list, "7550", "c3").as_deref(), named_in(list, "7550", "c9")), (Some("RX 9070 XT"), Some("RX 9070"), None));
    }
    #[test]
    fn the_last_minute_is_always_a_minute() {
        assert!(minute(std::iter::empty()).is_empty());
        let v = minute([0.0, 0.4, 0.5].into_iter());
        assert_eq!((v.len(), v[0], v[58], v[59]), (60, 0.4, 0.4, 0.5));
        assert_eq!(minute((0..90).map(|i| i as f32)).last(), Some(&89.0));
    }
    #[test]
    fn the_cards_go_round_and_a_second_press_goes_back() {
        let mut s = State { tall: false, card: None, k: Tween::at(1.0), mo: Motion::default(), came: Instant::now(), feed: Arc::new(AtomicBool::new(false)) };
        s.press(Card::Gpu); assert_eq!(s.card, Some(Card::Gpu));
        s.press(Card::Gpu); assert_eq!(s.card, None);
        // (a small screen has no disk and no network to go to)
        s.step(-1); assert_eq!(s.card, Some(Card::Memory));
        s.step(1); assert_eq!(s.card, None);
    }
    #[test]
    fn points_grow_with_the_work() { assert_eq!((points(0.1), points(0.4), points(0.8)), (0.0, 1.0, 2.0)); }
}
