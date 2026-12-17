//! library.json and settings.json, in the same format the Python Vessel wrote.

use crate::util::{self, join};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn conf_dir() -> String {
    join(&util::config_home(), "vessel")
}
pub fn data_dir() -> String {
    join(&util::data_home(), "vessel")
}
pub fn library_file() -> String {
    join(&conf_dir(), "library.json")
}
pub fn settings_file() -> String {
    join(&conf_dir(), "settings.json")
}
pub fn covers_dir() -> String {
    join(&data_dir(), "covers")
}
pub fn icons_dir() -> String {
    join(&data_dir(), "icons")
}
pub fn logs_dir() -> String {
    join(&data_dir(), "logs")
}
pub fn runners_dir() -> String {
    join(&data_dir(), "runners")
}
pub fn tools_dir() -> String {
    join(&data_dir(), "tools")
}
pub fn menu_dir() -> String {
    join(&util::data_home(), "applications")
}

/// the library and settings are read, changed and written whole: one at a time, whoever does it (the
/// launcher's thread counts playtime while the window edits; a menu shortcut is a Vessel of its own)
fn lock() -> Result<util::FileLock, String> {
    let dir = conf_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
    let path = join(&dir, ".lock");
    util::lock_file(&path, 5.0).map_err(|e| format!("{path}: {e}"))
}

pub fn read_json(path: &str) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_json(path: &str, value: &Value) -> std::io::Result<()> {
    fs::create_dir_all(util::dirname(path))?;
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    // beside it first, then swapped in: a crash or a full disk leaves the old one as it was. (A name of
    // its own each time: two Vessels writing at once took each other's away)
    let tmp = format!("{path}.{}-{}.tmp", std::process::id(), util::random_hex(6));
    let done = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        if let Ok(m) = fs::metadata(path) {
            let _ = f.set_permissions(m.permissions());
        }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

// ---- settings --------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Settings {
    /// the look: "auto" follows Monolith's where Monolith is (else the theme below), "own" is
    /// always Vessel's own theme
    pub look: String,
    /// the corners: Monolith's Roundness where Monolith is (false: Vessel's own, below)
    pub round_follow: bool,
    /// Vessel's own Roundness (0 square, 12 as Vessel has always been, 28 fully round)
    pub roundness: f32,
    pub theme: String,
    pub accent: String,
    pub view: String,
    pub size: String,
    pub kind: String,
    pub tab: String,
    pub sort: String,
    pub proton: String,
    /// installs new GE-Proton releases by itself
    pub auto_ge: bool,
    pub wine: String,
    pub windows_runner: String,
    pub prefix_root: String,
    pub use_umu: bool,
    pub show_nsfw: bool,
    pub blur_nsfw: bool,
    pub sgdb_key: String,
    pub vr_options: String,
    pub start_wivrn: bool,
    pub wayland: String,
    pub games_root: String,
    pub exe_opener: bool,
    pub close_to_tray: bool,
    pub nsfw_hidden: bool,
    pub nsfw_key: String,
    pub nsfw_pass: Map<String, Value>,
}

pub fn default_prefix_root() -> String {
    util::joins(&[&util::home(), "Games", "Vessel", "prefixes"])
}

pub fn default_games_root() -> String {
    join(&util::home(), "Games")
}

fn get_str(m: &Map<String, Value>, k: &str, d: &str) -> String {
    match m.get(k) {
        Some(Value::String(s)) => s.clone(),
        _ => d.to_string(),
    }
}

fn get_bool(m: &Map<String, Value>, k: &str, d: bool) -> bool {
    match m.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        _ => d,
    }
}

fn get_int(m: &Map<String, Value>, k: &str) -> i64 {
    match m.get(k) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::Bool(b)) => *b as i64,
        _ => 0,
    }
}

