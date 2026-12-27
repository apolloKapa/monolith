//! The graphics card's use where the kernel has no number for it. AMD's driver writes one
//! (gpu_busy_percent, stats.rs); Intel's and NVIDIA's don't, and those cards showed "—" everywhere.
//!   Intel (i915, xe): the time each program had the card, which the kernel keeps beside the files
//!     it has open (/proc/<pid>/fdinfo, drm-usage-stats); an older kernel: how long the card slept
//!   NVIDIA: its own library (NVML), as nvidia-smi asks it; without it (nouveau) the sensors only.
//!     A laptop's card that sleeps is left asleep: asked, it wakes and stays up
//! Read once a second on a thread of its own, while somebody looks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// a card as last read
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Read {
    /// where it sits ("0000:00:02.0")
    pub slot: String,
    /// in use, percent; None: nothing says so
    pub busy: Option<u32>,
    pub temp: Option<f32>, pub watts: Option<f32>, pub clock: Option<f32>,
    /// its own memory (bytes): in use, all of it (0: it has none of its own)
    pub vram: (u64, u64),
    /// part of the processor: the computer's memory is its memory, the processor's heat its heat
    pub inside: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Card { dir: PathBuf, dev: PathBuf, slot: String, nvidia: bool, driver: String }

/// Intel's and NVIDIA's cards here (`sys`: /sys)
fn cards(sys: &Path) -> Vec<Card> {
    let mut l: Vec<Card> = std::fs::read_dir(sys.join("class/drm")).ok().into_iter().flatten().flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.strip_prefix("card")?.bytes().all(|b| b.is_ascii_digit()) { return None; }
        let dev = std::fs::canonicalize(e.path().join("device")).ok()?;
        let nvidia = match std::fs::read_to_string(dev.join("vendor")).ok()?.trim() { "0x10de" => true, "0x8086" => false, _ => return None };
        let driver = std::fs::canonicalize(dev.join("driver")).ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        Some(Card { dir: e.path(), slot: dev.file_name()?.to_string_lossy().into_owned(), dev, nvidia, driver })
    }).collect();
    l.sort_by(|a, b| a.slot.cmp(&b.slot));
    l
}

/// every graphics card here, whoever made it: where each sits ("0000:01:00.0")
fn slots(sys: &Path) -> Vec<String> {
    let mut l: Vec<String> = std::fs::read_dir(sys.join("class/drm")).ok().into_iter().flatten().flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.strip_prefix("card")?.bytes().all(|b| b.is_ascii_digit()) { return None; }
        let dev = std::fs::canonicalize(e.path().join("device")).ok()?;
        matches!(std::fs::read_to_string(dev.join("vendor")).ok()?.trim(), "0x10de" | "0x8086" | "0x1002").then(|| dev.file_name().map(|n| n.to_string_lossy().into_owned())).flatten()
    }).collect();
    l.sort();
    l.dedup();
    l
}
/// more than one card: which of them is shown can be picked (Settings → System monitor → Graphics card)
pub fn several() -> bool { static N: OnceLock<bool> = OnceLock::new(); *N.get_or_init(|| slots(Path::new("/sys")).len() > 1) }
/// the cards to pick from, with their names (two of the same: where they sit as well)
pub fn to_pick() -> Vec<(String, String)> { with_names(slots(Path::new("/sys")), crate::sysdrop::card_name) }
fn with_names(l: Vec<String>, name: impl Fn(&str) -> String) -> Vec<(String, String)> {
    let names: Vec<String> = l.iter().map(|s| { let n = name(s); if n.is_empty() { s.clone() } else { n } }).collect();
    let twice = |n: &String| names.iter().filter(|x| *x == n).count() > 1;
    l.into_iter().enumerate().map(|(i, s)| { let n = &names[i]; let n = if twice(n) && *n != s { format!("{n} ({s})") } else { n.clone() }; (s, n) }).collect()
}

fn num(p: PathBuf) -> Option<f64> { std::fs::read_to_string(p).ok()?.trim().parse().ok() }

