//! The Wi-Fi hotspot (the network menu's Wi-Fi page): this computer's internet shared under a name
//! and a password of its own, with a QR code a phone's camera joins by. NetworkManager does it, as a
//! saved connection named "Monolith hotspot" (it hands out the addresses with dnsmasq); its password
//! is made up once, kept by NetworkManager for root and you, and given to it over D-Bus, never on a
//! command line. Its name and band: Settings → Devices → Hotspot.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const CON: &str = "Monolith hotspot";

/// what it is while it's on
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Hot { pub ssid: String, pub psk: String, pub devices: usize }

static BUSY: AtomicBool = AtomicBool::new(false);
static ERROR: Mutex<Option<Trouble>> = Mutex::new(None);
#[derive(Clone, PartialEq, Debug)]
pub enum Trouble { Dnsmasq, Said(String) }

pub fn busy() -> bool { BUSY.load(Ordering::Relaxed) }
static TURNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// how many times it was switched, finished ones only
pub fn turns() -> u64 { TURNS.load(Ordering::SeqCst) }
pub fn trouble() -> Option<Trouble> { ERROR.lock().ok()?.clone() }

fn nmcli(args: &[&str]) -> Result<String, String> {
    let o = crate::reap::plain_words(&mut Command::new("nmcli")).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

/// dnsmasq is there (it's in sbin on some, which isn't on everyone's PATH)
fn dnsmasq() -> bool {
    let path = std::env::var("PATH").unwrap_or_default();
    path.split(':').chain(["/usr/sbin", "/sbin", "/usr/local/sbin", "/usr/bin", "/run/current-system/sw/bin"]).any(|d| std::path::Path::new(d).join("dnsmasq").exists())
}

/// ten letters and digits, none that look alike
fn password() -> Option<String> {
    use std::io::Read;
    const FROM: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut b = [0u8; 64];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).ok()?;
    let t: String = b.iter().filter(|x| (**x as usize) < 256 / FROM.len() * FROM.len()).take(10).map(|x| FROM[*x as usize % FROM.len()] as char).collect();
    (t.len() == 10).then_some(t)
}

/// the name as you set it: 32 bytes at most, whole letters
fn name(v: &serde_json::Value) -> String {
    let t = v["hotspot"]["name"].as_str().unwrap_or("").trim().replace(|c: char| c.is_control(), "");
    let mut t = if t.is_empty() { "Monolith".to_string() } else { t };
    while t.len() > 32 { t.pop(); }
    t
}
fn band(v: &serde_json::Value) -> &'static str { match v["hotspot"]["band"].as_str() { Some("bg") => "bg", Some("a") => "a", _ => "" } }

