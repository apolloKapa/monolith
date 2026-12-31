//! A game's saves: where they are, a copy after each time it was played, and putting one back.
//!
//! Where they are comes from what you say on the game's page, else from Ludusavi's list (made from PCGamingWiki),
//! else from what the game left in its prefix and in its own folder. The copies are plain folders, so they can be opened without
//! Vessel: <saves folder>/<entry>/<when>/, each with a backup.json and the places in it as 0, 1, 2…

use crate::store::{self, Entry, Settings};
use crate::util::{self, basename, dirname, isdir, join, joins, lexists};
use crate::{files, net, runners};
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

const LIST_URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";
/// how old the list may get before a newer one is asked for
const LIST_DAYS: u64 = 14;
/// the copies Vessel makes by itself that are kept, for each game
pub const KEEP: usize = 10;
/// a folder bigger than this has more than saves in it: what's in it is looked at piece by piece, and a file as
/// big as this isn't a save
const BIG: u64 = 64 << 20;
/// more than this isn't copied by itself after each time it was played
pub const MOST: u64 = 500 << 20;

pub fn default_root() -> String {
    join(&store::data_dir(), "saves")
}

/// where the copies go
pub fn root(s: &Settings) -> String {
    let d = s.saves_dir.trim();
    if d.is_empty() { default_root() } else { util::expanduser(d) }
}

// ---- Ludusavi's list ---------------------------------------------------------------------------

/// what the list says about one game
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub name: String,
    /// a place as it's written there ("<winAppData>/Game/*.sav"), and the systems it's for (none: any)
    files: Vec<(String, Vec<String>)>,
    /// some of it is in the registry, which isn't copied
    pub registry: bool,
}

fn list_file() -> String {
    joins(&[&util::xdg("XDG_CACHE_HOME", ".cache"), "vessel", "save-places.yaml"])
}

/// the list, downloaded when there's none or it's old (2.4 MB; nothing about your games is sent). A new one that
/// can't be had: the old one goes on being used
pub fn list(get: bool) -> Option<String> {
    let path = list_file();
    let old = fs::metadata(&path).and_then(|m| m.modified()).ok()
        .is_none_or(|t| SystemTime::now().duration_since(t).is_ok_and(|d| d.as_secs() > LIST_DAYS * 86400));
    if old && get && !crate::about::offline() {
        match net::http_get(LIST_URL, &[], 180) {
            Ok(d) if d.len() > 1 << 20 && d.windows(9).any(|w| w == b"\n  files:") => {
                let tmp = format!("{path}.{}", util::random_hex(6));
                let _ = fs::create_dir_all(dirname(&path));
                if fs::write(&tmp, &d).and_then(|_| fs::rename(&tmp, &path)).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            }
            Ok(_) => eprintln!("vessel: the list of save places isn't one"),
            Err(e) => eprintln!("vessel: couldn't get the list of save places: {e}"),
        }
    }
    fs::read_to_string(&path).ok()
}

/// a name as it's compared: letters and digits alone ("NieR: Automata™" is "nier automata")
pub fn plain(name: &str) -> String {
    util::fold(name).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// a key of the list without its quotes
fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.starts_with('"') {
        return serde_json::from_str(s).unwrap_or_else(|_| s.trim_matches('"').to_string());
    }
    match s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        Some(x) => x.replace("''", "'"),
        None => s.to_string(),
    }
}

/// a game in the list: by its Steam number, else by its name
pub fn find(text: &str, steam: &str, name: &str) -> Option<Listed> {
    // where a game's lines start and end: its name is at the edge, all the rest is further in
    let around = |at: usize| {
        let mut start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        while start > 0 && text[start..].starts_with(' ') {
            start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        }
        let mut end = text[start..].find('\n').map_or(text.len(), |i| start + i + 1);
        while text[end..].starts_with(' ') {
            end = text[end..].find('\n').map_or(text.len(), |i| end + i + 1);
        }
        &text[start..end]
    };
    if !steam.is_empty() && steam.bytes().all(|b| b.is_ascii_digit()) {
        if let Some(i) = text.find(&format!("\n  steam:\n    id: {steam}\n")) {
            return Some(read_game(around(i + 1)));
        }
    }
    let by_name = |want: &str| {
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            if !line.starts_with([' ', '#', '\n', '-']) && plain(&unquote(line.trim_end().trim_end_matches(" {}").trim_end_matches(':'))) == want {
                return Some(around(at));
            }
            at += line.len();
        }
        None
    };
    let want = plain(name);
    if want.is_empty() {
        return None;
    }
    let g = by_name(&want)?;
    // (another name of a game that's further on in it)
    match g.lines().find_map(|l| l.strip_prefix("  alias: ")) {
        Some(a) => by_name(&plain(&unquote(a))).map(read_game),
        None => Some(read_game(g)),
    }
}

/// one game's lines read (the list has always the same shape: two spaces further in for each level)
fn read_game(text: &str) -> Listed {
    let mut g = Listed::default();
    let mut part = "";
    // the place being read: its path, its tags, its systems
    let mut now: Option<(String, Vec<String>, Vec<String>)> = None;
    let done = |now: &mut Option<(String, Vec<String>, Vec<String>)>, g: &mut Listed, registry: bool| {
        if let Some((path, tags, os)) = now.take().filter(|n| n.1.is_empty() || n.1.iter().any(|t| t == "save")) {
            let _ = tags;
            if registry { g.registry = true } else { g.files.push((path, os)) }
        }
    };
    for (i, line) in text.lines().enumerate() {
        let deep = line.len() - line.trim_start().len();
        let bare = line.trim();
        if i == 0 {
            g.name = unquote(bare.trim_end_matches(" {}").trim_end_matches(':'));
        } else if deep == 2 {
            done(&mut now, &mut g, part == "registry:");
            part = bare;
        } else if (part == "files:" || part == "registry:") && deep == 4 {
            done(&mut now, &mut g, part == "registry:");
            now = Some((unquote(bare.trim_end_matches(" {}").trim_end_matches(':')), vec![], vec![]));
        } else if let Some((_, tags, os)) = &mut now {
            let word = bare.trim_start_matches("- ");
            if let Some(o) = word.strip_prefix("os: ") {
                os.push(o.to_string());
            } else if bare.starts_with("- ") && !word.contains(':') {
                tags.push(word.to_string());
            }
        }
    }
    done(&mut now, &mut g, part == "registry:");
    g
}

// ---- where they are ----------------------------------------------------------------------------

/// how the places were found
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum From {
    #[default]
    Nowhere,
    /// said on the game's page
    You,
    List,
    /// found by itself: what the game left in its prefix and its folder
    Seen,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    pub from: From,
    pub paths: Vec<String>,
    /// the list says some of its saves are in the registry
    pub registry: bool,
}

/// the user folders of a prefix (Proton's is "steamuser")
fn users(e: &Entry, s: &Settings) -> Vec<String> {
    if e.runner == "native" {
        return vec![];
    }
    let dir = joins(&[&runners::wine_prefix(e, s), "drive_c", "users"]);
    util::listdir(&dir).into_iter().filter(|u| u != "Public").map(|u| join(&dir, &u)).filter(|u| isdir(u) && !util::islink(u)).collect()
}