/// a card's own sensors (its hwmon): °C, W, and the clock (MHz)
fn sensors(c: &Card) -> (Option<f32>, Option<f32>, Option<f32>) {
    let mon = std::fs::read_dir(c.dev.join("hwmon")).ok().and_then(|r| r.flatten().map(|e| e.path()).next());
    let m = |f: &str| mon.as_ref().and_then(|m| num(m.join(f)));
    let temp = m("temp1_input").or_else(|| m("temp2_input")).map(|v| (v / 1000.0) as f32);
    let watts = m("power1_average").or_else(|| m("power1_input")).map(|v| (v / 1e6) as f32);
    let clock = ["gt_act_freq_mhz", "gt/gt0/rps_act_freq_mhz", "device/tile0/gt0/freq0/act_freq"].iter().find_map(|f| num(c.dir.join(f))).map(|v| v as f32);
    (temp, watts, clock)
}

// ── what programs had of the card (fdinfo) ──

/// one program's counters on one card, out of its fdinfo
#[derive(Clone, Default, Debug, PartialEq)]
struct Client { driver: String, slot: String, id: u64,
    /// each engine: ns busy (i915), or cycles busy and all cycles (xe)
    ns: HashMap<String, u64>, cycles: HashMap<String, (u64, u64)>, many: HashMap<String, u64> }

fn client(text: &str) -> Option<Client> {
    let mut c = Client::default();
    let mut has_id = false;
    for l in text.lines() {
        let Some((k, v)) = l.strip_prefix("drm-").and_then(|l| l.split_once(':')) else { continue };
        let v = v.trim();
        let n = || v.split_whitespace().next().and_then(|v| v.parse::<u64>().ok());
        if k == "driver" { c.driver = v.into(); }
        else if k == "pdev" { c.slot = v.into(); }
        else if k == "client-id" { if let Some(n) = n() { c.id = n; has_id = true; } }
        else if let Some(e) = k.strip_prefix("engine-capacity-") { if let Some(n) = n() { c.many.insert(e.into(), n.max(1)); } }
        else if let Some(e) = k.strip_prefix("engine-") { if let Some(n) = n() { c.ns.insert(e.into(), n); } }
        else if let Some(e) = k.strip_prefix("total-cycles-") { if let Some(n) = n() { c.cycles.entry(e.into()).or_default().1 = n; } }
        else if let Some(e) = k.strip_prefix("cycles-") { if let Some(n) = n() { c.cycles.entry(e.into()).or_default().0 = n; } }
    }
    (has_id && !(c.ns.is_empty() && c.cycles.is_empty())).then_some(c)
}

/// the files programs have the cards open with (`proc`: /proc): your own programs', the others can't be read
fn open_cards(proc: &Path) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::getuid() };
    let mut out = Vec::new();
    for p in std::fs::read_dir(proc).ok().into_iter().flatten().flatten() {
        if !p.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) || p.metadata().map_or(true, |m| m.uid() != me) { continue; }
        for f in std::fs::read_dir(p.path().join("fd")).ok().into_iter().flatten().flatten() {
            if std::fs::read_link(f.path()).is_ok_and(|l| l.starts_with("/dev/dri")) { out.push(p.path().join("fdinfo").join(f.file_name())); }
        }
    }
    out
}

/// the counters of everybody on the cards, each program's once (it may have a card open many times)
fn clients(files: &[PathBuf]) -> HashMap<(String, u64), Client> {
    files.iter().filter_map(|f| client(&std::fs::read_to_string(f).ok()?)).map(|c| ((c.slot.clone(), c.id), c)).collect()
}

/// how busy `slot` was between two looks `secs` apart, percent: its busiest engine. None: nobody
/// there has counters (an old kernel)
fn used(was: &HashMap<(String, u64), Client>, now: &HashMap<(String, u64), Client>, slot: &str, secs: f64) -> Option<u32> {
    let mut any = false;
    let (mut each, mut cyc): (HashMap<&str, f64>, HashMap<&str, (f64, u64)>) = Default::default();
    for (k, c) in now.iter().filter(|(k, _)| k.0 == slot) {
        any = true;
        // (one new here: from its next look on)
        let Some(w) = was.get(k) else { continue };
        for (e, n) in &c.ns {
            let many = *c.many.get(e).unwrap_or(&1) as f64;
            if let Some(b) = w.ns.get(e) { *each.entry(e).or_default() += n.saturating_sub(*b) as f64 / 1e9 / secs.max(0.01) / many; }
        }
        for (e, n) in &c.cycles {
            let many = *c.many.get(e).unwrap_or(&1) as f64;
            if let Some(b) = w.cycles.get(e) { let x = cyc.entry(e).or_default(); x.0 += n.0.saturating_sub(b.0) as f64 / many; x.1 = x.1.max(n.1.saturating_sub(b.1)); }
        }
    }
    if !any { return None; }
    let top = each.values().copied().chain(cyc.values().map(|(b, all)| if *all > 0 { b / *all as f64 } else { 0.0 })).fold(0.0, f64::max);
    Some((top * 100.0).round().clamp(0.0, 100.0) as u32)
}

