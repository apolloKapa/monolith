//! OpenBSD's and FreeBSD's answers to what Linux keeps in /sys and /proc: the battery and the
//! charger (OpenBSD's apm, FreeBSD's ACPI sysctls), the processors' time and the memory (sysctl),
//! how long it has been up. Read with the base system's own
//! tools, so nothing is linked that a Linux build would miss.

use std::process::{Command, Stdio};

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// A sysctl's value. Ones that never change while it runs (the host, the release, the memory
/// fitted, when it started) are asked once: each answer is a process started, and the quick menu
/// asked for them all at every opening
pub fn sysctl(name: &str) -> Option<String> {
    const FIXED: [&str; 9] = ["kern.boottime", "kern.hostname", "kern.osrelease", "kern.ostype", "kern.version", "hw.physmem", "hw.pagesize", "hw.model", "hw.ncpu"];
    if !FIXED.contains(&name) { return out("sysctl", &["-n", name]); }
    static KEPT: std::sync::Mutex<Vec<(&'static str, Option<String>)>> = std::sync::Mutex::new(Vec::new());
    let mut g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = g.iter().find(|(k, _)| *k == name) { return v.clone(); }
    let v = out("sysctl", &["-n", name]);
    if let Some(k) = FIXED.iter().find(|k| **k == name) { g.push((k, v.clone())); }
    v
}

/// an answer kept for `ttl` (each is processes started: Linux reads a file for it)
fn kept<T: Clone>(slot: &std::sync::Mutex<Option<(std::time::Instant, T)>>, ttl: std::time::Duration, f: impl FnOnce() -> T) -> T {
    let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() { if at.elapsed() < ttl { return v.clone(); } }
    let v = f();
    *g = Some((std::time::Instant::now(), v.clone()));
    v
}

/// The charger: in or not; None without a battery. Asked every second (the plug sound): one
/// process (OpenBSD's apm -a, FreeBSD's hw.acpi.acline), and none for a minute once there's
/// no battery. It was the whole of apm() each time, four processes a second all day
pub fn mains() -> Option<bool> {
    static NONE_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let g = NONE_SINCE.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60)) { return None; }
    }
    if apm().is_none() { *NONE_SINCE.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now()); return None; }
    #[cfg(target_os = "freebsd")]
    let v = sysctl("hw.acpi.acline").map(|a| a.trim() == "1");
    #[cfg(not(target_os = "freebsd"))]
    let v = out("apm", &["-a"]).map(|a| a.trim() == "1");
    v
}

/// the battery, as apm(8) says: level 0..1, charging, the charger in, minutes left (None: unknown)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apm { pub level: f32, pub charging: bool, pub mains: bool, pub mins: Option<u64> }

/// None without a battery (apm -b 4: absent; 255: unknown). One flag a call: the order apm prints
/// several in isn't the order they're given
#[cfg(target_os = "freebsd")]
fn apm_read() -> Option<Apm> {
    // (hw.acpi.battery.life: percent; .state: 1 discharging, 2 charging, 7 none; .time: minutes
    // left, -1 unknown; hw.acpi.acline: the charger)
    let life: f32 = sysctl("hw.acpi.battery.life")?.parse().ok()?;
    let state: i64 = sysctl("hw.acpi.battery.state")?.parse().ok()?;
    if state == 7 || life < 0.0 { return None; }
    let mains = sysctl("hw.acpi.acline").is_some_and(|a| a.trim() == "1");
    let mins = sysctl("hw.acpi.battery.time").and_then(|m| m.trim().parse::<i64>().ok()).filter(|m| *m > 0).map(|m| m as u64);
    Some(Apm { level: (life / 100.0).clamp(0.0, 1.0), charging: state & 2 != 0, mains, mins })
}

#[cfg(not(target_os = "freebsd"))]
fn apm_read() -> Option<Apm> {
    let one = |f: &str| out("apm", &[f]);
    from_apm(&one("-b")?, &one("-l")?, one("-a").as_deref(), one("-m").as_deref())
}

/// the memory (mem_kb), kept 5 s: it moves slowly, and each reading is a process or two (vmstat)
pub fn mem_kb_kept() -> Option<(u64, u64)> {
    static LAST: std::sync::Mutex<Option<(std::time::Instant, Option<(u64, u64)>)>> = std::sync::Mutex::new(None);
    kept(&LAST, std::time::Duration::from_secs(5), mem_kb)
}

/// the battery (apm_read), kept 10 s: the bar, the widgets and the wallpaper's battery saver each asked
pub fn apm() -> Option<Apm> {
    static LAST: std::sync::Mutex<Option<(std::time::Instant, Option<Apm>)>> = std::sync::Mutex::new(None);
    kept(&LAST, std::time::Duration::from_secs(10), apm_read)
}

