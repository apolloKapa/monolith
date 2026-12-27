//! Keyboard sounds (Settings → Sound → Keyboard sounds): a sound as each key goes down (and up), in
//! whatever app is in use. The sounds are made here, a pack from a few numbers, or come from a folder
//! of yours: plain files, or a pack made for Mechvibes. Only that a key was pressed is used: nothing
//! is kept or counted, none sound while the screen is locked. The keys come from keyfeed.rs; Bedrock
//! doesn't even say which one it was.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::keyfeed::Msg;

const RATE: u32 = 48000;
/// (id, name)
pub const PACKS: &[(&str, &str)] = &[("thock", "Thock"), ("clicky", "Clicky"), ("soft", "Soft"), ("typewriter", "Typewriter"), ("bubble", "Bubbles"), ("custom", "Your own folder")];

#[derive(Clone, PartialEq, Debug)]
struct Cfg { pack: String, folder: String, volume: f32, up: bool }
impl Cfg {
    fn of(v: &Value) -> Cfg {
        let k = &v["keysounds"];
        let home = std::env::var("HOME").unwrap_or_default();
        Cfg { pack: k["pack"].as_str().filter(|p| PACKS.iter().any(|x| x.0 == *p)).unwrap_or("thock").into(), folder: k["folder"].as_str().unwrap_or("").replacen('~', &home, 1),
            volume: k["volume"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) as f32, up: k["up"].as_bool() != Some(false) }
    }
}
static CFG: Mutex<Option<Cfg>> = Mutex::new(None);
static HUSH: AtomicBool = AtomicBool::new(false);
/// your folder had no sounds in it
static EMPTY: AtomicBool = AtomicBool::new(false);

/// running while it's switched on
#[derive(Default)]
pub struct Keys { feed: Option<crate::keyfeed::Feed> }
impl Keys {
    /// every second, and as the settings change. `full`: something covers the screen (asked for only
    /// when it matters)
    pub fn sync(&mut self, v: &Value, locked: bool, full: impl FnOnce() -> bool) {
        let on = v["keysounds"]["on"].as_bool() == Some(true) && !locked;
        if !on { self.feed = None; return; }
        if let Ok(mut c) = CFG.lock() { *c = Some(Cfg::of(v)); }
        HUSH.store(v["keysounds"]["full"].as_bool() != Some(true) && full(), Ordering::Relaxed);
        if self.feed.is_none() {
            let (tx, rx) = calloop::channel::channel::<Msg>();
            std::thread::Builder::new().name("keysounds".into()).spawn(move || run(rx)).ok();
            self.feed = Some(crate::keyfeed::typing(tx));
        }
    }
}

/// a few words typed, to hear a pack (Settings), whether it's on or not
pub fn demo(v: &Value) {
    if let Ok(mut c) = CFG.lock() { *c = Some(Cfg::of(v)); }
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, Ordering::Relaxed) { return; }
    HUSH.store(false, Ordering::Relaxed);
    let (tx, rx) = calloop::channel::channel::<Msg>();
    std::thread::spawn(move || run(rx));
    std::thread::spawn(move || {
        // ("monolith", a space, "hi", rubbed out once, Enter)
        for (c, gap) in [(50u32, 95u64), (24, 80), (49, 110), (24, 75), (38, 100), (23, 85), (20, 90), (35, 150), (57, 130), (35, 90), (23, 220), (14, 240), (28, 60)] {
            let _ = tx.send(Msg::Key(c, true));
            std::thread::sleep(Duration::from_millis(gap * 2 / 3));
            let _ = tx.send(Msg::Key(c, false));
            std::thread::sleep(Duration::from_millis(gap / 3));
        }
        std::thread::sleep(Duration::from_millis(400));
        ON.store(false, Ordering::Relaxed);
    });
}

/// what the page says beside its switch
pub fn note(v: &Value) -> Option<String> {
    let k = &v["keysounds"];
    if k["on"].as_bool() != Some(true) { return None; }
    if crate::keyfeed::SOURCE.load(Ordering::Relaxed) == 3 { return Some(crate::i18n::tr("Not allowed to hear the keys on this desktop: add yourself to the group \"input\" (sudo usermod -aG input $USER), then log out and in. On Bedrock it works as it is").into()); }
    if k["pack"] == "custom" && EMPTY.load(Ordering::Relaxed) { return Some(crate::i18n::tr("No sounds found in your folder").into()); }
    None
}

