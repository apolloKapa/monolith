//! library.json and settings.json, in the same format the Python Vessel wrote.

use crate::util::{self, join};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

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
    // (a link, into a folder of dotfiles or a synced one, stays one: what it points to is written)
    let path = &if fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) { util::resolve(path) } else { path.to_string() };
    // beside it first, then swapped in: a crash or a full disk leaves the old one as it was. (A name of
    // its own each time: two Vessels writing at once took each other's away)
    let tmp = format!("{path}.{}-{}.tmp", std::process::id(), util::random_hex(6));
    let done = (|| {
        // (the user's own: what they play, a key, a password's hash)
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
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
    /// …and the newest DWProton
    pub auto_dw: bool,
    pub wine: String,
    pub windows_runner: String,
    pub prefix_root: String,
    pub use_umu: bool,
    pub show_nsfw: bool,
    pub blur_nsfw: bool,
    pub sgdb_key: String,
    /// a game's page looks it up on Steam by itself
    pub look_up: bool,
    /// a game's saves are copied after it was played
    pub save_backups: bool,
    /// where those copies go ("": in Vessel's own folder)
    pub saves_dir: String,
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

fn get_list(m: &Map<String, Value>, k: &str) -> Vec<String> {
    m.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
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
        auto_dw: get_bool(&m, "auto_dw", false),
        wine: get_str(&m, "wine", ""),
        windows_runner: get_str(&m, "windows_runner", "proton"),
        prefix_root: get_str(&m, "prefix_root", &default_prefix_root()),
        use_umu: get_bool(&m, "use_umu", true),
        show_nsfw: get_bool(&m, "show_nsfw", false),
        blur_nsfw: get_bool(&m, "blur_nsfw", true),
        sgdb_key: get_str(&m, "sgdb_key", ""),
        look_up: get_bool(&m, "look_up", true),
        save_backups: get_bool(&m, "save_backups", true),
        saves_dir: get_str(&m, "saves_dir", ""),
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

/// changes some settings in settings.json (the rest stay as they are). An error: nothing was changed
pub fn save_settings(changes: &[(&str, Value)]) -> Result<(), String> {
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
    /// its number on Steam ("" not looked up yet, "-" it isn't there)
    pub steam: String,
    /// how long it takes, as you typed it on its page (minutes; 0: not)
    pub beat: i64,
    /// where its saves are, as you said on its page (none: Vessel looks for them)
    pub saves: Vec<String>,
    /// the folders it wrote in while it was played
    pub saves_seen: Vec<String>,
    /// its saves aren't copied after it was played
    pub saves_off: bool,
    /// keys this version doesn't know, kept as they are
    pub extra: Map<String, Value>,
}

const KNOWN: &[&str] = &["id", "name", "kind", "exe", "args", "cwd", "runner", "version", "prefix", "env", "wrapper",
    "mangohud", "gamemode", "favorite", "nsfw", "hidden", "vr", "eac", "battleye", "cover", "icon", "added",
    "last_played", "playtime", "steam", "beat", "saves", "saves_seen", "saves_off"];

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
            steam: get_str(m, "steam", ""),
            beat: get_int(m, "beat"),
            saves: get_list(m, "saves"),
            saves_seen: get_list(m, "saves_seen"),
            saves_off: get_bool(m, "saves_off", false),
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
        m.insert("steam".into(), s(&self.steam));
        m.insert("beat".into(), self.beat.into());
        m.insert("saves".into(), self.saves.clone().into());
        m.insert("saves_seen".into(), self.saves_seen.clone().into());
        m.insert("saves_off".into(), self.saves_off.into());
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

/// (what update_entry says of an entry that was removed)
const GONE: &str = "it isn't in the library any more";

pub fn update_entry(eid: &str, change: impl FnOnce(&mut Entry)) -> Result<Entry, String> {
    change_library(|lib| {
        let v = lib.iter_mut().find(|v| id_of(v) == eid).ok_or(GONE)?;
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

/// (tests only: Vessel itself counts through `try_add_playtime`, which keeps what can't be written, #920)
#[cfg(test)]
pub fn add_playtime(eid: &str, seconds: f64) {
    if let Err(e) = try_add_playtime(eid, seconds, util::now_secs()) {
        eprintln!("vessel: couldn't count the playtime of {eid}: {e}");
    }
}

/// counts a play session that ended at `ended`. Ok(false): its entry is gone, there's nothing to count it on.
/// An error means nothing was written, so trying again later counts it once (#920)
pub fn try_add_playtime(eid: &str, seconds: f64, ended: i64) -> Result<bool, String> {
    let secs = seconds.max(0.0) as i64;
    let done = update_entry(eid, |e| {
        e.playtime += secs;
        e.last_played = e.last_played.max(ended);
    });
    match done {
        Ok(_) => Ok(true),
        Err(e) if e == GONE => Ok(false),
        Err(e) => Err(e),
    }
}

// ---- logs ------------------------------------------------------------------------------------

/// logs older than this go when Vessel starts
const LOG_DAYS: u64 = 30;

/// the log of a start that may not happen: written beside the last one, which stays until this one's
/// program really runs (#957)
pub struct NewLog {
    pub file: fs::File,
    /// where it's written meanwhile ("" once it has its place)
    tmp: String,
    path: String,
}

/// a new, empty log (what a program says can have names and folders in it: only the user may read it)
pub fn new_log(name: &str) -> std::io::Result<NewLog> {
    let dir = logs_dir();
    fs::create_dir_all(&dir)?;
    private(&dir, 0o700);
    let path = join(&dir, &format!("{name}.log"));
    let tmp = join(&dir, &format!("{name}.{}.new.log", util::random_hex(6)));
    let file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    Ok(NewLog { file, tmp, path })
}

impl NewLog {
    /// where no log can be written (a full or read-only drive): the game starts all the same
    pub fn nowhere() -> std::io::Result<NewLog> {
        Ok(NewLog { file: fs::OpenOptions::new().write(true).open("/dev/null")?, tmp: String::new(), path: String::new() })
    }

    /// its program runs: this is its log now, in the last one's place
    pub fn started(mut self) -> std::io::Result<()> {
        if self.tmp.is_empty() {
            return Ok(());
        }
        fs::rename(&self.tmp, &self.path)?;
        self.tmp.clear();
        Ok(())
    }

    /// its program never ran: the last log stays, with this start and why it failed at its end
    pub fn failed(self, why: &str) {
        if self.tmp.is_empty() {
            return;
        }
        let tried = fs::read_to_string(&self.tmp).unwrap_or_default();
        if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&self.path) {
            private(&self.path, 0o600);
            let gap = if f.metadata().is_ok_and(|m| m.len() > 0) { "\n" } else { "" };
            let _ = writeln!(f, "{gap}{tried}# It didn't start: {why}");
        }
    }
}

impl Drop for NewLog {
    fn drop(&mut self) {
        if !self.tmp.is_empty() {
            let _ = fs::remove_file(&self.tmp);
        }
    }
}

/// what the window shows of a log
#[derive(Debug, Default, PartialEq)]
pub struct LogText {
    /// of a long log: its first lines (when, what and where it was started), else ""
    pub head: String,
    pub text: String,
    /// how many bytes between `head` and `text` aren't here (0: it's all in `text`)
    pub left_out: u64,
}

/// a log's text, with at most about `limit` bytes of it read. Of a longer one: the lines Vessel wrote at
/// its start and its end, from a whole line on (in one very long line: from a whole letter) (#955, #956)
pub fn read_log(path: &str, limit: u64) -> std::io::Result<LogText> {
    use std::io::{Read, Seek, SeekFrom};
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut f = fs::File::open(path)?;
    let start = f.metadata()?.len().saturating_sub(limit);
    let mut head = Vec::new();
    if start > 0 {
        Read::by_ref(&mut f).take(4096).read_to_end(&mut head)?;
        f.seek(SeekFrom::Start(start))?;
    }
    // (no more than `limit`, also of a log that grows meanwhile)
    let mut end = Vec::new();
    f.take(limit).read_to_end(&mut end)?;
    if start == 0 {
        return Ok(LogText { text: text(&end), ..Default::default() });
    }
    let whole_lines: usize = head.split_inclusive(|b| *b == b'\n').take_while(|l| l.starts_with(b"#") && l.ends_with(b"\n")).map(|l| l.len()).sum();
    head.truncate(whole_lines);
    let cut = match end.iter().take(16_384).position(|b| *b == b'\n') {
        Some(i) => i + 1,
        None => end.iter().take(3).take_while(|b| (**b & 0xC0) == 0x80).count(),
    };
    let from = start + cut as u64;
    if head.len() as u64 >= from {
        // (the first lines reach into the end: nothing is left out)
        head.truncate(from as usize);
        head.extend_from_slice(&end[cut..]);
        return Ok(LogText { text: text(&head), ..Default::default() });
    }
    Ok(LogText { head: text(&head), text: text(&end[cut..]), left_out: from - head.len() as u64 })
}

/// (not through a link: that's a place somebody chose, with its own rights)
fn private(path: &str, mode: u32) {
    if !util::islink(path) {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
}

/// what older Vessels left readable for everybody is made private, and old logs go
pub fn tidy_logs() {
    if util::isfile(&settings_file()) {
        private(&settings_file(), 0o600);
    }
    let dir = logs_dir();
    if !util::isdir(&dir) {
        return;
    }
    private(&dir, 0o700);
    for name in util::listdir(&dir).into_iter().filter(|n| n.ends_with(".log")) {
        let path = join(&dir, &name);
        let old = fs::symlink_metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() > LOG_DAYS * 86_400);
        if old {
            let _ = fs::remove_file(&path);
        } else {
            private(&path, 0o600);
        }
    }
}

/// the logs of an entry that's gone
pub fn remove_logs(eid: &str) {
    for end in ["", "-tool", "-install"] {
        remove_file(&logs_dir(), &format!("{eid}{end}.log"));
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
    fn a_linked_file_stays_a_link() {
        let h = util::scratch::home();
        let (real, link) = (join(&h.dir, "dots/library.json"), join(&h.dir, "library.json"));
        util::scratch::put(&real, "{}");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_json(&link, &serde_json::json!({"a": 1})).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(read_json(&real), Some(serde_json::json!({"a": 1})));
    }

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
    fn logs_are_the_user_s_and_old_ones_go() {
        let _h = util::scratch::home();
        let mode = |p: &str| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // as an older Vessel left them
        let (new, old) = (join(&logs_dir(), "a.log"), join(&logs_dir(), "quick.log"));
        for p in [&new, &old] {
            util::scratch::put(p, "in /home/somebody");
            fs::set_permissions(p, fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::set_permissions(logs_dir(), fs::Permissions::from_mode(0o755)).unwrap();
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(31 * 86_400);
        fs::File::open(&old).unwrap().set_times(fs::FileTimes::new().set_modified(long_ago)).unwrap();
        util::scratch::put(&settings_file(), "{\"sgdb_key\": \"mine\"}");
        tidy_logs();
        assert_eq!((mode(&logs_dir()), mode(&new), mode(&settings_file())), (0o700, 0o600, 0o600));
        assert!(!util::lexists(&old));
        // new ones, one over an open one, and new settings
        fs::set_permissions(&new, fs::Permissions::from_mode(0o644)).unwrap();
        for name in ["a", "b", "b-tool", "b-install"] {
            new_log(name).unwrap().started().unwrap();
            assert_eq!(mode(&join(&logs_dir(), &format!("{name}.log"))), 0o600);
        }
        remove_logs("b");
        assert_eq!(util::listdir(&logs_dir()), ["a.log"]);
        put_entry(&entry("a")).unwrap();
        assert_eq!(mode(&library_file()), 0o600);
    }

    #[test]
    fn a_start_that_fails_keeps_the_last_log() {
        let _h = util::scratch::home();
        let path = join(&logs_dir(), "a.log");
        let mut log = new_log("a").unwrap();
        writeln!(log.file, "# first\n\nplayed for an hour").unwrap();
        log.started().unwrap();
        // the next start never runs: the last session is still there, with why at its end
        let mut log = new_log("a").unwrap();
        writeln!(log.file, "# second\n").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("played for an hour"));
        log.failed("sh: No such file or directory");
        assert_eq!(fs::read_to_string(&path).unwrap(), "# first\n\nplayed for an hour\n\n# second\n\n# It didn't start: sh: No such file or directory\n");
        // one that runs takes its place; a start given up on leaves nothing behind
        let mut log = new_log("a").unwrap();
        writeln!(log.file, "# third").unwrap();
        log.started().unwrap();
        drop(new_log("a").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# third\n");
        // with no log before it, the failed start is the log
        new_log("b").unwrap().failed("no");
        assert_eq!(fs::read_to_string(join(&logs_dir(), "b.log")).unwrap(), "# It didn't start: no\n");
        let mut names = util::listdir(&logs_dir());
        names.sort();
        assert_eq!(names, ["a.log", "b.log"]);
    }

    #[test]
    fn a_long_log_is_read_from_its_end_only() {
        let h = util::scratch::home();
        let path = join(&h.dir, "long.log");
        // a short one comes whole
        fs::write(&path, "# when\n# what\n\nline\n").unwrap();
        assert_eq!(read_log(&path, 1000).unwrap(), LogText { text: "# when\n# what\n\nline\n".into(), ..Default::default() });
        // a long one: its first lines, then its end from a whole line on
        let lines: String = (0..1000).map(|i| format!("line {i:04} Ω\n")).collect();
        fs::write(&path, format!("# when\n# what\n# in where\n\n{lines}")).unwrap();
        let l = read_log(&path, 100).unwrap();
        assert_eq!(l.head, "# when\n# what\n# in where\n");
        assert!(l.text.starts_with("line 09") && l.text.ends_with("line 0999 Ω\n") && l.text.len() <= 100 && !l.text.contains('\u{FFFD}'));
        assert_eq!(l.head.len() as u64 + l.left_out + l.text.len() as u64, fs::metadata(&path).unwrap().len());
        // one long line that is cut inside a letter starts at the next whole one
        fs::write(&path, format!("Ω{}", "a".repeat(399_999))).unwrap();
        let l = read_log(&path, 400_000).unwrap();
        assert!(l.text == "a".repeat(399_999) && l.head.is_empty() && l.left_out == 2);
        // hardly longer than what is read: nothing is left out twice
        fs::write(&path, "# when\n# what\n\nabc\ndef\n").unwrap();
        let l = read_log(&path, 12).unwrap();
        assert_eq!((l.head.as_str(), l.text.as_str(), l.left_out), ("", "# when\n# what\n\nabc\ndef\n", 0));
        assert!(read_log(&join(&h.dir, "none.log"), 100).is_err());
    }

    #[test]
    fn playtime_that_cannot_be_saved_is_not_counted_twice() {
        let _h = util::scratch::home();
        put_entry(&entry("a")).unwrap();
        let good = fs::read(library_file()).unwrap();
        fs::write(library_file(), "[{").unwrap();
        assert!(try_add_playtime("a", 600.0, 1000).is_err());
        fs::write(library_file(), good).unwrap();
        assert_eq!(try_add_playtime("a", 600.0, 1000), Ok(true));
        let e = get_entry("a").unwrap();
        assert_eq!((e.playtime, e.last_played), (600, 1000));
        // (an older session saved late doesn't turn "last played" back; one of a removed entry is let go)
        assert_eq!(try_add_playtime("a", 60.0, 900), Ok(true));
        assert_eq!(get_entry("a").unwrap().last_played, 1000);
        assert_eq!(try_add_playtime("gone", 60.0, 900), Ok(false));
    }

    #[test]
    fn damaged_settings_are_kept() {
        let _h = util::scratch::home();
        fs::create_dir_all(conf_dir()).unwrap();
        fs::write(settings_file(), "{\"sgdb_key\": \"mine\", ").unwrap();
        save_settings(&[("view", "list".into())]).unwrap();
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