/// folders that are more than one game's saves: never copied whole, and never replaced
fn too_much(p: &str, e: &Entry, s: &Settings) -> bool {
    let mut much = vec![util::home(), util::config_home(), util::data_home(), dirname(&util::expanduser(&e.exe)), files::game_folder(e), root(s)];
    if e.runner != "native" {
        much.push(join(&runners::wine_prefix(e, s), "drive_c"));
    }
    for u in users(e, s) {
        for d in ["", "Documents", "Documents/My Games", "My Documents", "Saved Games", "AppData", "AppData/Roaming", "AppData/Local", "AppData/LocalLow", "Desktop", "Downloads"] {
            much.push(join(&u, d).trim_end_matches('/').to_string());
        }
    }
    let p = util::normpath(p);
    let real = util::realpath(&p);
    p == "/" || much.iter().filter(|m| !m.is_empty()).any(|m| util::within(&util::normpath(m), &p) || util::within(&util::realpath(m), &real))
}

/// what's there for a path with * and ? in it. `any`: big and small letters are the same, as for Windows
fn matches(start: &str, rest: &str, any: bool) -> Vec<String> {
    let mut at = vec![start.to_string()];
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    for (i, part) in parts.iter().copied().enumerate() {
        if part == ".." {
            return vec![];
        }
        // (everything below: the folder it's in is the place)
        if part == "**" {
            break;
        }
        let wild = part.contains(['*', '?']);
        let re = if wild || any {
            let mut r = String::from(if any { "(?i)^" } else { "^" });
            for c in part.chars() {
                match c {
                    '*' => r.push_str(".*"),
                    '?' => r.push('.'),
                    c => r.push_str(&regex::escape(&c.to_string())),
                }
            }
            Regex::new(&(r + "$")).ok()
        } else {
            None
        };
        at = at.iter().flat_map(|d| {
            let straight = join(d, part);
            if !wild && lexists(&straight) {
                return vec![straight];
            }
            match &re {
                Some(re) => util::listdir(d).iter().filter(|n| re.is_match(n)).map(|n| join(d, n)).collect(),
                None => vec![],
            }
        // (many folders on the way are a mistake of the list's; the files at its end are all saves)
        }).take(if i + 1 == parts.len() { usize::MAX } else { 300 }).collect();
    }
    at.retain(|p| p != start && util::exists(p));
    at
}

/// one place of the list on this PC: the files and folders it is here (none when there's nothing yet)
fn here(path: &str, e: &Entry, s: &Settings) -> Vec<String> {
    let Some((first, rest)) = path.strip_prefix('<').and_then(|p| p.split_once('>')) else { return vec![] };
    let windows = e.runner != "native";
    let rest = rest.replace("<storeUserId>", "*").replace("<osUserName>", "*").replace("<storeGameId>", if e.steam.is_empty() { "*" } else { &e.steam });
    if rest.contains('<') {
        return vec![];
    }
    let c = join(&runners::wine_prefix(e, s), "drive_c");
    let in_users = |d: &str| users(e, s).iter().map(|u| join(u, d)).collect::<Vec<_>>();
    let starts: Vec<String> = match (first, windows) {
        ("home", true) => users(e, s),
        ("winAppData", true) => in_users("AppData/Roaming"),
        ("winLocalAppData", true) => in_users("AppData/Local"),
        ("winLocalAppDataLow", true) => in_users("AppData/LocalLow"),
        ("winDocuments", true) => [in_users("Documents"), in_users("My Documents")].concat(),
        ("winPublic", true) => vec![join(&c, "users/Public")],
        ("winProgramData", true) => vec![join(&c, "ProgramData")],
        ("winDir", true) => vec![join(&c, "windows")],
        ("home", false) => vec![util::home()],
        ("xdgData", false) => vec![util::data_home()],
        ("xdgConfig", false) => vec![util::config_home()],
        ("base", _) => {
            // (the program is often a few folders into the game's own: the nearest one that has it counts)
            let games = [util::expanduser(&s.games_root), util::home(), c.clone(), join(&c, "Program Files"), join(&c, "Program Files (x86)")];
            let mut d = dirname(&util::expanduser(&e.exe));
            for _ in 0..4 {
                if d.len() < 2 || !util::exists(&e.exe) || games.iter().any(|g| util::within(&util::normpath(g), &util::normpath(&d))) {
                    break;
                }
                let found = matches(&d, &rest, windows);
                if !found.is_empty() {
                    return found;
                }
                d = dirname(&d);
            }
            return vec![];
        }
        _ => return vec![],
    };
    starts.iter().flat_map(|d| matches(d, &rest, windows)).collect()
}

/// each place once, and none inside another one
fn tidy(mut v: Vec<String>) -> Vec<String> {
    v = v.iter().map(|p| util::normpath(p)).collect();
    v.sort();
    v.dedup();
    // (two names for one folder: "My Documents" is a link to Documents in an older prefix)
    let mut out: Vec<(String, String)> = Vec::new();
    for p in v {
        let real = util::realpath(&p);
        if !out.iter().any(|(_, r)| util::within(&real, r)) {
            out.retain(|(_, r)| !util::within(r, &real));
            out.push((p, real));
        }
    }
    out.into_iter().map(|(p, _)| p).collect()
}

/// where a game's saves are. `list`: Ludusavi's, when it's at hand
pub fn places(e: &Entry, s: &Settings, list: Option<&str>) -> Places {
    let good = |v: Vec<String>| tidy(v).into_iter().filter(|p| !too_much(p, e, s)).collect::<Vec<_>>();
    if !e.saves.is_empty() {
        return Places { from: From::You, paths: good(e.saves.iter().map(|p| util::expanduser(p)).collect()), registry: false };
    }
    let os = if e.runner == "native" { "linux" } else { "windows" };
    let listed = list.and_then(|t| find(t, &e.steam, &e.name));
    let registry = listed.as_ref().is_some_and(|g| g.registry) && e.runner != "native";
    if let Some(g) = &listed {
        let found: Vec<String> = g.files.iter().filter(|(_, o)| o.is_empty() || o.iter().any(|o| o == os)).flat_map(|(p, _)| here(p, e, s)).collect();
        let paths = good(found);
        if !paths.is_empty() {
            return Places { from: From::List, paths, registry };
        }
    }
    let mut seen: Vec<String> = still_its(e, s).into_iter().filter(|p| util::exists(p)).collect();
    if e.runner != "native" && alone(e, s) {
        seen.extend(wrote(e, s, SystemTime::UNIX_EPOCH));
    }
    let mut seen: Vec<String> = seen.iter().flat_map(|p| small(p)).collect();
    seen.extend(beside(e, s));
    let seen = good(seen);
    if !seen.is_empty() && seen.len() < 500 {
        return Places { from: From::Seen, paths: seen, registry };
    }
    Places { from: From::Nowhere, paths: vec![], registry }
}

/// the places it was seen to write in, those of the prefix it has now (it may have been given another one since)
fn still_its(e: &Entry, s: &Settings) -> Vec<String> {
    let pfx = util::normpath(&runners::wine_prefix(e, s));
    e.saves_seen.iter().filter(|p| e.runner == "native" || util::within(&util::normpath(p), &pfx)).cloned().collect()
}

