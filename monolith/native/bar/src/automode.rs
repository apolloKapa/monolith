//! Automatic dark/light mode: cached online sunrise/sunset with an offline solar calculation
//! and a fixed-clock fallback. Network work never runs on the Wayland event loop.

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct AutoMode {
    enabled: bool,
    last_day: String,
    last_mode: String,
    checked_location: String,
    network_attempt: Option<Instant>,
}

fn state_file() -> PathBuf {
    let base = std::env::var("XDG_STATE_HOME")
        .ok()
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    PathBuf::from(base).join("monolith/solar-day.json")
}

fn location(v: &Value) -> Option<(f64, f64, String)> {
    let loc = if v["weather"]["location"].is_object() {
        v["weather"]["location"].clone()
    } else {
        let p = format!("{}/.config/monolith/settings.json", std::env::var("HOME").unwrap_or_default());
        fs::read_to_string(p).ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|x| {
                let v = &x["general"]["location"];
                if v.is_object() { v.clone() } else { x["weather"]["location"].clone() }
            })
            .unwrap_or_default()
    };
    let lat = loc["latitude"].as_f64()?;
    let lon = loc["longitude"].as_f64()?;
    if !lat.is_finite() || !lon.is_finite() || lat < -90.0 || lat > 90.0 || lon < -180.0 || lon > 180.0 {
        return None;
    }
    Some((lat, lon, loc["timezone"].as_str().unwrap_or("auto").to_string()))
}

fn day_key() -> String {
    let mut tm = crate::wellpage::local_day(0);
    unsafe { libc::strftime };
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

fn local_minutes() -> i64 {
    let (h, m, _) = crate::stats::clock_parts().0;
    h as i64 * 60 + m as i64
}

fn fixed_offline(now: i64) -> &'static str {
    if now >= 7 * 60 && now < 19 * 60 { "light" } else { "dark" }
}

fn cached_times(day: &str) -> Option<(i64, i64)> {
    let v: Value = serde_json::from_slice(&fs::read(&state_file()).ok()?).ok()?;
    if v["day"].as_str() != Some(day) { return None; }
    let rise = v["sunrise"].as_i64()?;
    let set = v["sunset"].as_i64()?;
    if !(0..1440).contains(&rise) || !(0..1440).contains(&set) { return None; }
    Some((rise, set))
}

fn solar_times(lat: f64, lon: f64, day: &str) -> Option<(i64, i64)> {
    let mut tm = crate::wellpage::local_day(0);
    let noon = unsafe { libc::mktime(&mut tm) } as i64;
    match crate::nightlight::sun(lat, lon, noon, tm.tm_gmtoff as i64) {
        Ok((rise, set)) => Some((rise, set)),
        Err(_) => None,
    }
}

fn mode_from_sun(now: i64, rise: i64, set: i64) -> &'static str {
    if now >= rise && now < set { "light" } else { "dark" }
}

fn cache_solar(day: &str, times: Option<(i64, i64)>) {
    if let Some((rise, set)) = times {
        let file = state_file();
        if let Some(parent) = file.parent() { let _ = fs::create_dir_all(parent); }
        let text = serde_json::to_vec_pretty(&json!({ "day": day, "sunrise": rise, "sunset": set })).unwrap_or_default();
        let _ = crate::secure::write_private(&file, &text);
    }
}

fn fetch_solar(day: &str, lat: f64, lon: f64) {
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&daily=sunrise,sunset&timezone=auto&forecast_days=1");
    let day = day.to_string();
    std::thread::spawn(move || {
        let out = std::process::Command::new("curl")
            .args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "8", &url])
            .output();
        let Some(out) = out.ok().filter(|o| o.status.success()) else { return };
        let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else { return };
        let Some(rise) = v["daily"]["sunrise"][0].as_str() else { return };
        let Some(set) = v["daily"]["sunset"][0].as_str() else { return };
        let parse = |text: &str| text.get(11..16).and_then(|t| {
            let mut p = t.split(':');
            Some(p.next()?.parse::<i64>().ok()? * 60 + p.next()?.parse::<i64>().ok()?)
        });
        let (Some(rise), Some(set)) = (parse(rise), parse(set)) else { return };
        cache_solar(&day, Some((rise, set)));
    });
}

impl AutoMode {
    pub fn tick(&mut self) {
        let v: Value = (*crate::settings::current()).clone();
        let enabled = v["theme"]["autoMode"].as_bool() == Some(true);
        if enabled != self.enabled {
            self.enabled = enabled;
            self.last_day.clear();
            self.checked_location.clear();
        }
        if !enabled { return; }

        let day = day_key();
        let loc = location(&v);
            let loc_key = loc.as_ref().map_or_else(String::new, |(lat, lon, _)| format!("{lat:.4},{lon:.4}"));

        if loc_key != self.checked_location {
            self.checked_location = loc_key.clone();
            self.last_day.clear();
            self.network_attempt = None;
        }

        let now = local_minutes();
        let desired = if let Some((rise, set)) = cached_times(&day) {
            mode_from_sun(now, rise, set)
        } else if let Some((lat, lon, _)) = loc {
            if let Some((rise, set)) = solar_times(lat, lon, &day) {
                cache_solar(&day, Some((rise, set)));
                mode_from_sun(now, rise, set)
            } else {
                fixed_offline(now)
            }
        } else {
            fixed_offline(now)
        };

        if !day.is_empty() && (day != self.last_day || loc_key != self.checked_location) {
            self.last_day = day.clone();
            if let Some((lat, lon, _)) = location(&v) {
                if self.network_attempt.is_none_or(|t| t.elapsed() >= Duration::from_secs(15)) {
                    self.network_attempt = Some(Instant::now());
                    fetch_solar(&day, lat, lon);
                }
            }
        }

        if desired != self.last_mode {
            self.last_mode = desired.to_string();
            if v["theme"]["mode"].as_str() != Some(desired) {
                let before = v.clone();
                crate::settings::write("theme.mode", Value::String(desired.to_string()));
                for (key, value) in crate::prefs::also("theme.mode", &Value::String(desired.to_string()), &before) {
                    match value {
                        Some(value) => { crate::settings::write(key, value); }
                        None => { crate::settings::unset(key); }
                    }
                }
            }
        }
    }

    pub fn mode_changed(&mut self) {
        self.last_mode.clear();
    }
}
