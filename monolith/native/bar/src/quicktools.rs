//! Quick access's tools (the shell's status/quick/*.qml): the calculator, the converter, the notes
//! (the same ones as the Tools page and the desktop widget), the timer (the same one as the Tools
//! page) and the system's usage. Each draws itself in the room the open bar gives it and says what
//! can be pressed; typing goes to the one open (main.rs: quick_key).

thread_local! {
    /// the drawing pad's rounded box, as a mask: what it was made for, and it
    static PAD_MASK: std::cell::RefCell<Option<((u32, u32, u32, u32, u32, u32, u32), tiny_skia::Mask)>> = const { std::cell::RefCell::new(None) };
}

use std::f32::consts::PI;

use tiny_skia::{Color, PathBuilder, Paint, PixmapMut, Stroke, Transform};

use crate::cc::glyph_f;
use crate::draw::{lerp, Painter, OUT_CUBIC};
use crate::stir;

/// what can be pressed in a tool
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    // calculator
    Key(&'static str), Sci, Deg, CopyAnswer, CalcHist(usize), CopyHist(usize),
    // converter
    Kind(usize), From(usize), To(usize), Swap, Amount, CopyResult, Other(usize),
    // notes
    NewNote, Note(usize), NoteBack, NotePin, NoteDelete, NoteAsk(usize), NoteErase, NoteKeep, NoteTitle, NoteText, NotesTo(usize), HistTo(usize),
    // timer
    Preset(u32), Add(u32), Less, More, Start, Pause, Stop,
    // the timer or the stopwatch (true); the stopwatch: start/pause, a lap, reset, copy the time, copy
    // the laps; the history: shown (narrow), one (a timer: again; a run: copy), its copy, clear it
    Mode(bool), SwGo, SwLap, SwReset, SwCopy, CopyLaps, HistShow, Hist(usize), HistCopy(usize), HistClear,
    // usage
    Graph(usize), CopyReport,
    // the drawing pad
    DTool(&'static str), Ink(usize), Size, Undo, Redo, Clear, CopyDrawing, PasteDrawing, SaveDrawing, Grid, Snap, ZoomOut, Zoom100, ZoomIn, Fit, Pad,
    /// the whiteboard: this drawing on the whole screen
    Board,
}

/// each tool's own state, kept while the shell runs (what's typed, what's picked)
pub struct State {
    pub expr: String, pub result: String, pub sci: bool, pub deg: bool, pub ans: String,
    /// the sum the answer shown is for: "ans+1" worked out again after = used the new ans, and
    /// showed (and copied) 7 where history had 6 (#59)
    pub said: String,
    /// the first note the list shows: older ones that didn't fit were out of reach (#64)
    pub notes_top: usize,
    /// the first row of the timers' history shown (it keeps 50: the older ones were out of reach (#702))
    pub hist_top: usize,
    pub kind: usize, pub from: usize, pub to: usize, pub amount: String,
    /// the note open, where you're writing in it
    pub note: Option<String>, pub pen: crate::notetext::Pen,
    /// the note in the list whose bin was pressed: it asks whether to erase it for good
    pub asking: Option<String>,
    /// writing its title, at the top, and where in it
    pub titling: bool, pub title: crate::notetext::Pen,
    pub mins: u32,
    pub graph: usize,
    /// something was typed in the open tool (leaving the bar doesn't put it away then)
    pub typing: bool,
    /// the drawing pad's drawing and what it's drawing with
    pub draw: crate::quickdraw::Sketch,
    /// the stopwatch (it keeps going while quick access is away), whether the Timer tool shows it,
    /// whether the history is shown in its place (narrow), and the history (newest first)
    pub sw: Stopwatch, pub sw_mode: bool, pub show_hist: bool, pub hist: Vec<Past>,
}

/// the stopwatch: what it had counted before this run (ms), since when it runs, the laps (the time
/// at each, newest first)
#[derive(Default, Clone, Debug)]
pub struct Stopwatch { pub accum: f64, pub since: Option<std::time::Instant>, pub laps: Vec<f64> }

impl Stopwatch {
    pub fn running(&self) -> bool { self.since.is_some() }
    pub fn ms(&self) -> f64 { self.accum + self.since.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0) }
    pub fn toggle(&mut self) { match self.since.take() { Some(t) => self.accum += t.elapsed().as_secs_f64() * 1000.0, None => self.since = Some(std::time::Instant::now()) } }
    /// (99 at most, and no more taken after: the oldest was dropped at the hundredth, and every
    /// lap's number and the first split changed unsaid (#703). False: not taken)
    pub fn lap(&mut self) -> bool { let m = self.ms(); if m <= 0.0 || self.laps.len() >= LAPS_MAX { return false; } self.laps.insert(0, m); true }
}

pub const LAPS_MAX: usize = 99;

/// something timed (quick.timerHistory, as the shell kept it): a timer started (when, its seconds)
/// or a stopwatch run (when, its ms, its laps newest first)
#[derive(Clone, Debug)]
pub enum Past { Timer { at: i64, s: u64 }, Run { at: i64, ms: f64, laps: Vec<f64> } }

pub fn history() -> Vec<Past> {
    crate::prefs::load()["quick"]["timerHistory"].as_array().into_iter().flatten().filter_map(|e| {
        let at = e["at"].as_f64().unwrap_or(0.0) as i64;
        match e["k"].as_str()? {
            "timer" => Some(Past::Timer { at, s: e["s"].as_f64()? as u64 }),
            "sw" => Some(Past::Run { at, ms: e["ms"].as_f64()?, laps: e["laps"].as_array().into_iter().flatten().filter_map(|l| l.as_f64()).collect() }),
            _ => None,
        }
    }).collect()
}

/// one more in the history (first; 50 kept)
/// (whether it was kept: a run is let go of only once it's in the history (#700))
pub fn remember(mut e: serde_json::Value) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    e["at"] = now.into();
    let mut list: Vec<serde_json::Value> = crate::prefs::load()["quick"]["timerHistory"].as_array().cloned().unwrap_or_default();
    list.insert(0, e);
    list.truncate(50);
    crate::settings::write("quick.timerHistory", list.into())
}

/// hours too once there are some ("1:02:03"), else "2:03"
/// "-( … )" around the whole of it: what's inside. Only when that "(" closes at the very end:
/// "-(2)+(3)" lost its ends and became "2)+(3" (#61)
fn wrapped_neg(e: &str) -> Option<&str> {
    let inner = e.strip_prefix("-(")?.strip_suffix(')')?;
    let mut depth = 0i32;
    for c in inner.chars() { match c { '(' => depth += 1, ')' => { depth -= 1; if depth < 0 { return None; } } _ => {} } }
    (depth == 0).then_some(inner)
}

pub fn fmt_long(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
/// a stopwatch's time, to the hundredth ("2:03.45")
pub fn fmt_ms(ms: f64) -> String { let m = ms.max(0.0); format!("{}.{:02}", fmt_long((m / 1000.0) as u64), (m / 10.0) as u64 % 100) }
/// a run as text: its time, then each lap, oldest first
pub fn run_text(ms: f64, laps: &[f64]) -> String {
    let mut t = fmt_ms(ms);
    for (i, l) in laps.iter().rev().enumerate() { t.push_str(&format!("\nLap {}: {}", i + 1, fmt_ms(*l))); }
    t
}

impl Default for State {
    fn default() -> State {
        let v = crate::prefs::load();
        State { asking: None, expr: String::new(), result: String::new(), sci: v["quick"]["calcSci"].as_bool() == Some(true), deg: true, ans: "0".into(), said: String::new(), notes_top: 0, hist_top: 0,
            kind: 0, from: 0, to: 1, amount: "1".into(), note: None, pen: Default::default(), titling: false, title: Default::default(), mins: 20, graph: 0, typing: false, draw: Default::default(),
            sw: Stopwatch::default(), sw_mode: false, show_hist: false, hist: history() }
    }
}

/// what the tools show that isn't theirs: the timer, the notes, the system's numbers
pub struct Data<'a> { pub timer: crate::toolspage::Timer, pub notes: &'a [crate::toolspage::Note], pub stats: &'a crate::stats::Stats }

pub const UNITS: &[(&str, &[(&str, f64)])] = &[
    ("Length", &[("m", 1.0), ("km", 1000.0), ("cm", 0.01), ("mm", 0.001), ("µm", 1e-6), ("mi", 1609.344), ("yd", 0.9144), ("ft", 0.3048), ("in", 0.0254), ("nmi", 1852.0)]),
    ("Weight", &[("kg", 1.0), ("g", 0.001), ("mg", 1e-6), ("t", 1000.0), ("lb", 0.45359237), ("oz", 0.028349523), ("st", 6.35029318)]),
    ("Temperature", &[("°C", 0.0), ("°F", 0.0), ("K", 0.0)]),
    ("Area", &[("m²", 1.0), ("km²", 1e6), ("cm²", 1e-4), ("ha", 1e4), ("acre", 4046.8564224), ("ft²", 0.09290304), ("in²", 0.00064516), ("mi²", 2589988.110336)]),
    ("Volume", &[("L", 1.0), ("mL", 0.001), ("m³", 1000.0), ("gal (US)", 3.785411784), ("gal (UK)", 4.54609), ("qt", 0.946352946), ("pt", 0.473176473), ("cup", 0.2365882365), ("fl oz", 0.0295735296), ("tbsp", 0.0147867648), ("tsp", 0.00492892159)]),
    ("Speed", &[("km/h", 1.0), ("m/s", 3.6), ("mph", 1.609344), ("knot", 1.852), ("ft/s", 1.09728)]),
    ("Time", &[("s", 1.0), ("ms", 0.001), ("min", 60.0), ("h", 3600.0), ("day", 86400.0), ("week", 604800.0), ("year", 31557600.0)]),
    ("Data", &[("MB", 1.0), ("KB", 0.001), ("GB", 1000.0), ("TB", 1e6), ("KiB", 0.001024), ("MiB", 1.048576), ("GiB", 1073.741824), ("TiB", 1099511.627776), ("Mbit", 0.125), ("Gbit", 125.0)]),
    ("Pressure", &[("bar", 1.0), ("Pa", 1e-5), ("kPa", 0.01), ("psi", 0.0689475729), ("atm", 1.01325), ("mmHg", 0.00133322)]),
    ("Energy", &[("J", 1.0), ("kJ", 1000.0), ("cal", 4.184), ("kcal", 4184.0), ("Wh", 3600.0), ("kWh", 3.6e6), ("eV", 1.602176634e-19)]),
    ("Angle", &[("°", 1.0), ("rad", 57.29577951308232), ("grad", 0.9), ("turn", 360.0)]),
];

/// the converter's amount as typed: nothing typed is 0; what isn't a number is no number (NaN,
/// shown "—" and not copied): "1..5" came out as 0, and 32 °F looked like an answer (#62)
pub fn amount(s: &str) -> f64 {
    let t = s.trim().replace(',', ".");
    if t.is_empty() { return 0.0; }
    t.parse().unwrap_or(f64::NAN)
}

pub fn convert(kind: usize, from: usize, to: usize, v: f64) -> f64 {
    let Some((name, u)) = UNITS.get(kind) else { return 0.0 };
    if *name == "Temperature" {
        let c = match from { 1 => (v - 32.0) * 5.0 / 9.0, 2 => v - 273.15, _ => v };
        return match to { 1 => c * 9.0 / 5.0 + 32.0, 2 => c + 273.15, _ => c };
    }
    let (Some(a), Some(b)) = (u.get(from), u.get(to)) else { return 0.0 };
    v * a.1 / b.1
}

/// a number as the tools show it (10 significant places at most, no trailing zeros)
pub fn nice(v: f64) -> String {
    if !v.is_finite() { return "—".into(); }
    if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-9) { return format!("{v:.6e}"); }
    // (as many places as a number holds for sure: 1234567.89 came out as 1234567.8899999999)
    let places = if v == 0.0 { 0 } else { (11 - v.abs().log10().floor() as i32).clamp(0, 10) as usize };
    let mut t = format!("{v:.places$}");
    if t.contains('.') { while t.ends_with('0') { t.pop(); } if t.ends_with('.') { t.pop(); } }
    if t == "-0" { "0".into() } else { t }
}

