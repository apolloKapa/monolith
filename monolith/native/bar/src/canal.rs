//! The sound menu (#93, Alexbyxd's Canal design): a ring of bars standing as high as the volume, what's
//! playing on and what's heard with, the devices to pick from, each app with its own level. The
//! levels are waves, and they move only while something plays. sound.rs reads and sets it all, and
//! has the menu there was before (bar.sound.menu "classic").

use std::time::Instant;

use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::{mid, Motion, Painter};
use crate::i18n::{as_it_is, tr, trf};
use crate::sound::{Data, Dev, Hit, Level};
use crate::sysdrop::{alpha, card, right, Look};

pub const W: u32 = 460;
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const GAP: f32 = 8.0;
const HERO: f32 = 134.0;
const MIC: f32 = 52.0;
const SLIDE: f32 = 38.0;
const ROW: f32 = 36.0;
const TITLE: f32 = 26.0;
const APP: f32 = 82.0;
const FOOT: f32 = 40.0;
const HINT: f32 = 22.0;
/// how much of the menu's top and bottom what scrolls fades away under
const FADE: f32 = 14.0;

/// the look picked in Settings (Bar → Layout & modules → Sound)
pub fn on() -> bool { crate::settings::get("bar.sound.menu").as_str() != Some("classic") }
/// how loud it can be set: 1, or 1.5 when that's allowed (audio.overdrive)
pub fn top() -> f32 { if crate::settings::get("audio.overdrive").as_bool() == Some(true) { 1.5 } else { 1.0 } }
/// where a step ends: not past the most there is, but a step up never brings a louder one down to it
pub fn step(now: f32, by: f32) -> f32 { (((now + by) * 100.0).round() / 100.0).clamp(0.0, top().max(now)) }

/// a level drawn over the menu each time it moves: a wave with its knob
#[derive(Clone, Copy, Debug)]
struct Wave { x: f32, y: f32, w: f32, to: f32, amp: f32, knob: f32, col: Color, track: Color, lift: f32 }

/// what the menu remembers while it's open
pub struct State {
    pub mo: Motion,
    /// the devices listed (None: as many as there are decides)
    outs: Option<bool>,
    ins: Option<bool>,
    /// how far it's scrolled, how far it can be, the tallest it may be
    pub scroll: f32,
    pub over: f32,
    room: f32,
    waves: Vec<Wave>,
    ring: Option<Ring>,
    /// how far the waves and the ring have come, and when that was last looked at
    phase: f32,
    seen: Instant,
    /// the menu as it was last drawn, without what moves (laid on it many times a second)
    pub base: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug)]
struct Ring { x: f32, y: f32, level: f32, amp: f32, col: Color, text: Color }

impl State {
    pub fn new(screen_h: i32) -> State {
        State { mo: Motion::default(), outs: None, ins: None, scroll: 0.0, over: 0.0, room: (screen_h as f32 - 90.0).clamp(360.0, 900.0), waves: Vec::new(), ring: None, phase: 0.0, seen: Instant::now(), base: None }
    }
    pub fn moving(&self) -> bool { self.mo.moving }
    /// something plays: the waves go on by themselves
    pub fn alive(&self) -> bool { self.waves.iter().any(|w| w.amp > 0.01) || self.ring.is_some_and(|r| r.amp > 0.01) }
    fn outs_open(&self, d: &Data) -> bool { d.picks() && self.outs.unwrap_or(d.sinks.len() <= 6 || d.current().is_none()) }
    fn ins_open(&self, d: &Data) -> bool { d.sources.len() > 1 && self.ins.unwrap_or(d.sources.len() <= 2) }
    pub fn toggle(&mut self, outputs: bool, d: &Data) { if outputs { self.outs = Some(!self.outs_open(d)); } else { self.ins = Some(!self.ins_open(d)); } }
    pub fn wheel(&mut self, by: f32) -> bool { let to = (self.scroll + by).clamp(0.0, self.over); let new = to != self.scroll; self.scroll = to; new }
}

// ── what it says ──

fn heard(d: &Data) -> bool { d.current().is_some_and(|c| !c.muted && c.vol > 0.0) }
/// this app is heard now
fn app_plays(d: &Data, i: usize) -> bool { heard(d) && d.streams.get(i).is_some_and(|s| !s.corked && !s.muted && s.vol > 0.0) }
/// anything is
pub fn plays(d: &Data) -> bool { (0..d.streams.len()).any(|i| app_plays(d, i)) }
pub fn vol_icon(v: f32, muted: bool) -> &'static str { if muted || v <= 0.001 { "volume_off" } else if v < 0.4 { "volume_down" } else { "volume_up" } }

// ── how tall it is ──