pub fn from_apm(state: &str, pct: &str, ac: Option<&str>, mins: Option<&str>) -> Option<Apm> {
    let state: i64 = state.trim().parse().ok()?;
    if state == 4 || state == 255 { return None; }
    let pct: f32 = pct.trim().parse().ok()?;
    let mains = ac.is_some_and(|a| a.trim() == "1");
    let mins = mins.and_then(|m| m.trim().parse::<i64>().ok()).filter(|m| *m > 0).map(|m| m as u64);
    Some(Apm { level: (pct / 100.0).clamp(0.0, 1.0), charging: state == 3, mains, mins })
}

/// the processors' ticks so far: (busy, all), from kern.cp_time (OpenBSD: user,nice,sys,spin,intr,idle
/// with commas; FreeBSD: user nice sys intr idle with spaces: idle is the last either way)
pub fn cpu_ticks() -> Option<(u64, u64)> {
    let t: Vec<u64> = sysctl("kern.cp_time")?.split([',', ' ']).filter_map(|x| x.trim().parse().ok()).collect();
    if t.len() < 5 { return None; }
    let all: u64 = t.iter().sum();
    Some((all - t[t.len() - 1], all))
}

/// the memory: (used, total) in kB. Used = active pages (vm.uvmexp's), as top(1) counts them
#[cfg(target_os = "freebsd")]
pub fn mem_kb() -> Option<(u64, u64)> {
    // (used = active + wired pages, as top(1) counts what's taken)
    let total = sysctl("hw.physmem")?.parse::<u64>().ok()? / 1024;
    let page = sysctl("hw.pagesize").and_then(|p| p.parse::<u64>().ok()).unwrap_or(4096);
    let n = |k: &str| sysctl(k).and_then(|v| v.parse::<u64>().ok());
    let used = n("vm.stats.vm.v_active_count")? + n("vm.stats.vm.v_wire_count").unwrap_or(0);
    Some(((used * page / 1024).min(total), total))
}

#[cfg(not(target_os = "freebsd"))]
pub fn mem_kb() -> Option<(u64, u64)> {
    let total = sysctl("hw.physmem")?.parse::<u64>().ok()? / 1024;
    // (vmstat -s: "<n> pages active", "<n> bytes per page")
    let s = out("vmstat", &["-s"])?;
    let num = |what: &str| s.lines().find(|l| l.trim_end().ends_with(what)).and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    let page = num("bytes per page").unwrap_or(4096);
    let active = num("pages active")?;
    Some(((active * page / 1024).min(total), total))
}

/// seconds since it started (kern.boottime: "{ sec = 1765300000, usec = 0 } …" or the bare number)
/// the CPU's temperature (°C): FreeBSD's coretemp/amdtemp (dev.cpu.0.temperature, "45.0C") or
/// its ACPI thermal zone; OpenBSD's sensors (hw.sensors.cpu0.temp0, "45.00 degC"; km0 on AMD,
/// acpitz0). The one that answers is found once; None when none does (a VM, no driver loaded)
pub fn cpu_temp() -> Option<f32> {
    static FOUND: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    const NAMES: [&str; 5] = ["dev.cpu.0.temperature", "hw.acpi.thermal.tz0.temperature",
        "hw.sensors.cpu0.temp0", "hw.sensors.km0.temp0", "hw.sensors.acpitz0.temp0"];
    let name = (*FOUND.get_or_init(|| NAMES.into_iter().find(|n| sysctl(n).and_then(|v| temp_value(&v)).is_some())))?;
    sysctl(name).and_then(|v| temp_value(&v))
}

/// "45.0C" / "45.00 degC" / "318.1K" → °C
pub fn temp_value(v: &str) -> Option<f32> {
    let v = v.trim();
    let num: String = v.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    let n: f32 = num.parse().ok()?;
    let c = if v[num.len()..].trim_start().starts_with('K') { n - 273.15 } else { n };
    (c > 0.0 && c < 150.0).then_some(c)
}

pub fn uptime_secs() -> Option<f64> {
    let b = sysctl("kern.boottime")?;
    let sec: i64 = b.split(|c: char| !c.is_ascii_digit()).find(|w| w.len() >= 9)?.parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((now - sec).max(0) as f64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn temps() {
        assert_eq!(super::temp_value("45.0C"), Some(45.0));
        assert_eq!(super::temp_value("51.00 degC"), Some(51.0));
        assert!((super::temp_value("318.15K").unwrap() - 45.0).abs() < 0.01);
        assert_eq!(super::temp_value("0.0C"), None);
        assert_eq!(super::temp_value(""), None);
    }

    #[test]
    fn apm_is_read() {
        let a = super::from_apm("3", "57", Some("1"), Some("0")).unwrap();
        assert!(a.charging && a.mains && (a.level - 0.57).abs() < 1e-6 && a.mins.is_none());
        let a = super::from_apm("0", "80", Some("0"), Some("135")).unwrap();
        assert!(!a.charging && !a.mains && a.mins == Some(135));
        assert!(super::from_apm("4", "0", Some("1"), None).is_none());
    }
}
