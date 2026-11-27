//! Screen time, counted as the shell counts it (core/Wellbeing.qml): every 10 s the app in front gets
//! 10 s (not while idle for 2 minutes, not when Settings → Wellbeing has it off), by day, by hour
//! and by app and hour; kept in ~/.local/state/monolith/next-wellbeing.json (written each minute,
//! 6 weeks of days, 2 of app hours). A limit an app reached, the day's goal reached: said once.

use serde_json::{json, Map, Value};

pub struct Wellbeing { data: Value, loaded: bool, warned: Vec<String>, dirty: bool }

fn file() -> String { format!("{}/.local/state/monolith/next-wellbeing.json", std::env::var("HOME").unwrap_or_default()) }

fn today_hour() -> (String, usize) {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday), tm.tm_hour.clamp(0, 23) as usize)
    }
}

/// today as "2026-11-27"
pub fn today() -> String { today_hour().0 }

fn keep_last(m: &mut Map<String, Value>, n: usize) {
    let mut keys: Vec<String> = m.keys().cloned().collect();
    keys.sort();
    while keys.len() > n { m.remove(&keys.remove(0)); }
}

fn fmt(s: u64) -> String { let (h, m) = (s / 3600, s % 3600 / 60); if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") } }

impl Wellbeing {
    /// what's been counted (days, hours, apps' hours), up to now
    pub fn data(&self) -> &Value { &self.data }

    pub fn load() -> Wellbeing {
        let data = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).filter(|v| v.is_object()).unwrap_or_else(|| json!({ "v": 2, "days": {}, "hours": {}, "appHours": {} }));
        Wellbeing { data, loaded: true, warned: Vec::new(), dirty: false }
    }

    /// 10 s more for the app in front (its app id), unless idle; `name` for what's said about limits
    pub fn tick(&mut self, app: &str, idle: bool, name: &dyn Fn(&str) -> String) {
        if !self.loaded || idle || app.is_empty() { return; }
        let settings: Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if settings["wellbeing"]["track"].as_bool() == Some(false) { return; }
        let (today, h) = today_hour();
        let d = &mut self.data;
        for k in ["days", "hours", "appHours"] { if !d[k].is_object() { d[k] = json!({}); } }
        let day = d["days"][&today][app].as_u64().unwrap_or(0) + 10;
        if !d["days"][&today].is_object() { d["days"][&today] = json!({}); }
        d["days"][&today][app] = day.into();
        if let Some(m) = d["days"].as_object_mut() { keep_last(m, 42); }
        if !d["hours"][&today].is_array() { d["hours"][&today] = json!(vec![0; 24]); }
        let v = d["hours"][&today][h].as_u64().unwrap_or(0) + 10;
        d["hours"][&today][h] = v.into();
        if let Some(m) = d["hours"].as_object_mut() { keep_last(m, 42); }
        if !d["appHours"][&today].is_object() { d["appHours"][&today] = json!({}); }
        if !d["appHours"][&today][app].is_array() { d["appHours"][&today][app] = json!(vec![0; 24]); }
        let v = d["appHours"][&today][app][h].as_u64().unwrap_or(0) + 10;
        d["appHours"][&today][app][h] = v.into();
        if let Some(m) = d["appHours"].as_object_mut() { keep_last(m, 14); }
        self.dirty = true;
        // a limit reached, the day's goal reached: once each
        let limit = settings["wellbeing"]["limits"][app.replace('.', "_")].as_u64().unwrap_or(0);
        let k1 = format!("{today}{app}");
        if limit > 0 && day >= limit * 60 && !self.warned.contains(&k1) {
            self.warned.push(k1);
            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "Time limit reached", &format!("You've used {} for {} today", name(app), fmt(limit * 60))]).spawn();
        }
        let goal = settings["wellbeing"]["goal"].as_u64().unwrap_or(0);
        let total: u64 = self.data["days"][&today].as_object().map(|o| o.values().filter_map(|x| x.as_u64()).sum()).unwrap_or(0);
        let k2 = format!("{today} goal");
        if goal > 0 && total >= goal * 60 && !self.warned.contains(&k2) {
            self.warned.push(k2);
            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Daily screen time reached", &format!("You've been at the screen for {} today. Time for a break?", fmt(goal * 60))]).spawn();
        }
    }

    /// written (atomically) when something was counted since the last time
    pub fn save(&mut self) {
        if !self.dirty { return; }
        self.dirty = false;
        let mut out = self.data.clone();
        out["v"] = 2.into();
        let f = file();
        // (which apps you used and when: readable by you alone, in a folder only you can open)
        if let Some(dir) = std::path::Path::new(&f).parent() { crate::secure::private_dir(dir); }
        crate::secure::write_private(std::path::Path::new(&f), out.to_string().as_bytes());
    }
}