fn stored_settings() -> Map<String, Value> {
    match read_json(&settings_file()) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

pub fn settings() -> Settings {
    let m = stored_settings();
    // Wayland was on or off; on was the default, kept for niri: it's Automatic now (False stays Never)
    let wayland = match m.get("wayland") {
        Some(Value::Bool(false)) => "off".to_string(),
        Some(Value::String(s)) if ["auto", "on", "off"].contains(&s.as_str()) => s.clone(),
        _ => "auto".to_string(),
    };
    Settings {
        look: if get_str(&m, "look", "auto") == "own" { "own".into() } else { "auto".into() },
        round_follow: get_bool(&m, "round_follow", true),
        roundness: match m.get("roundness") {
            Some(Value::Number(n)) => (n.as_f64().unwrap_or(12.0) as f32).clamp(0.0, 28.0),
            _ => 12.0,
        },
        theme: get_str(&m, "theme", "Midnight"),
        accent: get_str(&m, "accent", ""),
        view: get_str(&m, "view", "grid"),
        size: get_str(&m, "size", "medium"),
        kind: get_str(&m, "kind", "game"),
        tab: get_str(&m, "tab", "library"),
        sort: get_str(&m, "sort", "name"),
        proton: get_str(&m, "proton", ""),
        auto_ge: get_bool(&m, "auto_ge", true),
        wine: get_str(&m, "wine", ""),
        windows_runner: get_str(&m, "windows_runner", "proton"),
        prefix_root: get_str(&m, "prefix_root", &default_prefix_root()),
        use_umu: get_bool(&m, "use_umu", true),
        show_nsfw: get_bool(&m, "show_nsfw", false),
        blur_nsfw: get_bool(&m, "blur_nsfw", true),
        sgdb_key: get_str(&m, "sgdb_key", ""),
        vr_options: get_str(&m, "vr_options", ""),
        start_wivrn: get_bool(&m, "start_wivrn", true),
        wayland,
        games_root: get_str(&m, "games_root", &default_games_root()),
        exe_opener: get_bool(&m, "exe_opener", false),
        close_to_tray: get_bool(&m, "close_to_tray", true),
        nsfw_hidden: get_bool(&m, "nsfw_hidden", false),
        nsfw_key: get_str(&m, "nsfw_key", "Ctrl+Shift+N"),
        nsfw_pass: match m.get("nsfw_pass") {
            Some(Value::Object(o)) => o.clone(),
            _ => Map::new(),
        },
    }
}

impl Settings {
    pub fn has_password(&self) -> bool {
        self.nsfw_pass.get("hash").and_then(|h| h.as_str()).is_some_and(|h| !h.is_empty())
    }
}

/// changes some settings in settings.json (the rest stay as they are)
pub fn save_settings(changes: &[(&str, Value)]) {
    if let Err(e) = change_settings(changes) {
        eprintln!("vessel: couldn't save the settings: {e}");
    }
}

fn change_settings(changes: &[(&str, Value)]) -> Result<(), String> {
    let _g = lock()?;
    let path = settings_file();
    let mut m = match read_file(&path)? {
        None => Map::new(),
        Some(data) => match serde_json::from_slice(&data) {
            Ok(Value::Object(m)) => m,
            _ => {
                // (damaged: kept beside the new one, there may be something to get out of it)
                fs::copy(&path, set_aside(&path)).map_err(|e| e.to_string())?;
                Map::new()
            }
        },
    };
    for (k, v) in changes {
        m.insert(k.to_string(), v.clone());
    }
    write_json(&path, &Value::Object(m)).map_err(|e| e.to_string())
}

/// a file's contents; None when there's none yet (a link to a drive that isn't there is an error)
fn read_file(path: &str) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(d) => Ok(Some(d)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !util::lexists(path) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// the name a damaged file is kept under
fn set_aside(path: &str) -> String {
    format!("{path}.damaged-{}-{}", util::now_secs(), util::random_hex(4))
}

/// Proton games as Wayland windows (GE-Proton's Wayland mode)? Automatic: on niri only, where X11
/// windows (through xwayland-satellite) got lost on monitors at negative positions. Elsewhere X11 is
/// better: a Wayland window can't be resized by the compositor unless the program says it's resizable
pub fn wayland_on(s: &Settings) -> bool {
    if std::env::var("WAYLAND_DISPLAY").map(|v| v.is_empty()).unwrap_or(true) {
        return false;
    }
    s.wayland == "on" || (s.wayland == "auto" && std::env::var("NIRI_SOCKET").is_ok_and(|v| !v.is_empty()))
}

// ---- NSFW password: a salted scrypt hash (PBKDF2 records from Pythons without scrypt still work) --

pub fn hash_password(pw: &str) -> Value {
    let mut salt = [0u8; 16];
    let _ = getrandom::fill(&mut salt);
    let mut out = [0u8; 32];
    let params = scrypt::Params::new(14, 8, 1).expect("scrypt parameters");
    scrypt::scrypt(pw.as_bytes(), &salt, &params, &mut out).expect("scrypt");
    json!({"kind": "scrypt", "salt": hex::encode(salt), "hash": hex::encode(out)})
}

pub fn password_ok(pw: &str, rec: &Map<String, Value>) -> bool {
    let Some(hash) = rec.get("hash").and_then(|h| h.as_str()).filter(|h| !h.is_empty()) else {
        return true;
    };
    let Some(salt) = rec.get("salt").and_then(|s| s.as_str()).and_then(|s| hex::decode(s).ok()) else {
        return false;
    };
    let mut out = [0u8; 32];
    if rec.get("kind").and_then(|k| k.as_str()) == Some("pbkdf2") {
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pw.as_bytes(), &salt, 300_000, &mut out);
    } else {
        let params = scrypt::Params::new(14, 8, 1).expect("scrypt parameters");
        if scrypt::scrypt(pw.as_bytes(), &salt, &params, &mut out).is_err() {
            return false;
        }
    }
    let mine = hex::encode(out);
    // the same time whatever matches
    mine.len() == hash.len() && mine.bytes().zip(hash.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

// ---- library ---------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub exe: String,
    pub args: String,
    pub cwd: String,
    pub runner: String,
    pub version: String,
    pub prefix: String,
    pub env: String,
    pub wrapper: String,
    pub mangohud: bool,
    pub gamemode: bool,
    pub favorite: bool,
    pub nsfw: bool,
    pub hidden: bool,
    pub vr: bool,
    pub eac: bool,
    pub battleye: bool,
    pub cover: String,
    pub icon: String,
    pub added: i64,
    pub last_played: i64,
    pub playtime: i64,
    /// keys this version doesn't know, kept as they are
    pub extra: Map<String, Value>,
}

const KNOWN: &[&str] = &["id", "name", "kind", "exe", "args", "cwd", "runner", "version", "prefix", "env", "wrapper",
    "mangohud", "gamemode", "favorite", "nsfw", "hidden", "vr", "eac", "battleye", "cover", "icon", "added",
    "last_played", "playtime"];

impl Entry {
    pub fn new() -> Self {
        Entry { kind: "game".into(), runner: "native".into(), ..Default::default() }
    }

    pub fn from_json(m: &Map<String, Value>) -> Self {
        Entry {
            id: get_str(m, "id", ""),
            name: get_str(m, "name", ""),
            kind: get_str(m, "kind", "game"),
            exe: get_str(m, "exe", ""),
            args: get_str(m, "args", ""),
            cwd: get_str(m, "cwd", ""),
            runner: get_str(m, "runner", "native"),
            version: get_str(m, "version", ""),
            prefix: get_str(m, "prefix", ""),
            env: get_str(m, "env", ""),
            wrapper: get_str(m, "wrapper", ""),
            mangohud: get_bool(m, "mangohud", false),
            gamemode: get_bool(m, "gamemode", false),
            favorite: get_bool(m, "favorite", false),
            nsfw: get_bool(m, "nsfw", false),
            hidden: get_bool(m, "hidden", false),
            vr: get_bool(m, "vr", false),
            eac: get_bool(m, "eac", false),
            battleye: get_bool(m, "battleye", false),
            cover: get_str(m, "cover", ""),
            icon: get_str(m, "icon", ""),
            added: get_int(m, "added"),
            last_played: get_int(m, "last_played"),
            playtime: get_int(m, "playtime"),
            extra: m.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        let s = |v: &String| Value::String(v.clone());
        m.insert("id".into(), s(&self.id));
        m.insert("name".into(), s(&self.name));
        m.insert("kind".into(), s(&self.kind));
        m.insert("exe".into(), s(&self.exe));
        m.insert("args".into(), s(&self.args));
        m.insert("cwd".into(), s(&self.cwd));
        m.insert("runner".into(), s(&self.runner));
        m.insert("version".into(), s(&self.version));
        m.insert("prefix".into(), s(&self.prefix));
        m.insert("env".into(), s(&self.env));
        m.insert("wrapper".into(), s(&self.wrapper));
        m.insert("mangohud".into(), self.mangohud.into());
        m.insert("gamemode".into(), self.gamemode.into());
        m.insert("favorite".into(), self.favorite.into());
        m.insert("nsfw".into(), self.nsfw.into());
        m.insert("hidden".into(), self.hidden.into());
        m.insert("vr".into(), self.vr.into());
        m.insert("eac".into(), self.eac.into());
        m.insert("battleye".into(), self.battleye.into());
        m.insert("cover".into(), s(&self.cover));
        m.insert("icon".into(), s(&self.icon));
        m.insert("added".into(), self.added.into());
        m.insert("last_played".into(), self.last_played.into());
        m.insert("playtime".into(), self.playtime.into());
        for (k, v) in &self.extra {
            m.insert(k.clone(), v.clone());
        }
        Value::Object(m)
    }
}

/// why the library can't be used as it is. Nothing is written over it then
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryError {
    /// it's there, but can't be read (not allowed, a drive that's gone)
    Unreadable(String),
    /// it isn't a list of games any more (cut short, a slip while editing it by hand)
    Damaged(String),
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LibraryError::Unreadable(e) => write!(f, "the list of games can't be read ({e})"),
            LibraryError::Damaged(e) => write!(f, "the file with the list of games is damaged ({e})"),
        }
    }
}

/// the list as it's stored (an empty one when nothing was ever added)
fn read_items(path: &str) -> Result<Vec<Value>, LibraryError> {
    let Some(data) = read_file(path).map_err(LibraryError::Unreadable)? else { return Ok(Vec::new()) };
    match serde_json::from_slice(&data) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(_) => Err(LibraryError::Damaged("it isn't a list".into())),
        Err(e) => Err(LibraryError::Damaged(e.to_string())),
    }
}

