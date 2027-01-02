//! The control center's data: the volume and the microphone (wpctl), the media playing
//! (playerctl), Wi-Fi (nmcli), Bluetooth, the power profile and (on Hyprland) the keyboard layout,
//! read on a thread only while it's open; and what it does, off the main thread. (cc.rs draws it.)

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;

pub const OPEN_MS: f32 = 170.0;
pub const CLOSE_MS: f32 = 120.0;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Data {
    pub volume: f32,
    pub muted: bool,
    /// (playing, title, artist)
    pub media: Option<(bool, String, String)>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub mic: f32,
    pub mic_muted: bool,
    /// the power profile (the power profile daemon, over D-Bus), the keyboard layout's name
    pub profile: String,
    /// the power modes this PC has (empty: not told, so all of them)
    pub profiles: Vec<String>,
    pub layout: String,
}

/// a command's answer, given up on after a second (bluetoothctl with no Bluetooth waits for good)
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    // (not installed: nothing started. The BSDs have no nmcli or powerprofilesctl, and each
    // opening of the quick menu started both to find that out)
    if !crate::launcher::on_path(cmd) { return None; }
    let mut child = crate::reap::plain_words(&mut Command::new(cmd)).args(args).stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let mut out = String::new();
                use std::io::Read;
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return st.success().then(|| out.trim().to_string());
            }
            Ok(None) if start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(15)),
            _ => { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
}

fn read() -> Data {
    let mut d = Data::default();
    if crate::audio::backend() != crate::audio::Backend::Wp {
        if let Some((v, m)) = crate::audio::get(false) { d.volume = v; d.muted = m; }
    } else if let Some(v) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        d.volume = v.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        d.muted = v.contains("MUTED");
    }
    // (none without a player on the bus: playerctl not run to say so)
    if crate::bus::players_there() == Some(false) {} else if let Some(m) = { let pa = player_args(); let mut a: Vec<&str> = pa.iter().map(String::as_str).collect(); a.extend(["metadata", "--format", "{{status}}\t{{title}}\t{{artist}}"]); run("playerctl", &a) } {
        let p: Vec<&str> = m.splitn(3, '\t').collect();
        if p.len() == 3 && !p[1].is_empty() { d.media = Some((p[0] == "Playing", crate::i18n::theirs(p[1]), crate::i18n::theirs(p[2]))); }
    }
    if crate::audio::backend() != crate::audio::Backend::Wp {
        if let Some((v, m)) = crate::audio::get(true) { d.mic = v; d.mic_muted = m; }
    } else if let Some(v) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]) {
        d.mic = v.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        d.mic_muted = v.contains("MUTED");
    }
    d.layout = if crate::hypr::here() {
        run("hyprctl", &["devices", "-j"]).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v["keyboards"].as_array()?.iter().find(|k| k["main"].as_bool() == Some(true)).or(v["keyboards"].as_array()?.first()).and_then(|k| k["active_keymap"].as_str().map(String::from)))
            .unwrap_or_default()
    } else {
        // (niri's: from its event stream, in the app)
        String::new()
    };
    d.wifi = wifi_on();
    d.bluetooth = bluetooth_on();
    // (last: the ones above can take a second each, and this one's picked right here)
    d.profiles = profiles_here();
    d.profile = profile_read();
    d
}

/// whether Bluetooth is on (None: this PC has none)
fn bluetooth_on() -> Option<bool> {
    let adapter = std::fs::read_dir("/sys/class/bluetooth").map(|mut d| d.next().is_some()).unwrap_or(false);
    if !adapter { None } else { run("bluetoothctl", &["show"]) }.filter(|s| s.contains("Powered:")).map(|s| s.contains("Powered: yes"))
}
fn wifi_on() -> Option<bool> { crate::bus::wifi_on().or_else(|| run("nmcli", &["-t", "radio", "wifi"]).map(|s| s == "enabled")) }