/// how long an Intel card has slept so far (ms): what an older kernel has
fn slept(c: &Card) -> Option<f64> {
    ["gt/gt0/rc6_residency_ms", "power/rc6_residency_ms", "device/tile0/gt0/gtidle/idle_residency_ms"].iter().find_map(|f| num(c.dir.join(f)))
}

#[derive(Default)]
struct Intel { files: Vec<PathBuf>, looked: Option<Instant>, was: HashMap<(String, u64), Client>, at: Option<Instant>, slept: HashMap<String, f64> }
impl Intel {
    /// this second's counters, and how long since the last
    fn look(&mut self, proc: &Path) -> (HashMap<(String, u64), Client>, f64) {
        // (who has a card open: looked for every 4 s, it's the dear part)
        if self.looked.is_none_or(|t| t.elapsed() >= Duration::from_secs(4)) { self.files = open_cards(proc); self.looked = Some(Instant::now()); }
        let now = clients(&self.files);
        let secs = self.at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        self.at = Some(Instant::now());
        (now, secs)
    }
    fn busy(&mut self, c: &Card, now: &HashMap<(String, u64), Client>, secs: f64) -> Option<u32> {
        let rest = slept(c);
        let before = rest.and_then(|r| self.slept.insert(c.slot.clone(), r));
        if secs <= 0.0 { return None; }
        used(&self.was, now, &c.slot, secs).or_else(|| Some((100.0 - (rest? - before?).max(0.0) / (secs * 10.0)).round().clamp(0.0, 100.0) as u32))
    }
}

// ── NVIDIA's library ──

type Dev = *mut libc::c_void;
#[repr(C)] struct Util { gpu: u32, memory: u32 }
#[repr(C)] struct Mem { total: u64, free: u64, used: u64 }
struct Nvml {
    init: unsafe extern "C" fn() -> i32, stop: unsafe extern "C" fn() -> i32,
    find: unsafe extern "C" fn(*const libc::c_char, *mut Dev) -> i32,
    util: unsafe extern "C" fn(Dev, *mut Util) -> i32,
    mem: unsafe extern "C" fn(Dev, *mut Mem) -> i32,
    temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
    power: unsafe extern "C" fn(Dev, *mut u32) -> i32,
    clock: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32,
}
impl Nvml {
    fn load() -> Option<Nvml> {
        unsafe {
            let h = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if h.is_null() { return None; }
            let s = |n: &std::ffi::CStr| { let p = libc::dlsym(h, n.as_ptr()); (!p.is_null()).then_some(p) };
            Some(Nvml { init: std::mem::transmute(s(c"nvmlInit_v2")?), stop: std::mem::transmute(s(c"nvmlShutdown")?),
                find: std::mem::transmute(s(c"nvmlDeviceGetHandleByPciBusId_v2")?), util: std::mem::transmute(s(c"nvmlDeviceGetUtilizationRates")?),
                mem: std::mem::transmute(s(c"nvmlDeviceGetMemoryInfo")?), temp: std::mem::transmute(s(c"nvmlDeviceGetTemperature")?),
                power: std::mem::transmute(s(c"nvmlDeviceGetPowerUsage")?), clock: std::mem::transmute(s(c"nvmlDeviceGetClockInfo")?) })
        }
    }
    /// everything it says of the card at `slot`
    fn read(&self, slot: &str, r: &mut Read) -> bool {
        let Ok(id) = std::ffi::CString::new(slot) else { return false };
        unsafe {
            let mut d: Dev = std::ptr::null_mut();
            if (self.find)(id.as_ptr(), &mut d) != 0 { return false; }
            let mut u = Util { gpu: 0, memory: 0 };
            if (self.util)(d, &mut u) == 0 { r.busy = Some(u.gpu.min(100)); }
            let mut m = Mem { total: 0, free: 0, used: 0 };
            if (self.mem)(d, &mut m) == 0 { r.vram = (m.used, m.total); }
            let mut n = 0u32;
            if (self.temp)(d, 0, &mut n) == 0 { r.temp = Some(n as f32); }
            if (self.power)(d, &mut n) == 0 { r.watts = Some(n as f32 / 1000.0); }
            if (self.clock)(d, 0, &mut n) == 0 { r.clock = Some(n as f32); }
        }
        true
    }
}

