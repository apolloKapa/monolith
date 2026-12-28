//! Your Android phone's screen in a window (#69): Settings → Devices → Phone, `monolith phone`,
//! and "Phone screen" in the launcher. scrcpy does the work when it's installed (its own window:
//! mouse and keyboard on the phone, its sound here); this finds the phones (adb), says what's
//! missing in words, and starts it. Nothing on the phone is ever switched on from here: debugging,
//! its question about this PC and pairing are yours to do on the phone, and the page says how.
//! adb is only asked while the page is open, or when you ask for the phone.

use crate::draw::Painter;
use crate::i18n::{tr, trf};
use crate::prefs::{Hit, Prefs};
use serde_json::Value;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tiny_skia::PixmapMut;

/// how a phone stands with this PC
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tie { Ready, Unasked, Joining, Silent, Barred, Odd }

#[derive(Clone, PartialEq, Debug)]
pub struct Phone { pub serial: String, pub name: String, pub wifi: bool, pub tie: Tie }

#[derive(Clone, PartialEq, Debug, Default)]
enum Seen { #[default] Looking, NoScrcpy, NoAdb, Phones(Vec<Phone>) }

#[derive(Default)]
struct Now { seen: Seen, at: Option<Instant>, busy: bool, said: String, joining: bool }

static NOW: Mutex<Now> = Mutex::new(Now { seen: Seen::Looking, at: None, busy: false, said: String::new(), joining: false });
/// the windows open: a phone's serial and its scrcpy
static OPEN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

fn now() -> std::sync::MutexGuard<'static, Now> { NOW.lock().unwrap_or_else(|e| e.into_inner()) }
fn open_list() -> std::sync::MutexGuard<'static, Vec<(String, u32)>> { OPEN.lock().unwrap_or_else(|e| e.into_inner()) }
fn is_open(serial: &str) -> bool { open_list().iter().any(|o| o.0 == serial) }

/// `adb devices -l`, read: a line a phone, its serial, how it stands and what it is
fn parse(out: &str) -> Vec<Phone> {
    out.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('*') || l.starts_with("List of devices") || l.starts_with("adb:") || l.starts_with("adb ") { return None; }
        let (serial, rest) = l.split_once(char::is_whitespace)?;
        let rest = rest.trim();
        let tie = match rest.split_whitespace().next()? {
            "device" => Tie::Ready,
            "unauthorized" => Tie::Unasked,
            "authorizing" | "connecting" => Tie::Joining,
            "offline" => Tie::Silent,
            "no" if rest.starts_with("no permissions") => Tie::Barred,
            _ => Tie::Odd,
        };
        let model = rest.split_whitespace().find_map(|w| w.strip_prefix("model:")).unwrap_or("").replace('_', " ");
        // (over Wi-Fi its serial is an address, or the name it gives itself on the network)
        let wifi = serial.contains("._tcp") || serial.rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
        Some(Phone { name: if model.is_empty() { serial.to_string() } else { model }, serial: serial.to_string(), wifi, tie })
    }).collect()
}

/// an address as typed, fit to hand to adb: a name or numbers, a port after it or not
fn address(t: &str) -> Option<String> {
    let t = t.trim();
    let ok = !t.is_empty() && t.len() < 256 && !t.starts_with('-') && t.chars().all(|c| c.is_ascii_alphanumeric() || ".:-[]%_".contains(c));
    ok.then(|| t.to_string())
}

/// what scrcpy is started with for this phone and these settings
fn args(serial: &str, name: &str, v: &Value) -> Vec<String> {
    let v = &v["phone"];
    let mut a = vec![format!("--serial={serial}"), format!("--window-title={name}")];
    if let Some(n) = v["size"].as_f64().filter(|n| *n >= 1.0) { a.push(format!("--max-size={}", n as u32)); }
    if v["sound"].as_bool() == Some(false) { a.push("--no-audio".into()); }
    if v["watch"].as_bool() == Some(true) { a.push("--no-control".into()); }
    a
}

