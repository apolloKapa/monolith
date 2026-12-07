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
