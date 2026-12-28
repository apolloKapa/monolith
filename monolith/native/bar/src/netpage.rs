//! The Network page (hub/NetworkPage.qml): Wi-Fi (on or off, the network you're on, the ones
//! nearby; a password asked for in place; forget, disconnect), Ethernet, Bluetooth (on or off, your
//! devices: connect, disconnect, pair, forget; looking for new ones). Read with nmcli and
//! bluetoothctl every 5 s while it's open; connecting on a thread, its failure in the shell's words.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use tiny_skia::{Color, PixmapMut};

use crate::cc::{edged, glyph, glyph_f, toggle};
use crate::draw::Painter;

pub const W: u32 = (680.0 + 2.0 * 11.0) as u32 + 1;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Net { pub ssid: String, pub strength: u32, pub secure: bool, pub security: String, pub active: bool, pub saved: bool,
    /// its band ("2.4", "5", "6": GHz) and channel; the network's other bands (a dual-band router
    /// under one name, shown once) (#52)
    pub band: String, pub chan: String, pub also: Vec<String>,
    /// the adapter it's seen on (in use on), and its saved profile's id (#431, #432)
    pub dev: String, pub uuid: String,
    /// how fast the link can be (Mb/s, 0: not said)
    pub rate: u32 }

/// what a device says of itself: its hardware address, the gateway, the DNS servers, its IPv6
/// address (not the one that only works on the cable), how fast the cable is (Mb/s, 0: not said)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Facts { pub mac: String, pub gateway: String, pub dns: Vec<String>, pub ip6: String, pub speed: u32 }
/// a VPN: in use or not; `external`: made by something else (wg-quick, Tailscale), not to be switched here
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Vpn { pub name: String, pub uuid: String, pub active: bool, pub external: bool }

/// a frequency nmcli gives ("5805 MHz") as its band in GHz
fn band_of(freq: &str) -> String {
    match freq.split_whitespace().next().and_then(|f| f.parse::<u32>().ok()) {
        Some(f) if f >= 5925 => "6".into(),
        Some(f) if f >= 4900 => "5".into(),
        Some(f) if f >= 2400 && f < 2500 => "2.4".into(),
        _ => String::new(),
    }
}

/// "5 GHz, channel 161" (and the other bands it's on: "also on 2.4 GHz")
fn band_words(n: &Net) -> String {
    if n.band.is_empty() { return String::new(); }
    let mut s = format!("{} GHz", n.band);
    if !n.chan.is_empty() { s += &format!(", {}", crate::i18n::trf("channel {}", &[&n.chan])); }
    let also: Vec<String> = n.also.iter().filter(|b| **b != n.band).map(|b| format!("{b} GHz")).collect();
    if !also.is_empty() { s += &format!(" ({})", crate::i18n::trf("also on {}", &[&also.join(", ")])); }
    s
}
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Dev { pub name: String, pub kind: String, pub state: String, pub conn: String }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Bt { pub addr: String, pub name: String, pub paired: bool, pub connected: bool, pub icon: String, pub battery: Option<u32>,
    /// what it is (paired, connected) known: false when bluetoothctl didn't answer for it and it
    /// wasn't known before (a click then does nothing: it can't be told to pair one that is (#442))
    pub known: bool }

/// each device as last read, for a read where bluetoothctl didn't answer for it (#442)
static BT_LAST: std::sync::Mutex<Vec<Bt>> = std::sync::Mutex::new(Vec::new());

