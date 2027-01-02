//! Drives through udisks, on the system bus: mounting one and letting it go with polkit allowed to
//! ask for the password (through the desktop's password dialog: Monolith's own, or the desktop's
//! agent), and `strata --automount`, which mounts drives as they are plugged in (Settings → Drives).
//!
//! (udisksctl --no-user-interaction was used: it never lets polkit ask, so a drive that needs the
//! password, an internal one, only ever got "Not authorized")

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::settings::Settings;
use crate::util;
use crate::i18n::{tr, trf};

const BUS: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
/// the session bus name the drive mounting helper holds: one at a time
const HELPER: &str = "org.monolith.Strata.Automount";

type Props = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

/// a file system udisks knows, with what decides whether it is mounted by itself
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fs {
    pub path: String,
    pub device: String,
    /// its other names (/dev/mapper/…, /dev/dm-0): lsblk may give either
    pub also: Vec<String>,
    pub name: String,
    /// that name is its own label (else one made from its size)
    pub named: bool,
    pub mounted: Option<PathBuf>,
    /// a stick, a card, a disk on USB
    pub removable: bool,
    /// udisks says leave it alone, the system has it (fstab, crypttab), or it is the firmware's or
    /// Windows' own (EFI, recovery, reserved)
    pub leave: bool,
    /// the same drive each time it's plugged in: its file system's id (else its name and size)
    pub id: String,
}

fn val<'a>(p: &'a Props, k: &str) -> Option<&'a Value<'static>> {
    p.get(k).map(|v| &**v)
}

fn flag(p: &Props, k: &str) -> bool {
    matches!(val(p, k), Some(Value::Bool(true)))
}

fn text(p: &Props, k: &str) -> String {
    match val(p, k) {
        Some(Value::Str(s)) => s.to_string(),
        Some(Value::ObjectPath(s)) => s.to_string(),
        _ => String::new(),
    }
}

/// a byte string (udisks' paths: "ay", ending in a 0)
fn bytes_of(v: &Value) -> String {
    let Value::Array(a) = v else { return String::new() };
    let b: Vec<u8> = a.inner().iter().filter_map(|x| if let Value::U8(c) = x { Some(*c) } else { None }).take_while(|c| *c != 0).collect();
    String::from_utf8_lossy(&b).into_owned()
}

fn bytes(p: &Props, k: &str) -> String {
    val(p, k).map(bytes_of).unwrap_or_default()
}

fn many_bytes(p: &Props, k: &str) -> Vec<String> {
    match val(p, k) {
        Some(Value::Array(a)) => a.inner().iter().map(bytes_of).filter(|s| !s.is_empty()).collect(),
        _ => Vec::new(),
    }
}

/// (partitions that are not places for files: EFI, BIOS boot, Windows' reserved and recovery ones,
/// as places.rs leaves out of the side bar)
const NOT_FOR_FILES: &[&str] = &[
    "c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
    "21686148-6449-6e6f-744e-656564454649",
    "e3c9e316-0b5c-4db8-817d-f92df00215ae",
    "de94bba4-06d1-4d40-a16a-bfd50179d6ac",
    "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f",
    "0xef",
    "0x27",
];

fn connect() -> Result<Connection, String> {
    let c = Connection::system().map_err(|_| tr("Drives need udisks (the system bus isn't there)").to_string())?;
    // (not running and not startable: the BSDs, a container)
    let dbus = zbus::blocking::fdo::DBusProxy::new(&c).map_err(|e| e.to_string())?;
    let name = zbus::names::BusName::try_from(BUS).map_err(|e| e.to_string())?;
    let here = dbus.name_has_owner(name.clone()).unwrap_or(false) || dbus.list_activatable_names().is_ok_and(|v| v.iter().any(|n| n.as_str() == BUS));
    if !here {
        // (FreeBSD has no udisks2; bsdisks answers in its place)
        let says = if cfg!(target_os = "freebsd") { tr("Mounting needs bsdisks (udisks for FreeBSD), which isn't installed") } else { tr("Mounting needs udisks (udisks2), which isn't installed") };
        return Err(says.into());
    }
    Ok(c)
}

