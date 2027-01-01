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
        // (a line for each thing: its value is all after the first colon. nmcli leaves the colons in it
        // as they are here, and a MAC or an IPv6 address was its first two letters)
        let (key, v) = l.split_once(':').unwrap_or((l, ""));
        let v = v.replace("\\:", ":");
        if key == "GENERAL.DEVICE" { if !v.is_empty() { all.push((v, Facts::default())); } continue; }
        let Some((dev, f)) = all.last_mut() else { continue };
        let bare = || v.split('/').next().unwrap_or("").to_string();
        match key.split('[').next().unwrap_or("") {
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
    #[cfg(feature = "locktest")]
    { d.bt_adapter |= std::env::var_os("MONOLITH_TEST_BT").is_some(); }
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
pub struct State { pub tab: usize, pub open: Option<String>, pub asking: bool, pub pw: String, pub login: crate::wifilogin::Login, pub reveal: bool, pub seen: bool, pub busy: Option<String>, pub error: Option<(String, String)>, pub scanning: bool, pub discovering: bool,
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

thread_local! { static CARDS: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) }; }
/// drawn as the newer control center has it (its cards from `x` on) while what's returned is held
pub fn card_look(x: f32) -> CardLook { CARDS.set(Some(x)); CardLook }
pub struct CardLook;
impl Drop for CardLook { fn drop(&mut self) { CARDS.set(None); } }
thread_local! { static PINGS: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// how long an answer takes (ms; under 0: none came), the newest last
pub fn pings(l: &[f32]) { PINGS.with(|p| { let mut p = p.borrow_mut(); p.clear(); p.extend_from_slice(l); }); }

/// a small label with a line round it; how wide
#[allow(clippy::too_many_arguments)]
fn tag(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, lit: bool, s: f32) -> f32 {
    let (text, accent) = (p.colors.text, p.colors.accent);
    let w = p.width_k(t, 9.5 * s, 5) / s + 14.0;
    crate::draw::capped(crate::draw::theme_corner(17.0, 2.0) * s, || edged(pm, x, mid - 8.5, w, 17.0, 8.5, s, if lit { alpha(accent, 0.26) } else { alpha(text, 0.05) }, if lit { alpha(accent, 0.55) } else { alpha(text, 0.18) }));
    p.text_k(pm, t, (x + 7.0) * s, mid * s, 9.5 * s, if lit { text } else { alpha(text, 0.75) }, 5);
    w
}
/// how strong it is as four bars
fn strength(pm: &mut PixmapMut, x: f32, foot: f32, v: u32, s: f32, col: Color, off: Color) {
    let lit = if v > 75 { 4 } else if v > 50 { 3 } else if v > 25 { 2 } else { 1 };
    for i in 0..4 { let h = 4.0 + i as f32 * 3.0; Painter::pill_plain(pm, (x + i as f32 * 5.0) * s, (foot - h) * s, 3.0 * s, h * s, 1.2 * s, if i < lit { col } else { off }); }
}
/// what NetworkManager's per cent is in the radio's own measure, about (it makes it from that)
fn dbm(v: u32) -> String { format!("≈ −{} dBm", 100 - (v.min(100) / 2)) }
fn quality(v: u32) -> &'static str { if v > 75 { "Excellent" } else if v > 50 { "Good" } else if v > 25 { "Fair" } else { "Weak" } }

/// the three tabs of the newer look, each with how many there are
#[allow(clippy::too_many_arguments)]
pub fn tabs(p: &mut Painter, pm: &mut PixmapMut, y: f32, s: f32, pw: f32, d: &Data, st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, at: f32) {
    let Some(x0) = CARDS.get() else { return };
    let (text, accent) = (p.colors.text, p.colors.accent);
    let well = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { crate::cc::hublook::card_edge(text, p.colors.hair) } };
    crate::draw::capped(crate::draw::theme_corner(44.0, 4.0) * s, || edged(pm, x0, y, pw, 44.0, 16.0, s, well, edge));
    let seg = (pw - 8.0) / 3.0;
    crate::draw::capped(crate::draw::theme_corner(36.0, 2.0) * s, || edged(pm, x0 + 4.0 + seg * at, y + 4.0, seg, 36.0, 12.0, s, alpha(accent, 0.28), alpha(accent, 0.6)));
    let n = [d.nets.len(), d.devices.iter().filter(|x| x.kind == "ethernet").count(), d.bt.iter().filter(|b| b.connected).count()];
    for (i, (ic, label)) in [("wifi", "Wi-Fi"), ("lan", "Ethernet"), ("bluetooth", "Bluetooth")].iter().enumerate() {
        let on = i == st.tab;
        if hover == Some(&Hit::Tab(i)) && !on { Painter::pill(pm, (x0 + 4.0 + seg * i as f32) * s, (y + 4.0) * s, seg * s, 36.0 * s, 12.0 * s, alpha(text, 0.06)); }
        let c = n[i].to_string();
        let (lw, cw) = (p.width_k(label, 13.0 * s, 5) / s, p.width_k(&c, 9.5 * s, 5) / s + 14.0);
        let cx = x0 + 4.0 + seg * i as f32 + (seg - (24.0 + lw + 8.0 + cw)) / 2.0;
        glyph_f(p, pm, ic, cx + 9.0, y + 22.0, 17.0, text, s, on);
        p.text_k(pm, label, (cx + 24.0) * s, (y + 22.0) * s, 13.0 * s, text, 5);
        tag(p, pm, &c, cx + 24.0 + lw + 8.0, y + 22.0, on, s);
        hits.push((x0 + 4.0 + seg * i as f32, y + 4.0, seg, 36.0, Hit::Tab(i)));
    }
}