/// two side by side once there are more than three
fn cols(n: usize) -> usize { if n > 3 { 2 } else { 1 } }
fn list_h(n: usize, open: bool) -> f32 { if open { n.div_ceil(cols(n)) as f32 * ROW + 8.0 } else { 0.0 } }
struct Lay { out: f32, mic: f32, apps: f32, body: f32 }
fn lay(d: &Data, st: &State) -> Lay {
    let out = HERO + SLIDE + 8.0 + list_h(d.sinks.len(), st.outs_open(d));
    let mic = if d.source.is_some() { MIC + SLIDE + 8.0 + list_h(d.sources.len(), st.ins_open(d)) } else { 0.0 };
    let apps = if d.streams.is_empty() { 0.0 } else { TITLE + d.streams.len() as f32 * (APP + GAP) - GAP };
    let body = out + if d.basic { HINT } else { 0.0 } + if mic > 0.0 { GAP + mic } else { 0.0 } + if apps > 0.0 { GAP + apps } else { 0.0 };
    Lay { out, mic, apps, body }
}
pub fn height(d: &Data, st: &State) -> u32 { (lay(d, st).body + 2.0 * pad() + GAP + FOOT).min(st.room).ceil() as u32 }

// ── what moves ──

fn fill(pm: &mut PixmapMut, path: Option<tiny_skia::Path>, c: Color) {
    if let Some(p) = path { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(c); pm.fill_path(&p, &q, FillRule::Winding, Transform::identity(), None); }
}
fn line(pm: &mut PixmapMut, pb: PathBuilder, c: Color, w: f32) {
    if let Some(p) = pb.finish() { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(c); pm.stroke_path(&p, &q, &Stroke { width: w, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None); }
}

/// one level: the wave as far as it's set, the rest of it faint, the knob between
fn wave(pm: &mut PixmapMut, w: &Wave, phase: f32, s: f32) {
    const LEN: f32 = 34.0;
    let (hi, amp) = (w.to.clamp(0.0, 1.0) * w.w, 3.6 * w.amp);
    let at = |x: f32| w.y + amp * ((x - phase) * std::f32::consts::TAU / LEN).sin() * (x / 8.0).min((w.w - x) / 8.0).clamp(0.0, 1.0);
    let part = |pm: &mut PixmapMut, a: f32, b: f32, c: Color| {
        if b - a < 0.5 { return; }
        let mut pb = PathBuilder::new();
        pb.move_to((w.x + a) * s, at(a) * s);
        // (a straight one is one line)
        let mut x = a;
        while amp > 0.05 && x + 2.0 < b { x += 2.0; pb.line_to((w.x + x) * s, at(x) * s); }
        pb.line_to((w.x + b) * s, at(b) * s);
        line(pm, pb, c, 4.0 * s);
    };
    let gap = w.knob + 4.0;
    part(pm, (hi + gap).min(w.w), w.w, w.track);
    part(pm, 0.0, (hi - gap).max(0.0), w.col);
    let r = w.knob + 1.5 * w.lift;
    fill(pm, PathBuilder::from_circle((w.x + hi) * s, w.y * s, r * s), w.col);
}

/// how many bars stand round it, how wide the ring is, how high a full one
const BARS: usize = 32;
const RAD: f32 = 51.0;
const TALL: f32 = 64.0;
/// how far the plane leans towards you (17°)
const LEAN: f32 = 0.2924;
/// one bar at `turn` of the whole ring: across, down, how near (-1 … 1), how high with the wave
fn bar(i: usize, turn: f32, level: f32, amp: f32, phase: f32) -> (f32, f32, f32, f32) {
    let k = i as f32 / BARS as f32;
    let a = (k + turn) * std::f32::consts::TAU;
    let wave = (k * 6.0 * std::f32::consts::TAU - phase).sin();
    let h = (level.min(1.12) * TALL + amp * wave * (3.0 + 7.0 * level.min(1.0))).max(2.0);
    (RAD * a.cos(), RAD * a.sin() * LEAN, a.sin(), h)
}

fn ring(pm: &mut PixmapMut, r: &Ring, phase: f32, s: f32) {
    // (a turn in 18 s, a wave round it in 3)
    let (turn, wv) = (phase / 40.0 / 18.0, phase / 40.0 / 3.0 * std::f32::consts::TAU);
    let oval = |y: f32, k: f32| tiny_skia::Rect::from_xywh((r.x - RAD * k) * s, (y - RAD * k * LEAN) * s, 2.0 * RAD * k * s, 2.0 * RAD * k * LEAN * s).and_then(PathBuilder::from_oval);
    for (k, a) in [(1.16, 0.05), (1.04, 0.09)] { fill(pm, oval(r.y, k), alpha(r.col, a)); }
    let mut bars: Vec<(f32, f32, f32, f32, bool)> = (0..BARS).map(|i| { let (x, y, z, h) = bar(i, turn, r.level, r.amp, wv); (x, y, z, h, h > r.level.min(1.12) * TALL + 0.6 * r.amp * (3.0 + 7.0 * r.level.min(1.0))) }).collect();
    bars.sort_by(|a, b| a.2.total_cmp(&b.2));
    let one = |pm: &mut PixmapMut, b: &(f32, f32, f32, f32, bool)| {
        let near = (b.2 + 1.0) / 2.0;
        // (seen from its side at the ring's ends)
        let w = 1.6 + 3.0 * b.2.abs();
        let c = crate::draw::lerp(r.col, r.text, if b.4 { 0.45 * r.amp } else { 0.0 });
        let mut pb = PathBuilder::new();
        let foot = r.y + b.1 - w / 2.0;
        pb.move_to((r.x + b.0) * s, foot * s);
        pb.line_to((r.x + b.0) * s, (foot - (b.3 - w).max(0.1)) * s);
        line(pm, pb, alpha(c, 0.30 + 0.62 * near), w * s);
    };
    for b in bars.iter().filter(|b| b.2 < 0.0) { one(pm, b); }
    // (the level itself, a sheet of light the waves go through)
    let top = r.y - r.level.min(1.12) * TALL;
    fill(pm, oval(top, 1.0), alpha(r.col, 0.13));
    if let Some(p) = oval(top, 1.0) { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(alpha(r.text, 0.30)); pm.stroke_path(&p, &q, &Stroke { width: s, ..Default::default() }, Transform::identity(), None); }
    for b in bars.iter().filter(|b| b.2 >= 0.0) { one(pm, b); }
}

/// what moves, laid on the menu; the boxes it's in (logical)
pub fn live(canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Vec<(f32, f32, f32, f32)> {
    let still = crate::draw::reduced_motion() || !crate::draw::animations_on();
    let dt = st.seen.elapsed().as_secs_f32().min(0.1);
    st.seen = Instant::now();
    // (40 across a second. It goes slower as it goes flat, and stops there)
    if !still { st.phase = (st.phase + dt * 40.0 * st.waves.iter().map(|w| w.amp).chain(st.ring.map(|r| r.amp)).fold(0.0, f32::max)) % (40.0 * 18.0 * 34.0); }
    // (what's scrolled off ends where the menu's part that scrolls does)
    let (y0, y1) = if st.over > 0.0 { (((pad() - 4.0) * s) as u32, (((h as f32 / s) - pad() - FOOT - GAP + 4.0) * s) as u32) } else { (0, h) };
    let row = w as usize * 4;
    let Some(mut pm) = canvas.get_mut(y0 as usize * row..y1 as usize * row).and_then(|c| PixmapMut::from_bytes(c, w, y1 - y0)) else { return Vec::new() };
    let up = y0 as f32 / s;
    let mut at = Vec::new();
    if let Some(r) = st.ring { ring(&mut pm, &Ring { y: r.y - up, ..r }, st.phase, s); at.push((r.x - RAD - 12.0, r.y - TALL * 1.12 - RAD * LEAN - 14.0, 2.0 * RAD + 24.0, TALL * 1.12 + 2.0 * RAD * LEAN + 28.0)); }
    for v in &st.waves { wave(&mut pm, &Wave { y: v.y - up, ..*v }, st.phase, s); at.push((v.x - 12.0, v.y - 12.0, v.w + 24.0, 24.0)); }
    at
}

// ── the menu ──

/// a level's row: its wave (laid on after), the number at the right; its box
#[allow(clippy::too_many_arguments)]
fn level(p: &mut Painter, pm: &mut PixmapMut, st: &mut State, l: &Look, key: u64, (x, y, w): (f32, f32, f32), s: f32, ic: Option<&str>, v: f32, muted: bool, moves: bool, held: bool, hot: bool) -> (f32, f32, f32, f32) {
    let top = top();
    let over = v > 1.005;
    let col = if muted { alpha(l.text, 0.40) } else if over { l.danger } else { l.accent };
    let label = format!("{}%", (v * 100.0).round());
    // (wavy lines off, Settings → Appearance: the thick track every other level has then)
    if !crate::draw::look().wavy { crate::cc::thick(p, pm, x, y + 5.0, w, SLIDE - 12.0, s, ic.unwrap_or(vol_icon(v, muted)), v / top, muted, &label); return (x, y, w, SLIDE); }
    let (my, mut x0) = (y + SLIDE / 2.0, x);
    if let Some(i) = ic { crate::cc::glyph_f(p, pm, i, x + 11.0, my, 20.0, if muted { l.sub } else { l.text }, s, true); x0 += 34.0; }
    // (the output's own is the big one over it)
    let said = key == mid("snlv", 0) & !3;
    if !said { right(p, pm, &label, x + w, my, 12.0, if over && !muted { l.danger } else if muted { l.sub } else { l.text }, 5, s); }
    let ww = x + w - if said { 7.0 } else { 50.0 } - x0;
    // (held, it's where the pointer is; set from elsewhere, it glides there)
    let to = (v / top).clamp(0.0, 1.0);
    let to = if held { st.mo.set(key, to); to } else { st.mo.to(key, to, 260.0, crate::draw::OUT_CUBIC) };
    let amp = st.mo.to(key ^ 1, moves as u8 as f32, 420.0, crate::draw::OUT_CUBIC);
    let lift = st.mo.to(key ^ 2, (hot || held) as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
    // (past a full one: where 100 % is)
    if top > 1.0 { Painter::pill(pm, (x0 + ww / top - 0.75) * s, (my - 9.0) * s, 1.5 * s, 18.0 * s, 0.75 * s, alpha(l.text, 0.22)); }
    st.waves.push(Wave { x: x0, y: my, w: ww, to, amp, knob: 6.5, col, track: alpha(l.text, 0.16), lift });
    (x0, y, ww, SLIDE)
}

/// a square button with an icon
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, l: &Look, key: u64, (x, y, side): (f32, f32, f32), s: f32, ic: &str, on: bool, hot: bool) {
    let hk = mo.to(key, hot as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
    let ok = mo.to(key ^ 1, on as u8 as f32, 180.0, crate::draw::OUT_CUBIC);
    let base = crate::draw::lerp(l.over, crate::draw::lerp(l.over, l.text, 0.10), hk);
    Painter::pill(pm, x * s, y * s, side * s, side * s, 11.0 * s, crate::draw::lerp(base, l.danger, ok * (0.86 + 0.14 * hk)));
    let ink = crate::draw::lerp(l.text, p.colors.m("on_error", (40, 0, 0), 1.0), ok);
    if !ic.is_empty() { crate::cc::glyph_f(p, pm, ic, x + side / 2.0, y + side / 2.0, side * 0.52, ink, s, true); }
}

/// the button a list folds with: its chevron turns over (the icons have only an arrow up)
#[allow(clippy::too_many_arguments)]
fn fold(p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, l: &Look, key: u64, b: (f32, f32, f32), s: f32, open: bool, hot: bool) {
    button(p, pm, mo, l, key, b, s, "", false, hot);
    let k = mo.to(key ^ 2, if open { -1.0 } else { 1.0 }, 200.0, crate::draw::OUT_CUBIC);
    let (cx, cy) = (b.0 + b.2 / 2.0, b.1 + b.2 / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to((cx - 5.0) * s, (cy - 2.5 * k) * s);
    pb.line_to(cx * s, (cy + 2.5 * k) * s);
    pb.line_to((cx + 5.0) * s, (cy - 2.5 * k) * s);
    line(pm, pb, l.text, 2.0 * s);
}

pub struct View<'a> { pub data: &'a Data, pub hover: Option<Hit>, pub drag: Option<(Level, f32)>, pub no_mixer: bool }

/// the menu at `progress`; `whole`: with what moves (else that's laid on after)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View, st: &mut State, whole: bool) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    st.waves.clear();
    st.ring = None;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let l = Look::of(p);
    let d = v.data;
    let la = lay(d, st);
    let (x0, iw) = (pad(), wf - 2.0 * pad());
    let foot = hf - pad() - FOOT;
    let (from, till) = (pad(), foot - GAP);
    st.over = (la.body - (till - from)).max(0.0);
    if st.over < 1.0 { st.over = 0.0; }
    st.scroll = st.scroll.clamp(0.0, st.over);
    {
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        let pm = &mut pm;
        if !crate::joined::lay(pm) { crate::cc::edged(pm, 0.0, 0.0, wf, hf, 24.0, s, p.colors.drop_fill(), l.edge); }
        let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
        crate::finish::panel(pm, bx, by, bw, bh, 23.0 * s, s, l.accent);
        crate::finish::glass_pane(pm, bx, by, bw, bh, 23.0 * s);
    }
    let under = (st.over > 0.0).then(|| canvas.to_vec());
    let mut hits = Vec::new();
    {
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        body(p, &mut pm, s, v, st, &l, &la, (x0, from - st.scroll, iw), &mut hits);
    }
    if whole { live(canvas, w, h, s, st); }
    // (what's scrolled off, away: the menu's own back there again, softly where it begins)
    if let Some(u) = under {
        let row = w as usize * 4;
        for y in 0..h as usize {
            let ly = y as f32 / s;
            let k = (if st.scroll > 0.5 { (ly - (from - 4.0)) / FADE } else { (ly - (from - 4.0)) * 9.0 }).min(if st.scroll < st.over - 0.5 { (till + 4.0 - ly) / FADE } else { (till + 4.0 - ly) * 9.0 }).clamp(0.0, 1.0);
            if k >= 1.0 { continue; }
            let k = (k * 256.0) as u32;
            for (a, b) in canvas[y * row..(y + 1) * row].iter_mut().zip(&u[y * row..(y + 1) * row]) { *a = ((*a as u32 * k + *b as u32 * (256 - k)) >> 8) as u8; }
        }
        hits.retain_mut(|t: &mut (f32, f32, f32, f32, Hit)| { let (a, b) = (t.1.max(from), (t.1 + t.3).min(till)); t.1 = a; t.3 = b - a; t.3 > 4.0 });
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let pm = &mut pm;
    // more sound settings (the full mixer): always in reach
    {
        let hk = st.mo.to(mid("snmore", 0), (v.hover == Some(Hit::More)) as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
        Painter::pill(pm, x0 * s, foot * s, iw * s, FOOT * s, 12.0 * s, alpha(l.over, hk));
        let t = p.fit(if v.no_mixer { "No mixer app found. Install pavucontrol or pwvucontrol." } else { "More sound settings" }, 12.0 * s, 0, (iw - 42.0) * s);
        let tw = p.width_k(&t, 12.0 * s, 0) / s;
        let cx = x0 + (iw - 26.0 - tw) / 2.0;
        crate::cc::glyph(p, pm, "tune", cx + 9.0, foot + FOOT / 2.0, 18.0, l.sub, s);
        p.text_k(pm, &t, (cx + 26.0) * s, (foot + FOOT / 2.0) * s, 12.0 * s, l.sub, 0);
        hits.push((x0, foot, iw, FOOT, Hit::More));
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// the devices to pick from: a dot on the one in use
#[allow(clippy::too_many_arguments)]
fn devices(p: &mut Painter, pm: &mut PixmapMut, st: &mut State, l: &Look, all: &[Dev], cur: Option<&str>, (x, y, w): (f32, f32, f32), s: f32, hover: Option<Hit>, hit: fn(usize) -> Hit, tag: &str, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let n = cols(all.len());
    let cw = (w - (n as f32 - 1.0) * 6.0) / n as f32;
    for (i, v) in all.iter().enumerate() {
        let (bx, by) = (x + (i % n) as f32 * (cw + 6.0), y + (i / n) as f32 * ROW);
        let on = cur == Some(v.name.as_str());
        let ok = st.mo.to(mid(tag, i), on as u8 as f32, 200.0, crate::draw::OUT_CUBIC);
        let hk = st.mo.to(mid(tag, i) ^ 1, (hover == Some(hit(i))) as u8 as f32, 160.0, crate::draw::OUT_CUBIC);
        let back = (ok * 0.9).max(hk * 0.6);
        if back > 0.01 { Painter::pill(pm, bx * s, (by + 1.0) * s, cw * s, (ROW - 2.0) * s, 11.0 * s, alpha(l.over, back)); }
        let my = by + ROW / 2.0;
        for (r, c) in [(7.5, crate::draw::lerp(alpha(l.sub, 0.8), l.accent, ok)), (6.0, crate::draw::lerp(l.card, l.over, back)), (3.6 * ok, l.accent)] { if r > 0.2 { fill(pm, PathBuilder::from_circle((bx + 16.0) * s, my * s, r * s), c); } }
        crate::cc::glyph_f(p, pm, v.icon, bx + 38.0, my, 17.0, crate::draw::lerp(l.sub, l.accent, ok), s, on);
        let mut end = bx + cw - 10.0;
        // (one under another: room to say how it's connected)
        if n == 1 && !v.kind.is_empty() { let k = tr(v.kind); let kw = p.width_k(k, 11.0 * s, 0) / s; p.text_k(pm, k, (end - kw) * s, my * s, 11.0 * s, l.sub, 0); end -= kw + 10.0; }
        let name = as_it_is(|| p.fit(&v.desc, 12.0 * s, if on { 5 } else { 0 }, (end - bx - 54.0).max(12.0) * s));
        as_it_is(|| p.text_k(pm, &name, (bx + 54.0) * s, my * s, 12.0 * s, l.text, if on { 5 } else { 0 }));
        hits.push((bx, by + 1.0, cw, ROW - 2.0, hit(i)));
    }
}

#[allow(clippy::too_many_arguments)]
fn body(p: &mut Painter, pm: &mut PixmapMut, s: f32, v: &View, st: &mut State, l: &Look, la: &Lay, (x0, mut y, iw): (f32, f32, f32), hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let d = v.data;
    let now = |lv: Level, is: f32| match v.drag { Some((k, x)) if k == lv => x, _ => is };
    let held = |lv: Level| v.drag.is_some_and(|k| k.0 == lv);
    let ip = crate::draw::pad_in(16.0, iw, HERO, 14.0);
    let (x, r) = (x0 + ip, x0 + iw - ip);

    // ── what it plays on ──
    {
        let cur = d.current();
        let muted = cur.is_some_and(|c| c.muted);
        let vol = now(Level::Out, cur.map_or(0.0, |c| c.vol));
        let playing = plays(d);
        card(pm, &mut st.mo, l, (x0, y, iw, la.out), s, 80, false, false);
        let over = vol > 1.005;
        let col = if cur.is_none() || muted { l.sub } else if over { l.danger } else { l.accent };
        let lk = mid("snring", 0);
        let lv = if held(Level::Out) { st.mo.set(lk, vol); vol } else { st.mo.to(lk, vol, 320.0, crate::draw::OUT_CUBIC) };
        let amp = st.mo.to(lk ^ 1, playing as u8 as f32, 420.0, crate::draw::OUT_CUBIC);
        st.ring = Some(Ring { x: x + RAD + 6.0, y: y + HERO - 28.0, level: lv, amp, col, text: l.text });
        let tx = x + 2.0 * RAD + 26.0;
        let mut bx = r;
        if cur.is_some() {
            bx -= 38.0;
            button(p, pm, &mut st.mo, l, mid("snmute", 0), (bx, y + 14.0, 38.0), s, if muted { "volume_off" } else { "volume_up" }, muted, v.hover == Some(Hit::Mute));
            hits.push((bx, y + 14.0, 38.0, 38.0, Hit::Mute));
        }
        if d.picks() {
            bx -= 44.0;
            let open = st.outs_open(d);
            fold(p, pm, &mut st.mo, l, mid("snouts", 0), (bx, y + 14.0, 38.0), s, open, v.hover == Some(Hit::Outputs));
            hits.push((bx, y + 14.0, 38.0, 38.0, Hit::Outputs));
        }
        crate::cc::tnum(p, pm, &if cur.is_some() { format!("{}%", (vol * 100.0).round()) } else { "—".into() }, tx * s, (y + 36.0) * s, 31.0 * s, if muted { l.sub } else if over { l.danger } else { l.text }, 5);
        let name = match cur { Some(c) => as_it_is(|| p.fit(&c.desc, 13.5 * s, 5, (r - tx) * s)), None => p.fit("No output", 13.5 * s, 5, (r - tx) * s) };
        as_it_is(|| p.text_k(pm, &name, tx * s, (y + 76.0) * s, 13.5 * s, l.text, 5));
        let how = if cur.is_none() { if d.sinks.is_empty() { "No sound device found" } else { "Pick one below" } } else if muted { "Muted" } else if playing { "Playing here" } else { "Nothing is playing" };
        let kind = cur.map_or("", |c| c.kind);
        let how = if kind.is_empty() { tr(how).to_string() } else { format!("{} · {}", tr(how), tr(kind)) };
        let how = as_it_is(|| p.fit(&how, 11.5 * s, 0, (r - tx) * s));
        as_it_is(|| p.text_k(pm, &how, tx * s, (y + 96.0) * s, 11.5 * s, if muted { l.danger } else { l.sub }, 0));
        let sy = y + HERO;
        if cur.is_some() {
            let b = level(p, pm, st, l, mid("snlv", 0) & !3, (x, sy, r - x), s, Some(vol_icon(vol, muted)), vol, muted, playing, held(Level::Out), v.hover == Some(Hit::Level(Level::Out)));
            hits.push((x, sy, 32.0, SLIDE, Hit::Icon(Level::Out)));
            hits.push((b.0, b.1, b.2, b.3, Hit::Level(Level::Out)));
        }
        if st.outs_open(d) { devices(p, pm, st, l, &d.sinks, d.sink.as_deref(), (x - 6.0, sy + SLIDE + 6.0, r - x + 12.0), s, v.hover, Hit::Device, "snout", hits); }
        y += la.out;
    }
    // (read without pactl: what it would add, said once (#942))
    if d.basic {
        let t = p.fit(if crate::audio::pactl() { "Start pipewire-pulse to switch outputs and set app volumes" } else { "Install pactl to switch outputs and set app volumes" }, 11.0 * s, 0, (iw - 12.0) * s);
        p.text_k(pm, &t, (x0 + 6.0) * s, (y + 14.0) * s, 11.0 * s, l.sub, 0);
        y += HINT;
    }

    // ── what it's heard with ──
    if let Some(m) = &d.source {
        y += GAP;
        card(pm, &mut st.mo, l, (x0, y, iw, la.mic), s, 81, false, false);
        let mut bx = r - 34.0;
        button(p, pm, &mut st.mo, l, mid("snmute", 1), (bx, y + 11.0, 34.0), s, if m.muted { "mic_off" } else { "mic" }, m.muted, v.hover == Some(Hit::MicMute));
        hits.push((bx, y + 11.0, 34.0, 34.0, Hit::MicMute));
        if d.sources.len() > 1 {
            bx -= 40.0;
            let open = st.ins_open(d);
            fold(p, pm, &mut st.mo, l, mid("snouts", 1), (bx, y + 11.0, 34.0), s, open, v.hover == Some(Hit::Inputs));
            hits.push((bx, y + 11.0, 34.0, 34.0, Hit::Inputs));
        }
        let room = (bx - 10.0 - x) * s;
        let name = as_it_is(|| p.fit(&m.desc, 13.0 * s, 5, room));
        as_it_is(|| p.text_k(pm, &name, x * s, (y + 21.0) * s, 13.0 * s, l.text, 5));
        let how = p.fit(if m.muted { "Microphone muted" } else if d.listening { "Microphone in use" } else { "Microphone" }, 11.0 * s, 0, room);
        p.text_k(pm, &how, x * s, (y + 38.0) * s, 11.0 * s, if m.muted { l.danger } else if d.listening { l.accent } else { l.sub }, 0);
        let vol = now(Level::Mic, m.vol);
        let b = level(p, pm, st, l, mid("snlv", 1) & !3, (x, y + MIC, r - x), s, Some(if m.muted { "mic_off" } else { "mic" }), vol, m.muted, d.listening && !m.muted && vol > 0.0, held(Level::Mic), v.hover == Some(Hit::Level(Level::Mic)));
        hits.push((x, y + MIC, 32.0, SLIDE, Hit::Icon(Level::Mic)));
        hits.push((b.0, b.1, b.2, b.3, Hit::Level(Level::Mic)));
        if st.ins_open(d) { devices(p, pm, st, l, &d.sources, Some(m.name.as_str()), (x - 6.0, y + MIC + SLIDE + 6.0, r - x + 12.0), s, v.hover, Hit::Source, "snin", hits); }
        y += la.mic;
    }

    // ── the apps ──
    if la.apps > 0.0 {
        y += GAP;
        p.text_k(pm, "Apps", (x0 + 6.0) * s, (y + 12.0) * s, 12.0 * s, l.sub, 5);
        if d.streams.len() > 1 { let t = trf("{} apps", &[&d.streams.len()]); let tw = p.width_k(&t, 11.0 * s, 0) / s; as_it_is(|| p.text_k(pm, &t, (x0 + iw - 6.0 - tw) * s, (y + 12.0) * s, 11.0 * s, l.sub, 0)); }
        y += TITLE;
        for (i, a) in d.streams.iter().enumerate() {
            let lv = Level::App(a.index);
            let key = mid("snapp", a.index as usize) & !3;
            card(pm, &mut st.mo, l, (x0, y, iw, APP), s, 82 + i, false, false);
            let cy = y + 24.0;
            let px = (26.0 * s).round() as u32;
            match (!a.icon.is_empty()).then(|| crate::dock::icon_by_id(&a.icon, px)).flatten() {
                Some(ic) => crate::draw::blit_over(pm, &ic, (x * s).round() as i32, ((cy - 13.0) * s).round() as i32, None),
                None => { Painter::pill(pm, x * s, (cy - 13.0) * s, 26.0 * s, 26.0 * s, 9.0 * s, l.over); crate::cc::glyph(p, pm, "graphic_eq", x + 13.0, cy, 16.0, l.accent, s); }
            }
            let bx = r - 30.0;
            button(p, pm, &mut st.mo, l, key ^ 0x5000, (bx, cy - 15.0, 30.0), s, if a.muted { "volume_off" } else { "volume_up" }, a.muted, v.hover == Some(Hit::Icon(lv)));
            hits.push((bx, cy - 15.0, 30.0, 30.0, Hit::Icon(lv)));
            let (tx, two) = (x + 36.0, !a.media.is_empty() && a.media != a.app);
            let room = (bx - 10.0 - tx) * s;
            as_it_is(|| {
                let n = p.fit(&a.app, 12.5 * s, 5, room);
                p.text_k(pm, &n, tx * s, (if two { cy - 8.0 } else { cy }) * s, 12.5 * s, if a.muted { l.sub } else { l.text }, 5);
                if two { let m = p.fit(&a.media, 11.0 * s, 0, room); p.text_k(pm, &m, tx * s, (cy + 9.0) * s, 11.0 * s, l.sub, 0); }
            });
            let vol = now(lv, a.vol);
            let b = level(p, pm, st, l, key, (x + 4.0, y + 42.0, r - x - 4.0), s, None, vol, a.muted, app_plays(d, i), held(lv), v.hover == Some(Hit::Level(lv)));
            hits.push((b.0, b.1, b.2, b.3, Hit::Level(lv)));
            y += APP + GAP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Stream;

    fn dev(n: &str) -> Dev { Dev { name: n.into(), desc: format!("Device {n}"), vol: 0.5, icon: "speaker", kind: "USB", ..Default::default() } }
    fn some(outs: usize, ins: usize, apps: usize) -> Data {
        let sources: Vec<Dev> = (0..ins).map(|i| dev(&format!("in{i}"))).collect();
        Data { sinks: (0..outs).map(|i| dev(&format!("out{i}"))).collect(), sink: Some("out0".into()), source: sources.first().cloned(), sources,
            streams: (0..apps).map(|i| Stream { index: i as u32, app: format!("App {i}"), media: "A song".into(), vol: 0.7, ..Default::default() }).collect(), ..Default::default() }
    }
    fn drawn(d: &Data, st: &mut State, s: f32) -> (u32, Vec<(f32, f32, f32, f32, Hit)>) {
        let mut p = Painter::new();
        let h = height(d, st);
        let (w, ph) = ((W as f32 * s) as u32, (h as f32 * s) as u32);
        let mut c = vec![0u8; (w * ph * 4) as usize];
        st.mo.instant = true;
        let hits = paint(&mut p, &mut c, w, ph, s, 1.0, &View { data: d, hover: None, drag: None, no_mixer: false }, st, true);
        (h, hits)
    }

    /// everything there can be pressed, in the menu, whatever there is and however small the screen
    #[test]
    fn all_of_it_can_be_reached() {
        for (outs, ins, apps) in [(0, 0, 0), (1, 1, 0), (2, 2, 1), (6, 8, 1), (14, 9, 12)] {
            for screen in [720, 1080, 1440] {
                let mut d = some(outs, ins, apps);
                if outs == 0 { d.sink = None; }
                let mut st = State::new(screen);
                st.outs = Some(true);
                st.ins = Some(true);
                let (h, _) = drawn(&d, &mut st, 1.0);
                assert!(h as i32 <= screen - 90, "{outs} {ins} {apps} on {screen}: {h}");
                let mut seen: Vec<Hit> = Vec::new();
                let mut at = 0.0;
                loop {
                    st.scroll = at;
                    for (x, y, w, hh, k) in drawn(&d, &mut st, 1.0).1 {
                        assert!(x >= 0.0 && x + w <= W as f32 && y >= 0.0 && y + hh <= h as f32 + 0.5, "{k:?} at {x} {y} {w} {hh} in {h}");
                        if !seen.contains(&k) { seen.push(k); }
                    }
                    if at >= st.over { break; }
                    at += 120.0;
                }
                let want = (outs > 0) as usize * 3 + (outs > 1) as usize * (1 + outs) + (ins > 0) as usize * 3 + (ins > 1) as usize * (1 + ins) + apps * 2 + 1;
                assert_eq!(seen.len(), want, "{outs} {ins} {apps} on {screen}: {seen:?}");
            }
        }
    }

    /// the menu's foot is over nothing else, scrolled anywhere
    #[test]
    fn the_foot_is_its_own() {
        let d = some(14, 9, 12);
        let mut st = State::new(800);
        for at in [0.0, 90.0, 333.0, 9999.0] {
            st.scroll = at;
            let (_, hits) = drawn(&d, &mut st, 1.0);
            let foot = hits.iter().find(|t| t.4 == Hit::More).unwrap().1;
            assert!(hits.iter().filter(|t| t.4 != Hit::More).all(|t| t.1 + t.3 <= foot));
        }
    }

    /// it moves only while something is heard
    #[test]
    fn the_waves_move_only_with_sound() {
        let mut d = some(2, 1, 2);
        assert!(plays(&d) && app_plays(&d, 1));
        let mut st = State::new(1080);
        drawn(&d, &mut st, 1.0);
        assert!(st.alive());
        d.streams[1].corked = true;
        assert!(plays(&d) && !app_plays(&d, 1));
        for change in [|d: &mut Data| d.streams[0].corked = true, |d: &mut Data| d.streams[0].muted = true, |d: &mut Data| d.streams[0].vol = 0.0, |d: &mut Data| d.sinks[0].muted = true, |d: &mut Data| d.sinks[0].vol = 0.0, |d: &mut Data| d.streams.clear()] {
            let mut e = d.clone();
            change(&mut e);
            assert!(!plays(&e), "{e:?}");
            let mut st = State::new(1080);
            drawn(&e, &mut st, 1.0);
            assert!(!st.alive());
        }
    }

    /// the ring's average height is the level, and it stays in the box it's drawn anew in
    #[test]
    fn the_ring_stands_as_high_as_the_level() {
        for level in [0.2f32, 0.5, 1.0, 1.5] {
            for t in 0..60 {
                let b: Vec<_> = (0..BARS).map(|i| bar(i, t as f32 * 0.013, level, 1.0, t as f32 * 0.4)).collect();
                let mean = b.iter().map(|x| x.3).sum::<f32>() / BARS as f32;
                assert!((mean - level.min(1.12) * TALL).abs() < 1.0, "{level}: {mean}");
                assert!(b.iter().all(|x| x.0.abs() <= RAD + 0.01 && x.1.abs() <= RAD * LEAN + 0.01 && x.3 < TALL * 1.12 + 11.0));
            }
        }
    }

    #[test]
    fn a_step_never_turns_a_loud_one_down() {
        // (the setting is off in the tests: 100 % is the most, but 130 % stays with a step up)
        assert_eq!((step(0.5, 0.05), step(0.98, 0.05), step(1.3, 0.05), step(1.3, -0.05), step(0.02, -0.05)), (0.55, 1.0, 1.3, 1.25, 0.0));
    }
}
