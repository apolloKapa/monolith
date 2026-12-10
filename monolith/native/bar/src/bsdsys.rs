//! OpenBSD's answers to what Linux keeps in /sys and /proc: the battery and the charger (apm), the
//! processors' time and the memory (sysctl), how long it has been up. Read with the base system's own
//! tools, so nothing is linked that a Linux build would miss.

use std::process::{Command, Stdio};

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub fn sysctl(name: &str) -> Option<String> { out("sysctl", &["-n", name]) }

/// the battery, as apm(8) says: level 0..1, charging, the charger in, minutes left (None: unknown)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apm { pub level: f32, pub charging: bool, pub mains: bool, pub mins: Option<u64> }

/// None without a battery (apm -b 4: absent; 255: unknown). One flag a call: the order apm prints
/// several in isn't the order they're given
pub fn apm() -> Option<Apm> {
    let one = |f: &str| out("apm", &[f]);
    from_apm(&one("-b")?, &one("-l")?, one("-a").as_deref(), one("-m").as_deref())
}

pub fn from_apm(state: &str, pct: &str, ac: Option<&str>, mins: Option<&str>) -> Option<Apm> {
    let state: i64 = state.trim().parse().ok()?;
    if state == 4 || state == 255 { return None; }
    let pct: f32 = pct.trim().parse().ok()?;
    let mains = ac.is_some_and(|a| a.trim() == "1");
    let mins = mins.and_then(|m| m.trim().parse::<i64>().ok()).filter(|m| *m > 0).map(|m| m as u64);
    Some(Apm { level: (pct / 100.0).clamp(0.0, 1.0), charging: state == 3, mains, mins })
}

/// the processors' ticks so far: (busy, all), from kern.cp_time (user,nice,sys,spin,intr,idle)
pub fn cpu_ticks() -> Option<(u64, u64)> {
    let t: Vec<u64> = sysctl("kern.cp_time")?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if t.len() < 6 { return None; }
    let all: u64 = t.iter().sum();
    Some((all - t[5], all))
}

/// the memory: (used, total) in kB. Used = active pages (vm.uvmexp's), as top(1) counts them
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
pub fn uptime_secs() -> Option<f64> {
    let b = sysctl("kern.boottime")?;
    let sec: i64 = b.split(|c: char| !c.is_ascii_digit()).find(|w| w.len() >= 9)?.parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((now - sec).max(0) as f64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn apm_is_read() {
        let a = super::from_apm("3", "57", Some("1"), Some("0")).unwrap();
        assert!(a.charging && a.mains && (a.level - 0.57).abs() < 1e-6 && a.mins.is_none());
        let a = super::from_apm("0", "80", Some("0"), Some("135")).unwrap();
        assert!(!a.charging && !a.mains && a.mins == Some(135));
        assert!(super::from_apm("4", "0", Some("1"), None).is_none());
    }
}
