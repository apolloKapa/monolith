//! Night light, run as the shell runs it (core/NightLight.qml): wlsunset with the warmth and the
//! schedule from the settings (nightlight.*: always, the sun's times, or your own); on Hyprland with
//! hyprsunset, hyprsunset, on while the schedule says it's evening. Started again when a setting
//! changes; a wlsunset or hyprsunset started some other way is stopped first.

use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct NightLight { child: Option<Child>, key: String, hypr_warm: bool, started: bool, tries: u32, tried_at: Option<std::time::Instant>, failed: bool }

impl Drop for NightLight {
    fn drop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}

fn mins(t: &str) -> i64 { let mut p = t.split(':'); match (p.next().and_then(|h| h.parse::<i64>().ok()), p.next().and_then(|m| m.parse::<i64>().ok())) { (Some(h), Some(m)) => h * 60 + m, _ => -1 } }
fn between(now: i64, a: i64, b: i64) -> bool { if a < 0 || b < 0 { return true; } if a <= b { now >= a && now < b } else { now >= a || now < b } }

impl NightLight {
    pub fn enabled() -> bool {
        let v: serde_json::Value = (*crate::settings::current()).clone();
        v["nightlight"]["enabled"].as_bool() == Some(true)
    }

    /// on or off, as the settings now say
    pub fn toggle() { crate::settings::write("nightlight.enabled", (!Self::enabled()).into()); }

    /// looked at every second (cheap: the settings and the time); `weather` gives the sun's times
    pub fn tick(&mut self, weather: Option<&crate::desk::Weather>) {
        let v: serde_json::Value = (*crate::settings::current()).clone();
        let n = &v["nightlight"];
        let on = n["enabled"].as_bool() == Some(true);
        // (taken over the first time it's on: a night light run some other way while Monolith's is
        // off is left alone (it was stopped at every start, #42))
        if !self.started && on {
            self.started = true;
            let _ = Command::new("pkill").args(["-x", "wlsunset"]).status();
            let _ = Command::new("pkill").args(["-x", "hyprsunset"]).status();
        }
        // (the helper ended (it couldn't start, or it stopped): started again, after a pause that
        // grows, five times at most till a setting changes. It stayed off with the switch on (#43))
        let ended = match &mut self.child { Some(c) => !matches!(c.try_wait(), Ok(None)), None => self.failed };
        if ended {
            self.child = None;
            self.failed = true;
            if self.tries < 5 && self.tried_at.is_none_or(|t| t.elapsed().as_secs() >= 5u64 << self.tries) {
                self.tries += 1;
                self.tried_at = Some(std::time::Instant::now());
                self.key.clear();
            }
        }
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
            if !self.key.is_empty() { self.tries = 0; self.tried_at = None; }
            self.failed = false;
            if warm && self.hypr_warm && self.child.is_some() { let _ = Command::new("hyprctl").args(["hyprsunset", "temperature", &temp.to_string()]).status(); }
            else { self.stop(); if warm { self.child = Command::new("hyprsunset").args(["-t", &temp.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); self.failed = self.child.is_none(); } }
            self.hypr_warm = warm;
            self.key = key;
            return;
        }
        let mut args = vec!["-t".to_string(), temp.to_string(), "-T".into(), temp.max(6499).saturating_add(1).max(6500).to_string()];
        match (schedule.as_str(), loc["latitude"].as_f64(), loc["longitude"].as_f64()) {
            ("sun", Some(la), Some(lo)) => { args.extend(["-l".into(), la.to_string(), "-L".into(), lo.to_string()]); }
            _ => {
                // (Sunset to sunrise with no place known: evening to morning, as on Hyprland. It
                // was on all day, the same as Always (#44))
                let (set, rise) = if schedule == "custom" { (from.clone(), to.clone()) } else if schedule == "sun" { ("20:00".into(), "07:00".into()) } else { ("00:00".into(), "23:59".into()) };
                args.extend(["-s".into(), set, "-S".into(), rise, "-d".into(), "60".into()]);
            }
        }
        let key = format!("w{on}{}", args.join(" "));
        if key == self.key { return; }
        // (a setting changed (not a retry): five tries again)
        if !self.key.is_empty() { self.tries = 0; self.tried_at = None; }
        self.key = key;
        self.stop();
        self.failed = false;
        if on { self.child = Command::new("wlsunset").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); self.failed = self.child.is_none(); }
    }

    fn stop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}