// ── the calculator's sums: + − × ÷ ^ %, brackets, sin cos tan (degrees or radians), their inverses,
// √ ln log abs fact, π e and ans (the last answer) ──
struct Calc<'a> { s: Vec<char>, i: usize, deg: bool, ans: f64, _p: std::marker::PhantomData<&'a ()> }
impl Calc<'_> {
    fn peek(&self) -> Option<char> { self.s.get(self.i).copied() }
    fn eat(&mut self, c: char) -> bool { if self.peek() == Some(c) { self.i += 1; true } else { false } }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop { if self.eat('+') { v += self.term()?; } else if self.eat('-') { v -= self.term()?; } else { return Some(v); } }
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        loop {
            if self.eat('*') { v *= self.power()?; }
            else if self.eat('/') { v /= self.power()?; }
            // (a bracket or a name right after a number: times, "2π", "3(4+1)")
            else if matches!(self.peek(), Some('(') | Some('a'..='z')) { v *= self.power()?; }
            else { return Some(v); }
        }
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.eat('^') { let e = self.power()?; return Some(b.powf(e)); }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        // (a sign covers the power after it: -2^2 is -4, not 4)
        if self.eat('-') { return Some(-self.power()?); }
        if self.eat('+') { return self.power(); }
        let mut v = self.atom()?;
        while self.eat('%') { v /= 100.0; }
        Some(v)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.eat('(') { let v = self.expr()?; self.eat(')'); return Some(v); }
        if let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '.' {
                let st = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') { self.i += 1; }
                // (its exponent too, as the answers show big and small numbers ("1.000000e-10"): the
                // e was read as Euler's number times the rest (#58). "2e" alone is still 2 × e)
                if self.peek() == Some('e') {
                    let sign = matches!(self.s.get(self.i + 1), Some('+') | Some('-'));
                    let at = self.i + 1 + sign as usize;
                    if self.s.get(at).is_some_and(|c| c.is_ascii_digit()) {
                        self.i = at;
                        while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.i += 1; }
                    }
                }
                return self.s[st..self.i].iter().collect::<String>().parse().ok();
            }
            if c.is_ascii_alphabetic() {
                let st = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) { self.i += 1; }
                let name: String = self.s[st..self.i].iter().collect();
                let k = if self.deg { std::f64::consts::PI / 180.0 } else { 1.0 };
                match name.as_str() {
                    "pi" => return Some(std::f64::consts::PI),
                    "e" => return Some(std::f64::consts::E),
                    "ans" => return Some(self.ans),
                    _ => {}
                }
                let a = if self.peek() == Some('(') { self.atom()? } else { self.unary()? };
                return Some(match name.as_str() {
                    "sin" => (a * k).sin(), "cos" => (a * k).cos(), "tan" => (a * k).tan(),
                    "asin" => a.asin() / k, "acos" => a.acos() / k, "atan" => a.atan() / k,
                    "sqrt" => a.sqrt(), "ln" => a.ln(), "log" => a.log10(), "abs" => a.abs(),
                    // (whole numbers 0 to 170 only: another was quietly taken as one of those (#60))
                    "fact" if a < 0.0 || a.fract() != 0.0 || a > 170.0 => f64::NAN,
                    "fact" => { let mut r = 1.0; let mut i = 2.0; while i <= a { r *= i; i += 1.0; } r }
                    _ => return None,
                });
            }
        }
        None
    }
}
/// the sum's answer ("" nothing typed, "Error" not a sum)
pub fn compute(x: &str, deg: bool, ans: &str) -> String {
    if x.trim().is_empty() { return String::new(); }
    let src: String = x.replace('×', "*").replace('÷', "/").replace('−', "-").replace('π', "pi").replace('√', "sqrt").replace(',', ".").to_lowercase();
    let s: Vec<char> = src.chars().filter(|c| !c.is_whitespace()).collect();
    let mut c = Calc { s, i: 0, deg, ans: ans.parse().unwrap_or(0.0), _p: std::marker::PhantomData };
    match c.expr() { Some(v) if c.i == c.s.len() && v.is_finite() => nice(v), _ => "Error".into() }
}
/// a key pressed: what it does to the sum
pub fn press(st: &mut State, k: &str) -> Option<String> {
    match k {
        "C" => { st.expr.clear(); st.result.clear(); }
        "⌫" => { crate::typed::edit(&mut st.expr, crate::Keysym::BackSpace, None, false, false, None, 200); }
        "=" => {
            let r = compute(&st.expr, st.deg, &st.ans);
            if !r.is_empty() { st.result = r.clone(); st.said = st.expr.clone(); if r != "Error" { st.ans = r.clone(); return Some(r); } }
        }
        "sin" | "cos" | "tan" | "ln" | "log" | "asin" | "acos" | "atan" | "abs" | "fact" => { crate::typed::insert(&mut st.expr, &format!("{k}("), 200); }
        "√" => { crate::typed::insert(&mut st.expr, "√(", 200); }
        "x²" => { crate::typed::insert(&mut st.expr, "^2", 200); }
        "xʸ" => { crate::typed::insert(&mut st.expr, "^", 200); }
        "1/x" => st.expr = format!("1/({})", st.expr),
        "±" => st.expr = match wrapped_neg(&st.expr) { Some(inner) => inner.to_string(), None => format!("-({})", st.expr) },
        // (where the caret is, in place of what's selected)
        _ => { crate::typed::insert(&mut st.expr, k, 200); }
    }
    None
}

pub fn calc_history() -> Vec<(String, String)> {
    crate::prefs::load()["quick"]["calcHistory"].as_array().into_iter().flatten().filter_map(|h| Some((h["e"].as_str()?.to_string(), h["r"].as_str()?.to_string()))).collect()
}

// ── drawing ──

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

struct Ink { text: Color, sub: Color, accent: Color, on_accent: Color, container: Color, high: Color, control: Color, acc_box: Color, on_acc_box: Color, danger: Color }
fn ink(p: &Painter) -> Ink {
    let c = &p.colors;
    Ink { text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0),
        container: c.m("surface_container", (5, 5, 5), 1.0), high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0),
        acc_box: c.m("primary_container", (60, 60, 80), 1.0), on_acc_box: c.m("on_primary_container", (230, 230, 240), 1.0), danger: c.m("error", (255, 180, 171), 1.0) }
}

fn rbox(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, extra: f32, col: Color, s: f32) {
    let r = crate::draw::theme_corner(h.min(w), extra);
    crate::draw::capped(r * s, || Painter::pill(pm, x * s, y * s, w * s, h * s, w.min(h) / 2.0 * s, col));
}
fn text_w(p: &mut Painter, t: &str, px: f32, k: u8, s: f32) -> f32 { p.width_k(t, px * s, k) / s }
fn cut(p: &mut Painter, t: &str, px: f32, k: u8, room: f32, s: f32) -> String {
    let mut t = t.to_string();
    if text_w(p, &t, px, k, s) <= room { return t; }
    while t.chars().count() > 1 && text_w(p, &format!("{t}…"), px, k, s) > room { t.pop(); }
    format!("{t}…")
}
/// a chip: its label on a pill, lit when picked or pointed at; returns its width
#[allow(clippy::too_many_arguments)]
fn chip(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, h: f32, label: &str, on: bool, lit: bool, ik: &Ink, s: f32) -> f32 {
    chip_in(p, pm, 0, x, y, h, label, on, lit, ik, s)
}
/// the same in one of several rows with the same words (the converter's From and To): `row` is
/// what tells them apart, or both lit up the one picked last
#[allow(clippy::too_many_arguments)]
fn chip_in(p: &mut Painter, pm: &mut PixmapMut, row: usize, x: f32, y: f32, h: f32, label: &str, on: bool, lit: bool, ik: &Ink, s: f32) -> f32 {
    let w = text_w(p, label, 12.0, 0, s) + 22.0;
    let (k, q) = (stir::lit(&format!("chip{row}{label}"), lit), stir::to(&format!("chipon{row}{label}"), on as u8 as f32, 200.0, OUT_CUBIC));
    let g = if lit { stir::give() } else { 1.0 };
    rbox(pm, x + w * (1.0 - g) / 2.0, y + h * (1.0 - g) / 2.0, w * g, h * g, 0.0, lerp(lerp(ik.control, ik.high, k), ik.acc_box, q), s);
    p.text_k(pm, label, (x + 11.0) * s, (y + h / 2.0) * s, 12.0 * s, lerp(ik.text, ik.on_acc_box, q), 0);
    w
}
/// chips that wrap onto more lines; returns their height
#[allow(clippy::too_many_arguments)]
fn chips(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, labels: &[&str], on: usize, hit: impl Fn(usize) -> Hit, hover: Option<&Hit>, ik: &Ink, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let (mut cx, mut cy) = (x, y);
    let h = 28.0;
    for (i, l) in labels.iter().enumerate() {
        let cw = text_w(p, l, 12.0, 0, s) + 22.0;
        if cx + cw > x + w && cx > x { cx = x; cy += h + 6.0; }
        let hh = hit(i);
        chip_in(p, pm, if matches!(hh, Hit::To(_)) { 1 } else { 0 }, cx, cy, h, l, i == on, hover == Some(&hh), ik, s);
        hits.push((cx, cy, cw, h, hh));
        cx += cw + 6.0;
    }
    cy + h - y
}
/// a button: icon and words, the accent one when it's the main thing
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, icon: &str, label: &str, primary: bool, lit: bool, ik: &Ink, s: f32) {
    button_as(p, pm, label, 1.0, (x, y, w, h), icon, label, primary, lit, ik, s);
}
/// the same for one whose words change (Pause, Resume): `kind` is what it's known by, `a` how much
/// of it is there
#[allow(clippy::too_many_arguments)]
fn button_as(p: &mut Painter, pm: &mut PixmapMut, kind: &str, a: f32, (x, y, w, h): (f32, f32, f32, f32), icon: &str, label: &str, primary: bool, lit: bool, ik: &Ink, s: f32) {
    let k = stir::lit(&format!("btn{kind}"), lit);
    let g = if lit { stir::give() } else { 1.0 } * (0.9 + 0.1 * a.min(1.1));
    let see = |c: Color| alpha(c, a.clamp(0.0, 1.0));
    let fill = if primary { lerp(ik.accent, alpha(ik.accent, 0.85), k) } else { lerp(ik.high, ik.control, k) };
    rbox(pm, x + w * (1.0 - g) / 2.0, y + h * (1.0 - g) / 2.0, w * g, h * g, 0.0, see(fill), s);
    let fg = see(if primary { ik.on_accent } else { ik.text });
    let tw = text_w(p, label, 13.0, 5, s) + if icon.is_empty() { 0.0 } else { 24.0 };
    // (its words another length: the icon goes along to where they begin)
    let mut tx = x + stir::to(&format!("btnx{kind}"), (w - tw) / 2.0, 220.0, OUT_CUBIC);
    if !icon.is_empty() { stir::icon(p, pm, &format!("btni{kind}"), icon, tx + 9.0, y + h / 2.0, 18.0, fg, primary, s); tx += 24.0; }
    stir::words(p, pm, &format!("btnw{kind}"), label, tx, y + h / 2.0, 13.0, fg, 5, 0.0, kind == "timerstart", s);
}
fn title(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, t: &str, ik: &Ink, s: f32) { p.text_k(pm, t, x * s, (y + 11.0) * s, 16.0 * s, ik.text, 5); }