// ── the sounds ──

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Key(usize), Space, Enter, Back }
fn kind(c: u32) -> Kind { match c { 57 => Kind::Space, 28 | 96 => Kind::Enter, 14 | 111 => Kind::Back, _ => Kind::Key(c as usize % 5) } }
/// where a key is on the keyboard, -1 left to 1 right
fn place(c: u32) -> f32 {
    let row = |from: u32, wide: f32, at: f32| ((c - from) as f32 + at) / wide * 2.0 - 1.0;
    match c { 2..=14 => row(2, 14.0, 1.0), 15..=27 => row(15, 14.0, 0.5), 30..=40 => row(30, 14.0, 1.8), 42 | 29 | 58 | 1 => -0.9, 43..=53 => row(43, 14.0, 1.6), 28 => 0.8, 54 | 97 | 100 => 0.8, 71..=83 | 96 | 98 | 102..=111 => 1.0, _ => 0.0 }
}

type Buf = Arc<Vec<f32>>;
struct Bank { cfg: (String, String), keys: Vec<Buf>, space: Buf, enter: Buf, back: Buf, up: Option<Buf>, mech: std::collections::HashMap<u32, Buf> }

/// noise that comes out the same each time
struct Noise(u32);
impl Noise { fn next(&mut self) -> f32 { self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223); (self.0 >> 16) as f32 / 32768.0 - 1.0 } }

/// one knock: its ringing tones (Hz, how fast each dies in ms, how strong) and a burst of noise
/// between two frequencies
struct Knock { at: f32, tones: &'static [(f32, f32, f32)], noise: (f32, f32, f32, f32) }
fn knock(out: &mut Vec<f32>, k: &Knock, pitch: f32, long: f32, seed: u32) {
    let n0 = (k.at / 1000.0 * RATE as f32) as usize;
    let last = k.tones.iter().map(|t| t.1).fold(k.noise.1, f32::max) * long * 6.0;
    let n = (last / 1000.0 * RATE as f32) as usize;
    if out.len() < n0 + n { out.resize(n0 + n, 0.0); }
    let mut r = Noise(seed);
    let w = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz * pitch / RATE as f32).exp();
    let (lo, hi) = (w(k.noise.2), w(k.noise.3));
    let (mut a, mut b) = (0.0f32, 0.0f32);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let rise = (i as f32 / 24.0).min(1.0);
        let mut x: f32 = k.tones.iter().map(|(f, d, g)| (std::f32::consts::TAU * f * pitch * t).sin() * (-t * 1000.0 / (d * long)).exp() * g).sum();
        b += hi * (r.next() - b);
        a += lo * (b - a);
        x += (b - a) * 2.0 * k.noise.0 * (-t * 1000.0 / k.noise.1).exp();
        out[n0 + i] += x * rise * ((n - i) as f32 / (n as f32 * 0.3)).min(1.0);
    }
}
fn even(mut v: Vec<f32>, to: f32) -> Buf {
    let top = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if top > 0.0 { for x in &mut v { *x *= to / top; } }
    Arc::new(v)
}

const THOCK: &[Knock] = &[Knock { at: 0.0, tones: &[(168.0, 26.0, 0.9), (335.0, 20.0, 0.7), (612.0, 12.0, 0.35), (1240.0, 6.0, 0.12)], noise: (0.7, 5.0, 300.0, 3200.0) }];
const CLICKY: &[Knock] = &[Knock { at: 0.0, tones: &[(3900.0, 3.0, 0.45), (5600.0, 2.0, 0.25)], noise: (1.3, 1.6, 2500.0, 9000.0) }, Knock { at: 8.0, tones: &[(410.0, 11.0, 0.5), (905.0, 8.0, 0.3)], noise: (0.6, 4.0, 700.0, 6000.0) }];
const SOFT: &[Knock] = &[Knock { at: 0.0, tones: &[(148.0, 17.0, 0.8), (288.0, 11.0, 0.4)], noise: (0.5, 5.0, 150.0, 1400.0) }];
const TYPEWRITER: &[Knock] = &[Knock { at: 0.0, tones: &[(1850.0, 30.0, 0.3), (2960.0, 24.0, 0.22), (4400.0, 16.0, 0.12), (228.0, 18.0, 0.7)], noise: (1.4, 3.0, 1200.0, 9000.0) }];
const BELL: Knock = Knock { at: 45.0, tones: &[(2093.0, 170.0, 0.3), (5230.0, 80.0, 0.08)], noise: (0.0, 1.0, 1000.0, 2000.0) };

