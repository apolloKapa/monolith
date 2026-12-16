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

pub enum Ask { Up, Down, Set(u32), One(String, u32), Look, Restore }

/// each monitor's brightness as you last set it here, kept in a file: a monitor that forgets it
/// (back from standby, on again, another desktop logged in to) is set back to it. Only what you set
/// through Monolith: the monitor's own buttons aren't undone while it stays on
fn kept_file() -> std::path::PathBuf {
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
    for m in list { k.insert(kept_key(m), m.v); }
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
        if let Some(&want) = k.get(&kept_key(m)) { if want != m.v { m.v = want; write_ddc(m); any = true; } }
    }
    any
}

/// what the worker tells the shell: a level (0..1) to show in the pop-up, one changed quietly
/// (from Settings: no pop-up over it), the screens found (Settings draws its row again)
pub enum Told { Level(f32), Quiet(f32), Seen }

/// why a screen has no brightness to set
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why { Looking, NoBrightnessctl, NoBacklight, NoDdcutil, NoAnswer }

/// a monitor that takes DDC: its connector's name, its I2C bus, its brightness and the most it takes
#[derive(Clone)]
struct Ddc { name: String, bus: String, v: u32, most: u32 }

#[derive(Default)]
struct Seen { back: Option<u32>, ddc: Option<Vec<(String, u32)>>, brightnessctl: bool, ddcutil: bool }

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
        Some(l) => l.iter().find(|m| m.0 == name).map(|m| m.1).ok_or(if s.ddcutil { Why::NoAnswer } else { Why::NoDdcutil }),
    }
}

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn has(cmd: &str) -> bool {
    Command::new(cmd).arg("--version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok()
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
        let (v, most) = out("ddcutil", &["--bus", &bus, "getvcp", "10", "--brief"]).and_then(|s| parse_vcp(&s)).unwrap_or((50, 100));
        Ddc { name, bus, v: (v * 100 + most / 2) / most, most }
    }).collect()
}

/// the level sent to a monitor; whether it took it. Not taken: what it really has read back into
/// `m` (the slider and the level kept showed one the monitor never took (#106)), and said once
fn write_ddc(m: &mut Ddc) -> bool {
    let raw = (m.v * m.most + 50) / 100;
    let ok = Command::new("ddcutil").args(["--bus", &m.bus, "--noverify", "setvcp", "10", &raw.to_string()]).output().is_ok_and(|o| o.status.success());
    if !ok {
        if let Some((v, most)) = out("ddcutil", &["--bus", &m.bus, "getvcp", "10", "--brief"]).and_then(|s| parse_vcp(&s)) { m.v = (v * 100 + most / 2) / most; m.most = most; }
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "display-brightness", "Brightness not changed", &format!("{} didn't take the new level (DDC/CI may be off in its menu)", m.name)]).spawn());
        }
    }
    ok
}

/// wsconsctl's brightness ("62.50%", or with its name in front) as a whole percent
fn parse_wscons(said: &str) -> Option<u32> {
    let t = said.lines().next()?.trim();
    let t = t.rsplit('=').next()?.trim().trim_end_matches('%');
    t.parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v.round() as u32)
}

fn write_back(v: u32) {
    if cfg!(target_os = "openbsd") {
        let _ = Command::new("wsconsctl").arg(format!("display.brightness={v}")).output();
        return;
    }
    if cfg!(target_os = "freebsd") {
        let _ = Command::new("backlight").arg(v.to_string()).output();
        return;
    }
    let _ = Command::new("brightnessctl").args(["-c", "backlight", "set", &format!("{v}%")]).output();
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
        loop {
            let Ok(first) = asks.recv() else { return };
            // (a held key, a dragged slider: all the asks waiting, as one)
            let mut wish: Vec<Ask> = vec![first];
            loop { match asks.recv_timeout(Duration::from_millis(15)) { Ok(a) => wish.push(a), Err(RecvTimeoutError::Timeout) => break, Err(_) => return } }
            let step = |v: u32, a: &Ask| -> u32 { match a { Ask::Up => (v + 5).min(100), Ask::Down => v.saturating_sub(5), Ask::Set(n) => (*n).min(100), _ => v } };
            // Settings' page opened: the monitors looked for (again after a while: one plugged
            // in since, or its own buttons used)
            if wish.iter().any(|a| matches!(a, Ask::Look)) && (ddc.is_none() || looked.elapsed() > Duration::from_secs(20)) {
                if back.is_none() { back = backlight(); }
                ddc = Some(monitors());
                looked = Instant::now();
                publish(&back, &ddc);
                let _ = tx.send(Told::Seen);
            }
            // a screen added or switched on again: given a moment to wake, then each set back
            if wish.iter().any(|a| matches!(a, Ask::Restore)) {
                std::thread::sleep(Duration::from_secs(3));
                if back.is_none() || ddc.is_some() {
                    let mut l = monitors();
                    looked = Instant::now();
                    if restore(&mut l) { let _ = tx.send(Told::Seen); }
                    ddc = Some(l);
                    publish(&back, &ddc);
                }
            }
            // one screen, from Settings: the newest wish for each
            let mut ones: Vec<(String, u32)> = Vec::new();
            for a in &wish { if let Ask::One(n, v) = a { ones.retain(|o| o.0 != *n); ones.push((n.clone(), (*v).min(100))); } }
            for (name, v) in ones {
                if built_in(&name) {
                    if back.is_some() { let v = v.max(1); back = Some(v); publish(&back, &ddc); let _ = tx.send(Told::Quiet(v as f32 / 100.0)); write_back(v); }
                    continue;
                }
                let list = ddc.get_or_insert_with(monitors);
                let Some(i) = list.iter().position(|m| m.name == name) else { continue };
                list[i].v = v;
                // (sent first, then shown and kept: as the monitor has it)
                write_ddc(&mut list[i]);
                let one = list[i].clone();
                if back.is_none() { let _ = tx.send(Told::Quiet(list.iter().map(|m| m.v).sum::<u32>() as f32 / list.len() as f32 / 100.0)); }
                publish(&back, &ddc);
                keep_levels(std::slice::from_ref(&one));
            }
            // the keys, the control center's slider: every screen there is to set
            if !wish.iter().any(|a| matches!(a, Ask::Up | Ask::Down | Ask::Set(_))) { continue; }
            if let Some(v) = &mut back {
                for a in &wish { *v = step(*v, a).max(1); }
                let now = *v;
                let _ = tx.send(Told::Level(now as f32 / 100.0));
                publish(&back, &ddc);
                write_back(now);
                continue;
            }
            let list = ddc.get_or_insert_with(Vec::new);
            // (none found: one may have been turned on since)
            // (one found now: the key or slider that asked is used on it, not dropped (#107))
            if list.is_empty() { *list = monitors(); looked = Instant::now(); let none = list.is_empty(); publish(&back, &ddc); if none { continue; } }
            let list = ddc.get_or_insert_with(Vec::new);
            for m in list.iter_mut() { for a in &wish { m.v = step(m.v, a); } }
            for m in list.iter_mut() { write_ddc(m); }
            let _ = tx.send(Told::Level(list.iter().map(|m| m.v).sum::<u32>() as f32 / list.len() as f32 / 100.0));
            let all = list.clone();
            publish(&back, &ddc);
            keep_levels(&all);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