fn id_of(item: &Value) -> &str {
    item.get("id").and_then(|i| i.as_str()).unwrap_or("")
}

pub fn read_library() -> Result<Vec<Entry>, LibraryError> {
    let items = read_items(&library_file())?;
    Ok(items.iter().filter(|v| !id_of(v).is_empty()).filter_map(|v| v.as_object()).map(Entry::from_json).collect())
}

/// the library to look things up in: empty when it can't be read. What deletes something because no entry
/// uses it must ask read_library
pub fn library() -> Vec<Entry> {
    read_library().unwrap_or_default()
}

/// the last list that was saved, for when library.json gets damaged
fn backup_file() -> String {
    format!("{}.bak", library_file())
}

/// reads the list, changes it and writes it back, with no other Vessel in between. Only what `change` touches
/// is different after: entries this version can't make sense of stay as they are
fn change_library<T>(change: impl FnOnce(&mut Vec<Value>) -> Result<T, String>) -> Result<T, String> {
    let _g = lock()?;
    let mut items = read_items(&library_file()).map_err(|e| e.to_string())?;
    let out = change(&mut items)?;
    let v = Value::Array(items);
    write_json(&library_file(), &v).map_err(|e| e.to_string())?;
    let (bak, tmp) = (backup_file(), format!("{}.{}.tmp", backup_file(), util::random_hex(6)));
    if let Err(e) = fs::copy(library_file(), &tmp).and_then(|_| fs::rename(&tmp, &bak)) {
        let _ = fs::remove_file(&tmp);
        eprintln!("vessel: couldn't keep a copy of the library: {e}");
    }
    Ok(out)
}

