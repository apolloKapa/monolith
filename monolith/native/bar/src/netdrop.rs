//! The network's drop-down (#91, Alexbyxd's design): what you're connected with, the other two going
//! round it; its facts as cards, a click copies one (an address is dots till its eye is pressed); how much is coming in and going out; the
//! networks near (or the cables, or the Bluetooth devices). "More" is the control center's Network
//! page, where a password is typed and networks are forgotten.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::cc::{tnum, tnum_w};
use crate::draw::{mid, Motion, Painter, Tween};
use crate::glyphs::icon;
use crate::i18n::{tr, trf};
use crate::netpage::{Data, Dev, Facts};
use crate::sysdrop::{alpha, card, line, minute, right, Look};

pub const W: u32 = 520;
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const GAP: f32 = 8.0;
const HEAD: f32 = 36.0;
const HERO: f32 = 112.0;
const CARD: f32 = 52.0;
const FLOW: f32 = 66.0;
const TABS: f32 = 44.0;
const ROW: f32 = 38.0;
const ROWS: usize = 3;
const LIST: f32 = 38.0 + ROWS as f32 * ROW + 6.0;
const GRID: f32 = 3.0 * CARD + 2.0 * GAP;

/// how tall it is; not `tall`: without the list (a small screen; More has it)
pub fn h(tall: bool) -> u32 { (pad() * 2.0 + HEAD + HERO + GRID + FLOW + TABS + 4.0 * GAP + if tall { LIST + GAP } else { 0.0 }) as u32 }

pub const WIFI: usize = 0;
pub const WIRED: usize = 1;
pub const BT: usize = 2;
const KINDS: [(&str, &str); 3] = [("wifi", "Wi-Fi"), ("lan", "Ethernet"), ("bluetooth", "Bluetooth")];

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { More, Tab(usize), Switch, Copy(usize, String), /** a card's address seen, or dots again */ See(&'static str), Vpn, Row(String), Scan, SignIn }

/// what the menu remembers while it's open
pub struct State {
    pub tab: usize,
    pub tall: bool,
    pub data: Data,
    /// the network being joined, and what went wrong with the last one
    pub busy: Option<String>,
    pub error: Option<String>,
    pub scanning: bool,
    /// the card just copied
    pub copied: Option<(usize, Instant)>,
    /// the addresses to be seen, by their cards' names: none when it opens
    pub seen: Vec<&'static str>,
    /// the other tab's things coming in, where the tabs' highlight is
    k: Tween,
    at: Tween,
    pub mo: Motion,
    came: Instant,
    /// what goes round: since when, where its middle is
    t0: Instant,
    pub spot: (f32, f32),
    /// the menu as it was last drawn, without what goes round (laid on it many times a second)
    pub base: Option<Vec<u8>>,
    feed: Arc<AtomicBool>,
}

impl State {
    /// `feed`: true while it's open (netpage reads by it too)
    pub fn new(tall: bool, tab: usize, data: Data, feed: Arc<AtomicBool>) -> State {
        flow_read(feed.clone());
        State { tab, tall, data, busy: crate::netpage::pending(), error: None, scanning: false, copied: None, seen: Vec::new(), k: Tween::at(1.0), at: Tween::at(tab as f32), mo: Motion::default(),
            came: Instant::now() - Duration::from_secs(9), t0: Instant::now(), spot: (0.0, 0.0), base: None, feed }
    }
    pub fn to_tab(&mut self, t: usize) {
        if self.tab == t || t > BT { return; }
        self.tab = t;
        self.error = None;
        self.copied = None;
        self.k = Tween::at(0.0);
        self.k.go(1.0, crate::draw::ms(240.0), crate::draw::OUT_CUBIC);
        self.at.go(t as f32, crate::draw::ms(260.0), crate::draw::OUT_CUBIC);
    }
    pub fn see(&mut self, name: &'static str) { if self.seen.contains(&name) { self.seen.retain(|n| *n != name); } else { self.seen.push(name); } }
    pub fn step(&mut self, by: i32) { self.to_tab((self.tab as i32 + by).rem_euclid(3) as usize); }
    /// a second went by: new speeds
    pub fn ticked(&mut self) { self.came = Instant::now(); if self.copied.is_some_and(|c| c.1.elapsed() > Duration::from_millis(1400)) { self.copied = None; } }
    pub fn moving(&self) -> bool { self.mo.moving || self.k.moving() || self.at.moving() || self.slide() < 1.0 }
    fn slide(&self) -> f32 {
        let len = crate::draw::ms(500.0);
        if self.mo.instant || len <= 0.0 || crate::draw::reduced_motion() { return 1.0; }
        let u = 1.0 - (self.came.elapsed().as_secs_f32() / len).min(1.0);
        1.0 - u * u * u
    }
}
impl Drop for State { fn drop(&mut self) { self.feed.store(false, Ordering::Relaxed); } }

/// which tab it opens on: what you're connected with
pub fn first_tab(net: &str, d: &Data) -> usize {
    if net == "lan" { WIRED } else if net == "wifi" || !d.read || d.devices.iter().any(|v| v.kind == "wifi" && v.state != "unavailable") { WIFI } else { WIRED }
}

// ── how much goes by, for each device ──

#[derive(Clone, Default)]
struct Flow { last: Option<(Instant, u64, u64)>, rate: Option<(f32, f32)>, total: (u64, u64), hist: VecDeque<(f32, f32)> }
static FLOW_NOW: Mutex<Option<HashMap<String, Flow>>> = Mutex::new(None);

fn flow_step(f: &mut Flow, now: Instant, rx: u64, tx: u64) {
    if let Some((t, a, b)) = f.last {
        let dt = now.duration_since(t).as_secs_f32();
        // (the menu closed for a while: the minute starts anew, a line can't jump over it)
        if dt > 5.0 { f.hist.clear(); f.rate = None; }
        else if dt > 0.05 {
            let r = (rx.saturating_sub(a) as f32 / dt, tx.saturating_sub(b) as f32 / dt);
            f.rate = Some(r);
            f.hist.push_back(r);
            while f.hist.len() > 61 { f.hist.pop_front(); }
        }
    }
    f.last = Some((now, rx, tx));
    f.total = (rx, tx);
}

fn flow_read(feed: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let num = |dev: &str, f: &str| std::fs::read_to_string(format!("/sys/class/net/{dev}/statistics/{f}")).ok().and_then(|t| t.trim().parse::<u64>().ok());
        let mut n = 0u32;
        while feed.load(Ordering::Relaxed) {
            let devs: Vec<String> = std::fs::read_dir("/sys/class/net").map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|d| d != "lo").collect()).unwrap_or_default();
            if let Ok(mut g) = FLOW_NOW.lock() {
                let all = g.get_or_insert_with(HashMap::new);
                all.retain(|d, _| devs.contains(d));
                for d in &devs { if let (Some(rx), Some(tx)) = (num(d, "rx_bytes"), num(d, "tx_bytes")) { flow_step(all.entry(d.clone()).or_default(), Instant::now(), rx, tx); } }
            }
            // (the first look has nothing to compare with: another soon after)
            for _ in 0..if n == 0 { 4 } else { 10 } { if !feed.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
            n += 1;
        }
    });
}