/// is udisks there to mount with? (Settings greys the drive switches out when not)
pub fn available() -> bool {
    connect().is_ok()
}

/// the file systems udisks knows (bsdisks gives them on FreeBSD); none when it isn't there
pub fn known() -> Vec<Fs> {
    connect().and_then(|c| filesystems(&c)).unwrap_or_default()
}

fn objects(c: &Connection) -> Result<Objects, String> {
    let p = Proxy::new(c, BUS, ROOT, "org.freedesktop.DBus.ObjectManager").map_err(|e| e.to_string())?;
    p.call("GetManagedObjects", &()).map_err(|e| said(&e))
}

/// the file systems udisks knows
fn filesystems(c: &Connection) -> Result<Vec<Fs>, String> {
    let objs = objects(c)?;
    let mut out = Vec::new();
    for (path, ifaces) in &objs {
        let (Some(block), Some(fs)) = (ifaces.get(BLOCK), ifaces.get(FS)) else { continue };
        let drive = text(block, "Drive"); // (not words)
        let d = objs.iter().find(|(p, _)| p.as_str() == drive).and_then(|(_, i)| i.get("org.freedesktop.UDisks2.Drive"));
        let removable = d.is_some_and(|d| flag(d, "Removable") || flag(d, "MediaRemovable") || flag(d, "Ejectable") || ["usb", "sdio", "ieee1394"].contains(&text(d, "ConnectionBus").as_str())); // (not words)
        let part = ifaces.get("org.freedesktop.UDisks2.Partition").map(|p| text(p, "Type").to_lowercase()).unwrap_or_default(); // (not words)
        // (in /etc/fstab or crypttab: the system's to mount, as it says)
        let configured = matches!(val(block, "Configuration"), Some(Value::Array(a)) if !a.is_empty()); // (not words)
        let label = text(block, "IdLabel");
        let size = match val(block, "Size") { // (not words)
            Some(Value::U64(n)) => *n,
            _ => 0,
        };
        let uuid = text(block, "IdUUID");
        let id = if uuid.is_empty() { format!("{label}:{size}") } else { uuid };
        let device = bytes(block, "PreferredDevice");
        let mut also = vec![bytes(block, "Device")]; // (not words)
        also.extend(many_bytes(block, "Symlinks")); // (not words)
        out.push(Fs {
            path: path.to_string(),
            device: if device.is_empty() { also[0].clone() } else { device },
            also,
            named: !label.is_empty(),
            name: if label.is_empty() { trf("{} drive", &[&(util::size_text(size))]) } else { label },
            mounted: many_bytes(fs, "MountPoints").into_iter().next().map(PathBuf::from),
            removable,
            id,
            leave: flag(block, "HintIgnore") || configured || text(block, "IdUsage") != "filesystem" || NOT_FOR_FILES.contains(&part.as_str()),
        });
    }
    out.sort_by(|a, b| a.device.cmp(&b.device));
    Ok(out)
}

fn find(c: &Connection, device: &str) -> Result<Fs, String> {
    let all = filesystems(c)?;
    let real = std::fs::canonicalize(device).ok();
    all.into_iter()
        .find(|f| f.device == device || f.also.iter().any(|a| a == device) || real.as_ref().is_some_and(|r| Path::new(&f.also[0]) == r))
        .ok_or_else(|| trf("udisks doesn't know {}", &[&device]))
}

/// what udisks or polkit said, in words
fn said(e: &zbus::Error) -> String {
    if let zbus::Error::MethodError(name, msg, _) = e {
        let n = name.as_str();
        let m = msg.clone().unwrap_or_default();
        return match n.rsplit('.').next().unwrap_or("") {
            "NotAuthorizedDismissed" => tr("Cancelled").into(),
            "NotAuthorized" | "NotAuthorizedCanObtain" => tr("Not allowed: the password wasn't given (a password dialog is needed, as Monolith's)").into(),
            "DeviceBusy" => tr("The drive is in use").into(),
            "Cancelled" => tr("Cancelled").into(),
            _ if m.is_empty() => n.to_string(),
            // ("Error mounting /dev/sdb1: wrong fs type…": the part after the colon)
            _ => m.split_once(": ").map(|x| x.1.to_string()).unwrap_or(m),
        };
    }
    e.to_string()
}

