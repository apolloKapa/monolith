//! Night light, run as the shell runs it (core/NightLight.qml): wlsunset with the warmth and the
//! schedule from the settings (nightlight.*: always, the sun's times, or your own); on Hyprland with
//! hyprsunset, hyprsunset, on while the schedule says it's evening. Started again when a setting
//! changes; a wlsunset or hyprsunset started some other way is stopped first.

use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub struct NightLight { child: Option<Child>, key: String, hypr_warm: bool, started: bool, tries: u32, tried_at: Option<std::time::Instant>, failed: bool, told: bool }

impl Drop for NightLight {
    fn drop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}

pub fn mins(t: &str) -> i64 { let mut p = t.split(':'); match (p.next().and_then(|h| h.parse::<i64>().ok()), p.next().and_then(|m| m.parse::<i64>().ok())) { (Some(h), Some(m)) => h * 60 + m, _ => -1 } }
pub fn between(now: i64, a: i64, b: i64) -> bool { if a < 0 || b < 0 { return true; } if a <= b { now >= a && now < b } else { now >= a || now < b } }

/// your own hours that don't go over midnight
fn same_day(from: &str, to: &str) -> bool { let (a, b) = (mins(from), mins(to)); a >= 0 && b >= 0 && a <= b }

/// the sun's times at a place (degrees) on a day, in minutes of the local day: sunrise and sunset.
/// None: it doesn't set or doesn't rise there that day, `Err(true)` when it stays up. The usual
/// almanac sum, right to a minute or two. `noon`: that day's midday, UTC seconds; `gmt`: seconds
/// east of Greenwich
pub fn sun(lat: f64, lon: f64, noon: i64, gmt: i64) -> Result<(i64, i64), bool> {
    let n = (noon as f64 / 86400.0 - 10957.5).round(); // (days since midday, 1 January 2000)
    let j = n - lon / 360.0;
    let m = (357.5291 + 0.98560028 * j).rem_euclid(360.0).to_radians();
    let c = 1.9148 * m.sin() + 0.02 * (2.0 * m).sin() + 0.0003 * (3.0 * m).sin();
    let l = (m.to_degrees() + c + 180.0 + 102.9372).rem_euclid(360.0).to_radians();
    let transit = j + 0.0053 * m.sin() - 0.0069 * (2.0 * l).sin();
    let dec = (l.sin() * 23.4397f64.to_radians().sin()).asin();
    let la = lat.clamp(-89.9, 89.9).to_radians();
    let h = ((-0.833f64).to_radians().sin() - la.sin() * dec.sin()) / (la.cos() * dec.cos());
    if h < -1.0 { return Err(true); }
    if h > 1.0 { return Err(false); }
    let half = h.acos().to_degrees() / 360.0;
    let mins = |d: f64| { let utc = (d + 10957.5) * 1440.0 + gmt as f64 / 60.0; (utc.round() as i64).rem_euclid(1440) };
    Ok((mins(transit - half), mins(transit + half)))
}

