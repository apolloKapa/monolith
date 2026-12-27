//! RGB lights in the accent colour (Settings → Devices → RGB lights), through OpenRGB: its server is
//! told each device's colour as the accent changes, and what the lights were before is put back when
//! it's switched off. Wooting keyboards are never touched: a program that drives their lights shuts
//! their own app (Wootility) out until they're reset. OpenRGB's protocol, version 3 (since 0.7).

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Off, Looking,
    /// OpenRGB isn't installed; it's open with its server off; it was started and says nothing yet
    Missing, NoServer, Starting,
    /// a Wooting is plugged in and OpenRGB would take it: not started
    Wooting,
    /// the devices: name, whether it's one never touched
    On(Vec<(String, bool)>),
}
static STATE: Mutex<State> = Mutex::new(State::Off);
pub fn state() -> State { STATE.lock().map(|s| s.clone()).unwrap_or(State::Off) }
fn is(s: State) { if let Ok(mut x) = STATE.lock() { *x = s; } }
static BUSY: AtomicBool = AtomicBool::new(false);

fn port() -> u16 { std::env::var("MONOLITH_TEST_RGB").ok().and_then(|p| p.parse().ok()).unwrap_or(6742) }
fn tests() -> bool { std::env::var_os("MONOLITH_TEST_RGB").is_some() }

#[derive(Clone, PartialEq, Debug)]
pub struct Want { rgb: (u8, u8, u8), skip: Vec<String> }

/// the accent as lights show it: a screen's soft colour looks white on a keyboard, so deepened
/// (unless it's a grey), then as bright as you said
fn lit(c: (u8, u8, u8), deep: bool, bright: f32) -> (u8, u8, u8) {
    let v = [c.0, c.1, c.2].map(|x| x as f32 / 255.0);
    let (hi, lo) = (v.iter().copied().fold(0.0, f32::max), v.iter().copied().fold(1.0, f32::min));
    let sat = if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
    let v = if deep && sat > 0.08 && hi > lo {
        let to = (sat * 1.5 + 0.35).min(1.0);
        v.map(|x| 1.0 - (hi - x) / (hi - lo) * to)
    } else if hi > 0.0 { v.map(|x| x / hi) } else { v };
    let [r, g, b] = v.map(|x| (x * bright.clamp(0.05, 1.0) * 255.0).round() as u8);
    (r, g, b)
}

/// kept from one second to the next
/// a colour of the shell's as it is (its red and blue are swapped, as its pictures want them: a blue
/// accent lit everything orange)
fn real(c: tiny_skia::Color) -> (u8, u8, u8) {
    let b = |x: f32| (x * 255.0).round() as u8;
    (b(c.blue()), b(c.green()), b(c.red()))
}