/// how many games the kept copy of the list has (None: there's no good copy)
pub fn backup_count() -> Option<usize> {
    read_items(&backup_file()).ok().map(|l| l.len()).filter(|n| *n > 0)
}

/// puts the kept copy (or an empty list) in the place of a damaged library.json, which stays beside it; where
pub fn replace_damaged(with_backup: bool) -> Result<String, String> {
    let _g = lock()?;
    let path = library_file();
    match read_items(&path) {
        Err(LibraryError::Damaged(_)) => {}
        Err(e) => return Err(e.to_string()),
        Ok(_) => return Err("it's fine again".into()),
    }
    let items = if with_backup { read_items(&backup_file()).map_err(|e| e.to_string())? } else { Vec::new() };
    let aside = set_aside(&path);
    fs::copy(&path, &aside).map_err(|e| e.to_string())?;
    write_json(&path, &Value::Array(items)).map_err(|e| e.to_string())?;
    Ok(aside)
}

pub fn get_entry(eid: &str) -> Option<Entry> {
    library().into_iter().find(|e| e.id == eid)
}

/// adds the entry, or replaces the one with its id
pub fn put_entry(entry: &Entry) -> Result<(), String> {
    change_library(|lib| {
        match lib.iter_mut().find(|v| id_of(v) == entry.id) {
            Some(v) => *v = entry.to_json(),
            None => lib.push(entry.to_json()),
        }
        Ok(())
    })
}