// ── what it says ──

/// the device a tab is about
fn dev_of(d: &Data, tab: usize) -> Option<&Dev> {
    if tab == WIFI { return d.wifi_dev(); }
    let l = || d.devices.iter().filter(|v| v.kind == "ethernet");
    l().find(|v| v.state == "connected").or_else(|| l().next())
}
fn dash(t: &str) -> String { if t.is_empty() { "—".into() } else { t.into() } }
fn speed(mbit: u32) -> String { if mbit == 0 { "—".into() } else if mbit >= 1000 { format!("{} Gb/s", (mbit as f32 / 100.0).round() / 10.0) } else { format!("{mbit} Mb/s") } }

/// an address that isn't shown
pub const DOTS: &str = "•••••••";
/// a long address as two lines, broken after a colon or a comma near its middle
fn halves(t: &str) -> Option<(&str, &str)> {
    let at = t.char_indices().filter(|(_, c)| matches!(c, ':' | ',')).map(|(i, _)| i + 1).min_by_key(|i| i.abs_diff(t.len() / 2 + 1))?;
    Some((t[..at].trim(), t[at..].trim()))
}

/// one card: what it is, what it says, whether a click copies it (an address: hidden by dots)
struct Fact { icon: &'static str, name: &'static str, value: String, copy: bool }

fn facts(d: &Data, tab: usize, total: (u64, u64)) -> Vec<Fact> {
    let dev = dev_of(d, tab);
    let up = dev.is_some_and(|v| v.state.starts_with("connected"));
    let none = Facts::default();
    let f = dev.and_then(|v| d.facts.iter().find(|x| x.0 == v.name)).map_or(&none, |x| &x.1);
    let ip = dev.map(|v| d.ip(&v.name)).unwrap_or_default();
    let c = |icon, name, v: String| { let copy = !v.is_empty(); Fact { icon, name, value: dash(&v), copy } };
    let vpn = { let on: Vec<&str> = d.vpns.iter().filter(|v| v.active).map(|v| v.name.as_str()).collect();
        Fact { icon: "shield", name: "VPN", value: if d.vpns.is_empty() { "—".into() } else if on.is_empty() { tr("Off").into() } else { on.join(", ") }, copy: false } };
    let said = |v: String| Fact { icon: "", name: "", value: dash(&v), copy: false };
    let mut out = vec![c("lan", "Address", ip), c("hub", "Gateway", if up { f.gateway.clone() } else { String::new() }), c("dns", "DNS", if up { f.dns.join(", ") } else { String::new() })];
    if tab == WIFI {
        let n = d.active();
        out.push(Fact { icon: "network_wifi_3_bar", name: "Signal", ..said(n.map(|n| format!("{}%", n.strength)).unwrap_or_default()) });
        out.push(Fact { icon: "lock", name: "Security", ..said(n.map(|n| if n.security.is_empty() { tr("No password").to_string() } else { n.security.clone() }).unwrap_or_default()) });
        out.push(Fact { icon: "graphic_eq", name: "Band", ..said(n.filter(|n| !n.band.is_empty()).map(|n| if n.chan.is_empty() { format!("{} GHz", n.band) } else { format!("{} GHz · {}", n.band, n.chan) }).unwrap_or_default()) });
        out.push(Fact { icon: "speed", name: "Link speed", ..said(n.filter(|n| n.rate > 0).map(|n| speed(n.rate)).unwrap_or_default()) });
        out.push(c("memory", "MAC", f.mac.clone()));
    } else {
        out.push(Fact { icon: "speed", name: "Link speed", ..said(if up { speed(f.speed) } else { String::new() }) });
        out.push(c("memory", "MAC", f.mac.clone()));
        out.push(c("language", "IPv6", if up { f.ip6.clone() } else { String::new() }));
        out.push(Fact { icon: "arrow_downward", name: "Received", ..said(if up { crate::cc::bytes(total.0) } else { String::new() }) });
        out.push(Fact { icon: "arrow_upward", name: "Sent", ..said(if up { crate::cc::bytes(total.1) } else { String::new() }) });
    }
    out.push(vpn);
    out
}