/// a program run and what it says, given up on after `secs` (an address nobody answers at)
fn asked(name: &str, args: &[&str], secs: u64) -> Option<String> {
    use std::io::Read;
    let mut c = crate::reap::plain_words(&mut Command::new(name)).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match c.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(40)),
            _ => { let _ = c.kill(); let _ = c.wait(); return None; }
        }
    }
    let mut out = String::new();
    c.stdout.take()?.take(1 << 16).read_to_string(&mut out).ok()?;
    Some(out)
}

fn probe() -> Seen {
    if !crate::launcher::on_path("scrcpy") { return Seen::NoScrcpy; }
    if !crate::launcher::on_path("adb") { return Seen::NoAdb; }
    Seen::Phones(asked("adb", &["devices", "-l"], 12).map(|o| parse(&o)).unwrap_or_default())
}

/// looked for again on a thread, unless that was just done: the page is drawn again when what
/// it says has changed
pub fn look(force: bool) {
    {
        let mut n = now();
        if n.busy || (!force && n.at.is_some_and(|t| t.elapsed() < Duration::from_millis(1800))) { return; }
        n.busy = true;
    }
    std::thread::spawn(|| {
        let s = probe();
        let mut n = now();
        n.busy = false;
        n.at = Some(Instant::now());
        let new = n.seen != s;
        // (what was said about a connection is over once a phone is there)
        if new && matches!(&s, Seen::Phones(p) if p.iter().any(|p| p.tie == Tie::Ready)) { n.said.clear(); }
        n.seen = s;
        drop(n);
        if new { crate::pages::redraw(); }
    });
}

/// adb told the address on Wi-Fi: None when it's there, else why not
fn join(to: &str) -> Option<String> {
    let said = asked("adb", &["connect", to], 12).unwrap_or_default();
    if said.contains("connected to") { return None; }
    Some(if said.contains("authenticate") { trf("{} is there and waits for you: unlock it and tap Allow", &[&to]) }
        else { trf("Nothing answered at {}. Wireless debugging has to be on, with the address and port it shows now (they change), and the first time the phone is paired below", &[&to]) })
}

/// Connect over Wi-Fi: the address in Settings
pub fn connect() {
    let typed = crate::settings::get("phone.address").as_str().unwrap_or("").to_string();
    if typed.trim().is_empty() { return; }
    let Some(to) = address(&typed) else { now().said = tr("That isn't an address: it looks like 192.168.1.40:37015").to_string(); crate::pages::redraw(); return };
    { let mut n = now(); if n.joining { return; } n.joining = true; n.said.clear(); }
    crate::pages::redraw();
    std::thread::spawn(move || {
        let said = if crate::launcher::on_path("adb") { join(&to).unwrap_or_default() } else { String::new() };
        { let mut n = now(); n.joining = false; n.said = said; }
        crate::pages::redraw();
        look(true);
    });
}

fn log_path() -> String { format!("{}/monolith-native-phone.log", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())) }

/// the reason in scrcpy's own words: its last ERROR line
fn reason(log: &str) -> String {
    log.lines().rev().find_map(|l| l.split_once("ERROR:").map(|(_, t)| t.trim().chars().take(180).collect::<String>())).filter(|t| !t.is_empty()).unwrap_or_default()
}

