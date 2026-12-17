//! Screen time, counted as the shell counts it (core/Wellbeing.qml): every 10 s the app in front gets
//! 10 s (not while idle for 2 minutes, not when Settings → Wellbeing has it off), by day, by hour
//! and by app and hour; kept in ~/.local/state/monolith/next-wellbeing.json (written each minute,
//! 6 weeks of days, 2 of app hours). A limit an app reached, the day's goal reached: said once a
//! day, kept in the file too ("said").

use serde_json::{json, Map, Value};

pub struct Wellbeing { data: Value, loaded: bool, dirty: bool }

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

/// Whether the limit of `limit` minutes on `what` (an app's "app <id>", or "goal") is to be said now,
/// `secs` counted `today`: it's reached, and neither it nor a higher one was said today. What was
/// said is kept in the history's file: a shell started again said it all once more (#798)
fn say_now(data: &mut Value, today: &str, what: &str, limit: u64, secs: u64) -> bool {
    if limit == 0 || secs < limit * 60 { return false; }
    if data["said"]["day"].as_str() != Some(today) { data["said"] = json!({ "day": today }); }
    if data["said"][what].as_u64().is_some_and(|l| l >= limit) { return false; }
    data["said"][what] = limit.into();
    true
}

impl Wellbeing {
    /// what's been counted (days, hours, apps' hours), up to now
    pub fn data(&self) -> &Value { &self.data }

    /// Your history read in. None yet: a new one. One that couldn't be read just now (busy disk,
    /// a permission): not loaded, so nothing's counted or written over it, and it's read again at
    /// the next tick. One that's there but isn't history (cut short, broken): kept beside it as
    /// next-wellbeing.json.broken-<time>, and a new one started (#76: each of these started empty,
    /// and the next save replaced your history)
    pub fn load() -> Wellbeing {
        let fresh = || json!({ "v": 2, "days": {}, "hours": {}, "appHours": {} });
        let f = file();
        let (data, loaded) = match std::fs::read_to_string(&f) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (fresh(), true),
            Err(_) => (fresh(), false),
            Ok(s) => match serde_json::from_str::<Value>(&s) {
                Ok(v) if v.is_object() => (v, true),
                _ => {
                    let aside = format!("{f}.broken-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
                    // (kept: if it can't be moved aside, nothing is written over it either)
                    (fresh(), std::fs::rename(&f, &aside).is_ok())
                }
            },
        };
        Wellbeing { data, loaded, dirty: false }
    }

    /// 10 s more for the app in front (its app id), unless idle; `name` for what's said about limits
    pub fn tick(&mut self, app: &str, idle: bool, name: &dyn Fn(&str) -> String) {
        // (not read yet: tried again, the time not counted till it is)
        if !self.loaded { *self = Wellbeing::load(); }
        if !self.loaded || idle || app.is_empty() { return; }
        let settings: Value = (*crate::settings::current()).clone();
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
        let mut said = false;
        let limit = crate::settings::whole(&settings["wellbeing"]["limits"][app.replace('.', "_")]).unwrap_or(0);
        if say_now(&mut self.data, &today, &format!("app {app}"), limit, day) {
            said = true;
            crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "Time limit reached", &format!("You've used {} for {} today", name(app), fmt(limit * 60))]).spawn());
        }
        let goal = crate::settings::whole(&settings["wellbeing"]["goal"]).unwrap_or(0);
        let total: u64 = self.data["days"][&today].as_object().map(|o| o.values().filter_map(|x| x.as_u64()).sum()).unwrap_or(0);
        if say_now(&mut self.data, &today, "goal", goal, total) {
            said = true;
            crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Daily screen time reached", &format!("You've been at the screen for {} today. Time for a break?", fmt(goal * 60))]).spawn());
        }
        // (kept at once: the minute till the next save may not come)
        if said { self.save(); }
    }

    /// written (atomically) when something was counted since the last time
    pub fn save(&mut self) {
        if !self.dirty || !self.loaded { return; }
        let mut out = self.data.clone();
        out["v"] = 2.into();
        let f = file();
        // (which apps you used and when: readable by you alone, in a folder only you can open)
        if let Some(dir) = std::path::Path::new(&f).parent() { crate::secure::private_dir(dir); }
        // (still to save till it has been: a failed write tried again at the next save (#77))
        if crate::secure::write_private(std::path::Path::new(&f), out.to_string().as_bytes()) { self.dirty = false; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_said_once_a_day_across_restarts() {
        // (a history from before: no "said" in it)
        let mut d = json!({ "v": 2, "days": { "2026-12-17": { "game": 3600 } } });
        assert!(!say_now(&mut d, "2026-12-17", "app game", 0, 3600));
        assert!(!say_now(&mut d, "2026-12-17", "app game", 61, 3600));
        assert!(say_now(&mut d, "2026-12-17", "app game", 60, 3600));
        assert!(say_now(&mut d, "2026-12-17", "goal", 60, 3600));
        // (the shell started again: what's in the file is all it knows (#798))
        let mut d: Value = serde_json::from_str(&d.to_string()).unwrap();
        assert!(!say_now(&mut d, "2026-12-17", "app game", 60, 3610));
        assert!(!say_now(&mut d, "2026-12-17", "goal", 60, 3610));
        // (a longer limit set: said when that one's reached; a shorter one was passed already)
        assert!(!say_now(&mut d, "2026-12-17", "goal", 120, 7190));
        assert!(say_now(&mut d, "2026-12-17", "goal", 120, 7200));
        assert!(!say_now(&mut d, "2026-12-17", "goal", 30, 7210));
        // (the next day: from the start; the time counted is as it was)
        assert!(say_now(&mut d, "2026-12-18", "app game", 60, 3600));
        assert_eq!(d["days"]["2026-12-17"]["game"], 3600);
    }
}