/// is the prefix this one's own? (all that's in it is its doing then)
fn alone(e: &Entry, s: &Settings) -> bool {
    store::read_library().is_ok_and(|l| !l.iter().any(|x| x.id != e.id && x.runner != "native" && runners::same_prefix(x, s, e, s)))
}

/// a folder as it is, or the smaller pieces of a big one without the big files in it
fn small(p: &str) -> Vec<String> {
    let mut all = Vec::new();
    if measure(Path::new(p), "", true, &mut all).is_err() || all.is_empty() {
        return vec![];
    }
    if all.iter().map(|f| f.1).sum::<u64>() <= BIG {
        return vec![p.into()];
    }
    // (a program that's installed there: what it saves in its own folder is found by its name)
    let inside = util::listdir(p);
    if util::islink(p) || !isdir(p) || inside.iter().any(|n| [".exe", ".dll"].iter().any(|x| n.to_lowercase().ends_with(x))) {
        return vec![];
    }
    inside.iter().filter(|n| !junk(n)).flat_map(|n| small(&join(p, n))).collect()
}

/// saves in the game's own folder: folders called so, and RPG Maker's files
fn beside(e: &Entry, s: &Settings) -> Vec<String> {
    const NAMES: &[&str] = &["save", "saves", "savegame", "savegames", "savedata", "savedgames", "savefiles", "saveslots"];
    let dir = util::normpath(&files::game_folder(e));
    let shared = [util::home(), util::expanduser(&s.games_root)];
    // (a program lying among others' things: a folder of saves there is anybody's)
    if ["downloads", "desktop"].contains(&basename(&dir).to_lowercase().as_str()) {
        return vec![];
    }
    // (…and the folder of another one in the library is that one's)
    let others: Vec<String> = store::read_library().map(|l| l.iter().filter(|x| x.id != e.id).map(|x| util::normpath(&files::game_folder(x)))
        .filter(|o| *o != dir && util::within(o, &dir)).collect()).unwrap_or_default();
    if !isdir(&dir) || shared.iter().any(|g| util::within(&util::normpath(g), &dir)) {
        return vec![];
    }
    let file = Regex::new(r"(?i)^(save\d+\.(rvdata2?|rxdata|lsd)|.*\.(rpgsave|rmmzsave))$").unwrap();
    let (mut out, mut seen) = (vec![], 0);
    util::walk(&dir, |d, dirs, files| {
        out.extend(files.iter().filter(|f| file.is_match(f)).map(|f| join(d, f)));
        dirs.retain(|n| {
            let p = join(d, n);
            if others.iter().any(|o| util::within(o, &p)) {
                return false;
            }
            let is = NAMES.contains(&plain(n).as_str());
            if is && !util::islink(&p) {
                out.extend(small(&p));
            }
            !is && !junk(n)
        });
        if util::within(d, &dir) && d[dir.len()..].matches('/').count() >= 3 {
            dirs.clear();
        }
        seen += 1;
        seen < 3000
    });
    out
}

/// what isn't a save in a folder Vessel found by itself
fn junk(name: &str) -> bool {
    const NAMES: &[&str] = &["cache", "caches", "code cache", "gpucache", "shadercache", "dawncache", "webcache", "crashes", "crashpad", "crashdumps",
        "crashreportclient", "logs", "temp", "tmp", "inetcache", "service worker"];
    let n = name.to_lowercase();
    NAMES.contains(&n.as_str()) || n.starts_with("webcache_") || n.ends_with(".log") || n.ends_with(".dmp")
}

