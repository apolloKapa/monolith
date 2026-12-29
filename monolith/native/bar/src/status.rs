//! What the taskbar and the clock show besides the stats: the network (nmcli), the volume
//! (wpctl), every few seconds; the weather (Open-Meteo, for the place in your Monolith settings, as
//! the shell asks it), every few minutes (weather.interval).

use std::process::Command;
use std::time::Duration;

use calloop::channel::Sender;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status { pub net: String, pub link: Link, pub volume: Option<(f32, bool)>, pub weather: Option<crate::desk::Weather> }

/// the Wi-Fi network's name and how strong it is (%), and what comes in and goes out a second
/// (bytes; only read while the bar shows it: Bar → Network → Speeds)
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Link { pub ssid: String, pub strength: u32, pub speed: Option<(u32, u32)> }

/// the strength to show: the last one while it only wavers (its icon went to and fro between two)
fn steady(last: u32, now: u32) -> u32 { if last != 0 && now.abs_diff(last) < 6 { last } else { now } }

/// what the network that goes out has counted (received, sent), and which it is
fn counted() -> Option<(String, u64, u64)> {
    let r = std::fs::read_to_string("/proc/net/route").ok()?;
    let dev = r.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|f| f.get(1) == Some(&"00000000"))?.first()?.to_string();
    let n = |k: &str| std::fs::read_to_string(format!("/sys/class/net/{dev}/statistics/{k}")).ok()?.trim().parse::<u64>().ok();
    let (a, b) = (n("rx_bytes")?, n("tx_bytes")?);
    Some((dev, a, b))
}

/// NetworkManager asked over D-Bus, as nmcli would have said it: an ethernet or Wi-Fi device
/// "connected" (activated, and not by something other than NetworkManager). Running nmcli every
/// 3 s cost more than the whole shell's drawing; this is a few questions on the system bus
struct Nm { kinds: std::collections::HashMap<String, u32>, wifi: Option<(String, u32)> }

const NM: &str = "org.freedesktop.NetworkManager";

impl Nm {
    fn new() -> Option<Nm> { crate::bus::system().map(|_| Nm { kinds: Default::default(), wifi: None }) }
    fn net(&mut self) -> Option<String> {
        use zbus::zvariant::OwnedObjectPath;
        let conn = crate::bus::system()?;
        let proxy = |path: &str, iface: &'static str| crate::bus::proxy(&conn, NM, path.to_string(), iface);
        // (not there: not started by asking it something, which the bus can do)
        if !crate::bus::there(&conn, NM)? { return None; }
        let devs: Vec<OwnedObjectPath> = proxy("/org/freedesktop/NetworkManager", NM)?.get_property("Devices").ok()?;
        // (a device's kind never changes, and its path is never used again: asked once)
        self.kinds.retain(|k, _| devs.iter().any(|d| d.as_str() == k));
        let (mut lan, mut wifi) = (false, false);
        self.wifi = None;
        for d in &devs {
            let kind = match self.kinds.get(d.as_str()) { Some(k) => *k, None => { let k: u32 = proxy(d.as_str(), "org.freedesktop.NetworkManager.Device")?.get_property("DeviceType").ok()?; self.kinds.insert(d.to_string(), k); k } };
            // (1 ethernet, 2 Wi-Fi)
            if kind != 1 && kind != 2 { continue; }
            let dev = proxy(d.as_str(), "org.freedesktop.NetworkManager.Device")?;
            if dev.get_property::<u32>("State").ok()? != 100 { continue; }
            // (nmcli's "connected (externally)": its connection made by something else)
            let ac: OwnedObjectPath = dev.get_property("ActiveConnection").ok()?;
            if ac.as_str() != "/" {
                let flags: u32 = proxy(ac.as_str(), "org.freedesktop.NetworkManager.Connection.Active").and_then(|a| a.get_property("StateFlags").ok()).unwrap_or(0);
                if flags & 0x80 != 0 { continue; }
            }
            if kind == 1 { lan = true; } else {
                wifi = true;
                let ap = proxy(d.as_str(), "org.freedesktop.NetworkManager.Device.Wireless").and_then(|w| w.get_property::<OwnedObjectPath>("ActiveAccessPoint").ok()).filter(|p| p.as_str() != "/");
                if let Some(a) = ap.and_then(|p| proxy(p.as_str(), "org.freedesktop.NetworkManager.AccessPoint")) {
                    let ssid: Vec<u8> = a.get_property("Ssid").unwrap_or_default();
                    self.wifi = Some((String::from_utf8_lossy(&ssid).into_owned(), a.get_property::<u8>("Strength").unwrap_or(0) as u32));
                }
            }
        }
        Some(if lan { "lan" } else if wifi { "wifi" } else { "signal_disconnected" }.into())
    }
}