/// this phone's screen opened in a window (once: open already, nothing)
fn show(serial: String, name: String) {
    if is_open(&serial) { return; }
    let mut c = Command::new("scrcpy");
    c.args(args(&serial, &name, &crate::settings::raw())).stdin(Stdio::null());
    match std::fs::File::create(log_path()).and_then(|f| Ok((f.try_clone()?, f))) { Ok((a, b)) => { c.stdout(a).stderr(b); } Err(_) => { c.stdout(Stdio::null()).stderr(Stdio::null()); } }
    // (its own group: it stays when the shell is started again)
    { use std::os::unix::process::CommandExt; c.process_group(0); }
    let mut child = match c.spawn() { Ok(c) => c, Err(_) => { look(true); return; } };
    open_list().push((serial.clone(), child.id()));
    crate::pages::redraw();
    std::thread::spawn(move || {
        // (asked, not waited for: its number is only given up with the list held, so Close never
        // stops a program that has got it since)
        let end = loop {
            std::thread::sleep(Duration::from_millis(700));
            let mut l = open_list();
            match child.try_wait() { Ok(None) => {} r => { l.retain(|o| o.1 != child.id()); break r.ok().flatten(); } }
        };
        // (1: it couldn't start. 2: the phone went away. Closed by you: neither)
        if end.is_some_and(|e| e.code() == Some(1)) {
            let why = reason(&std::fs::read_to_string(log_path()).unwrap_or_default());
            let body = if why.is_empty() { tr("scrcpy stopped without saying why").to_string() } else { trf("scrcpy says: {}", &[&why]) };
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "phone", tr("The phone's screen couldn't be shown"), &body]).spawn());
        }
        look(true);
        crate::pages::redraw();
    });
}

fn close(serial: &str) {
    let l = open_list();
    if let Some((_, pid)) = l.iter().find(|o| o.0 == serial) { unsafe { libc::kill(*pid as i32, libc::SIGTERM); } }
}