fn ring(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, w: f32, frac: f32, col: Color, track: Color, s: f32) {
    let stroke = |pm: &mut PixmapMut, a0: f32, a1: f32, col: Color| {
        let mut pb = PathBuilder::new();
        let n = ((a1 - a0).abs() / 0.05).ceil().max(2.0) as usize;
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let (px, py) = ((cx + r * a.cos()) * s, (cy + r * a.sin()) * s);
            if i == 0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default(); paint.set_color(col); paint.anti_alias = true;
            pm.stroke_path(&path, &paint, &Stroke { width: w * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    };
    stroke(pm, 0.0, 2.0 * PI, track);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.002 { stroke(pm, -PI / 2.0, -PI / 2.0 + 2.0 * PI * f, col); }
}

/// the open tool in its room `cb` (logical: x, y, w, h); returns what can be pressed
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, s: f32, tool: &str, cb: (f32, f32, f32, f32), st: &State, d: &Data, hover: Option<&Hit>, a: f32) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    // (drawn whole, then laid on as faint as it is while it comes in)
    let (lw, lh) = ((cb.2 * s).ceil() as u32 + 2, (cb.3 * s).ceil() as u32 + 2);
    let Some(mut layer) = tiny_skia::Pixmap::new(lw.max(1), lh.max(1)) else { return hits };
    {
        let mut lm = layer.as_mut();
        // (the notes' box stays while one page takes the other's place: it's drawn under them)
        if tool == "notes" && a < 1.0 { notes_box(p, &mut lm, (0.0, 0.0, cb.2, cb.3), s); }
        let room = (0.0, 0.0, cb.2, cb.3);
        match tool {
            // (their fields' text is pressed where this picture is laid)
            "calc" => crate::typed::laid_at((cb.0 * s).round(), (cb.1 * s).round(), || calc(p, &mut lm, s, room, st, hover, &mut hits)),
            "convert" => crate::typed::laid_at((cb.0 * s).round(), (cb.1 * s).round(), || conv(p, &mut lm, s, room, st, hover, &mut hits)),
            "notes" => notes(p, &mut lm, s, room, st, d, hover, &mut hits),
            "timer" => timer(p, &mut lm, s, room, st, d, hover, &mut hits),
            "usage" => usage(p, &mut lm, s, room, st, d, hover, &mut hits),
            "draw" => draw(p, &mut lm, s, room, st, hover, &mut hits),
            _ => {}
        }
    }
    if a >= 1.0 {
        let at = ((cb.0 * s).round() as i32, (cb.1 * s).round() as i32);
        // (another of its pages: it turns into it)
        match tool {
            "notes" => {
                notes_box(p, pm, cb, s);
                let open = st.note.as_ref().filter(|id| d.notes.iter().any(|n| &n.id == *id)).cloned().unwrap_or_default();
                let new = d.notes.iter().find(|n| n.id == open).is_some_and(|n| n.title.is_empty() && n.content.is_empty());
                let way = |was: &str| if open.is_empty() { if d.notes.iter().any(|n| n.id == was) { stir::Way::Side(-1.0) } else { stir::Way::Out } } else if new { stir::Way::In } else { stir::Way::Side(1.0) };
                stir::page(pm, tool, &open, layer, at, (0, 0, lw as i32, lh as i32), way, s);
            }
            "timer" => {
                let wide = cb.2 > 760.0;
                let mw = if wide { (cb.2 - 14.0) * 0.6 } else { cb.2 };
                let page = |hist: bool, sw: bool| if hist && !wide { "2" } else if sw { "1" } else { "0" };
                let now = page(st.show_hist, st.sw_mode);
                // (its head stays where it is, the history beside it too)
                let top = (36.0 * s).round() as i32;
                stir::page(pm, tool, now, layer, at, (0, top, (mw * s).ceil() as i32 + if wide { 0 } else { 2 }, lh as i32 - top), |was| stir::Way::Side(if now > was { 1.0 } else { -1.0 }), s);
            }
            _ => crate::quickdraw::over(pm, at, None, &layer, (0, 0), (lw as i32, lh as i32)),
        }
        for h in &mut hits { h.0 += cb.0; h.1 += cb.1; }
        return hits;
    }
    pm.draw_pixmap((cb.0 * s).round() as i32, (cb.1 * s).round() as i32, layer.as_ref(), &tiny_skia::PixmapPaint { opacity: a.clamp(0.0, 1.0), ..Default::default() }, Transform::identity(), None);
    for h in &mut hits { h.0 += cb.0; h.1 += cb.1; }
    hits
}

fn calc(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    title(p, pm, x, y + 4.0, "Calculator", &ik, s);
    // Scientific, and degrees or radians while it's on
    let sw = text_w(p, "Scientific", 12.0, 0, s) + 22.0;
    let sx = x + w - sw;
    chip(p, pm, sx, y, 30.0, "Scientific", st.sci, hover == Some(&Hit::Sci), &ik, s);
    hits.push((sx, y, sw, 30.0, Hit::Sci));
    if st.sci {
        let l = if st.deg { "DEG" } else { "RAD" };
        let dw = text_w(p, l, 12.0, 0, s) + 22.0;
        chip(p, pm, sx - 6.0 - dw, y, 30.0, l, false, hover == Some(&Hit::Deg), &ik, s);
        hits.push((sx - 6.0 - dw, y, dw, 30.0, Hit::Deg));
    }
    // the display: the sum, and the answer (or what it comes to so far, fainter)
    let dy = y + 38.0;
    rbox(pm, x, dy, w, 96.0, 4.0, ik.container, s);
    // (it ends at the right; what's typed goes where the caret is)
    let room = w - 28.0;
    let ew = text_w(p, &st.expr, 16.0, 0, s).min(room);
    let at = p.typed_in(pm, crate::draw::mid("typed-sum", 0), &st.expr, (x + w - 14.0 - ew) * s, (dy + 22.0) * s, 16.0 * s, room * s, ik.sub, 0, true) / s;
    Painter::pill(pm, (at + 1.0) * s, (dy + 12.0) * s, 2.0 * s, 20.0 * s, 1.0 * s, ik.accent);
    let live = compute(&st.expr, st.deg, &st.ans);
    let pending = !live.is_empty() && live != "Error" && live != st.result && st.expr != st.said;
    let big = if pending { format!("= {live}") } else if st.result.is_empty() { "0".into() } else { st.result.clone() };
    let big = cut(p, &big, 28.0, 3, w - 60.0, s);
    let bw = text_w(p, &big, 28.0, 3, s);
    p.text_k(pm, &big, (x + w - 14.0 - bw) * s, (dy + 68.0) * s, 28.0 * s, if pending { ik.sub } else { ik.text }, 3);
    if !st.result.is_empty() || pending {
        if hover == Some(&Hit::CopyAnswer) { rbox(pm, x + 8.0, dy + 58.0, 30.0, 30.0, 0.0, ik.high, s); }
        glyph_f(p, pm, "content_copy", x + 23.0, dy + 73.0, 16.0, ik.sub, s, false);
        hits.push((x + 8.0, dy + 58.0, 30.0, 30.0, Hit::CopyAnswer));
    }
    // the last three answers: click to use one again, copy its answer
    let mut ky = dy + 96.0 + 8.0;
    let hist = calc_history();
    for (i, (e, r)) in hist.iter().take(3).enumerate() {
        let lit = hover == Some(&Hit::CalcHist(i));
        if lit { rbox(pm, x, ky, w, 30.0, 0.0, ik.high, s); }
        let e = cut(p, e, 12.0, 0, w * 0.55, s);
        p.text_k(pm, &e, (x + 10.0) * s, (ky + 15.0) * s, 12.0 * s, ik.sub, 0);
        let rr = cut(p, r, 12.0, 5, w * 0.4 - 40.0, s);
        let rw = text_w(p, &rr, 12.0, 5, s);
        p.text_k(pm, &rr, (x + w - 36.0 - rw) * s, (ky + 15.0) * s, 12.0 * s, ik.text, 5);
        glyph_f(p, pm, "content_copy", x + w - 17.0, ky + 15.0, 14.0, ik.sub, s, false);
        hits.push((x, ky, w - 30.0, 30.0, Hit::CalcHist(i)));
        hits.push((x + w - 30.0, ky + 2.0, 26.0, 26.0, Hit::CopyHist(i)));
        ky += 30.0;
    }
    if !hist.is_empty() { ky += 4.0; }
    // the scientific keys
    if st.sci {
        const SCI: [&str; 15] = ["sin", "cos", "tan", "π", "e", "ln", "log", "√", "x²", "xʸ", "1/x", "±", "%", "fact", "ans"];
        let cw = (w - 4.0 * 6.0) / 5.0;
        for (i, k) in SCI.iter().enumerate() {
            let (cx, cy) = (x + (i % 5) as f32 * (cw + 6.0), ky + (i / 5) as f32 * 40.0);
            let hh = Hit::Key(k);
            rbox(pm, cx, cy, cw, 34.0, 0.0, if hover == Some(&hh) { ik.high } else { ik.container }, s);
            // (the font has no superscript letters: the power key reads x^y)
            let l = match *k { "fact" => "n!", "xʸ" => "x^y", _ => k };
            let lw = text_w(p, l, 13.0, 0, s);
            p.text_k(pm, l, (cx + (cw - lw) / 2.0) * s, (cy + 17.0) * s, 13.0 * s, ik.text, 0);
            hits.push((cx, cy, cw, 34.0, hh));
        }
        ky += 3.0 * 40.0;
    }
    // the number keys, the rest of the room
    const KEYS: [&str; 20] = ["C", "(", ")", "÷", "7", "8", "9", "×", "4", "5", "6", "-", "1", "2", "3", "+", "0", ".", "⌫", "="];
    let kh = ((y + h - ky) - 4.0 * 6.0) / 5.0;
    let cw = (w - 3.0 * 6.0) / 4.0;
    for (i, k) in KEYS.iter().enumerate() {
        let (cx, cy) = (x + (i % 4) as f32 * (cw + 6.0), ky + (i / 4) as f32 * (kh + 6.0));
        let hh = Hit::Key(k);
        let lit = hover == Some(&hh);
        let digit = k.chars().all(|c| c.is_ascii_digit() || c == '.');
        let bg = if *k == "=" { if lit { alpha(ik.accent, 0.85) } else { ik.accent } } else if digit { if lit { ik.control } else { ik.high } } else if lit { alpha(ik.control, 0.8) } else { ik.control };
        rbox(pm, cx, cy, cw, kh, 0.0, bg, s);
        let lw = text_w(p, k, 18.0, 5, s);
        p.text_k(pm, k, (cx + (cw - lw) / 2.0) * s, (cy + kh / 2.0) * s, 18.0 * s, if *k == "=" { ik.on_accent } else { ik.text }, 5);
        hits.push((cx, cy, cw, kh, hh));
    }
}

fn conv(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    title(p, pm, x, y + 4.0, "Converter", &ik, s);
    let kinds: Vec<&str> = UNITS.iter().map(|u| u.0).collect();
    let mut yy = y + 34.0;
    yy += chips(p, pm, x, yy, w, &kinds, st.kind, Hit::Kind, hover, &ik, s, hits) + 12.0;
    let units = UNITS[st.kind.min(UNITS.len() - 1)].1;
    let names: Vec<&str> = units.iter().map(|u| u.0).collect();
    // the amount (typed), and swap
    rbox(pm, x, yy, w - 50.0, 44.0, 4.0, ik.container, s);
    let (am, room) = (if st.amount.is_empty() { "0" } else { &st.amount }, w - 50.0 - 28.0 - 60.0);
    let at = if st.amount.is_empty() { p.text_k(pm, am, (x + 14.0) * s, (yy + 22.0) * s, 18.0 * s, ik.text, 5) } else { p.typed_in(pm, crate::draw::mid("typed-amount", 1), am, (x + 14.0) * s, (yy + 22.0) * s, 18.0 * s, room * s, ik.text, 5, true) } / s;
    let aw = x + 14.0 + text_w(p, am, 18.0, 5, s).min(room);
    Painter::pill(pm, (at + 2.0) * s, (yy + 12.0) * s, 2.0 * s, 20.0 * s, 1.0 * s, ik.accent);
    p.text_k(pm, names.get(st.from).copied().unwrap_or(""), (aw + 12.0) * s, (yy + 22.0) * s, 13.0 * s, ik.sub, 0);
    hits.push((x, yy, w - 50.0, 44.0, Hit::Amount));
    rbox(pm, x + w - 44.0, yy, 44.0, 44.0, 0.0, if hover == Some(&Hit::Swap) { ik.control } else { ik.high }, s);
    glyph_f(p, pm, "swap_vert", x + w - 22.0, yy + 22.0, 20.0, ik.text, s, false);
    hits.push((x + w - 44.0, yy, 44.0, 44.0, Hit::Swap));
    yy += 56.0;
    p.text_k(pm, "From", (x + 2.0) * s, (yy + 6.0) * s, 11.0 * s, ik.sub, 0);
    yy += 16.0;
    yy += chips(p, pm, x, yy, w, &names, st.from, Hit::From, hover, &ik, s, hits) + 10.0;
    p.text_k(pm, "To", (x + 2.0) * s, (yy + 6.0) * s, 11.0 * s, ik.sub, 0);
    yy += 16.0;
    yy += chips(p, pm, x, yy, w, &names, st.to, Hit::To, hover, &ik, s, hits) + 12.0;
    // the answer, big
    let v = amount(&st.amount);
    let out = convert(st.kind, st.from, st.to, v);
    rbox(pm, x, yy, w, 76.0, 4.0, ik.acc_box, s);
    let big = format!("{} {}", nice(out), names.get(st.to).copied().unwrap_or(""));
    let big = cut(p, &big, 24.0, 3, w - 60.0, s);
    let bw = text_w(p, &big, 24.0, 3, s);
    p.text_k(pm, &big, (x + (w - bw) / 2.0) * s, (yy + 46.0) * s, 24.0 * s, ik.on_acc_box, 3);
    let is = format!("{} {} is", nice(v), names.get(st.from).copied().unwrap_or(""));
    let iw = text_w(p, &is, 11.0, 0, s);
    p.text_k(pm, &is, (x + (w - iw) / 2.0) * s, (yy + 18.0) * s, 11.0 * s, alpha(ik.on_acc_box, 0.75), 0);
    glyph_f(p, pm, "content_copy", x + w - 22.0, yy + 38.0, 16.0, ik.on_acc_box, s, false);
    hits.push((x, yy, w, 76.0, Hit::CopyResult));
    yy += 88.0;
    // every other unit (click one to copy it)
    p.text_k(pm, "Every unit", (x + 2.0) * s, (yy + 8.0) * s, 13.0 * s, ik.text, 5);
    yy += 22.0;
    for (i, u) in units.iter().enumerate() {
        if i == st.from || i == st.to { continue; }
        if yy + 30.0 > y + h { break; }
        let hh = Hit::Other(i);
        if hover == Some(&hh) { rbox(pm, x, yy, w, 30.0, 0.0, ik.high, s); }
        p.text_k(pm, u.0, (x + 10.0) * s, (yy + 15.0) * s, 12.0 * s, ik.sub, 0);
        let val = nice(convert(st.kind, st.from, i, v));
        let vw = text_w(p, &val, 12.0, 5, s);
        p.text_k(pm, &val, (x + w - 12.0 - vw) * s, (yy + 15.0) * s, 12.0 * s, ik.text, 5);
        hits.push((x, yy, w, 30.0, hh));
        yy += 30.0;
    }
}