/// a radio or the power mode switched by a key: what it is now, for the control center, and in words
pub struct Flip { pub wifi: Option<bool>, pub bluetooth: Option<bool>, pub profile: Option<String>, pub said: String, pub icon: &'static str }
type Told = Box<dyn Fn(Flip) + Send>;
/// where a flip is told (the main loop)
pub static FLIPPED: std::sync::OnceLock<std::sync::Mutex<Told>> = std::sync::OnceLock::new();

/// Wi-Fi, Bluetooth, airplane mode or the next power mode, switched from what it is now: asked here,
/// the control center reads it only while it's open. One at a time, so two presses are there and back
pub fn flip(what: &str) {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let what = what.to_string();
    std::thread::spawn(move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let f = flipped(&what, wifi_on, bluetooth_on, |on, bt| {
            let word = |b: bool| (if b { "on" } else { "off" }).to_string();
            let mut c = if bt { Command::new("bluetoothctl") } else { Command::new("nmcli") };
            if bt { c.args(["power", &word(on)]); } else { c.args(["radio", "wifi", &word(on)]); }
            let _ = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }, || (profiles_here(), profile_get()));
        if let Some(tell) = FLIPPED.get() { tell.lock().unwrap_or_else(|e| e.into_inner())(f); }
    });
}
fn flipped(what: &str, wifi: impl Fn() -> Option<bool>, bt: impl Fn() -> Option<bool>, set: impl Fn(bool, bool), power: impl Fn() -> (Vec<String>, String)) -> Flip {
    use crate::i18n::tr;
    let said = |name: &str, on: Option<bool>| format!("{} · {}", tr(name), tr(match on { Some(true) => "On", Some(false) => "Off", None => "Not on this computer" }));
    let none = Flip { wifi: None, bluetooth: None, profile: None, said: String::new(), icon: "wifi" };
    match what {
        "wifi" => { let on = wifi().map(|o| !o); if let Some(on) = on { set(on, false); } Flip { wifi: on, said: said("Wi-Fi", on), icon: if on == Some(true) { "wifi" } else { "wifi_off" }, ..none } }
        "bluetooth" => { let on = bt().map(|o| !o); if let Some(on) = on { set(on, true); } Flip { bluetooth: on, said: said("Bluetooth", on), icon: if on == Some(true) { "bluetooth" } else { "bluetooth_disabled" }, ..none } }
        "airplane" => {
            // (everything off, or back on: as the control center's tile)
            let (w, b) = (wifi(), bt());
            let air = (w.is_some() || b.is_some()).then(|| w == Some(true) || b == Some(true));
            if let Some(air) = air { if w.is_some() { set(!air, false); } if b.is_some() { set(!air, true); } }
            Flip { wifi: w.and(air).map(|a| !a), bluetooth: b.and(air).map(|a| !a), said: said("Airplane mode", air), icon: if air == Some(true) { "airplanemode_active" } else { "airplanemode_inactive" }, ..none }
        }
        _ => {
            let (here, now) = power();
            if now.is_empty() { return Flip { said: said("Power mode", None), icon: "balance", ..none }; }
            let to = profile_next(&here, &now);
            Flip { profile: Some(to.into()), said: tr(match to { "performance" => "Performance", "power-saver" => "Power saver", _ => "Balanced" }).into(), icon: match to { "performance" => "bolt", "power-saver" => "energy_savings_leaf", _ => "balance" }, ..none }
        }
    }
}

/// the hub's data, read now and every second while `open` stays true
pub fn watch(tx: Sender<Data>, open: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        while open.load(Ordering::Relaxed) {
            if tx.send(read()).is_err() { return; }
            for _ in 0..10 { if !open.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
        }
    });
}

/// something done (off the main thread: the panel never waits on a command)
/// the player picked on the Media page (its playerctl name; empty: playerctl's own pick). Every
/// control and what's read follow it: the player button did nothing, and with two players the
/// controls went to whichever playerctl chose (#153)
pub static PLAYER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// `--player=…` for playerctl when one is picked
pub fn player_args() -> Vec<String> {
    PLAYER.lock().ok().filter(|p| !p.is_empty()).map(|p| vec![format!("--player={}", *p)]).unwrap_or_default()
}