/// the folders a Windows game wrote in while it was played: those of its user's where programs keep their things
fn wrote(e: &Entry, s: &Settings, since: SystemTime) -> Vec<String> {
    const OTHERS: &[&str] = &["microsoft", "nvidia", "nvidia corporation", "amd", "intel", "d3dscache", "packages", "programs", "unrealengine", "wine",
        "steam", "google", "mozilla", "cef", "vulkan", "fontconfig", "openvr", "epicgameslauncher", "connecteddevicesplatform", "publishers", "my games",
        "dxvk", "music", "pictures", "videos", "downloads", "templates", "my music", "my pictures", "my videos", "my documents"];
    let mut out = Vec::new();
    for u in users(e, s) {
        for at in ["Saved Games", "Documents", "Documents/My Games", "AppData/Roaming", "AppData/Local", "AppData/LocalLow"] {
            let d = join(&u, at);
            // (plain Wine links Documents to your own: what changed there may be anybody's)
            if util::islink(&d) || util::islink(&dirname(&d)) {
                continue;
            }
            for n in util::listdir(&d) {
                let p = join(&d, &n);
                if !OTHERS.contains(&n.to_lowercase().as_str()) && !junk(&n) && isdir(&p) && !util::islink(&p) && newer_in(&p, since) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// was a file in this folder written since then?
fn newer_in(dir: &str, since: SystemTime) -> bool {
    let (mut found, mut seen) = (false, 0);
    util::walk(dir, |d, dirs, files| {
        dirs.retain(|n| !junk(n));
        seen += files.len();
        found = files.iter().any(|f| !junk(f) && fs::symlink_metadata(join(d, f)).and_then(|m| m.modified()).is_ok_and(|t| t >= since));
        !found && seen < 20_000
    });
    found
}

// ---- copies ------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub dir: String,
    /// the game's name when it was made
    pub name: String,
    pub at: i64,
    /// made by Vessel itself (only so many of those are kept)
    pub auto: bool,
    /// made before another one was put back
    pub before: bool,
    pub bytes: u64,
    pub files: u64,
    print: String,
    items: Vec<Item>,
}

/// a place in a copy: what it's measured from ("prefix", "game", "home"; "" from the top), the rest of its path
#[derive(Clone, Debug, PartialEq)]
struct Item {
    from: String,
    path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    New(Backup),
    /// nothing changed since the last one
    Same,
    /// it has no saves yet, or nobody knows where
    Nothing,
}

/// where a place is, said so that it's found again when the prefix or the game has moved
fn item_of(p: &str, e: &Entry, s: &Settings) -> Item {
    let mut from = vec![];
    if e.runner != "native" {
        from.push(("prefix", runners::wine_prefix(e, s)));
    }
    from.push(("game", files::game_folder(e)));
    from.push(("home", util::home()));
    for (name, dir) in from {
        // (no folder of its own: a program started by its name alone)
        if dir.is_empty() {
            continue;
        }
        let dir = util::normpath(&dir);
        if dir != "/" && p != dir && util::within(p, &dir) {
            return Item { from: name.into(), path: p[dir.len()..].trim_start_matches('/').into() };
        }
    }
    Item { from: String::new(), path: p.into() }
}

/// …and where that is now. (backup.json can come from another PC, or be edited: nothing outside, nothing too big)
fn place_of(i: &Item, e: &Entry, s: &Settings) -> Result<String, String> {
    let no = || format!("“{}” isn't a place saves can be put back to", i.path);
    if i.path.is_empty() || i.path.split('/').any(|p| p == "..") {
        return Err(no());
    }
    let p = match i.from.as_str() {
        "prefix" if e.runner == "native" => return Err("these are a Windows game's saves, and this one isn't".into()),
        "prefix" => {
            let mut rel = i.path.clone();
            // (Proton calls its user "steamuser", Wine by your own name)
            let parts: Vec<&str> = i.path.split('/').collect();
            if parts.len() > 3 && parts[..2] == ["drive_c", "users"] && parts[2] != "Public" {
                let there = users(e, s);
                if !there.iter().any(|u| basename(u) == parts[2]) {
                    if let Some(u) = there.first() {
                        rel = format!("drive_c/users/{}/{}", basename(u), parts[3..].join("/"));
                    }
                }
            }
            join(&runners::wine_prefix(e, s), &rel)
        }
        // (copies made before 8.2.0's last days called a whole path so, for a program without a folder)
        "game" if util::within(&format!("/{}", i.path), &util::home()) => format!("/{}", i.path),
        "game" => match files::game_folder(e) {
            d if d.is_empty() => return Err("its folder isn't there".into()),
            d => join(&d, &i.path),
        },
        "home" => join(&util::home(), &i.path),
        "" if i.path.starts_with('/') => i.path.clone(),
        _ => return Err(no()),
    };
    if too_much(&p, e, s) { Err(no()) } else { Ok(p) }
}

/// every file of a place, for its size and to see whether anything changed
fn measure(at: &Path, rel: &str, skip: bool, out: &mut Vec<(String, u64, i64)>) -> std::io::Result<()> {
    let m = fs::symlink_metadata(at)?;
    if m.is_dir() {
        let mut inside: Vec<_> = fs::read_dir(at)?.collect::<Result<_, _>>()?;
        inside.sort_by_key(|i| i.file_name());
        for i in inside {
            let n = i.file_name().to_string_lossy().into_owned();
            if !(skip && junk(&n)) {
                measure(&i.path(), &format!("{rel}/{n}"), skip, out)?;
            }
        }
    } else if m.is_file() || m.is_symlink() {
        out.push((rel.to_string(), if m.is_file() { m.len() } else { 0 }, m.mtime() * 1_000_000_000 + m.mtime_nsec()));
    }
    Ok(())
}

/// a copy of a file or folder with its times (some games show a save's date from there); links stay links
fn copy(from: &Path, to: &Path, skip: bool) -> std::io::Result<()> {
    let m = fs::symlink_metadata(from)?;
    if m.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if m.is_dir() {
        fs::create_dir(to)?;
        for i in fs::read_dir(from)? {
            let i = i?;
            if !(skip && junk(&i.file_name().to_string_lossy())) {
                copy(&i.path(), &to.join(i.file_name()), skip)?;
            }
        }
        return fs::set_permissions(to, m.permissions());
    }
    if m.is_file() {
        fs::copy(from, to)?;
        // (one that can't be written in keeps the time of the copy)
        if let (Ok(f), Ok(t)) = (fs::File::options().write(true).open(to), m.modified()) {
            let _ = f.set_modified(t);
        }
    }
    Ok(())
}

fn folder(e: &Entry, s: &Settings) -> String {
    join(&root(s), &e.id.replace('/', "_"))
}

fn lock(s: &Settings) -> Result<util::FileLock, String> {
    let r = root(s);
    fs::create_dir_all(&r).map_err(|x| format!("{r}: {x}"))?;
    util::lock_file(&join(&r, ".lock"), 60.0).map_err(|x| format!("{r}: {x}"))
}

/// what a backup.json says; None: the copy isn't whole
fn read(dir: &str) -> Option<Backup> {
    let v = store::read_json(&join(dir, "backup.json"))?;
    let items: Vec<Item> = v["places"].as_array()?.iter().map(|p| Item { from: p["from"].as_str().unwrap_or("?").into(), path: p["path"].as_str().unwrap_or("").into() }).collect();
    Some(Backup {
        dir: dir.into(),
        name: v["name"].as_str()?.into(),
        at: v["at"].as_i64()?,
        auto: v["auto"].as_bool().unwrap_or(false),
        before: v["before"].as_bool().unwrap_or(false),
        bytes: v["bytes"].as_u64().unwrap_or(0),
        files: v["files"].as_u64().unwrap_or(0),
        print: v["print"].as_str().unwrap_or("").into(),
        items,
    })
}

fn in_folder(dir: &str) -> Vec<Backup> {
    util::listdir(dir).iter().filter(|n| !n.starts_with('.')).filter_map(|n| read(&join(dir, n))).collect()
}

/// a game's copies, newest first: its own, and those of one of the same name that isn't in the library any more
/// (removed and added again, or from another PC)
pub fn backups(e: &Entry, s: &Settings) -> Vec<Backup> {
    let own = folder(e, s);
    let mut out = in_folder(&own);
    if let Ok(lib) = store::read_library() {
        let r = root(s);
        for n in util::listdir(&r) {
            let d = join(&r, &n);
            if d != own && !n.starts_with('.') && !lib.iter().any(|x| x.id == n) {
                out.extend(in_folder(&d).into_iter().filter(|b| plain(&b.name) == plain(&e.name)));
            }
        }
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.dir.cmp(&a.dir)));
    out
}

/// copies a game's saves. `most`: more bytes than this are left (an error says so)
pub fn back_up(e: &Entry, s: &Settings, p: &Places, auto: bool, before: bool, most: Option<u64>) -> Result<Made, String> {
    back_up_beside(e, s, p, auto, before, most, "")
}

/// …`stays`: a copy that isn't one of the old ones to go (the one that's about to be put back)
fn back_up_beside(e: &Entry, s: &Settings, p: &Places, auto: bool, before: bool, most: Option<u64>, stays: &str) -> Result<Made, String> {
    let there: Vec<String> = p.paths.iter().filter(|x| util::exists(x) && !too_much(x, e, s)).cloned().collect();
    if there.is_empty() {
        return Ok(Made::Nothing);
    }
    let skip = p.from == From::Seen;
    let items: Vec<Item> = there.iter().map(|x| item_of(x, e, s)).collect();
    let mut all = Vec::new();
    for (n, x) in there.iter().enumerate() {
        measure(Path::new(&util::realpath(x)), &format!("{n}"), skip, &mut all).map_err(|er| format!("{x}: {er}"))?;
    }
    if all.is_empty() {
        return Ok(Made::Nothing);
    }
    let bytes: u64 = all.iter().map(|f| f.1).sum();
    if most.is_some_and(|m| bytes > m) {
        return Err(format!("its saves are {}, too much to copy each time", size(bytes)));
    }
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for i in &items {
        h.update(format!("{}:{}\n", i.from, i.path));
    }
    for (f, len, time) in &all {
        h.update(format!("{f}\0{len}\0{time}\n"));
    }
    let print = hex::encode(h.finalize());
    let _one = lock(s)?;
    let dir = folder(e, s);
    let mut own = in_folder(&dir);
    own.sort_by_key(|b| b.at);
    if let Some(b) = own.last().filter(|b| b.print == print) {
        // (you ask for one, and Vessel made the same by itself: that one is yours now, and stays)
        if !auto && b.auto {
            let f = join(&b.dir, "backup.json");
            let mut v = store::read_json(&f).ok_or_else(|| format!("{f} can't be read"))?;
            v["auto"] = false.into();
            v["before"] = false.into();
            store::write_json(&f, &v).map_err(|x| format!("{f}: {x}"))?;
            return read(&b.dir).map(Made::New).ok_or_else(|| format!("{f} can't be read"));
        }
        return Ok(Made::Same);
    }
    fs::create_dir_all(&dir).map_err(|x| format!("{dir}: {x}"))?;
    // (what a Vessel that was ended in the middle left)
    for n in util::listdir(&dir).iter().filter(|n| n.starts_with(".part-")) {
        let _ = fs::remove_dir_all(join(&dir, n));
    }
    let at = util::now_secs();
    let part = join(&dir, &format!(".part-{}", util::random_hex(6)));
    let done = (|| {
        fs::create_dir(&part).map_err(|x| format!("{part}: {x}"))?;
        for (n, x) in there.iter().enumerate() {
            copy(Path::new(&util::realpath(x)), &Path::new(&part).join(n.to_string()), skip).map_err(|er| format!("{x}: {er}"))?;
        }
        let places: Vec<Value> = items.iter().map(|i| json!({"from": i.from, "path": i.path})).collect();
        let about = json!({"name": e.name, "at": at, "auto": auto, "before": before, "bytes": bytes, "files": all.len(), "print": print, "places": places});
        store::write_json(&join(&part, "backup.json"), &about).map_err(|x| x.to_string())?;
        let place = util::unique_dir(&dir, &util::strftime("%Y-%m-%d %H.%M.%S", at));
        fs::rename(&part, &place).map_err(|x| format!("{place}: {x}"))?;
        read(&place).ok_or_else(|| format!("{place} can't be read back"))
    })();
    let new = match done {
        Ok(b) => b,
        Err(x) => {
            let _ = fs::remove_dir_all(&part);
            return Err(x);
        }
    };
    // the oldest of Vessel's own go; those you made stay. (Those from before one was put back are counted for
    // themselves: trying a few didn't use to leave any of the games played)
    let old: Vec<&Backup> = own.iter().filter(|b| auto && b.auto && b.before == before && b.dir != stays).collect();
    for b in old.iter().take((old.len() + 1).saturating_sub(KEEP)) {
        let _ = fs::remove_dir_all(&b.dir);
    }
    Ok(Made::New(new))
}

/// puts a copy back. What's there now is copied first (so it can be undone), and nothing of it goes before all of
/// the copy is beside it. `found`: where its saves are now. What the list finds beside the ones put back came later
/// and goes too (it's in the copy made first): a game goes on from its newest save
pub fn put_back(e: &Entry, s: &Settings, b: &Backup, found: &Places) -> Result<(), String> {
    if e.runner != "native" && !runners::prefix_procs(e, s).is_empty() {
        return Err("something still runs in its prefix; close it first".into());
    }
    // (started from the menu, or by a Vessel that has quit since: it would write its own over them)
    if runners::native_runs(e) {
        return Err("the game is running; close it first".into());
    }
    let mut to = Vec::new();
    for (n, i) in b.items.iter().enumerate() {
        let from = join(&b.dir, &n.to_string());
        if !lexists(&from) {
            return Err("the copy isn't whole".into());
        }
        // (a link to a folder stays one: what it points to is filled)
        to.push((from, util::realpath(&place_of(i, e, s)?)));
    }
    if to.is_empty() {
        return Err("there's nothing in it".into());
    }
    let later: Vec<String> = found.paths.iter().map(|p| util::realpath(p))
        .filter(|p| found.from == From::List && util::isfile(p) && to.iter().any(|t| util::isfile(&t.0) && dirname(&t.1) == dirname(p)) && !to.iter().any(|t| t.1 == *p)).collect();
    let now = Places { from: From::You, paths: to.iter().map(|t| t.1.clone()).chain(later.iter().cloned()).collect(), registry: false };
    back_up_beside(e, s, &now, true, true, None, &b.dir).map_err(|x| format!("what's there now couldn't be copied first ({x})"))?;
    let _one = lock(s)?;
    let tag = util::random_hex(6);
    let beside = |p: &str, what: &str| join(&dirname(p), &format!(".vessel-{what}-{tag}-{}", basename(p)));
    let mut moved: Vec<&String> = Vec::new();
    let done = (|| {
        for (from, p) in &to {
            fs::create_dir_all(dirname(p)).and_then(|_| copy(Path::new(from), Path::new(&beside(p, "new")), false)).map_err(|x| format!("{p}: {x}"))?;
        }
        for (_, p) in &to {
            if lexists(p) {
                fs::rename(p, beside(p, "old")).map_err(|x| format!("{p}: {x}"))?;
            }
            moved.push(p);
            fs::rename(beside(p, "new"), p).map_err(|x| format!("{p}: {x}"))?;
        }
        for p in &later {
            fs::rename(p, beside(p, "old")).map_err(|x| format!("{p}: {x}"))?;
            moved.push(p);
        }
        Ok(())
    })();
    let gone = |p: &str| if isdir(p) && !util::islink(p) { fs::remove_dir_all(p) } else { fs::remove_file(p) };
    if done.is_err() {
        // (as it was)
        for p in moved {
            if lexists(&beside(p, "old")) {
                let _ = gone(p);
                let _ = fs::rename(beside(p, "old"), p);
            }
        }
    }
    for p in to.iter().map(|t| &t.1).chain(&later) {
        let _ = gone(&beside(p, "new"));
        if done.is_ok() {
            let _ = gone(&beside(p, "old"));
        }
    }
    done
}

/// deletes a copy
pub fn delete(b: &Backup, s: &Settings) -> Result<(), String> {
    if !util::within(&util::realpath(&b.dir), &util::realpath(&root(s))) || read(&b.dir).is_none() {
        return Err(format!("{} isn't one of Vessel's copies", b.dir));
    }
    fs::remove_dir_all(&b.dir).map_err(|x| format!("{}: {x}", b.dir))?;
    // (the game's folder too when it was the last one)
    let _ = fs::remove_dir(dirname(&b.dir));
    Ok(())
}

/// another folder was picked for the copies: those made so far go there too
pub fn move_all(from: &str, s: &Settings) -> Result<usize, String> {
    let to = root(s);
    let _one = lock(s)?;
    let mut n = 0;
    for game in util::listdir(from).into_iter().filter(|g| !g.starts_with('.')) {
        let there = join(&to, &game);
        let copies = in_folder(&join(from, &game));
        let any = !copies.is_empty();
        for b in copies {
            fs::create_dir_all(&there).map_err(|x| format!("{there}: {x}"))?;
            let left = files::move_path(&b.dir, util::unique_dir(&there, &basename(&b.dir))).map_err(|x| format!("{}: {x}", b.dir))?;
            if let Some(f) = left.first() {
                return Err(format!("{f} couldn't be moved"));
            }
            n += 1;
        }
        // (an empty folder that never held any is somebody else's)
        if any {
            let _ = fs::remove_dir(join(from, &game));
        }
    }
    Ok(n)
}

/// after a game was played: its saves copied, when that's on. `run`: the entry as it was started. None: it isn't
pub fn after(run: &Entry, s: &Settings, since: SystemTime) -> Option<Result<Made, String>> {
    let now = store::get_entry(&run.id)?;
    if !store::settings().save_backups || now.saves_off || (now.kind != "game" && now.saves.is_empty()) {
        return None;
    }
    // (in the prefix it ran in, whatever was edited meanwhile)
    let mut e = Entry { steam: now.steam, saves: now.saves, saves_seen: now.saves_seen, name: now.name, ..run.clone() };
    let s = Settings { saves_dir: store::settings().saves_dir, ..s.clone() };
    // (some of its programs are still writing when its window is gone)
    runners::wait_free(&e, &s, 8.0);
    // (the list that's here, even an old one: its saves don't wait for a download)
    let text = list(false).or_else(|| list(true));
    let mut p = places(&e, &s, text.as_deref());
    if matches!(p.from, From::Nowhere | From::Seen) && e.runner != "native" && !alone(&e, &s) {
        let mut seen = still_its(&e, &s);
        seen.extend(wrote(&e, &s, since));
        let seen = tidy(seen);
        if seen != e.saves_seen {
            e.saves_seen = seen.clone();
            if let Err(x) = store::update_entry(&e.id, |x| x.saves_seen = seen) {
                eprintln!("vessel: couldn't note where {} keeps its saves: {x}", e.name);
            }
            p = places(&e, &s, text.as_deref());
        }
    }
    Some(back_up(&e, &s, &p, true, false, Some(MOST)))
}

/// 1536 → "1.5 KB"
pub fn size(b: u64) -> String {
    let (mut n, mut i) = (b as f64, 0);
    while n >= 1000.0 && i < 4 {
        n /= 1024.0;
        i += 1;
    }
    let unit = ["bytes", "KB", "MB", "GB", "TB"][i];
    if i == 0 { format!("{b} {}", if b == 1 { "byte" } else { unit }) } else if n < 9.95 { format!("{n:.1} {unit}") } else { format!("{n:.0} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    const LIST: &str = r#"---
"!Odd: \"Name\"":
  files:
    <base>/save:
      tags:
        - save
  steam:
    id: 7
Hollow Peak:
  files:
    "<base>/config.ini":
      tags:
        - config
    "<home>/AppData/LocalLow/Peak Team/Hollow Peak/*.sav":
      tags:
        - save
      when:
        - os: windows
    "<winDocuments>/My Games/hollow peak/<storeUserId>":
      tags:
        - config
        - save
      when:
        - os: windows
          store: steam
    <xdgData>/hollow-peak:
      tags:
        - save
      when:
        - os: linux
  installDir:
    HollowPeak: {}
  registry:
    HKEY_CURRENT_USER/Software/Peak:
      tags:
        - save
  steam:
    id: 1234
Hollow Peak Again:
  alias: Hollow Peak
Last One: {}
"#;

    fn windows(h: &scratch::Home) -> (Entry, Settings, String) {
        let exe = scratch::put(&join(&h.dir, "Games/Hollow Peak/bin/x64/HollowPeak.exe"), "MZ");
        let e = Entry { id: "hp".into(), name: "Hollow Peak".into(), runner: "proton".into(), exe, prefix: join(&h.dir, "pfx-hp"), ..Entry::new() };
        store::put_entry(&e).unwrap();
        let user = join(&h.dir, "pfx-hp/pfx/drive_c/users/steamuser");
        fs::create_dir_all(join(&user, "AppData/LocalLow")).unwrap();
        fs::create_dir_all(join(&user, "Documents")).unwrap();
        (e, store::settings(), user)
    }

    #[test]
    fn the_list_is_read() {
        let g = find(LIST, "1234", "x").unwrap();
        assert_eq!((g.name.as_str(), g.files.len(), g.registry), ("Hollow Peak", 3, true));
        assert_eq!(g.files[1], ("<winDocuments>/My Games/hollow peak/<storeUserId>".into(), vec!["windows".into()]));
        assert_eq!(find(LIST, "", "hollow peak™").unwrap(), g);
        assert_eq!(find(LIST, "99", "Hollow Peak Again").unwrap(), g);
        assert_eq!(find(LIST, "7", "").unwrap().name, "!Odd: \"Name\"");
        assert_eq!(find(LIST, "", "Last One").unwrap().files.len(), 0);
        assert!(find(LIST, "12", "Hollow").is_none() && find(LIST, "", "™").is_none());
    }

    #[test]
    fn a_windows_games_saves_are_found_copied_and_put_back() {
        let h = scratch::home();
        let (e, s, user) = windows(&h);
        assert_eq!(places(&e, &s, Some(LIST)).from, From::Nowhere);
        // (other letters than the list has: Windows doesn't mind)
        let low = join(&user, "AppData/LocalLow/peak team/Hollow Peak");
        let one = scratch::put(&join(&low, "one.sav"), "first");
        scratch::put(&join(&low, "player.log"), "x");
        let docs = join(&user, "Documents/My Games/Hollow Peak/765");
        scratch::put(&join(&docs, "deep/two.dat"), "two");
        let p = places(&e, &s, Some(LIST));
        assert_eq!((p.from, p.registry), (From::List, true));
        assert_eq!(p.paths, [one.clone(), docs.clone()]);
        let Made::New(b) = back_up(&e, &s, &p, false, false, None).unwrap() else { panic!() };
        assert_eq!((b.files, b.bytes, b.auto), (2, 8, false));
        assert_eq!(back_up(&e, &s, &p, false, false, None).unwrap(), Made::Same);
        // played on, then back to it
        fs::write(&one, "second, longer").unwrap();
        scratch::put(&join(&docs, "deep/three.dat"), "3");
        let newer = scratch::put(&join(&low, "two.sav"), "later");
        put_back(&e, &s, &b, &places(&e, &s, Some(LIST))).unwrap();
        assert_eq!(fs::read_to_string(&one).unwrap(), "first");
        assert!(!util::exists(&newer), "a save made later would be the one it goes on from");
        assert_eq!(util::listdir(&join(&docs, "deep")), ["two.dat"]);
        assert!(util::exists(&join(&low, "player.log")), "what isn't in it stays");
        assert!(util::listdir(&low).iter().all(|n| !n.starts_with(".vessel")));
        // …and that can be undone
        let all = backups(&e, &s);
        assert!(all.len() == 2 && all.iter().filter(|x| x.before).count() == 1);
        put_back(&e, &s, all.iter().find(|x| x.before).unwrap(), &places(&e, &s, Some(LIST))).unwrap();
        assert_eq!(fs::read_to_string(&newer).unwrap(), "later");
        assert_eq!(fs::read_to_string(&one).unwrap(), "second, longer");
        assert!(util::exists(&join(&docs, "deep/three.dat")));
        // the prefix moved, and the game added again after it was removed
        store::remove_entry("hp").unwrap();
        let new = Entry { id: "hp2".into(), prefix: join(&h.dir, "elsewhere"), runner: "wine".into(), ..e.clone() };
        store::put_entry(&new).unwrap();
        fs::create_dir_all(join(&h.dir, "elsewhere/drive_c/users/me")).unwrap();
        assert!(backups(&new, &s).len() >= 2);
        put_back(&new, &s, &b, &Places::default()).unwrap();
        assert_eq!(fs::read_to_string(join(&h.dir, "elsewhere/drive_c/users/me/AppData/LocalLow/peak team/Hollow Peak/one.sav")).unwrap(), "first");
        // another folder for them: they come along
        let moved = Settings { saves_dir: join(&h.dir, "synced/saves"), ..s.clone() };
        let many = backups(&new, &s).len();
        assert_eq!(move_all(&root(&s), &moved), Ok(many));
        assert_eq!((backups(&new, &moved).len(), backups(&new, &s).len()), (many, 0));
        assert_eq!(move_all(&root(&moved), &s), Ok(many));
        delete(&b, &s).unwrap();
        assert!(!util::exists(&b.dir) && delete(&b, &s).is_err());
    }

    #[test]
    fn a_native_games_saves_are_found() {
        let h = scratch::home();
        let e = Entry { id: "n".into(), name: "Hollow Peak".into(), exe: scratch::put(&join(&h.dir, "Games/n/run"), ""), ..Entry::new() };
        let d = join(&util::data_home(), "hollow-peak");
        scratch::put(&join(&d, "a"), "1");
        assert_eq!(places(&e, &store::settings(), Some(LIST)), Places { from: From::List, paths: vec![d], registry: false });
    }

    #[test]
    fn what_is_too_much_is_never_touched() {
        let h = scratch::home();
        let (mut e, s, user) = windows(&h);
        for p in [util::home(), user.clone(), join(&user, "Documents"), join(&user, "AppData"), "/".into(), dirname(&e.exe), join(&h.dir, "Games"), join(&h.dir, "pfx-hp")] {
            assert!(too_much(&p, &e, &s), "{p}");
            e.saves = vec![p];
            assert!(places(&e, &s, None).paths.is_empty());
        }
        assert!(!too_much(&join(&dirname(&e.exe), "save"), &e, &s));
        // (a backup.json that says so)
        for (from, path) in [("home", ".."), ("home", "a/../../b"), ("", "/"), ("prefix", "drive_c"), ("prefix", "drive_c/users/steamuser/AppData"), ("home", ""), ("other", "x"), ("", "x")] {
            assert!(place_of(&Item { from: from.into(), path: path.into() }, &e, &s).is_err(), "{from} {path}");
        }
        // (the list's <base> looks up a few folders, never as far as where all games are)
        scratch::put(&join(&h.dir, "Games/save/x"), "somebody's");
        assert!(here("<base>/save", &e, &s).is_empty());
        let own = scratch::put(&join(&h.dir, "Games/Hollow Peak/Save/x"), "1");
        assert_eq!(here("<base>/save", &e, &s), [dirname(&own)]);
    }

    #[test]
    fn a_games_own_prefix_and_folder_tell_where_it_saves() {
        let h = scratch::home();
        let (e, s, user) = windows(&h);
        assert_eq!(places(&e, &s, None).from, From::Nowhere);
        let low = join(&user, "AppData/LocalLow/Peak Team");
        scratch::put(&join(&low, "Hollow Peak/one"), "1");
        scratch::put(&join(&user, "AppData/Local/dxvk/x.cache"), "1");
        scratch::put(&join(&user, "AppData/Roaming/Empty/logs/x"), "1");
        let game = join(&h.dir, "Games/Hollow Peak/bin/x64");
        scratch::put(&join(&game, "www/save/file1.rpgsave"), "1");
        scratch::put(&join(&game, "Save01.rvdata2"), "1");
        scratch::put(&join(&game, "saveicon.png"), "1");
        let p = places(&e, &s, None);
        assert_eq!(p.from, From::Seen);
        let mut want = vec![low, join(&game, "Save01.rvdata2"), join(&game, "www/save")];
        want.sort();
        assert_eq!(p.paths, want);
        // a big one: only what's small in it
        let big = join(&user, "AppData/Roaming/Assets");
        scratch::put(&join(&big, "deep/slot.sav"), "1");
        scratch::put(&join(&big, "deep/world.pak"), "");
        fs::File::options().write(true).open(join(&big, "deep/world.pak")).unwrap().set_len(BIG + 1).unwrap();
        let p = places(&e, &s, None);
        assert!(p.paths.contains(&join(&big, "deep/slot.sav")) && !p.paths.contains(&big) && p.paths.len() == 4);
        scratch::put(&join(&big, "deep/game.exe"), "MZ");
        assert_eq!(places(&e, &s, None).paths, want);
        // another game lives in the prefix too: what's there may be that one's
        store::put_entry(&Entry { id: "two".into(), name: "Two".into(), exe: "/x/y.exe".into(), ..e.clone() }).unwrap();
        assert_eq!(places(&e, &s, None).paths.len(), 2);
    }

    #[test]
    fn what_a_game_wrote_is_found_after_it_was_played() {
        let h = scratch::home();
        let (e, s, user) = windows(&h);
        store::put_entry(&Entry { id: "two".into(), name: "Two".into(), exe: "/x/y.exe".into(), ..e.clone() }).unwrap();
        scratch::put(&join(&user, "AppData/Roaming/Old Game/save"), "x");
        std::thread::sleep(std::time::Duration::from_millis(30));
        let since = SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(30));
        scratch::put(&join(&user, "AppData/Roaming/Microsoft/x"), "x");
        scratch::put(&join(&user, "AppData/Local/OnlyLogs/Logs/x.txt"), "x");
        let sav = scratch::put(&join(&user, "AppData/Local/Peak/Saved/slot1"), "one");
        scratch::put(&join(&user, "AppData/Local/Peak/Cache/big"), "junk");
        let Some(Ok(Made::New(b))) = after(&e, &s, since) else { panic!() };
        assert_eq!((b.files, b.auto), (1, true));
        assert_eq!(store::get_entry("hp").unwrap().saves_seen, [join(&user, "AppData/Local/Peak")]);
        assert_eq!(after(&e, &s, since), Some(Ok(Made::Same)));
        // only so many by itself; one you made stays
        let p = places(&store::get_entry("hp").unwrap(), &s, None);
        assert_eq!(p.from, From::Seen);
        fs::write(&sav, "mine").unwrap();
        back_up(&e, &s, &p, false, false, None).unwrap();
        for i in 0..14 {
            fs::write(&sav, "x".repeat(i + 10)).unwrap();
            assert!(matches!(after(&e, &s, since), Some(Ok(Made::New(_)))));
        }
        let all = backups(&e, &s);
        assert_eq!((all.iter().filter(|b| b.auto).count(), all.iter().filter(|b| !b.auto).count()), (KEEP, 1));
        // too much, off for it, off for all
        assert!(back_up(&e, &s, &p, true, false, Some(3)).unwrap_err().contains("too much"));
        store::update_entry("hp", |x| x.saves_off = true).unwrap();
        assert_eq!(after(&e, &s, since), None);
        store::update_entry("hp", |x| x.saves_off = false).unwrap();
        store::save_settings(&[("save_backups", false.into())]).unwrap();
        assert_eq!(after(&e, &s, since), None);
    }

    #[test]
    fn the_one_that_is_put_back_is_never_the_one_to_go() {
        let h = scratch::home();
        let (mut e, s, _) = windows(&h);
        let sav = scratch::put(&join(&h.dir, "a/saves/one"), "0");
        e.saves = vec![dirname(&sav)];
        let p = places(&e, &s, None);
        for i in 0..KEEP {
            fs::write(&sav, "x".repeat(i + 1)).unwrap();
            assert!(matches!(back_up(&e, &s, &p, true, false, None), Ok(Made::New(_))));
        }
        let oldest = || backups(&e, &s).into_iter().filter(|b| !b.before).next_back().unwrap();
        fs::write(&sav, "played on").unwrap();
        // (again and again: each makes a copy of what's there first)
        for b in backups(&e, &s) {
            put_back(&e, &s, &b, &p).unwrap();
        }
        put_back(&e, &s, &oldest(), &p).unwrap();
        assert_eq!(fs::read_to_string(&sav).unwrap(), "x");
        let all = backups(&e, &s);
        assert_eq!(all.iter().filter(|b| !b.before).count(), KEEP, "trying them takes none of them");
        assert!(all.iter().any(|b| b.before));
    }

    #[test]
    fn one_asked_for_is_kept_even_when_vessel_has_the_same() {
        let h = scratch::home();
        let (mut e, s, _) = windows(&h);
        let sav = scratch::put(&join(&h.dir, "a/saves/one"), "mine");
        e.saves = vec![dirname(&sav)];
        let p = places(&e, &s, None);
        back_up(&e, &s, &p, true, false, None).unwrap();
        let Made::New(b) = back_up(&e, &s, &p, false, false, None).unwrap() else { panic!() };
        assert!(!b.auto && backups(&e, &s).len() == 1);
        for i in 0..KEEP + 3 {
            fs::write(&sav, "x".repeat(i + 10)).unwrap();
            back_up(&e, &s, &p, true, false, None).unwrap();
        }
        put_back(&e, &s, &b, &p).unwrap();
        assert_eq!(fs::read_to_string(&sav).unwrap(), "mine");
    }

    #[test]
    fn a_program_by_its_name_alone_gets_its_saves_back() {
        let h = scratch::home();
        let s = store::settings();
        let sav = scratch::put(&join(&util::data_home(), "some-game/slot"), "one");
        let e = Entry { id: "c".into(), name: "C".into(), exe: "some-game".into(), saves: vec![dirname(&sav)], ..Entry::new() };
        let p = places(&e, &s, None);
        let Made::New(b) = back_up(&e, &s, &p, false, false, None).unwrap() else { panic!() };
        assert_ne!(b.items[0].from, "game");
        fs::write(&sav, "two").unwrap();
        put_back(&e, &s, &b, &p).unwrap();
        assert_eq!(fs::read_to_string(&sav).unwrap(), "one");
        // (one from before this was right)
        let old = Item { from: "game".into(), path: dirname(&sav).trim_start_matches('/').into() };
        assert_eq!(place_of(&old, &e, &s).unwrap(), dirname(&sav));
        let _ = h;
    }

    #[test]
    fn many_saves_are_all_found_and_others_are_left() {
        let h = scratch::home();
        let (e, s, user) = windows(&h);
        let low = join(&user, "AppData/LocalLow/Peak Team/Hollow Peak");
        for i in 0..350 {
            scratch::put(&join(&low, &format!("{i}.sav")), "x");
        }
        assert_eq!(places(&e, &s, Some(LIST)).paths.len(), 350);
        // a program lying in Downloads: the folders of saves beside it are others'
        let exe = scratch::put(&join(&h.dir, "Downloads/tiny.exe"), "MZ");
        scratch::put(&join(&h.dir, "Downloads/Other/save/x"), "1");
        let tiny = Entry { id: "t".into(), name: "Tiny".into(), exe, ..e.clone() };
        assert!(beside(&tiny, &s).is_empty());
        // …and so is the folder of another one in the library
        let exe = scratch::put(&join(&h.dir, "All/tiny.exe"), "MZ");
        scratch::put(&join(&h.dir, "All/save/x"), "1");
        scratch::put(&join(&h.dir, "All/Two/save/x"), "1");
        let two = scratch::put(&join(&h.dir, "All/Two/two.exe"), "MZ");
        store::put_entry(&Entry { id: "two".into(), name: "Two".into(), exe: two, ..e.clone() }).unwrap();
        assert_eq!(beside(&Entry { exe, ..tiny }, &s), [join(&h.dir, "All/save")]);
        // (given another prefix: what it was seen to write in the old one isn't its any more)
        let mut moved = Entry { saves_seen: vec![low.clone()], ..e.clone() };
        assert_eq!(still_its(&moved, &s), [low]);
        moved.prefix = join(&h.dir, "other");
        assert!(still_its(&moved, &s).is_empty());
    }

    #[test]
    fn a_place_that_cannot_be_filled_leaves_it_all_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let h = scratch::home();
        let (mut e, s, _) = windows(&h);
        let a = scratch::put(&join(&h.dir, "a/saves/one"), "1");
        let b = scratch::put(&join(&h.dir, "b/saves/two"), "2");
        e.saves = vec![dirname(&a), dirname(&b)];
        let Made::New(kept) = back_up(&e, &s, &places(&e, &s, None), false, false, None).unwrap() else { panic!() };
        fs::write(&a, "new").unwrap();
        fs::set_permissions(join(&h.dir, "b"), fs::Permissions::from_mode(0o500)).unwrap();
        let r = put_back(&e, &s, &kept, &Places::default());
        fs::set_permissions(join(&h.dir, "b"), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(r.is_err() && fs::read_to_string(&a).unwrap() == "new" && fs::read_to_string(&b).unwrap() == "2");
        assert_eq!(util::listdir(&join(&h.dir, "a")), ["saves"]);
        put_back(&e, &s, &kept, &Places::default()).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "1");
    }

    #[test]
    fn sizes_are_said() {
        assert_eq!([1, 999, 1536, 20 << 20, 3 << 30].map(size), ["1 byte", "999 bytes", "1.5 KB", "20 MB", "3.0 GB"]);
    }

    /// a real library (a copy of its two files in a scratch home), only looked at and only counted:
    /// VESSEL_LIBRARY=1 VESSEL_LIST=<file> cargo test real_saves -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_saves() {
        assert!(std::env::var("VESSEL_LIBRARY").is_ok() && util::home().starts_with("/tmp/"), "not a scratch home");
        let t = fs::read_to_string(std::env::var("VESSEL_LIST").unwrap()).unwrap();
        let s = store::settings();
        for (n, e) in store::read_library().unwrap().iter().enumerate() {
            let t0 = std::time::Instant::now();
            let listed = find(&t, &e.steam, &e.name);
            let p = places(e, &s, Some(&t));
            let took = t0.elapsed();
            let mut all = vec![];
            p.paths.iter().for_each(|x| measure(Path::new(&util::realpath(x)), "", false, &mut all).unwrap());
            let wrote = wrote(e, &s, SystemTime::now() - std::time::Duration::from_secs(400 * 86400));
            println!("{n}: {} in the list: {} from {:?}, {} places, {} files, {}; wrote in {} folders; {took:?}", e.kind, listed.is_some(), p.from, p.paths.len(), all.len(), size(all.iter().map(|a| a.1).sum()), wrote.len());
        }
    }

    /// the real list: VESSEL_LIST=<file> cargo test real_list -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_list() {
        let t = fs::read_to_string(std::env::var("VESSEL_LIST").unwrap()).unwrap();
        for (id, name) in [("1145360", ""), ("", "Hollow Knight"), ("504230", "Celeste"), ("", "The Witcher 3: Wild Hunt")] {
            let t0 = std::time::Instant::now();
            println!("{:?} in {:?}", find(&t, id, name).unwrap(), t0.elapsed());
        }
    }
}