fn mount_at(c: &Connection, path: &str) -> Result<PathBuf, String> {
    let p = Proxy::new(c, BUS, path, FS).map_err(|e| e.to_string())?;
    // (no options: polkit may ask for the password through the session's agent, and this waits
    // for it as long as it takes)
    let opts: HashMap<&str, Value> = HashMap::new();
    match p.call::<_, _, String>("Mount", &(opts,)) {
        Ok(at) => Ok(PathBuf::from(at)),
        Err(e) => {
            // (mounted meanwhile, by the helper or another app: where it is)
            if matches!(&e, zbus::Error::MethodError(n, _, _) if n.as_str().ends_with("AlreadyMounted")) {
                if let Some(at) = filesystems(c).ok().and_then(|v| v.into_iter().find(|f| f.path == path)).and_then(|f| f.mounted) {
                    return Ok(at);
                }
            }
            Err(said(&e))
        }
    }
}

/// a drive mounted; where it now is
pub fn mount(device: &str) -> Result<PathBuf, String> {
    let c = connect()?;
    let f = find(&c, device)?;
    if let Some(at) = f.mounted {
        return Ok(at);
    }
    mount_at(&c, &f.path)
}

pub fn unmount(device: &str) -> Result<(), String> {
    let c = connect()?;
    let f = find(&c, device)?;
    let p = Proxy::new(&c, BUS, f.path.as_str(), FS).map_err(|e| e.to_string())?;
    let opts: HashMap<&str, Value> = HashMap::new();
    p.call::<_, _, ()>("Unmount", &(opts,)).map_err(|e| said(&e))
}

// ---- taking a whole drive out -----------------------------------------------------------

const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";

/// one thing done to take a whole drive out safely (each names the object it is asked of)
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Unmount(String),
    /// an unlocked encrypted part, locked again
    Lock(String),
    Eject(String),
    PowerOff(String),
}

/// What taking out the whole drive a file system is on takes, in order: every part of it that
/// is mounted let go (the unlocked insides of encrypted parts first, then locked again), the
/// medium ejected where the drive can, the drive switched off where it can (a USB stick's light
/// goes out: it is safe to pull). Err: a drive that must stay (the system is on it)
fn steps(objs: &Objects, block: &str) -> Result<Vec<Step>, String> {
    let of = |path: &str, iface: &str| objs.iter().find(|(p, _)| p.as_str() == path).and_then(|(_, i)| i.get(iface));
    let real = |s: String| if s.len() > 1 { Some(s) } else { None }; // ("/" is udisks' "none")
    let Some(b) = of(block, BLOCK) else { return Err(trf("udisks doesn't know {}", &[&block])) };
    // (the unlocked inside of an encrypted part has no drive of its own: its locked side's)
    let drive = real(text(b, "Drive")).or_else(|| real(text(b, "CryptoBackingDevice")).and_then(|back| of(&back, BLOCK).and_then(|x| real(text(x, "Drive"))))); // (not words)
    let mounted = |path: &str| of(path, FS).is_some_and(|f| !many_bytes(f, "MountPoints").is_empty());
    let Some(drive) = drive else {
        // (no drive behind it, as a loop device: only let go)
        return Ok(if mounted(block) { vec![Step::Unmount(block.to_string())] } else { Vec::new() });
    };
    let mut on: Vec<&str> = objs.iter().filter(|(_, i)| i.get(BLOCK).is_some_and(|x| text(x, "Drive") == drive)).map(|(p, _)| p.as_str()).collect(); // (not words)
    on.sort();
    let mut inside: Vec<(&str, String)> = objs.iter().filter_map(|(p, i)| { let back = text(i.get(BLOCK)?, "CryptoBackingDevice"); on.contains(&back.as_str()).then(|| (p.as_str(), back)) }).collect();
    inside.sort();
    let system = ["/", "/boot", "/boot/efi", "/efi", "/home", "/usr", "/var"];
    for p in on.iter().copied().chain(inside.iter().map(|x| x.0)) {
        if of(p, FS).is_some_and(|f| many_bytes(f, "MountPoints").iter().any(|m| system.contains(&m.as_str()))) {
            return Err(tr("This drive holds the system").into());
        }
    }
    let mut out = Vec::new();
    for (p, _) in &inside {
        if mounted(p) {
            out.push(Step::Unmount(p.to_string()));
        }
    }
    for (_, back) in &inside {
        out.push(Step::Lock(back.clone()));
    }
    for p in &on {
        if mounted(p) {
            out.push(Step::Unmount(p.to_string()));
        }
    }
    if let Some(d) = of(&drive, DRIVE) {
        if flag(d, "Ejectable") { // (not words)
            out.push(Step::Eject(drive.clone()));
        }
        if flag(d, "CanPowerOff") {
            out.push(Step::PowerOff(drive.clone()));
        }
    }
    Ok(out)
}