/// playerctl, aimed at the picked player
pub fn playerctl() -> Command { let mut c = Command::new("playerctl"); c.args(player_args()); c }

/// the next player there is picked (round, back to the first); its name
pub fn player_next() -> Option<String> {
    let l = Command::new("playerctl").arg("-l").output().ok().filter(|o| o.status.success())?;
    let all: Vec<String> = String::from_utf8_lossy(&l.stdout).lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if all.is_empty() { return None; }
    let mut p = PLAYER.lock().ok()?;
    let i = all.iter().position(|x| *x == *p).map_or(if all.len() > 1 { 1 } else { 0 }, |i| (i + 1) % all.len());
    *p = all[i].clone();
    Some(p.clone())
}

/// playerctl aimed at one player (the dock's player's, #62), whatever the Media page picked; off the
/// main thread
pub fn act_on(player: &str, args: &[&str]) {
    if player.is_empty() { return; }
    let mut a = vec![format!("--player={player}")];
    a.extend(args.iter().map(|x| x.to_string()));
    std::thread::spawn(move || tell_player(&a));
}

pub fn act(cmd: &'static str, args: Vec<String>) {
    let args = if cmd == "playerctl" { let mut a = player_args(); a.extend(args); a } else { args };
    // (no PipeWire: the volume words done on the sound here, sndio's or PulseAudio's)
    if cmd == "wpctl" && crate::audio::backend() != crate::audio::Backend::Wp {
        if let Some(a) = crate::audio::from_wpctl(&args) { std::thread::spawn(move || crate::audio::act(a)); }
        return;
    }
    if cmd == "playerctl" { std::thread::spawn(move || tell_player(&args)); return; }
    std::thread::spawn(move || { let _ = Command::new(cmd).args(&args).status(); });
}

/// playerctl told something, and waited for. A player that has nothing before this song (the first
/// of a list, a radio) refuses "previous", and the back button did nothing: the song starts over then,
/// as it does in the players themselves
fn tell_player(args: &[String]) {
    let run = |a: &[String]| Command::new("playerctl").args(a).stdin(std::process::Stdio::null()).output().is_ok_and(|o| o.status.success());
    if run(args) { return; }
    if let Some(a) = start_over(args) { run(&a); }
}
/// what's asked instead of a "previous" that was refused
fn start_over(args: &[String]) -> Option<Vec<String>> {
    let (last, before) = args.split_last()?;
    (last == "previous").then(|| before.iter().cloned().chain(["position".to_string(), "0".to_string()]).collect())
}
#[cfg(test)]
mod back_tests {
    #[test]
    fn a_refused_previous_starts_the_song_over() {
        let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(super::start_over(&v(&["--player=x", "previous"])), Some(v(&["--player=x", "position", "0"])));
        assert_eq!(super::start_over(&v(&["previous"])), Some(v(&["position", "0"])));
        assert_eq!(super::start_over(&v(&["next"])), None);
        assert_eq!(super::start_over(&[]), None);
    }
}

/// the power profile daemon's D-Bus service: power-profiles-daemon's (its new name and its old) or
/// Fedora's tuned-ppd, which has the same interface but no powerprofilesctl
const PPD: [(&str, &str); 2] = [
    ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];

fn ppd_props(conn: &zbus::blocking::Connection, name: &'static str, path: &'static str) -> Option<zbus::blocking::fdo::PropertiesProxy<'static>> {
    zbus::blocking::fdo::PropertiesProxy::builder(conn).destination(name).ok()?.path(path).ok()?.build().ok()
}

/// the power profile now ("power-saver", "balanced", "performance"; "" without a daemon)
pub fn profile_get() -> String {
    if let Some(conn) = crate::bus::system() {
        for (name, path) in PPD {
            let Some(p) = ppd_props(&conn, name, path) else { continue };
            let Ok(iface) = zbus::names::InterfaceName::try_from(name) else { continue };
            if let Ok(v) = p.get(iface, "ActiveProfile") {
                if let Ok(t) = String::try_from(v) { return t; }
            }
        }
    }
    run("powerprofilesctl", &["get"]).unwrap_or_default()
}

