//! Low battery warnings (Settings → Notifications → Low battery): this computer's own battery, and
//! the wireless things with one (a mouse, a headset, a controller): the kernel's list of them, and
//! Bluetooth's. Looked at on a thread every half a minute; each is warned about once as it runs low
//! and once more just before it's empty, again only after it has been charged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// one battery as it is now. `key`: which one it is; `own`: this computer's
#[derive(Clone, Debug, PartialEq)]
pub struct Batt { pub key: String, pub name: String, pub level: u32, pub charging: bool, pub own: bool, pub secs: u64 }

/// a warning to be shown; `last`: nearly empty
#[derive(Clone, Debug, PartialEq)]
pub struct Warning { pub batt: Batt, pub last: bool }

static NOW: Mutex<Vec<Batt>> = Mutex::new(Vec::new());
static SAY: Mutex<Vec<Warning>> = Mutex::new(Vec::new());

/// the batteries as last read
pub fn now() -> Vec<Batt> { NOW.lock().map(|n| n.clone()).unwrap_or_default() }
/// the warnings that came up since the last call
pub fn take() -> Vec<Warning> { SAY.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default() }

fn root() -> PathBuf { std::env::var_os("MONOLITH_TEST_BATTERIES").map(PathBuf::from).unwrap_or_else(|| "/sys/class/power_supply".into()) }

/// the kernel's. A laptop with two counts as one: what's in both over what fits in both
fn kernel(root: &Path) -> Vec<Batt> {
    let mut out: Vec<Batt> = Vec::new();
    let mut own: Vec<(f64, f64, bool, f64)> = Vec::new();
    let mut down = false;
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let num = |f: &str| read(f).and_then(|s| s.parse::<f64>().ok());
        if read("type").as_deref() != Some("Battery") || read("present").as_deref() == Some("0") { continue; }
        let status = read("status").unwrap_or_default();
        let charging = status == "Charging" || status == "Full" || status == "Not charging";
        let level = num("capacity");
        if read("scope").as_deref() == Some("Device") {
            // (switched off or out of reach: what it had is only what it last said)
            if read("online").as_deref() == Some("0") { continue; }
            // (some only say how it is, no number)
            let Some(level) = level.or_else(|| match read("capacity_level").as_deref() { Some("Critical") => Some(5.0), Some("Low") => Some(15.0), _ => None }) else { continue };
            let key = e.file_name().to_string_lossy().to_string();
            let name = [read("manufacturer"), read("model_name")].into_iter().flatten().fold(String::new(), |a, b| if a.is_empty() || b.to_lowercase().starts_with(&a.to_lowercase()) { b } else { format!("{a} {b}") });
            out.push(Batt { name: if name.is_empty() { key.clone() } else { name }, key, level: level.clamp(0.0, 100.0) as u32, charging, own: false, secs: 0 });
        } else if let Some(level) = level {
            down |= status == "Discharging";
            let full = num("energy_full").or_else(|| num("charge_full")).filter(|f| *f > 0.0).unwrap_or(1.0);
            own.push((level, full, charging, num("power_now").or_else(|| num("current_now")).unwrap_or(0.0).abs()));
        }
    }
    if !own.is_empty() {
        let all: f64 = own.iter().map(|o| o.1).sum();
        let level = own.iter().map(|o| o.0 * o.1).sum::<f64>() / all;
        // (one on the wall: they all are, unless one runs down while the other rests. How long: what's left over what flows out)
        let (charging, flow) = (!down && (own.iter().any(|o| o.2 && o.0 < 99.0) || own.iter().all(|o| o.2)), own.iter().map(|o| o.3).sum::<f64>());
        let secs = if !charging && flow > 1.0 && all > 1.0 { (level / 100.0 * all / flow * 3600.0) as u64 } else { 0 };
        out.push(Batt { key: "own".into(), name: String::new(), level: level.clamp(0.0, 100.0) as u32, charging, own: true, secs });
    }
    out
}

