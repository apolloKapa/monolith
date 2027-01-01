//! Screen brightness, as the shell does it: a laptop's backlight (brightnessctl), else each
//! monitor's own over DDC/CI (ddcutil, like its buttons). One worker thread owns it: DDC is slow
//! (a tenth of a second or so a write), so the monitors are written one after another and only
//! the newest wish is sent (a held key asks many times). The new level is told at once, for the
//! pop-up, before the slow writing.
//!
//! Settings → Displays sets one screen at a time (`Ask::One`): the built-in screen is the
//! backlight, any other is its monitor over DDC, found by the connector's name (DP-1, HDMI-A-1:
//! what the compositor calls the screen too). On a laptop the monitors are only looked for when
//! that page asks (`Ask::Look`): the keys need the backlight alone, and looking takes a second.

use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use calloop::channel::Sender;

pub enum Ask { Up, Down, Set(u32), One(String, u32), Look, Restore, Found(Vec<Ddc>, bool) }

/// each monitor's brightness as you last set it here, kept in a file: a monitor that forgets it
/// (back from standby, on again, another desktop logged in to) is set back to it. Only what you set
/// through Monolith: the monitor's own buttons aren't undone while it stays on
fn kept_file() -> std::path::PathBuf {
    #[cfg(test)]
    { return tests::dir().join("brightness.json"); }
    #[allow(unreachable_code)]
    let state = std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(state).join("monolith/brightness.json")
}
fn kept() -> std::collections::BTreeMap<String, u32> {
    std::fs::read_to_string(kept_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
/// a monitor's name in the file: its connector's, or when ddcutil names none (NVIDIA's own
/// driver) its I2C bus, so two such monitors don't share one level
fn kept_key(m: &Ddc) -> String { if m.name.is_empty() { format!("i2c-{}", m.bus) } else { m.name.clone() } }
fn keep_levels(list: &[Ddc]) {
    let mut k = kept();
    for m in list { if let Some(v) = m.v { k.insert(kept_key(m), v); } }
    let f = kept_file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = f.with_extension("json.new");
    if serde_json::to_string(&k).ok().is_some_and(|t| std::fs::write(&tmp, t).is_ok()) { let _ = std::fs::rename(&tmp, &f); }
}
/// the monitors whose level isn't the one kept: set back (true: one was)
fn restore(list: &mut [Ddc]) -> bool {
    let k = kept();
    let mut any = false;
    for m in list.iter_mut() {
        if let Some(&want) = k.get(&kept_key(m)) { if Some(want) != m.v { write_ddc(m, want); any = true; } }
    }
    any
}

/// what the worker tells the shell: a level (0..1) to show in the pop-up, one changed quietly
/// (from Settings: no pop-up over it), the screens found (Settings draws its row again)
pub enum Told { Level(f32), Quiet(f32), Seen }

/// why a screen has no brightness to set
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why { Looking, NoBrightnessctl, NoBacklight, NoDdcutil, NoAnswer }

/// a monitor that takes DDC: its connector's name, its I2C bus, its brightness (None: it didn't say;
/// 50 was taken then, and a key's small step sent it far from where it was (#893)) and the most it takes
#[derive(Clone)]
pub struct Ddc { name: String, bus: String, v: Option<u32>, most: u32 }

#[derive(Default)]
struct Seen { back: Option<u32>, ddc: Option<Vec<(String, Option<u32>)>>, brightnessctl: bool, ddcutil: bool }

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static ASK: Mutex<Option<std::sync::mpsc::Sender<Ask>>> = Mutex::new(None);

/// the worker's door, kept so Settings can ask too
pub fn keep(tx: std::sync::mpsc::Sender<Ask>) { *ASK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx); }
pub fn ask(a: Ask) { if let Some(tx) = ASK.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { let _ = tx.send(a); } }

/// a laptop's own panel, by its connector's name
pub fn built_in(name: &str) -> bool { ["eDP", "LVDS", "DSI"].iter().any(|p| name.starts_with(p)) }

/// how bright a screen is (0…100), or why that can't be set
pub fn level(name: &str) -> Result<u32, Why> {
    let g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = g.as_ref() else { return Err(Why::Looking) };
    if built_in(name) {
        return s.back.ok_or(if s.brightnessctl { Why::NoBacklight } else { Why::NoBrightnessctl });
    }
    match &s.ddc {
        None => Err(Why::Looking),
        Some(l) => l.iter().find(|m| m.0 == name).and_then(|m| m.1).ok_or(if s.ddcutil { Why::NoAnswer } else { Why::NoDdcutil }),
    }
}

/// a program by its name (tests: stand-ins of their own, never the real screens)
#[cfg(not(test))]
fn tool(cmd: &str) -> &str { cmd }
#[cfg(test)]
fn tool(cmd: &str) -> std::path::PathBuf { tests::dir().join(cmd) }

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(tool(cmd)).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn has(cmd: &str) -> bool {
    Command::new(tool(cmd)).arg("--version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok()
}

fn backlight() -> Option<u32> {
    // (OpenBSD: the console's display, through wscons; the user who logged in on the console owns
    // it, so no root needed. "display.brightness=62.50%")
    if cfg!(target_os = "openbsd") {
        return out("wsconsctl", &["-n", "display.brightness"]).and_then(|s| parse_wscons(&s));
    }
    // (FreeBSD: backlight(8), its base system's, a laptop's panel; -q says only the number)
    if cfg!(target_os = "freebsd") {
        return out("backlight", &["-q"]).and_then(|s| s.trim().parse::<f32>().ok()).map(|v| v.round().clamp(0.0, 100.0) as u32);
    }
    out("brightnessctl", &["-c", "backlight", "-m"]).and_then(|s| s.lines().next()?.split(',').nth(3)?.trim_end_matches('%').parse().ok())
}

/// "card1-DP-1" → "DP-1"
fn connector(text: &str) -> String {
    let t = text.trim();
    match t.strip_prefix("card").and_then(|r| r.split_once('-')) {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest.to_string(),
        _ => t.to_string(),
    }
}

/// the monitors in `ddcutil detect --brief`'s words that take DDC: (connector, bus)
fn parse_detect(detect: &str) -> Vec<(String, String)> {
    let mut list = Vec::new();
    for block in detect.split("\n\n") {
        // ("Invalid display": a TV that doesn't answer, a screen that is off)
        if !block.lines().any(|l| l.starts_with("Display ")) { continue; }
        let field = |keys: &[&str]| block.lines().find_map(|l| { let l = l.trim(); keys.iter().find_map(|k| l.strip_prefix(k)) }).map(|v| v.trim().to_string());
        let Some(bus) = field(&["I2C bus:"]).and_then(|b| b.strip_prefix("/dev/i2c-").map(String::from)) else { continue };
        let name = field(&["DRM connector:", "DRM_connector:"]).map(|c| connector(&c)).unwrap_or_default(); // (ddcutil's own words, old and new)
        list.push((name, bus));
    }
    list
}

/// "VCP 10 C 50 100" → (50, 100)
fn parse_vcp(said: &str) -> Option<(u32, u32)> {
    let mut w = said.split_whitespace().skip(3);
    let v = w.next()?.parse().ok()?;
    Some((v, w.next().and_then(|m| m.parse().ok()).filter(|m| *m > 0).unwrap_or(100)))
}

fn monitors() -> Vec<Ddc> {
    let Some(detect) = out("ddcutil", &["detect", "--brief"]) else { return Vec::new() };
    parse_detect(&detect).into_iter().map(|(name, bus)| {
        let mut m = Ddc { name, bus, v: None, most: 100 };
        read_ddc(&mut m);
        m
    }).collect()
}

/// what a monitor has now, asked: false when it doesn't say
fn read_ddc(m: &mut Ddc) -> bool {
    match out("ddcutil", &["--bus", &m.bus, "getvcp", "10", "--brief"]).and_then(|s| parse_vcp(&s)) {
        Some((v, most)) => { m.v = Some((v * 100 + most / 2) / most); m.most = most; true }
        None => { m.v = None; false }
    }
}

/// said once for each screen: it didn't take the level
fn not_taken(name: &str, why: &str) {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if said.iter().any(|s| s == name) { return; }
    said.push(name.to_string());
    crate::reap::bg(Command::new(tool("notify-send")).args(["-a", "Monolith", "-i", "display-brightness", "Brightness not changed", why]).spawn());
}

/// a level sent to a monitor; whether it took it. Not taken: what it really has read back into `m`
/// (the slider and the level kept showed one the monitor never took (#106)), unknown when it
/// doesn't say that either (#891). One that hasn't said its level is asked first: its scale
/// isn't known before that
fn write_ddc(m: &mut Ddc, want: u32) -> bool {
    let ok = (m.v.is_some() || read_ddc(m)) && {
        let raw = (want * m.most + 50) / 100;
        Command::new(tool("ddcutil")).args(["--bus", &m.bus, "--noverify", "setvcp", "10", &raw.to_string()]).output().is_ok_and(|o| o.status.success())
    };
    if ok { m.v = Some(want); } else {
        read_ddc(m);
        not_taken(&m.name, &format!("{} didn't take the new level (DDC/CI may be off in its menu)", m.name));
    }
    ok
}

/// the monitors' levels as one, 0..1 (None: none of them says)
fn together(list: &[Ddc]) -> Option<f32> {
    let known: Vec<u32> = list.iter().filter_map(|m| m.v).collect();
    (!known.is_empty()).then(|| known.iter().sum::<u32>() as f32 / known.len() as f32 / 100.0)
}

/// wsconsctl's brightness ("62.50%", or with its name in front) as a whole percent
fn parse_wscons(said: &str) -> Option<u32> {
    let t = said.lines().next()?.trim();
    let t = t.rsplit('=').next()?.trim().trim_end_matches('%');
    t.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v.round() as u32)
}

fn write_back(v: u32) -> bool {
    let did = |cmd: &str, args: &[&str]| Command::new(tool(cmd)).args(args).output().is_ok_and(|o| o.status.success());
    if cfg!(target_os = "openbsd") { return did("wsconsctl", &[&format!("display.brightness={v}")]); }
    if cfg!(target_os = "freebsd") { return did("backlight", &[&v.to_string()]); }
    did("brightnessctl", &["-c", "backlight", "set", &format!("{v}%")])
}
/// the laptop's panel set. Not taken: what it really has, for the slider and the next key (the
/// level asked for stayed there, and the next key went on from it (#892))
fn set_back(back: &mut Option<u32>, v: u32) -> bool {
    let was = std::mem::replace(back, Some(v));
    if write_back(v) { return true; }
    *back = backlight().or(was);
    not_taken("the built-in screen", "The built-in screen didn't take the new level");
    false
}

/// the worker: asks in, what happened out
pub fn run(asks: Receiver<Ask>, tx: Sender<Told>) {
    std::thread::spawn(move || {
        let mut back = backlight();
        // (no backlight: a desktop PC, whose keys set the monitors. Looked for now, so the first
        // key doesn't wait for it)
        let mut ddc: Option<Vec<Ddc>> = if back.is_none() { Some(monitors()) } else { None };
        // (a desktop just started: monitors that forgot their level since, set back)
        if let Some(l) = &mut ddc { restore(l); }
        let mut looked = Instant::now();
        // (OpenBSD: wsconsctl, always there, stands for brightnessctl; FreeBSD: backlight)
        let tools = (cfg!(any(target_os = "openbsd", target_os = "freebsd")) || has("brightnessctl"), has("ddcutil"));
        let publish = |back: &Option<u32>, ddc: &Option<Vec<Ddc>>| {
            *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Seen { back: *back, ddc: ddc.as_ref().map(|l| l.iter().map(|m| (m.name.clone(), m.v)).collect()), brightnessctl: tools.0, ddcutil: tools.1 });
        };
        publish(&back, &ddc);
        let _ = tx.send(Told::Seen);
        // (a screen added or switched on again: given three seconds to wake, then each set back. The
        // looking for them, a second or more, is done on a thread of its own: the keys waited for
        // all of it (#894). On a laptop too, when a monitor has a level kept (#895))
        const WAKE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
        let mut restore_at: Option<Instant> = (ddc.is_none() && !kept().is_empty()).then(Instant::now);
        let mut looking = false;
        // (set here while they were looked for: as set, not as found)
        let mut touched: Vec<String> = Vec::new();
        let look = |back_too: bool| { std::thread::spawn(move || ask(Ask::Found(monitors(), back_too))); };
        loop {
            let first = match restore_at {
                None => match asks.recv() { Ok(a) => a, Err(_) => return },
                Some(t) => match asks.recv_timeout(t.saturating_duration_since(Instant::now())) {
                    Ok(a) => a,
                    Err(RecvTimeoutError::Timeout) => {
                        // (still looking for some other reason: after that)
                        if looking { restore_at = Some(Instant::now() + Duration::from_millis(500)); continue; }
                        restore_at = None;
                        (looking, touched) = (true, Vec::new());
                        look(true);
                        continue;
                    }
                    Err(_) => return,
                },
            };
            // (a held key, a dragged slider: all the asks waiting, as one)
            let mut wish: Vec<Ask> = vec![first];
            loop { match asks.recv_timeout(Duration::from_millis(15)) { Ok(a) => wish.push(a), Err(RecvTimeoutError::Timeout) => break, Err(_) => return } }
            let step = |v: u32, a: &Ask| -> u32 { match a { Ask::Up => (v + 5).min(100), Ask::Down => v.saturating_sub(5), Ask::Set(n) => (*n).min(100), _ => v } };
            // Settings' page opened: the panel's level read again, the monitors looked for (again
            // after a while: one plugged in since, or its own buttons used)
            if wish.iter().any(|a| matches!(a, Ask::Look)) {
                back = backlight();
                publish(&back, &ddc);
                let _ = tx.send(Told::Seen);
                if !looking && (ddc.is_none() || looked.elapsed() > Duration::from_secs(20)) { (looking, touched) = (true, Vec::new()); look(false); }
            }
            if wish.iter().any(|a| matches!(a, Ask::Restore)) && (back.is_none() || ddc.is_some() || !kept().is_empty()) { restore_at = Some(Instant::now() + WAKE); }
            // what was found
            for a in &mut wish {
                let Ask::Found(l, back_too) = a else { continue };
                let mut l = std::mem::take(l);
                for m in l.iter_mut().filter(|m| touched.contains(&m.name)) {
                    if let Some(v) = ddc.iter().flatten().find(|o| o.name == m.name).and_then(|o| o.v) { m.v = Some(v); }
                }
                if *back_too { restore(&mut l); }
                (looking, looked) = (false, Instant::now());
                ddc = Some(l);
                publish(&back, &ddc);
                let _ = tx.send(Told::Seen);
            }
            // one screen, from Settings: the newest wish for each
            let mut ones: Vec<(String, u32)> = Vec::new();
            for a in &wish { if let Ask::One(n, v) = a { ones.retain(|o| o.0 != *n); ones.push((n.clone(), (*v).min(100))); } }
            for (name, v) in ones {
                if built_in(&name) {
                    if back.is_some() { set_back(&mut back, v.max(1)); publish(&back, &ddc); let _ = tx.send(Told::Quiet(back.unwrap_or(0) as f32 / 100.0)); }
                    continue;
                }
                let list = ddc.get_or_insert_with(monitors);
                let Some(i) = list.iter().position(|m| m.name == name) else { continue };
                // (sent first, then shown, and kept once the monitor took it)
                let took = write_ddc(&mut list[i], v);
                touched.push(name.clone());
                let one = list[i].clone();
                if back.is_none() { if let Some(k) = together(list) { let _ = tx.send(Told::Quiet(k)); } }
                publish(&back, &ddc);
                if took { keep_levels(std::slice::from_ref(&one)); } else { let _ = tx.send(Told::Seen); }
            }
            // the keys, the control center's slider: every screen there is to set
            if !wish.iter().any(|a| matches!(a, Ask::Up | Ask::Down | Ask::Set(_))) { continue; }
            // (a key goes on from where the screen is now: changed by something else since, it jumped)
            if back.is_some() && !wish.iter().any(|a| matches!(a, Ask::Set(_))) { back = backlight().or(back); }
            if let Some(v) = back {
                let want = wish.iter().fold(v, |v, a| step(v, a).max(1));
                // (shown at once; put right if it wasn't taken)
                let _ = tx.send(Told::Level(want as f32 / 100.0));
                if !set_back(&mut back, want) { let _ = tx.send(Told::Level(back.unwrap_or(v) as f32 / 100.0)); }
                publish(&back, &ddc);
                continue;
            }
            let list = ddc.get_or_insert_with(Vec::new);
            // (none found: one may have been turned on since)
            // (one found now: the key or slider that asked is used on it, not dropped (#107))
            if list.is_empty() { *list = monitors(); looked = Instant::now(); let none = list.is_empty(); publish(&back, &ddc); if none { continue; } }
            let list = ddc.get_or_insert_with(Vec::new);
            let mut took: Vec<Ddc> = Vec::new();
            for m in list.iter_mut() {
                // (its level not known: asked again first, and left alone when it still doesn't say)
                if m.v.is_none() && !read_ddc(m) { not_taken(&m.name, &format!("{} doesn't say how bright it is (DDC/CI may be off in its menu)", m.name)); continue; }
                let want = wish.iter().fold(m.v.unwrap_or(50), |v, a| step(v, a));
                touched.push(m.name.clone());
                if write_ddc(m, want) { took.push(m.clone()); }
            }
            if let Some(k) = together(list) { let _ = tx.send(Told::Level(k)); }
            publish(&back, &ddc);
            keep_levels(&took);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// where the stand-in programs and their screens are (one folder for this run)
    pub fn dir() -> std::path::PathBuf { std::env::temp_dir().join(format!("monolith-bright-test-{}", std::process::id())) }

    /// stand-ins for ddcutil (one monitor, DP-1: its level in `mon`, "40 100") and brightnessctl
    /// (a panel: `panel`, "30"; none without the file). `no-set`, `no-get`: they refuse
    fn stand_ins() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir();
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ddc = r#"#!/bin/sh
d=$(dirname "$0")
case "$*" in
*detect*) sleep 0.3; [ -f $d/mon ] && printf 'Display 1\n   I2C bus:  /dev/i2c-11\n   DRM connector:  card0-DP-1\n' ;;
*getvcp*) [ -f $d/no-get ] && exit 1; read v m < $d/mon; echo "VCP 10 C $v $m" ;;
*setvcp*) [ -f $d/no-set ] && exit 1; read v m < $d/mon; for a; do n=$a; done; echo "$n $m" > $d/mon; echo $n >> $d/sets ;;
esac
"#;
        let back = r#"#!/bin/sh
d=$(dirname "$0")
case "$*" in
*set*) [ -f $d/no-set ] && exit 1; for a; do n=$a; done; echo ${n%\%} > $d/panel ;;
*-m*) [ -f $d/panel ] || exit 1; echo "x,backlight,1,$(cat $d/panel)%,100" ;;
esac
"#;
        for (n, s) in [("ddcutil", ddc), ("brightnessctl", back)] {
            std::fs::write(d.join(n), s).unwrap();
            std::fs::set_permissions(d.join(n), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    fn put(f: &str, s: &str) { std::fs::write(dir().join(f), s).unwrap(); }
    fn gone(f: &str) { let _ = std::fs::remove_file(dir().join(f)); }
    fn read(f: &str) -> String { std::fs::read_to_string(dir().join(f)).unwrap_or_default().trim().to_string() }
    /// waits for something to become so (2.5 s at most)
    fn till(what: &str, f: impl Fn() -> bool) {
        for _ in 0..125 { if f() { return; } std::thread::sleep(Duration::from_millis(20)); }
        panic!("never: {what}");
    }
    fn worker() -> std::sync::mpsc::Sender<Ask> {
        *SEEN.lock().unwrap() = None;
        let (tx, rx) = std::sync::mpsc::channel();
        let (told, _) = calloop::channel::channel();
        keep(tx.clone());
        run(rx, told);
        till("started", || SEEN.lock().unwrap().is_some());
        tx
    }

    #[test]
    fn a_level_is_only_kept_once_the_screen_took_it() {
        // ── a desktop: one monitor, at 10 of 100, that doesn't say its level at first ──
        stand_ins();
        put("mon", "10 100"); put("no-get", "");
        let ask = worker();
        assert!(level("DP-1").is_err());
        ask.send(Ask::Up).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(read("mon"), "10 100", "a step from a level nobody knows");
        // (it says it now: from there)
        gone("no-get");
        ask.send(Ask::Up).unwrap();
        till("10 to 15", || read("mon") == "15 100" && level("DP-1") == Ok(15));
        // (written a moment after it's shown)
        till("kept", || read("brightness.json").contains("\"DP-1\":15"));
        // (refused, and no word of what it has: not kept, not shown as if it had)
        put("no-set", ""); put("no-get", "");
        ask.send(Ask::One("DP-1".into(), 80)).unwrap();
        till("unknown", || level("DP-1").is_err());
        assert!(read("brightness.json").contains("\"DP-1\":15"));
        gone("no-set"); gone("no-get");
        // (forgotten in its sleep: set back, and the keys answered while that's waited for)
        put("mon", "90 100");
        ask.send(Ask::Restore).unwrap();
        till("set back", || read("mon") == "15 100");

        // ── a laptop with the same monitor, Settings never opened ──
        put("panel", "30"); put("mon", "90 100"); gone("sets");
        drop(ask);
        let ask = worker();
        till("the monitor's kept level at the start", || read("mon") == "15 100");
        till("seen", || level("DP-1") == Ok(15));
        put("mon", "90 100");
        let from = Instant::now();
        ask.send(Ask::Restore).unwrap();
        ask.send(Ask::Up).unwrap();
        till("the panel's key", || read("panel") == "35");
        assert!(from.elapsed() < Duration::from_millis(600), "the key waited {:?}", from.elapsed());
        // (kept just after it's written: waited for, a loaded PC had the file a moment first)
        till("the panel's level kept", || level("eDP-1") == Ok(35));
        till("set back again", || read("mon") == "15 100");
        // (the panel refuses: the slider and the next key stay with what it has)
        put("no-set", "");
        ask.send(Ask::One("eDP-1".into(), 70)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(level("eDP-1"), Ok(35));
        gone("no-set");
        ask.send(Ask::Up).unwrap();
        till("35 to 40", || read("panel") == "40");
        let _ = std::fs::remove_dir_all(dir());
    }

    #[test]
    fn the_monitors_that_answer_are_found_by_their_connector() {
        let said = "Invalid display\n   I2C bus:          /dev/i2c-8\n   DRM connector:    card0-HDMI-A-1\n   Monitor:          SAM:SAMSUNG:\n\nDisplay 1\n   I2C bus:          /dev/i2c-11\n   DRM connector:    card0-DP-1\n   drm_connector_id: 457\n   Monitor:          GSM:LG:1\n\nDisplay 2\n   I2C bus:          /dev/i2c-12\n   DRM_connector:    card12-DP-2\n   Monitor:          SAM:LC27:2\n";
        assert_eq!(parse_detect(said), vec![("DP-1".to_string(), "11".to_string()), ("DP-2".to_string(), "12".to_string())]);
        assert_eq!(connector("card1-eDP-1"), "eDP-1");
        assert_eq!(connector("DP-3"), "DP-3");
        assert_eq!(parse_vcp("VCP 10 C 50 100"), Some((50, 100)));
        assert_eq!(parse_vcp("VCP 10 C 120 255"), Some((120, 255)));
        assert_eq!(parse_vcp("VCP 10 ERR"), None);
        assert_eq!(parse_wscons("display.brightness=62.50%\n"), Some(63));
        assert_eq!(parse_wscons("100.00%"), Some(100));
        assert_eq!(parse_wscons("wsconsctl: /dev/ttyC0: Permission denied"), None);
        assert!(built_in("eDP-1") && built_in("LVDS-1") && !built_in("DP-1") && !built_in("HDMI-A-1"));
    }
}