/// every power mode there can be, in the order they're shown
pub const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];

/// the modes this PC's daemon offers (empty: it can't be told). Performance is there only when the
/// processor's driver or the firmware has it: asked for anyway it was refused, and the menu flipped
/// back to the mode before
pub fn profiles_here() -> Vec<String> {
    if let Some(conn) = crate::bus::system() {
        for (name, path) in PPD {
            let Some(p) = ppd_props(&conn, name, path) else { continue };
            let Ok(iface) = zbus::names::InterfaceName::try_from(name) else { continue };
            let Ok(v) = p.get(iface, "Profiles") else { continue };
            let Ok(l) = Vec::<std::collections::HashMap<String, zbus::zvariant::OwnedValue>>::try_from(v) else { continue };
            let l: Vec<String> = l.into_iter().filter_map(|mut m| String::try_from(m.remove("Profile")?).ok()).collect();
            if !l.is_empty() { return l; }
        }
    }
    run("powerprofilesctl", &["list"]).map(|t| profiles_listed(&t)).unwrap_or_default()
}

/// the modes in what `powerprofilesctl list` prints ("* balanced:", their details further in)
fn profiles_listed(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim().trim_start_matches("* ").strip_suffix(':')).filter(|n| PROFILES.contains(n)).map(String::from).collect()
}

/// can `profile` be picked here? (`here`: what the PC has; empty, everything)
pub fn profile_has(here: &[String], profile: &str) -> bool { here.is_empty() || here.iter().any(|p| p == profile) }

/// the mode after `now` among those the PC has
pub fn profile_next(here: &[String], now: &str) -> &'static str {
    let at = PROFILES.iter().position(|p| *p == now).map_or(0, |i| i + 1);
    (0..3).map(|k| PROFILES[(at + k) % 3]).find(|p| profile_has(here, p)).unwrap_or("balanced")
}

/// the profile last asked for and which asking it was, while it's on its way (None: it's in)
static ASKED: std::sync::Mutex<(u64, Option<String>)> = std::sync::Mutex::new((0, None));

/// what a reading begun at asking `since` says the profile is: one asked for while (or after) it
/// was read is the truer. The look a second behind put the old one back for a moment after a
/// click, and the next click went on from that one
fn profile_said(read: String, since: u64) -> String {
    let g = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    match &g.1 { Some(want) => want.clone(), None if g.0 != since => String::new(), None => read }
}

/// the profile now, for the control center (empty while it can't be told: asked again)
fn profile_read() -> String {
    for _ in 0..3 {
        let since = ASKED.lock().unwrap_or_else(|e| e.into_inner()).0;
        let said = profile_said(profile_get(), since);
        if !said.is_empty() { return said; }
    }
    String::new()
}

/// the power profile set (on a thread of its own, one at a time: of clicks in a row the last one
/// counts). Not taken: said, and what it really is shows again
pub fn profile_set(profile: String) {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let me = { let mut g = ASKED.lock().unwrap_or_else(|e| e.into_inner()); g.0 += 1; g.1 = Some(profile.clone()); g.0 };
    std::thread::spawn(move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        if ASKED.lock().unwrap_or_else(|e| e.into_inner()).0 != me { return; }
        let why = profile_put(&profile).err();
        {
            let mut g = ASKED.lock().unwrap_or_else(|e| e.into_inner());
            if g.0 != me { return; }
            // (a reading under way now is of before)
            *g = (me + 1, None);
        }
        if let Some(why) = why {
            eprintln!("monolith-bar: the power profile wasn't set to {profile}: {why}");
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("The power mode wasn't changed"), &crate::secure::cap(why.to_string(), 160)]).spawn());
        }
    });
}