/// NVIDIA's library in use, or let go so the card can sleep
#[derive(Default)]
struct Nvidia { lib: Option<Option<Nvml>>, up: bool, idle: u32, let_go: Option<Instant>,
    /// what it said last (shown while it's let go: its memory and heat would come and go)
    last: Read }
impl Nvidia {
    /// the card at `c` read; None: asleep (left so), or nothing answers
    fn read(&mut self, c: &Card, r: &mut Read) {
        let says = |f: &str| std::fs::read_to_string(c.dev.join("power").join(f)).unwrap_or_default().trim().to_string();
        if says("runtime_status") == "suspended" { self.down(); self.idle = 0; self.let_go = None; r.busy = Some(0); return; }
        // (one that may sleep when nothing uses it, doing nothing for 10 s: the library kept open
        // would hold it up. Let go for half a minute; not asleep by then, something does use it)
        let sleeps = says("control") == "auto";
        if let Some(t) = self.let_go { if t.elapsed() < Duration::from_secs(30) { *r = self.last.clone(); r.busy = Some(0); return; } self.let_go = None; self.idle = 0; }
        let lib = self.lib.get_or_insert_with(Nvml::load);
        let Some(l) = lib else { return };
        if !self.up { if unsafe { (l.init)() } != 0 { return; } self.up = true; }
        if !l.read(&c.slot, r) { return; }
        self.last = r.clone();
        self.idle = if r.busy == Some(0) { self.idle + 1 } else { 0 };
        if sleeps && self.idle >= 10 { self.down(); self.let_go = Some(Instant::now()); }
    }
    fn down(&mut self) { if self.up { if let Some(Some(l)) = &self.lib { unsafe { (l.stop)(); } } self.up = false; } }
}

/// which card to show of several: (its slot, its use, one of its own). The busiest, but the one shown
/// stays until another is well ahead: two at a few percent took turns, each with its own memory and
/// heat. At first the one that isn't in the processor. One picked in the settings (`want`): that one,
/// as long as it's there
pub fn choose(l: &[(String, u32, bool)], last: &str, want: &str) -> Option<usize> {
    if let Some(i) = l.iter().position(|c| !want.is_empty() && c.0 == want) { return Some(i); }
    let at = l.iter().position(|c| c.0 == last).or_else(|| l.iter().position(|c| c.2)).or(if l.is_empty() { None } else { Some(0) })?;
    let top = (0..l.len()).max_by_key(|i| (l[*i].1, l[*i].2))?;
    Some(if l[top].1 > l[at].1 + 10 { top } else { at })
}

struct State { on: bool, asked: Option<Instant>, cards: Vec<Read>, there: Option<(Instant, bool)> }
static STATE: Mutex<State> = Mutex::new(State { on: false, asked: None, cards: Vec::new(), there: None });

/// Intel's and NVIDIA's cards as last read; asked for, they're read on for the next seconds
pub fn latest() -> Vec<Read> {
    let Ok(mut s) = STATE.lock() else { return Vec::new() };
    // (none of them in this computer: looked again every 30 s, a driver may load late)
    if s.there.is_none_or(|t| !t.1 && t.0.elapsed() >= Duration::from_secs(30)) { s.there = Some((Instant::now(), !cards(Path::new("/sys")).is_empty())); }
    if !s.there.is_some_and(|t| t.1) { return Vec::new(); }
    s.asked = Some(Instant::now());
    if !s.on { s.on = true; std::thread::spawn(watch); }
    s.cards.clone()
}