/// the place set for the weather (degrees in it), an older Monolith's file too
fn place(v: &serde_json::Value) -> serde_json::Value {
    if v["weather"]["location"].is_object() { v["weather"]["location"].clone() } else {
        std::fs::read_to_string(format!("{}/.config/monolith/settings.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).map(|x| x["general"]["location"].clone()).unwrap_or_default()
    }
}

/// the sun's times today at the weather's place; none set: None
pub fn sun_today(v: &serde_json::Value) -> Option<Result<(i64, i64), bool>> {
    let loc = place(v);
    let (la, lo) = loc["latitude"].as_f64().zip(loc["longitude"].as_f64())?;
    let mut tm = crate::wellpage::local_day(0);
    let noon = unsafe { libc::mktime(&mut tm) } as i64;
    Some(sun(la, lo, noon, tm.tm_gmtoff as i64))
}

/// evening by the sun now (no place known: 20:00 to 07:00)
fn dark(now: i64, loc: Option<(f64, f64)>) -> bool {
    let Some((la, lo)) = loc else { return between(now, 20 * 60, 7 * 60) };
    let mut tm = crate::wellpage::local_day(0);
    let noon = unsafe { libc::mktime(&mut tm) } as i64;
    match sun(la, lo, noon, tm.tm_gmtoff as i64) { Ok((rise, set)) => between(now, set, rise), Err(up) => !up }
}

/// hyprsunset told a new warmth; whether it took it
fn tell_hypr(temp: u64) -> bool {
    Command::new("hyprctl").args(["hyprsunset", "temperature", &temp.to_string()]).output().is_ok_and(|o| {
        let said = String::from_utf8_lossy(&o.stdout).to_lowercase();
        o.status.success() && !["couldn't", "error", "invalid", "failed"].iter().any(|w| said.contains(w))
    })
}

/// a helper that has run this long since it was last started again is well: what goes wrong
/// later counts from nothing
const WELL: std::time::Duration = std::time::Duration::from_secs(300);

impl NightLight {
    pub fn enabled() -> bool {
        let v: serde_json::Value = (*crate::settings::current()).clone();
        v["nightlight"]["enabled"].as_bool() == Some(true)
    }

    /// on or off, as the settings now say
    pub fn toggle() { crate::settings::write("nightlight.enabled", (!Self::enabled()).into()); }

    /// looked at every second (cheap: the settings and the time)
    pub fn tick(&mut self) {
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
        // (the tries are for one that keeps ending: counted over a whole day, the fifth time in
        // weeks left it off with its switch on (#910))
        if !ended && self.child.is_some() { self.well(std::time::Instant::now()); }
        if ended {
            self.child = None;
            self.failed = true;
            if self.tries < 5 && self.tried_at.is_none_or(|t| t.elapsed().as_secs() >= 5u64 << self.tries) {
                self.tries += 1;
                self.tried_at = Some(std::time::Instant::now());
                self.key.clear();
            } else if self.tries >= 5 && on && !std::mem::replace(&mut self.told, true) {
                crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "weather-clear-night", "Night light stopped", "Its helper keeps ending. Switch Night light off and on to try again"]).spawn());
            }
        }
        let temp = n["temp"].as_u64().unwrap_or(4000);
        let schedule = n["schedule"].as_str().unwrap_or("always").to_string();
        let (from, to) = (n["from"].as_str().unwrap_or("21:00").to_string(), n["to"].as_str().unwrap_or("07:00").to_string());
        let loc = place(&v);
        let hypr = crate::hypr::here() && crate::launcher::on_path("hyprsunset");
        if hypr {
            // (hyprsunset: on while it's evening by the schedule; the warmth told to it as it changes)
            let now = { let (h, m, _) = crate::stats::clock_parts().0; (h * 60 + m) as i64 };
            let warm = on && match schedule.as_str() {
                "custom" => between(now, mins(&from), mins(&to)),
                // (the sun's own times there today; it was 20:00 to 07:00 all year (#908))
                "sun" => dark(now, loc["latitude"].as_f64().zip(loc["longitude"].as_f64())),
                _ => true,
            };
            let key = format!("h{warm}{temp}");
            if key == self.key { return; }
            if !self.key.is_empty() { self.tries = 0; self.tried_at = None; self.told = false; }
            self.failed = false;
            // (it didn't take the new warmth: started again with it. Taken as done, the old one
            // stayed (#909))
            if warm && self.hypr_warm && self.child.is_some() && tell_hypr(temp) {}
            else { self.stop(); if warm { self.child = Command::new("hyprsunset").args(["-t", &temp.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); self.failed = self.child.is_none(); } }
            self.hypr_warm = warm;
            self.key = key;
            return;
        }
        // (your own hours, both on the same side of midnight, 01:00 to 07:00: wlsunset has a night that
        // goes over midnight, and was warm all day. On for those hours here, as Always, and off after)
        let (schedule, on) = if schedule == "custom" && same_day(&from, &to) {
            let (h, m, _) = crate::stats::clock_parts().0;
            ("always".to_string(), on && between((h * 60 + m) as i64, mins(&from), mins(&to)))
        } else { (schedule, on) };
        // (Always: as warm by day. Its day was the one minute before midnight, and the screen went white)
        let day = if ["sun", "custom"].contains(&schedule.as_str()) { temp.max(6499).saturating_add(1) } else { temp.saturating_add(1) };
        let mut args = vec!["-t".to_string(), temp.to_string(), "-T".into(), day.to_string()];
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
        if !self.key.is_empty() { self.tries = 0; self.tried_at = None; self.told = false; }
        self.key = key;
        self.stop();
        self.failed = false;
        if on { self.child = Command::new("wlsunset").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok(); self.failed = self.child.is_none(); }
    }

    /// running: the tries forgotten once it has for a while
    fn well(&mut self, now: std::time::Instant) {
        if self.tried_at.is_some_and(|t| now.saturating_duration_since(t) >= WELL) { self.tries = 0; self.tried_at = None; self.told = false; }
    }
    fn stop(&mut self) { if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_troubles_are_forgotten() {
        let t = std::time::Instant::now();
        let mut n = NightLight::default();
        (n.tries, n.tried_at) = (4, Some(t));
        n.well(t + WELL / 2);
        assert_eq!(n.tries, 4);
        n.well(t + WELL);
        assert!(n.tries == 0 && n.tried_at.is_none());
    }

    #[test]
    fn hours_on_one_side_of_midnight() {
        assert!(same_day("01:00", "07:00") && !same_day("21:00", "07:00") && !same_day("", "07:00"));
        assert!(between(120, mins("01:00"), mins("07:00")) && !between(720, mins("01:00"), mins("07:00")));
    }

    #[test]
    fn the_sun_sets_when_it_does() {
        let near = |a: i64, b: i64| (a - b).abs() <= 4;
        // (London, 21 June and 21 December 2026, almanac times: 04:43 to 21:21 (BST), 08:04 to 15:53)
        let (r, s) = sun(51.5074, -0.1278, 1_782_039_600, 3600).unwrap();
        assert!(near(r, 4 * 60 + 43) && near(s, 21 * 60 + 21), "{r} {s}");
        let (r, s) = sun(51.5074, -0.1278, 1_797_854_400, 0).unwrap();
        assert!(near(r, 8 * 60 + 4) && near(s, 15 * 60 + 53), "{r} {s}");
        // (Sydney, 21 December: 05:41 to 20:05, UTC+11)
        let (r, s) = sun(-33.8688, 151.2093, 1_797_814_800, 39600).unwrap();
        assert!(near(r, 5 * 60 + 41) && near(s, 20 * 60 + 5), "{r} {s}");
        // (Tromsø: up all day in June, down all day in December)
        assert_eq!(sun(69.65, 18.96, 1_782_039_600, 7200), Err(true));
        assert_eq!(sun(69.65, 18.96, 1_797_854_400, 3600), Err(false));
    }
}