/// The whole drive `device` is on taken out safely (see `steps`). True: it was ejected or
/// switched off; false: all of it is let go, and that is all this drive can be told
pub fn remove(device: &str) -> Result<bool, String> {
    let c = connect()?;
    let f = find(&c, device)?;
    let plan = steps(&objects(&c)?, &f.path)?;
    let opts = || -> HashMap<&str, Value> { HashMap::new() };
    let ask = |path: &str, iface: &str, what: &str| -> Result<(), String> {
        let p = Proxy::new(&c, BUS, path, iface).map_err(|e| e.to_string())?;
        p.call::<_, _, ()>(what, &(opts(),)).map_err(|e| said(&e))
    };
    let off = plan.iter().any(|s| matches!(s, Step::PowerOff(_)));
    let mut told = false;
    for s in &plan {
        match s {
            Step::Unmount(p) => ask(p, FS, "Unmount")?, // (not words)
            Step::Lock(p) => ask(p, ENCRYPTED, "Lock")?, // (not words)
            // (a stick has no tray to open: a drive that is switched off next may say no to this)
            Step::Eject(p) => match ask(p, DRIVE, "Eject") { // (not words)
                Ok(()) => told = true,
                Err(_) if off => {}
                Err(e) => return Err(e),
            },
            Step::PowerOff(p) => {
                ask(p, DRIVE, "PowerOff")?;
                told = true;
            }
        }
    }
    Ok(told)
}

// ---- mounting drives by themselves ------------------------------------------------------

/// Should the helper mount this one? Drives plugged in (and those already in at login) when
/// "plugged in" is on; the computer's own other drives only at login, when that is on.
pub fn wanted(f: &Fs, s: &Settings, at_login: bool) -> bool {
    if f.mounted.is_some() || f.leave {
        return false;
    }
    if s.automount_pick && !s.automount_only.contains_key(&f.id) {
        return false;
    }
    if f.removable { s.automount } else { at_login && s.automount_internal }
}

/// a drive that can be picked to mount by itself (Settings → Drives)
#[derive(Clone, Debug, PartialEq)]
pub struct Pickable {
    pub id: String,
    pub name: String,
    pub removable: bool,
    /// where it is mounted now ("" if not)
    pub at: String,
}

/// the drives udisks would mount (not the system's own)
pub fn pickable() -> Vec<Pickable> {
    let Ok(c) = connect() else { return Vec::new() };
    let mut v: Vec<Pickable> = filesystems(&c)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| !f.leave)
        .map(|f| Pickable { id: f.id, name: f.name, removable: f.removable, at: f.mounted.map(|m| util::tilde(&m)).unwrap_or_default() })
        .collect();
    v.dedup_by(|a, b| a.id == b.id);
    v
}

