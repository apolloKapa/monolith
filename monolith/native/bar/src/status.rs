//! What the taskbar and the clock show besides the stats: the network (nmcli), the volume
//! (wpctl), every few seconds; the weather (Open-Meteo, for the place in your Monolith settings, as
//! the shell asks it), every few minutes (weather.interval).

use std::process::Command;
use std::time::{Duration, Instant};

use calloop::channel::Sender;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status { pub net: String, pub volume: Option<(f32, bool)>, pub weather: Option<crate::desk::Weather> }

fn net() -> String {
    let out = Command::new("nmcli").args(["-t", "-f", "TYPE,STATE", "device"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if out.lines().any(|l| l == "ethernet:connected") { "lan".into() } else if out.lines().any(|l| l == "wifi:connected") { "wifi".into() } else { "signal_disconnected".into() }
}

fn volume() -> Option<(f32, bool)> {
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some((s.split_whitespace().nth(1)?.parse().ok()?, s.contains("MUTED")))
}

fn settings(name: &str) -> serde_json::Value {
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::read_to_string(format!("{home}/.config/monolith/{name}")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn weather() -> Option<crate::desk::Weather> {
    let next = settings("next.json");
    let loc = if next["weather"]["location"].is_object() { next["weather"]["location"].clone() } else { settings("settings.json")["general"]["location"].clone() };
    // (to about a kilometre: all a forecast needs, and not where exactly you live)
    let (lat, lon) = ((loc["latitude"].as_f64()? * 100.0).round() / 100.0, (loc["longitude"].as_f64()? * 100.0).round() / 100.0);
    let tz = loc["timezone"].as_str().unwrap_or("auto").to_string();
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&timezone={}&current=temperature_2m,apparent_temperature,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&forecast_hours=24&daily=temperature_2m_max,temperature_2m_min,weather_code&forecast_days=6", tz.replace('/', "%2F"));
    let o = Command::new("curl").args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "15", &url]).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).ok()?;
    let h = &v["hourly"];
    let hours = h["time"].as_array().into_iter().flatten().enumerate().filter_map(|(i, t)| {
        Some((t.as_str()?.get(11..16)?.to_string(), h["temperature_2m"][i].as_f64()? as f32, h["weather_code"][i].as_u64().unwrap_or(0) as u32))
    }).collect();
    let rain = h["precipitation_probability"].as_array().into_iter().flatten().map(|x| x.as_u64().unwrap_or(0) as u32).collect();
    let d = &v["daily"];
    let days = d["time"].as_array().into_iter().flatten().enumerate().filter_map(|(i, t)| {
        Some((t.as_str()?.to_string(), d["temperature_2m_max"][i].as_f64()? as f32, d["temperature_2m_min"][i].as_f64()? as f32, d["weather_code"][i].as_u64().unwrap_or(0) as u32))
    }).collect();
    Some(crate::desk::Weather { temp: v["current"]["temperature_2m"].as_f64()? as f32, code: v["current"]["weather_code"].as_u64().unwrap_or(0) as u32, day: v["current"]["is_day"].as_u64() == Some(1),
        feels: v["current"]["apparent_temperature"].as_f64().unwrap_or(0.0) as f32, city: loc["city"].as_str().unwrap_or("").to_string(), hours, rain, days })
}

pub fn watch(tx: Sender<Status>) {
    std::thread::spawn(move || {
        let mut st = Status::default();
        let mut last_weather: Option<Instant> = None;
        loop {
            let mut now = Status { net: net(), volume: volume(), weather: st.weather.clone() };
            let every = Duration::from_secs(60 * settings("next.json")["weather"]["interval"].as_u64().unwrap_or(5).clamp(1, 60));
            if last_weather.is_none_or(|t| t.elapsed() >= every) {
                if let Some(w) = weather() { now.weather = Some(w); }
                last_weather = Some(Instant::now());
            }
            if now != st { st = now; if tx.send(st.clone()).is_err() { return; } }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}