/// The laptop's own battery: how full (0..1), charging, full, how long (s, 0: not known). Two of them (many
/// ThinkPads) are one: what's in both over what fits in both, and charging only when none runs down
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own { pub level: f32, pub charging: bool, pub full: bool, pub secs: u64 }
pub fn laptop() -> Option<Own> { laptop_at(&root()) }
fn laptop_at(root: &Path) -> Option<Own> {
    let mut all: Vec<(f64, String, f64, f64, f64)> = Vec::new();
    for e in std::fs::read_dir(root).ok()?.flatten() {
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).ok().map(|s| s.trim().to_string());
        let num = |f: &str| read(f).and_then(|s| s.parse::<f64>().ok());
        // (a mouse's or a headset's isn't the laptop's)
        if read("type").as_deref() != Some("Battery") || read("scope").as_deref() == Some("Device") || read("present").as_deref() == Some("0") { continue; }
        let Some(level) = num("capacity") else { continue };
        let (now, top, flow) = match (num("energy_now"), num("energy_full"), num("power_now")) {
            (Some(a), Some(b), Some(c)) => (a, b, c),
            _ => (num("charge_now").unwrap_or(0.0), num("charge_full").unwrap_or(0.0), num("current_now").unwrap_or(0.0)),
        };
        all.push((level, read("status").unwrap_or_default(), now, top, flow.abs()));
    }
    if all.is_empty() { return None; }
    let is = |w: &str| all.iter().any(|b| b.1 == w);
    let (down, charging) = (is("Discharging"), is("Charging") && !is("Discharging"));
    let full = !down && !charging && is("Full");
    // (by what each holds; not known of one: each counts the same)
    let weigh = |b: &(f64, String, f64, f64, f64)| if all.iter().all(|b| b.3 > 0.0) { b.3 } else { 1.0 };
    let level = all.iter().map(|b| b.0 * weigh(b)).sum::<f64>() / all.iter().map(weigh).sum::<f64>();
    let (now, top, flow) = all.iter().fold((0.0, 0.0, 0.0), |s, b| (s.0 + b.2, s.1 + b.3, s.2 + b.4));
    let secs = if flow > 1.0 { ((if charging || full { (top - now).max(0.0) } else { now }) / flow * 3600.0) as u64 } else { 0 };
    Some(Own { level: (level / 100.0).clamp(0.0, 1.0) as f32, charging, full, secs })
}

/// Bluetooth's, those the kernel doesn't have (`had`: its keys, a Bluetooth address in some)
fn bluetooth(had: &[Batt]) -> Vec<Batt> {
    if !std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut d| d.next().is_some()) { return Vec::new(); }
    let run = |args: &[&str]| std::process::Command::new("timeout").arg("2").arg("bluetoothctl").args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    run(&["devices", "Connected"]).lines().filter_map(|l| l.strip_prefix("Device ")?.split_whitespace().next().map(String::from)).take(16)
        .filter(|a| !had.iter().any(|b| b.key.to_lowercase().contains(&a.to_lowercase())))
        .filter_map(|a| told(&a, &run(&["info", &a]))).filter(|b| !had.iter().any(|h| h.name == b.name)).collect()
}
/// what bluetoothctl says of one
fn told(addr: &str, info: &str) -> Option<Batt> {
    let get = |k: &str| info.lines().find_map(|x| x.trim().strip_prefix(k));
    let level: u32 = get("Battery Percentage: ")?.split('(').nth(1)?.trim_end_matches(')').parse().ok()?;
    Some(Batt { key: addr.into(), name: get("Alias: ").or_else(|| get("Name: ")).unwrap_or(addr).to_string(), level: level.min(100), charging: false, own: false, secs: 0 })
}

/// what was said about each so far
#[derive(Default)]
struct Said(HashMap<String, (u32, u8)>);
impl Said {
    /// the warning due for a battery, if any; `low`: where it begins. It counts once it's been
    /// there twice in a row (a mouse just switched on can say 0 for a moment)
    fn due(&mut self, b: &Batt, low: u32) -> Option<bool> {
        let last_at = if b.own { 7 } else { 5 };
        let s = self.0.entry(b.key.clone()).or_default();
        if b.charging || b.level > low.saturating_add(4) { *s = (0, 0); return None; }
        let at: u8 = if b.level <= last_at { 2 } else if b.level <= low { 1 } else { 0 };
        if at <= s.1 { s.0 = 0; return None; }
        s.0 += 1;
        if s.0 < 2 { return None; }
        *s = (0, at);
        Some(at == 2)
    }
}

/// read from now on; the shell asks for what came up every second (take)
pub fn start() {
    std::thread::spawn(move || {
        let mut said = Said::default();
        let mut blue: (u32, Vec<Batt>) = (0, Vec::new());
        loop {
            let v = crate::settings::current();
            let n = &v["notifications"]["battery"];
            #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
            let mut all: Vec<Batt> = crate::bsdsys::apm().map(|a| Batt { key: "own".into(), name: String::new(), level: (a.level * 100.0) as u32, charging: a.charging || a.mains, own: true, secs: a.mins.map_or(0, |m| m * 60) }).into_iter().collect();
            #[cfg(not(any(target_os = "openbsd", target_os = "freebsd")))]
            let mut all = kernel(&root());
            // (Bluetooth's every other time: several programs run for it)
            if blue.0.is_multiple_of(2) { blue.1 = bluetooth(&all); }
            blue.0 = blue.0.wrapping_add(1);
            all.extend(blue.1.iter().cloned());
            if n["on"].as_bool() != Some(false) {
                let at = |k: &str, d: f64| n[k].as_f64().unwrap_or(d).clamp(1.0, 90.0) as u32;
                let (own, other) = (at("own", 20.0), at("other", 15.0));
                let new: Vec<Warning> = all.iter().filter_map(|b| said.due(b, if b.own { own } else { other }).map(|last| Warning { batt: b.clone(), last })).collect();
                if !new.is_empty() { if let Ok(mut s) = SAY.lock() { s.extend(new); } }
            }
            let new = NOW.lock().map(|mut g| { let new = *g != all; *g = all; new }).unwrap_or(false);
            // (Settings → Notifications says how full they are)
            if new { crate::pages::redraw(); }
            std::thread::sleep(Duration::from_secs(if std::env::var_os("MONOLITH_TEST_BATTERIES").is_some() { 2 } else { 30 }));
        }
    });
}