/// `monolith phone`: the one phone that's ready is shown; else the page that says what's missing.
/// (A phone used over Wi-Fi before is connected to first)
pub fn ask() {
    std::thread::spawn(|| {
        let ready = |s: &Seen| match s { Seen::Phones(p) => p.iter().filter(|p| p.tie == Tie::Ready).cloned().collect::<Vec<_>>(), _ => Vec::new() };
        let mut s = probe();
        if let (Seen::Phones(_), true) = (&s, ready(&s).is_empty()) {
            if let Some(to) = crate::settings::get("phone.address").as_str().and_then(address) {
                let said = join(&to);
                now().said = said.unwrap_or_default();
                s = probe();
            }
        }
        let r = ready(&s);
        { let mut n = now(); n.seen = s; n.at = Some(Instant::now()); }
        if let [p] = &r[..] { if !is_open(&p.serial) { show(p.serial.clone(), p.name.clone()); return; } }
        if let Ok(me) = std::env::current_exe() { let _ = Command::new(me).args(["msg", "settings", "phone"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(); }
    });
}

/// a button on the page
pub fn act(what: &str) {
    match what.split_once(' ').unwrap_or((what, "")) {
        ("show", s) => {
            let name = match &now().seen { Seen::Phones(p) => p.iter().find(|p| p.serial == s && p.tie == Tie::Ready).map(|p| p.name.clone()), _ => None };
            if let Some(n) = name { show(s.to_string(), n); }
        }
        ("close", s) => close(s),
        ("connect", _) => connect(),
        ("look", _) => { now().seen = Seen::Looking; look(true); }
        ("copy", _) => { if let Some(c) = how(&os_release()) { crate::reap::bg(Command::new("wl-copy").arg("--").arg(c).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()); } }
        ("site", _) => crate::reap::bg(Command::new("xdg-open").arg("https://github.com/Genymobile/scrcpy/blob/master/doc/linux.md").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()),
        // (in a terminal: the code the phone shows is typed there)
        ("pair", _) => {
            let mut argv = crate::launcher::terminal_argv();
            argv.extend(["monolith", "phone", "pair"].map(String::from));
            if let Some((c, rest)) = argv.split_first() {
                if let Ok(mut c) = Command::new(c).args(rest).spawn() { std::thread::spawn(move || { let _ = c.wait(); look(true); }); }
            }
        }
        _ => {}
    }
}

fn os_release() -> String { std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default() }

/// the command that installs scrcpy on this distro, where it's known for sure
fn how(os: &str) -> Option<&'static str> {
    let of = |k: &str| os.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim_matches(['"', '\'']).to_string();
    let ids = format!("{} {}", of("ID="), of("ID_LIKE="));
    ids.split_whitespace().find_map(|id| Some(match id {
        "arch" => "sudo pacman -S scrcpy",
        "gentoo" => "sudo emerge --ask app-mobilephone/scrcpy",
        "fedora" => "sudo dnf copr enable zeno/scrcpy && sudo dnf install scrcpy",
        _ => return None,
    }))
}

/// the card: how things stand, the phones there are with their buttons, or what to do
#[allow(clippy::too_many_arguments)]
pub fn card(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    use crate::pages::{press, tones, wrap};
    look(false);
    let (seen, said, joining) = { let n = now(); (n.seen.clone(), n.said.clone(), n.joining) };
    let (container, high, _, text, sub, accent) = tones(p);
    let pad = crate::draw::pad_in(20.0, w, 200.0, 20.0).max(20.0);
    let phones: &[Phone] = if let Seen::Phones(l) = &seen { l } else { &[] };
    let ready = phones.iter().any(|p| p.tie == Tie::Ready);
    let install = how(&os_release());
    let title = match &seen {
        Seen::Looking => "Looking for your phone…",
        Seen::NoScrcpy => "scrcpy isn't installed",
        Seen::NoAdb => "adb isn't installed",
        _ if ready => "Your phone is ready",
        _ if phones.is_empty() => "No phone yet",
        _ => "Almost there",
    };
    let about = match &seen {
        Seen::Looking => String::new(),
        Seen::NoScrcpy => tr("The program that brings an Android phone's screen to this PC. It's free, and installing it is yours to do; this page sees it by itself once it's there.").into(),
        Seen::NoAdb => tr("scrcpy talks to the phone through it. It's in your distro's android-tools package (adb on some); this page sees it by itself once it's there.").into(),
        _ if ready && st.v["phone"]["watch"].as_bool() == Some(true) => tr("Its screen opens in a window, only to look at.").into(),
        _ if ready => tr("Its screen opens in a window: the mouse and the keyboard work on it, and text copied on one can be pasted on the other.").into(),
        _ if phones.is_empty() => tr("Android phones and tablets. An iPhone can't be shown here: Apple doesn't let other systems do it this way.").into(),
        _ => String::new(),
    };
    // what to do, a line each
    let steps: &[&str] = if matches!(seen, Seen::Phones(_)) && phones.is_empty() { &[
        "On the phone: Settings, About phone, and tap Build number seven times. That brings up Developer options",
        "In Developer options, switch USB debugging on",
        "Plug it in with a cable that carries data, and tap Allow when the phone asks about this PC",
        "Without a cable (Android 11 and newer): Wireless debugging in the same place. Pair it once, then type its address, both below",
    ] } else { &[] };
    let note = if matches!(seen, Seen::Phones(_)) && !ready { tr("Monolith never changes anything on the phone. When you're done, you can switch debugging off again.") } else { "" };
    let mut yy = y + pad;
    let tw = w - 2.0 * pad - 56.0;
    // (measured first, the box under everything)
    let about = wrap(p, &about, 12.5 * s, tw * s).into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let steps: Vec<Vec<String>> = steps.iter().map(|t| wrap(p, tr(t), 12.5 * s, (w - 2.0 * pad - 34.0) * s)).collect();
    let note = wrap(p, note, 11.5 * s, (w - 2.0 * pad) * s).into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let said = wrap(p, &if joining { tr("Connecting…").to_string() } else { said }, 12.5 * s, (w - 2.0 * pad) * s).into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let words = |t: Tie, wifi: bool| match t {
        Tie::Ready if wifi => "Over Wi-Fi",
        Tie::Ready => "By cable",
        Tie::Unasked => "Unlock it and tap Allow: it asks whether this PC may use it",
        Tie::Joining => "Connecting…",
        Tie::Silent => "It doesn't answer: unlock it, or take the cable out and put it in again",
        Tie::Barred => "This account may not use it: the system's rules for Android phones (udev) are missing. They come with android-tools or android-udev-rules",
        Tie::Odd => "It's in recovery or update mode: start it normally",
    };
    let has_cmd = matches!(seen, Seen::NoScrcpy);
    let buttons = matches!(seen, Seen::NoScrcpy | Seen::NoAdb) || !st.v["phone"]["address"].as_str().unwrap_or("").trim().is_empty();
    let rows: Vec<(usize, Vec<String>, f32)> = phones.iter().enumerate().map(|(i, ph)| {
        let room = w - 2.0 * pad - 60.0 - if ph.tie == Tie::Ready { 190.0 } else { 12.0 };
        let l = wrap(p, tr(words(ph.tie, ph.wifi)), 12.0 * s, room * s);
        let h = 44.0 + l.len() as f32 * 16.0;
        (i, l, h)
    }).collect();
    let head_h = (26.0 + about.len() as f32 * 18.0).max(44.0);
    let mut total = pad + head_h;
    if has_cmd && install.is_some() { total += 12.0 + 40.0; }
    for r in &rows { total += 10.0 + r.2; }
    if !steps.is_empty() { total += 8.0; }
    for l in &steps { total += 8.0 + l.len() as f32 * 18.0; }
    if !said.is_empty() { total += 12.0 + said.len() as f32 * 18.0; }
    if buttons { total += 14.0 + 40.0; }
    if !note.is_empty() { total += 12.0 + note.len() as f32 * 16.0; }
    total += pad;
    if let Some(pm) = pm.as_deref_mut() {
        let (ow, oc) = crate::draw::outline(text, accent);
        crate::prefs::boxed(pm, x, y, w, total, 20.0, crate::prefrail::plain(container), crate::prefrail::edge(ow), oc, s);
        let c = p.colors.m("primary_container", (60, 60, 80), 1.0);
        Painter::pill(pm, (x + pad) * s, yy * s, 44.0 * s, 44.0 * s, 22.0 * s, c);
        crate::cc::glyph_f(p, pm, "phonelink", x + pad + 22.0, yy + 22.0, 22.0, accent, s, false);
        let tx = x + pad + 56.0;
        let ty = if about.is_empty() { yy + 22.0 } else { yy + 11.0 };
        p.text_k(pm, title, tx * s, ty * s, 17.0 * s, text, 5);
        for (i, l) in about.iter().enumerate() { p.text_k(pm, l, tx * s, (yy + 34.0 + i as f32 * 18.0) * s, 12.5 * s, sub, 0); }
    }
    yy += head_h;
    // (how it's installed here, as a line to copy)
    if let (true, Some(c)) = (has_cmd, install) {
        yy += 12.0;
        let bw = crate::prefs::button_w(p, "Copy", "content_copy", s);
        if let Some(pm) = pm.as_deref_mut() {
            Painter::pill(pm, (x + pad) * s, yy * s, (w - 2.0 * pad - bw - 8.0) * s, 40.0 * s, 12.0 * s, high);
            let t = p.fit(c, 12.5 * s, 0, (w - 2.0 * pad - bw - 8.0 - 28.0) * s);
            p.text_k(pm, &t, (x + pad + 14.0) * s, (yy + 20.0) * s, 12.5 * s, text, 0);
        }
        press(p, pm.as_deref_mut(), x + w - pad - bw, yy + 20.0, "Copy", "content_copy", false, Hit::Set("phone:do", "copy"), st, hits, s);
        yy += 40.0;
    }
    for (i, lines, h) in rows {
        yy += 10.0;
        let ph = &phones[i];
        let open = is_open(&ph.serial);
        if let Some(pm) = pm.as_deref_mut() {
            Painter::pill(pm, (x + pad) * s, yy * s, (w - 2.0 * pad) * s, h * s, 14.0 * s, high);
            let ic = match ph.tie { Tie::Ready if ph.wifi => "wifi", Tie::Ready => "phonelink", Tie::Joining => "progress_activity", _ => "lock" };
            crate::cc::glyph_f(p, pm, ic, x + pad + 28.0, yy + h / 2.0, 20.0, if ph.tie == Tie::Ready { accent } else { sub }, s, false);
            let room = (w - 2.0 * pad - 60.0 - if ph.tie == Tie::Ready { 190.0 } else { 12.0 }) * s;
            let name = p.fit(&ph.name, 14.0 * s, 5, room);
            p.text_k(pm, &name, (x + pad + 56.0) * s, (yy + 20.0) * s, 14.0 * s, text, 5);
            if open { p.text_k(pm, "Open in its window", (x + pad + 56.0) * s, (yy + 40.0) * s, 12.0 * s, accent, 0); }
            else { for (j, l) in lines.iter().enumerate() { p.text_k(pm, l, (x + pad + 56.0) * s, (yy + 40.0 + j as f32 * 16.0) * s, 12.0 * s, sub, 0); } }
        }
        if ph.tie == Tie::Ready {
            let (label, ic, a) = if open { ("Close it", "close", "close") } else { ("Show its screen", "open_in_new", "show") };
            let bw = crate::prefs::button_w(p, label, ic, s);
            press(p, pm.as_deref_mut(), x + w - pad - 10.0 - bw, yy + h / 2.0, label, ic, !open, Hit::Set("phone:do", crate::prefs::intern(&format!("{a} {}", ph.serial))), st, hits, s);
        }
        yy += h;
    }
    if !steps.is_empty() { yy += 8.0; }
    for (i, l) in steps.iter().enumerate() {
        yy += 8.0;
        if let Some(pm) = pm.as_deref_mut() {
            p.text_k(pm, &format!("{}.", i + 1), (x + pad + 8.0) * s, (yy + 9.0) * s, 12.5 * s, accent, 5);
            for (j, t) in l.iter().enumerate() { p.text_k(pm, t, (x + pad + 34.0) * s, (yy + 9.0 + j as f32 * 18.0) * s, 12.5 * s, text, 0); }
        }
        yy += l.len() as f32 * 18.0;
    }
    if buttons {
        yy += 14.0;
        let mut bx = x + pad;
        if has_cmd { bx += press(p, pm.as_deref_mut(), bx, yy + 20.0, "How to install it", "open_in_new", install.is_none(), Hit::Set("phone:do", "site"), st, hits, s) + 8.0; }
        if matches!(seen, Seen::NoScrcpy | Seen::NoAdb) { press(p, pm.as_deref_mut(), bx, yy + 20.0, "Look again", "refresh", false, Hit::Set("phone:do", "look"), st, hits, s); }
        else { press(p, pm.as_deref_mut(), bx, yy + 20.0, "Connect over Wi-Fi", "wifi", !ready, Hit::Set("phone:do", "connect"), st, hits, s); }
        yy += 40.0;
    }
    // (under the button, which stays where it was pressed)
    if !said.is_empty() {
        yy += 12.0;
        if let Some(pm) = pm.as_deref_mut() { for (j, t) in said.iter().enumerate() { p.text_k(pm, t, (x + pad) * s, (yy + 9.0 + j as f32 * 18.0) * s, 12.5 * s, accent, 0); } }
        yy += said.len() as f32 * 18.0;
    }
    if let (false, Some(pm)) = (note.is_empty(), pm) { for (j, t) in note.iter().enumerate() { p.text_k(pm, t, (x + pad) * s, (yy + 12.0 + 8.0 + j as f32 * 16.0) * s, 11.5 * s, sub, 0); } }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phones_as_adb_lists_them() {
        let out = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\n\
            1A2B3C4D5E             device usb:1-4 product:panther model:Pixel_7 device:panther transport_id:1\n\
            192.168.1.40:37015     device product:a52q model:SM_A525F device:a52q transport_id:2\n\
            adb-R5CT-abc._adb-tls-connect._tcp offline transport_id:9\n\
            R58M12345              unauthorized usb:1-2 transport_id:3\n\
            0099aabb               no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-3 transport_id:4\n\
            deadbeef               recovery usb:1-1 transport_id:5\n\
            cafe                   authorizing usb:1-9 transport_id:6\n\n";
        let p = parse(out);
        let got: Vec<(&str, &str, bool, Tie)> = p.iter().map(|p| (p.serial.as_str(), p.name.as_str(), p.wifi, p.tie)).collect();
        assert_eq!(got, vec![
            ("1A2B3C4D5E", "Pixel 7", false, Tie::Ready),
            ("192.168.1.40:37015", "SM A525F", true, Tie::Ready),
            ("adb-R5CT-abc._adb-tls-connect._tcp", "adb-R5CT-abc._adb-tls-connect._tcp", true, Tie::Silent),
            ("R58M12345", "R58M12345", false, Tie::Unasked),
            ("0099aabb", "0099aabb", false, Tie::Barred),
            ("deadbeef", "deadbeef", false, Tie::Odd),
            ("cafe", "cafe", false, Tie::Joining),
        ]);
        assert!(parse("List of devices attached\n\n").is_empty() && parse("").is_empty());
        assert!(parse("adb: failed to start daemon\n").is_empty());
    }

    #[test]
    fn only_addresses_reach_adb() {
        assert_eq!(address(" 192.168.1.40:37015 ").as_deref(), Some("192.168.1.40:37015"));
        for ok in ["phone.lan", "[fe80::1%wlan0]:5555"] { assert!(address(ok).is_some(), "{ok}"); }
        for bad in ["", "  ", "-H evil", "--help", "1.2.3.4; rm -rf ~", "a b", "$(id)"] { assert!(address(bad).is_none(), "{bad}"); }
    }

    #[test]
    fn started_as_the_settings_say() {
        assert_eq!(args("S1", "Pixel 7", &json!({})), ["--serial=S1", "--window-title=Pixel 7"]);
        assert_eq!(args("S1", "P", &json!({ "phone": { "size": 1280, "sound": false, "watch": true } })), ["--serial=S1", "--window-title=P", "--max-size=1280", "--no-audio", "--no-control"]);
        assert_eq!(args("S1", "P", &json!({ "phone": { "size": 0, "sound": true, "watch": false } })).len(), 2);
    }

    /// nothing here is ever asked to change the phone (adb tcpip, adb shell settings…)
    #[test]
    fn the_phone_is_left_alone() {
        let me = include_str!("phone.rs").split("#[cfg(test)]").next().unwrap();
        for verb in ["\"tcpip\"", "\"shell\"", "\"root\"", "\"install\"", "--tcpip"] { assert!(!me.contains(verb), "{verb}"); }
        assert_eq!(me.matches("asked(\"adb\"").count(), 2);
    }

    #[test]
    fn the_install_line_for_this_distro() {
        assert_eq!(how("NAME=x\nID=cachyos\nID_LIKE=arch\n"), Some("sudo pacman -S scrcpy"));
        assert_eq!(how("NAME='Gentoo'\nID='gentoo'\n"), Some("sudo emerge --ask app-mobilephone/scrcpy"));
        assert!(how("ID=fedora\n").unwrap().contains("copr"));
        assert_eq!(how("ID=void\n"), None);
        assert_eq!(how(""), None);
    }

    #[test]
    fn why_it_stopped() {
        assert_eq!(reason("INFO: x\nERROR: Could not find any ADB device\nERROR: Server connection failed\n"), "Server connection failed");
        assert_eq!(reason("INFO: x\n"), "");
    }
}