/// the three lines beside what goes round: how it is, with what, where (`seen`: the address too)
fn lines(d: &Data, tab: usize, seen: bool) -> (String, String, String) {
    let join = |v: Vec<String>| v.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    if tab == BT {
        let n = d.bt.iter().filter(|b| b.connected).count();
        let what = d.bt.iter().filter(|b| b.connected).map(|b| b.name.clone()).collect::<Vec<_>>().join(", ");
        return if !d.bt_read { (tr("Looking…").into(), String::new(), String::new()) } else if !d.bt_adapter { (tr("No Bluetooth here").into(), String::new(), String::new()) }
            else if !d.bt_on { (tr("Bluetooth is off").into(), String::new(), String::new()) }
            else if n == 0 { (tr("Bluetooth is on").into(), tr("Nothing connected").into(), String::new()) }
            else { (tr("Connected").into(), if n == 1 { tr("1 device").into() } else { trf("{} devices", &[&n]) }, what) };
    }
    if !d.read { return (tr("Looking…").into(), String::new(), String::new()); }
    let Some(v) = dev_of(d, tab) else { return (tr(if tab == WIFI { "No Wi-Fi here" } else { "No network card here" }).into(), String::new(), String::new()) };
    let up = v.state.starts_with("connected");
    let how = if d.portal && up { tr("Sign in to go online") } else if up { tr("Connected") } else if v.state.starts_with("connecting") { tr("Connecting…") }
        else if tab == WIFI && !d.wifi_on { tr("Wi-Fi is off") } else if tab == WIRED && v.state == "unavailable" { tr("Cable unplugged") } else { tr("Not connected") };
    let with = if !up { String::new() } else if tab == WIFI { d.active().map_or(v.conn.clone(), |n| join(vec![n.ssid.clone(), format!("{}%", n.strength), n.security.clone()])) } else { v.conn.clone() };
    (how.into(), with, join(vec![v.name.clone(), if up && seen { d.ip(&v.name) } else { String::new() }]))
}

/// is a tab's thing on (its switch; what goes round is bright)
fn lit(d: &Data, tab: usize) -> bool {
    match tab { WIFI => d.wifi_on && d.wifi_dev().is_some_and(|v| v.state.starts_with("connected")), WIRED => dev_of(d, WIRED).is_some_and(|v| v.state.starts_with("connected")), _ => d.bt_on && d.bt.iter().any(|b| b.connected) }
}
fn switch(d: &Data, tab: usize) -> Option<bool> {
    match tab {
        WIFI => d.wifi_dev().map(|_| d.wifi_on),
        WIRED => dev_of(d, WIRED).filter(|v| v.state != "unavailable" && !v.state.contains("external")).map(|v| v.state.starts_with("connected")),
        _ => (d.bt_read && d.bt_adapter).then_some(d.bt_on),
    }
}

// ── what goes round ──

/// where one is on its way round at `t` seconds: across, down, how near (-1 behind … 1 in front)
fn round(t: f32, every: f32, r: f32, phase: f32) -> (f32, f32, f32) {
    let a = (t / every + phase) * std::f32::consts::TAU;
    // (the plane leans back 52°)
    (r * a.cos(), r * a.sin() * 0.6157, a.sin())
}