#[derive(Default)]
pub struct Lights { last: Option<Want>, at: Option<Instant>, started: Option<Instant>, born: Option<Instant> }
impl Lights {
    /// every second: set when the accent or a setting changed, looked at again every half a minute
    /// (a new device, lights something else set meanwhile)
    pub fn sync(&mut self, v: &Value, accent: tiny_skia::Color) {
        let l = &v["lights"];
        let born = *self.born.get_or_insert_with(Instant::now);
        if l["on"].as_bool() != Some(true) {
            // (switched off, now or while the shell wasn't there: put back as it was)
            // (still being set, or its server on its way: the next second again, or they'd keep your accent for good)
            if (self.last.is_some() || (state() == State::Off && self.at.is_none() && before_file().is_file())) && !BUSY.swap(true, Ordering::Relaxed) {
                self.last = None;
                self.at = Some(Instant::now());
                std::thread::spawn(|| { put_back(); is(State::Off); BUSY.store(false, Ordering::Relaxed); });
            }
            return;
        }
        let want = Want { rgb: lit(real(accent), l["deep"].as_bool() != Some(false), l["brightness"].as_f64().unwrap_or(1.0) as f32),
            skip: l["skip"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(String::from).collect() };
        let again = if matches!(state(), State::On(_)) { 30 } else { 5 };
        if self.last.as_ref() == Some(&want) && self.at.is_some_and(|t| t.elapsed() < Duration::from_secs(again)) { return; }
        if BUSY.swap(true, Ordering::Relaxed) { return; }
        let fresh = self.last.is_none();
        if fresh { is(State::Looking); }
        self.last = Some(want.clone());
        self.at = Some(Instant::now());
        // (OpenRGB may be on its way at the login: a minute for it before one is started)
        let may = born.elapsed() > Duration::from_secs(60) || (fresh && born.elapsed() > Duration::from_secs(10));
        let began = self.started;
        let start = may && began.is_none();
        if start { self.started = Some(Instant::now()); }
        std::thread::spawn(move || {
            is(match apply(&want) {
                Some(l) => State::On(l),
                None if !tests() && !crate::launcher::on_path("openrgb") => State::Missing,
                None if tests() || running() => State::NoServer,
                None if unsafe_wooting() => State::Wooting,
                None => {
                    // (the server alone, no window; it stays, as the lights do)
                    if start { crate::reap::bg(Command::new("setsid").args(["openrgb", "--server", "--noautoconnect"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()); }
                    State::Starting
                }
            });
            BUSY.store(false, Ordering::Relaxed);
        });
    }
}

/// OpenRGB is open for this user
fn pids() -> Vec<i32> {
    let o = Command::new("pgrep").args(["-u", &unsafe { libc::getuid() }.to_string(), "-x", "openrgb"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    o.lines().filter_map(|l| l.trim().parse().ok()).collect()
}
fn running() -> bool { !pids().is_empty() }

/// OpenRGB opened again with its server on, now and at the login if it starts there (its page's button)
pub fn serve() {
    if BUSY.swap(true, Ordering::Relaxed) { return; }
    is(State::Starting);
    std::thread::spawn(|| {
        if unsafe_wooting() { is(State::Wooting); BUSY.store(false, Ordering::Relaxed); return; }
        for p in pids() { unsafe { libc::kill(p, libc::SIGTERM); } }
        for _ in 0..50 { if !running() { break; } std::thread::sleep(Duration::from_millis(100)); }
        let quiet = |c: &mut Command| { c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()); };
        if autostarts() { let mut c = Command::new("openrgb"); c.args(["--autostart-enable", "--startminimized --server"]); quiet(&mut c); let _ = c.status(); }
        let mut c = Command::new("setsid");
        c.args(["openrgb", "--startminimized", "--server"]);
        quiet(&mut c);
        crate::reap::bg(c.spawn());
        BUSY.store(false, Ordering::Relaxed);
    });
}
fn conf() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("XDG_CONFIG_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{}/.config", std::env::var("HOME").unwrap_or_default())))
}
fn autostarts() -> bool {
    std::fs::read_dir(conf().join("autostart")).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().contains("openrgb"))
}

// ── Wooting: left alone ──

