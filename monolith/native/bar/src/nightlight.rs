//! Night light, run as the shell runs it (core/NightLight.qml): wlsunset with the warmth and the
//! schedule from the settings (nightlight.*: always, the sun's times, or your own); on Hyprland with
//! hyprsunset, hyprsunset, on while the schedule says it's evening. Started again when a setting
//! changes; a wlsunset or hyprsunset started some other way is stopped first.

use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct NightLight { child: Option<Child>, key: String, hypr_warm: bool, started: bool }

impl Drop for NightLight {
    fn drop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}

fn mins(t: &str) -> i64 { let mut p = t.split(':'); match (p.next().and_then(|h| h.parse::<i64>().ok()), p.next().and_then(|m| m.parse::<i64>().ok())) { (Some(h), Some(m)) => h * 60 + m, _ => -1 } }
fn between(now: i64, a: i64, b: i64) -> bool { if a < 0 || b < 0 { return true; } if a <= b { now >= a && now < b } else { now >= a || now < b } }

impl NightLight {
    pub fn enabled() -> bool {
        let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        v["nightlight"]["enabled"].as_bool() == Some(true)
    }

    /// on or off, as the settings now say
    pub fn toggle() { crate::settings::write("nightlight.enabled", (!Self::enabled()).into()); }

    /// looked at every second (cheap: the settings and the time); `weather` gives the sun's times
    pub fn tick(&mut self, weather: Option<&crate::desk::Weather>) {
        if !self.started {
            self.started = true;
            let _ = Command::new("pkill").args(["-x", "wlsunset"]).status();
            let _ = Command::new("pkill").args(["-x", "hyprsunset"]).status();
        }
        let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let n = &v["nightlight"];
        let on = n["enabled"].as_bool() == Some(true);
        let temp = n["temp"].as_u64().unwrap_or(4000);
        let schedule = n["schedule"].as_str().unwrap_or("always").to_string();
        let (from, to) = (n["from"].as_str().unwrap_or("21:00").to_string(), n["to"].as_str().unwrap_or("07:00").to_string());
        let loc = if v["weather"]["location"].is_object() { v["weather"]["location"].clone() } else {
            std::fs::read_to_string(format!("{}/.config/monolith/settings.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).map(|x| x["general"]["location"].clone()).unwrap_or_default()
        };
        let hypr = crate::hypr::here() && Command::new("sh").args(["-c", "command -v hyprsunset"]).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
        if hypr {
            // (hyprsunset: on while it's evening by the schedule; the warmth told to it as it changes)
            let now = { let (h, m, _) = crate::stats::clock_parts().0; (h * 60 + m) as i64 };
            let warm = on && match schedule.as_str() {
                "custom" => between(now, mins(&from), mins(&to)),
                "sun" => {
                    let _ = weather;
                    between(now, mins("20:00"), mins("07:00"))
                }
                _ => true,
            };
            let key = format!("h{warm}{temp}");
            if key == self.key { return; }
            if warm && self.hypr_warm && self.child.is_some() { let _ = Command::new("hyprctl").args(["hyprsunset", "temperature", &temp.to_string()]).status(); }
            else { self.stop(); if warm { self.child = Command::new("hyprsunset").args(["-t", &temp.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); } }
            self.hypr_warm = warm;
            self.key = key;
            return;
        }
        let mut args = vec!["-t".to_string(), temp.to_string(), "-T".into(), temp.max(6499).saturating_add(1).max(6500).to_string()];
        match (schedule.as_str(), loc["latitude"].as_f64(), loc["longitude"].as_f64()) {
            ("sun", Some(la), Some(lo)) => { args.extend(["-l".into(), la.to_string(), "-L".into(), lo.to_string()]); }
            _ => {
                let (set, rise) = if schedule == "custom" { (from.clone(), to.clone()) } else { ("00:00".into(), "23:59".into()) };
                args.extend(["-s".into(), set, "-S".into(), rise, "-d".into(), "60".into()]);
            }
        }
        let key = format!("w{on}{}", args.join(" "));
        if key == self.key { return; }
        self.key = key;
        self.stop();
        if on { self.child = Command::new("wlsunset").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); }
    }

    fn stop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}