/// a warning's words: its title, what's under it
pub fn words(w: &Warning) -> (String, String) {
    use crate::i18n::{tr, trf};
    let b = &w.batt;
    let title = if b.own { tr(if w.last { "Battery almost empty" } else { "Battery low" }).to_string() }
        else { trf(if w.last { "{}: battery almost empty" } else { "{}: battery low" }, &[&b.name]) };
    let left = if b.secs >= 60 { trf("{}% left, about {}", &[&b.level, &crate::wfaces::hm(b.secs)]) } else { trf("{}% left", &[&b.level]) };
    (title, if b.own && w.last { format!("{left}. {}", tr("Plug it in now")) } else { left })
}
/// "Right now: …", for the settings page
pub fn right_now() -> String {
    let l: Vec<String> = now().iter().map(|b| format!("{} {}%", if b.own { crate::i18n::tr("This computer").to_string() } else { b.name.clone() }, b.level)).collect();
    if l.is_empty() { crate::i18n::tr("Nothing with a battery is connected right now").to_string() } else { crate::i18n::trf("Right now: {}", &[&l.join(", ")]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn b(level: u32, charging: bool, own: bool) -> Batt { Batt { key: "x".into(), name: "Mouse".into(), level, charging, own, secs: 0 } }

    #[test]
    fn said_once_low_and_once_almost_empty() {
        let mut s = Said::default();
        let run = |s: &mut Said, l: &[u32]| l.iter().map(|x| s.due(&b(*x, false, false), 15)).collect::<Vec<_>>();
        assert_eq!(run(&mut s, &[40, 15, 15, 14, 14, 16, 15, 15]), [None, None, Some(false), None, None, None, None, None]);
        assert_eq!(run(&mut s, &[5, 5, 4, 3]), [None, Some(true), None, None]);
        assert_eq!(s.due(&b(6, true, false), 15), None);
        // (charged: from the start; a moment at 0 isn't one)
        assert_eq!(run(&mut s, &[80, 0, 70, 12, 12]), [None, None, None, None, Some(false)]);
    }

    #[test]
    fn the_kernels_list() {
        let d = std::env::temp_dir().join(format!("monolith-batt-{}", std::process::id()));
        let put = |n: &str, l: &[(&str, &str)]| { let p = d.join(n); std::fs::create_dir_all(&p).unwrap(); for (f, t) in l { std::fs::write(p.join(f), t).unwrap(); } };
        put("BAT0", &[("type", "Battery\n"), ("capacity", "10"), ("energy_full", "20000000"), ("power_now", "10000000"), ("status", "Discharging")]);
        put("BAT1", &[("type", "Battery\n"), ("capacity", "70"), ("energy_full", "20000000"), ("power_now", "0"), ("status", "Unknown")]);
        put("AC", &[("type", "Mains"), ("online", "0")]);
        put("hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("online", "1"), ("capacity", "9"), ("model_name", "PRO X 2"), ("manufacturer", "Logitech")]);
        put("hidpp_battery_1", &[("type", "Battery"), ("scope", "Device"), ("online", "0"), ("capacity", "3")]);
        put("pad", &[("type", "Battery"), ("scope", "Device"), ("capacity_level", "Low")]);
        let mut l = kernel(&d);
        assert_eq!(laptop_at(&d), Some(Own { level: 0.4, charging: false, full: false, secs: 0 }));
        // (the other one resting as "Not charging" while this one runs down: not on the wall)
        put("BAT1", &[("status", "Not charging"), ("energy_now", "14000000")]);
        put("BAT0", &[("energy_now", "2000000")]);
        assert!(kernel(&d).iter().any(|b| b.own && !b.charging));
        assert_eq!(laptop_at(&d), Some(Own { level: 0.4, charging: false, full: false, secs: 5760 }));
        put("BAT0", &[("status", "Charging")]);
        assert_eq!(laptop_at(&d), Some(Own { level: 0.4, charging: true, full: false, secs: 8640 }));
        put("BAT0", &[("status", "Full")]);
        assert!(laptop_at(&d).is_some_and(|b| b.full && !b.charging));
        l.sort_by(|a, b| a.key.cmp(&b.key));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(l.iter().map(|b| (b.key.as_str(), b.name.as_str(), b.level, b.own)).collect::<Vec<_>>(), [("hidpp_battery_0", "Logitech PRO X 2", 9, false), ("own", "", 40, true), ("pad", "pad", 15, false)]);
        assert_eq!(l[1].secs, 5760);
        let t = told("AA:BB", "Device AA:BB\n\tName: Buds\n\tAlias: My buds\n\tBattery Percentage: 0x0a (10)\n").unwrap();
        assert_eq!((t.name.as_str(), t.level), ("My buds", 10));
    }
}
