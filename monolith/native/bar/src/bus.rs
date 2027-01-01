//! The session and system D-Bus, one connection each kept for the questions asked every few
//! seconds (is a media player there, is the network up, the power profile): a new connection a
//! question was a connect, a log-in and a thread each time, and asking a program (nmcli,
//! playerctl) to say it was a whole process.

use std::sync::OnceLock;

use zbus::blocking::Connection;

pub fn system() -> Option<Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| Connection::system().ok()).clone()
}

pub fn session() -> Option<Connection> {
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    C.get_or_init(|| Connection::session().ok()).clone()
}

/// a proxy that asks each time (no copy of the properties kept, nothing listened for)
pub fn proxy(conn: &Connection, dest: &'static str, path: String, iface: &'static str) -> Option<zbus::blocking::Proxy<'static>> {
    zbus::blocking::proxy::Builder::new(conn).destination(dest).ok()?.path(path).ok()?.interface(iface).ok()?
        .cache_properties(zbus::proxy::CacheProperties::No).build().ok()
}

/// whether a name has an owner on the bus (asked without starting a service for it)
pub fn there(conn: &Connection, name: &str) -> Option<bool> {
    zbus::blocking::fdo::DBusProxy::new(conn).ok()?.name_has_owner(zbus::names::BusName::try_from(name).ok()?).ok()
}

/// whether any media player (MPRIS) is on the session bus; None: the bus couldn't be asked
pub fn players_there() -> Option<bool> {
    let conn = session()?;
    let names = zbus::blocking::fdo::DBusProxy::new(&conn).ok()?.list_names().ok()?;
    Some(names.iter().any(|n| n.as_str().starts_with("org.mpris.MediaPlayer2.")))
}

/// Wi-Fi's switch as NetworkManager has it (nmcli radio wifi); None without NetworkManager
pub fn wifi_on() -> Option<bool> {
    const NM: &str = "org.freedesktop.NetworkManager";
    let conn = system()?;
    if !there(&conn, NM)? { return None; }
    proxy(&conn, NM, "/org/freedesktop/NetworkManager".into(), NM)?.get_property::<bool>("WirelessEnabled").ok()
}

/// a media player's speed (MPRIS Rate) by its playerctl instance; 0: it doesn't say. Asked on a
/// connection of its own that waits 0.3 s at most, and one that didn't answer isn't asked again for a
/// minute: a player that hangs held every media widget up, for good
pub fn player_rate(inst: &str) -> f64 { player_says(inst, "Rate").and_then(|v| f64::try_from(&*v).ok()).filter(|r| r.is_finite() && (0.1..=8.0).contains(r)).unwrap_or(0.0) }
/// whether any player there says it's playing (each asked as above)
pub fn any_playing() -> bool {
    let Some(names) = session().and_then(|c| zbus::blocking::fdo::DBusProxy::new(&c).ok()?.list_names().ok()) else { return false };
    names.iter().filter_map(|n| n.as_str().strip_prefix("org.mpris.MediaPlayer2.")).filter(|i| *i != "playerctld")
        .any(|i| player_says(i, "PlaybackStatus").and_then(|v| String::try_from(v).ok()).as_deref() == Some("Playing"))
}
/// whether the player with this playerctl name (or instance) isn't on the bus any more; false: can't tell
pub fn player_gone(name: &str) -> bool {
    let Some(names) = session().and_then(|c| zbus::blocking::fdo::DBusProxy::new(&c).ok()?.list_names().ok()) else { return false };
    !names.iter().filter_map(|n| n.as_str().strip_prefix("org.mpris.MediaPlayer2.")).any(|i| i == name || i.strip_prefix(name).is_some_and(|r| r.starts_with('.')))
}
fn player_says(inst: &str, what: &str) -> Option<zbus::zvariant::OwnedValue> {
    use std::time::{Duration, Instant};
    static C: OnceLock<Option<Connection>> = OnceLock::new();
    static MUTE: std::sync::Mutex<Vec<(String, Instant)>> = std::sync::Mutex::new(Vec::new());
    if let Ok(mut m) = MUTE.lock() { m.retain(|x| x.1.elapsed() < Duration::from_secs(60)); if m.iter().any(|x| x.0 == inst) { return None; } }
    let Some(c) = C.get_or_init(|| zbus::blocking::connection::Builder::session().ok()?.method_timeout(Duration::from_millis(300)).build().ok()) else { return None };
    let t = Instant::now();
    let got = c.call_method(Some(format!("org.mpris.MediaPlayer2.{inst}").as_str()), "/org/mpris/MediaPlayer2", Some("org.freedesktop.DBus.Properties"), "Get",
        &("org.mpris.MediaPlayer2.Player", what));
    if got.is_err() && t.elapsed() >= Duration::from_millis(250) { if let Ok(mut m) = MUTE.lock() { m.push((inst.to_string(), Instant::now())); } }
    let got = got.ok()?;
    let body = got.body();
    body.deserialize::<zbus::zvariant::Value>().ok()?.try_to_owned().ok()
}