/// what a drive just mounted holds that something is done about (Settings → Drives): a camera's
/// or phone's photos (DCIM: Strata offers to copy them), a video disc (played), a program of its
/// own (asked about). True: it was taken care of (no plain window for it too)
pub fn media(at: &std::path::Path, s: &Settings) -> bool {
    match what_is_on(at) {
        Some(On::Photos) if s.autorun_photos => {
            if let Ok(exe) = util::own_exe() {
                let _ = util::spawn_detached(std::process::Command::new(exe).arg("--import").arg(util::uri_of(at)));
            }
            true
        }
        Some(On::Video(disc)) if s.autorun_video => {
            let started = if util::has("mpv") {
                let url = if disc == "BDMV" { "bd://" } else { "dvd://" };
                let dev = if disc == "BDMV" { "--bluray-device" } else { "--dvd-device" };
                util::spawn_detached(std::process::Command::new("mpv").arg(url).arg(format!("{dev}={}", at.display()))).is_ok()
            } else if util::has("vlc") {
                util::spawn_detached(std::process::Command::new("vlc").arg(at)).is_ok()
            } else {
                false
            };
            if !started {
                notify(tr("A video disc is in"), tr("Playing it needs mpv or VLC"));
            }
            started
        }
        Some(On::Program(_)) if s.autorun_program => {
            if let Ok(exe) = util::own_exe() {
                let _ = util::spawn_detached(std::process::Command::new(exe).arg("--autorun").arg(util::uri_of(at)));
            }
            true
        }
        _ => false,
    }
}

#[derive(Debug, PartialEq)]
pub enum On {
    Photos,
    /// VIDEO_TS (DVD) or BDMV (Blu-ray)
    Video(&'static str),
    Program(std::path::PathBuf),
}

pub fn what_is_on(at: &std::path::Path) -> Option<On> {
    let has = |n: &str| at.join(n).is_dir() || at.join(n.to_lowercase()).is_dir();
    if has("DCIM") {
        return Some(On::Photos);
    }
    for d in ["VIDEO_TS", "BDMV"] {
        if has(d) {
            return Some(On::Video(d));
        }
    }
    // (the names the autorun spec gives, run with a question)
    for n in [".autorun", "autorun", "autorun.sh"] {
        let p = at.join(n);
        if p.is_file() {
            return Some(On::Program(p));
        }
    }
    None
}

fn notify(title: &str, body: &str) {
    if util::has("notify-send") {
        let _ = crate::util::status_within(std::process::Command::new("notify-send").args(["-a", "Strata", "-i", "drive-removable-media", title, body]).stdin(std::process::Stdio::null()), std::time::Duration::from_secs(5));
    }
}

/// `strata --automount`: runs while one of the switches is on (started at login from
/// ~/.config/autostart, and by Settings when a switch is turned on), and ends by itself when they
/// are all off
pub fn helper() -> Result<(), String> {
    // (one at a time: a second one goes away)
    let session = Connection::session().map_err(|e| e.to_string())?;
    if session.request_name_with_flags(HELPER, zbus::fdo::RequestNameFlags::DoNotQueue.into()).is_err() {
        return Ok(());
    }
    let c = connect()?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BUS)
        .and_then(|b| b.interface("org.freedesktop.DBus.ObjectManager"))
        .and_then(|b| b.path(ROOT))
        .map_err(|e| e.to_string())?
        .build();
    let mut changes = zbus::blocking::MessageIterator::for_match_rule(rule, &c, Some(256)).map_err(|e| e.to_string())?;
    // (the switches turned off while nothing is plugged in: it still goes away)
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            let s = Settings::read();
            if !s.automount && !s.automount_internal {
                std::process::exit(0);
            }
        }
    });
    let mut seen: HashSet<String> = HashSet::new();
    let mut at_login = true;
    loop {
        let s = Settings::read();
        if !s.automount && !s.automount_internal {
            return Ok(());
        }
        let all = filesystems(&c)?;
        // (taken out: forgotten, so it is mounted again when it comes back. One let go but still
        // in: left alone)
        seen.retain(|p| all.iter().any(|f| &f.path == p));
        for f in &all {
            if !seen.insert(f.path.clone()) || !wanted(f, &s, at_login) {
                continue;
            }
            match mount_at(&c, &f.path) {
                Ok(at) => {
                    if f.removable {
                        notify(&trf("{} is ready", &[&f.name]), &at.to_string_lossy());
                    }
                    if f.removable && !media(&at, &s) && s.automount_open {
                        if let Ok(exe) = util::own_exe() {
                            let _ = util::spawn_detached(std::process::Command::new(exe).arg(util::uri_of(&at)));
                        }
                    }
                }
                Err(e) if e != tr("Cancelled") => notify(&trf("{} couldn't be mounted", &[&f.name]), &e),
                Err(_) => {}
            }
        }
        at_login = false;
        // the next change: a drive plugged in or taken out (several come together: a moment for
        // the rest)
        match changes.next() {
            Some(_) => std::thread::sleep(std::time::Duration::from_millis(400)),
            None => return Ok(()),
        }
    }
}