/// a note's first line (its title), and when it was last changed
/// a note's lines as they're drawn: (the letter each starts at, its text). Broken at spaces where
/// `fits` says no, and inside a word that's wider than the box by itself (a link)
pub fn note_lines(text: &str, fits: &mut dyn FnMut(&str) -> bool) -> Vec<(usize, String)> {
    let (mut out, mut count) = (Vec::new(), 0usize);
    for para in text.split('\n') {
        let (mut line, mut start) = (String::new(), count);
        for wd in para.split_inclusive(' ') {
            if !line.is_empty() && !fits(&format!("{line}{wd}")) {
                let n = line.chars().count();
                out.push((start, std::mem::take(&mut line)));
                start += n;
            }
            if line.is_empty() && !fits(wd) {
                for ch in wd.chars() {
                    if !line.is_empty() && !fits(&format!("{line}{ch}")) {
                        let n = line.chars().count();
                        out.push((start, std::mem::take(&mut line)));
                        start += n;
                    }
                    line.push(ch);
                }
            } else { line.push_str(wd); }
        }
        count = start + line.chars().count() + 1;
        out.push((start, line));
    }
    out
}

fn note_title(n: &crate::toolspage::Note) -> String {
    if !n.title.trim().is_empty() { return crate::i18n::theirs(&n.title); }
    n.content.lines().find(|l| !l.trim().is_empty()).map(|l| crate::i18n::theirs(l.trim())).unwrap_or_else(|| "Empty note".into())
}
fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let m = now.saturating_sub(ms) / 60_000;
    if m < 1 { "just now".into() } else if m < 60 { format!("{m} min ago") } else if m < 1440 { format!("{} h ago", m / 60) } else if m < 2880 { crate::i18n::tr("yesterday").into() } else { format!("{} days ago", m / 1440) }
}

