//! CPU and memory use (from /proc) and the clock.

#[derive(Default)]
pub struct Stats {
    pub cpu: u32,
    pub mem: u32,
    pub gpu: u32,
    /// a GPU's use was read (none: no card that says it; shown as "—", not as an idle 0% (#251))
    pub gpu_seen: bool,
    /// memory in use (bytes), the CPU's temperature (°C)
    pub mem_used: u64,
    pub temp: f32,
    temp_file: Option<Option<std::path::PathBuf>>,
    /// when the CPU sensor was last looked for (none found: looked for again every 30 s, a driver
    /// loaded late was missing for the whole session (#250))
    temp_looked: Option<std::time::Instant>,
    /// whether this second's temperatures were read (a sensor that stopped answering kept its last
    /// one, and the heat warning went on about it (#249))
    pub temp_fresh: bool,
    pub gpu_fresh: bool,
    pub vram_used: u64,
    pub vram_total: u64,
    pub gpu_temp: f32,
    pub gpu_watts: f32,
    pub gpu_clock: f32,
    /// where that card sits ("0000:03:00.0"), its folder's name
    pub gpu_slot: String,
    /// the card picked in the settings (sysmon.card); empty: chosen here
    pub gpu_want: String,
    /// a card inside the processor: it has no memory of its own
    pub gpu_inside: bool,
    gpu_dir: std::path::PathBuf,
    pub mem_total: u64,
    /// the last minute, a sample a second (0..1): cpu, gpu, mem, temp, vram, gpu temp
    pub hist: [std::collections::VecDeque<f32>; 6],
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
        // (OpenBSD: kern.cp_time's ticks, and the memory from sysctl / vmstat)
        #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
        {
            if let Some((busy, total)) = crate::bsdsys::cpu_ticks() {
                let idle = total - busy;
                let (li, lt) = self.last;
                if lt > 0 && total > lt { self.cpu = (100 * (total - lt).saturating_sub(idle - li.min(idle)) / (total - lt)) as u32; }
                self.last = (idle, total);
            }
            if let Some(c) = crate::bsdsys::cpu_temp() { self.temp = c; }
            if let Some((used, t)) = crate::bsdsys::mem_kb_kept() {
                if t > 0 { self.mem = (100 * used / t) as u32; self.mem_used = used * 1024; self.mem_total = t * 1024; }
            }
        }
        // the GPU: the busiest card (AMD's gpu_busy_percent), and its own memory and sensor folder.
        // They were three lookups: a busy card's use with another card's memory and heat (#248)
        // (Intel's and NVIDIA's have no such file: read their own ways, gpu.rs)
        let others = crate::gpu::latest();
        let slot = |d: &std::path::Path| std::fs::canonicalize(d).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let busiest = std::fs::read_dir("/sys/class/drm").ok().into_iter().flatten().flatten()
            .filter_map(|e| { let d = e.path().join("device"); let b = std::fs::read_to_string(d.join("gpu_busy_percent")).ok()?.trim().parse::<u32>().ok()?; Some((b, d)) })
            .max_by_key(|x| (!self.gpu_want.is_empty() && slot(&x.1) == self.gpu_want, x.0));
        let which = {
            let mut l: Vec<(String, u32, bool)> = if others.is_empty() { Vec::new() } else { busiest.iter().map(|(b, d)| (slot(d), *b, d.join("mem_info_vram_total").exists())).collect() };
            let mine = l.len();
            l.extend(others.iter().map(|o| (o.slot.clone(), o.busy.unwrap_or(0), !o.inside)));
            crate::gpu::choose(&l, &self.gpu_slot, &self.gpu_want).filter(|i| *i >= mine).map(|i| others[i - mine].clone())
        };
        let busiest = if which.is_some() { None } else { busiest };
        self.gpu_inside = which.as_ref().is_some_and(|w| w.inside);
        self.gpu = busiest.as_ref().map_or(0, |x| x.0);
        self.gpu_seen = busiest.is_some();
        if let Some((_, d)) = busiest.as_ref().filter(|x| x.1 != self.gpu_dir) {
            self.gpu_slot = std::fs::canonicalize(d).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            self.gpu_dir = d.clone();
        }
        // the CPU package sensor (k10temp / zenpower on AMD, coretemp on Intel); none: looked for again
        if matches!(self.temp_file, Some(None)) && self.temp_looked.is_none_or(|t| t.elapsed().as_secs() >= 30) { self.temp_file = None; }
        if self.temp_file.is_none() {
            self.temp_looked = Some(std::time::Instant::now());
            self.temp_file = Some(std::fs::read_dir("/sys/class/hwmon").ok().and_then(|d| d.flatten().find(|e| {
                matches!(std::fs::read_to_string(e.path().join("name")).unwrap_or_default().trim(), "k10temp" | "zenpower" | "coretemp")
            }).map(|e| e.path().join("temp1_input"))));
        }
        self.temp_fresh = false;
        if let Some(Some(f)) = &self.temp_file {
            match std::fs::read_to_string(f).ok().and_then(|s| s.trim().parse::<f32>().ok()) {
                Some(v) => { self.temp = v / 1000.0; self.temp_fresh = true; }
                // (the sensor gone: looked for again)
                None => self.temp_file = None,
            }
        }
        // the GPU's video memory, temperature, power draw and clock: that card's own (its hwmon)
        let num = |p: std::path::PathBuf| std::fs::read_to_string(p).ok().and_then(|s| s.trim().parse::<f64>().ok());
        self.gpu_fresh = false;
        if let Some((_, d)) = &busiest {
            self.vram_used = num(d.join("mem_info_vram_used")).unwrap_or(0.0) as u64;
            self.vram_total = num(d.join("mem_info_vram_total")).unwrap_or(0.0) as u64;
            let mon = std::fs::read_dir(d.join("hwmon")).ok().and_then(|r| r.flatten().map(|e| e.path()).next());
            if let Some(m) = mon {
                if let Some(v) = num(m.join("temp1_input")) { self.gpu_temp = (v / 1000.0) as f32; self.gpu_fresh = true; }
                self.gpu_watts = num(m.join("power1_average")).or_else(|| num(m.join("power1_input"))).map_or(0.0, |v| (v / 1e6) as f32);
                self.gpu_clock = num(m.join("freq1_input")).map_or(0.0, |v| (v / 1e6) as f32);
            }
        }
        if let Some(w) = &which {
            (self.gpu, self.gpu_seen, self.gpu_slot, self.gpu_dir) = (w.busy.unwrap_or(0), w.busy.is_some(), w.slot.clone(), Default::default());
            (self.vram_used, self.vram_total) = w.vram;
            // (one in the processor is as warm as the processor: the same piece)
            self.gpu_temp = w.temp.unwrap_or(if w.inside && self.temp_fresh { self.temp } else { 0.0 });
            self.gpu_fresh = w.temp.is_some();
            (self.gpu_watts, self.gpu_clock) = (w.watts.unwrap_or(0.0), w.clock.unwrap_or(0.0));
        }
        // memory: what's in use (everything but what's available)
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok());
            if let (Some(t), Some(a)) = (get("MemTotal:"), get("MemAvailable:")) {
                if t > 0 { self.mem = (100 * (t - a.min(t)) / t) as u32; self.mem_used = (t - a.min(t)) * 1024; self.mem_total = t * 1024; }
            }
        }
        let vram = if self.vram_total > 0 { self.vram_used as f32 / self.vram_total as f32 } else { 0.0 };
        let now = [self.cpu as f32 / 100.0, self.gpu as f32 / 100.0, self.mem as f32 / 100.0, (self.temp / 100.0).min(1.0), vram, (self.gpu_temp / 100.0).min(1.0)];
        for (h, v) in self.hist.iter_mut().zip(now) { h.push_back(v); while h.len() > 60 { h.pop_front(); } }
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