pub fn update_entry(eid: &str, change: impl FnOnce(&mut Entry)) -> Result<Entry, String> {
    change_library(|lib| {
        let v = lib.iter_mut().find(|v| id_of(v) == eid).ok_or("it isn't in the library any more")?;
        let mut e = Entry::from_json(v.as_object().ok_or("its entry is damaged")?);
        change(&mut e);
        *v = e.to_json();
        Ok(e)
    })
}

/// saves what an edit changed (from `before` to `after`) into the entry as it's stored now: a game that ended
/// while its window was open has newer playtime there. The entry as it was stored and as it is now
pub fn save_edit(before: &Entry, after: &Entry) -> Result<(Entry, Entry), String> {
    change_library(|lib| {
        let Some(v) = lib.iter_mut().find(|v| id_of(v) == after.id) else {
            lib.push(after.to_json());
            return Ok((before.clone(), after.clone()));
        };
        let old = Entry::from_json(v.as_object().ok_or("its entry is damaged")?);
        let (was, mut now) = (before.to_json(), old.to_json());
        if let (Value::Object(new), Some(now)) = (after.to_json(), now.as_object_mut()) {
            for (k, x) in new {
                if was.get(&k) != Some(&x) {
                    now.insert(k, x);
                }
            }
        }
        *v = now;
        let new = Entry::from_json(v.as_object().ok_or("its entry is damaged")?);
        Ok((old, new))
    })
}

pub fn remove_entry(eid: &str) -> Result<(), String> {
    change_library(|lib| {
        lib.retain(|v| id_of(v) != eid);
        Ok(())
    })
}

pub fn add_playtime(eid: &str, seconds: f64) {
    let secs = seconds.max(0.0) as i64;
    let done = update_entry(eid, |e| {
        e.playtime += secs;
        e.last_played = util::now_secs();
    });
    if let Err(e) = done {
        eprintln!("vessel: couldn't count the playtime of {eid}: {e}");
    }
}