fn net_nmcli() -> String {
    // (OpenBSD: no NetworkManager; ifconfig says which card is up)
    if cfg!(any(target_os = "openbsd", target_os = "freebsd")) {
        let o = Command::new("ifconfig").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let (devs, ..) = crate::netpage::ifconfig_read(&o);
        let on = |k: &str| devs.iter().any(|d| d.kind == k && d.state == "connected");
        return if on("ethernet") { "lan" } else if on("wifi") { "wifi" } else { "signal_disconnected" }.into();
    }
    if !crate::launcher::on_path("nmcli") { return "signal_disconnected".into(); }
    let out = crate::reap::plain_words(Command::new("nmcli").args(["-t", "-f", "TYPE,STATE", "device"])).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if out.lines().any(|l| l == "ethernet:connected") { "lan".into() } else if out.lines().any(|l| l == "wifi:connected") { "wifi".into() } else { "signal_disconnected".into() }
}

fn volume() -> Option<(f32, bool)> {
    if crate::audio::backend() != crate::audio::Backend::Wp { return crate::audio::get(false); }
    let o = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    Some((s.split_whitespace().nth(1)?.parse().ok()?, s.contains("MUTED")))
}

fn settings(name: &str) -> serde_json::Value {
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::read_to_string(format!("{home}/.config/monolith/{name}")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// the temperature unit picked (General → Temperature units): imperial is °F and mph
/// (from the settings the shell keeps, read again only when the file changed: it was read and
/// parsed whole once a second to see whether this one word had changed (#43))
fn imperial() -> bool { crate::settings::raw()["weather"]["unit"].as_str() == Some("imperial") }

fn weather() -> Option<crate::desk::Weather> {
    if crate::net::off() { return None; }
    let next = settings("next.json");
    // (asked in the unit picked: every number shown, the forecast's too, then is in it)
    let units = if next["weather"]["unit"].as_str() == Some("imperial") { "&temperature_unit=fahrenheit&wind_speed_unit=mph&precipitation_unit=inch" } else { "" };
    let loc = if next["weather"]["location"].is_object() { next["weather"]["location"].clone() } else { settings("settings.json")["general"]["location"].clone() };
    // (to about a kilometre: all a forecast needs, and not where exactly you live)
    let (lat, lon) = ((loc["latitude"].as_f64()? * 100.0).round() / 100.0, (loc["longitude"].as_f64()? * 100.0).round() / 100.0);
    let tz = loc["timezone"].as_str().unwrap_or("auto").to_string();
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&timezone={}&current=temperature_2m,apparent_temperature,weather_code,is_day,relative_humidity_2m,wind_speed_10m,uv_index&hourly=temperature_2m,weather_code,precipitation_probability&forecast_hours=24&daily=temperature_2m_max,temperature_2m_min,weather_code&forecast_days=6{units}", tz.replace('/', "%2F"));
    let o = crate::net::curl().args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "15", &url]).output().ok()?;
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
        feels: v["current"]["apparent_temperature"].as_f64().unwrap_or(0.0) as f32, city: loc["city"].as_str().unwrap_or("").to_string(), hours, rain, days,
        humid: v["current"]["relative_humidity_2m"].as_f64().map(|x| x.round() as u32), wind: v["current"]["wind_speed_10m"].as_f64().map(|x| x as f32), uv: v["current"]["uv_index"].as_f64().map(|x| x as f32) })
}

/// how long until the weather is asked for again: `every` after an answer; after none, soon (5 s,
/// then twice as long each time, a minute at most, never longer than `every`). At start-up the
/// network often isn't there yet: the first try failed and the next came `every` later, so the
/// weather was missing for minutes after a boot
fn weather_wait(failed: u32, every: Duration) -> Duration {
    if failed == 0 { return every; }
    Duration::from_secs((5u64 << (failed - 1).min(4)).min(60)).min(every)
}

