//! CPU and memory use (from /proc) and the clock.

#[derive(Default)]
pub struct Stats {
    pub cpu: u32,
    pub mem: u32,
    last: (u64, u64),
}

impl Stats {
    pub fn sample(&mut self) {
        // CPU: the share of time not idle since the last look
        if let Ok(s) = std::fs::read_to_string("/proc/stat") {
            if let Some(line) = s.lines().next() {
                let n: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
                if n.len() >= 5 {
                    let idle = n[3] + n[4];
                    let total: u64 = n.iter().take(8).sum();
                    let (li, lt) = self.last;
                    if lt > 0 && total > lt {
                        self.cpu = (100 * (total - lt).saturating_sub(idle - li.min(idle)) / (total - lt)) as u32;
                    }
                    self.last = (idle, total);
                }
            }
        }
        // memory: what's in use (everything but what's available)
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok());
            if let (Some(t), Some(a)) = (get("MemTotal:"), get("MemAvailable:")) {
                if t > 0 { self.mem = (100 * (t - a.min(t)) / t) as u32; }
            }
        }
    }
}

/// the time, HH:MM, in this computer's time zone
pub fn clock() -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}