/// what you're connected with in the middle, the other two going round it. Nothing moves with
/// animations off
pub fn orbit(p: &mut Painter, pm: &mut PixmapMut, st: &State, s: f32) {
    let l = Look::of(p);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let still = crate::draw::reduced_motion() || !crate::draw::animations_on();
    let t = if still { 0.0 } else { st.t0.elapsed().as_secs_f32() };
    let (cx, cy) = st.spot;
    let bright = lit(&st.data, st.tab);
    let disc = |pm: &mut PixmapMut, x: f32, y: f32, r: f32, c: Color| { if let Some(path) = PathBuilder::from_circle(x * s, y * s, r * s) { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(c); pm.fill_path(&path, &q, FillRule::Winding, Transform::identity(), None); } };
    for r in [IN_R, OUT_R] {
        if let Some(path) = tiny_skia::Rect::from_xywh((cx - r) * s, (cy - r * 0.6157) * s, 2.0 * r * s, 2.0 * r * 0.6157 * s).and_then(PathBuilder::from_oval) {
            let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(alpha(l.text, 0.14));
            pm.stroke_path(&path, &q, &Stroke { width: s, ..Default::default() }, Transform::identity(), None);
        }
    }
    let others: Vec<usize> = (0..3).filter(|i| *i != st.tab).collect();
    let mut moons: Vec<(f32, f32, f32, usize)> = others.iter().enumerate().map(|(i, k)| { let (x, y, z) = if i == 0 { round(t, 7.6, IN_R, 0.12) } else { round(-t, 12.4, OUT_R, 0.42) }; (x, y, z, *k) }).collect();
    moons.sort_by(|a, b| a.2.total_cmp(&b.2));
    let moon = |p: &mut Painter, pm: &mut PixmapMut, m: &(f32, f32, f32, usize)| {
        let k = (m.2 + 1.0) / 2.0;
        let (sz, a) = (0.84 + 0.26 * k, 0.5 + 0.5 * k);
        disc(pm, cx + m.0, cy + m.1, 10.5 * sz, l.card);
        disc(pm, cx + m.0, cy + m.1, 10.5 * sz, alpha(l.text, 0.16 * a));
        crate::cc::glyph(p, pm, KINDS[m.3].0, cx + m.0, cy + m.1, 13.0 * sz, alpha(if lit(&st.data, m.3) { l.accent } else { l.sub }, a), s);
    };
    for m in moons.iter().filter(|m| m.2 < 0.0) { moon(p, pm, m); }
    if bright { for (r, a) in [(30.0, 0.07), (26.0, 0.12)] { disc(pm, cx, cy, r, alpha(l.accent, a)); } }
    disc(pm, cx, cy, 22.0, if bright { l.accent } else { l.over });
    crate::cc::glyph_f(p, pm, KINDS[st.tab].0, cx, cy, 23.0, if bright { on_accent } else { l.sub }, s, bright);
    for m in moons.iter().filter(|m| m.2 >= 0.0) { moon(p, pm, m); }
}
/// how far from its middle anything of it can be
pub const REACH: f32 = 62.0;
/// how far out the two go round
const IN_R: f32 = 34.0;
const OUT_R: f32 = 48.0;

// ── the menu ──