#[allow(clippy::too_many_arguments)]
fn notes_box(p: &Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), s: f32) { rbox(pm, x, y + 38.0, w, h - 38.0, 4.0, ink(p).container, s); }
#[allow(clippy::too_many_arguments)]
fn notes(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, d: &Data, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    let open = st.note.as_ref().and_then(|id| d.notes.iter().find(|n| &n.id == id));
    let top = y + 38.0;
    stir::note_open(open.map(|n| n.id.as_str()));
    match open {
        None => {
            title(p, pm, x, y + 4.0, "Notes", &ik, s);
            let lw = text_w(p, "New note", 12.0, 0, s) + 46.0;
            button(p, pm, x + w - lw, y, lw, 30.0, "add", "New note", true, hover == Some(&Hit::NewNote), &ik, s);
            hits.push((x + w - lw, y, lw, 30.0, Hit::NewNote));
            if d.notes.is_empty() {
                let t = "No notes yet: New note starts one";
                let tw = text_w(p, t, 12.0, 0, s);
                p.text_k(pm, t, (x + (w - tw) / 2.0) * s, (top + (h - 38.0) / 2.0) * s, 12.0 * s, ik.sub, 0);
            }
            // (as many as fit, from notes_top; up and down beside New note when there are more)
            let fit = (((h - 38.0 - 8.0) / 60.0).floor() as usize).max(1);
            let first = st.notes_top.min(d.notes.len().saturating_sub(fit));
            if d.notes.len() > fit {
                // (each goes a page less one: the note at the edge stays in sight)
                let (down, up) = (Hit::NotesTo((first + fit - 1).min(d.notes.len() - fit)), Hit::NotesTo(first.saturating_sub(fit.saturating_sub(1).max(1))));
                for (k, (ic, hh, can)) in [("expand_more", down, first + fit < d.notes.len()), ("expand_less", up, first > 0)].into_iter().enumerate() {
                    let bx = x + w - lw - 36.0 * (k as f32 + 1.0);
                    if hover == Some(&hh) && can { rbox(pm, bx, y, 30.0, 30.0, 0.0, ik.high, s); }
                    glyph_f(p, pm, ic, bx + 15.0, y + 15.0, 20.0, if can { ik.text } else { ik.sub }, s, false);
                    if can { hits.push((bx, y, 30.0, 30.0, hh)); }
                }
            }
            let mut row = top + 8.0;
            for (i, n) in d.notes.iter().enumerate().skip(first) {
                if row + 54.0 > y + h - 8.0 { break; }
                let hh = Hit::Note(i);
                hits.push((x + 8.0, row, w - 16.0, 54.0, hh.clone()));
                // (its place in the list changed: it goes there)
                let ny = stir::to(&format!("note{}", n.id), row, 320.0, crate::draw::SPRING);
                row += 60.0;
                let (ask, erase, keep) = (Hit::NoteAsk(i), Hit::NoteErase, Hit::NoteKeep);
                let sure = st.asking.as_deref() == Some(n.id.as_str());
                let lit = hover == Some(&hh) || hover == Some(&ask);
                let k = stir::lit(&format!("noteh{}", n.id), lit);
                let g = if lit { stir::give() } else { 1.0 };
                let mut fill = lerp(ik.high, ik.control, k);
                // (just written in: it glows a moment, so it's seen where it went)
                let glow = stir::glow(&n.id);
                if glow > 0.0 { fill = lerp(fill, ik.accent, 0.38 * glow); }
                rbox(pm, x + 8.0 + (w - 16.0) * (1.0 - g) / 2.0, ny + 27.0 * (1.0 - g), (w - 16.0) * g, 54.0 * g, 0.0, fill, s);
                // the bin at its end; pressed, it asks: Delete (for good) or Keep it
                let q = stir::to(&format!("noteq{}", n.id), sure as u8 as f32, 200.0, OUT_CUBIC);
                let (dw, kw) = (text_w(p, "Delete", 12.0, 0, s) + 46.0, text_w(p, "Keep it", 12.0, 0, s) + 28.0);
                let ans = dw + kw + 6.0;
                let e = crate::draw::pad_in(crate::draw::theme_corner(54.0, 0.0), w - 16.0, 54.0, 10.0);
                let end = x + w - 8.0 - e;
                if q < 0.99 {
                    let (bx, by) = (end - 32.0, ny + 11.0);
                    let b = stir::lit(&format!("noteb{}", n.id), hover == Some(&ask));
                    if b > 0.01 { rbox(pm, bx, by, 32.0, 32.0, 0.0, alpha(ik.danger, 0.16 * b * (1.0 - q)), s); }
                    glyph_f(p, pm, "delete", bx + 16.0, by + 16.0, 18.0, alpha(lerp(ik.sub, ik.danger, b), (0.55 + 0.45 * k.max(b)) * (1.0 - q)), s, false);
                    if !sure { hits.push((bx, by, 32.0, 32.0, ask)); }
                }
                if q > 0.01 {
                    let from = 12.0 * (1.0 - q);
                    let (kx, dx) = (end - kw + from, end - kw - 6.0 - dw + from);
                    for (bx, bw, label, hh, main) in [(dx, dw, "Delete", erase, true), (kx, kw, "Keep it", keep, false)] {
                        let b = stir::lit(&format!("noteans{main}"), hover == Some(&hh));
                        rbox(pm, bx, ny + 11.0, bw, 32.0, 0.0, alpha(if main { lerp(alpha(ik.danger, 0.2), alpha(ik.danger, 0.34), b) } else { alpha(ik.text, 0.09 + 0.08 * b) }, q), s);
                        if main { glyph_f(p, pm, "delete", bx + 18.0, ny + 27.0, 16.0, alpha(ik.danger, q), s, true); }
                        p.text_k(pm, label, (bx + if main { 32.0 } else { 14.0 }) * s, (ny + 27.0) * s, 12.0 * s, alpha(if main { ik.danger } else { ik.text }, q), 0);
                        if sure { hits.push((bx, ny + 11.0, bw, 32.0, hh)); }
                    }
                }
                if n.pinned { glyph_f(p, pm, "keep", x + w - 62.0, ny + 27.0, 16.0, alpha(ik.accent, 1.0 - q), s, true); }
                // (what's left of the row for its words: up to the pin and the bin, or the two answers)
                let room = w - 28.0 - 16.0 - (40.0f32 + if n.pinned { 26.0 } else { 0.0 }).max(ans * q);
                let t = cut(p, &note_title(n), 13.0, 5, room, s);
                p.text_k(pm, &t, (x + 20.0) * s, (ny + 18.0) * s, 13.0 * s, ik.text, 5);
                // (its first line, or the one after when that's what it goes by)
                let first = n.content.lines().filter(|l| !l.trim().is_empty()).nth(if n.title.trim().is_empty() { 1 } else { 0 }).unwrap_or("");
                let line = if sure { crate::i18n::tr("Erase this note for good?").to_string() } else { format!("{}{}", ago(n.updated), if first.is_empty() { String::new() } else { format!("  ·  {first}") }) };
                let line = cut(p, &line, 11.0, 0, room, s);
                p.text_k(pm, &line, (x + 20.0) * s, (ny + 37.0) * s, 11.0 * s, lerp(ik.sub, ik.danger, q), 0);
            }
        }
        Some(n) => {
            // back, the note's title, pin and delete
            let k = stir::lit("noteback", hover == Some(&Hit::NoteBack));
            if k > 0.01 { rbox(pm, x, y, 32.0, 32.0, 0.0, alpha(ik.high, k), s); }
            glyph_f(p, pm, "arrow_back", x + 16.0 - 2.0 * k, y + 16.0, 20.0, ik.text, s, false);
            hits.push((x, y, 32.0, 32.0, Hit::NoteBack));
            // (the title is written right here; without one it's the note's first line)
            let mut mark = ik.accent;
            mark.set_alpha(mark.alpha() * 0.32);
            let (bx, bw) = (x + 36.0, w - 36.0 - 76.0);
            let writing = st.titling;
            let k = stir::to("notetitle", (writing || hover == Some(&Hit::NoteTitle)) as u8 as f32, 160.0, OUT_CUBIC);
            let q = stir::to("notetitling", writing as u8 as f32, 160.0, OUT_CUBIC);
            if k > 0.01 { rbox(pm, bx, y, bw, 32.0, 0.0, alpha(lerp(ik.high, ik.container, q), k), s); }
            let room = bw - 16.0;
            let named = !n.title.trim().is_empty();
            if (!writing && named) || n.title.is_empty() {
                let empty = n.content.trim().is_empty();
                let t = if !named && empty { crate::i18n::tr("Title").to_string() } else { note_title(n) };
                let t = cut(p, &t, 16.0, 5, room, s);
                p.text_k(pm, &t, (bx + 8.0) * s, (y + 16.0) * s, 16.0 * s, if named || !writing && !empty { ik.text } else { ik.sub }, 5);
            }
            crate::i18n::as_it_is(|| crate::notetext::draw_line(p, pm, "quick-title", &n.title, &st.title, (bx + 8.0, y + 5.0, room, 22.0), (bx, y), 16.0, 5, s, ik.text, mark, ik.accent, writing));
            hits.push((bx, y, bw, 32.0, Hit::NoteTitle));
            for (k, (ic, hh, on)) in [("keep", Hit::NotePin, n.pinned), ("delete", Hit::NoteDelete, false)].into_iter().enumerate() {
                let bx = x + w - 32.0 - k as f32 * 38.0;
                let lit = hover == Some(&hh);
                let (k, q) = (stir::lit(&format!("nh{ic}"), lit), stir::to(&format!("nh{ic}on"), on as u8 as f32, 240.0, crate::draw::OUT_BACK));
                let g = if lit { stir::give() } else { 1.0 };
                if k > 0.01 || q > 0.01 { rbox(pm, bx + 16.0 * (1.0 - g), y + 16.0 * (1.0 - g), 32.0 * g, 32.0 * g, 0.0, lerp(alpha(ik.high, k), ik.acc_box, q.clamp(0.0, 1.0)), s); }
                crate::prefs::glyph_turn(p, pm, ic, bx + 16.0, y + 16.0, 18.0, lerp(ik.sub, ik.on_acc_box, q.clamp(0.0, 1.0)), s, on, 0.0, 1.0 + 0.5 * (q - on as u8 as f32).abs().min(0.6));
                hits.push((bx, y, 32.0, 32.0, hh));
            }
            // the text, wrapped, with the cursor where you're writing
            let (tx, tw) = (x + 14.0, w - 28.0);
            let px = 13.5;
            let lh = 20.0;
            // (your own words, never looked up)
            crate::i18n::as_it_is(|| crate::notetext::draw(p, pm, "quick", &n.content, &st.pen, (tx, top + 14.0, tw, h - 38.0 - 14.0 - 8.0), (x, top), px, lh, s, ik.text, mark, ik.accent, !st.titling));
            // (nothing written yet: the hint, and it goes as the first letter comes)
            let k = stir::to("notehint", n.content.is_empty() as u8 as f32, 160.0, OUT_CUBIC);
            if k > 0.01 { p.text_k(pm, "Write something…", (tx + 4.0) * s, (top + 14.0 + lh / 2.0) * s, px * s, alpha(ik.sub, k), 0); }
            hits.push((x, top, w, h - 38.0, Hit::NoteText));
            // (it keeps itself as you write: said once you've stopped for a moment)
            let ago = stir::saved_ago(&n.id).unwrap_or(99.0);
            let (from, until) = (0.45, 2.2);
            if ago < until { stir::again_in(if ago < from { from - ago } else { until - ago } + 0.01); }
            let k = stir::there("notesaved", ago >= from && ago < until);
            if k > 0.01 {
                let sw = text_w(p, "Saved", 11.5, 0, s) + 38.0;
                let e = crate::draw::pad_in(crate::draw::theme_corner((h - 38.0).min(w), 4.0), w, h - 38.0, 10.0);
                let (sx, sy) = (x + w - e - sw, y + h - e - 26.0 + 10.0 * (1.0 - k));
                rbox(pm, sx, sy, sw, 26.0, 0.0, alpha(ik.high, k.min(1.0)), s);
                crate::prefs::glyph_turn(p, pm, "check", sx + 16.0, sy + 13.0, 16.0, alpha(ik.accent, k.min(1.0)), s, false, -60.0 * (1.0 - k), 0.4 + 0.6 * k);
                p.text_k(pm, "Saved", (sx + 27.0) * s, (sy + 13.0) * s, 11.5 * s, alpha(ik.sub, k.min(1.0)), 0);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// the Timer tool (the shell's status/quick/Timer.qml): the timer or the stopwatch, and the
/// history (wide: a column of its own; narrow: in their place, by its button)
fn timer(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, d: &Data, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    let wide = w > 760.0;
    TIMER_WIDE.store(wide, std::sync::atomic::Ordering::Relaxed);
    let mw = if wide { (w - 14.0) * 0.6 } else { w };
    let hist_here = st.show_hist && !wide;
    stir::words(p, pm, "timerhead", if hist_here { "History" } else if st.sw_mode { "Stopwatch" } else { "Timer" }, x, y + 15.0, 16.0, ik.text, 5, 0.0, false, s);
    // (timer or stopwatch, and the history's button when narrow)
    let mut rx = x + mw;
    if !wide {
        rx -= 34.0;
        let hh = Hit::HistShow;
        rbox(pm, rx, y, 34.0, 28.0, 0.0, if st.show_hist { ik.acc_box } else if hover == Some(&hh) { ik.high } else { ik.control }, s);
        glyph_f(p, pm, "history", rx + 17.0, y + 14.0, 18.0, if st.show_hist { ik.on_acc_box } else { ik.text }, s, false);
        hits.push((rx, y, 34.0, 28.0, hh));
        rx -= 6.0;
    }
    if !hist_here {
        for (label, on) in [("Stopwatch", true), ("Timer", false)] {
            let cw = text_w(p, label, 12.0, 0, s) + 22.0;
            rx -= cw;
            let hh = Hit::Mode(on);
            chip(p, pm, rx, y, 28.0, label, st.sw_mode == on, hover == Some(&hh), &ik, s);
            hits.push((rx, y, cw, 28.0, hh));
            rx -= 6.0;
        }
    }
    if hist_here { history_list(p, pm, s, (x, y + 40.0, w, h - 40.0), st, hover, &ik, hits); }
    else if st.sw_mode { stopwatch(p, pm, s, (x, y, mw, h), st, hover, &ik, hits); }
    else { timer_body(p, pm, s, (x, y, mw, h), st, d, hover, hits); }
    if wide {
        let hx = x + mw + 14.0;
        title(p, pm, hx, y + 4.0, "History", &ik, s);
        history_list(p, pm, s, (hx, y + 40.0, x + w - hx, h - 40.0), st, hover, &ik, hits);
    }
}

/// the Timer tool was last drawn wide (the history beside the stopwatch, not in its place): the
/// stopwatch is in sight then, and drawn every frame. It was taken as hidden by the history (#704)
pub static TIMER_WIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! { /** the stopwatch's time as last shown, and since when it winds back */ static SW_SHOWN: std::cell::Cell<(f64, Option<std::time::Instant>)> = const { std::cell::Cell::new((0.0, None)) }; }
/// the stopwatch: its time (click: copy it), start/pause, a lap, reset, the laps
#[allow(clippy::too_many_arguments)]
fn stopwatch(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, hover: Option<&Hit>, ik: &Ink, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let sw = &st.sw;
    let ms = sw.ms();
    // (reset: it winds back to nothing)
    let shown_ms = SW_SHOWN.with(|c| {
        let (last, at) = c.get();
        if ms > 0.0 { c.set((ms, None)); return ms; }
        let secs = crate::draw::ms(420.0);
        let at = at.unwrap_or_else(std::time::Instant::now);
        let t = if secs > 0.0 && last > 0.0 { at.elapsed().as_secs_f32() / secs } else { 1.0 };
        if t >= 1.0 { c.set((0.0, None)); return 0.0; }
        c.set((last, Some(at)));
        stir::keep_on();
        last * (1.0 - crate::draw::curve(OUT_CUBIC, t) as f64)
    });
    let ty = y + 44.0;
    let hk = stir::lit("swcopy", hover == Some(&Hit::SwCopy));
    let run = stir::to("swrun", sw.running() as u8 as f32, 260.0, OUT_CUBIC);
    rbox(pm, x, ty, w, 110.0, 0.0, lerp(ik.container, ik.high, hk), s);
    hits.push((x, ty, w, 110.0, Hit::SwCopy));
    let t = fmt_ms(shown_ms);
    let tw = text_w(p, &t, 46.0, 3, s);
    p.text_k(pm, &t, (x + (w - tw) / 2.0) * s, (ty + 55.0) * s, 46.0 * s, lerp(ik.text, ik.accent, run), 3);
    if hk > 0.01 { glyph_f(p, pm, "content_copy", x + w - 22.0, ty + 92.0, 16.0, alpha(ik.sub, hk), s, false); }
    // start / pause, a lap, reset
    let by = ty + 120.0;
    let small = 96.0;
    let main = w - 2.0 * (small + 8.0);
    let go = if sw.running() { "Pause" } else if ms > 0.0 { "Resume" } else { "Start" };
    button_as(p, pm, "swgo", 1.0, (x, by, main, 42.0), if sw.running() { "pause" } else { "play_arrow" }, go, true, hover == Some(&Hit::SwGo), ik, s);
    hits.push((x, by, main, 42.0, Hit::SwGo));
    let (lx, rx2) = (x + main + 8.0, x + main + 8.0 + small + 8.0);
    // (a lap only while it runs, reset once there's a time: else dimmed)
    for (bx, icon, label, can, hh) in [(lx, "flag", "Lap", sw.running(), Hit::SwLap), (rx2, "restart_alt", "Reset", ms > 0.0, Hit::SwReset)] {
        let lit = can && hover == Some(&hh);
        let (q, k) = (stir::to(&format!("sw{icon}"), can as u8 as f32, 220.0, OUT_CUBIC), stir::lit(&format!("swh{icon}"), lit));
        let g = if lit { stir::give() } else { 1.0 };
        rbox(pm, bx + small * (1.0 - g) / 2.0, by + 21.0 * (1.0 - g), small * g, 42.0 * g, 0.0, alpha(lerp(ik.high, ik.control, k), 0.5 + 0.5 * q), s);
        let fg = alpha(ik.text, 0.35 + 0.65 * q);
        let tw = text_w(p, label, 13.0, 5, s) + 24.0;
        let tx = bx + (small - tw) / 2.0;
        glyph_f(p, pm, icon, tx + 9.0, by + 21.0, 18.0, fg, s, false);
        p.text_k(pm, label, (tx + 24.0) * s, (by + 21.0) * s, 13.0 * s, fg, 5);
        if can { hits.push((bx, by, small, 42.0, hh)); }
    }
    // the laps: how many, copy them all; each with how long it took and the time at it
    let mut ly = by + 54.0;
    // (a new lap: it comes in at the top and the others make room)
    if sw.laps.is_empty() { stir::set("laps", 0.0); }
    let behind = (sw.laps.len() as f32 - stir::to("laps", sw.laps.len() as f32, 300.0, crate::draw::SPRING)).clamp(-0.2, 1.0);
    if sw.laps.is_empty() {
        let l = "Laps show up here";
        let lw = text_w(p, l, 12.0, 0, s);
        p.text_k(pm, l, (x + (w - lw) / 2.0) * s, (ly + 30.0) * s, 12.0 * s, ik.sub, 0);
        return;
    }
    let n = sw.laps.len();
    let cnt = format!("{n} lap{}", if n == 1 { "" } else { "s" });
    stir::words(p, pm, "lapcount", &cnt, x, ly + 14.0, 12.0, ik.sub, 0, 0.0, false, s);
    let cl = "Copy laps";
    let cw = text_w(p, cl, 12.0, 0, s) + 40.0;
    rbox(pm, x + w - cw, ly, cw, 28.0, 0.0, if hover == Some(&Hit::CopyLaps) { ik.high } else { ik.control }, s);
    glyph_f(p, pm, "content_copy", x + w - cw + 16.0, ly + 14.0, 14.0, ik.text, s, false);
    p.text_k(pm, cl, (x + w - cw + 28.0) * s, (ly + 14.0) * s, 12.0 * s, ik.text, 0);
    hits.push((x + w - cw, ly, cw, 28.0, Hit::CopyLaps));
    ly += 36.0;
    for (i, at) in sw.laps.iter().enumerate() {
        if ly + 34.0 > y + h { break; }
        let split = at - sw.laps.get(i + 1).copied().unwrap_or(0.0);
        // (the first fades in where it comes, the others slide down from the place above)
        let a = if i == 0 { 1.0 - behind.max(0.0) } else { 1.0 };
        let dy = -36.0 * behind * if i == 0 { 0.4 } else { 1.0 };
        let see = |c: Color| alpha(c, a);
        // (the stripes go with their laps: counted from the oldest)
        if (n - i) % 2 == 1 { rbox(pm, x, ly + dy, w, 34.0, -4.0, see(ik.container), s); }
        let mid = ly + dy + 17.0;
        p.text_k(pm, &crate::i18n::trf("Lap {}", &[&(n - i)]), (x + 12.0) * s, mid * s, 12.0 * s, see(ik.sub), 0);
        let sp = format!("+{}", fmt_ms(split));
        let spw = text_w(p, &sp, 12.0, 5, s);
        p.text_k(pm, &sp, (x + (w - spw) / 2.0) * s, mid * s, 12.0 * s, see(ik.text), 5);
        let tt = fmt_ms(*at);
        let ttw = text_w(p, &tt, 12.0, 3, s);
        p.text_k(pm, &tt, (x + w - 12.0 - ttw) * s, mid * s, 12.0 * s, see(ik.text), 3);
        ly += 36.0;
    }
}

/// what was timed: timers started (click: start it again) and stopwatch runs (click: copy it, with
/// its laps), newest first; clear it all
#[allow(clippy::too_many_arguments)]
fn history_list(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, hover: Option<&Hit>, ik: &Ink, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let foot = if st.hist.is_empty() { 0.0 } else { 36.0 };
    let bh = (h - foot).max(60.0);
    rbox(pm, x, y, w, bh, 4.0, ik.container, s);
    if st.hist.is_empty() {
        let l = "Timers and stopwatch runs show up here";
        let l = cut(p, l, 12.0, 0, w - 24.0, s);
        let lw = text_w(p, &l, 12.0, 0, s);
        p.text_k(pm, &l, (x + (w - lw) / 2.0) * s, (y + bh / 2.0) * s, 12.0 * s, ik.sub, 0);
        return;
    }
    let fit = (((bh - 10.0) / 42.0).floor() as usize).max(1);
    let first = st.hist_top.min(st.hist.len().saturating_sub(fit));
    // (more than fit: up and down at the foot's left, a page less one at a time)
    if st.hist.len() > fit {
        let (down, up) = (Hit::HistTo((first + fit - 1).min(st.hist.len() - fit)), Hit::HistTo(first.saturating_sub(fit.saturating_sub(1).max(1))));
        for (k, (ic, hh, can)) in [("expand_less", up, first > 0), ("expand_more", down, first + fit < st.hist.len())].into_iter().enumerate() {
            let (bx, by) = (x + 36.0 * k as f32, y + bh + 6.0);
            if hover == Some(&hh) && can { rbox(pm, bx, by, 30.0, 30.0, 0.0, ik.high, s); }
            glyph_f(p, pm, ic, bx + 15.0, by + 15.0, 20.0, if can { ik.text } else { ik.sub }, s, false);
            if can { hits.push((bx, by, 30.0, 30.0, hh)); }
        }
    }
    let mut next = y + 6.0;
    for (i, e) in st.hist.iter().enumerate().skip(first) {
        let ry = next;
        if ry + 40.0 > y + bh - 4.0 { break; }
        let (rx, rw) = (x + 6.0, w - 12.0);
        let row = Hit::Hist(i);
        let copy = Hit::HistCopy(i);
        let at = match e { Past::Timer { at, .. } | Past::Run { at, .. } => *at };
        let home = ry;
        // (a new one on top: the others go down to make room,)
        let ry = stir::to(&format!("hist{at}"), home, 320.0, crate::draw::SPRING);
        let k = stir::lit(&format!("histh{at}"), hover == Some(&row) || hover == Some(&copy));
        if k > 0.01 { rbox(pm, rx, ry, rw, 40.0, -4.0, alpha(ik.high, k), s); }
        let hits_y = home;
        hits.push((rx, hits_y, rw - 36.0, 40.0, row));
        let (icon, l1, l2) = match e {
            Past::Timer { at, s: secs } => ("timer", format!("{} timer", fmt_long(*secs)), crate::i18n::trf("Started {} · click to start again", &[&(ago((*at).max(0) as u64))])),
            Past::Run { at, ms, laps } => ("timer_play", format!("{}{}", fmt_ms(*ms), if laps.is_empty() { String::new() } else { format!(" · {} laps", laps.len()) }), crate::i18n::trf("Stopwatch, {}", &[&(ago((*at).max(0) as u64))])),
        };
        glyph_f(p, pm, icon, rx + 18.0, ry + 20.0, 18.0, ik.accent, s, false);
        let room = rw - 38.0 - 40.0;
        let l1 = cut(p, &l1, 12.0, 5, room, s);
        let l2 = cut(p, &l2, 10.5, 0, room, s);
        p.text_k(pm, &l1, (rx + 38.0) * s, (ry + 13.0) * s, 12.0 * s, ik.text, 5);
        p.text_k(pm, &l2, (rx + 38.0) * s, (ry + 28.0) * s, 10.5 * s, ik.sub, 0);
        // its copy button
        let (cx, cy) = (rx + rw - 32.0, ry + 7.0);
        if hover == Some(&copy) { rbox(pm, cx, cy, 26.0, 26.0, 0.0, ik.control, s); }
        glyph_f(p, pm, "content_copy", cx + 13.0, cy + 13.0, 14.0, ik.sub, s, false);
        hits.push((cx, hits_y + 7.0, 26.0, 26.0, copy));
        next += 42.0;
    }
    // clear it all
    let cl = "Clear history";
    let cw = text_w(p, cl, 12.0, 0, s) + 20.0;
    let (cx, cy) = (x + w - cw, y + bh + 8.0);
    rbox(pm, cx, cy, cw, 28.0, 0.0, if hover == Some(&Hit::HistClear) { ik.high } else { ik.control }, s);
    p.text_k(pm, cl, (cx + 10.0) * s, (cy + 14.0) * s, 12.0 * s, ik.text, 0);
    hits.push((cx, cy, cw, 28.0, Hit::HistClear));
}

/// the timer: a ring with what's left, more time while it runs, the usual lengths, your own
#[allow(clippy::too_many_arguments)]
fn timer_body(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, d: &Data, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    let t = d.timer;
    // the ring: what's left, to the moment (its seconds are counted in whole ones, the ring isn't)
    let r = (w.min(h * 0.45) / 2.0 - 16.0).clamp(60.0, 120.0);
    let (cx, cy) = (x + w / 2.0, y + 44.0 + r + 8.0);
    let left = match t.ends.filter(|_| t.timing) { Some(e) => e.saturating_duration_since(std::time::Instant::now()).as_secs_f32(), None => t.remaining as f32 };
    let frac = if t.total > 0 { (left / t.total as f32).clamp(0.0, 1.0) } else { 0.0 };
    // (started, stopped, minutes added: it sweeps to where it is)
    let frac = stir::catch_up("timerring", &format!("{} {:?} {}", t.total, t.ends, t.timing), frac, if t.total > 0 { 750.0 } else { 420.0 });
    let on = stir::to("timeron", t.timing as u8 as f32, 260.0, OUT_CUBIC);
    // (paused: it rests, paler)
    let ink_now = lerp(alpha(ik.accent, 0.55), ik.accent, on);
    let beat = stir::to("timerthere", (t.total > 0) as u8 as f32, 420.0, crate::draw::OUT_BACK);
    ring(pm, cx, cy, r, 10.0 + 2.0 * (beat - beat.clamp(0.0, 1.0)).abs() * 8.0, frac, ink_now, ik.control, s);
    let secs = if t.timing && t.ends.is_some() { left.ceil() as u64 } else { t.remaining };
    let big = if t.total > 0 { crate::toolspage::fmt(secs) } else { "—".into() };
    stir::words(p, pm, "timerbig", &big, cx, cy - 4.0, 34.0, ik.text, 3, 0.5, true, s);
    let say = if t.total == 0 { "Pick a time".to_string() } else if t.remaining == 0 { "Done".into() } else if t.timing { format!("of {}", crate::toolspage::fmt(t.total)) } else { "Paused".into() };
    stir::words(p, pm, "timersay", &say, cx, cy + 26.0, 12.0, ik.sub, 0, 0.5, false, s);
    if t.timing && left > 0.0 {
        // (again when the ring has gone half a pixel on, and when the next second is up)
        let step = 0.5 * t.total as f32 / (2.0 * PI * r * s).max(1.0);
        stir::again_in(step.clamp(0.033, 1.0).min((left - left.floor()).max(0.004) + 0.004));
    }
    let mut yy = cy + r + 22.0;
    // (one going: Pause and Stop first, right under the ring. Last, they were past the bottom of a
    // short panel (#705)). They come and go with it, and what's under them makes room
    let (going, over) = (t.total > 0, t.total > 0 && t.remaining == 0);
    let k = stir::there("timerrow", going);
    if k > 0.01 {
        let half = (w - 8.0) / 2.0;
        let q = stir::to("timerstop", (!over) as u8 as f32, 260.0, OUT_CUBIC);
        let pw = w - (half + 8.0) * q;
        let pl = if over { crate::i18n::clear() } else if t.timing || !going { "Pause" } else { "Resume" };
        let ry = yy - 14.0 * (1.0 - k);
        button_as(p, pm, "timerpause", k, (x, ry, pw, 40.0), if over { "check" } else if t.timing || !going { "pause" } else { "play_arrow" }, pl, false, hover == Some(&Hit::Pause), &ik, s);
        if going { hits.push((x, yy, if over { w } else { half }, 40.0, Hit::Pause)); }
        if q > 0.01 {
            button_as(p, pm, "timerstop", k * q, (x + pw + 8.0, ry, half, 40.0), "stop_circle", "Stop", false, hover == Some(&Hit::Stop), &ik, s);
            if going && !over { hits.push((x + half + 8.0, yy, half, 40.0, Hit::Stop)); }
        }
        yy += 48.0 * k;
    }
    // add a minute or more to one running
    let k = stir::there("timeradd", going && !over);
    if k > 0.01 {
        let mut ax = x;
        let mut row = tiny_skia::Pixmap::new(pm.width(), (40.0 * s).ceil() as u32);
        for m in [1u32, 5, 10] {
            let l = format!("+{m} min");
            let hh = Hit::Add(m);
            let cw = match row.as_mut() { Some(r) => chip(p, &mut r.as_mut(), ax, 0.0, 28.0, &l, false, hover == Some(&hh), &ik, s), None => 0.0 };
            if going && !over { hits.push((ax, yy, cw, 28.0, hh)); }
            ax += cw + 6.0;
        }
        if let Some(r) = row { pm.draw_pixmap(0, ((yy - 14.0 * (1.0 - k)) * s).round() as i32, r.as_ref(), &tiny_skia::PixmapPaint { opacity: k.clamp(0.0, 1.0), ..Default::default() }, Transform::identity(), None); }
        yy += 40.0 * k;
    }
    // the usual lengths
    let presets = [1u32, 3, 5, 10, 15, 20, 25, 30, 45, 60, 90];
    let labels: Vec<String> = presets.iter().map(|m| if *m >= 60 { format!("{} h", *m as f32 / 60.0) } else { format!("{m} min") }).collect();
    let lref: Vec<&str> = labels.iter().map(|l| l.as_str()).collect();
    yy += chips(p, pm, x, yy, w, &lref, usize::MAX, |i| Hit::Preset(presets[i]), hover, &ik, s, hits) + 14.0;
    // your own length: less, more, start it
    for (bx, ic, hh) in [(x, "remove", Hit::Less), (x + 46.0, "add", Hit::More)] {
        let lit = hover == Some(&hh);
        let (k, g) = (stir::lit(&format!("tm{ic}"), lit), if lit { stir::give() } else { 1.0 });
        rbox(pm, bx + 20.0 * (1.0 - g), yy + 22.0 * (1.0 - g), 40.0 * g, 44.0 * g, 0.0, lerp(ik.high, ik.control, k), s);
        glyph_f(p, pm, ic, bx + 20.0, yy + 22.0, 20.0, ik.text, s, false);
        hits.push((bx, yy, 40.0, 44.0, hh));
    }
    let lbl = crate::i18n::trf("Start {} min", &[&(st.mins)]);
    button_as(p, pm, "timerstart", 1.0, (x + 92.0, yy, w - 92.0, 44.0), "play_arrow", &lbl, true, hover == Some(&Hit::Start), &ik, s);
    hits.push((x + 92.0, yy, w - 92.0, 44.0, Hit::Start));
    let _ = (yy, h);
}

fn bytes(b: u64) -> String { let g = b as f64 / 1_073_741_824.0; if g >= 1.0 { format!("{g:.1} GB") } else { format!("{:.0} MB", b as f64 / 1_048_576.0) } }

/// the system's numbers as one text (Copy)
pub fn report(st: &crate::stats::Stats) -> String {
    let mut l = vec![format!("CPU {}% · {}", st.cpu, crate::stats::temp_text(st.temp, "°")), crate::i18n::trf("Memory {}% ({} / {})", &[&(st.mem), &(bytes(st.mem_used)), &(bytes(st.mem_total))])];
    if st.vram_total > 0 || st.gpu > 0 { l.push(format!("GPU {}% · {:.0}°{}", st.gpu, st.gpu_temp, if st.gpu_watts > 0.0 { format!(" · {:.0} W", st.gpu_watts) } else { String::new() })); }
    if st.vram_total > 0 { l.push(crate::i18n::trf("Video memory {} / {}", &[&(bytes(st.vram_used)), &(bytes(st.vram_total))])); }
    l.join("\n")
}

#[allow(clippy::too_many_arguments)]
fn usage(p: &mut Painter, pm: &mut PixmapMut, s: f32, (x, y, w, h): (f32, f32, f32, f32), st: &State, d: &Data, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let ik = ink(p);
    let sx = d.stats;
    title(p, pm, x, y + 4.0, "System", &ik, s);
    let cw = text_w(p, "Copy", 12.0, 0, s) + 46.0;
    button(p, pm, x + w - cw, y, cw, 30.0, "content_copy", "Copy", false, hover == Some(&Hit::CopyReport), &ik, s);
    hits.push((x + w - cw, y, cw, 30.0, Hit::CopyReport));
    // four rings: CPU, memory, GPU, the CPU's temperature
    let rings = [(sx.cpu as f32 / 100.0, format!("{}%", sx.cpu), "CPU"), (sx.mem as f32 / 100.0, format!("{}%", sx.mem), "Memory"),
                 (sx.gpu as f32 / 100.0, format!("{}%", sx.gpu), "GPU"), ((sx.temp / 100.0).min(1.0), crate::stats::temp_text(sx.temp, "°"), "CPU temp")];
    let cell = w / 4.0;
    let r = (cell / 2.0 - 12.0).min(34.0);
    let ry = y + 44.0 + r;
    for (k, (f, v, l)) in rings.iter().enumerate() {
        let cx = x + cell * (k as f32 + 0.5);
        ring(pm, cx, ry, r, 6.0, *f, ik.accent, ik.control, s);
        let vw = text_w(p, v, 13.0, 5, s);
        p.text_k(pm, v, (cx - vw / 2.0) * s, ry * s, 13.0 * s, ik.text, 5);
        let lw = text_w(p, l, 11.0, 0, s);
        p.text_k(pm, l, (cx - lw / 2.0) * s, (ry + r + 16.0) * s, 11.0 * s, ik.sub, 0);
    }
    let mut yy = ry + r + 32.0;
    // the details
    let facts = [("memory_alt", "Memory", format!("{} / {}", bytes(sx.mem_used), bytes(sx.mem_total))),
        ("videogame_asset", "Video memory", if sx.vram_total > 0 { format!("{} / {}", bytes(sx.vram_used), bytes(sx.vram_total)) } else { "—".into() }),
        ("device_thermostat", "GPU", format!("{}{}{}", if sx.gpu_temp > 0.0 { format!("{:.0}°", sx.gpu_temp) } else { "—".into() }, if sx.gpu_watts > 0.0 { format!(" · {:.0} W", sx.gpu_watts) } else { String::new() }, if sx.gpu_clock > 0.0 { format!(" · {:.0} MHz", sx.gpu_clock) } else { String::new() }))];
    for (ic, l, v) in facts {
        rbox(pm, x, yy, w, 32.0, 0.0, ik.container, s);
        glyph_f(p, pm, ic, x + 16.0, yy + 16.0, 16.0, ik.accent, s, false);
        p.text_k(pm, l, (x + 32.0) * s, (yy + 16.0) * s, 12.0 * s, ik.sub, 0);
        let vw = text_w(p, &v, 12.0, 5, s);
        p.text_k(pm, &v, (x + w - 10.0 - vw) * s, (yy + 16.0) * s, 12.0 * s, ik.text, 5);
        yy += 36.0;
    }
    yy += 6.0;
    // the last minute, one of them
    let graphs = [("CPU", 0usize), ("Memory", 2), ("GPU", 1), ("Temperature", 3)];
    let names: Vec<&str> = graphs.iter().map(|g| g.0).collect();
    yy += chips(p, pm, x, yy, w, &names, st.graph, Hit::Graph, hover, &ik, s, hits) + 10.0;
    let hist: Vec<f32> = sx.hist[graphs[st.graph.min(3)].1].iter().copied().collect();
    let gh = (y + h - yy - 24.0).clamp(60.0, 200.0);
    rbox(pm, x, yy, w, gh, 4.0, ik.container, s);
    if hist.len() >= 2 {
        let fmt = |v: f32| if st.graph == 3 { format!("{:.0}°", v * 100.0) } else { format!("{:.0}%", v * 100.0) };
        let avg = hist.iter().sum::<f32>() / hist.len() as f32;
        let peak = hist.iter().copied().fold(0.0f32, f32::max);
        let cap = format!("now {} · avg {} · peak {}", fmt(*hist.last().unwrap_or(&0.0)), fmt(avg), fmt(peak));
        p.text_k(pm, &cap, (x + 10.0) * s, (yy + 14.0) * s, 11.0 * s, ik.sub, 0);
        let (gx, gy, gw, ghh) = (x + 8.0, yy + 26.0, w - 16.0, gh - 34.0);
        let n = 60.0;
        let mut line = PathBuilder::new();
        let mut area = PathBuilder::new();
        let start = n - hist.len() as f32;
        for (i, v) in hist.iter().enumerate() {
            let px = gx + gw * (start + i as f32) / (n - 1.0);
            let py = gy + ghh * (1.0 - v.clamp(0.0, 1.0));
            if i == 0 { line.move_to(px * s, py * s); area.move_to(px * s, (gy + ghh) * s); area.line_to(px * s, py * s); } else { line.line_to(px * s, py * s); area.line_to(px * s, py * s); }
        }
        area.line_to((gx + gw) * s, (gy + ghh) * s);
        area.close();
        if let Some(path) = area.finish() { let mut paint = Paint::default(); paint.set_color(alpha(ik.accent, 0.18)); paint.anti_alias = true; pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); }
        if let Some(path) = line.finish() { let mut paint = Paint::default(); paint.set_color(ik.accent); paint.anti_alias = true; pm.stroke_path(&path, &paint, &Stroke { width: 2.0 * s, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None); }
    }
    p.text_k(pm, "1 min ago", (x + 8.0) * s, (yy + gh + 10.0) * s, 10.0 * s, ik.sub, 0);
    let nw = text_w(p, "now", 10.0, 0, s);
    p.text_k(pm, "now", (x + w - 8.0 - nw) * s, (yy + gh + 10.0) * s, 10.0 * s, ik.sub, 0);
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_without_noise() {
        for (v, t) in [(1234567.89 + 0.0, "1234567.89"), (12345678.9, "12345678.9"), (19.99 * 100000.5, "1999009.995"), (0.1 + 0.2, "0.3"), (1e-6, "0.000001"), (-0.0, "0"), (1.0 / 3.0, "0.3333333333"), (123456789012.0, "123456789012"), (100.0, "100"), (9.9999999999999, "10")] { assert_eq!(super::nice(v), t); }
    }

    #[test]
    fn a_notes_lines_keep_every_letter() {
        let mut fits = |t: &str| t.chars().count() <= 6;
        let text = "one two three\n\nhttps://long.example/ab end";
        let l = super::note_lines(text, &mut fits);
        let all: Vec<char> = text.chars().collect();
        for (at, line) in &l { assert!(line.trim_end().chars().count() <= 6, "{line:?}"); assert_eq!(all[*at..*at + line.chars().count()].iter().collect::<String>(), *line); }
        assert_eq!(l.iter().map(|x| x.1.chars().count()).sum::<usize>() + 2, all.len());
        assert_eq!(l.last().unwrap().1, "end");
    }
    // (± only unwraps a "-( )" that holds the whole of it (#61))
    #[test]
    fn sign_wrap() {
        assert_eq!(super::wrapped_neg("-(2+3)"), Some("2+3"));
        assert_eq!(super::wrapped_neg("-(2)+(3)"), None);
        assert_eq!(super::wrapped_neg("-((2)+(3))"), Some("(2)+(3)"));
    }
    use super::*;
    /// its own big/small numbers read back (#58), factorials of whole numbers only (#60), an
    /// amount that isn't one is no answer (#62)
    #[test]
    fn exponents_factorials_amounts() {
        assert_eq!(compute("1.000000e-10", true, "0"), nice(1e-10));
        assert_eq!(compute("2e+3", true, "0"), "2000");
        assert_eq!(compute("2e", true, "0"), nice(2.0 * std::f64::consts::E));
        assert_eq!(compute("fact(5)", true, "0"), "120");
        assert_eq!(compute("fact(3.9)", true, "0"), "Error");
        assert_eq!(compute("fact(-1)", true, "0"), "Error");
        assert_eq!(compute("fact(171)", true, "0"), "Error");
        assert!(amount("1..5").is_nan());
        assert_eq!(amount(""), 0.0);
        assert_eq!(amount("2,5"), 2.5);
    }

    #[test]
    fn sums() {
        assert_eq!(compute("2+3×4", true, "0"), "14");
        assert_eq!(compute("-2^2", true, "0"), "-4");
        assert_eq!(compute("2^-1", true, "0"), "0.5");
        assert_eq!(compute("-(3)", true, "0"), "-3");
        assert_eq!(compute("2^10", true, "0"), "1024");
        assert_eq!(compute("sin(30)", true, "0"), "0.5");
        assert_eq!(compute("√(16)+50%", true, "0"), "4.5");
        assert_eq!(compute("2π", false, "0"), nice(2.0 * std::f64::consts::PI));
        assert_eq!(compute("ans×2", true, "21"), "42");
        assert_eq!(compute("fact(5)", true, "0"), "120");
        assert_eq!(compute("1/0", true, "0"), "Error");
        assert_eq!(compute("2+", true, "0"), "Error");
        assert_eq!(nice(convert(2, 0, 1, 100.0)), "212");
        assert_eq!(nice(convert(0, 1, 0, 1.5)), "1500");
    }
}

/// the theme's colours as they really are (the drawing keeps names for them): the accent, the text's, the error colour, the pad's
pub fn real_tones(p: &Painter) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
    let r = &p.colors.roles;
    (r.get("primary").copied().unwrap_or((198, 191, 255)), r.get("on_surface").copied().unwrap_or((229, 225, 233)), r.get("error").copied().unwrap_or((255, 180, 171)), r.get("surface_container").copied().unwrap_or((30, 30, 36)))
}

/// the drawing pad's room: the pad, then its tools, colours, size and Clear / Copy / Save
pub fn pad_box((x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32, f32, f32) { (x, y + 40.0, w, (h - 40.0 - 8.0 - 36.0 - 8.0 - 26.0 - 8.0 - 36.0).max(80.0)) }

thread_local! {
    /// the pad's drawing left out of the tool this time (pad_ink puts it on)
    pub static PAD_APART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// the grid and the drawing on the pad, cut to its rounded box (`pb`)
pub fn pad_ink(p: &mut Painter, pm: &mut PixmapMut, s: f32, sk: &crate::quickdraw::Sketch, pb: (f32, f32, f32, f32)) {
    use crate::quickdraw as qd;
    let ik = ink(p);
    let grid = sk.grid.clone();
    let (accent, text, danger, _) = real_tones(p);
    let (pw, ph) = ((pb.2 * s).round() as u32, (pb.3 * s).round() as u32);
    crate::prof::mark("pad box");
    qd::ready_now(p, sk, s, (accent, text, danger));
    {
        // (the pad's rounded box as a mask: made once for its size and place, not every frame)
        let r = crate::draw::theme_corner(pb.3.min(pb.2), 4.0);
        let mkey = (pm.width(), pm.height(), (pb.0 * s).to_bits(), (pb.1 * s).to_bits(), (pb.2 * s).to_bits(), (pb.3 * s).to_bits(), (r * s).to_bits());
        PAD_MASK.with(|cell| {
            let mut cell = cell.borrow_mut();
            if cell.as_ref().is_none_or(|(k, _)| *k != mkey) {
                let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
                if let Some(m) = &mut mask {
                    let mut b = PathBuilder::new();
                    if let Some(rect) = tiny_skia::Rect::from_xywh(pb.0 * s, pb.1 * s, pb.2 * s, pb.3 * s) {
                        let rr = (r * s).min(rect.width() / 2.0).min(rect.height() / 2.0);
                        let k = 0.5523 * rr;
                        let (x0, y0, x1, y1) = (rect.left(), rect.top(), rect.right(), rect.bottom());
                        b.move_to(x0 + rr, y0); b.line_to(x1 - rr, y0); b.cubic_to(x1 - rr + k, y0, x1, y0 + rr - k, x1, y0 + rr);
                        b.line_to(x1, y1 - rr); b.cubic_to(x1, y1 - rr + k, x1 - rr + k, y1, x1 - rr, y1);
                        b.line_to(x0 + rr, y1); b.cubic_to(x0 + rr - k, y1, x0, y1 - rr + k, x0, y1 - rr);
                        b.line_to(x0, y0 + rr); b.cubic_to(x0, y0 + rr - k, x0 + rr - k, y0, x0 + rr, y0); b.close();
                    }
                    if let Some(path) = b.finish() { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                }
                *cell = mask.map(|m| (mkey, m));
            }
            let mask = cell.as_ref().map(|(_, m)| m);
            crate::prof::mark("pad mask");
            qd::paint_pad_into(pm, (pb.0 * s).round() as i32, (pb.1 * s).round() as i32, mask, sk, pw, ph, s, &grid, alpha(ik.text, 0.22), accent, text, danger, true);
        });
    }
}

fn draw(p: &mut Painter, pm: &mut PixmapMut, s: f32, room: (f32, f32, f32, f32), st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::quickdraw as qd;
    let ik = ink(p);
    let (x, y, w, _h) = room;
    let sk = &st.draw;
    let grid = sk.grid.clone();
    let snap = sk.snap && grid != "off";
    title(p, pm, x, y + 4.0, "Draw", &ik, s);
    // the top: the grid (off → dots → lines), snapping to it, the zoom
    let tb = |p: &mut Painter, pm: &mut PixmapMut, bx: f32, icon: &str, hh: Hit, on: bool, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        if on || hover == Some(&hh) { rbox(pm, bx, y, 32.0, 32.0, -2.0, if on { ik.acc_box } else { ik.high }, s); }
        glyph_f(p, pm, icon, bx + 16.0, y + 16.0, 18.0, if on { ik.on_acc_box } else { ik.text }, s, on);
        hits.push((bx, y, 32.0, 32.0, hh));
    };
    let mut bx = x + w - 32.0;
    tb(p, pm, bx, "open_in_full", Hit::Board, false, hits); bx -= 34.0;
    tb(p, pm, bx, "fit_screen", Hit::Fit, false, hits); bx -= 34.0;
    tb(p, pm, bx, "zoom_in", Hit::ZoomIn, false, hits);
    let zl = if sk.z >= 10.0 { format!("{} %", (sk.z * 100.0).round()) } else { format!("{} %", (sk.z * 1000.0).round() / 10.0) };
    let zw = text_w(p, &zl, 12.0, 5, s) + 16.0;
    bx -= zw + 2.0;
    if hover == Some(&Hit::Zoom100) { rbox(pm, bx, y, zw, 32.0, -2.0, ik.high, s); }
    p.text_k(pm, &zl, (bx + 8.0) * s, (y + 16.0) * s, 12.0 * s, ik.text, 5);
    hits.push((bx, y, zw, 32.0, Hit::Zoom100));
    bx -= 34.0;
    tb(p, pm, bx, "zoom_out", Hit::ZoomOut, false, hits);
    bx -= 10.0;
    if grid != "off" {
        let sw = text_w(p, "Snap", 12.0, 0, s) + 40.0;
        bx -= sw;
        rbox(pm, bx, y, sw, 32.0, -2.0, if snap { ik.acc_box } else if hover == Some(&Hit::Snap) { ik.high } else { Color::TRANSPARENT }, s);
        glyph_f(p, pm, "grid_guides", bx + 15.0, y + 16.0, 17.0, if snap { ik.on_acc_box } else { ik.text }, s, false);
        p.text_k(pm, "Snap", (bx + 28.0) * s, (y + 16.0) * s, 12.0 * s, if snap { ik.on_acc_box } else { ik.text }, 0);
        hits.push((bx, y, sw, 32.0, Hit::Snap));
        bx -= 4.0;
    }
    let gl = match grid.as_str() { "off" => "No grid", "lines" => "Grid", _ => "Dots" };
    let gw = text_w(p, gl, 12.0, 0, s) + 40.0;
    bx -= gw;
    let gon = grid != "off";
    rbox(pm, bx, y, gw, 32.0, -2.0, if gon { ik.acc_box } else if hover == Some(&Hit::Grid) { ik.high } else { Color::TRANSPARENT }, s);
    glyph_f(p, pm, match grid.as_str() { "off" => "grid_off", "lines" => "grid_on", _ => "blur_on" }, bx + 15.0, y + 16.0, 17.0, if gon { ik.on_acc_box } else { ik.text }, s, false);
    p.text_k(pm, gl, (bx + 28.0) * s, (y + 16.0) * s, 12.0 * s, if gon { ik.on_acc_box } else { ik.text }, 0);
    hits.push((bx, y, gw, 32.0, Hit::Grid));

    // the pad: the grid and the drawing, cut to its rounded box
    let pb = pad_box(room);
    rbox(pm, pb.0, pb.1, pb.2, pb.3, 4.0, ik.container, s);
    let (accent, text, danger, _) = real_tones(p);
    // (held: drawn over the rest, which stays as it is meanwhile; see App::draw_quick)
    if !PAD_APART.with(|c| c.get()) { pad_ink(p, pm, s, sk, pb); }
    if sk.lines.is_empty() && !sk.busy() {
        let t = "Draw anywhere: the wheel zooms, the right button moves around";
        let tw = text_w(p, t, 11.5, 0, s);
        p.text_k(pm, t, (pb.0 + (pb.2 - tw) / 2.0) * s, (pb.1 + pb.3 / 2.0) * s, 11.5 * s, ik.sub, 0);
    }
    hits.push((pb.0, pb.1, pb.2, pb.3, Hit::Pad));

    // the tools, then undo and redo
    let mut ty = pb.1 + pb.3 + 8.0;
    let mut tx = x;
    for (id, icon, _) in qd::TOOLS {
        let hh = Hit::DTool(id);
        let on = sk.tool == *id;
        if on || hover == Some(&hh) { rbox(pm, tx, ty, 34.0, 34.0, -2.0, if on { ik.acc_box } else { ik.high }, s); }
        glyph_f(p, pm, icon, tx + 17.0, ty + 17.0, 19.0, if on { ik.on_acc_box } else { ik.text }, s, on);
        hits.push((tx, ty, 34.0, 34.0, hh));
        tx += 37.0;
    }
    for (k, (icon, hh, ok)) in [("undo", Hit::Undo, sk.can_undo()), ("redo", Hit::Redo, sk.can_redo())].into_iter().enumerate() {
        let ux = x + w - 34.0 * (2 - k) as f32 - 3.0 * (1 - k) as f32;
        if ok && hover == Some(&hh) { rbox(pm, ux, ty, 34.0, 34.0, -2.0, ik.high, s); }
        glyph_f(p, pm, icon, ux + 17.0, ty + 17.0, 19.0, if ok { ik.text } else { alpha(ik.text, 0.35) }, s, false);
        if ok { hits.push((ux, ty, 34.0, 34.0, hh)); }
    }
    ty += 34.0 + 8.0;
    // the colours
    let mut cx = x + 2.0;
    for i in 0..qd::INKS.len() {
        let (r, g, b) = qd::ink_rgb(i, accent, text, danger);
        let on = sk.ink == i;
        let hh = Hit::Ink(i);
        let col = crate::draw::c(r, g, b, 255);
        Painter::pill(pm, cx * s, ty * s, 24.0 * s, 24.0 * s, 12.0 * s, if on { ik.accent } else { alpha(ik.text, 0.25) });
        Painter::pill(pm, (cx + if on { 3.0 } else { 1.0 }) * s, (ty + if on { 3.0 } else { 1.0 }) * s, (if on { 18.0 } else { 22.0 }) * s, (if on { 18.0 } else { 22.0 }) * s, (if on { 9.0 } else { 11.0 }) * s, col);
        hits.push((cx, ty, 24.0, 24.0, hh));
        cx += 28.0;
        if cx + 24.0 > x + w { break; }
    }
    ty += 26.0 + 8.0;
    // the size, then Clear (twice), Copy and Save
    let armed = sk.clear_armed.is_some_and(|t| t.elapsed().as_millis() < 2500);
    let clear_w = if armed { text_w(p, "Clear?", 12.0, 0, s) + 50.0 } else { 34.0 };
    let tail = clear_w + 34.0 + 34.0 + 34.0 + 4.0 * 6.0;
    let sw = w - tail;
    rbox(pm, x, ty, sw, 34.0, 0.0, ik.control, s);
    let frac = (sk.size - 1.0) / 39.0;
    rbox(pm, x, ty, (sw * frac).max(34.0), 34.0, 0.0, ik.accent, s);
    glyph_f(p, pm, "line_weight", x + 17.0, ty + 17.0, 18.0, if frac > 0.08 { ik.on_accent } else { ik.text }, s, false);
    let lbl = format!("{} px", sk.size.round());
    let lw = text_w(p, &lbl, 11.0, 0, s);
    p.text_k(pm, &lbl, (x + sw - 12.0 - lw) * s, (ty + 17.0) * s, 11.0 * s, if frac > 0.9 { ik.on_accent } else { ik.sub }, 0);
    hits.push((x, ty, sw, 34.0, Hit::Size));
    let mut bx = x + sw + 6.0;
    let has = !sk.lines.is_empty();
    let dim = |c: Color| if has { c } else { alpha(c, 0.4) };
    let danger_c = p.colors.m("error", (255, 180, 171), 1.0);
    rbox(pm, bx, ty, clear_w, 34.0, 0.0, dim(if armed { danger_c } else { ik.control }), s);
    glyph_f(p, pm, "delete", bx + 17.0, ty + 17.0, 18.0, dim(if armed { ik.on_accent } else { ik.text }), s, false);
    if armed { p.text_k(pm, "Clear?", (bx + 32.0) * s, (ty + 17.0) * s, 12.0 * s, ik.on_accent, 0); }
    if has { hits.push((bx, ty, clear_w, 34.0, Hit::Clear)); }
    bx += clear_w + 6.0;
    // (Paste: a picture from the clipboard; always there, an empty pad takes one too)
    rbox(pm, bx, ty, 34.0, 34.0, 0.0, if hover == Some(&Hit::PasteDrawing) { ik.high } else { ik.control }, s);
    glyph_f(p, pm, "content_paste", bx + 17.0, ty + 17.0, 17.0, ik.text, s, false);
    hits.push((bx, ty, 34.0, 34.0, Hit::PasteDrawing));
    bx += 40.0;
    rbox(pm, bx, ty, 34.0, 34.0, 0.0, dim(if hover == Some(&Hit::CopyDrawing) { ik.high } else { ik.control }), s);
    glyph_f(p, pm, "content_copy", bx + 17.0, ty + 17.0, 17.0, dim(ik.text), s, false);
    if has { hits.push((bx, ty, 34.0, 34.0, Hit::CopyDrawing)); }
    bx += 40.0;
    rbox(pm, bx, ty, 34.0, 34.0, 0.0, dim(if hover == Some(&Hit::SaveDrawing) { alpha(ik.accent, 0.85) } else { ik.accent }), s);
    glyph_f(p, pm, "save", bx + 17.0, ty + 17.0, 18.0, dim(ik.on_accent), s, false);
    if has { hits.push((bx, ty, 34.0, 34.0, Hit::SaveDrawing)); }
}