fn profile_put(profile: &str) -> Result<(), String> {
    let mut why = String::new();
    match zbus::blocking::Connection::system() {
        Ok(conn) => for (name, path) in PPD {
            let Some(p) = ppd_props(&conn, name, path) else { continue };
            let Ok(iface) = zbus::names::InterfaceName::try_from(name) else { continue };
            match p.set(iface, "ActiveProfile", zbus::zvariant::Value::from(profile)) {
                Ok(()) => return Ok(()),
                // (the first one's answer: the second is the same service's old name)
                Err(e) => if why.is_empty() { why = e.to_string(); },
            }
        },
        Err(e) => why = e.to_string(),
    }
    if crate::launcher::on_path("powerprofilesctl") {
        match crate::reap::plain_words(&mut Command::new("powerprofilesctl")).args(["set", profile]).output() {
            Ok(o) if o.status.success() => return Ok(()),
            Ok(o) => { let e = String::from_utf8_lossy(&o.stderr).trim().to_string(); if !e.is_empty() { why = e.lines().last().unwrap_or("").to_string(); } }
            Err(e) => why = e.to_string(),
        }
    }
    Err(why)
}

/// what's blurred behind a box as the style draws it: round corners, or Cyberpunk's: square, the
/// bottom right one cut straight across (#144: round under it, the blur was missing in the corners)
pub fn blur_rects(w: i32, h: i32, r: i32) -> Vec<(i32, i32, i32, i32)> {
    let Some(cut) = crate::draw::cut_now(r as f32, w as f32, h as f32) else { return round_rects(w, h, r) };
    cut_rects(w, h, cut)
}

/// a square box with its bottom right corner cut off, `cut` along each side
fn cut_rects(w: i32, h: i32, cut: f32) -> Vec<(i32, i32, i32, i32)> {
    let c = (cut.ceil() as i32).min(h).max(0);
    let mut out = vec![(0, 0, w, h - c)];
    // (a row at a time, under the cut's edge by a pixel, as the round ones are)
    out.extend((0..c).filter_map(|y| { let wide = w - (cut - (c - y) as f32 + 0.5).ceil().max(0.0) as i32 - 1; (wide > 0).then_some((0, h - c + y, wide, 1)) }));
    out
}

/// a box with round corners as rectangles, whatever the style (a dial, a ring)
pub fn round_rects(w: i32, h: i32, r: i32) -> Vec<(i32, i32, i32, i32)> {
    // (continuous corners run just inside a circle of radius r towards the sides: the blur's own
    // round corner 2 px rounder stays under them, as the shell's SmoothRect.blurRadius)
    let r = if r >= 4 && crate::draw::look().smooth > 0.01 { r + 2 } else { r };
    let r = r.max(0).min(w / 2).min(h / 2);
    let mut out = vec![(0, r, w, h - 2 * r)];
    // (rows as far in as each other are one piece: Bedrock draws so many for a window, no more)
    let mut run: Option<(i32, i32, i32)> = None;
    let mut put = |run: &mut Option<(i32, i32, i32)>| if let Some((inset, y, n)) = run.take() {
        out.push((inset, y, w - 2 * inset, n));
        out.push((inset, h - y - n, w - 2 * inset, n));
    };
    // (a row at a time, each as far in as the round corner is there, and a pixel more so the
    // blur stays under the corner's soft edge: in six steps it stood out round it as stairs)
    for y in 0..r {
        let dy = r as f32 - y as f32 - 0.5;
        let inset = (r as f32 - ((r * r) as f32 - dy * dy).max(0.0).sqrt()).ceil() as i32 + 1;
        if w - 2 * inset <= 0 { continue; }
        match &mut run {
            Some((i, _, n)) if *i == inset => *n += 1,
            _ => { put(&mut run); run = Some((inset, y, 1)); }
        }
    }
    put(&mut run);
    out
}