/// the menu at `progress`; `whole`: with what goes round (else that's laid on after)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, hover: Option<&Hit>, state: &mut State, whole: bool) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let l = Look::of(p);
    let (text, accent) = (l.text, l.accent);
    if !crate::joined::lay(pm) { crate::cc::edged(pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), l.edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 23.0 * s, s, accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 23.0 * s);
    let slide = state.slide();
    let (tab, at) = (state.tab, state.at.now());
    let dk = if state.mo.instant { 1.0 } else { state.k.now() };
    let rise = (1.0 - dk) * crate::draw::travel(8.0);
    let ease = crate::draw::OUT_CUBIC;
    let mut hits = Vec::new();
    let (x0, iw) = (pad(), wf - 2.0 * pad());
    let half = (iw - GAP) / 2.0;
    let d = state.data.clone();
    let flow = dev_of(&d, tab).and_then(|v| FLOW_NOW.lock().ok().and_then(|g| g.as_ref().and_then(|a| a.get(&v.name).cloned()))).unwrap_or_default();
    let (copied, busy, error, scanning, tall) = (state.copied.as_ref().map(|c| c.0), state.busy.clone(), state.error.clone(), state.scanning, state.tall);

    // ── its name, More ──
    let mut y = pad();
    {
        let mo = &mut state.mo;
        let cy = y + 14.0;
        p.text_k(pm, &icon(KINDS[tab].0).to_string(), (x0 + 4.0) * s, cy * s, 20.0 * s, accent, 1);
        let lw = p.width_k("More", 12.0 * s, 5) / s;
        let mw = lw + 18.0 + 6.0 + 26.0;
        let mx = x0 + iw - mw;
        let hk = mo.to(mid("netmore", 0), (hover == Some(&Hit::More)) as u8 as f32, 160.0, ease);
        Painter::pill(pm, mx * s, (cy - 15.0) * s, mw * s, 30.0 * s, 10.0 * s, crate::draw::lerp(l.card, l.over, hk));
        p.text_k(pm, "More", (mx + 13.0) * s, cy * s, 12.0 * s, text, 5);
        p.text_k(pm, &icon("arrow_forward").to_string(), (mx + 13.0 + lw + 6.0) * s, cy * s, 16.0 * s, l.sub, 1);
        hits.push((mx, cy - 15.0, mw, 30.0, Hit::More));
        let t = p.fit("Network", 14.0 * s, 5, (mx - x0 - 44.0) * s);
        p.text_k(pm, &t, (x0 + 32.0) * s, cy * s, 14.0 * s, text, 5);
    }
    y += HEAD;

    // ── how you're connected ──
    {
        card(pm, &mut state.mo, &l, (x0, y, iw, HERO), s, 90, false, false);
        let ip = crate::draw::pad_in(16.0, iw, HERO, 14.0);
        state.spot = (x0 + ip + 50.0, y + HERO / 2.0);
        if whole { orbit(p, pm, state, s); }
        let (tx, sw) = (x0 + ip + 120.0, switch(&d, tab));
        let mut r = x0 + iw - ip;
        if let Some(on) = sw { crate::cc::toggle(p, pm, r - 52.0, y + HERO / 2.0 - 16.0, on, s); hits.push((r - 52.0, y + HERO / 2.0 - 16.0, 52.0, 32.0, Hit::Switch)); r -= 66.0; }
        if d.portal && tab != BT && lit(&d, tab) {
            let lw = p.width_k("Sign in", 12.0 * s, 5) / s;
            let bw = lw + 26.0;
            Painter::pill(pm, (r - bw) * s, (y + HERO / 2.0 - 16.0) * s, bw * s, 32.0 * s, 10.0 * s, accent);
            p.text_k(pm, "Sign in", (r - bw + 13.0) * s, (y + HERO / 2.0) * s, 12.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0), 5);
            hits.push((r - bw, y + HERO / 2.0 - 16.0, bw, 32.0, Hit::SignIn));
            r -= bw + 12.0;
        }
        let (a, b, c) = lines(&d, tab, state.seen.contains(&"Address"));
        let (a, b, c, bad) = match (&busy, &error) { (Some(n), _) if tab == WIFI => (trf("Connecting to {}…", &[n]), String::new(), c, false), (_, Some(e)) => (a, b, tr(e).to_string(), true), _ => (a, b, c, false) };
        let room = (r - tx).max(20.0) * s;
        let n = 1 + !b.is_empty() as usize + !c.is_empty() as usize;
        let mut ty = y + HERO / 2.0 - (n - 1) as f32 * 11.0 + rise;
        crate::i18n::as_it_is(|| for (t, px, col, k) in [(a, 16.0, text, 5), (b, 12.5, text, 0), (c, 11.5, if bad { l.danger } else { l.sub }, 0)] {
            if t.is_empty() { continue; }
            let t = p.fit(&t, px * s, k, room);
            p.text_k(pm, &t, tx * s, ty * s, px * s, alpha(col, dk), k);
            ty += 22.0;
        });
    }
    y += HERO + GAP;

    // ── the facts, how much goes by (Bluetooth: its devices all the way down) ──
    if tab != BT {
        let cw = (iw - 2.0 * GAP) / 3.0;
        for (i, f) in facts(&d, tab, flow.total).into_iter().enumerate() {
            let (x, cy) = (x0 + (i % 3) as f32 * (cw + GAP), y + (i / 3) as f32 * (CARD + GAP));
            let hit = if f.copy { Some(Hit::Copy(i, f.value.clone())) } else if f.name == "VPN" && d.vpns.iter().any(|v| !v.external) { Some(Hit::Vpn) } else { None };
            let hot = hit.is_some() && hover == hit.as_ref();
            card(pm, &mut state.mo, &l, (x, cy, cw, CARD), s, 100 + i, hot, copied == Some(i));
            let ip = crate::draw::pad_in(16.0, cw, CARD, 12.0);
            // (an address: its eye in the corner, over the card's own click)
            let seen = !f.copy || state.seen.contains(&f.name);
            let sk = state.mo.to(mid("netseen", tab * 16 + i), seen as u8 as f32, 160.0, ease);
            let eye = if f.copy { 19.0 } else { 0.0 };
            let hk = state.mo.to(mid("netcopy", i), (hot && f.copy) as u8 as f32, 160.0, ease);
            // (each after the one before it when the tab turns)
            let a = ((dk * 1.6 - i as f32 * 0.07).clamp(0.0, 1.0)).max(if dk >= 1.0 { 1.0 } else { 0.0 });
            let good = f.name == "VPN" && d.vpns.iter().any(|v| v.active);
            p.text_k(pm, &icon(f.icon).to_string(), (x + ip) * s, (cy + 17.0) * s, 13.0 * s, alpha(if good { accent } else { l.sub }, a), 1);
            let name = p.fit(if copied == Some(i) { "Copied" } else { f.name }, 10.5 * s, 0, (cw - 2.0 * ip - 36.0 - eye) * s);
            p.text_k(pm, &name, (x + ip + 19.0) * s, (cy + 17.0) * s, 10.5 * s, alpha(if copied == Some(i) { accent } else { l.sub }, a), 0);
            if hk > 0.01 || copied == Some(i) { crate::cc::glyph(p, pm, if copied == Some(i) { "check" } else { "content_copy" }, x + cw - ip - 6.0 - eye, cy + 17.0, 13.0, alpha(if copied == Some(i) { accent } else { text }, hk.max((copied == Some(i)) as u8 as f32)), s); }
            if f.copy {
                let e = Hit::See(f.name);
                let ek = state.mo.to(mid("neteye", i), (hover == Some(&e)) as u8 as f32, 160.0, ease);
                crate::cc::glyph(p, pm, if seen { "visibility_off" } else { "visibility" }, x + cw - ip - 6.0, cy + 17.0, 14.0, alpha(crate::draw::lerp(l.sub, text, ek), a), s);
                hits.push((x + cw - ip - 20.0, cy + 2.0, 28.0, 29.0, e));
            }
            if sk < 1.0 { p.text_k(pm, DOTS, (x + ip) * s, (cy + 36.0) * s, 12.5 * s, alpha(l.sub, a * (1.0 - sk)), 5); }
            // (a long one a little smaller before it's cut; an IPv6 one or two DNS servers on two lines)
            let room = (cw - 2.0 * ip) * s;
            let full = tnum_w(p, &f.value, 12.5 * s, 5);
            let px = if full > room { (12.5 * room / full).max(10.0) } else { 12.5 };
            let ink = alpha(if good { accent } else if f.value == "—" { l.sub } else { text }, a * sk);
            let two = if f.copy && full * 10.0 / 12.5 > room { halves(&f.value) } else { None };
            let rows: Vec<(&str, f32, f32)> = match two { Some((u, v)) => { let w = tnum_w(p, u, 10.0 * s, 5).max(tnum_w(p, v, 10.0 * s, 5)); let px = (10.0 * room / w).clamp(8.0, 10.0); vec![(u, 31.0, px), (v, 42.0, px)] } None => vec![(f.value.as_str(), 36.0, px)] };
            if sk > 0.0 { crate::i18n::as_it_is(|| for (t, dy, px) in rows { let v = p.fit(t, px * s, 5, room); tnum(p, pm, &v, (x + ip) * s, (cy + dy) * s, px * s, ink, 5); }); }
            if let Some(h) = hit { hits.push((x, cy, cw, CARD, h)); }
        }
        y += GRID + GAP;
        let peak = flow.hist.iter().map(|n| n.0.max(n.1)).fold(1024.0, f32::max) * 1.15;
        let peak = state.mo.to(mid("nettop", tab), peak, 600.0, ease);
        for (i, (ic, name, now, col)) in [("arrow_downward", "Download", flow.rate.map(|r| r.0), accent), ("arrow_upward", "Upload", flow.rate.map(|r| r.1), l.third)].into_iter().enumerate() {
            let x = x0 + i as f32 * (half + GAP);
            card(pm, &mut state.mo, &l, (x, y, half, FLOW), s, 92 + i, false, false);
            let ip = crate::draw::pad_in(16.0, half, FLOW, 14.0);
            p.text_k(pm, &icon(ic).to_string(), (x + ip) * s, (y + 17.0) * s, 14.0 * s, alpha(col, dk), 1);
            let e = right(p, pm, &now.map_or("—".to_string(), |r| crate::cc::rate(r as f64)), x + half - ip, y + 17.0, 12.5, alpha(text, dk), 5, s);
            let n = p.fit(name, 11.0 * s, 0, (e - x - ip - 26.0).max(0.0) * s);
            p.text_k(pm, &n, (x + ip + 19.0) * s, (y + 17.0) * s, 11.0 * s, alpha(l.sub, dk), 0);
            let v = minute(flow.hist.iter().map(|n| if i == 0 { n.0 } else { n.1 }));
            line(pm, &v, (x + ip, y + 29.0, half - 2.0 * ip, 29.0), peak, slide, alpha(col, dk), false, s);
        }
        y += FLOW + GAP;
    }

    // ── the networks near, the cables, the devices ──
    let bt = tab == BT;
    let lh = match (bt, tall) { (true, true) => GRID + FLOW + LIST + 2.0 * GAP, (true, false) => GRID + FLOW + GAP, (_, true) => LIST, _ => 0.0 };
    if lh > 0.0 {
        card(pm, &mut state.mo, &l, (x0, y, iw, lh), s, 95, false, false);
        let ip = crate::draw::pad_in(16.0, iw, lh, 14.0);
        let (x, r) = (x0 + ip, x0 + iw - ip);
        let title = match tab { WIFI => "Networks nearby", WIRED => "Network cards", _ => "Devices" };
        let mut left = r;
        if (tab == WIFI && d.wifi_on && d.wifi_dev().is_some()) || (bt && d.bt_on) {
            let going = if bt { crate::netpage::discovering() } else { scanning };
            let t = if going { "Looking…" } else if bt { "Find new devices" } else { "Scan again" };
            let lw = p.width_k(t, 11.0 * s, 0) / s;
            let bw = lw + 40.0;
            let hk = state.mo.to(mid("netscan", 0), (hover == Some(&Hit::Scan)) as u8 as f32, 160.0, ease);
            Painter::pill(pm, (r - bw) * s, (y + 7.0) * s, bw * s, 26.0 * s, 9.0 * s, alpha(l.over, hk));
            p.text_k(pm, t, (r - bw + 10.0) * s, (y + 20.0) * s, 11.0 * s, alpha(l.sub, dk), 0);
            crate::cc::glyph(p, pm, if going { "progress_activity" } else { "refresh" }, r - 16.0, y + 20.0, 14.0, alpha(l.sub, dk), s);
            hits.push((r - bw, y + 7.0, bw, 26.0, Hit::Scan));
            left = r - bw - 8.0;
        }
        let t = p.fit(title, 12.0 * s, 5, (left - x).max(0.0) * s);
        p.text_k(pm, &t, x * s, (y + 20.0) * s, 12.0 * s, alpha(text, dk), 5);
        // (a row: its icon, its name, a word at its end; bright: in use)
        struct Row { icon: &'static str, name: String, word: String, lock: bool, on: bool, id: Option<String> }
        let rows: Vec<Row> = match tab {
            WIFI => d.nets.iter().map(|n| Row { icon: crate::netpage::bars(n.strength), name: n.ssid.clone(), lock: n.secure && !n.saved && !n.active, on: n.active, id: Some(n.ssid.clone()),
                word: if busy.as_deref() == Some(n.ssid.as_str()) { tr("Connecting…").into() } else if n.active { tr("Connected").into() } else if n.saved { tr("Saved").into() } else { String::new() } }).collect(),
            WIRED => d.devices.iter().filter(|v| v.kind == "ethernet").map(|v| { let up = v.state.starts_with("connected"); Row { icon: "lan", name: v.name.clone(), lock: false, on: up, id: None, word: crate::netpage::state_word(&v.state) } }).collect(),
            _ => d.bt.iter().map(|b| Row { icon: if b.connected { "bluetooth_connected" } else { "bluetooth" }, name: b.name.clone(), lock: false, on: b.connected, id: b.known.then(|| b.addr.clone()),
                word: if b.connected { b.battery.map_or(tr("Connected").to_string(), |v| format!("{} · {v}%", tr("Connected"))) } else if b.paired { tr("Paired").into() } else { tr("New").into() } }).collect(),
        };
        let fits = ((lh - 38.0 - 6.0) / ROW).floor() as usize;
        if rows.is_empty() {
            let t = match tab {
                WIFI if !d.read => "Looking…", WIFI if d.wifi_dev().is_none() => "No Wi-Fi here", WIFI if !d.wifi_on => "Wi-Fi is off", WIFI if !d.listed || scanning => "Looking…", WIFI => "No networks nearby",
                WIRED => "No network card here", _ if !d.bt_read => "Looking…", _ if !d.bt_adapter => "No Bluetooth here", _ if !d.bt_on => "Bluetooth is off", _ => "No devices yet" };
            let tw = p.width_k(t, 12.0 * s, 0) / s;
            p.text_k(pm, t, (x0 + (iw - tw) / 2.0) * s, (y + 38.0 + (lh - 44.0) / 2.0 - 6.0) * s, 12.0 * s, alpha(l.sub, dk), 0);
        }
        for (i, q) in rows.iter().take(fits).enumerate() {
            let ry = y + 38.0 + i as f32 * ROW + rise;
            let hit = q.id.clone().map(Hit::Row);
            let hk = state.mo.to(mid("netrow", i), (hit.is_some() && hover == hit.as_ref()) as u8 as f32, 140.0, ease);
            if hk > 0.01 { Painter::pill(pm, (x - 8.0) * s, (ry + 1.0) * s, (r - x + 16.0) * s, (ROW - 2.0) * s, 10.0 * s, alpha(l.over, hk)); }
            crate::cc::glyph_f(p, pm, q.icon, x + 9.0, ry + ROW / 2.0, 18.0, alpha(if q.on { accent } else { text }, dk), s, q.on);
            let mut end = r;
            if q.lock { crate::cc::glyph(p, pm, "lock", r - 7.0, ry + ROW / 2.0, 14.0, alpha(l.sub, dk), s); end -= 22.0; }
            if !q.word.is_empty() { let w = p.width_k(&q.word, 11.0 * s, 0) / s; crate::i18n::as_it_is(|| p.text_k(pm, &q.word, (end - w) * s, (ry + ROW / 2.0) * s, 11.0 * s, alpha(if q.on { accent } else { l.sub }, dk), 0)); end -= w + 10.0; }
            crate::i18n::as_it_is(|| { let n = p.fit(&q.name, 12.5 * s, if q.on { 5 } else { 0 }, (end - x - 28.0).max(20.0) * s); p.text_k(pm, &n, (x + 28.0) * s, (ry + ROW / 2.0) * s, 12.5 * s, alpha(text, dk), if q.on { 5 } else { 0 }); });
            if let Some(h) = hit { hits.push((x - 8.0, ry, r - x + 16.0, ROW, h)); }
        }
        y += lh + GAP;
    }

    // ── Wi-Fi, Ethernet, Bluetooth ──
    {
        let high = p.colors.m("secondary_container", (79, 79, 79), 1.0);
        Painter::pill(pm, x0 * s, y * s, iw * s, TABS * s, 14.0 * s, l.card);
        let seg = (iw - 8.0) / 3.0;
        Painter::pill(pm, (x0 + 4.0 + seg * at) * s, (y + 4.0) * s, seg * s, (TABS - 8.0) * s, 11.0 * s, high);
        for (i, (ic, name)) in KINDS.iter().enumerate() {
            let on = i == tab;
            let hk = state.mo.to(mid("nettab", i), (hover == Some(&Hit::Tab(i)) && !on) as u8 as f32, 160.0, ease);
            if hk > 0.01 { Painter::pill(pm, (x0 + 4.0 + seg * i as f32) * s, (y + 4.0) * s, seg * s, (TABS - 8.0) * s, 11.0 * s, alpha(l.over, hk * 0.7)); }
            let name = p.fit(name, 12.5 * s, 5, (seg - 40.0) * s);
            let lw = p.width_k(&name, 12.5 * s, if on { 5 } else { 0 }) / s;
            let cx = x0 + 4.0 + seg * i as f32 + (seg - 24.0 - lw) / 2.0;
            crate::cc::glyph_f(p, pm, ic, cx + 9.0, y + TABS / 2.0, 17.0, if on { text } else { l.sub }, s, on);
            p.text_k(pm, &name, (cx + 24.0) * s, (y + TABS / 2.0) * s, 12.5 * s, if on { text } else { l.sub }, if on { 5 } else { 0 });
            hits.push((x0 + 4.0 + seg * i as f32, y, seg, TABS, Hit::Tab(i)));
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
    use crate::netpage::{Net, Vpn};

    fn some() -> Data {
        let dev = |n: &str, k: &str, s: &str, c: &str| Dev { name: n.into(), kind: k.into(), state: s.into(), conn: c.into() };
        Data { read: true, wifi_on: true, listed: true, devices: vec![dev("eno1", "ethernet", "unavailable", ""), dev("wlan0", "wifi", "connected", "Home")], ips: vec![("wlan0".into(), "192.168.1.42".into())],
            nets: vec![Net { ssid: "Home".into(), strength: 78, secure: true, security: "WPA2".into(), active: true, saved: true, band: "5".into(), chan: "36".into(), dev: "wlan0".into(), rate: 866, ..Default::default() }, Net { ssid: "Cafe".into(), strength: 40, ..Default::default() }],
            facts: vec![("wlan0".into(), Facts { mac: "3C:22:FB:8A:1C:4E".into(), gateway: "192.168.1.1".into(), dns: vec!["192.168.1.1".into(), "1.1.1.1".into()], ..Default::default() })],
            vpns: vec![Vpn { name: "work".into(), uuid: "u".into(), active: false, external: false }], ..Default::default() }
    }

    #[test]
    fn it_says_what_is_there_and_a_dash_for_what_isnt() {
        let d = some();
        let v = |tab, name: &str| facts(&d, tab, (5 << 20, 0)).into_iter().find(|f| f.name == name).map(|f| (f.value, f.copy)).unwrap();
        assert_eq!(v(WIFI, "Address"), ("192.168.1.42".into(), true));
        assert_eq!(v(WIFI, "DNS"), ("192.168.1.1, 1.1.1.1".into(), true));
        assert_eq!((v(WIFI, "Signal").0, v(WIFI, "Security").0, v(WIFI, "Band").0, v(WIFI, "Link speed").0), ("78%".into(), "WPA2".into(), "5 GHz · 36".into(), "866 Mb/s".into()));
        // (no cable in: nothing made up, nothing to copy)
        assert_eq!((v(WIRED, "Address"), v(WIRED, "Received").0), (("—".into(), false), "—".into()));
        assert_eq!((facts(&d, WIFI, (0, 0)).len(), facts(&d, WIRED, (0, 0)).len()), (9, 9));
        assert_eq!((lit(&d, WIFI), lit(&d, WIRED), switch(&d, WIFI), switch(&d, WIRED), switch(&d, BT)), (true, false, Some(true), None, None));
        assert_eq!((speed(0), speed(866), speed(1000), speed(2500)), ("—".into(), "866 Mb/s".into(), "1 Gb/s".into(), "2.5 Gb/s".into()));
        assert_eq!((first_tab("lan", &d), first_tab("wifi", &d), first_tab("signal_disconnected", &d)), (WIRED, WIFI, WIFI));
    }

    #[test]
    fn addresses_are_dots_till_their_eye_is_pressed() {
        let d = some();
        let hid: Vec<&str> = [WIFI, WIRED].iter().flat_map(|t| facts(&d, *t, (0, 0))).filter(|f| f.copy).map(|f| f.name).collect();
        assert!(["Address", "Gateway", "DNS", "MAC"].iter().all(|n| hid.contains(n)) && !hid.contains(&"Signal"), "{hid:?}");
        assert_eq!((lines(&d, WIFI, false).2, lines(&d, WIFI, true).2), ("wlan0".into(), "wlan0 · 192.168.1.42".into()));
        let mut st = State::new(true, WIFI, d, Arc::new(AtomicBool::new(false)));
        assert!(st.seen.is_empty());
        st.see("MAC"); st.see("DNS"); st.see("MAC");
        assert_eq!(st.seen, vec!["DNS"]);
        assert_eq!(halves("2001:db8:1:2:3:4:5:6"), Some(("2001:db8:1:", "2:3:4:5:6")));
        assert_eq!((halves("192.168.1.1, 1.1.1.1"), halves("192.168.1.1")), (Some(("192.168.1.1,", "1.1.1.1")), None));
    }

    #[test]
    fn what_goes_by_is_told_a_second() {
        let (mut f, t) = (Flow::default(), Instant::now());
        flow_step(&mut f, t, 1000, 0);
        assert_eq!((f.rate, f.hist.len()), (None, 0));
        flow_step(&mut f, t + Duration::from_secs(2), 5000, 200);
        assert_eq!((f.rate, f.total), (Some((2000.0, 100.0)), (5000, 200)));
        // (opened again after a while: no line over the time between; a counter that began again: none)
        flow_step(&mut f, t + Duration::from_secs(60), 9000, 200);
        assert_eq!((f.rate, f.hist.len()), (None, 0));
        flow_step(&mut f, t + Duration::from_secs(61), 10, 200);
        assert_eq!(f.rate, Some((0.0, 0.0)));
    }

    #[test]
    fn what_goes_round_stays_in_its_box() {
        for i in 0..400 {
            for (every, r) in [(7.6, IN_R), (12.4, OUT_R)] {
                let (x, y, z) = round(i as f32 * 0.1, every, r, 0.3);
                assert!(x.abs() + 12.5 < REACH && y.abs() + 12.5 < REACH && (-1.0..=1.0).contains(&z));
            }
        }
    }
}