fn watch() {
    let (sys, proc) = (Path::new("/sys"), Path::new("/proc"));
    let (mut intel, mut nv, mut l, mut n) = (Intel::default(), HashMap::<String, Nvidia>::new(), Vec::new(), 0u32);
    loop {
        if n.is_multiple_of(30) { l = cards(sys); }
        n = n.wrapping_add(1);
        let got = look(&l, proc, &mut intel, &mut nv);
        if let Ok(mut s) = STATE.lock() {
            s.cards = got;
            if s.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) { s.on = false; s.cards.clear(); break; }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    for x in nv.values_mut() { x.down(); }
}

fn look(l: &[Card], proc: &Path, intel: &mut Intel, nv: &mut HashMap<String, Nvidia>) -> Vec<Read> {
    let theirs = l.iter().any(|c| !c.nvidia).then(|| intel.look(proc));
    let got = l.iter().map(|c| {
        let mut r = Read { slot: c.slot.clone(), ..Default::default() };
        if c.nvidia {
            if c.driver == "nouveau" { (r.temp, r.watts, r.clock) = sensors(c); } else { nv.entry(c.slot.clone()).or_default().read(c, &mut r); }
        } else {
            // (Intel's own cards sit further out; the one in the processor is always here)
            r.inside = c.slot.ends_with(":00:02.0");
            (r.temp, r.watts, r.clock) = sensors(c);
            if let Some((now, secs)) = &theirs { r.busy = intel.busy(c, now, *secs); }
        }
        r
    }).collect();
    if let Some((now, _)) = theirs { intel.was = now; }
    got
}

#[cfg(test)]
mod tests {
    use super::*;
    const I915: &str = "pos:\t0\nflags:\t02100002\ndrm-driver:\ti915\ndrm-client-id:\t7\ndrm-pdev:\t0000:00:02.0\ndrm-total-system0:\t125 MiB\ndrm-engine-render:\t9288864723 ns\ndrm-engine-copy:\t2035071108 ns\ndrm-engine-video:\t0 ns\ndrm-engine-capacity-video:\t2\ndrm-engine-video-enhance:\t0 ns\n";
    #[test]
    fn programs_share_of_an_intel_card() {
        let c = client(I915).unwrap();
        assert_eq!((c.driver.as_str(), c.slot.as_str(), c.id, c.ns["render"], c.many["video"]), ("i915", "0000:00:02.0", 7, 9288864723, 2));
        assert_eq!(client("pos:\t0\n"), None);
        // (a driver without engine counters says nothing, not "idle")
        assert_eq!(client("drm-driver:\tnouveau\ndrm-client-id:\t3\ndrm-pdev:\t0000:01:00.0\n"), None);
        let map = |l: &[Client]| l.iter().map(|c| ((c.slot.clone(), c.id), c.clone())).collect::<HashMap<_, _>>();
        let step = |c: &Client, e: &str, by: u64| { let mut c = c.clone(); *c.ns.get_mut(e).unwrap() += by; c };
        let two = Client { id: 9, ..c.clone() };
        // (two programs at a quarter second each of one second: half busy; one just come isn't counted)
        let new = Client { id: 11, ..c.clone() };
        let was = map(&[c.clone(), two.clone()]);
        assert_eq!(used(&was, &map(&[step(&c, "render", 250_000_000), step(&two, "render", 250_000_000), new]), "0000:00:02.0", 1.0), Some(50));
        // (two video engines: one of them busy is half)
        assert_eq!(used(&was, &map(&[step(&c, "video", 1_000_000_000)]), "0000:00:02.0", 1.0), Some(50));
        assert_eq!(used(&was, &was, "0000:00:02.0", 1.0), Some(0));
        assert_eq!(used(&was, &was, "0000:03:00.0", 1.0), None);
        // (xe counts cycles)
        let xe = |b: u64, all: u64| client(&format!("drm-driver:\txe\ndrm-client-id:\t4\ndrm-pdev:\t0000:00:02.0\ndrm-cycles-rcs:\t{b}\ndrm-total-cycles-rcs:\t{all}\n")).unwrap();
        assert_eq!(used(&map(&[xe(100, 1000)]), &map(&[xe(400, 2000)]), "0000:00:02.0", 1.0), Some(30));
    }
    #[test]
    fn a_laptop_with_both() {
        let root = std::env::temp_dir().join(format!("monolith-gpu-{}", std::process::id()));
        let put = |f: &str, t: &str| { let f = root.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap(); };
        for (card, slot, vendor, driver) in [("card0", "0000:00:02.0", "0x8086", "i915"), ("card1", "0000:01:00.0", "0x10de", "nvidia"), ("card2", "0000:05:00.0", "0x1002", "amdgpu")] {
            put(&format!("devices/{slot}/vendor"), &format!("{vendor}\n"));
            std::fs::create_dir_all(root.join(format!("drivers/{driver}"))).unwrap();
            std::os::unix::fs::symlink(root.join(format!("drivers/{driver}")), root.join(format!("devices/{slot}/driver"))).unwrap();
            std::fs::create_dir_all(root.join(format!("class/drm/{card}"))).unwrap();
            std::os::unix::fs::symlink(root.join(format!("devices/{slot}")), root.join(format!("class/drm/{card}/device"))).unwrap();
        }
        std::fs::create_dir_all(root.join("class/drm/card0-eDP-1")).unwrap();
        put("class/drm/card0/gt_act_freq_mhz", "650\n");
        put("class/drm/card0/power/rc6_residency_ms", "1000\n");
        put("devices/0000:01:00.0/power/runtime_status", "suspended\n");
        let l = cards(&root);
        assert_eq!(l.iter().map(|c| (c.slot.as_str(), c.nvidia, c.driver.as_str())).collect::<Vec<_>>(), [("0000:00:02.0", false, "i915"), ("0000:01:00.0", true, "nvidia")]);
        let (mut i, mut nv, none) = (Intel::default(), HashMap::new(), root.join("proc"));
        let a = look(&l, &none, &mut i, &mut nv);
        assert_eq!((a[0].busy, a[0].clock, a[0].inside), (None, Some(650.0), true));
        // (asleep: nothing asked of it, the library not even loaded)
        assert_eq!((a[1].busy, a[1].temp, a[1].inside), (Some(0), None, false));
        assert!(nv["0000:01:00.0"].lib.is_none());
        // (no program's counters: by how long the card slept. Half of the time since)
        std::thread::sleep(Duration::from_millis(400));
        put("class/drm/card0/power/rc6_residency_ms", "1200\n");
        let b = look(&l, &none, &mut i, &mut nv)[0].busy.unwrap();
        assert!((40..=65).contains(&b), "{b}");
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn the_card_shown_stays() {
        let l = |a: u32, b: u32| vec![("i".to_string(), a, false), ("n".to_string(), b, true)];
        assert_eq!(choose(&l(5, 0), "", ""), Some(1));
        assert_eq!(choose(&l(5, 0), "n", ""), Some(1));
        assert_eq!(choose(&l(40, 0), "n", ""), Some(0));
        assert_eq!(choose(&l(3, 9), "i", ""), Some(0));
        assert_eq!(choose(&l(3, 90), "i", ""), Some(1));
        assert_eq!(choose(&[], "i", ""), None);
        // (one picked: that one, whatever the other does. Not there any more: as if none was)
        assert_eq!(choose(&l(0, 99), "n", "i"), Some(0));
        assert_eq!(choose(&l(99, 0), "i", "n"), Some(1));
        assert_eq!(choose(&l(5, 0), "", "gone"), Some(1));
    }
    #[test]
    fn cards_to_pick_have_names() {
        let l = with_names(vec!["a".into(), "b".into(), "c".into(), "d".into()], |s| match s { "a" => "UHD Graphics 620", "d" => "", _ => "GeForce GTX 1050" }.to_string());
        assert_eq!(l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["UHD Graphics 620", "GeForce GTX 1050 (b)", "GeForce GTX 1050 (c)", "d"]);
    }
    /// this computer's own programs on its card, beside what AMD's driver says (needs an AMD card)
    #[test]
    #[ignore]
    fn beside_amds_own_number() {
        let slot = std::fs::canonicalize("/sys/class/drm/card0/device").unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut i = Intel::default();
        i.was = i.look(Path::new("/proc")).0;
        for _ in 0..10 {
            std::thread::sleep(Duration::from_secs(1));
            let t = Instant::now();
            let (now, secs) = i.look(Path::new("/proc"));
            println!("ours {:?}, the driver's {}, files {}, took {:?}", used(&i.was, &now, &slot, secs), std::fs::read_to_string("/sys/class/drm/card0/device/gpu_busy_percent").unwrap().trim(), i.files.len(), t.elapsed());
            i.was = now;
        }
    }
    /// NVIDIA's library asked (LD_LIBRARY_PATH may name a stand-in)
    #[test]
    #[ignore]
    fn nvidias_library_answers() {
        let l = Nvml::load().expect("no library");
        let mut r = Read::default();
        assert_eq!(unsafe { (l.init)() }, 0);
        assert!(l.read("0000:01:00.0", &mut r));
        println!("{r:?}");
        assert_eq!(r, Read { busy: Some(37), temp: Some(61.0), watts: Some(23.5), clock: Some(1455.0), vram: (512 << 20, 2048 << 20), ..Default::default() });
        unsafe { (l.stop)(); }
    }
}