const WOOTINGS: &[&str] = &["Wooting 60HE", "Wooting 60HE (ARM)", "Wooting 60HE+", "Wooting 60HEv2", "Wooting 80HE", "Wooting One", "Wooting One (Legacy)", "Wooting Two", "Wooting Two (Legacy)", "Wooting Two HE", "Wooting Two HE (ARM)", "Wooting Two Lekker Edition", "Wooting UwU RGB"];
/// one is plugged in, and OpenRGB's settings don't keep it away from it
fn unsafe_wooting() -> bool { plugged() && !kept_away(&std::fs::read_to_string(conf().join("OpenRGB/OpenRGB.json")).unwrap_or_default()) }
fn plugged() -> bool {
    std::fs::read_dir("/sys/bus/usb/devices").into_iter().flatten().flatten().any(|e| std::fs::read_to_string(e.path().join("idVendor")).is_ok_and(|v| v.trim() == "31e3")
        || std::fs::read_to_string(e.path().join("manufacturer")).is_ok_and(|m| m.to_lowercase().contains("wooting")))
}
/// every Wooting it knows of is switched off in it
fn kept_away(text: &str) -> bool {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let d = &v["Detectors"]["detectors"];
    WOOTINGS.iter().all(|w| d[*w] == false) && d.as_object().is_some_and(|d| d.iter().all(|(k, x)| !k.to_lowercase().contains("wooting") || *x == false))
}
/// OpenRGB told to leave them alone (the page's button): its other settings as they were
pub fn keep_away() {
    let f = conf().join("OpenRGB/OpenRGB.json");
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    let mut v: Value = if text.trim().is_empty() { json!({}) } else { match serde_json::from_str(&text) { Ok(v) => v, Err(_) => return } };
    if !v.is_object() { return; }
    if !v["Detectors"].is_object() { v["Detectors"] = json!({}); }
    if !v["Detectors"]["detectors"].is_object() { v["Detectors"]["detectors"] = json!({}); }
    if let Some(d) = v["Detectors"]["detectors"].as_object_mut() {
        for w in WOOTINGS { d.insert(w.to_string(), json!(false)); }
        for (k, x) in d.iter_mut() { if k.to_lowercase().contains("wooting") { *x = json!(false); } }
    }
    let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new("/")));
    let t = f.with_extension("json.monolith");
    if std::fs::write(&t, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() { let _ = std::fs::rename(&t, &f); }
}

// ── OpenRGB's protocol ──

#[derive(Clone, PartialEq, Debug)]
struct Mode { name: String, per_led: bool, own: usize,
    /// as it came, to be sent back as it is; and where its own colours are in it
    raw: Vec<u8>, colours: usize }
#[derive(Clone, PartialEq, Debug)]
struct Dev { name: String, vendor: String, id: String, active: i32, modes: Vec<Mode>, colours: Vec<u32> }
impl Dev { fn wooting(&self) -> bool { (self.name.clone() + &self.vendor).to_lowercase().contains("wooting") } }

/// what came, read bit by bit; None past its end
struct R<'a>(&'a [u8], usize);
impl R<'_> {
    fn n<const N: usize>(&mut self) -> Option<[u8; N]> { let b = self.0.get(self.1..self.1 + N)?.try_into().ok()?; self.1 += N; Some(b) }
    fn u16(&mut self) -> Option<usize> { Some(u16::from_le_bytes(self.n()?) as usize) }
    fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.n()?)) }
    fn skip(&mut self, n: usize) -> Option<()> { self.1 = self.1.checked_add(n).filter(|x| *x <= self.0.len())?; Some(()) }
    fn text(&mut self) -> Option<String> { let n = self.u16()?; let a = self.1; self.skip(n)?; Some(String::from_utf8_lossy(&self.0[a..self.1]).trim_end_matches('\0').to_string()) }
}
/// a device's own mark: its name, serial and place, without the number the kernel gives it (/dev/hidraw3 is
/// another device after a restart, and it was put back in that one's colours)
fn known_by(name: &str, serial: &str, place: &str) -> String {
    let place: Vec<&str> = place.split(' ').map(|w| if w.starts_with("/dev/") { w.trim_end_matches(',').trim_end_matches(|c: char| c.is_ascii_digit()) } else { w }).collect();
    format!("{name}|{serial}|{}", place.join(" "))
}
/// two of a kind without a serial: the first, the second
fn apart(devs: &mut [(u32, Dev)]) {
    let mut seen: std::collections::HashMap<String, u32> = Default::default();
    for (_, d) in devs { let n = seen.entry(d.id.clone()).or_default(); *n += 1; if *n > 1 { d.id = format!("{}#{n}", d.id); } }
}
fn device(b: &[u8]) -> Option<Dev> {
    let mut r = R(b, 0);
    r.skip(8)?;
    let (name, vendor) = (r.text()?, r.text()?);
    r.text()?; r.text()?;
    let id = known_by(&name, &r.text()?, &r.text()?);
    let (n, active) = (r.u16()?, r.u32()? as i32);
    let mut modes = Vec::new();
    for _ in 0..n {
        let from = r.1;
        let name = r.text()?;
        // (its number, flags, speeds, brightnesses, how many colours, speed, brightness, direction)
        r.skip(11 * 4)?;
        let kind = r.u32()?;
        let own = r.u16()?;
        let colours = r.1 - from;
        r.skip(own * 4)?;
        modes.push(Mode { name, per_led: kind == 1, own, raw: b[from..r.1].to_vec(), colours });
    }
    for _ in 0..r.u16()? { r.text()?; r.skip(16)?; let m = r.u16()?; r.skip(m)?; }
    for _ in 0..r.u16()? { r.text()?; r.skip(4)?; }
    let n = r.u16()?;
    let colours = (0..n).map(|_| r.u32()).collect::<Option<Vec<u32>>>()?;
    Some(Dev { name, vendor, id, active, modes, colours })
}