/// a bubble: a note that slides up and is gone
fn bubble(from: f32, to: f32, ms: f32) -> Vec<f32> {
    let n = (ms / 1000.0 * RATE as f32) as usize;
    let mut ph = 0.0f32;
    (0..n).map(|i| { let k = i as f32 / n as f32; ph += std::f32::consts::TAU * (from + (to - from) * k * k) / RATE as f32; ph.sin() * (std::f32::consts::PI * k.powf(0.6)).sin().max(0.0) }).collect()
}

fn made(pack: &str) -> Bank {
    let hits: &[Knock] = match pack { "clicky" => CLICKY, "soft" => SOFT, "typewriter" => TYPEWRITER, _ => THOCK };
    let gain = match pack { "soft" => 0.45, "bubble" => 0.4, _ => 0.7 };
    let one = |pitch: f32, long: f32, loud: f32, seed: u32| {
        if pack == "bubble" { return even(bubble(430.0 * pitch, 980.0 * pitch, 60.0 * long), gain * loud); }
        let mut v = Vec::new();
        for k in hits { knock(&mut v, k, pitch, long, seed); }
        even(v, gain * loud)
    };
    let enter = if pack == "typewriter" { let mut v = Vec::new(); for k in hits { knock(&mut v, k, 0.88, 1.2, 77); } knock(&mut v, &BELL, 1.0, 1.0, 5); even(v, gain) } else { one(0.86, 1.25, 1.05, 77) };
    Bank { cfg: (pack.into(), String::new()), keys: (0..5).map(|i| one(0.95 + i as f32 * 0.025, 1.0, 0.92 + (i * 3 % 5) as f32 * 0.02, 11 + i as u32)).collect(),
        space: one(0.74, 1.35, 1.1, 31), enter, back: one(1.12, 0.9, 0.95, 53), up: Some(one(1.55, 0.55, 0.32, 91)), mech: Default::default() }
}

// ── your own folder ──

/// a sound file as numbers (ffmpeg)
fn read(p: &std::path::Path) -> Option<Vec<f32>> {
    let o = std::process::Command::new("ffmpeg").args(["-v", "quiet", "-nostdin", "-protocol_whitelist", "file", "-i"]).arg(p).args(["-t", "120", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"]).stdin(std::process::Stdio::null()).output().ok()?;
    let v: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0)).collect();
    (!v.is_empty()).then_some(v)
}
/// the number Mechvibes has for a key: the same but for the ones added to the first keyboards
fn mech_code(c: u32) -> u32 { match c { 96 => 3612, 97 => 3613, 98 => 3637, 100 => 3640, 102 => 3655, 103 => 57416, 104 => 3657, 105 => 57419, 106 => 57421, 107 => 3663, 108 => 57424, 109 => 3665, 110 => 3666, 111 => 3667, 125 => 3675, 126 => 3676, _ => c } }

/// Mechvibes' config.json: one long file and where each key is in it, or a file for each key
fn mechvibes(dir: &std::path::Path, v: &Value) -> std::collections::HashMap<u32, Buf> {
    let mut out = std::collections::HashMap::new();
    let Some(d) = v["defines"].as_object() else { return out };
    // (a name in it is a file of this folder and nowhere else)
    let file = |n: &str| std::path::Path::new(n).file_name().map(|n| dir.join(n));
    let whole = if v["key_define_type"] == "single" { v["sound"].as_str().and_then(file).and_then(|p| read(&p)) } else { None };
    let mut had: std::collections::HashMap<String, Option<Buf>> = Default::default();
    for (k, x) in d.iter().take(200) {
        let Ok(k) = k.parse::<u32>() else { continue };
        let b = if let (Some(w), Some(a)) = (&whole, x.as_array()) {
            let at = |i: usize| (a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0).clamp(0.0, 1e6) / 1000.0 * RATE as f64) as usize;
            let from = at(0).min(w.len());
            Some(Arc::new(w[from..(from + at(1)).min(w.len())].to_vec()))
        } else if let Some(n) = x.as_str() {
            had.entry(n.into()).or_insert_with(|| file(n).and_then(|p| read(&p)).map(Arc::new)).clone()
        } else { None };
        if let Some(b) = b.filter(|b| !b.is_empty()) { out.insert(k, b); }
    }
    out
}