/// when a player that played said it's paused (or stopped); None: none did, or one plays again since
static PAUSED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// a player said a moment ago that it's paused. Known at once: what it plays is read a quarter of a
/// second later at most (playerctl, more on a busy computer), and the sound is gone by then
pub fn paused_just_now() -> bool {
    PAUSED.lock().is_ok_and(|p| p.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(700)))
}

fn heard_pause(m: &zbus::Message) {
    use std::collections::HashMap;
    // (some say it again with every other change, though they've been paused for long)
    static WERE: std::sync::Mutex<Option<HashMap<String, bool>>> = std::sync::Mutex::new(None);
    let head = m.header();
    if head.member().is_none_or(|x| x.as_str() != "PropertiesChanged") { return; }
    let body = m.body();
    let Ok((_, said, _)) = body.deserialize::<(String, HashMap<String, zbus::zvariant::Value>, Vec<String>)>() else { return };
    let Some(plays) = said.get("PlaybackStatus").and_then(|v| v.downcast_ref::<&str>().ok()).map(|s| s == "Playing") else { return };
    let who = head.sender().map(|s| s.to_string()).unwrap_or_default();
    let Ok(mut were) = WERE.lock() else { return };
    let were = were.get_or_insert_with(HashMap::new);
    if were.len() > 64 { were.clear(); }
    let did = were.insert(who, plays).unwrap_or(true);
    if let Ok(mut p) = PAUSED.lock() { if plays { *p = None; } else if did { *p = Some(std::time::Instant::now()); } }
}

/// waits up to `most` for a media player to say something: another song, a pause, a jump in it, one
/// come or gone. True: one did
pub fn player_said(most: std::time::Duration) -> bool {
    use std::sync::{Condvar, Mutex};
    static SAID: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
    static ON: OnceLock<()> = OnceLock::new();
    ON.get_or_init(|| {
        for rule in ["type='signal',path='/org/mpris/MediaPlayer2'", "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'"] {
            std::thread::spawn(move || {
                let Some(c) = session() else { return };
                let Ok(rule) = zbus::MatchRule::try_from(rule) else { return };
                let Ok(it) = zbus::blocking::MessageIterator::for_match_rule(rule, &c, Some(64)) else { return };
                for m in it { let Ok(m) = m else { return }; heard_pause(&m); if let Ok(mut s) = SAID.0.lock() { *s = true; SAID.1.notify_all(); } }
            });
        }
    });
    // (never more than some four looks a second, however much one says)
    let least = std::time::Duration::from_millis(200).min(most);
    std::thread::sleep(least);
    let Ok(s) = SAID.0.lock() else { std::thread::sleep(most); return false };
    let Ok((mut s, _)) = SAID.1.wait_timeout_while(s, most - least, |s| !*s) else { return false };
    std::mem::take(&mut *s)
}