struct Link(crate::net::Here);
impl Link {
    fn open() -> Option<Link> {
        let mut l = Link(crate::net::here(port())?);
        l.send(0, 50, b"Monolith\0")?;
        let v = l.ask(0, 40, &3u32.to_le_bytes())?;
        // (one from before 0.7 has no brightness in its modes: not spoken to)
        (u32::from_le_bytes(v.get(..4)?.try_into().ok()?) >= 3).then_some(l)
    }
    fn send(&mut self, dev: u32, id: u32, data: &[u8]) -> Option<()> {
        let mut b = b"ORGB".to_vec();
        for x in [dev, id, data.len() as u32] { b.extend(x.to_le_bytes()); }
        b.extend(data);
        self.0.write_all(&b).ok()
    }
    /// a question and its answer (what else is told in between is passed over)
    fn ask(&mut self, dev: u32, id: u32, data: &[u8]) -> Option<Vec<u8>> {
        self.send(dev, id, data)?;
        for _ in 0..50 {
            let mut h = [0u8; 16];
            self.0.read_exact(&mut h).ok()?;
            let w = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            if &h[..4] != b"ORGB" || w(12) > 16 << 20 { return None; }
            let mut d = vec![0u8; w(12) as usize];
            self.0.read_exact(&mut d).ok()?;
            if w(8) == id { return Some(d); }
        }
        None
    }
    fn devices(&mut self) -> Option<Vec<(u32, Dev)>> {
        let n = u32::from_le_bytes(self.ask(0, 0, &[])?.get(..4)?.try_into().ok()?).min(64);
        let mut l = Vec::new();
        for i in 0..n { if let Some(d) = device(&self.ask(i, 1, &3u32.to_le_bytes())?) { l.push((i, d)); } }
        apart(&mut l);
        Some(l)
    }
    fn mode(&mut self, i: u32, k: usize, raw: &[u8]) -> Option<()> {
        let mut b = ((raw.len() + 8) as u32).to_le_bytes().to_vec();
        b.extend((k as i32).to_le_bytes());
        b.extend(raw);
        self.send(i, 1101, &b)
    }
    fn colours(&mut self, i: u32, c: &[u32]) -> Option<()> {
        let mut b = ((c.len() * 4 + 6) as u32).to_le_bytes().to_vec();
        b.extend((c.len() as u16).to_le_bytes());
        for x in c { b.extend(x.to_le_bytes()); }
        self.send(i, 1050, &b)
    }
}

/// the computer slept: set again, whatever OpenRGB says is there
static AGAIN: AtomicBool = AtomicBool::new(false);
pub fn woke(l: &mut Lights) { if l.last.is_some() { AGAIN.store(true, Ordering::Relaxed); l.at = None; } }