fn autostart_file() -> PathBuf {
    util::config_dir().join("autostart/strata-automount.desktop")
}

/// the switches as they are now: the helper started at login (and now), or not
pub fn sync(s: &Settings) {
    if cfg!(test) {
        return;
    }
    let f = autostart_file();
    if s.automount || s.automount_internal {
        let Ok(exe) = util::own_exe() else { return };
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec=\"{}\" --automount\nIcon=strata\nNoDisplay=true\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            tr("Strata drive mounting"),
            tr("Mounts drives by themselves (Strata → Settings → Drives)"),
            exe.to_string_lossy().replace('"', "\\\"")
        );
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if std::fs::read_to_string(&f).ok().as_deref() != Some(entry.as_str()) {
            let _ = std::fs::write(&f, entry);
        }
        let _ = util::spawn_detached(std::process::Command::new(exe).arg("--automount"));
    } else {
        let _ = std::fs::remove_file(&f);
    }
}

/// the switch is on but nothing starts the helper: Strata was removed and installed again since (its
/// settings stay, its login entry doesn't)
pub fn resume(s: &Settings) {
    if (s.automount || s.automount_internal) && !autostart_file().exists() {
        sync(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fs(removable: bool, mounted: bool, leave: bool) -> Fs {
        Fs { path: "/x".into(), device: "/dev/sdb1".into(), also: vec!["/dev/sdb1".into()], name: "Stick".into(), named: true, mounted: mounted.then(|| PathBuf::from("/run/media/me/Stick")), removable, leave, id: "1234-ABCD".into() }
    }

    #[test]
    fn what_mounts_by_itself() {
        let mut s = Settings::default();
        assert!(!wanted(&fs(true, false, false), &s, true), "off by default");
        s.automount = true;
        assert!(wanted(&fs(true, false, false), &s, false), "a stick plugged in");
        assert!(wanted(&fs(true, false, false), &s, true), "a stick already in at login");
        assert!(!wanted(&fs(true, true, false), &s, false), "mounted already");
        assert!(!wanted(&fs(true, false, true), &s, false), "udisks or fstab says leave it");
        assert!(!wanted(&fs(false, false, false), &s, true), "internal ones have their own switch");
        s.automount_internal = true;
        assert!(wanted(&fs(false, false, false), &s, true), "internal ones at login");
        assert!(!wanted(&fs(false, false, false), &s, false), "…and only then");
        s.automount_pick = true;
        assert!(!wanted(&fs(true, false, false), &s, false), "only the ones picked: not this one");
        s.automount_only.insert("1234-ABCD".into(), "Stick".into());
        assert!(wanted(&fs(true, false, false), &s, false), "picked");
        s.automount = false;
        assert!(!wanted(&fs(true, false, false), &s, false), "picked, but plugged-in mounting is off");
    }

    /// udisks' objects as it hands them out, made by hand
    fn world(list: &[(&str, &str, Vec<(&str, Value<'static>)>)]) -> Objects {
        let mut objs: Objects = HashMap::new();
        for (path, iface, props) in list {
            let p: Props = props.iter().map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.clone()).unwrap())).collect();
            objs.entry(OwnedObjectPath::try_from(*path).unwrap()).or_default().insert(iface.to_string(), p);
        }
        objs
    }
    fn path(s: &str) -> Value<'static> { Value::ObjectPath(zbus::zvariant::ObjectPath::try_from(s.to_string()).unwrap()) }
    fn at(points: &[&str]) -> Value<'static> {
        let v: Vec<Vec<u8>> = points.iter().map(|m| { let mut b = m.as_bytes().to_vec(); b.push(0); b }).collect();
        Value::from(v)
    }

    #[test]
    fn taking_a_stick_out() {
        const D: &str = "/org/freedesktop/UDisks2/drives/Stick";
        const B: &str = "/org/freedesktop/UDisks2/block_devices/";
        let b = |n: &str| format!("{B}{n}");
        // a stick with two parts mounted and one not, beside the system's own drive
        let objs = world(&[
            (D, DRIVE, vec![("Ejectable", Value::Bool(true)), ("CanPowerOff", Value::Bool(true))]),
            (&b("sdb"), BLOCK, vec![("Drive", path(D))]),
            (&b("sdb1"), BLOCK, vec![("Drive", path(D))]), (&b("sdb1"), FS, vec![("MountPoints", at(&["/run/media/me/ONE"]))]),
            (&b("sdb2"), BLOCK, vec![("Drive", path(D))]), (&b("sdb2"), FS, vec![("MountPoints", at(&["/run/media/me/TWO"]))]),
            (&b("sdb3"), BLOCK, vec![("Drive", path(D))]), (&b("sdb3"), FS, vec![("MountPoints", at(&[]))]),
            ("/org/freedesktop/UDisks2/drives/Own", DRIVE, vec![("Ejectable", Value::Bool(false)), ("CanPowerOff", Value::Bool(false))]),
            (&b("nvme0n1p2"), BLOCK, vec![("Drive", path("/org/freedesktop/UDisks2/drives/Own"))]), (&b("nvme0n1p2"), FS, vec![("MountPoints", at(&["/"]))]),
            (&b("nvme0n1p3"), BLOCK, vec![("Drive", path("/org/freedesktop/UDisks2/drives/Own"))]), (&b("nvme0n1p3"), FS, vec![("MountPoints", at(&["/mnt/games"]))]),
        ]);
        // asked of either part: both let go, then ejected, then switched off; the part that isn't mounted is left
        let want = vec![Step::Unmount(b("sdb1")), Step::Unmount(b("sdb2")), Step::Eject(D.into()), Step::PowerOff(D.into())];
        assert_eq!(steps(&objs, &b("sdb1")).unwrap(), want);
        assert_eq!(steps(&objs, &b("sdb2")).unwrap(), want);
        assert_eq!(steps(&objs, &b("sdb3")).unwrap(), want, "from a part that isn't mounted too");
        // the drive the system is on stays, whichever part is asked about
        assert!(steps(&objs, &b("nvme0n1p3")).is_err());
        assert!(steps(&objs, &b("nvme0n1p2")).is_err());
        assert!(steps(&objs, &b("nothing")).is_err(), "one udisks doesn't know");
    }

    #[test]
    fn taking_out_an_encrypted_or_plain_one() {
        const D: &str = "/org/freedesktop/UDisks2/drives/Vault";
        const B: &str = "/org/freedesktop/UDisks2/block_devices/";
        let b = |n: &str| format!("{B}{n}");
        // an encrypted part unlocked and mounted: its inside (dm-3) has no drive of its own
        let objs = world(&[
            (D, DRIVE, vec![("Ejectable", Value::Bool(false)), ("CanPowerOff", Value::Bool(true))]),
            (&b("sdc1"), BLOCK, vec![("Drive", path(D)), ("CryptoBackingDevice", path("/"))]),
            (&b("dm_3"), BLOCK, vec![("Drive", path("/")), ("CryptoBackingDevice", path(&b("sdc1")))]), (&b("dm_3"), FS, vec![("MountPoints", at(&["/run/media/me/Vault"]))]),
            // a disc image opened as a drive: nothing behind it
            (&b("loop0"), BLOCK, vec![("Drive", path("/")), ("CryptoBackingDevice", path("/"))]), (&b("loop0"), FS, vec![("MountPoints", at(&["/run/media/me/image"]))]),
            // an internal second disk that can't be switched off
            ("/org/freedesktop/UDisks2/drives/Second", DRIVE, vec![("Ejectable", Value::Bool(false)), ("CanPowerOff", Value::Bool(false))]),
            (&b("sdd1"), BLOCK, vec![("Drive", path("/org/freedesktop/UDisks2/drives/Second"))]), (&b("sdd1"), FS, vec![("MountPoints", at(&["/mnt/data"]))]),
        ]);
        let want = vec![Step::Unmount(b("dm_3")), Step::Lock(b("sdc1")), Step::PowerOff(D.into())];
        assert_eq!(steps(&objs, &b("dm_3")).unwrap(), want, "asked of the unlocked inside");
        assert_eq!(steps(&objs, &b("sdc1")).unwrap(), want, "asked of the locked side");
        assert_eq!(steps(&objs, &b("loop0")).unwrap(), vec![Step::Unmount(b("loop0"))]);
        assert_eq!(steps(&objs, &b("sdd1")).unwrap(), vec![Step::Unmount(b("sdd1"))], "let go: all it can be told");
    }

    /// against a stand-in udisks on a bus of its own (DBUS_SYSTEM_BUS_ADDRESS, STRATA_REMOVE_TEST=the
    /// device to take out): never run against the real one
    #[test]
    #[ignore]
    fn remove_standin() {
        let Ok(dev) = std::env::var("STRATA_REMOVE_TEST") else { panic!("STRATA_REMOVE_TEST is not set") };
        assert!(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").is_ok_and(|a| a.contains("/scratchpad/")), "only on a scratch bus");
        println!("remove {dev}: {:?}", remove(&dev));
    }

    /// (reads this computer's drives from udisks, mounts nothing: `cargo test -- --ignored real_drives`)
    #[test]
    #[ignore]
    fn real_drives() {
        let c = connect().unwrap();
        let s = Settings { automount: true, automount_internal: true, ..Settings::default() };
        for f in filesystems(&c).unwrap() {
            println!("{:<16} {:<22} removable={:<5} leave={:<5} mounted={:<28} would mount at login: {}", f.device, f.name, f.removable, f.leave, f.mounted.as_ref().map(|m| m.display().to_string()).unwrap_or("-".into()), wanted(&f, &s, true));
        }
    }

    #[test]
    fn what_drives_hold() {
        let d = std::env::temp_dir().join(format!("strata-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("cam/DCIM/100CANON")).unwrap();
        std::fs::create_dir_all(d.join("dvd/VIDEO_TS")).unwrap();
        std::fs::create_dir_all(d.join("stick")).unwrap();
        std::fs::write(d.join("stick/autorun.sh"), "#!/bin/sh\n").unwrap();
        std::fs::create_dir_all(d.join("plain")).unwrap();
        assert_eq!(what_is_on(&d.join("cam")), Some(On::Photos));
        assert_eq!(what_is_on(&d.join("dvd")), Some(On::Video("VIDEO_TS")));
        assert_eq!(what_is_on(&d.join("stick")), Some(On::Program(d.join("stick/autorun.sh"))));
        assert_eq!(what_is_on(&d.join("plain")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn byte_strings() {
        let v = Value::from(vec![b'/', b'd', b'e', b'v', 0u8]);
        assert_eq!(bytes_of(&v), "/dev");
    }
}