fn own(dir: &str) -> Option<Bank> {
    if dir.is_empty() { return None; }
    let d = std::path::Path::new(dir);
    let mut b = made("thock");
    b.up = None;
    if let Some(v) = std::fs::read_to_string(d.join("config.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        b.mech = mechvibes(d, &v);
        let mut l: Vec<_> = b.mech.iter().collect();
        l.sort_by_key(|x| *x.0);
        let keys: Vec<Buf> = l.into_iter().filter(|(k, _)| (16..=50).contains(*k)).take(5).map(|x| x.1.clone()).collect();
        if b.mech.is_empty() || keys.is_empty() { return None; }
        b.keys = keys;
        return Some(b);
    }
    let named = |n: &str| ["wav", "ogg", "mp3", "flac", "opus"].iter().map(|e| d.join(format!("{n}.{e}"))).find(|p| p.is_file()).and_then(|p| read(&p)).map(Arc::new);
    let keys: Vec<Buf> = ["key", "key1", "key2", "key3", "key4", "key5"].iter().filter_map(|n| named(n)).collect();
    let first = keys.first()?.clone();
    (b.space, b.enter, b.back, b.up) = (named("space").unwrap_or(first.clone()), named("enter").unwrap_or(first.clone()), named("back").unwrap_or(first), named("up"));
    b.keys = keys;
    Some(b)
}
fn bank(c: &Cfg) -> Bank {
    let mut b = if c.pack == "custom" { let o = own(&c.folder); EMPTY.store(o.is_none(), Ordering::Relaxed); o.unwrap_or_else(|| made("thock")) } else { made(&c.pack) };
    b.cfg = (c.pack.clone(), c.folder.clone());
    b
}

// ── playing them ──

struct Voice { b: Buf, at: usize, l: f32, r: f32 }
/// what a key's press or release sounds like
fn voice(b: &Bank, c: &Cfg, code: u32, down: bool) -> Option<Voice> {
    let s = if !down { if !c.up { return None; } b.up.clone()? } else if let Some(x) = b.mech.get(&mech_code(code)) { x.clone() }
        else { match kind(code) { Kind::Space => b.space.clone(), Kind::Enter => b.enter.clone(), Kind::Back => b.back.clone(), Kind::Key(i) => b.keys[i % b.keys.len()].clone() } };
    // (a little to the side its key is on; twice as loud to the ear is about a square)
    let (p, g) = (place(code) * 0.25, c.volume * c.volume * 1.6);
    Some(Voice { b: s, at: 0, l: g * (1.0 - p), r: g * (1.0 + p) })
}
/// five thousandths of a second of what sounds now, both sides
const BLOCK: usize = 240;
fn mix(v: &mut Vec<Voice>, out: &mut Vec<u8>) {
    out.clear();
    for i in 0..BLOCK {
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for x in v.iter() { if let Some(s) = x.b.get(x.at + i) { l += s * x.l; r += s * x.r; } }
        // (many at once round off instead of crackling)
        for s in [l, r] { out.extend_from_slice(&((s.tanh() * 32000.0) as i16).to_le_bytes()); }
    }
    for x in v.iter_mut() { x.at += BLOCK; }
    v.retain(|x| x.at < x.b.len());
}

fn run(rx: calloop::channel::Channel<Msg>) {
    let mut b: Option<Bank> = None;
    let mut quit = false;
    while !quit {
        let mut v: Vec<Voice> = Vec::new();
        let mut take = |m: Msg, v: &mut Vec<Voice>| {
            let Msg::Key(c, down) = m else { return };
            if HUSH.load(Ordering::Relaxed) { return; }
            let Some(cfg) = CFG.lock().ok().and_then(|c| c.clone()) else { return };
            if cfg.volume <= 0.0 { return; }
            if b.as_ref().is_none_or(|b| b.cfg != (cfg.pack.clone(), cfg.folder.clone())) { b = Some(bank(&cfg)); }
            if v.len() >= 24 { v.remove(0); }
            if let Some(x) = b.as_ref().and_then(|b| voice(b, &cfg, c, down)) { v.push(x); }
        };
        match rx.recv() { Ok(m) => take(m, &mut v), Err(_) => return }
        if v.is_empty() { continue; }
        let Some(mut o) = Out::open() else { std::thread::sleep(Duration::from_secs(5)); continue };
        let (mut buf, mut last) = (Vec::with_capacity(BLOCK * 4), Instant::now());
        // (open for a few seconds after the last key, silent: opening it takes a moment)
        while !v.is_empty() || last.elapsed() < Duration::from_secs(8) && !quit {
            loop { match rx.try_recv() { Ok(m) => { take(m, &mut v); last = Instant::now(); } Err(std::sync::mpsc::TryRecvError::Empty) => break, Err(_) => { quit = true; break; } } }
            mix(&mut v, &mut buf);
            if !o.write(&buf) { break; }
        }
    }
}

/// where the sound goes: PulseAudio's or PipeWire's own library, else a player fed as it goes
enum Out { Pulse(*mut libc::c_void, Pulse), Pipe(std::process::Child) }
#[derive(Clone, Copy)]
struct Pulse { write: unsafe extern "C" fn(*mut libc::c_void, *const libc::c_void, usize, *mut i32) -> i32, free: unsafe extern "C" fn(*mut libc::c_void) }
#[repr(C)] struct Spec { format: i32, rate: u32, channels: u8 }
#[repr(C)] struct Attr { maxlength: u32, tlength: u32, prebuf: u32, minreq: u32, fragsize: u32 }
type New = unsafe extern "C" fn(*const libc::c_char, *const libc::c_char, i32, *const libc::c_char, *const libc::c_char, *const Spec, *const libc::c_void, *const Attr, *mut i32) -> *mut libc::c_void;

impl Out {
    fn open() -> Option<Out> {
        if crate::audio::pulse_ok() { if let Some(o) = Out::pulse() { return Some(o); } }
        use std::os::fd::AsRawFd;
        let raw: (&str, &[&str]) = if crate::launcher::on_path("aucat") { ("aucat", &["-h", "raw", "-e", "s16le", "-r", "48000", "-c", "0:1", "-b", "1920", "-i", "-"]) }
            else if crate::launcher::on_path("aplay") { ("aplay", &["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2", "--buffer-time=30000", "-"]) } else { return None };
        let c = std::process::Command::new(raw.0).args(raw.1).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok()?;
        // (little waits in between: what's in the pipe is heard that much later)
        #[cfg(target_os = "linux")]
        if let Some(i) = &c.stdin { unsafe { libc::fcntl(i.as_raw_fd(), libc::F_SETPIPE_SZ, 4096); } }
        #[cfg(not(target_os = "linux"))]
        let _ = c.stdin.as_ref().map(|i| i.as_raw_fd());
        Some(Out::Pipe(c))
    }
    fn pulse() -> Option<Out> {
        use crate::livegpu::{sym, Lib};
        unsafe {
            let lib = Lib::open(&["libpulse-simple.so.0", "libpulse-simple.so"]).ok()?;
            let new: New = sym(&lib, b"pa_simple_new\0").ok()?;
            let p = Pulse { write: sym(&lib, b"pa_simple_write\0").ok()?, free: sym(&lib, b"pa_simple_free\0").ok()? };
            // (16-bit, both sides; a fiftieth of a second waiting at most)
            let (spec, attr) = (Spec { format: 3, rate: RATE, channels: 2 }, Attr { maxlength: u32::MAX, tlength: 3840, prebuf: 0, minreq: 960, fragsize: u32::MAX });
            let mut e = 0;
            let h = new(std::ptr::null(), c"Monolith".as_ptr(), 1, std::ptr::null(), c"Keyboard sounds".as_ptr(), &spec, std::ptr::null(), &attr, &mut e);
            // (not made ready first: an Out of nothing would be freed as it's thrown away, and that ends the shell)
            if h.is_null() { return None; }
            Some(Out::Pulse(h, p))
        }
    }
    fn write(&mut self, b: &[u8]) -> bool {
        use std::io::Write;
        match self {
            Out::Pulse(h, p) => { let mut e = 0; unsafe { (p.write)(*h, b.as_ptr() as _, b.len(), &mut e) == 0 } }
            Out::Pipe(c) => c.stdin.as_mut().is_some_and(|i| i.write_all(b).is_ok()),
        }
    }
}
impl Drop for Out {
    fn drop(&mut self) { match self { Out::Pulse(h, p) => unsafe { (p.free)(*h) }, Out::Pipe(c) => { let _ = c.kill(); let _ = c.wait(); } } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_sound_and_end() {
        for (id, _) in &PACKS[..5] {
            let b = made(id);
            for (n, s) in b.keys.iter().chain([&b.space, &b.enter, &b.back]).chain(b.up.as_ref()).enumerate() {
                let top = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!((0.05..=0.9).contains(&top) && s.iter().all(|x| x.is_finite()), "{id} {n} {top}");
                assert!(s.len() < RATE as usize * 11 / 10 && s[s.len() - 5..].iter().all(|x| x.abs() < 0.02), "{id} {n}: ends quietly");
            }
        }
        // (written to listen to and look at: MONOLITH_TEST_KEYS=folder)
        if let Some(d) = std::env::var_os("MONOLITH_TEST_KEYS") { for (id, _) in &PACKS[..5] {
            let b = made(id);
            let mut all = Vec::new();
            for s in [&b.keys[0], &b.keys[2], &b.space, &b.back, &b.enter] { let mut x = s.to_vec(); x.resize(x.len().max(12000), 0.0); all.extend(x); }
            std::fs::write(std::path::Path::new(&d).join(format!("{id}.raw")), all.iter().flat_map(|x| ((x * 32000.0) as i16).to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        } }
    }

    #[test]
    fn keys_are_mixed() {
        let (b, c) = (made("thock"), Cfg { pack: "thock".into(), folder: String::new(), volume: 0.5, up: true });
        // Q to the left, P to the right
        let (q, p) = (voice(&b, &c, 16, true).unwrap(), voice(&b, &c, 25, true).unwrap());
        assert!(q.l > q.r && p.r > p.l);
        assert!(voice(&b, &Cfg { up: false, ..c.clone() }, 16, false).is_none() && voice(&b, &c, 16, false).is_some());
        assert_eq!((kind(57), kind(28), kind(14)), (Kind::Space, Kind::Enter, Kind::Back));
        let mut v: Vec<Voice> = (0..20).map(|_| voice(&b, &Cfg { volume: 1.0, ..c.clone() }, 57, true).unwrap()).collect();
        let mut out = Vec::new();
        let mut n = 0;
        while !v.is_empty() && n < 1000 { mix(&mut v, &mut out); assert_eq!(out.len(), BLOCK * 4); n += 1; }
        assert!(n > 5 && n < 300);
    }

    /// no sound server there: no sound, and the shell goes on (cargo test -- --ignored nowhere_to_play)
    #[test]
    #[ignore = "in a home with no sound server"]
    fn nowhere_to_play() { assert!(Out::pulse().is_none()); }

    #[test]
    fn a_mechvibes_folder() {
        if !crate::launcher::on_path("ffmpeg") { return; }
        let d = std::env::temp_dir().join(format!("monolith-keys-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ok = std::process::Command::new("ffmpeg").args(["-v", "quiet", "-y", "-f", "lavfi", "-i", "sine=440:d=1"]).arg(d.join("all.wav")).status().is_ok_and(|s| s.success());
        assert!(ok);
        std::fs::write(d.join("config.json"), r#"{"key_define_type":"single","sound":"../../all.wav","defines":{"30":[100,50],"57":[300,80],"57416":[0,20],"99":null}}"#).unwrap();
        let b = own(&d.to_string_lossy()).unwrap();
        assert_eq!((b.mech.len(), b.mech[&30].len(), b.mech[&57].len(), b.keys.len()), (3, 2400, 3840, 1));
        assert_eq!(mech_code(103), 57416);
        std::fs::remove_file(d.join("config.json")).unwrap();
        assert!(own(&d.to_string_lossy()).is_none());
        std::fs::rename(d.join("all.wav"), d.join("key1.wav")).unwrap();
        assert_eq!(own(&d.to_string_lossy()).map(|b| b.keys.len()), Some(1));
        let _ = std::fs::remove_dir_all(&d);
    }
}