/// every device in that colour; None: OpenRGB's server isn't there
fn apply(w: &Want) -> Option<Vec<(String, bool)>> {
    let mut l = Link::open()?;
    let devs = l.devices()?;
    keep(&devs);
    let again = AGAIN.swap(false, Ordering::Relaxed);
    let c = w.rgb.0 as u32 | (w.rgb.1 as u32) << 8 | (w.rgb.2 as u32) << 16;
    let was = before();
    let mut had: Vec<(String, bool)> = Vec::new();
    for (i, d) in &devs {
        if !had.iter().any(|h| h.0 == d.name) { had.push((d.name.clone(), d.wooting())); }
        if d.wooting() { continue; }
        // (one you left out since: as it was before)
        if w.skip.contains(&d.name) { if let Some(b) = was.get(&d.id) { if colour_of(d) == Some(c) { back(&mut l, *i, d, b)?; } } continue; }
        // (OpenRGB says what it last set: after a sleep the device may show its own again)
        if colour_of(d) == Some(c) && !again { continue; }
        let free = d.modes.iter().position(|m| m.per_led && ["direct", "custom"].contains(&m.name.to_lowercase().as_str())).or_else(|| d.modes.iter().position(|m| m.per_led && m.name.eq_ignore_ascii_case("static")));
        if let (Some(k), false) = (free, d.colours.is_empty()) {
            if d.active != k as i32 { l.mode(*i, k, &d.modes[k].raw)?; }
            l.colours(*i, &vec![c; d.colours.len()])?;
        } else if let Some(k) = d.modes.iter().position(|m| m.own > 0 && m.name.eq_ignore_ascii_case("static")) {
            let m = &d.modes[k];
            let mut raw = m.raw.clone();
            for x in raw[m.colours..].chunks_exact_mut(4) { x.copy_from_slice(&c.to_le_bytes()); }
            l.mode(*i, k, &raw)?;
        }
    }
    // (an answer waited for: what was sent before it has been read)
    let _ = l.ask(0, 0, &[]);
    Some(had)
}
/// the one colour all of a device is in now
fn colour_of(d: &Dev) -> Option<u32> {
    let m = d.modes.get(usize::try_from(d.active).ok()?)?;
    let l: Vec<u32> = if m.per_led { d.colours.clone() } else if m.name.eq_ignore_ascii_case("static") { m.raw[m.colours..].chunks_exact(4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect() } else { return None };
    let first = *l.first()?;
    l.iter().all(|x| x & 0xff_ffff == first & 0xff_ffff).then_some(first & 0xff_ffff)
}

// ── what the lights were before ──

fn before_file() -> std::path::PathBuf { std::path::Path::new(&crate::makepal::state_dir()).join("lights.json") }
fn before() -> serde_json::Map<String, Value> { std::fs::read_to_string(before_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
/// a device not seen since it was switched on: how it is now, kept
fn keep(devs: &[(u32, Dev)]) {
    let mut m = before();
    let n = m.len();
    for (_, d) in devs.iter().filter(|(_, d)| !d.wooting() && !m.contains_key(&d.id)).cloned().collect::<Vec<_>>() {
        let raw = usize::try_from(d.active).ok().and_then(|k| d.modes.get(k)).map(|m| m.raw.clone()).unwrap_or_default();
        m.insert(d.id.clone(), json!({ "mode": d.active, "raw": raw, "colours": d.colours }));
    }
    if m.len() != n || n == 0 { let _ = std::fs::create_dir_all(crate::makepal::state_dir()); let f = before_file(); let t = f.with_extension("tmp"); if std::fs::write(&t, Value::Object(m).to_string()).is_ok() { let _ = std::fs::rename(&t, &f); } }
}
fn back(l: &mut Link, i: u32, d: &Dev, b: &Value) -> Option<()> {
    let k = b["mode"].as_i64().unwrap_or(-1);
    let nums = |x: &Value| x.as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect::<Vec<u64>>();
    let raw: Vec<u8> = nums(&b["raw"]).into_iter().map(|x| x as u8).collect();
    let k = usize::try_from(k).ok().filter(|k| d.modes.get(*k).is_some_and(|m| m.raw.len() == raw.len()));
    if let Some(k) = k {
        l.mode(i, k, &raw)?;
        let c: Vec<u32> = nums(&b["colours"]).into_iter().map(|x| x as u32).collect();
        if d.modes[k].per_led && c.len() == d.colours.len() && !c.is_empty() { l.colours(i, &c)?; }
    }
    Some(())
}
/// switched off: every light as it was. Kept for later when OpenRGB isn't there to do it
fn put_back() {
    let was = before();
    if was.is_empty() { let _ = std::fs::remove_file(before_file()); return; }
    let done = (|| {
        let mut l = Link::open()?;
        for (i, d) in l.devices()? { if !d.wooting() { if let Some(b) = was.get(&d.id) { back(&mut l, i, &d, b)?; } } }
        l.ask(0, 0, &[])
    })();
    if done.is_some() { let _ = std::fs::remove_file(before_file()); }
}

/// what the page says under its switch
pub fn words() -> Option<String> {
    use crate::i18n::{tr, trf};
    Some(match state() {
        State::Off => return None,
        State::Looking => tr("Looking for OpenRGB…").into(),
        State::Missing => tr("It needs OpenRGB, the program that speaks to the lights").into(),
        State::NoServer => tr("OpenRGB is open, but with its server off: Monolith can't reach it").into(),
        State::Starting => tr("Starting OpenRGB… it looks for your devices first").into(),
        State::Wooting => tr("A Wooting is plugged in, and OpenRGB would shut its own app out. Let it leave the Wooting alone first").into(),
        State::On(l) => { let n = l.iter().filter(|d| !d.1).count(); match n { 0 => tr("OpenRGB found no lights to set").into(), 1 => tr("1 device").into(), n => trf("{} devices", &[&n]) } }
    })
}
/// the button the page needs now: its words and what it does
pub fn button() -> Option<(&'static str, &'static str, &'static str)> {
    match state() {
        State::Missing => Some(("Install OpenRGB", "Install", "lights.get")),
        State::NoServer => Some(("Turn its server on", "Turn on", "lights.serve")),
        State::Wooting => Some(("Leave the Wooting alone", "Leave it alone", "lights.apart")),
        _ => None,
    }
}

/// the page's rows that change: the button it needs, each device
pub fn rows() -> Vec<&'static crate::prefs::Row> {
    use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};
    let row = |key: &str, title: &str, desc: &str, icon: &'static str, def: Lit, ctl: Ctl| intern_row(Row { page: "Lights", key: intern(key), def, icon, title: intern(title), desc: intern(desc), ctl, show: Show::Always });
    let mut out = Vec::new();
    if let Some((title, label, act)) = button() { out.push(row("light.button", title, "", "power", Lit::Null, Ctl::Button { label, act })); }
    if let State::On(l) = state() {
        for (n, never) in l {
            if never { out.push(row("light.never", &n, "Left alone: a program that sets its lights shuts Wootility out", "keyboard", Lit::Null, Ctl::Info)); }
            else { out.push(row(&format!("light:{n}"), &n, "", "lightbulb", Lit::B(true), Ctl::Toggle)); }
        }
    }
    out
}
/// a device left out, or not any more
pub fn leave(name: &str, on: bool) {
    let mut l: Vec<String> = crate::settings::raw()["lights"]["skip"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(String::from).filter(|x| x != name).collect();
    if !on { l.push(name.into()); }
    if l.is_empty() { crate::settings::unset("lights.skip"); } else { crate::settings::write("lights.skip", json!(l)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accent_is_lit_as_it_looks() { assert_eq!(real(crate::draw::c(20, 60, 230, 255)), (20, 60, 230)); }

    #[test]
    fn lights_show_the_accent() {
        // (a soft violet deepened, a grey left white, dimmed)
        let (r, g, b) = lit((208, 188, 255), true, 1.0);
        assert!(b == 255 && g < 130 && r > g, "{r} {g} {b}");
        assert_eq!(lit((230, 230, 230), true, 1.0), (255, 255, 255));
        assert_eq!(lit((255, 0, 0), true, 0.5), (128, 0, 0));
        assert_eq!(lit((208, 188, 255), false, 1.0), (208, 188, 255));
    }

    #[test]
    fn wootings_are_kept_away() {
        assert!(!kept_away("") && !kept_away("{}") && !kept_away(r#"{"Detectors":{"detectors":{"Wooting 80HE":false}}}"#));
        let mut d = serde_json::Map::new();
        for w in WOOTINGS { d.insert(w.to_string(), json!(false)); }
        assert!(kept_away(&json!({ "Detectors": { "detectors": d } }).to_string()));
        // (a new one it doesn't know of yet)
        d.insert("Wooting 100HE".into(), json!(true));
        assert!(!kept_away(&json!({ "Detectors": { "detectors": d } }).to_string()));
    }

    /// a real OpenRGB with made-up devices (its port in MONOLITH_TEST_RGB): set, and put back
    #[test]
    #[ignore = "needs a test OpenRGB"]
    fn openrgb_takes_it() {
        assert!(tests());
        let look = || Link::open().unwrap().devices().unwrap();
        let was = look();
        for (i, d) in &was { println!("{i} {} / {} active {} of {:?}, {} lights", d.name, d.vendor, d.active, d.modes.iter().map(|m| (&m.name, m.per_led, m.own)).collect::<Vec<_>>(), d.colours.len()); }
        assert!(!was.is_empty());
        let l = apply(&Want { rgb: (200, 30, 90), skip: vec![] }).unwrap();
        println!("{l:?}");
        std::thread::sleep(Duration::from_millis(500));
        for (_, d) in look() { println!("{} now {:x?} in {}", d.name, colour_of(&d), d.active); if !d.wooting() { assert_eq!(colour_of(&d), Some(200 | 30 << 8 | 90 << 16)); } else { assert_eq!(colour_of(&d), was.iter().find(|w| w.1.id == d.id).and_then(|w| colour_of(&w.1))); } }
        put_back();
        std::thread::sleep(Duration::from_millis(500));
        for ((_, a), (_, b)) in was.iter().zip(look()) { assert_eq!((a.active, &a.colours), (b.active, &b.colours), "{}", a.name); }
        assert!(!before_file().exists());
    }

    #[test]
    fn a_device_is_known_after_a_restart() {
        let k = |place: &str| known_by("Mouse", "", place);
        assert_eq!(k("HID: /dev/hidraw3"), k("HID: /dev/hidraw11"));
        assert_eq!(k("I2C: /dev/i2c-4, address 0x71"), k("I2C: /dev/i2c-7, address 0x71"));
        assert_ne!(k("I2C: /dev/i2c-4, address 0x71"), k("I2C: /dev/i2c-4, address 0x72"));
        let d = |n: u32| (n, Dev { name: "Mouse".into(), vendor: String::new(), id: k("HID: /dev/hidraw3"), active: 0, modes: vec![], colours: vec![] });
        let mut l = vec![d(0), d(1), d(2)];
        apart(&mut l);
        assert!(l[0].1.id != l[1].1.id && l[1].1.id != l[2].1.id && l[0].1.id == k("HID: /dev/hidraw3"));
    }

    #[test]
    fn a_device_cut_short_is_no_device() {
        assert_eq!(device(&[]), None);
        assert_eq!(device(&[0xff; 40]), None);
        let mut b = vec![0u8; 8];
        for t in ["Mouse", "Maker", "d", "v", "s", "l"] { b.extend((t.len() as u16 + 1).to_le_bytes()); b.extend(t.as_bytes()); b.push(0); }
        b.extend([0, 0]); b.extend((-1i32).to_le_bytes()); b.extend([0, 0, 0, 0]); b.extend([1, 0, 1, 2, 3, 0]);
        let d = device(&b).unwrap();
        assert_eq!((d.name.as_str(), d.id.as_str(), d.colours.clone(), colour_of(&d)), ("Mouse", "Mouse|s|l", vec![0x030201], None));
        for n in 0..b.len() { assert_eq!(device(&b[..n]), None); }
    }
}