#[cfg(test)]
mod tests {
    /// Cyberpunk's menus are square with the bottom right corner cut: so is the blur behind them,
    /// each row of it under the menu's own edge, never past it, and never more than 2 px short (#144)
    #[test]
    fn the_blur_has_the_cut_corner() {
        for (w, h, cut) in [(900, 600, 18.0f32), (300, 48, 11.52), (120, 40, 9.0), (60, 30, 4.2)] {
            let rects = super::cut_rects(w, h, cut);
            for y in 0..h {
                let row: Vec<_> = rects.iter().filter(|q| y >= q.1 && y < q.1 + q.3).collect();
                let edge = (w as f32).min(w as f32 + h as f32 - cut - (y as f32 + 0.5));
                assert_eq!((row.len(), row[0].0), (1, 0), "{w}x{h} row {y}");
                let end = row[0].2 as f32;
                assert!(end <= edge + 0.01 && end >= edge - 3.0, "{w}x{h} row {y}: {end} against {edge}");
            }
        }
        assert_eq!(super::round_rects(40, 40, 20).iter().filter(|q| q.1 == 0).count(), 1);
        assert!(super::round_rects(40, 40, 20).iter().any(|q| q.1 == 0 && q.0 > 8), "a dial stays round");
    }

    /// a reading from before a click never puts the old profile back
    #[test]
    fn a_picked_profile_outlives_older_readings() {
        let put = |g: u64, w: Option<&str>| *super::ASKED.lock().unwrap() = (g, w.map(String::from));
        put(4, None);
        assert_eq!(super::profile_said("balanced".into(), 4), "balanced");
        put(5, Some("power-saver"));
        assert_eq!(super::profile_said("balanced".into(), 4), "power-saver");
        assert_eq!(super::profile_said("balanced".into(), 5), "power-saver");
        // (in: one read before that isn't believed, one after is)
        put(6, None);
        assert_eq!(super::profile_said("balanced".into(), 5), "");
        assert_eq!(super::profile_said("power-saver".into(), 6), "power-saver");
        put(0, None);
    }


    /// a PC without Performance: never offered, never the next one
    #[test]
    fn only_the_modes_the_pc_has() {
        let two = super::profiles_listed("* balanced:\n    CpuDriver:\tplaceholder\n\n  power-saver:\n    CpuDriver:\tplaceholder\n    Degraded:   no\n");
        assert_eq!(two, ["balanced", "power-saver"]);
        assert!(!super::profile_has(&two, "performance") && super::profile_has(&two, "balanced") && super::profile_has(&[], "performance"));
        assert_eq!((super::profile_next(&two, "power-saver"), super::profile_next(&two, "balanced")), ("balanced", "power-saver"));
        assert_eq!((super::profile_next(&[], "balanced"), super::profile_next(&[], "performance")), ("performance", "power-saver"));
        // (one on the bus says the same as the command)
        if let Some(l) = super::run("powerprofilesctl", &["list"]) {
            let (mut a, mut b) = (super::profiles_here(), super::profiles_listed(&l));
            a.sort(); b.sort(); assert_eq!(a, b);
        }
    }

    /// the D-Bus reading agrees with powerprofilesctl (where there's a daemon)
    #[test]
    fn profile_matches_cli() {
        let Some(cli) = super::run("powerprofilesctl", &["get"]) else { return };
        assert_eq!(super::profile_get(), cli);
    }
}

#[cfg(test)]
mod flip_tests {
    use super::*;
    #[test]
    fn a_key_flips_what_there_is() {
        let done = std::sync::Mutex::new(Vec::new());
        let go = |what: &str, w: Option<bool>, b: Option<bool>| { let f = flipped(what, || w, || b, |on, bt| done.lock().unwrap().push((on, bt)), || (vec!["balanced".into(), "power-saver".into()], "balanced".into())); (f.wifi, f.bluetooth, f.profile, std::mem::take(&mut *done.lock().unwrap())) };
        assert_eq!(go("wifi", Some(true), None), (Some(false), None, None, vec![(false, false)]));
        assert_eq!(go("bluetooth", Some(true), None), (None, None, None, vec![]));
        // (one on: all off; nothing on: what there is, on)
        assert_eq!(go("airplane", Some(false), Some(true)), (Some(false), Some(false), None, vec![(false, false), (false, true)]));
        assert_eq!(go("airplane", Some(false), None), (Some(true), None, None, vec![(true, false)]));
        assert_eq!(go("power-mode", None, None), (None, None, Some("power-saver".into()), vec![]));
    }
}