/// a Bluetooth search: 0 none, 1 on, 2 it couldn't start. Its own: the page's switch only turned
/// on and off with the clicks, said "Looking…" after the search's 20 s were over, and the next
/// click stopped instead of looking again (#440)
static SCAN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static SCANNER: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
static SCAN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// a search for new devices on
pub fn discovering() -> bool { SCAN.load(Ordering::SeqCst) == 1 }
/// the last search couldn't start
pub fn discover_failed() -> bool { SCAN.load(Ordering::SeqCst) == 2 }
/// a click on "Find new devices": started (20 s), or stopped when it's on
pub fn discover_toggle() {
    let turn = SCAN_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if discovering() {
        SCAN.store(0, Ordering::SeqCst);
        // (its own search ended: BlueZ counts them by program, another one's "scan off" left it going)
        if let Some(mut c) = SCANNER.lock().ok().and_then(|mut c| c.take()) { let _ = c.kill(); std::thread::spawn(move || c.wait()); }
        return;
    }
    SCAN.store(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let got = Command::new("bluetoothctl").args(["--timeout", "20", "scan", "on"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        let Ok(c) = got else { if SCAN_GEN.load(Ordering::SeqCst) == turn { SCAN.store(2, Ordering::SeqCst); } return };
        if let Ok(mut s) = SCANNER.lock() { *s = Some(c); }
        // (stopped in the moment it started)
        let ok = loop {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let Ok(mut s) = SCANNER.lock() else { return };
            if SCAN_GEN.load(Ordering::SeqCst) != turn { if !discovering() { if let Some(mut c) = s.take() { let _ = c.kill(); let _ = c.wait(); } } return; }
            match s.as_mut().map(|c| c.try_wait()) { Some(Ok(None)) => {} Some(Ok(Some(st))) => { *s = None; break st.success(); } _ => return }
        };
        if SCAN_GEN.load(Ordering::SeqCst) == turn { SCAN.store(if ok { 0 } else { 2 }, Ordering::SeqCst); }
    });
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Data {
    pub devices: Vec<Dev>,
    pub wifi_on: bool,
    pub ips: Vec<(String, String)>,
    pub nets: Vec<Net>,
    pub listed: bool,
    pub bt_adapter: bool,
    pub bt_on: bool,
    pub bt: Vec<Bt>,
    /// the network part has been read at all (before that nothing is known: "Looking…", not
    /// "Wi-Fi is off"), and the Bluetooth part
    pub read: bool,
    pub bt_read: bool,
    /// the opening it was read for (`fresh`), whether it ends a "Scan again", and whether
    /// NetworkManager couldn't be asked at all (not the same as no adapter: #434)
    pub opening: u64,
    pub rescanned: bool,
    pub failed: bool,
    /// each device's facts, the VPNs there are, and whether the network wants a sign-in first
    pub facts: Vec<(String, Facts)>,
    pub vpns: Vec<Vpn>,
    pub portal: bool,
    /// the hotspot, while it's on (hotspot.rs)
    pub hot: Option<crate::hotspot::Hot>,
    /// how often it was switched so far: one that failed changes nothing else, and the page stayed
    /// at "Turning on…"
    pub hot_turns: u64,
}

/// the Network page's openings, counted: a read still going when it was closed came in after it
/// was opened again, and an older picture took the newer one's place (#436)
static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// read for the page as it's open now
pub fn fresh(d: &Data) -> bool { d.opening == GEN.load(Ordering::SeqCst) }

/// the connection under way (its network), kept apart from the page: opened again, the page
/// forgot it, a second one could start, and the first one's end cleared the second's (#437)
static PENDING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// a connection starting: false while another is still under way
pub fn begin(ssid: &str) -> bool {
    let Ok(mut p) = PENDING.lock() else { return false };
    if p.is_some() { return false; }
    *p = Some(ssid.to_string());
    true
}
pub fn end() { if let Ok(mut p) = PENDING.lock() { *p = None; } }
pub fn pending() -> Option<String> { PENDING.lock().ok().and_then(|p| p.clone()) }

impl Data {
    /// the Wi-Fi adapter: the one the network in use is on, else a connected one, else the first.
    /// The first was taken, and with a second one connected the page showed the first's address
    /// and Disconnect let go of the wrong one (#431)
    pub fn wifi_dev(&self) -> Option<&Dev> {
        let wifi = || self.devices.iter().filter(|d| d.kind == "wifi");
        self.active().and_then(|n| wifi().find(|d| d.name == n.dev))
            .or_else(|| wifi().find(|d| d.state == "connected"))
            .or_else(|| wifi().next())
    }
    pub fn ip(&self, dev: &str) -> String { self.ips.iter().find(|(d, _)| d == dev).map(|(_, i)| i.clone()).unwrap_or_default() }
    pub fn active(&self) -> Option<&Net> { self.nets.iter().find(|n| n.active) }
}

fn out(cmd: &str, args: &[&str]) -> String { out_ok(cmd, args).unwrap_or_default() }

/// what a command printed, None when it couldn't run or said it failed
fn out_ok(cmd: &str, args: &[&str]) -> Option<String> {
    let o = crate::reap::plain_words(&mut Command::new(cmd)).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

/// the saved Wi-Fi profiles: the network each is for (its SSID, not its name: one renamed "Home
/// upstairs" for "Home" looked unsaved (#432)) and its id. Each profile's SSID asked once
fn saved_profiles() -> Vec<(String, String)> {
    static SSIDS: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> = std::sync::Mutex::new(None);
    let list: Vec<(String, String)> = out("nmcli", &["-t", "-f", "UUID,TYPE,NAME", "connection"]).lines().filter_map(|l| {
        let p = fields(l);
        (p.get(1).map(String::as_str) == Some("802-11-wireless")).then(|| (p[0].clone(), p.get(2).cloned().unwrap_or_default()))
    }).collect();
    let Ok(mut cache) = SSIDS.lock() else { return list.into_iter().map(|(u, n)| (n, u)).collect() };
    let cache = cache.get_or_insert_with(Default::default);
    list.into_iter().map(|(uuid, name)| {
        let ssid = cache.entry(uuid.clone()).or_insert_with(|| {
            out_ok("nmcli", &["-g", "802-11-wireless.ssid", "connection", "show", "uuid", &uuid])
                .map(|o| fields(o.lines().next().unwrap_or("")).join(":")).filter(|x| !x.is_empty()).unwrap_or_else(|| name.clone())
        }).clone();
        (ssid, uuid)
    }).collect()
}

#[cfg(test)]
pub fn saved_id(ssid: &str) -> Option<String> { saved_profiles().into_iter().find(|p| p.0 == ssid).map(|p| p.1) }

/// a saved network forgotten: by its profile's id when it's known, else a profile of its name
pub fn forget(target: &str) {
    if target.len() == 36 && target.chars().filter(|c| *c == '-').count() == 4 {
        let _ = crate::reap::plain_words(&mut Command::new("nmcli")).args(["connection", "delete", "uuid", target]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        return;
    }
    let _ = crate::reap::plain_words(&mut Command::new("sh")).args(["-c", "if [ \"$(nmcli -g connection.type connection show id \"$1\" 2>/dev/null)\" = 802-11-wireless ]; then nmcli connection delete id \"$1\"; fi", "sh", target])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// "Scan again": a new scan, then the page read; its end said even when the scan failed (it said
/// "Looking…" for good: #429)
pub fn rescan(tx: Sender<Data>) {
    std::thread::spawn(move || {
        let _ = crate::reap::plain_words(&mut Command::new("nmcli")).args(["dev", "wifi", "rescan"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let mut d = read();
        d.rescanned = true;
        let _ = tx.send(d);
    });
}

/// each device's address and its facts, out of `nmcli dev show`
fn facts_of(text: &str) -> (Vec<(String, String)>, Vec<(String, Facts)>) {
    let (mut ips, mut all): (Vec<(String, String)>, Vec<(String, Facts)>) = (Vec::new(), Vec::new());
    for l in text.lines() {
        let p = fields(l);
        let v = p.get(1).cloned().unwrap_or_default();
        if p[0] == "GENERAL.DEVICE" { if !v.is_empty() { all.push((v, Facts::default())); } continue; }
        let Some((dev, f)) = all.last_mut() else { continue };
        let bare = || v.split('/').next().unwrap_or("").to_string();
        match p[0].split('[').next().unwrap_or("") {
            "GENERAL.HWADDR" => f.mac = v,
            "CAPABILITIES.SPEED" => f.speed = v.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0),
            "IP4.ADDRESS" => if !ips.iter().any(|(x, _)| x == dev) { ips.push((dev.clone(), bare())); },
            "IP4.GATEWAY" => if v != "--" { f.gateway = v; },
            "IP4.DNS" => if !v.is_empty() { f.dns.push(v); },
            "IP6.ADDRESS" => if f.ip6.is_empty() && !v.to_lowercase().starts_with("fe80") { f.ip6 = bare(); },
            _ => {}
        }
    }
    (ips, all)
}

/// the VPNs, out of `nmcli connection` (a virtual machine's own network isn't one)
fn vpns_of(text: &str, devs: &[Dev]) -> Vec<Vpn> {
    let mut v: Vec<Vpn> = text.lines().filter_map(|l| {
        let p = fields(l);
        let g = |i: usize| p.get(i).cloned().unwrap_or_default();
        if !matches!(g(1).as_str(), "vpn" | "wireguard" | "tun") || ["vnet", "tap", "virbr"].iter().any(|k| g(3).starts_with(k)) { return None; }
        let external = devs.iter().any(|d| d.name == g(3) && d.state.contains("external"));
        Some(Vpn { name: g(4), uuid: g(0), active: g(2) == "yes", external })
    }).collect();
    v.sort_by_key(|x| !x.active);
    v
}

/// nmcli's terse fields ("a:b\:c" → ["a", "b:c"])
fn fields(line: &str) -> Vec<String> {
    let mut v = vec![String::new()];
    let mut it = line.chars();
    while let Some(c) = it.next() {
        match c { '\\' => { if let Some(n) = it.next() { v.last_mut().unwrap().push(n); } } ':' => v.push(String::new()), _ => v.last_mut().unwrap().push(c) }
    }
    v
}

pub fn read() -> Data { read_steps(true, &mut |_, _| {}) }
/// the same with no new scan: after joining or leaving one. A scan takes seconds, and the page said
/// "Not connected" all that time
pub fn read_now() -> Data { read_steps(false, &mut |_, _| {}) }

/// the same, saying what it has as it goes: after the connections (step 1, a tenth of a second),
/// after the Wi-Fi list (2), and whole at the end. It was one piece: five nmcli calls, one of
/// them a new scan (seconds, on some cards), then bluetoothctl with up to a second a call, and
/// nothing shown until all of it was done. `rescan`: the list may be scanned anew (not on the
/// first read of an opening: what NetworkManager has is shown first)
pub fn read_steps(rescan: bool, step: &mut dyn FnMut(&Data, u8)) -> Data {
    let mut d = Data { opening: GEN.load(Ordering::SeqCst), ..Default::default() };
    // (OpenBSD: no NetworkManager; what ifconfig says, to look at. Joining a network there is
    // root's: `doas ifconfig <dev> join <name> wpakey <key>`, or /etc/hostname.<dev>)
    if cfg!(any(target_os = "openbsd", target_os = "freebsd")) {
        let _ = rescan;
        let (devices, ips, nets) = ifconfig_read(&out("ifconfig", &["-A"]));
        d.wifi_on = devices.iter().any(|v| v.kind == "wifi");
        d.devices = devices; d.ips = ips; d.nets = nets;
        d.read = true; d.bt_read = true;
        step(&d, 1);
        return d;
    }
    let devs = out_ok("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev"]);
    d.failed = devs.is_none();
    d.devices = devs.unwrap_or_default().lines().filter(|l| !l.is_empty()).map(|l| {
        let p = fields(l);
        let g = |i: usize| p.get(i).cloned().unwrap_or_default();
        Dev { name: g(0), kind: g(1), state: g(2), conn: g(3) }
    }).collect();
    d.wifi_on = out("nmcli", &["-t", "radio", "wifi"]).trim() == "enabled";
    (d.ips, d.facts) = facts_of(&out("nmcli", &["-t", "-f", "GENERAL.DEVICE,GENERAL.HWADDR,CAPABILITIES.SPEED,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS", "dev", "show"]));
    d.vpns = vpns_of(&out("nmcli", &["-t", "-f", "UUID,TYPE,ACTIVE,DEVICE,NAME", "connection"]), &d.devices);
    d.portal = crate::bus::system().and_then(|c| crate::bus::proxy(&c, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager".to_string(), "org.freedesktop.NetworkManager")?.get_property::<u32>("Connectivity").ok()) == Some(2);
    d.hot_turns = crate::hotspot::turns();
    d.hot = d.devices.iter().find(|v| v.conn == crate::hotspot::CON && v.state.starts_with("connected")).map(|v| crate::hotspot::now(&v.name));
    d.read = true;
    step(&d, 1);
    if d.wifi_dev().is_some() && d.wifi_on {
        let saved = saved_profiles();
        let list = |how: &str| -> Vec<Net> { out("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY,CHAN,FREQ,DEVICE,RATE", "dev", "wifi", "list", "--rescan", how]).lines().filter(|l| !l.is_empty()).map(|l| {
            let p = fields(l);
            let g = |i: usize| p.get(i).cloned().unwrap_or_default();
            let sec = g(3).trim().to_string();
            let uuid = saved.iter().find(|(ssid, _)| *ssid == g(1)).map(|(_, u)| u.clone()).unwrap_or_default();
            Net { active: g(0) == "*", ssid: g(1), strength: g(2).parse().unwrap_or(0), secure: !sec.is_empty() && sec != "--", security: if sec == "--" { String::new() } else { sec }, saved: !uuid.is_empty(),
                band: band_of(&g(5)), chan: g(4).trim().to_string(), also: Vec::new(), dev: g(6), uuid, rate: g(7).split_whitespace().next().and_then(|r| r.parse().ok()).unwrap_or(0) }
        }).collect() };
        // (what NetworkManager knows already; nothing there: scanned after all)
        let mut nets = if rescan { list("auto") } else { let l = list("no"); if l.is_empty() { list("auto") } else { l } };
        nets.sort_by(|a, b| b.active.cmp(&a.active).then(b.saved.cmp(&a.saved)).then(b.strength.cmp(&a.strength)));
        // (every band each name is on, before the name is kept once: the one you're on, else
        // the strongest)
        let mut bands: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        for n in &nets { let b = bands.entry(n.ssid.clone()).or_default(); if !n.band.is_empty() && !b.contains(&n.band) { b.push(n.band.clone()); } }
        let mut seen = std::collections::HashSet::new();
        nets.retain(|n| !n.ssid.is_empty() && seen.insert(n.ssid.clone()));
        // (the hotspot isn't a network to join from here)
        if let Some(h) = &d.hot { nets.retain(|n| n.ssid != h.ssid); }
        for n in &mut nets { n.also = bands.get(&n.ssid).cloned().unwrap_or_default(); n.also.sort_by(|a, b| a.parse::<f32>().unwrap_or(0.0).total_cmp(&b.parse::<f32>().unwrap_or(0.0))); }
        d.nets = nets;
        d.listed = true;
    }
    step(&d, 2);
    // Bluetooth (an adapter at all, then bluetoothctl, given up on after a second)
    d.bt_adapter = std::fs::read_dir("/sys/class/bluetooth").map(|mut r| r.next().is_some()).unwrap_or(false);
    if d.bt_adapter {
        let run = |args: &[&str]| -> String {
            let Ok(mut c) = Command::new("bluetoothctl").args(args).stdout(std::process::Stdio::piped()).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() else { return String::new() };
            let t = std::time::Instant::now();
            loop {
                match c.try_wait() {
                    Ok(Some(_)) => { let mut s = String::new(); use std::io::Read; let _ = c.stdout.take().map(|mut o| o.read_to_string(&mut s)); return s; }
                    Ok(None) if t.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(20)),
                    _ => { let _ = c.kill(); let _ = c.wait(); return String::new(); }
                }
            }
        };
        d.bt_on = run(&["show"]).contains("Powered: yes");
        if d.bt_on {
            // (each device asked at the same time, a second at most all together: one after another,
            // ten that didn't answer held the list (and the next Wi-Fi read) up ten seconds (#441))
            let devs: Vec<(String, String)> = run(&["devices"]).lines().filter_map(|l| {
                let mut it = l.splitn(3, ' ');
                if it.next() != Some("Device") { return None; }
                Some((it.next()?.to_string(), it.next().unwrap_or("").to_string()))
            }).take(64).collect();
            let infos: Vec<String> = std::thread::scope(|sc| {
                let hs: Vec<_> = devs.iter().map(|(addr, _)| sc.spawn(|| run(&["info", addr.as_str()]))).collect();
                hs.into_iter().map(|h| h.join().unwrap_or_default()).collect()
            });
            let last = BT_LAST.lock().map(|l| l.clone()).unwrap_or_default();
            for ((addr, name), info) in devs.into_iter().zip(infos) {
                // (no answer for it: as it was last read, else not known (#442))
                if info.trim().is_empty() {
                    d.bt.push(last.iter().find(|b| b.addr == addr).cloned().map(|mut b| { b.name = name.clone(); b }).unwrap_or(Bt { addr, name, known: false, ..Default::default() }));
                    continue;
                }
                let has = |k: &str| info.lines().any(|x| x.trim() == k);
                let icon = info.lines().find_map(|x| x.trim().strip_prefix("Icon: ")).unwrap_or("").to_string();
                let battery = info.lines().find_map(|x| x.trim().strip_prefix("Battery Percentage: ")).and_then(|b| b.split('(').nth(1)?.trim_end_matches(')').parse().ok());
                d.bt.push(Bt { addr, name, paired: has("Paired: yes"), connected: has("Connected: yes"), icon, battery, known: true });
            }
            if let Ok(mut l) = BT_LAST.lock() { *l = d.bt.iter().filter(|b| b.known).cloned().collect(); }
            d.bt.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.paired.cmp(&a.paired)));
        }
    }
    d.bt_read = true;
    d
}

/// read now and every 5 s while `open`
pub fn watch(tx: Sender<Data>, open: Arc<AtomicBool>) {
    // (a new opening: what's read for the ones before it is dropped (#436))
    GEN.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        // (each part shown as soon as it's read; a part not read yet in this round keeps what the
        // round before had, so nothing on the page comes and goes)
        let mut last: Option<Data> = None;
        while open.load(Ordering::Relaxed) {
            let (was, txs) = (last.clone(), tx.clone());
            let d = read_steps(last.is_some(), &mut |part: &Data, stage: u8| {
                let mut p = part.clone();
                if let Some(l) = &was {
                    if stage < 2 { p.nets = l.nets.clone(); p.listed = l.listed; }
                    p.bt_adapter = l.bt_adapter; p.bt_on = l.bt_on; p.bt = l.bt.clone(); p.bt_read = l.bt_read;
                }
                let _ = txs.send(p);
            });
            if tx.send(d.clone()).is_err() { return; }
            last = Some(d);
            for _ in 0..50 { if !open.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
        }
    });
}

/// the page's state besides its data: the tab, the row opened (asking a password, or its details),
/// what's typed, a connection under way, what went wrong
#[derive(Clone, Default)]
pub struct State { pub tab: usize, pub open: Option<String>, pub asking: bool, pub pw: String, pub login: crate::wifilogin::Login, pub reveal: bool, pub busy: Option<String>, pub error: Option<(String, String)>, pub scanning: bool, pub discovering: bool,
    /// scrolled how far, how far it can go (set as it's drawn), the row opened as last drawn and
    /// where that row is in the page (from its top). The page stopped at 600 px with no way to
    /// the rows under that (#430)
    pub scroll: std::cell::Cell<f32>, pub max_scroll: std::cell::Cell<f32>, pub open_seen: std::cell::RefCell<Option<String>>, pub open_span: std::cell::Cell<(f32, f32)>,
    /// what the keyboard is on (None: the mouse is used), whether it's been scrolled to, and
    /// everything there is to go to, from the page's top, seen or not
    pub focus: Option<Hit>, pub focus_seen: std::cell::Cell<bool>, pub spots: std::cell::RefCell<Vec<Spot>> }

/// something on the page that can be clicked, and where
pub type Spot = (f32, f32, f32, f32, Hit);

/// a key on the page: a step, on to the next thing (Tab), the ends
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step { Up, Down, Left, Right, Next, Back, First, Last }

/// the same thing, though what it does now is another (a cable's switch: on, then off)
fn same(a: &Hit, b: &Hit) -> bool { match (a, b) { (Hit::Wired(x, _), Hit::Wired(y, _)) => x == y, _ => a == b } }

/// where a key goes from `at`. None: nowhere that way (Left and Right: the tab beside then)
pub fn step(spots: &[Spot], at: Option<&Hit>, s: Step) -> Option<Hit> {
    let mid = |t: &Spot| (t.0 + t.2 / 2.0, t.1 + t.3 / 2.0);
    // (the tabs: Left and Right turn them. A row's top is the row, however far it's opened)
    let mut l: Vec<&Spot> = spots.iter().filter(|t| !matches!(t.4, Hit::Tab(_))).collect();
    l.sort_by(|a, b| { let ((ax, ay), (bx, by)) = (mid(a), mid(b)); if (ay - by).abs() < 6.0 { ax.total_cmp(&bx) } else { ay.total_cmp(&by) } });
    let first = || l.iter().find(|t| matches!(t.4, Hit::Row(_) | Hit::BtRow(_))).or(l.first()).map(|t| t.4.clone());
    let Some(i) = at.and_then(|h| l.iter().position(|t| same(&t.4, h))) else {
        return match s { Step::Left | Step::Right => None, Step::Up | Step::Back | Step::Last => l.last().map(|t| t.4.clone()), _ => first() };
    };
    let (x, y) = mid(l[i]);
    let gone = |t: &&&Spot| t.4.clone();
    match s {
        Step::Next => l.get((i + 1) % l.len()).map(|t| t.4.clone()),
        Step::Back => l.get((i + l.len() - 1) % l.len()).map(|t| t.4.clone()),
        Step::First => l.first().map(|t| t.4.clone()),
        Step::Last => l.last().map(|t| t.4.clone()),
        Step::Left => l.iter().rev().find(|t| (mid(t).1 - y).abs() < 6.0 && mid(t).0 < x - 1.0).as_ref().map(gone),
        Step::Right => l.iter().find(|t| (mid(t).1 - y).abs() < 6.0 && mid(t).0 > x + 1.0).as_ref().map(gone),
        // (the next line that way, and on it the one nearest)
        Step::Up | Step::Down => {
            let d = if s == Step::Down { 1.0 } else { -1.0 };
            let line = l.iter().map(|t| (mid(t).1 - y) * d).filter(|v| *v > 6.0).fold(f32::MAX, f32::min);
            l.iter().filter(|t| ((mid(t).1 - y) * d - line).abs() < 6.0).min_by(|a, b| (mid(a).0 - x).abs().total_cmp(&(mid(b).0 - x).abs())).as_ref().map(gone)
        }
    }
}

/// what's gone to by the keyboard, ringed. `top`: the page's top as drawn (scrolled)
pub fn ring(p: &Painter, pm: &mut PixmapMut, st: &State, top: f32, pw: f32, s: f32) {
    let l = st.spots.borrow();
    let Some(t) = st.focus.as_ref().and_then(|f| l.iter().find(|t| same(&t.4, f))) else { return };
    // (typing a password: its field shows where the keys go)
    if st.asking && st.open.is_some() { return; }
    // (a row whole, its arrow too; around a button, a little off it: it may be the ring's colour)
    let row = matches!(t.4, Hit::Row(_) | Hit::BtRow(_));
    let (w, o) = (if row { pw } else { t.2 }, if row { 0.0 } else { 4.0 });
    let r = if t.3 <= 32.0 { t.3 / 2.0 } else { 10.0 } + o;
    Painter::ring_plain(pm, (t.0 - o) * s, (top + t.1 - o) * s, (w + 2.0 * o) * s, (t.3 + 2.0 * o) * s, r * s, 2.0 * s, p.colors.accent);
}

impl State {
    /// the wheel on the page: true when it moved
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let to = (self.scroll.get() + dy).clamp(0.0, self.max_scroll.get());
        let moved = (to - self.scroll.get()).abs() > 0.01;
        self.scroll.set(to);
        moved
    }

    /// another tab: what was opened, typed or said on this one goes with it. The bar's Bluetooth
    /// button turned the tab alone, and the keys still went to the hidden Wi-Fi password (#439)
    pub fn to_tab(&mut self, t: usize) {
        if self.tab == t { return; }
        self.tab = t;
        self.scroll.set(0.0);
        self.open = None;
        self.asking = false;
        self.error = None;
        self.focus = None;
        crate::secure::wipe(&mut self.pw);
    }
    /// the keyboard on this now
    pub fn focus_on(&mut self, h: Hit) { self.focus = Some(h); self.focus_seen.set(false); }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Tab(usize), Switch, Rescan, Row(String), Expand(String), Eye, Connect(String), Forget(String), Disconnect, Wired(String, bool), BtRow(String), BtSwitch, Discover, TurnOn, Hot(bool), HotNew, HotGet,
    /// the form of a network that logs you in (wifilogin.rs), and the saved login to be another
    Login(crate::wifilogin::Press), Relogin(String) }

/// connecting (on a thread): nmcli's code and what it said
/// The password goes to nmcli on its input (`--ask`: its own prompt, answered here), never on
/// its command line: a command line is there for every user of the computer to read (ps) for as
/// long as the program runs, up to the 45 seconds a connection may take
pub fn connect(ssid: &str, pw: &str) -> (i32, String) {
    use std::io::Write;
    // (its words read by `trouble`: in English whatever the session's language)
    if pw.is_empty() {
        let o = crate::reap::plain_words(&mut Command::new("nmcli")).args(["-w", "45", "dev", "wifi", "connect", ssid]).output();
        return match o { Ok(o) => (o.status.code().unwrap_or(1), String::from_utf8_lossy(&o.stderr).to_string()), Err(e) => (1, e.to_string()) };
    }
    // (a saved one of that name, with the password that didn't work: gone first)
    let _ = crate::reap::plain_words(&mut Command::new("sh")).args(["-c", "if [ \"$(nmcli -g connection.type connection show id \"$1\" 2>/dev/null)\" = 802-11-wireless ]; then nmcli connection delete id \"$1\" >/dev/null 2>&1; fi", "sh", ssid])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let child = crate::reap::plain_words(&mut Command::new("nmcli")).args(["--ask", "-w", "45", "dev", "wifi", "connect", ssid])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
    let mut child = match child { Ok(c) => c, Err(e) => return (1, e.to_string()) };
    // (one line, then its input ends: asked a second time (a wrong password), nmcli gives up)
    if let Some(mut i) = child.stdin.take() { let _ = writeln!(i, "{pw}"); }
    match child.wait_with_output() {
        Ok(o) => {
            let code = o.status.code().unwrap_or(1);
            let mut said = String::from_utf8_lossy(&o.stderr).to_string();
            // (given up at its second prompt, it says nothing: the password it was, as `trouble` reads it)
            if code != 0 && said.trim().is_empty() { said = "Error: Secrets were required, but not provided.".into(); }
            (code, said)
        }
        Err(e) => (1, e.to_string()),
    }
}

/// a file picked in the desktop's own dialog (zenity, else kdialog), by these patterns. None: none
/// was, or there's no such dialog here (said then)
pub fn file_dialog(title: &str, patterns: &str) -> Option<String> {
    let o = Command::new("sh").args(["-c", "if command -v zenity >/dev/null; then zenity --file-selection --title=\"$1\" --file-filter=\"$2\" --file-filter='* | *'; elif command -v kdialog >/dev/null; then kdialog --title \"$1\" --getopenfilename \"$HOME\" \"$2\"; else notify-send -a Monolith \"$3\" \"$4\"; fi",
        "sh", title, patterns, crate::i18n::tr("No file chooser"), crate::i18n::tr("Install zenity or kdialog to pick a file.")]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    o.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|p| !p.is_empty())
}

/// what went wrong, as the shell says it; whether to ask for the password again
pub fn trouble(said: &str, secure: bool, had_pw: bool, was_saved: bool) -> (String, bool) {
    // (a login's, in our words already: wifilogin.rs)
    if let Some(t) = said.strip_prefix('\u{1}') { return (t.to_string(), true); }
    if let Some(t) = said.strip_prefix('\u{2}') { return (t.to_string(), false); }
    let l = said.to_lowercase();
    let secrets = ["secrets were required", "no secrets", "psk", "password", "key-mgmt", "wireless-security"].iter().any(|k| l.contains(k));
    let timeout = l.contains("timeout");
    if secure && (secrets || (timeout && had_pw)) {
        return (if had_pw { "That password didn't work. Check it and try again." } else if was_saved { "The saved password no longer works. Enter the new one." } else { "This network needs a password." }.into(), true);
    }
    if l.contains("no network with ssid") || l.contains("could not be found") { return ("This network is out of range now.".into(), false); }
    if timeout { return ("It took too long to connect. Try again closer to the router.".into(), false); }
    let last = said.lines().filter(|x| !x.trim().is_empty()).last().unwrap_or("").to_string();
    let last = last.trim_start_matches("Error: ").trim_start_matches("Connection activation failed: ").to_string();
    (if last.is_empty() { "Couldn't connect.".into() } else { last }, false)
}

/// switched: a VPN on or off (its profile's id)
pub fn vpn(uuid: &str, on: bool) -> bool {
    crate::reap::plain_words(&mut Command::new("nmcli")).args(["-w", "30", "connection", if on { "up" } else { "down" }, "uuid", uuid]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
fn word(s: u32) -> &'static str { if s > 70 { "Strong signal" } else if s > 40 { "Good signal" } else { "Weak signal" } }
pub(crate) fn bars(s: u32) -> &'static str { if s > 75 { "signal_wifi_4_bar" } else if s > 50 { "network_wifi_3_bar" } else if s > 25 { "network_wifi_2_bar" } else { "network_wifi_1_bar" } }
pub(crate) fn state_word(s: &str) -> String {
    // (in your language: joined into a line with the adapter's name, they were never looked up,
    // so "Connected" stood beside "Conectado")
    match s { "connected" => crate::i18n::tr("Connected").into(), "unavailable" => crate::i18n::tr("Cable unplugged").into(), "disconnected" => crate::i18n::tr("Not connected").into(),
        _ => { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() } }
}

/// a squircle with an icon (ui/Bubble)
fn bubble(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, size: f32, ic: &str, on: bool, s: f32) {
    let accent = p.colors.accent;
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    Painter::pill(pm, x * s, y * s, size * s, size * s, (size / 2.0).min(14.0) * s, if on { accent } else { control });
    glyph_f(p, pm, ic, x + size / 2.0, y + size / 2.0, (size * 0.56).round(), if on { p.colors.m("on_primary", (0, 0, 0), 1.0) } else { p.colors.text }, s, on);
}

pub(crate) fn cut(p: &mut Painter, t: &str, px: f32, k: u8, room: f32) -> String {
    let mut x = t.to_string();
    if p.width_k(&x, px, k) <= room { return x; }
    while p.width_k(&format!("{x}…"), px, k) > room && x.chars().count() > 1 { x.pop(); }
    format!("{x}…")
}

/// the hotspot's card: its switch; on, its QR code with its name and password beside it. How tall
#[allow(clippy::too_many_arguments)]
fn hotspot_card(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, d: &Data, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, paint: bool, edge: Color) -> f32 {
    use crate::hotspot::{self, Trouble};
    use crate::i18n::{tr, trf};
    const CODE: f32 = 156.0;
    let (busy, trouble) = (hotspot::busy(), hotspot::trouble());
    let get = trouble == Some(Trouble::Dnsmasq);
    let rh = 56.0 + if d.hot.is_some() { CODE + 14.0 } else { 0.0 };
    if !paint { return rh; }
    let c = |n: &str, k: (u8, u8, u8)| p.colors.m(n, k, 1.0);
    let (text, sub, danger) = (p.colors.text, c("on_surface_variant", (160, 160, 160)), c("error", (255, 180, 171)));
    let (high, control, accent, on_accent) = (c("surface_container_high", (26, 26, 26)), c("surface_container_highest", (42, 42, 42)), p.colors.accent, c("on_primary", (0, 0, 0)));
    let selected = c("secondary_container", (79, 79, 79));
    edged(pm, x, y, w, rh, 10.0, s, if d.hot.is_some() { selected } else { high }, edge);
    bubble(p, pm, x + 10.0, y + 10.0, 36.0, "wifi_tethering", d.hot.is_some(), s);
    let say = if busy { tr(if d.hot.is_some() { "Turning off…" } else { "Turning on…" }).to_string() } else if let Some(t) = &trouble { hotspot::words(t) }
        else if let Some(h) = &d.hot { match h.devices { 0 => tr("Nobody has joined yet").to_string(), 1 => tr("1 device has joined").to_string(), n => trf("{} devices have joined", &[&n]) } }
        else { tr("Share this computer's internet with your phone").to_string() };
    let label = tr("Install");
    let bw = if get { p.width_k(label, 13.0 * s, 5) / s + 32.0 } else { 0.0 };
    let room = (w - 58.0 - 12.0 - 52.0 - 10.0 - if get { bw + 8.0 } else { 0.0 }) * s;
    p.text_k(pm, tr("Hotspot"), (x + 58.0) * s, (y + 19.0) * s, 13.0 * s, text, 5);
    let t = cut(p, &say, 11.0 * s, 0, room);
    p.text_k(pm, &t, (x + 58.0) * s, (y + 37.0) * s, 11.0 * s, if trouble.is_some() && !busy { danger } else { sub }, 0);
    let tx = x + w - 12.0 - 52.0;
    toggle(p, pm, tx, y + 12.0, d.hot.is_some() != busy, s);
    if !busy { hits.push((tx, y + 12.0, 52.0, 32.0, Hit::Hot(d.hot.is_none()))); }
    if get {
        let bx = tx - 8.0 - bw;
        Painter::pill(pm, bx * s, (y + 11.0) * s, bw * s, 34.0 * s, 10.0 * s, accent);
        p.text_k(pm, label, (bx + 16.0) * s, (y + 28.0) * s, 13.0 * s, on_accent, 5);
        hits.push((bx, y + 11.0, bw, 34.0, Hit::HotGet));
    }
    let Some(h) = &d.hot else { return rh };
    // (others see the screen: neither the code nor the password)
    let private = crate::notify::presenting();
    let (cx, cy) = (x + 14.0, y + 56.0);
    let white = Color::WHITE;
    Painter::pill(pm, cx * s, cy * s, CODE * s, CODE * s, 12.0 * s, white);
    match hotspot::code(h).filter(|_| !private) {
        Some(m) => {
            // (whole pixels for each of its squares, or a camera sees seams; a quiet edge of four)
            let n = m.len();
            let q = (CODE * s / (n as f32 + 7.0)).floor().max(1.0);
            let (ox, oy) = (((cx + CODE / 2.0) * s - q * n as f32 / 2.0).round(), ((cy + CODE / 2.0) * s - q * n as f32 / 2.0).round());
            let mut ink = tiny_skia::Paint::default();
            ink.set_color(Color::BLACK);
            ink.anti_alias = false;
            for (r, row) in m.iter().enumerate() {
                let mut k = 0;
                while k < n {
                    if !row[k] { k += 1; continue; }
                    let from = k;
                    while k < n && row[k] { k += 1; }
                    if let Some(b) = tiny_skia::Rect::from_xywh(ox + from as f32 * q, oy + r as f32 * q, (k - from) as f32 * q, q) { pm.fill_rect(b, &ink, tiny_skia::Transform::identity(), None); }
                }
            }
        }
        None => glyph(p, pm, "visibility_off", cx + CODE / 2.0, cy + CODE / 2.0, 32.0, Color::from_rgba8(120, 120, 120, 255), s),
    }
    let (ix, iw) = (cx + CODE + 18.0, w - 14.0 - CODE - 18.0 - 14.0);
    for (i, (k, v)) in [("Name", h.ssid.clone()), ("Password", if private { "••••••••".into() } else { h.psk.clone() })].into_iter().enumerate() {
        let ky = cy + 12.0 + i as f32 * 44.0;
        p.text_k(pm, tr(k), ix * s, ky * s, 11.0 * s, sub, 0);
        let v = cut(p, &v, 15.0 * s, 5, iw * s);
        p.text_k(pm, &v, ix * s, (ky + 18.0) * s, 15.0 * s, text, 5);
    }
    let hint = cut(p, tr("A phone's camera joins by the code"), 11.0 * s, 0, iw * s);
    p.text_k(pm, &hint, ix * s, (cy + 100.0) * s, 11.0 * s, sub, 0);
    let label = tr("New password");
    let bw = p.width_k(label, 13.0 * s, 5) / s + 24.0 + 32.0;
    let by = cy + CODE - 40.0;
    Painter::pill(pm, ix * s, by * s, bw * s, 40.0 * s, 10.0 * s, if hover == Some(&Hit::HotNew) { high } else { control });
    glyph(p, pm, "refresh", ix + 16.0 + 9.0, by + 20.0, 18.0, text, s);
    p.text_k(pm, label, (ix + 16.0 + 24.0) * s, (by + 20.0) * s, 13.0 * s, text, 5);
    if !busy { hits.push((ix, by, bw, 40.0, Hit::HotNew)); }
    rh
}

/// the page's content height for these (logical, before the 600 cap)
pub fn height(p: &mut Painter, d: &Data, st: &State, pw: f32) -> f32 {
    let mut out = Vec::new();
    let mut tmp = tiny_skia::Pixmap::new(1, 1).unwrap();
    draw(p, &mut tmp.as_mut(), 0.0, 1.0, pw, d, st, None, &mut out, false, st.tab as f32)
}

/// the page drawn from `top` (logical); returns how tall it came out
#[allow(clippy::too_many_arguments)]
/// `tab_pos`: where the tabs' highlight is now, in tabs (it glides to the one picked)
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, pw: f32, d: &Data, st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, paint: bool, tab_pos: f32) -> f32 {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    let x0 = 11.0;
    let mut y = top;
    let gap = 8.0;
    // the tabs
    if paint {
        Painter::pill(pm, x0 * s, y * s, pw * s, 44.0 * s, 10.0 * s, container);
        let seg = (pw - 8.0) / 3.0;
        Painter::pill(pm, (x0 + 4.0 + seg * tab_pos) * s, (y + 4.0) * s, seg * s, 36.0 * s, 10.0 * s, selected);
        for (i, (ic, label)) in [("wifi", "Wi-Fi"), ("lan", "Ethernet"), ("bluetooth", "Bluetooth")].iter().enumerate() {
            let on = i == st.tab;
            let lw = p.width_k(label, 13.0 * s, if on { 5 } else { 0 }) / s;
            let cx = x0 + 4.0 + seg * i as f32 + (seg - (18.0 + 6.0 + lw)) / 2.0;
            glyph_f(p, pm, ic, cx + 9.0, y + 22.0, 18.0, text, s, on);
            p.text_k(pm, label, (cx + 24.0) * s, (y + 22.0) * s, 13.0 * s, text, if on { 5 } else { 0 });
            hits.push((x0 + 4.0 + seg * i as f32, y + 4.0, seg, 36.0, Hit::Tab(i)));
        }
    }
    y += 44.0;
    // a hero: the state at a glance, with a switch
    let hero = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, ic: &str, title: &str, sub_t: &str, on: bool, lit: bool, switchable: bool, hit: Hit, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        *y += gap;
        if paint {
            edged(pm, x0, *y, pw, 84.0, 16.0, s, if lit { selected } else { container }, edge);
            bubble(p, pm, x0 + 16.0, *y + 16.0, 52.0, ic, lit, s);
            let room = (pw - 16.0 - 52.0 - 14.0 - 14.0 - if switchable { 52.0 + 18.0 } else { 0.0 }) * s;
            let t = cut(p, title, 16.0 * s, 5, room);
            let has_sub = !sub_t.is_empty();
            p.text_k(pm, &t, (x0 + 82.0) * s, (*y + if has_sub { 32.0 } else { 42.0 }) * s, 16.0 * s, text, 5);
            if has_sub { let st2 = cut(p, sub_t, 13.0 * s, 0, room); p.text_k(pm, &st2, (x0 + 82.0) * s, (*y + 54.0) * s, 13.0 * s, sub, 0); }
            if switchable { toggle(p, pm, x0 + pw - 18.0 - 52.0, *y + 26.0, on, s); hits.push((x0 + pw - 18.0 - 52.0, *y + 26.0, 52.0, 32.0, hit)); }
        }
        *y += 84.0;
    };
    // nothing to show (Empty): a circle, words, maybe a button
    let empty = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, ic: &str, title: &str, sub_t: &str, button: Option<(&str, &str, Hit)>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        *y += gap;
        let lines = if sub_t.is_empty() { Vec::new() } else { balanced(p, sub_t, 13.0 * s, (pw - 40.0).min(380.0) * s) };
        let col_h = 68.0 + 8.0 + 2.0 + 8.0 + 21.0 + if lines.is_empty() { 0.0 } else { 8.0 + lines.len() as f32 * 18.0 } + if button.is_some() { 8.0 + 4.0 + 8.0 + 40.0 } else { 0.0 };
        let h = col_h + 44.0;
        if paint {
            let mut cy = *y + 22.0;
            let cx = x0 + pw / 2.0;
            // (the Fluid style: the message on a big soft bubble of its own, as its concept)
            if crate::draw::look().blobs {
                let a = p.colors.accent;
                let bw = (pw - 24.0).min(420.0);
                Painter::pill(pm, (cx - bw / 2.0) * s, (*y + 4.0) * s, bw * s, (h - 8.0) * s, 40.0 * s, tiny_skia::Color::from_rgba(a.red(), a.green(), a.blue(), 0.07).unwrap_or(a));
            }
            Painter::pill(pm, (cx - 34.0) * s, cy * s, 68.0 * s, 68.0 * s, 34.0 * s, container);
            glyph(p, pm, ic, cx, cy + 34.0, 32.0, sub, s);
            cy += 68.0 + 8.0 + 2.0 + 8.0;
            let tw = p.width_k(title, 16.0 * s, 5) / s;
            p.text_k(pm, title, (cx - tw / 2.0) * s, (cy + 10.5) * s, 16.0 * s, text, 5);
            cy += 21.0;
            if !lines.is_empty() { cy += 8.0; }
            for l in &lines { let lw = p.width_k(l, 13.0 * s, 0) / s; p.text_k(pm, l, (cx - lw / 2.0) * s, (cy + 9.0) * s, 13.0 * s, sub, 0); cy += 18.0; }
            if let Some((label, ic2, hit)) = button {
                cy += 8.0 + 4.0 + 8.0;
                let lw = p.width_k(label, 13.0 * s, 5) / s;
                let bw = (18.0 + 6.0 + lw + 32.0).max(96.0);
                let bx = cx - bw / 2.0;
                Painter::pill(pm, bx * s, cy * s, bw * s, 40.0 * s, 10.0 * s, accent);
                let ix = bx + (bw - (18.0 + 6.0 + lw)) / 2.0;
                glyph(p, pm, ic2, ix + 9.0, cy + 20.0, 18.0, on_accent, s);
                p.text_k(pm, label, (ix + 24.0) * s, (cy + 20.0) * s, 13.0 * s, on_accent, 5);
                hits.push((bx, cy, bw, 40.0, hit));
            }
        }
        *y += h;
    };
    let section = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, label: &str, hint: &str, ic: &str, hit: Hit, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        *y += gap + 4.0;
        if paint {
            p.text_k(pm, label, (x0 + 8.0) * s, (*y + 16.0) * s, 12.0 * s, sub, 5);
            let hw = p.width_k(hint, 12.0 * s, 0) / s;
            let bw = hw + 6.0 + 18.0 + 20.0;
            let bx = x0 + pw - bw;
            if hover == Some(&hit) { Painter::pill(pm, bx * s, (*y + 1.0) * s, bw * s, 30.0 * s, 10.0 * s, high); }
            p.text_k(pm, hint, (bx + 10.0) * s, (*y + 16.0) * s, 12.0 * s, sub, 0);
            glyph(p, pm, ic, bx + 10.0 + hw + 6.0 + 9.0, *y + 16.0, 18.0, sub, s);
            hits.push((bx, *y + 1.0, bw, 30.0, hit));
        }
        *y += 32.0;
    };
    match st.tab {
        // (not read yet, the first moment of the first opening: said so. It drew what it had,
        // nothing, as if that were the truth: "No Wi-Fi here", "Wi-Fi is off")
        0 | 1 if !d.read => empty(p, pm, &mut y, "progress_activity", "Looking…", "", None, hits),
        // (NetworkManager not answering: said so, with a way to ask again. It looked like a computer
        // with no adapter at all (#434))
        0 | 1 if d.failed => empty(p, pm, &mut y, "error", "Couldn't ask NetworkManager", "Its service may not be running. Start it, then try again.", Some(("Try again", "refresh", Hit::Rescan)), hits),
        0 => {
            match d.wifi_dev() {
                None => empty(p, pm, &mut y, "wifi_off", "No Wi-Fi here", "This computer has no Wi-Fi adapter, or its driver isn't loaded.", None, hits),
                Some(dev) => {
                    let act = d.active();
                    let ic = if !d.wifi_on { "wifi_off" } else { act.map_or("wifi_find", |n| bars(n.strength)) };
                    let title = if !d.wifi_on { "Wi-Fi is off".to_string() } else { act.map_or("Not connected".into(), |n| n.ssid.clone()) };
                    let title = if d.hot.is_some() { crate::i18n::tr("Hotspot is on").to_string() } else { title };
                    let ic = if d.hot.is_some() { "wifi_tethering" } else { ic };
                    let sub_t = if d.hot.is_some() { crate::i18n::tr("Your own Wi-Fi connection waits while it's on").to_string() } else if !d.wifi_on { "Turn it on to see the networks around you".to_string() } else { act.map_or("Pick a network below to get online".into(), |n| {
                        [crate::i18n::tr("Connected").to_string(), crate::i18n::tr(word(n.strength)).to_string(), band_words(n), d.ip(if n.dev.is_empty() { &dev.name } else { &n.dev })].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") }) };
                    hero(p, pm, &mut y, ic, &title, &sub_t, d.wifi_on, d.wifi_on && (act.is_some() || d.hot.is_some()), true, Hit::Switch, hits);
                    if !cfg!(any(target_os = "openbsd", target_os = "freebsd")) { y += gap; y += hotspot_card(p, pm, x0, y, pw, s, d, hover, hits, paint, edge); }
                    if !d.wifi_on {
                        empty(p, pm, &mut y, "wifi_off", "Wi-Fi is off", "Turn it on and the networks around you show up here.", Some(("Turn on Wi-Fi", "wifi", Hit::TurnOn)), hits);
                    } else if d.nets.is_empty() {
                        let done = d.listed && !st.scanning;
                        empty(p, pm, &mut y, if done { "wifi_find" } else { "progress_activity" }, if done { "No networks in range" } else { "Looking for networks…" },
                            if done { "Move closer to a router, then look again." } else { "" }, done.then_some(("Scan again", "refresh", Hit::Rescan)), hits);
                    } else {
                        section(p, pm, &mut y, "Networks nearby", if st.scanning { "Looking…" } else { "Scan again" }, "refresh", Hit::Rescan, hits);
                        for n in &d.nets {
                            y += gap;
                            let opened = st.open.as_deref() == Some(n.ssid.as_str());
                            let busy = st.busy.as_deref() == Some(n.ssid.as_str());
                            let asking = st.asking && !n.active;
                            let trouble = st.error.as_ref().filter(|(e, _)| e == &n.ssid).map(|(_, m)| m.clone());
                            let login = st.asking && crate::wifilogin::asks(&n.security);
                            let extra = if opened { (if login { crate::wifilogin::height(&st.login, pw - 28.0) } else if asking { 44.0 + 8.0 + 15.0 } else { 40.0 }) + 14.0 } else { 0.0 };
                            let rh = 56.0 + extra;
                            if opened { st.open_span.set((y - top, y - top + rh)); }
                            if paint {
                                edged(pm, x0, y, pw, rh, 10.0, s, if n.active { selected } else if opened { container } else { high }, edge);
                                bubble(p, pm, x0 + 10.0, y + 10.0, 36.0, bars(n.strength), n.active, s);
                                let bad = trouble.is_some() && !opened && !busy;
                                let sub_t = if busy { "Connecting…".to_string() } else if let (true, Some(t)) = (bad, &trouble) { t.clone() } else if n.active { [crate::i18n::tr("Connected").to_string(), band_words(n)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") } else {
                                    [crate::i18n::tr(if n.saved { "Saved" } else if crate::wifilogin::asks(&n.security) { "Needs a username and password" } else if n.secure { "Needs a password" } else { "Open, no password" }).to_string(), crate::i18n::tr(word(n.strength)).to_string(), band_words(n)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") };
                                let room = (pw - 58.0 - 8.0 - 12.0 - 60.0) * s;
                                let t = cut(p, &n.ssid, 13.0 * s, 5, room);
                                p.text_k(pm, &t, (x0 + 58.0) * s, (y + 19.0) * s, 13.0 * s, text, 5);
                                let st2 = cut(p, &sub_t, 11.0 * s, 0, room);
                                p.text_k(pm, &st2, (x0 + 58.0) * s, (y + 37.0) * s, 11.0 * s, if bad { danger } else { sub }, 0);
                                let mut tx = x0 + pw - 12.0;
                                if !busy && (n.saved || n.active) {
                                    tx -= 32.0;
                                    glyph(p, pm, if opened { "expand_less" } else { "expand_more" }, tx + 16.0, y + 28.0, 20.0, sub, s);
                                    hits.push((tx, y + 12.0, 32.0, 32.0, Hit::Expand(n.ssid.clone())));
                                    tx -= 4.0;
                                }
                                if busy { glyph(p, pm, "progress_activity", tx - 10.0, y + 28.0, 20.0, accent, s); }
                                else if n.active { glyph_f(p, pm, "check_circle", tx - 10.0, y + 28.0, 20.0, accent, s, true); }
                                else if n.secure && !n.saved { glyph(p, pm, "lock", tx - 9.0, y + 28.0, 18.0, sub, s); }
                                // (the whole row, but for its arrow when it has one: the lock beside an
                                // unsaved network was a spot that did nothing (#433))
                                hits.push((x0, y, if !busy && (n.saved || n.active) { pw - 50.0 } else { pw }, 56.0, Hit::Row(n.ssid.clone())));
                                // opened: the password asked for, or its details and what to do
                                if opened {
                                    let (px, py, pw2) = (x0 + 14.0, y + 58.0, pw - 28.0);
                                    if login {
                                        crate::wifilogin::draw(p, pm, px, py, pw2, s, &st.login, &st.pw, st.reveal, busy, trouble.as_deref(), hover, hits);
                                    } else if asking {
                                        let label = if busy { "Connecting…" } else { "Connect" };
                                        let lw = p.width_k(label, 13.0 * s, 5) / s;
                                        let bw = (lw + 32.0).max(96.0);
                                        let fw = pw2 - bw - 8.0;
                                        let fe = if trouble.is_some() { danger } else { accent };
                                        Painter::pill(pm, px * s, py * s, fw * s, 44.0 * s, 10.0 * s, fe);
                                        Painter::pill(pm, (px + 2.0) * s, (py + 2.0) * s, (fw - 4.0) * s, 40.0 * s, 8.0 * s, high);
                                        glyph(p, pm, "key", px + 14.0 + 9.0, py + 22.0, 18.0, sub, s);
                                        let shown = if st.pw.is_empty() { None } else if st.reveal { Some(st.pw.clone()) } else { Some("•".repeat(st.pw.chars().count())) };
                                        let tx = px + 14.0 + 18.0 + 10.0;
                                        // (each letter or dot arrives as it's typed: typed.rs. Shown or hidden, they're different fields: no letters turning into dots one by one)
                                        let tid = crate::draw::mid("typed-wifi", st.reveal as usize);
                                        let end = if paint { p.typed(pm, tid, shown.as_deref().unwrap_or(""), tx * s, (py + 22.0) * s, 13.0 * s, text, 0) / s } else { tx };
                                        let ha = crate::typed::hint(tid, shown.is_none());
                                        if ha > 0.01 { p.text_k(pm, "Password", tx * s, (py + 22.0) * s, 13.0 * s, crate::typed::faded(sub, ha), 0); }
                                        Painter::pill(pm, (end + 1.0) * s, (py + 12.0) * s, 1.5 * s, 20.0 * s, 0.0, text);
                                        glyph(p, pm, if st.reveal { "visibility_off" } else { "visibility" }, px + fw - 6.0 - 16.0, py + 22.0, 18.0, sub, s);
                                        hits.push((px + fw - 38.0, py + 6.0, 32.0, 32.0, Hit::Eye));
                                        let min = if ["WPA", "SAE", "RSN"].iter().any(|k| n.security.contains(k)) { 8 } else { 1 };
                                        let ok = !busy && st.pw.chars().count() >= min;
                                        Painter::pill(pm, (px + fw + 8.0) * s, py * s, bw * s, 44.0 * s, 10.0 * s, alpha(accent, if ok || busy { 1.0 } else { 0.45 }));
                                        p.text_k(pm, label, (px + fw + 8.0 + (bw - lw) / 2.0) * s, (py + 22.0) * s, 13.0 * s, alpha(on_accent, if ok || busy { 1.0 } else { 0.45 }), 5);
                                        if ok { hits.push((px + fw + 8.0, py, bw, 44.0, Hit::Connect(n.ssid.clone()))); }
                                        let note = trouble.clone().unwrap_or_else(|| if !st.pw.is_empty() && st.pw.chars().count() < min { crate::i18n::trf("At least {} characters", &[&(min)]) } else { "Enter connects  ·  Esc cancels".into() });
                                        p.text_k(pm, &note, (px + 4.0) * s, (py + 44.0 + 8.0 + 7.0) * s, 11.0 * s, if trouble.is_some() { danger } else { sub }, 0);
                                    } else {
                                        let info = [if n.security.is_empty() { crate::i18n::tr("No password").to_string() } else { n.security.clone() }, crate::i18n::trf("{}% signal", &[&n.strength]), if n.active { d.ip(if n.dev.is_empty() { &dev.name } else { &n.dev }) } else { String::new() }]
                                            .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
                                        let mut bx = px + pw2;
                                        let mut buttons: Vec<(&str, &str, bool, Hit)> = Vec::new();
                                        if !n.active { buttons.push(("Connect", "", true, Hit::Connect(n.ssid.clone()))); }
                                        // (OpenBSD: joining and leaving are root's (ifconfig); shown, not changed)
                                        if n.active && !cfg!(any(target_os = "openbsd", target_os = "freebsd")) { buttons.push(("Disconnect", "link_off", false, Hit::Disconnect)); }
                                        if n.saved && crate::wifilogin::asks(&n.security) { buttons.push(("Change login", "person", false, Hit::Relogin(n.ssid.clone()))); }
                                        if n.saved { buttons.push(("Forget", "delete", false, Hit::Forget(if n.uuid.is_empty() { n.ssid.clone() } else { n.uuid.clone() }))); }
                                        for (label, ic, primary, hit) in buttons {
                                            let lw = p.width_k(label, 13.0 * s, 5) / s;
                                            let iw = if ic.is_empty() { 0.0 } else { 24.0 };
                                            let bw = (iw + lw + 32.0).max(96.0);
                                            bx -= bw;
                                            Painter::pill(pm, bx * s, py * s, bw * s, 40.0 * s, 10.0 * s, if primary { accent } else { control });
                                            let ix = bx + (bw - (iw + lw)) / 2.0;
                                            if !ic.is_empty() { glyph(p, pm, ic, ix + 9.0, py + 20.0, 18.0, if primary { on_accent } else { text }, s); }
                                            p.text_k(pm, label, (ix + iw) * s, (py + 20.0) * s, 13.0 * s, if primary { on_accent } else { text }, 5);
                                            hits.push((bx, py, bw, 40.0, hit));
                                            bx -= 8.0;
                                        }
                                        // (as much of it as the buttons leave room for)
                                        let info = cut(p, &info, 13.0 * s, 0, (bx - px - 8.0).max(0.0) * s);
                                        p.text_k(pm, &info, (px + 4.0) * s, (py + 20.0) * s, 13.0 * s, sub, 0);
                                    }
                                }
                            }
                            y += rh;
                        }
                    }
                }
            }
        }
        1 => {
            let eth: Vec<&Dev> = d.devices.iter().filter(|x| x.kind == "ethernet").collect();
            if eth.is_empty() { empty(p, pm, &mut y, "lan", "No wired adapter", "Plug in an Ethernet adapter and it shows up here.", None, hits); }
            for e in eth {
                let title = if e.conn.is_empty() { "Ethernet".to_string() } else { e.conn.clone() };
                let sub_t = [state_word(&e.state), e.name.clone(), if e.state == "connected" { d.ip(&e.name) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
                let on = e.state == "connected";
                hero(p, pm, &mut y, "lan", &title, &sub_t, on, on, e.state != "unavailable", Hit::Wired(e.name.clone(), !on), hits);
            }
        }
        _ if !d.bt_read => empty(p, pm, &mut y, "progress_activity", "Looking…", "", None, hits),
        _ => {
            if !d.bt_adapter { empty(p, pm, &mut y, "bluetooth_disabled", "No Bluetooth here", "This computer has no Bluetooth adapter, or its service isn't running.", None, hits); }
            else {
                let con: Vec<&Bt> = d.bt.iter().filter(|b| b.connected).collect();
                let ic = if !d.bt_on { "bluetooth_disabled" } else if con.is_empty() { "bluetooth" } else { "bluetooth_connected" };
                let title = if !d.bt_on { "Bluetooth is off".to_string() } else if con.is_empty() { "Bluetooth is on".into() } else { con.iter().map(|b| if b.name.is_empty() { b.addr.clone() } else { b.name.clone() }).collect::<Vec<_>>().join(", ") };
                let sub_t = if !d.bt_on { "Turn it on to use your headphones, mouse or controller" } else if con.is_empty() { "Pick a device below, or scan for a new one" } else { "Connected" };
                hero(p, pm, &mut y, ic, &title, sub_t, d.bt_on, d.bt_on && !con.is_empty(), true, Hit::BtSwitch, hits);
                if !d.bt_on { empty(p, pm, &mut y, "bluetooth_disabled", "Bluetooth is off", "Turn it on to connect headphones, a mouse or a controller.", Some(("Turn on Bluetooth", "bluetooth", Hit::BtSwitch)), hits); }
                else if !d.bt.is_empty() {
                    let on = discovering();
                    section(p, pm, &mut y, "Devices", if on { "Looking… click to stop" } else if discover_failed() { "Couldn't look: try again" } else { "Find new devices" }, if on { "progress_activity" } else { "bluetooth_searching" }, Hit::Discover, hits);
                    for b in &d.bt {
                        y += gap;
                        if paint {
                            Painter::pill(pm, x0 * s, y * s, pw * s, 56.0 * s, 10.0 * s, if b.connected { selected } else { high });
                            let ic = if b.icon.contains("audio") { "headphones" } else if b.icon.contains("input") { "mouse" } else { "devices" };
                            bubble(p, pm, x0 + 10.0, y + 10.0, 36.0, ic, b.connected, s);
                            let name = if b.name.is_empty() { &b.addr } else { &b.name };
                            p.text_k(pm, name, (x0 + 58.0) * s, (y + 19.0) * s, 13.0 * s, text, 5);
                            let sub_t = if !b.known { "Checking…".into() } else if b.connected { crate::i18n::trf("Connected{}", &[&(b.battery.map(|v| format!("  ·  {v}% battery")).unwrap_or_default())]) } else if b.paired { "Paired  ·  click to connect".into() } else { "Click to pair".into() };
                            p.text_k(pm, &sub_t, (x0 + 58.0) * s, (y + 37.0) * s, 11.0 * s, sub, 0);
                            let tr = if !b.known { "" } else if b.connected { "check_circle" } else if b.paired { "" } else { "add_link" };
                            if !tr.is_empty() { glyph(p, pm, tr, x0 + pw - 16.0 - 9.0, y + 28.0, 18.0, sub, s); }
                            hits.push((x0, y, pw, 56.0, Hit::BtRow(b.addr.clone())));
                        }
                        y += 56.0;
                    }
                    if d.bt.iter().any(|b| b.paired) {
                        y += gap + 2.0;
                        if paint {
                            let t = if st.focus.is_some() { "Enter connects  ·  Delete forgets a paired device" } else { "Right-click a paired device to forget it" };
                            let tw = p.width_k(t, 11.0 * s, 0) / s;
                            p.text_k(pm, t, (x0 + (pw - tw) / 2.0) * s, (y + 7.0) * s, 11.0 * s, sub, 0);
                        }
                        y += 14.5;
                    }
                }
            }
        }
    }
    y - top
}

/// wrapped to `room`, then evened out (the shell's Balance): the narrowest width that keeps as few lines
pub fn balanced(p: &mut Painter, t: &str, px: f32, room: f32) -> Vec<String> {
    let t = crate::i18n::tr(t);
    let first = crate::faces::wrap_pub(p, t, px, room, 0);
    if first.len() < 2 { return first; }
    let (mut lo, mut hi) = (room * 0.3, room);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if crate::faces::wrap_pub(p, t, px, mid, 0).len() <= first.len() { hi = mid; } else { lo = mid; }
    }
    crate::faces::wrap_pub(p, t, px, hi, 0)
}

/// OpenBSD's ifconfig: the network cards (ethernet, wifi: the ones with a "media:" line), their
/// state, the network a Wi-Fi card is on (as the one Wi-Fi net, "active"), and their addresses
pub fn ifconfig_read(text: &str) -> (Vec<Dev>, Vec<(String, String)>, Vec<Net>) {
    let (mut devs, mut ips, mut nets) = (Vec::new(), Vec::new(), Vec::new());
    let mut cur: Option<(String, String, bool, String, u32, Option<String>)> = None; // name, kind, active, ssid, signal, ip
    let done = |c: Option<(String, String, bool, String, u32, Option<String>)>, devs: &mut Vec<Dev>, ips: &mut Vec<(String, String)>, nets: &mut Vec<Net>| {
        let Some((name, kind, active, ssid, signal, ip)) = c else { return };
        if kind.is_empty() { return; }
        let on = active && (kind != "wifi" || !ssid.is_empty());
        if let Some(ip) = ip { ips.push((name.clone(), ip)); }
        if kind == "wifi" && on { nets.push(Net { ssid: ssid.clone(), strength: signal, secure: true, security: String::new(), active: true, saved: false, ..Default::default() }); }
        devs.push(Dev { name, kind, state: if on { "connected" } else { "disconnected" }.into(), conn: if on { ssid } else { String::new() } });
    };
    for l in text.lines() {
        if !l.starts_with(char::is_whitespace) {
            done(cur.take(), &mut devs, &mut ips, &mut nets);
            let Some((name, _)) = l.split_once(':') else { continue };
            cur = Some((name.to_string(), String::new(), false, String::new(), 0, None));
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        let l = l.trim();
        if let Some(m) = l.strip_prefix("media: ") {
            c.1 = if m.starts_with("IEEE802.11") { "wifi" } else if m.starts_with("Ethernet") { "ethernet" } else { "" }.into();
        } else if let Some(st) = l.strip_prefix("status: ") {
            c.2 = st == "active";
        } else if let Some(w) = l.strip_prefix("ieee80211: ") {
            let words: Vec<&str> = w.split_whitespace().collect();
            // ("join home chan 6 … 64%", or "nwid home …"; a name with spaces comes quoted)
            if let Some(i) = words.iter().position(|x| *x == "join" || *x == "nwid") {
                let rest = words[i + 1..].join(" ");
                c.3 = if let Some(q) = rest.strip_prefix('"') { q.split('"').next().unwrap_or("").to_string() } else { words.get(i + 1).unwrap_or(&"").to_string() };
            }
            c.4 = words.iter().find_map(|x| x.strip_suffix('%').and_then(|n| n.parse().ok())).or_else(|| words.iter().find_map(|x| x.strip_suffix("dBm").and_then(|n| n.parse::<i32>().ok()).map(|d| ((d + 100) * 2).clamp(0, 100) as u32))).unwrap_or(0);
        } else if let Some(a) = l.strip_prefix("inet ") {
            if c.5.is_none() { c.5 = a.split_whitespace().next().map(String::from); }
        }
    }
    done(cur.take(), &mut devs, &mut ips, &mut nets);
    (devs, ips, nets)
}

#[cfg(test)]
mod ifconfig_tests {
    #[test]
    fn openbsd_cards_and_their_networks() {
        let t = "lo0: flags=2008049<UP,LOOPBACK,RUNNING,MULTICAST,LRO> mtu 32768\n\tindex 4 priority 0 llprio 3\n\tgroups: lo\n\tinet 127.0.0.1 netmask 0xff000000\n\
em0: flags=8843<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST> mtu 1500\n\tlladdr 52:54:00:12:34:56\n\tmedia: Ethernet autoselect (1000baseT full-duplex)\n\tstatus: active\n\tinet 10.0.2.15 netmask 0xffffff00 broadcast 10.0.2.255\n\
iwm0: flags=808843<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST,AUTOCONF4> mtu 1500\n\tgroups: wlan egress\n\tmedia: IEEE802.11 autoselect (HT-MCS7 mode 11n)\n\tstatus: active\n\tieee80211: join \"My Home\" chan 6 bssid 00:11:22:33:44:55 64% wpakey wpaprotos wpa2\n\tinet 192.168.1.5 netmask 0xffffff00\n\
iwx0: flags=8802<BROADCAST,SIMPLEX,MULTICAST> mtu 1500\n\tmedia: IEEE802.11 autoselect\n\tstatus: no network\n\tieee80211: nwid \"\"\n\
pflog0: flags=141<UP,RUNNING,PROMISC> mtu 33136\n\tgroups: pflog\n";
        let (d, ips, nets) = super::ifconfig_read(t);
        let k: Vec<(&str, &str, &str, &str)> = d.iter().map(|v| (v.name.as_str(), v.kind.as_str(), v.state.as_str(), v.conn.as_str())).collect();
        assert_eq!(k, vec![("em0", "ethernet", "connected", ""), ("iwm0", "wifi", "connected", "My Home"), ("iwx0", "wifi", "disconnected", "")]);
        assert_eq!(ips, vec![("em0".to_string(), "10.0.2.15".to_string()), ("iwm0".into(), "192.168.1.5".into())]);
        assert_eq!(nets.len(), 1);
        assert_eq!((nets[0].ssid.as_str(), nets[0].strength), ("My Home", 64));
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    /// where the keys go, on the page as it's really drawn
    #[test]
    fn a_login_form_stays_in_its_row() {
        let net = |s: &str, sec: &str| Net { ssid: s.into(), security: sec.into(), secure: true, strength: 80, ..Default::default() };
        let d = Data { read: true, listed: true, wifi_on: true, devices: vec![Dev { name: "w".into(), kind: "wifi".into(), state: "disconnected".into(), conn: String::new() }], nets: vec![net("Campus", "WPA2 802.1X"), net("Home", "WPA2")], ..Default::default() };
        for more in [false, true] {
            let mut st = State { open: Some("Campus".into()), asking: true, pw: "x".into(), login: crate::wifilogin::Login::new("Campus"), ..Default::default() };
            st.login.user = "me".into();
            st.login.more = more;
            let l = spots(&d, &st);
            let at = |h: &Hit| l.iter().find(|t| &t.4 == h).map(|t| (t.1, t.1 + t.3));
            let (go, next) = (at(&Hit::Connect("Campus".into())).unwrap(), at(&Hit::Row("Home".into())).unwrap());
            assert!(go.1 + 6.0 < next.0, "{more}: {go:?} {next:?}");
            assert_eq!(at(&Hit::Login(crate::wifilogin::Press::Way(0))).is_some(), more);
            assert!(at(&Hit::Eye).is_some());
        }
    }
    fn spots(d: &Data, st: &State) -> Vec<Spot> {
        let (mut p, mut pm, mut out) = (Painter::new(), tiny_skia::Pixmap::new(480, 900).unwrap(), Vec::new());
        draw(&mut p, &mut pm.as_mut(), 0.0, 1.0, 440.0, d, st, None, &mut out, true, st.tab as f32);
        out
    }
    fn walk(l: &[Spot], from: Option<Hit>, steps: &[Step]) -> Option<Hit> { let mut at = from; for s in steps { at = step(l, at.as_ref(), *s).or(at); } at }

    #[test]
    fn the_keys_go_everywhere() {
        use Step::*;
        let bt = |a: &str, paired| Bt { addr: a.into(), name: a.into(), known: true, paired, ..Default::default() };
        let d = Data { bt_read: true, bt_adapter: true, bt_on: true, bt: vec![bt("A", true), bt("B", false), bt("C", false)], ..Default::default() };
        let l = spots(&d, &State { tab: 2, ..Default::default() });
        // (the first press: the first device; up from it: finding new ones, then the switch)
        assert_eq!(walk(&l, None, &[Down]), Some(Hit::BtRow("A".into())));
        assert_eq!(walk(&l, None, &[Down, Down, Down, Down]), Some(Hit::BtRow("C".into())));
        assert_eq!(walk(&l, None, &[Down, Up]), Some(Hit::Discover));
        assert_eq!(walk(&l, None, &[Down, Up, Up, Up]), Some(Hit::BtSwitch));
        assert_eq!(step(&l, Some(&Hit::BtRow("A".into())), Right), None);
        assert_eq!(walk(&l, None, &[Last, Next]), Some(Hit::BtSwitch));
        // Wi-Fi: a saved network's arrow beside it, its buttons under it once it's opened
        let net = |s: &str, active, saved| Net { ssid: s.into(), strength: 70, secure: true, security: "WPA2".into(), active, saved, ..Default::default() };
        let d = Data { read: true, listed: true, wifi_on: true, devices: vec![Dev { name: "wlan0".into(), kind: "wifi".into(), state: "connected".into(), conn: "home".into() }], nets: vec![net("home", true, true), net("cafe", false, false)], ..Default::default() };
        let l = spots(&d, &State::default());
        let row = |s: &str| Some(Hit::Row(s.into()));
        assert_eq!(walk(&l, None, &[Down]), row("home"));
        assert_eq!(walk(&l, None, &[Down, Right]), Some(Hit::Expand("home".into())));
        assert_eq!(walk(&l, None, &[Down, Right, Down]), row("cafe"));
        assert_eq!(walk(&l, None, &[Down, Down, Up]), row("home"));
        let l = spots(&d, &State { open: Some("home".into()), ..Default::default() });
        assert!(matches!(walk(&l, None, &[Down, Down]), Some(Hit::Forget(_))) , "{:?}", walk(&l, None, &[Down, Down]));
        assert_eq!(walk(&l, None, &[Down, Down, Right]), Some(Hit::Disconnect));
        assert_eq!(walk(&l, None, &[Down, Down, Down]), row("cafe"));
        // (a cable's switch is the same one after it's been used)
        assert!(same(&Hit::Wired("eth0".into(), true), &Hit::Wired("eth0".into(), false)));
        // (nothing there: nowhere to go)
        assert_eq!(walk(&spots(&Data::default(), &State::default()), None, &[Down, Next, Up]), None);
    }
}

#[cfg(test)]
mod band_tests {
    use super::*;
    #[test]
    fn bands_from_nmcli() {
        assert_eq!(band_of("2437 MHz"), "2.4");
        assert_eq!(band_of("5805 MHz"), "5");
        assert_eq!(band_of("6115 MHz"), "6");
        assert_eq!(band_of(""), "");
        let n = Net { ssid: "CASTELLON".into(), band: "5".into(), chan: "161".into(), also: vec!["2.4".into(), "5".into()], ..Default::default() };
        let w = band_words(&n);
        assert!(w.starts_with("5 GHz") && w.contains("161") && w.contains("2.4 GHz"), "{w}");
    }
}