pub fn remove_file(folder: &str, name: &str) {
    if !name.is_empty() {
        let _ = fs::remove_file(join(folder, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords() {
        let rec = hash_password("hunter2");
        let m = rec.as_object().unwrap();
        assert!(password_ok("hunter2", m));
        assert!(!password_ok("hunter3", m));
        assert!(password_ok("anything", &Map::new()));
    }

    #[test]
    fn entry_roundtrip() {
        let v = json!({"id": "abc", "name": "X", "playtime": 12.5, "custom": [1, 2]});
        let e = Entry::from_json(v.as_object().unwrap());
        assert_eq!(e.playtime, 12);
        assert_eq!(e.runner, "native");
        assert_eq!(e.to_json()["custom"], json!([1, 2]));
    }

    fn entry(id: &str) -> Entry {
        Entry { id: id.into(), name: id.to_uppercase(), ..Entry::new() }
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_replaced() {
        let _h = util::scratch::home();
        // nothing added yet is fine
        assert_eq!(read_library().unwrap().len(), 0);
        put_entry(&entry("a")).unwrap();
        put_entry(&entry("b")).unwrap();
        let good = fs::read_to_string(library_file()).unwrap();
        for bad in ["", &good[..good.len() / 2], "{\"games\": []}"] {
            fs::write(library_file(), bad).unwrap();
            assert!(matches!(read_library(), Err(LibraryError::Damaged(_))), "{bad}");
            assert!(put_entry(&entry("c")).is_err() && remove_entry("a").is_err() && update_entry("a", |e| e.vr = true).is_err());
            add_playtime("a", 60.0);
            assert_eq!(fs::read_to_string(library_file()).unwrap(), bad);
        }
        // the kept copy comes back, the damaged one stays beside it
        assert_eq!(backup_count(), Some(2));
        let aside = replace_damaged(true).unwrap();
        assert_eq!(fs::read_to_string(aside).unwrap(), "{\"games\": []}");
        assert_eq!(read_library().unwrap().iter().map(|e| e.id.clone()).collect::<Vec<_>>(), ["a", "b"]);
        // a list that's fine is never put aside
        assert!(replace_damaged(false).is_err());
        assert_eq!(read_library().unwrap().len(), 2);
        // one that may not be read: the same, and no copy is offered in its place
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(library_file(), fs::Permissions::from_mode(0)).unwrap();
        assert!(matches!(read_library(), Err(LibraryError::Unreadable(_))));
        assert!(put_entry(&entry("c")).is_err() && replace_damaged(true).is_err());
        fs::set_permissions(library_file(), fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_library().unwrap().len(), 2);
        // (and a file kept private stays so, its copy too)
        put_entry(&entry("c")).unwrap();
        for f in [library_file(), backup_file()] {
            assert_eq!(fs::metadata(f).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn entries_it_cannot_make_sense_of_stay() {
        let _h = util::scratch::home();
        let list = json!(["text", {"name": "no id"}, {"id": 7}, {"id": "a", "name": "A", "exe": 5, "later": {"x": 1}}, {"id": "b", "name": "B", "playtime": "odd"}]);
        fs::create_dir_all(conf_dir()).unwrap();
        fs::write(library_file(), list.to_string()).unwrap();
        assert_eq!(read_library().unwrap().len(), 2);
        update_entry("a", |e| e.favorite = true).unwrap();
        put_entry(&entry("c")).unwrap();
        let now = read_items(&library_file()).unwrap();
        for i in [0, 1, 2, 4] {
            assert_eq!(now[i], list[i]);
        }
        assert_eq!((&now[3]["favorite"], &now[3]["later"]["x"], now.len()), (&json!(true), &json!(1), 6));
    }

    #[test]
    fn damaged_settings_are_kept() {
        let _h = util::scratch::home();
        fs::create_dir_all(conf_dir()).unwrap();
        fs::write(settings_file(), "{\"sgdb_key\": \"mine\", ").unwrap();
        save_settings(&[("view", "list".into())]);
        assert_eq!(settings().view, "list");
        let kept = util::listdir(&conf_dir()).into_iter().find(|f| f.starts_with("settings.json.damaged-")).unwrap();
        assert!(fs::read_to_string(join(&conf_dir(), &kept)).unwrap().contains("mine"));
    }

    #[test]
    fn saving_an_edit_keeps_the_play_session() {
        let _h = util::scratch::home();
        put_entry(&entry("a")).unwrap();
        let open = get_entry("a").unwrap();
        // the game ends while its window is open
        add_playtime("a", 3600.0);
        let mut edited = open.clone();
        edited.name = "New name".into();
        let (old, new) = save_edit(&open, &edited).unwrap();
        assert_eq!((old.name.as_str(), new.name.as_str(), new.playtime), ("A", "New name", 3600));
        assert!(get_entry("a").unwrap().last_played > 0 && get_entry("a").unwrap().playtime == 3600);
    }

    /// (what `two_vessels_at_once` starts: nothing on its own)
    #[test]
    fn another_vessel() {
        if let Ok(dir) = std::env::var("VESSEL_TEST_HOME") {
            util::scratch::set(&dir);
            for _ in 0..40 {
                add_playtime("shortcut", 1.0);
            }
        }
    }

    #[test]
    fn two_vessels_at_once() {
        let h = util::scratch::home();
        put_entry(&entry("shortcut")).unwrap();
        put_entry(&entry("window")).unwrap();
        let mut others: Vec<_> = (0..2).map(|_| {
            std::process::Command::new(std::env::current_exe().unwrap()).args(["store::tests::another_vessel", "--exact"])
                .env("VESSEL_TEST_HOME", &h.dir).stdout(std::process::Stdio::null()).spawn().unwrap()
        }).collect();
        let threads: Vec<_> = (0..2).map(|_| std::thread::spawn(|| {
            for _ in 0..40 {
                update_entry("window", |e| e.playtime += 1).unwrap();
            }
        })).collect();
        for t in threads {
            t.join().unwrap();
        }
        for o in &mut others {
            assert!(o.wait().unwrap().success());
        }
        assert_eq!((get_entry("window").unwrap().playtime, get_entry("shortcut").unwrap().playtime), (80, 80));
        assert!(!util::listdir(&conf_dir()).iter().any(|f| f.ends_with(".tmp")));
    }
}