/// the connection made (over D-Bus). `memory`: not kept on the disk (tests)
fn make(ssid: &str, psk: &str, band: &str, memory: bool) -> Result<(), String> {
    use zbus::zvariant::Value;
    let conn = crate::bus::system().ok_or("no system bus")?;
    let mut wifi: HashMap<&str, Value> = HashMap::from([("ssid", Value::from(ssid.as_bytes().to_vec())), ("mode", Value::from("ap"))]);
    if !band.is_empty() { wifi.insert("band", Value::from(band)); }
    let all: HashMap<&str, HashMap<&str, Value>> = HashMap::from([
        ("connection", HashMap::from([("id", Value::from(CON)), ("type", Value::from("802-11-wireless")), ("autoconnect", Value::from(false))])),
        ("802-11-wireless", wifi),
        ("802-11-wireless-security", HashMap::from([("key-mgmt", Value::from("wpa-psk")), ("psk", Value::from(psk)), ("proto", Value::from(vec!["rsn"])), ("pairwise", Value::from(vec!["ccmp"])), ("group", Value::from(vec!["ccmp"]))])),
        ("ipv4", HashMap::from([("method", Value::from("shared"))])),
        ("ipv6", HashMap::from([("method", Value::from("ignore"))])),
    ]);
    let p = crate::bus::proxy(&conn, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager/Settings".into(), "org.freedesktop.NetworkManager.Settings").ok_or("NetworkManager isn't there")?;
    let none: HashMap<&str, Value> = HashMap::new();
    p.call_method("AddConnection2", &(all, if memory { 2u32 } else { 1u32 }, none)).map(|_| ()).map_err(|e| e.to_string())
}

fn saved() -> Option<(String, String)> {
    let ssid = nmcli(&["-e", "no", "-g", "802-11-wireless.ssid", "connection", "show", "id", CON]).ok()?;
    let psk = nmcli(&["-e", "no", "-s", "-g", "802-11-wireless-security.psk", "connection", "show", "id", CON]).unwrap_or_default();
    Some((ssid, psk))
}
/// its band as saved ("": either)
fn saved_band() -> String { nmcli(&["-g", "802-11-wireless.band", "connection", "show", "id", CON]).unwrap_or_default() }

/// what it is now, asked while it's on (`dev`: its adapter)
pub fn now(dev: &str) -> Hot {
    let (ssid, psk) = saved().unwrap_or_default();
    let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    Hot { ssid, psk, devices: joined(&arp, dev) }
}
/// how many devices are on it (the kernel's neighbours on that adapter that answered)
fn joined(arp: &str, dev: &str) -> usize {
    arp.lines().skip(1).filter(|l| { let w: Vec<&str> = l.split_whitespace().collect(); w.len() >= 6 && w[5] == dev && w[2] != "0x0" }).count()
}

/// switched on or off, on a thread; `done` once it's over. `fresh`: with a new password
pub fn turn(on: bool, dev: String, fresh: bool, done: impl FnOnce() + Send + 'static) {
    if BUSY.swap(true, Ordering::Relaxed) { return; }
    if let Ok(mut e) = ERROR.lock() { *e = None; }
    std::thread::spawn(move || {
        let r = if on { start(&dev, fresh) } else { nmcli(&["-w", "10", "connection", "down", "id", CON]).map(|_| ()).map_err(Trouble::Said) };
        if let Ok(mut e) = ERROR.lock() { *e = r.err(); }
        BUSY.store(false, Ordering::Relaxed);
        TURNS.fetch_add(1, Ordering::SeqCst);
        done();
    });
}
fn start(dev: &str, fresh: bool) -> Result<(), Trouble> {
    if !dnsmasq() { return Err(Trouble::Dnsmasq); }
    let v = crate::settings::current();
    let (want, wband) = (name(&v), band(&v));
    let had = saved();
    // (made again when its name, its band or its password is to be another)
    let same = !fresh && had.as_ref().is_some_and(|(n, k)| *n == want && k.len() >= 8) && saved_band() == wband;
    if !same {
        let psk = had.map(|h| h.1).filter(|k| !fresh && k.len() >= 8).or_else(password).ok_or(Trouble::Said("/dev/urandom".into()))?;
        let _ = nmcli(&["connection", "delete", "id", CON]);
        make(&want, &psk, wband, false).map_err(Trouble::Said)?;
    }
    if nmcli(&["-t", "radio", "wifi"]).is_ok_and(|s| s != "enabled") { let _ = nmcli(&["radio", "wifi", "on"]); std::thread::sleep(std::time::Duration::from_secs(2)); }
    nmcli(&["-w", "30", "connection", "up", "id", CON, "ifname", dev]).map(|_| ()).map_err(|e| Trouble::Said(e))
}

/// what went wrong, in the shell's words
pub fn words(t: &Trouble) -> String {
    match t {
        Trouble::Dnsmasq => crate::i18n::tr("It needs dnsmasq, a small program that hands out addresses").to_string(),
        Trouble::Said(s) => {
            let l = s.to_lowercase();
            if l.contains("not authorized") || l.contains("privileges") || l.contains("accessdenied") { crate::i18n::tr("You're not allowed to share this computer's connection").to_string() }
            else if l.contains("ap mode") || l.contains("does not support") || l.contains("not available") || l.contains("no suitable device") { crate::i18n::tr("This Wi-Fi adapter can't make a hotspot, or not on that band").to_string() }
            else if l.contains("timeout") || l.contains("ip configuration") || l.contains("activation failed") { crate::i18n::tr("It didn't start. Try the other band in Settings → Devices → Hotspot").to_string() }
            else { s.lines().last().unwrap_or("").trim_start_matches("Error: ").to_string() }
        }
    }
}

/// what the QR code says: every camera app knows this form
fn joins(h: &Hot) -> String {
    let q = |t: &str| t.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>();
    format!("WIFI:T:WPA;S:{};P:{};;", q(&h.ssid), q(&h.psk))
}
/// its code, made once for each name and password
pub fn code(h: &Hot) -> Option<std::rc::Rc<Vec<Vec<bool>>>> {
    thread_local! { static HAD: std::cell::RefCell<Option<(String, std::rc::Rc<Vec<Vec<bool>>>)>> = const { std::cell::RefCell::new(None) }; }
    if h.psk.is_empty() { return None; }
    let t = joins(h);
    HAD.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_none_or(|x| x.0 != t) { *c = Some((t.clone(), std::rc::Rc::new(crate::qr::code(&t)?))); }
        c.as_ref().map(|x| x.1.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_name_password_and_code() {
        let v = serde_json::json!({ "hotspot": { "name": "  Größe ünd ein sehr langer Name für alle  ", "band": "x" } });
        assert!(name(&v).len() <= 32 && name(&v).starts_with("Größe"));
        assert_eq!((name(&serde_json::json!({})).as_str(), band(&v)), ("Monolith", ""));
        let (a, b) = (password().unwrap(), password().unwrap());
        assert!(a.len() == 10 && a != b && !a.contains(['0', 'o', '1', 'l', 'i']));
        assert_eq!(joins(&Hot { ssid: "a;b".into(), psk: "x\\y".into(), devices: 0 }), "WIFI:T:WPA;S:a\\;b;P:x\\\\y;;");
        assert_eq!(joined("IP address HW type Flags HW address Mask Device\n10.42.0.5 0x1 0x2 aa:bb * wlan0\n10.42.0.9 0x1 0x0 00:00 * wlan0\n192.168.1.1 0x1 0x2 cc:dd * eno1\n", "wlan0"), 1);
    }

    /// NetworkManager takes the connection as it's made here: kept in memory only and taken away
    /// again at once, never started. cargo test -- --ignored hotspot_is_taken
    #[test]
    #[ignore]
    fn hotspot_is_taken() {
        assert!(saved().is_none(), "there's one already");
        let r = make("Test: a;b", "abcdefgh23", "bg", true);
        let got = saved();
        let b = saved_band();
        let _ = nmcli(&["connection", "delete", "id", CON]);
        assert_eq!(r, Ok(()));
        assert_eq!((got, b.as_str()), (Some(("Test: a;b".into(), "abcdefgh23".into())), "bg"));
        assert!(saved().is_none());
    }
}