/// the newer look's own card for the network you're on: what it is, your address behind the eye,
/// how well it's heard, how quick the internet answers, the switch
#[allow(clippy::too_many_arguments)]
fn on_now(p: &mut Painter, pm: &mut PixmapMut, (x, y, w): (f32, f32, f32), s: f32, n: &Net, ip: &str, on: bool, st: &State, hover: Option<&Hit>, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let (text, accent) = (p.colors.text, p.colors.accent);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let (well, control) = (p.colors.m("surface_container", (5, 5, 5), 1.0), p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { crate::cc::hublook::card_edge(text, p.colors.hair) } };
    let h = NOW_H;
    crate::draw::capped(crate::draw::theme_corner(h, 8.0) * s, || edged(pm, x, y, w, h, 18.0, s, crate::draw::lerp(well, accent, 0.07), edge));
    let mid = y + h / 2.0;
    crate::draw::capped(crate::draw::theme_corner(48.0, 2.0) * s, || edged(pm, x + 15.0, mid - 24.0, 48.0, 48.0, 14.0, s, alpha(accent, 0.30), alpha(accent, 0.6)));
    glyph_f(p, pm, bars(n.strength), x + 39.0, mid, 25.0, text, s, true);
    let tx = x + 77.0;
    let room = 238.0;
    let up = crate::i18n::tr("Connected").to_string();
    let uw = p.width_k(&up, 9.5 * s, 5) / s + 14.0;
    let t = cut(p, &n.ssid, 16.0 * s, 5, (room - uw - 8.0) * s);
    let nw = p.width_k(&t, 16.0 * s, 5) / s;
    p.text_k(pm, &t, tx * s, (y + 29.0) * s, 16.0 * s, text, 5);
    tag(p, pm, &up, tx + nw + 8.0, y + 29.0, true, s);
    let what = [if n.security.is_empty() { crate::i18n::tr("No password").to_string() } else { n.security.clone() }, band_words(n)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
    let what = cut(p, &what, 12.0 * s, 0, room * s);
    p.text_k(pm, &what, tx * s, (y + 53.0) * s, 12.0 * s, sub, 0);
    // (your address: dots till the eye is pressed)
    if !ip.is_empty() {
        let t = cut(p, &format!("IP {}", if st.seen { ip } else { crate::netdrop::DOTS }), 11.0 * s, 5, (room - 34.0) * s);
        let iw = p.width_k(&t, 11.0 * s, 5) / s + 40.0;
        let hot = hover == Some(&Hit::See);
        crate::draw::capped(crate::draw::theme_corner(24.0, 2.0) * s, || edged(pm, tx, y + 66.0, iw, 24.0, 12.0, s, alpha(text, if hot { 0.12 } else { 0.05 }), alpha(text, 0.22)));
        p.text_k(pm, &t, (tx + 10.0) * s, (y + 78.0) * s, 11.0 * s, text, 5);
        glyph(p, pm, if st.seen { "visibility_off" } else { "visibility" }, tx + iw - 16.0, y + 78.0, 14.0, if hot { text } else { sub }, s);
        hits.push((tx, y + 64.0, iw, 28.0, Hit::See));
    }
    // how well it's heard
    let (rx, d) = (tx + room + 34.0, 60.0);
    crate::cc::hublook::art::ring_part(pm, (rx, mid), d / 2.0 - 2.5, 0.0, 360.0, 5.0, s, control);
    let v = crate::cc::hublook::net::go("strength", n.strength.min(100) as f32 / 100.0, 500.0);
    crate::cc::hublook::art::ring_part(pm, (rx, mid), d / 2.0 - 2.5, 150.0, 240.0 * v, 5.0, s, accent);
    let t = format!("{}%", n.strength);
    let tw = p.width_k(&t, 13.0 * s, 5) / s;
    p.text_k(pm, &t, (rx - tw / 2.0) * s, mid * s, 13.0 * s, text, 5);
    let qx = rx + d / 2.0 + 11.0;
    let t = cut(p, crate::i18n::tr(quality(n.strength)), 12.5 * s, 5, 74.0 * s);
    p.text_k(pm, &t, qx * s, (mid - 20.0) * s, 12.5 * s, text, 5);
    strength(pm, qx, mid + 7.0, n.strength, s, accent, control);
    p.text_k(pm, &dbm(n.strength), qx * s, (mid + 21.0) * s, 9.5 * s, sub, 0);
    // how quick the internet answers
    let (lw, lh) = (124.0, 82.0);
    let lx = x + w - 15.0 - 52.0 - 13.0 - lw;
    let ly = mid - lh / 2.0;
    crate::draw::capped(crate::draw::theme_corner(lh, 4.0) * s, || edged(pm, lx, ly, lw, lh, 11.0, s, alpha(p.colors.m("surface_container_high", (26, 26, 26), 1.0), 0.75), edge));
    let l = PINGS.with(|p| p.borrow().clone());
    let last = l.last().copied();
    crate::cc::caps(p, pm, "Latency", lx + 10.0, ly + 14.0, lw - 20.0, s, sub);
    let most = l.iter().copied().fold(1.0f32, f32::max) * 1.3;
    crate::cc::hublook::art::graph(pm, &l.iter().rev().take(24).rev().map(|t| (t / most).max(0.0)).collect::<Vec<_>>(), (lx + 10.0, ly + 24.0, lw - 20.0, 28.0), s, accent);
    let t = match last { None => "…".to_string(), Some(t) if t < 0.0 => crate::i18n::tr("Offline").to_string(), Some(t) => format!("{} ms", t.round()) };
    p.text_k(pm, &t, (lx + 10.0) * s, (ly + 67.0) * s, 12.5 * s, text, 5);
    if n.rate > 0 { let t = format!("{} Mb/s", n.rate); let rw = p.width_k(&t, 9.5 * s, 0) / s; p.text_k(pm, &t, (lx + lw - 10.0 - rw) * s, (ly + 67.5) * s, 9.5 * s, sub, 0); }
    crate::cc::hublook::net::flip(p, pm, "wifi", x + w - 15.0 - 52.0, mid - 16.0, on, s);
    hits.push((x + w - 67.0, mid - 16.0, 52.0, 32.0, Hit::Switch));
}
const NOW_H: f32 = 106.0;

/// what's gone to by the keyboard, ringed. `top`: the page's top as drawn (scrolled)
pub fn ring(p: &Painter, pm: &mut PixmapMut, st: &State, top: f32, pw: f32, s: f32) {
    let l = st.spots.borrow();
    let Some(t) = st.focus.as_ref().and_then(|f| l.iter().find(|t| same(&t.4, f))) else { return };
    // (typing a password: its field shows where the keys go)
    if st.asking && st.open.is_some() { return; }
    // (the newer look: a network's row is as wide as it's drawn, its button says the same)
    let t = if CARDS.get().is_some() { l.iter().filter(|x| same(&x.4, &t.4)).max_by(|a, b| a.2.total_cmp(&b.2)).unwrap_or(t) } else { t };
    // (a row whole, its arrow too; around a button, a little off it: it may be the ring's colour)
    let row = matches!(t.4, Hit::Row(_) | Hit::BtRow(_));
    let (w, o) = (if row && CARDS.get().is_none() { pw } else { t.2 }, if row { 0.0 } else { 4.0 });
    let r = if t.3 <= 32.0 { t.3 / 2.0 } else { 10.0 } + o;
    Painter::ring_plain(pm, (t.0 - o) * s, (top + t.1 - o) * s, (w + 2.0 * o) * s, (t.3 + 2.0 * o) * s, r * s, 2.0 * s, p.colors.accent);
}

thread_local! { static BT_ASKED: std::cell::RefCell<Option<(String, bool, std::time::Instant)>> = const { std::cell::RefCell::new(None) }; }
/// a Bluetooth device asked to connect or leave (`was`: what it was then)
pub fn bt_ask(addr: &str, was: bool) { BT_ASKED.with(|b| *b.borrow_mut() = Some((addr.to_string(), was, std::time::Instant::now()))); }
/// it's still on its way (given up on after a while)
fn bt_asked(addr: &str, now: bool) -> bool { BT_ASKED.with(|b| b.borrow().as_ref().is_some_and(|b| b.0 == addr && b.1 == now && b.2.elapsed().as_secs() < 12)) }

/// what was asked for with a switch (Wi-Fi, Bluetooth, a cable's adapter), and when: a reading made
/// before it took hold doesn't push the switch back for a moment
static ASKED: std::sync::Mutex<Vec<(String, bool, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
pub fn ask(what: &str, on: bool, tx: Sender<Data>) {
    if let Ok(mut a) = ASKED.lock() { a.retain(|t| t.0 != what); a.push((what.to_string(), on, std::time::Instant::now())); }
    soon(tx);
}
fn just_on(what: &str) -> bool { ASKED.lock().is_ok_and(|a| a.iter().any(|t| t.0 == what && t.1 && t.2.elapsed().as_millis() < 2500)) }
/// looked at again soon, not only at the next round
pub fn soon(tx: Sender<Data>) {
    std::thread::spawn(move || for ms in [700, 1300, 2000] { std::thread::sleep(Duration::from_millis(ms)); let _ = tx.send(read_now()); });
}
/// the switches of a reading as they were asked for, for as long as that can take
pub fn as_asked(d: &mut Data) {
    let Ok(mut l) = ASKED.lock() else { return };
    l.retain(|(what, on, at)| {
        let on = *on;
        if at.elapsed().as_millis() > 4500 { return false; }
        match what.as_str() {
            "wifi" => { if d.wifi_on != on { d.wifi_on = on; if !on { d.nets.clear(); } } if on && d.nets.is_empty() { d.listed = false; } true }
            "bt" => { if d.bt_adapter { d.bt_on = on; if !on { d.bt.clear(); } } true }
            dev => { if let Some(e) = d.devices.iter_mut().find(|e| e.name == dev) { if (e.state == "connected") != on { e.state = if on { "connecting" } else { "deactivating" }.into(); } } true }
        }
    });
}

/// what the page is about now: a change of it glides (hubnet.rs)
pub fn said(d: &Data, st: &State, scroll: i32, x: i32, y: i32) -> crate::cc::hublook::net::Said {
    use std::fmt::Write;
    let mut t = String::new();
    let _ = write!(t, "{} {} {} {:?} {} {:?} ", d.read, d.failed, d.listed, st.open, st.asking, st.busy);
    let on = match st.tab {
        0 => { let _ = write!(t, "{} {:?} {} {:?}", d.wifi_on, d.hot.as_ref().map(|h| &h.ssid), crate::hotspot::busy(), st.error); for n in &d.nets { let _ = write!(t, "|{} {} {}", n.ssid, n.active, n.saved); } d.wifi_on as usize + d.hot.is_some() as usize }
        1 => { let l: Vec<_> = d.devices.iter().filter(|x| x.kind == "ethernet").collect(); for e in &l { let _ = write!(t, "|{} {} {}", e.name, e.state, e.conn); } l.iter().filter(|e| e.state == "connected").count() }
        _ => { let _ = write!(t, "{} {} {}", d.bt_read, d.bt_adapter, d.bt_on); for b in &d.bt { let _ = write!(t, "|{} {} {} {}", b.addr, b.connected, b.paired, bt_asked(&b.addr, b.connected)); } d.bt_on as usize }
    };
    crate::cc::hublook::net::Said { tab: st.tab, at: (scroll, x, y), words: t, on, looking: if st.tab == 0 { st.scanning } else { discovering() } }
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
pub enum Hit { Tab(usize), Switch, /** your address seen, or dots again */ See, Rescan, Row(String), Expand(String), Eye, Connect(String), Forget(String), Disconnect, Wired(String, bool), BtRow(String), BtSwitch, Discover, TurnOn, Hot(bool), HotNew, HotGet,
    /// the form of a network that logs you in (wifilogin.rs), and the saved login to be another
    Login(crate::wifilogin::Press), Relogin(String) }

/// connecting (on a thread): nmcli's code and what it said
/// The password goes to nmcli on its input (`--ask`: its own prompt, answered here), never on
/// its command line: a command line is there for every user of the computer to read (ps) for as
/// long as the program runs, up to the 45 seconds a connection may take
pub fn connect(ssid: &str, pw: &str) -> (i32, String) {
    // (its words read by `trouble`: in English whatever the session's language)
    if pw.is_empty() {
        let o = crate::reap::plain_words(&mut Command::new("nmcli")).args(["-w", "45", "dev", "wifi", "connect", ssid]).output();
        return match o { Ok(o) => (o.status.code().unwrap_or(1), String::from_utf8_lossy(&o.stderr).to_string()), Err(e) => (1, e.to_string()) };
    }
    // (a saved one of that name: out of the way first, or nmcli would use it again with its old
    // password; kept in mind, and put back when the new password doesn't work. One typed wrong cost
    // you the password that was saved)
    let gone = || { let _ = crate::reap::plain_words(&mut Command::new("sh")).args(["-c", "if [ \"$(nmcli -g connection.type connection show id \"$1\" 2>/dev/null)\" = 802-11-wireless ]; then nmcli connection delete id \"$1\" >/dev/null 2>&1; fi", "sh", ssid])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(); };
    let before = crate::wifilogin::saved(ssid);
    gone();
    let r = connect_new(ssid, pw);
    if r.0 != 0 { gone(); crate::wifilogin::put_back(before); }
    r
}
fn connect_new(ssid: &str, pw: &str) -> (i32, String) {
    use std::io::Write;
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
        t if t.starts_with("connecting") => crate::i18n::tr("Connecting…").into(), "deactivating" => crate::i18n::tr("Turning off…").into(),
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
    if CARDS.get().is_some() { crate::cc::hublook::net::flip(p, pm, "hot", tx, y + 12.0, d.hot.is_some() != busy, s); } else { toggle(p, pm, tx, y + 12.0, d.hot.is_some() != busy, s); }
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
    let cards = CARDS.get();
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else if cards.is_some() { crate::cc::hublook::card_edge(text, p.colors.hair) } else { tiny_skia::Color::TRANSPARENT } };
    let x0 = cards.unwrap_or(11.0);
    use crate::cc::hublook::net as hn;
    let mut y = top;
    let gap = if cards.is_some() { 10.0 } else { 8.0 };
    // the tabs
    if cards.is_some() { for i in 0..3 { hits.push((x0 + 4.0 + (pw - 8.0) / 3.0 * i as f32, y + 4.0, (pw - 8.0) / 3.0, 36.0, Hit::Tab(i))); } }
    else if paint {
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
    let hero = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, ic: &str, title: &str, sub_t: &str, ip: &str, on: bool, lit: bool, switchable: bool, hit: Hit, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        *y += gap;
        if paint {
            edged(pm, x0, *y, pw, 84.0, 16.0, s, if cards.is_some() { crate::draw::lerp(container, accent, if lit { 0.07 } else { 0.0 }) } else if lit { selected } else { container }, edge);
            bubble(p, pm, x0 + 16.0, *y + 16.0, 52.0, ic, lit, s);
            let room = (pw - 16.0 - 52.0 - 14.0 - 14.0 - if switchable { 52.0 + 18.0 } else { 0.0 }) * s;
            let t = cut(p, title, 16.0 * s, 5, room);
            let has_sub = !sub_t.is_empty();
            p.text_k(pm, &t, (x0 + 82.0) * s, (*y + if has_sub { 32.0 } else { 42.0 }) * s, 16.0 * s, text, 5);
            // (your address at its end: dots till the eye beside it is pressed)
            // (asked for, it's there whole: what else the line says makes room for it, the last of it first)
            let mut before = sub_t;
            if st.seen && !ip.is_empty() {
                while p.width_k(&format!("{before}  ·  {ip}"), 13.0 * s, 0) > room - 26.0 * s { let Some((a, _)) = before.rsplit_once("  ·  ") else { break }; before = a; }
            }
            let whole = if ip.is_empty() { sub_t.to_string() } else { format!("{before}  ·  {}", if st.seen { ip } else { crate::netdrop::DOTS }) };
            if has_sub {
                let st2 = cut(p, &whole, 13.0 * s, 0, room - if ip.is_empty() { 0.0 } else { 26.0 * s });
                p.text_k(pm, &st2, (x0 + 82.0) * s, (*y + 54.0) * s, 13.0 * s, sub, 0);
                if !ip.is_empty() {
                    let ex = x0 + 82.0 + p.width_k(&st2, 13.0 * s, 0) / s + 16.0;
                    glyph(p, pm, if st.seen { "visibility_off" } else { "visibility" }, ex, *y + 54.0, 16.0, if hover == Some(&Hit::See) { text } else { sub }, s);
                    hits.push((ex - 14.0, *y + 40.0, 28.0, 28.0, Hit::See));
                }
            }
            let whose = match &hit { Hit::Wired(n, _) => format!("eth {n}"), Hit::BtSwitch => "bt".to_string(), _ => "wifi".to_string() };
            if cards.is_some() { hn::piece(if whose == "wifi" { "hero".to_string() } else { format!("hero {whose}") }, *y, 84.0, None, false); }
            if switchable { if cards.is_some() { hn::flip(p, pm, &whose, x0 + pw - 18.0 - 52.0, *y + 26.0, on, s); } else { toggle(p, pm, x0 + pw - 18.0 - 52.0, *y + 26.0, on, s); } hits.push((x0 + pw - 18.0 - 52.0, *y + 26.0, 52.0, 32.0, hit)); }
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
            if cards.is_some() { hn::piece(format!("empty {title}"), *y, h, None, false); }
            if cards.is_some() && ic == "progress_activity" { hn::spin(hn::Spin { id: "wait", icon: "progress_activity", cx, cy: cy + 34.0, px: 32.0, col: sub, on: true }); }
            else { glyph(p, pm, ic, cx, cy + 34.0, 32.0, sub, s); }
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
            if cards.is_some() { hn::piece("section", *y, 32.0, None, false); }
            if cards.is_some() && ic == "progress_activity" { hn::spin(hn::Spin { id: "find", icon: "progress_activity", cx: bx + 10.0 + hw + 6.0 + 9.0, cy: *y + 16.0, px: 18.0, col: sub, on: true }); }
            else { glyph(p, pm, ic, bx + 10.0 + hw + 6.0 + 9.0, *y + 16.0, 18.0, sub, s); }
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
                        [crate::i18n::tr("Connected").to_string(), crate::i18n::tr(word(n.strength)).to_string(), band_words(n)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") }) };
                    let ip = act.filter(|_| d.wifi_on && d.hot.is_none()).map_or(String::new(), |n| d.ip(if n.dev.is_empty() { &dev.name } else { &n.dev }));
                    if let (Some(n), true) = (act.filter(|_| d.wifi_on && d.hot.is_none()), cards.is_some()) {
                        y += gap;
                        if paint { hn::piece("hero", y, NOW_H, None, false); on_now(p, pm, (x0, y, pw), s, n, &ip, d.wifi_on, st, hover, hits); }
                        y += NOW_H;
                    } else { hero(p, pm, &mut y, ic, &title, &sub_t, &ip, d.wifi_on, d.wifi_on && (act.is_some() || d.hot.is_some()), true, Hit::Switch, hits); }
                    if !cfg!(any(target_os = "openbsd", target_os = "freebsd")) { y += gap; let h = hotspot_card(p, pm, x0, y, pw, s, d, hover, hits, paint, edge); if paint && cards.is_some() { hn::piece("hot", y, h, None, false); } y += h; }
                    if !d.wifi_on {
                        empty(p, pm, &mut y, "wifi_off", "Wi-Fi is off", "Turn it on and the networks around you show up here.", Some(("Turn on Wi-Fi", "wifi", Hit::TurnOn)), hits);
                    } else if d.nets.is_empty() {
                        let done = d.listed && !st.scanning;
                        empty(p, pm, &mut y, if done { "wifi_find" } else { "progress_activity" }, if done { "No networks in range" } else { "Looking for networks…" },
                            if done { "Move closer to a router, then look again." } else { "" }, done.then_some(("Scan again", "refresh", Hit::Rescan)), hits);
                    } else {
                        // (the newer look: all of them in one card, as tall as they come out)
                        let (rx, rw, rgap) = if cards.is_some() { (x0 + 12.0, pw - 24.0, 6.0) } else { (x0, pw, gap) };
                        if cards.is_some() {
                            let open = d.nets.iter().find(|n| st.open.as_deref() == Some(n.ssid.as_str())).map_or(0.0, |n| {
                                let asking = st.asking && !n.active;
                                (if asking && crate::wifilogin::asks(&n.security) { crate::wifilogin::height(&st.login, rw - 28.0) } else if asking { 44.0 + 8.0 + 15.0 } else { 40.0 }) + 14.0
                            });
                            let all = 48.0 + d.nets.len() as f32 * (56.0 + rgap) + open + 10.0 - rgap;
                            y += gap;
                            if paint {
                                crate::draw::capped(crate::draw::theme_corner(all, 8.0) * s, || edged(pm, x0, y, pw, all, 18.0, s, container, edge));
                                glyph(p, pm, "wifi", x0 + 22.0, y + 24.0, 15.0, accent, s);
                                crate::cc::caps_px(p, pm, "Networks nearby", x0 + 36.0, y + 24.0, pw * 0.5, 11.0, s, text);
                                let t = crate::i18n::tr(if st.scanning { "Looking…" } else { "Scan again" }).to_string();
                                let tw = p.width_k(&t, 11.0 * s, 0) / s;
                                let bx = x0 + pw - 12.0 - tw - 40.0;
                                if hover == Some(&Hit::Rescan) { Painter::pill(pm, bx * s, (y + 10.0) * s, (tw + 40.0) * s, 28.0 * s, 10.0 * s, alpha(text, 0.08)); }
                                p.text_k(pm, &t, (bx + 10.0) * s, (y + 24.0) * s, 11.0 * s, sub, 0);
                                hn::piece("list", y, all, Some(44.0), false);
                                hn::spin(hn::Spin { id: "scan", icon: "refresh", cx: bx + tw + 25.0, cy: y + 24.0, px: 16.0, col: sub, on: st.scanning });
                                hn::sweep(x0 + 14.0, y + 43.5, pw - 28.0, st.scanning, accent);
                                hits.push((bx, y + 10.0, tw + 40.0, 28.0, Hit::Rescan));
                                let c = d.nets.len().to_string();
                                let cw = p.width_k(&c, 9.5 * s, 5) / s + 14.0;
                                tag(p, pm, &c, bx - cw - 6.0, y + 24.0, false, s);
                            }
                            y += 48.0 - rgap;
                        } else { section(p, pm, &mut y, "Networks nearby", if st.scanning { "Looking…" } else { "Scan again" }, "refresh", Hit::Rescan, hits); }
                        for n in &d.nets {
                            y += rgap;
                            let opened = st.open.as_deref() == Some(n.ssid.as_str());
                            let busy = st.busy.as_deref() == Some(n.ssid.as_str());
                            let asking = st.asking && !n.active;
                            let trouble = st.error.as_ref().filter(|(e, _)| e == &n.ssid).map(|(_, m)| m.clone());
                            let login = st.asking && crate::wifilogin::asks(&n.security);
                            let extra = if opened { (if login { crate::wifilogin::height(&st.login, rw - 28.0) } else if asking { 44.0 + 8.0 + 15.0 } else { 40.0 }) + 14.0 } else { 0.0 };
                            let rh = 56.0 + extra;
                            if opened { st.open_span.set((y - top, y - top + rh)); }
                            if paint && cards.is_some() { hn::piece(format!("net {}", n.ssid), y, rh, None, true); }
                            if paint {
                                if cards.is_some() { crate::draw::capped(crate::draw::theme_corner(56.0, 4.0) * s, || edged(pm, rx, y, rw, rh, 12.0, s, if n.active { crate::draw::lerp(high, accent, 0.12) } else if hover == Some(&Hit::Row(n.ssid.clone())) { crate::draw::lerp(high, text, 0.05) } else { alpha(high, 0.75) }, if n.active { accent } else { edge })); }
                                else { edged(pm, x0, y, pw, rh, 10.0, s, if n.active { selected } else if opened { container } else { high }, edge); }
                                bubble(p, pm, rx + 10.0, y + 10.0, 36.0, bars(n.strength), n.active, s);
                                let bad = trouble.is_some() && !opened && !busy;
                                let sub_t = if busy { "Connecting…".to_string() } else if let (true, Some(t)) = (bad, &trouble) { t.clone() } else if n.active { [crate::i18n::tr("Connected").to_string(), band_words(n)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") } else {
                                    [crate::i18n::tr(if n.saved { "Saved" } else if crate::wifilogin::asks(&n.security) { "Needs a username and password" } else if n.secure { "Needs a password" } else { "Open, no password" }).to_string(), crate::i18n::tr(word(n.strength)).to_string(), band_words(n)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ") };
                                if cards.is_some() {
                                    // (at its end: the arrow for what's known, the button that joins or leaves)
                                    let mut tx = rx + rw - 10.0;
                                    if !busy && (n.saved || n.active) {
                                        tx -= 30.0;
                                        glyph(p, pm, if opened { "expand_less" } else { "expand_more" }, tx + 15.0, y + 28.0, 19.0, sub, s);
                                        hits.push((tx, y + 12.0, 30.0, 32.0, Hit::Expand(n.ssid.clone())));
                                        tx -= 4.0;
                                    }
                                    let leaves = n.active && !cfg!(any(target_os = "openbsd", target_os = "freebsd"));
                                    if busy { hn::spin(hn::Spin { id: "join", icon: "progress_activity", cx: tx - 14.0, cy: y + 28.0, px: 20.0, col: accent, on: true }); tx -= 30.0; }
                                    else if (leaves || !n.active) && !(opened && asking) {
                                        let label = crate::i18n::tr(if n.active { "Disconnect" } else { "Connect" }).to_string();
                                        let bw = p.width_k(&label, 11.0 * s, 5) / s + 22.0;
                                        let hit = if n.active { Hit::Disconnect } else { Hit::Row(n.ssid.clone()) };
                                        crate::draw::capped(crate::draw::theme_corner(28.0, 2.0) * s, || edged(pm, tx - bw, y + 14.0, bw, 28.0, 9.0, s, if n.active { accent } else { alpha(text, 0.05) }, if n.active { accent } else { alpha(text, 0.28) }));
                                        p.text_k(pm, &label, (tx - bw + 11.0) * s, (y + 28.0) * s, 11.0 * s, if n.active { on_accent } else { text }, 5);
                                        hits.push((tx - bw, y + 12.0, bw, 32.0, hit));
                                        tx -= bw + 8.0;
                                    }
                                    let nx = rx + 57.0;
                                    let mut marks: Vec<(String, bool)> = Vec::new();
                                    if n.active { marks.push((crate::i18n::tr("Connected").to_string(), true)); }
                                    if n.saved { marks.push((crate::i18n::tr("Saved").to_string(), false)); }
                                    let mw: f32 = marks.iter().map(|m| p.width_k(&m.0, 9.5 * s, 5) / s + 14.0 + 5.0).sum();
                                    let t = cut(p, &n.ssid, 13.0 * s, 5, (tx - nx - mw - 10.0) * s);
                                    p.text_k(pm, &t, nx * s, (y + 18.0) * s, 13.0 * s, text, 5);
                                    let mut mx = nx + p.width_k(&t, 13.0 * s, 5) / s + 8.0;
                                    for (t, lit) in &marks { mx += tag(p, pm, t, mx, y + 18.0, *lit, s) + 5.0; }
                                    if busy || trouble.is_some() && !opened {
                                        let t = if busy { crate::i18n::tr("Connecting…").to_string() } else { trouble.clone().unwrap_or_default() };
                                        let t = cut(p, &t, 11.0 * s, 0, (tx - nx - 6.0) * s);
                                        p.text_k(pm, &t, nx * s, (y + 39.0) * s, 11.0 * s, if busy { sub } else { danger }, 0);
                                    } else {
                                        strength(pm, nx, y + 45.0, n.strength, s, accent, control);
                                        let t = format!("{}%", n.strength);
                                        p.text_k(pm, &t, (nx + 25.0) * s, (y + 39.0) * s, 11.0 * s, text, 0);
                                        let mut mx = nx + 25.0 + p.width_k(&t, 11.0 * s, 0) / s + 7.0;
                                        let band = [n.band.clone()].into_iter().chain(n.also.iter().filter(|b| **b != n.band).cloned()).filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" + ");
                                        for t in [if band.is_empty() { String::new() } else { format!("{band} GHz") }, if n.secure { if n.security.is_empty() { crate::i18n::tr("Needs a password").to_string() } else { n.security.clone() } } else { crate::i18n::tr("Open, no password").to_string() }] {
                                            if t.is_empty() || mx + p.width_k(&t, 9.5 * s, 5) / s + 14.0 > tx - 70.0 { continue; }
                                            mx += tag(p, pm, &t, mx, y + 39.0, false, s) + 5.0;
                                        }
                                        p.text_k(pm, &dbm(n.strength), (mx + 2.0) * s, (y + 39.0) * s, 10.0 * s, sub, 0);
                                    }
                                    hits.push((rx, y, rw, 56.0, Hit::Row(n.ssid.clone())));
                                } else {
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
                                }
                                // opened: the password asked for, or its details and what to do
                                if opened {
                                    let (px, py, pw2) = (rx + 14.0, y + 58.0, rw - 28.0);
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
                                        let info = [if n.security.is_empty() { crate::i18n::tr("No password").to_string() } else { n.security.clone() }, crate::i18n::trf("{}% signal", &[&n.strength]), if n.active && st.seen { d.ip(if n.dev.is_empty() { &dev.name } else { &n.dev }) } else { String::new() }]
                                            .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
                                        let mut bx = px + pw2;
                                        let mut buttons: Vec<(&str, &str, bool, Hit)> = Vec::new();
                                        if !n.active && cards.is_none() { buttons.push(("Connect", "", true, Hit::Connect(n.ssid.clone()))); }
                                        // (OpenBSD: joining and leaving are root's (ifconfig); shown, not changed)
                                        if n.active && cards.is_none() && !cfg!(any(target_os = "openbsd", target_os = "freebsd")) { buttons.push(("Disconnect", "link_off", false, Hit::Disconnect)); }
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
                        if cards.is_some() { y += 10.0; }
                    }
                }
            }
        }
        1 => {
            let eth: Vec<&Dev> = d.devices.iter().filter(|x| x.kind == "ethernet").collect();
            if eth.is_empty() { empty(p, pm, &mut y, "lan", "No wired adapter", "Plug in an Ethernet adapter and it shows up here.", None, hits); }
            for e in eth {
                let title = if e.conn.is_empty() { "Ethernet".to_string() } else { e.conn.clone() };
                let sub_t = [state_word(&e.state), e.name.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
                let on = e.state == "connected";
                // (asked for and on its way: the switch is there already)
                let going = on || e.state.starts_with("connecting");
                let ip = if on { d.ip(&e.name) } else { String::new() };
                hero(p, pm, &mut y, "lan", &title, &sub_t, &ip, going, on, e.state != "unavailable", Hit::Wired(e.name.clone(), !on), hits);
                if cards.is_none() || !on { continue; }
                let f = d.facts.iter().find(|f| f.0 == e.name).map(|f| f.1.clone()).unwrap_or_default();
                let hide = |t: String| if t.is_empty() { "—".to_string() } else if st.seen { t } else { crate::netdrop::DOTS.to_string() };
                let last = PINGS.with(|p| p.borrow().last().copied());
                let sets = [("lan", "The cable", vec![("Speed", if f.speed == 0 { "—".into() } else if f.speed >= 1000 { format!("{} Gb/s", (f.speed as f32 / 100.0).round() / 10.0) } else { format!("{} Mb/s", f.speed) }), ("Adapter", e.name.clone()), ("Hardware address", hide(f.mac.clone())), ("Latency", match last { None => "…".into(), Some(t) if t < 0.0 => crate::i18n::tr("Offline").to_string(), Some(t) => format!("{} ms", t.round()) })]),
                    ("language", "Addresses", vec![("IPv4", hide(d.ip(&e.name))), ("IPv6", hide(f.ip6.clone())), ("Gateway", hide(f.gateway.clone())), ("DNS", hide(f.dns.first().cloned().unwrap_or_default()))])];
                y += gap;
                let cw = (pw - gap) / 2.0;
                if paint { hn::piece(format!("facts {}", e.name), y, 168.0, None, false); for (n, (ic, name, rows)) in sets.iter().enumerate() {
                    let cx = x0 + n as f32 * (cw + gap);
                    crate::draw::capped(crate::draw::theme_corner(168.0, 8.0) * s, || edged(pm, cx, y, cw, 168.0, 18.0, s, container, edge));
                    glyph(p, pm, ic, cx + 22.0, y + 23.0, 15.0, accent, s);
                    crate::cc::caps_px(p, pm, name, cx + 36.0, y + 23.0, cw - 60.0, 11.0, s, text);
                    for (i, (k, v)) in rows.iter().enumerate() {
                        let my = y + 54.0 + i as f32 * 28.0;
                        if i > 0 { Painter::pill_plain(pm, (cx + 15.0) * s, (my - 14.0) * s, (cw - 30.0) * s, s, 0.0, alpha(text, 0.08)); }
                        let kt = cut(p, crate::i18n::tr(k), 11.5 * s, 0, (cw - 30.0) * 0.5 * s);
                        p.text_k(pm, &kt, (cx + 15.0) * s, my * s, 11.5 * s, sub, 0);
                        let kw = p.width_k(&kt, 11.5 * s, 0) / s;
                        let v = cut(p, v, 12.0 * s, 5, (cw - 42.0 - kw) * s);
                        let vw = p.width_k(&v, 12.0 * s, 5) / s;
                        p.text_k(pm, &v, (cx + cw - 15.0 - vw) * s, my * s, 12.0 * s, text, 5);
                    }
                } }
                y += 168.0;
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
                hero(p, pm, &mut y, ic, &title, sub_t, "", d.bt_on, d.bt_on && !con.is_empty(), true, Hit::BtSwitch, hits);
                if !d.bt_on { empty(p, pm, &mut y, "bluetooth_disabled", "Bluetooth is off", "Turn it on to connect headphones, a mouse or a controller.", Some(("Turn on Bluetooth", "bluetooth", Hit::BtSwitch)), hits); }
                // (just switched on, its devices not read yet)
                else if d.bt.is_empty() && cards.is_some() && just_on("bt") { empty(p, pm, &mut y, "progress_activity", "Looking…", "", None, hits); }
                else if !d.bt.is_empty() {
                    let on = discovering();
                    section(p, pm, &mut y, "Devices", if on { "Looking… click to stop" } else if discover_failed() { "Couldn't look: try again" } else { "Find new devices" }, if on { "progress_activity" } else { "bluetooth_searching" }, Hit::Discover, hits);
                    for b in &d.bt {
                        y += gap;
                        if paint {
                            if cards.is_some() { hn::piece(format!("bt {}", b.addr), y, 56.0, None, false); }
                            let asked = cards.is_some() && bt_asked(&b.addr, b.connected);
                            Painter::pill(pm, x0 * s, y * s, pw * s, 56.0 * s, 10.0 * s, if b.connected { selected } else { high });
                            let ic = if b.icon.contains("audio") { "headphones" } else if b.icon.contains("input") { "mouse" } else { "devices" };
                            bubble(p, pm, x0 + 10.0, y + 10.0, 36.0, ic, b.connected, s);
                            let name = if b.name.is_empty() { &b.addr } else { &b.name };
                            p.text_k(pm, name, (x0 + 58.0) * s, (y + 19.0) * s, 13.0 * s, text, 5);
                            let sub_t = if !b.known { "Checking…".into() } else if asked && !b.connected { "Connecting…".into() } else if b.connected { crate::i18n::trf("Connected{}", &[&(b.battery.map(|v| format!("  ·  {v}% battery")).unwrap_or_default())]) } else if b.paired { "Paired  ·  click to connect".into() } else { "Click to pair".into() };
                            p.text_k(pm, &sub_t, (x0 + 58.0) * s, (y + 37.0) * s, 11.0 * s, sub, 0);
                            let tr = if !b.known { "" } else if b.connected { "check_circle" } else if b.paired { "" } else { "add_link" };
                            if asked { hn::spin(hn::Spin { id: "pair", icon: "progress_activity", cx: x0 + pw - 16.0 - 9.0, cy: y + 28.0, px: 18.0, col: accent, on: true }); }
                            else if !tr.is_empty() { glyph(p, pm, tr, x0 + pw - 16.0 - 9.0, y + 28.0, 18.0, sub, s); }
                            hits.push((x0, y, pw, 56.0, Hit::BtRow(b.addr.clone())));
                        }
                        y += 56.0;
                    }
                    if d.bt.iter().any(|b| b.paired) {
                        y += gap + 2.0;
                        if paint {
                            if cards.is_some() { hn::piece("hint", y - 4.0, 22.0, None, false); }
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
    fn a_mac_and_an_ipv6_address_are_whole() {
        let t = "GENERAL.DEVICE:eno1\nGENERAL.HWADDR:02:00:5E:10:00:01\nCAPABILITIES.SPEED:1000 Mb/s\nIP4.ADDRESS[1]:192.0.2.5/24\nIP4.GATEWAY:192.0.2.1\nIP4.DNS[1]:192.0.2.1\nIP6.ADDRESS[1]:fe80::1/64\nIP6.ADDRESS[2]:2001:db8::5:6/64\n\nGENERAL.DEVICE:wlan0\nGENERAL.HWADDR:02\\:00\\:5E\\:10\\:00\\:02\nIP4.GATEWAY:--\n";
        let (ips, f) = super::facts_of(t);
        assert_eq!(ips, vec![("eno1".to_string(), "192.0.2.5".to_string())]);
        assert_eq!((f[0].1.mac.as_str(), f[0].1.ip6.as_str(), f[0].1.gateway.as_str(), f[0].1.speed), ("02:00:5E:10:00:01", "2001:db8::5:6", "192.0.2.1", 1000));
        assert_eq!((f[1].1.mac.as_str(), f[1].1.gateway.as_str()), ("02:00:5E:10:00:02", ""));
    }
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