/// the date, "Friday, 27 November"
pub fn date() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{}, {} {}", crate::i18n::tr(DAYS[tm.tm_wday.clamp(0, 6) as usize]), tm.tm_mday, crate::i18n::tr(MONTHS[tm.tm_mon.clamp(0, 11) as usize]))
    }
}

/// How long the computer has slept since it was started: `Instant` doesn't count that time. Only Linux says it
pub fn slept() -> std::time::Duration {
    #[cfg(target_os = "linux")]
    {
        let at = |c| { let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 }; unsafe { libc::clock_gettime(c, &mut t) }; std::time::Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.clamp(0, 999_999_999) as u32) };
        // (the one that's behind read first: never below nothing)
        let m = at(libc::CLOCK_MONOTONIC);
        return at(libc::CLOCK_BOOTTIME).saturating_sub(m);
    }
    #[allow(unreachable_code)]
    std::time::Duration::ZERO
}

/// the time as (hours, minutes, seconds) and the date stacked ("Friday", "27 Nov")
pub fn clock_parts() -> ((u32, u32, u32), String, String) {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        ((tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32), crate::i18n::tr(DAYS[tm.tm_wday.clamp(0, 6) as usize]).into(), format!("{} {}", tm.tm_mday, crate::i18n::tr(MON[tm.tm_mon.clamp(0, 11) as usize])))
    }
}

/// the date as the control center writes it ("Friday 27 November")
pub fn long_date() -> String { date().replacen(", ", " ", 1) }

/// a CPU temperature for show: "—" with no sensor to read (a VM, no driver; kept at 0)
pub fn temp_text(c: f32, unit: &str) -> String { if c > 0.5 { format!("{}{unit}", c.round()) } else { "—".into() } }