pub fn watch(tx: Sender<Status>) {
    // (the weather on a thread of its own: its answer can take 15 s when the network is slow or
    // not there yet, and the network and the volume waited behind it: after a boot they came late)
    let (wtx, wrx) = std::sync::mpsc::channel::<Option<crate::desk::Weather>>();
    std::thread::spawn(move || {
        let mut failed = 0u32;
        loop {
            // (Settings' default, 20 minutes, and a number as Settings writes it (20.0 too): it
            // fetched every 5 minutes with none set, or one written as 20.0 (#130))
            let every = Duration::from_secs(60 * settings("next.json")["weather"]["interval"].as_f64().map_or(20, |m| m.round().max(1.0) as u64).clamp(1, 60));
            let unit = imperial();
            let place = || crate::settings::raw()["weather"]["location"].to_string();
            let here = place();
            let off = crate::net::off();
            match weather() {
                Some(w) => { failed = 0; if wtx.send(Some(w)).is_err() { return; } }
                // (Internet lookups off: the last weather taken away, it would only grow old (#70))
                None if off => { failed = 0; if wtx.send(None).is_err() { return; } }
                None => failed += 1,
            }
            // (waiting for the next look; the unit changed meanwhile: asked again at once, so °F
            // shows the moment it's picked instead of minutes later)
            // (slept meanwhile: asked again on waking, not last night's weather for the rest of the wait)
            let napped = crate::stats::slept();
            let until = std::time::Instant::now() + weather_wait(failed, every);
            while std::time::Instant::now() < until && crate::stats::slept() < napped + Duration::from_secs(300) {
                std::thread::sleep(Duration::from_secs(1));
                // (and a new place: its weather at once, not when the next look was due (#126))
                if imperial() != unit || place() != here || crate::net::off() != off { failed = 0; break; }
            }
        }
    });
    std::thread::spawn(move || {
        let mut st = Status::default();
        let mut first = true;
        let sound = crate::pulse::listen();
        let mut vol_at = std::time::Instant::now();
        let mut nm = Nm::new();
        let mut nm_tries = 0u32;
        let mut was: Option<(std::time::Instant, (String, u64, u64))> = None;
        loop {
            // (the volume read again only when the sound server said something changed, or now and
            // then without that word, as it was every 3 s)
            let mut heard = false;
            while let Ok(l) = sound.try_recv() { heard |= l.contains(" sink ") || l.contains(" server "); }
            let vol = if first || heard || !crate::pulse::running() || vol_at.elapsed() >= Duration::from_secs(30) { vol_at = std::time::Instant::now(); volume() } else { st.volume };
            let net = match nm.as_mut().and_then(|n| n.net()) { Some(n) => n, None => { if nm_tries < 3 { nm_tries += 1; nm = Nm::new(); } net_nmcli() } };
            let (ssid, st_now) = nm.as_ref().and_then(|n| n.wifi.clone()).filter(|_| net == "wifi").unwrap_or_default();
            let mut link = Link { strength: steady(if st.link.ssid == ssid { st.link.strength } else { 0 }, st_now), ssid, speed: None };
            if crate::settings::raw()["bar"]["net"]["speed"].as_bool() == Some(true) {
                let c = counted();
                if let (Some((t, a)), Some(b)) = (&was, &c) { if a.0 == b.0 { let dt = t.elapsed().as_secs_f32().max(0.1); link.speed = Some((((b.1.saturating_sub(a.1)) as f32 / dt) as u32, ((b.2.saturating_sub(a.2)) as f32 / dt) as u32)); } }
                was = c.map(|c| (std::time::Instant::now(), c));
            } else { was = None; }
            let mut now = Status { net, link, volume: vol, weather: st.weather.clone() };
            // (the weather that came meanwhile: the newest)
            while let Ok(w) = wrx.try_recv() { now.weather = w; }
            if now != st || first { first = false; st = now; if tx.send(st.clone()).is_err() { return; } }
            // (3 s, or as soon as the weather comes)
            if let Ok(w) = wrx.recv_timeout(Duration::from_secs(3)) {
                if st.weather == w { continue; }
                st.weather = w;
                if tx.send(st.clone()).is_err() { return; }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signal_doesnt_waver() {
        assert_eq!((steady(0, 51), steady(51, 49), steady(51, 44), steady(51, 80)), (51, 51, 44, 80));
    }

    /// no weather yet (no network at start-up): asked again in seconds, not a whole interval later
    #[test]
    fn weather_is_asked_again_soon_after_a_miss() {
        let every = Duration::from_secs(300);
        assert_eq!(weather_wait(0, every), every);
        assert_eq!(weather_wait(1, every), Duration::from_secs(5));
        assert_eq!(weather_wait(2, every), Duration::from_secs(10));
        assert_eq!(weather_wait(4, every), Duration::from_secs(40));
        assert_eq!(weather_wait(5, every), Duration::from_secs(60));
        assert_eq!(weather_wait(40, every), Duration::from_secs(60));
        // (never longer than the interval itself)
        assert_eq!(weather_wait(9, Duration::from_secs(30)), Duration::from_secs(30));
    }
}
