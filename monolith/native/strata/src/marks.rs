//! What is set on single files and folders, kept in ~/.config/strata/marks.json: a highlight
//! colour, emblems (small badges, as Thunar's), and an icon of their own. They go along when the
//! thing is renamed or moved here.
//!
//! Also each folder's own way of being shown (when Settings says folders remember it), where its
//! things were placed when arranged freely, and the tabs open at the last close
//! (~/.config/strata/folders.json, tabs.json).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::dir::SortBy;
use crate::settings::{Look, View};
use crate::util;
use crate::i18n::trf;

/// the highlight colours: a name, and its colour
pub const COLOURS: [(&str, [u8; 3]); 8] = [
    (words!("Red"), [239, 83, 80]),
    (words!("Orange"), [255, 152, 0]),
    (words!("Yellow"), [253, 216, 53]),
    (words!("Green"), [102, 187, 106]),
    (words!("Teal"), [38, 166, 154]),
    (words!("Blue"), [66, 165, 245]),
    (words!("Purple"), [171, 71, 188]),
    (words!("Pink"), [236, 64, 122]),
];

pub fn colour_of(name: &str) -> Option<egui::Color32> {
    COLOURS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, [r, g, b])| egui::Color32::from_rgb(*r, *g, *b))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub colour: Option<String>,
    pub emblems: Vec<String>,
    /// an icon name from the icon set, or a picture's path
    pub icon: Option<String>,
}

impl Mark {
    fn empty(&self) -> bool {
        self.colour.is_none() && self.emblems.is_empty() && self.icon.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub by: BTreeMap<PathBuf, Mark>,
    /// as last read or written: a save puts only what this window changed since over what is in
    /// the file now, so another window's marks stay (#388)
    known: BTreeMap<PathBuf, Mark>,
    /// something to be said: marks that couldn't be kept after a move, a damaged file (#968, #971)
    pub failed: Option<String>,
    /// when a save that failed is tried again (#971)
    again: Option<std::time::Instant>,
}

/// a path as the key it is kept under: as it is when it is text, else (a name with bytes that
/// are no letters) as a file:// address with its bytes whole. Written with "�" for such bytes,
/// two names shared one key, and neither was found under it again (#969)
fn key_of(p: &Path) -> String {
    match p.to_str() {
        Some(s) => s.to_string(),
        None => util::uri_of(p),
    }
}

/// …and back (a key of before is the path as it is)
fn path_of(k: &str) -> PathBuf {
    if k.starts_with("file://") {
        if let Some(p) = util::path_of_uri(k) {
            return p;
        }
    }
    PathBuf::from(k)
}

/// a name as the key its place in a freely arranged folder is kept under: the name when it is
/// text, else its bytes behind "//" (which no name has) (#969)
pub fn name_key(p: &Path) -> std::borrow::Cow<'_, str> {
    let Some(n) = p.file_name() else { return "".into() };
    match n.to_str() {
        Some(s) => s.into(),
        None => format!("//{}", util::pct_encode_bytes(n.as_encoded_bytes())).into(),
    }
}

/// what a kept file holds, by key (nothing when there is no file yet, or nothing in it); None
/// when it is there but can't be read as one: damaged, never an empty list to write over it (#968)
fn entries(text: &str) -> Option<serde_json::Map<String, Value>> {
    if text.trim().is_empty() {
        return Some(serde_json::Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(o)) => Some(o),
        _ => None,
    }
}

/// a damaged file's copy kept beside it, before a new one takes its place (#968)
fn aside(f: &Path) -> Result<PathBuf, String> {
    let bad = std::fs::read(f).map_err(|e| trf("Couldn't read {}, so it was left as it is: {}", &[&(util::tilde(f)), &e]))?;
    let mut to = f.with_extension("damaged.json");
    // (kept already, at a save that failed after: not once more)
    if std::fs::read(&to).is_ok_and(|b| b == bad) {
        return Ok(to);
    }
    if std::fs::symlink_metadata(&to).is_ok() {
        if let (Some(d), Some(n)) = (f.parent(), to.file_name()) {
            to = util::unique(d, &n.to_string_lossy());
        }
    }
    std::fs::write(&to, bad).map_err(|e| trf("{} is damaged and couldn't be copied, so it was left as it is: {}", &[&(util::tilde(f)), &e]))?;
    Ok(to)
}

/// what is said once a damaged file was put aside
fn said_aside(f: &Path, to: &Path) -> String {
    trf("{} was damaged: it is kept as “{}”, and a new one was started", &[&(util::tilde(f)), &(to.file_name().unwrap_or_default().to_string_lossy())])
}

/// marks changed on some things (one left with nothing set is taken out)
fn set(by: &mut BTreeMap<PathBuf, Mark>, paths: &[PathBuf], f: &impl Fn(&mut Mark)) {
    for p in paths {
        let m = by.entry(p.clone()).or_default();
        f(m);
        if m.empty() {
            by.remove(p);
        }
    }
}

/// marks taken to where their things went (from → to), with those of what is inside a folder
/// that moved; a picture used as an icon that moved (or is in a folder that did) is looked for
/// where it is now (#970). Says whether anything changed
fn shift(by: &mut BTreeMap<PathBuf, Mark>, pairs: &[(PathBuf, PathBuf)]) -> bool {
    let went = |p: &Path| pairs.iter().find_map(|(from, to)| p.strip_prefix(from).ok().map(|rest| if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) }));
    // (all taken out first, then put at their new places: names swapped round (a ↔ b) each
    // keep their own, where one at a time b's went over a's and back (#98))
    let mut out = Vec::new();
    for (from, to) in pairs {
        let keys: Vec<PathBuf> = by.keys().filter(|k| k.starts_with(from)).cloned().collect();
        for k in keys {
            if let (Some(m), Ok(rest)) = (by.remove(&k), k.strip_prefix(from)) {
                out.push((if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) }, m));
            }
        }
    }
    let mut changed = !out.is_empty();
    by.extend(out);
    // (an icon set's name is no path: left alone)
    for m in by.values_mut() {
        let now = m.icon.as_deref().filter(|i| i.starts_with('/')).and_then(|i| went(Path::new(i)));
        if let Some(now) = now.as_deref().and_then(Path::to_str) {
            m.icon = Some(now.to_string());
            changed = true;
        }
    }
    changed
}

/// what is in the file now, with what changed here since `known` put over it
fn merge<T: PartialEq + Clone>(ours: &BTreeMap<PathBuf, T>, known: &BTreeMap<PathBuf, T>, mut disk: BTreeMap<PathBuf, T>) -> BTreeMap<PathBuf, T> {
    for k in ours.keys().chain(known.keys()) {
        if ours.get(k) != known.get(k) {
            match ours.get(k) {
                Some(v) => disk.insert(k.clone(), v.clone()),
                None => disk.remove(k),
            };
        }
    }
    disk
}

fn marks_file() -> PathBuf {
    util::config_dir().join("strata/marks.json")
}

fn write(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| trf("Couldn't keep it: {}", &[&e]))?;
    }
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default() + "\n").map_err(|e| trf("Couldn't keep it: {}", &[&e]))?;
    std::fs::rename(&tmp, path).map_err(|e| trf("Couldn't keep it: {}", &[&e]))
}

impl Marks {
    pub fn load() -> Marks {
        Self::load_from(&marks_file())
    }

    fn load_from(f: &Path) -> Marks {
        // (a damaged one: nothing shown, and said; it is put aside at the first save (#968))
        let (by, failed) = match Self::parse(&std::fs::read_to_string(f).unwrap_or_default()) {
            Some(by) => (by, None),
            None => (BTreeMap::new(), Some(trf("The highlights, badges and icons you set can't be read: {} is damaged", &[&(util::tilde(f))]))),
        };
        Marks { known: by.clone(), by, failed, again: None }
    }

    /// None: the file is damaged (#968)
    fn parse(text: &str) -> Option<BTreeMap<PathBuf, Mark>> {
        let mut by = BTreeMap::new();
        for (k, v) in &entries(text)? {
            let m = Mark {
                colour: v["colour"].as_str().map(String::from),
                emblems: v["emblems"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                icon: v["icon"].as_str().map(String::from),
            };
            if !m.empty() {
                by.insert(path_of(k), m);
            }
        }
        Some(by)
    }

    pub fn save(&mut self) -> Result<(), String> {
        self.keep(|_| {})
    }

    /// kept: see keep_at (tests keep nothing, the change is only made here)
    fn keep(&mut self, then: impl FnOnce(&mut BTreeMap<PathBuf, Mark>)) -> Result<(), String> {
        if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
            then(&mut self.by);
            return Ok(());
        }
        self.keep_at(&marks_file(), then)
    }

    /// what changed here put over the file as it is now, and `then` done to that, all under the
    /// lock other windows wait for: a change is made to a mark as it is now, where one made to
    /// this window's older copy took away what another window had set on the same thing since
    /// (#918). A damaged file is put aside first, never written over (#968). Not kept: the
    /// change stays here, and is tried again (#971)
    fn keep_at(&mut self, f: &Path, then: impl FnOnce(&mut BTreeMap<PathBuf, Mark>)) -> Result<(), String> {
        let (mut then, mut got, mut put) = (Some(then), None, None);
        let r = util::edit_file(f, |text| {
            let (disk, damaged) = match Self::parse(&text) {
                Some(d) => (d, false),
                None => (BTreeMap::new(), true),
            };
            let mut all = merge(&self.by, &self.known, disk.clone());
            if let Some(t) = then.take() {
                t(&mut all);
            }
            // (nothing new: the file is let be, a damaged one too)
            let out = (all != disk).then(|| Self::to_text(&all));
            got = Some((disk, all));
            if damaged && out.is_some() {
                put = Some(aside(f)?);
            }
            Ok(out)
        });
        match got {
            // (not written: `known` is the file's, so what changed here is still to be kept)
            Some((disk, all)) => {
                self.known = if r.is_ok() { all.clone() } else { disk };
                self.by = all;
            }
            None => {
                if let Some(t) = then.take() {
                    t(&mut self.by);
                }
            }
        }
        if let (Ok(()), Some(to)) = (&r, &put) {
            self.failed = Some(said_aside(f, to));
        }
        self.again = (r.is_err() && self.by != self.known).then(|| std::time::Instant::now() + std::time::Duration::from_secs(10));
        r
    }

    /// a save that failed tried again, every ten seconds until it goes through; how long until
    /// the next try (None: nothing waits) (#971)
    pub fn retry(&mut self) -> Option<std::time::Duration> {
        let at = self.again?;
        let now = std::time::Instant::now();
        if now >= at {
            let _ = self.save();
        }
        self.again.map(|t| t.saturating_duration_since(now))
    }

    fn to_text(by: &BTreeMap<PathBuf, Mark>) -> String {
        let mut o = serde_json::Map::new();
        for (p, m) in by {
            let mut e = serde_json::Map::new();
            if let Some(c) = &m.colour {
                e.insert("colour".into(), json!(c));
            }
            if !m.emblems.is_empty() {
                e.insert("emblems".into(), json!(m.emblems));
            }
            if let Some(i) = &m.icon {
                e.insert("icon".into(), json!(i));
            }
            o.insert(key_of(p), Value::Object(e));
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    pub fn get(&self, p: &Path) -> Option<&Mark> {
        self.by.get(p)
    }

    /// one thing's mark changed (and kept)
    pub fn change(&mut self, paths: &[PathBuf], f: impl Fn(&mut Mark)) -> Result<(), String> {
        self.keep(|by| set(by, paths, &f))
    }

    /// things moved or renamed (from → to): their marks go with them, and those of what is inside
    /// a folder that moved (another window's too: it is done to the file as it is now). Not
    /// kept: said, and tried again; the mark was right here until the next start, then back on
    /// the old name without a word (#971)
    pub fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) -> bool {
        let mut changed = false;
        let r = self.keep(|by| changed = shift(by, pairs));
        if let (Err(e), true) = (r, changed) {
            self.failed = Some(trf("It was moved, but its highlight, badges or icon couldn't be kept yet (Strata keeps trying): {}", &[&e]));
        }
        changed
    }

    /// things deleted for good: what was set on them, and on what was in them, goes too, so
    /// nothing put there later wears it. What is there (again) keeps its own (#972)
    pub fn gone(&mut self, paths: &[PathBuf]) {
        let _ = self.keep(|by| by.retain(|k, _| !paths.iter().any(|p| k.starts_with(p)) || std::fs::symlink_metadata(k).is_ok()));
    }
}

// ---- folders ---------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub look: Option<Look>,
    /// arranged freely: where each thing is (by name), in points from the corner
    pub free: bool,
    pub at: BTreeMap<String, (f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Folders {
    pub by: BTreeMap<PathBuf, Folder>,
    /// as marks: changes merged into the file as it is now (#388)
    known: BTreeMap<PathBuf, Folder>,
    /// a save that failed, to be said (the change stays here, and goes with the next save (#390))
    pub failed: Option<String>,
}

fn folders_file() -> PathBuf {
    util::config_dir().join("strata/folders.json")
}

impl Folders {
    pub fn load() -> Folders {
        Self::load_from(&folders_file())
    }

    fn load_from(f: &Path) -> Folders {
        // (a damaged one: said, and put aside at the first save, as the marks' (#968))
        let (by, failed) = match Self::parse(&std::fs::read_to_string(f).unwrap_or_default()) {
            Some(by) => (by, None),
            None => (BTreeMap::new(), Some(trf("The folders' views and places can't be read: {} is damaged", &[&(util::tilde(f))]))),
        };
        Folders { known: by.clone(), by, failed }
    }

    /// None: the file is damaged (#968)
    fn parse(text: &str) -> Option<BTreeMap<PathBuf, Folder>> {
        let mut by = BTreeMap::new();
        for (k, v) in &entries(text)? {
            let look = v["view"].as_str().map(|view| Look {
                view: View::from_key(view),
                zoom: (v["zoom"].as_f64().unwrap_or(64.0) as f32).clamp(32.0, 256.0),
                sort: SortBy::from_key(v["sort"].as_str().unwrap_or("name")),
                descending: v["descending"].as_bool().unwrap_or(false),
            });
            let at = v["at"].as_object().map(|a| a.iter().filter_map(|(n, xy)| Some((n.clone(), (xy[0].as_f64()? as f32, xy[1].as_f64()? as f32)))).collect()).unwrap_or_default();
            by.insert(path_of(k), Folder { look, free: v["free"].as_bool().unwrap_or(false), at });
        }
        Some(by)
    }

    pub fn save(&mut self) {
        if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
            return;
        }
        self.save_at(&folders_file());
    }

    fn save_at(&mut self, f: &Path) {
        let (mut merged, mut put) = (None, None);
        if let Err(e) = crate::util::edit_file(f, |text| {
            let disk = match Self::parse(&text) {
                Some(d) => d,
                // (damaged: put aside first, never written over (#968))
                None => {
                    put = Some(aside(f)?);
                    BTreeMap::new()
                }
            };
            let all = merge(&self.by, &self.known, disk);
            let out = Self::to_text(&all);
            merged = Some(all);
            Ok(Some(out))
        }) {
            self.failed = Some(trf("The folders' views and places couldn't be kept: {}", &[&e]));
            return;
        }
        if let Some(to) = put {
            self.failed = Some(said_aside(f, &to));
        }
        if let Some(all) = merged {
            self.known = all.clone();
            self.by = all;
        }
    }

    fn to_text(by: &BTreeMap<PathBuf, Folder>) -> String {
        let mut o = serde_json::Map::new();
        for (p, f) in by {
            let mut e = serde_json::Map::new();
            if let Some(l) = f.look {
                e.insert("view".into(), json!(l.view.key()));
                e.insert("zoom".into(), json!(l.zoom));
                e.insert("sort".into(), json!(l.sort.key()));
                e.insert("descending".into(), json!(l.descending));
            }
            if f.free {
                e.insert("free".into(), json!(true));
            }
            if !f.at.is_empty() {
                e.insert("at".into(), Value::Object(f.at.iter().map(|(n, (x, y))| (n.clone(), json!([x.round(), y.round()]))).collect()));
            }
            if !e.is_empty() {
                o.insert(key_of(p), Value::Object(e));
            }
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    pub fn get(&self, p: &Path) -> Option<&Folder> {
        self.by.get(p)
    }

    pub fn edit(&mut self, p: &Path, f: impl FnOnce(&mut Folder)) {
        let e = self.by.entry(p.to_path_buf()).or_default();
        f(e);
        if *e == Folder::default() {
            self.by.remove(p);
        }
        self.save();
    }

    /// a folder renamed or moved: what is kept about it goes along
    pub fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        let mut changed = false;
        // (taken out first, put back after, as marks are: swapped names keep their own (#98))
        let mut out = Vec::new();
        let mut places = Vec::new();
        for (from, to) in pairs {
            let keys: Vec<PathBuf> = self.by.keys().filter(|k| k.starts_with(from)).cloned().collect();
            for k in keys {
                if let (Some(f), Ok(rest)) = (self.by.remove(&k), k.strip_prefix(from)) {
                    out.push((if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) }, f));
                }
            }
            // (a thing renamed in a freely arranged folder keeps its place)
            if let (Some(fd), Some(tf), Some(fname), Some(tname)) = (from.parent(), to.parent(), from.file_name(), to.file_name()) {
                if fd == tf {
                    if let Some(f) = self.by.get_mut(fd) {
                        if let Some(xy) = f.at.remove(&*name_key(Path::new(fname))) {
                            places.push((fd.to_path_buf(), name_key(Path::new(tname)).into_owned(), xy));
                        }
                    }
                }
            }
        }
        changed |= !out.is_empty() || !places.is_empty();
        self.by.extend(out);
        for (fd, name, xy) in places {
            if let Some(f) = self.by.get_mut(&fd) {
                f.at.insert(name, xy);
            }
        }
        if changed {
            self.save();
        }
    }
}

// ---- the tabs open at the last close ---------------------------------------------------------

fn tabs_file() -> PathBuf {
    util::config_dir().join("strata/tabs.json")
}

/// the places of the tabs, the one that was in front ("trash:", "recent:", "starred:", paths),
/// and how many at the front are pinned
/// the tabs kept for next time: each tab's place (its side in front, when split), the one in
/// front, how many are pinned; a split tab's two sides and which is in front (#102); and tabs
/// on a folder not there at the start (a drive not plugged in), with where they were: kept for
/// when it is back, not forgotten at the next save (#103)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub tabs: Vec<String>,
    pub front: usize,
    pub pinned: usize,
    pub splits: Vec<Option<(String, String, usize)>>,
    pub away: Vec<Away>,
}

/// a tab on a folder not there at the start: how many of the tabs that are there come before
/// it, its place, and what else it was: pinned (it came back unpinned (#915)), split, with its
/// two sides and the one in front (#914)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Away {
    pub at: usize,
    pub place: String,
    pub pinned: bool,
    pub split: Option<(String, String, usize)>,
}

pub fn save_tabs(k: &Kept) -> Result<(), String> {
    write(&tabs_file(), &tabs_json(k))
}

fn tabs_json(k: &Kept) -> Value {
    let split = |s: &Option<(String, String, usize)>| s.as_ref().map(|(a, b, n)| json!([a, b, n])).unwrap_or(Value::Null);
    let splits: Vec<Value> = k.splits.iter().map(split).collect();
    // (the first two as they always were: a Strata of before still reads them)
    let away: Vec<Value> = k.away.iter().map(|a| json!([a.at, a.place, a.pinned, split(&a.split)])).collect();
    json!({ "tabs": k.tabs, "front": k.front, "pinned": k.pinned, "splits": splits, "away": away })
}

/// the tabs kept (none when nothing was kept yet); None when the file is there but can't be read
/// (or is cut short): it is left as it is, not written over with Home (#645)
pub fn load_tabs() -> Option<Kept> {
    let f = tabs_file();
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Kept::default()),
        Err(_) => return None,
    };
    parse_tabs(&text)
}

fn parse_tabs(text: &str) -> Option<Kept> {
    let j: Value = serde_json::from_str(text).ok()?;
    let tabs: Vec<String> = j["tabs"].as_array()?.iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let split = |v: &Value| Some((v[0].as_str()?.to_string(), v[1].as_str()?.to_string(), v[2].as_u64()? as usize));
    let mut splits: Vec<Option<(String, String, usize)>> = j["splits"].as_array().map(|a| a.iter().map(split).collect()).unwrap_or_default();
    splits.resize(tabs.len(), None);
    // (one kept by a Strata of before has only where and what: not pinned, not split)
    let away = j["away"].as_array().map(|a| a.iter().filter_map(|v| Some(Away { at: v[0].as_u64()? as usize, place: v[1].as_str()?.to_string(), pinned: v[2].as_bool().unwrap_or(false), split: split(&v[3]) })).collect()).unwrap_or_default();
    Some(Kept { tabs, front: j["front"].as_u64().unwrap_or(0) as usize, pinned: j["pinned"].as_u64().unwrap_or(0) as usize, splits, away })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a tab kept for a drive that is out keeps its pin and its two sides (#914, #915); one
    /// kept by a Strata of before is still read
    #[test]
    fn tabs_that_are_away_are_kept_with_their_pin_and_split() {
        let k = Kept {
            tabs: vec!["/h".into(), "/docs".into()],
            front: 1,
            pinned: 1,
            splits: vec![Some(("/h".into(), "/usb/x".into(), 0)), None],
            away: vec![Away { at: 0, place: "/usb/a".into(), pinned: true, split: None }, Away { at: 2, place: "/usb/c".into(), pinned: false, split: Some(("/usb/b".into(), "/usb/c".into(), 1)) }],
        };
        assert_eq!(parse_tabs(&tabs_json(&k).to_string()), Some(k));
        let old = parse_tabs(r#"{"tabs":["/h"],"front":0,"pinned":0,"splits":[null],"away":[[1,"/usb/a"]]}"#).unwrap();
        assert_eq!(old.away, [Away { at: 1, place: "/usb/a".into(), pinned: false, split: None }]);
        assert_eq!(parse_tabs("{\"tabs\":[\"/h\"],\"fro"), None, "one cut short is not an empty one");
    }

    /// two windows' marks both kept: only what changed here goes over the file's (#388)
    #[test]
    fn marks_from_two_windows_are_both_kept() {
        let p = |s: &str| PathBuf::from(s);
        let known: BTreeMap<PathBuf, u8> = [(p("/a"), 1), (p("/b"), 2)].into();
        let ours: BTreeMap<PathBuf, u8> = [(p("/a"), 1), (p("/c"), 3)].into(); // b taken off, c added
        let disk: BTreeMap<PathBuf, u8> = [(p("/a"), 9), (p("/b"), 2), (p("/d"), 4)].into(); // a, d by another
        let all = merge(&ours, &known, disk);
        assert_eq!(all, [(p("/a"), 9), (p("/c"), 3), (p("/d"), 4)].into());
    }

    #[test]
    fn marks_go_along() {
        let mut m = Marks::default();
        m.by.insert(PathBuf::from("/a/b"), Mark { colour: Some("Red".into()), ..Default::default() });
        m.by.insert(PathBuf::from("/a/b/c.txt"), Mark { emblems: vec!["emblem-important".into()], ..Default::default() });
        m.by.insert(PathBuf::from("/a/bc"), Mark { icon: Some("folder-red".into()), ..Default::default() });
        m.moved(&[(PathBuf::from("/a/b"), PathBuf::from("/z/q"))]);
        assert!(m.get(Path::new("/z/q")).is_some_and(|x| x.colour.as_deref() == Some("Red")));
        assert!(m.get(Path::new("/z/q/c.txt")).is_some());
        assert!(m.get(Path::new("/a/bc")).is_some(), "only what is inside goes along");
        // (two names swapped round: each keeps its own (#98))
        let mut m = Marks::default();
        m.by.insert(PathBuf::from("/d/a"), Mark { colour: Some("Red".into()), ..Default::default() });
        m.by.insert(PathBuf::from("/d/b"), Mark { colour: Some("Blue".into()), ..Default::default() });
        m.moved(&[(PathBuf::from("/d/a"), PathBuf::from("/d/b")), (PathBuf::from("/d/b"), PathBuf::from("/d/a"))]);
        assert_eq!(m.get(Path::new("/d/b")).and_then(|x| x.colour.clone()).as_deref(), Some("Red"));
        assert_eq!(m.get(Path::new("/d/a")).and_then(|x| x.colour.clone()).as_deref(), Some("Blue"));
        assert!(colour_of("blue").is_some());
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("strata-marks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn red() -> Mark {
        Mark { colour: Some("Red".into()), ..Default::default() }
    }

    /// a marks file with a slip in it is put aside whole before a new one is written (#968)
    #[test]
    fn a_damaged_marks_file_is_kept_and_never_written_over() {
        let d = scratch("damaged");
        let f = d.join("marks.json");
        let bad = "{\n  \"/a/old.txt\": { \"colour\": \"Blue\" },\n  \"/a/other.txt\": { \"colour\": \"Green\" \n";
        std::fs::write(&f, bad).unwrap();
        let mut m = Marks::load_from(&f);
        assert!(m.by.is_empty() && m.failed.take().is_some_and(|s| s.contains("damaged")), "said at the start");
        // (nothing to keep (a rename of something with no mark): it is let be)
        m.keep_at(&f, |_| {}).unwrap();
        assert!(std::fs::read_to_string(&f).unwrap() == bad && !d.join("marks.damaged.json").exists() && m.failed.is_none());
        m.keep_at(&f, |by| set(by, &[PathBuf::from("/a/new.txt")], &|m| m.colour = Some("Red".into()))).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("marks.damaged.json")).unwrap(), bad, "the damaged one is still there, whole");
        assert!(m.failed.take().is_some_and(|s| s.contains("marks.damaged.json")), "and it is said where");
        let again = Marks::load_from(&f);
        assert!(again.failed.is_none());
        assert_eq!(again.by.keys().collect::<Vec<_>>(), [Path::new("/a/new.txt")]);
        // (no file, or an empty one, is nothing kept yet: no copy made)
        assert_eq!(Marks::parse(""), Some(BTreeMap::new()));
        assert_eq!(Marks::parse("[1, 2]"), None);
        // (the folders' file the same)
        let ff = d.join("folders.json");
        std::fs::write(&ff, "{ \"/a\": { \"free\": true }").unwrap();
        let mut fo = Folders::load_from(&ff);
        assert!(fo.by.is_empty() && fo.failed.take().is_some());
        fo.by.insert(PathBuf::from("/b"), Folder { free: true, ..Default::default() });
        fo.save_at(&ff);
        assert_eq!(std::fs::read_to_string(d.join("folders.damaged.json")).unwrap(), "{ \"/a\": { \"free\": true }");
        assert!(Folders::load_from(&ff).by.contains_key(Path::new("/b")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// names that differ only in a byte that is no letter each keep their own (#969)
    #[test]
    fn two_names_that_differ_by_one_byte_keep_their_own_marks() {
        use std::os::unix::ffi::OsStringExt;
        let odd = |b: u8| PathBuf::from(std::ffi::OsString::from_vec([b"/d/caf".as_slice(), &[b], b".txt"].concat()));
        let (fe, ff, plain, said) = (odd(0xfe), odd(0xff), PathBuf::from("/d/plain é.txt"), PathBuf::from("/d/caf\u{fffd}.txt"));
        let by: BTreeMap<PathBuf, Mark> = [(fe.clone(), red()), (ff.clone(), Mark { colour: Some("Blue".into()), ..Default::default() }), (plain.clone(), red())].into();
        let text = Marks::to_text(&by);
        assert!(text.contains("\"/d/plain é.txt\""), "a name that is text is written as it is");
        let back = Marks::parse(&text).unwrap();
        assert_eq!(back, by, "the same after a restart");
        assert!(back.get(&said).is_none(), "a name with a real � gets neither");
        // (a file of before is read as it was)
        assert!(Marks::parse("{ \"/d/old.txt\": { \"colour\": \"Red\" } }").unwrap().contains_key(Path::new("/d/old.txt")));
        // (folders, and the places of the things in one arranged freely)
        let fo: BTreeMap<PathBuf, Folder> = [(fe.clone(), Folder { free: true, ..Default::default() }), (ff.clone(), Folder { free: true, at: [("x".to_string(), (1.0, 2.0))].into(), look: None })].into();
        assert_eq!(Folders::parse(&Folders::to_text(&fo)).unwrap(), fo);
        assert_ne!(name_key(&fe), name_key(&ff));
        assert_eq!(name_key(&plain), "plain é.txt");
    }

    /// a picture in a folder used as that folder's icon is found after the folder is renamed (#970)
    #[test]
    fn a_picture_used_as_an_icon_follows_its_folder() {
        let mut m = Marks::default();
        let p = |s: &str| PathBuf::from(s);
        m.by.insert(p("/w/project"), Mark { icon: Some("/w/project/art/logo.png".into()), ..Default::default() });
        m.by.insert(p("/w/else"), Mark { icon: Some("/w/project/art/logo.png".into()), ..Default::default() });
        m.by.insert(p("/w/themed"), Mark { icon: Some("folder-red".into()), ..Default::default() });
        m.by.insert(p("/w/near"), Mark { icon: Some("/w/project-old/logo.png".into()), ..Default::default() });
        assert!(m.moved(&[(p("/w/project"), p("/w/work"))]));
        assert_eq!(m.get(Path::new("/w/work")).and_then(|x| x.icon.as_deref()), Some("/w/work/art/logo.png"));
        assert_eq!(m.get(Path::new("/w/else")).and_then(|x| x.icon.as_deref()), Some("/w/work/art/logo.png"), "one used from outside the folder too");
        assert_eq!(m.get(Path::new("/w/themed")).and_then(|x| x.icon.as_deref()), Some("folder-red"));
        assert_eq!(m.get(Path::new("/w/near")).and_then(|x| x.icon.as_deref()), Some("/w/project-old/logo.png"));
        // (the picture itself renamed)
        assert!(m.moved(&[(p("/w/work/art/logo.png"), p("/w/work/art/mark.png"))]));
        assert_eq!(m.get(Path::new("/w/else")).and_then(|x| x.icon.as_deref()), Some("/w/work/art/mark.png"));
        assert!(!m.moved(&[(p("/w/nothing"), p("/w/marked"))]));
    }

    /// a badge set in one window keeps the highlight another window gave the same file since (#918)
    #[test]
    fn a_change_here_keeps_what_another_window_set_on_the_same_thing() {
        let d = scratch("windows");
        let f = d.join("marks.json");
        let x = [PathBuf::from("/a/x.txt")];
        let (mut one, mut two) = (Marks::load_from(&f), Marks::load_from(&f));
        one.keep_at(&f, |by| set(by, &x, &|m| m.colour = Some("Red".into()))).unwrap();
        two.keep_at(&f, |by| set(by, &x, &|m| m.emblems.push("emblem-important".into()))).unwrap();
        let want = Mark { colour: Some("Red".into()), emblems: vec!["emblem-important".into()], icon: None };
        assert_eq!(Marks::load_from(&f).get(&x[0]), Some(&want));
        assert_eq!(two.get(&x[0]), Some(&want), "and this window shows it");
        // (a move in one window takes along a mark the other made since)
        one.keep_at(&f, |by| set(by, &[PathBuf::from("/a/dir/in.txt")], &|m| m.colour = Some("Blue".into()))).unwrap();
        two.keep_at(&f, |by| {
            shift(by, &[(PathBuf::from("/a/dir"), PathBuf::from("/a/moved"))]);
        })
        .unwrap();
        let now = Marks::load_from(&f);
        assert!(now.get(Path::new("/a/moved/in.txt")).is_some() && now.get(Path::new("/a/dir/in.txt")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a mark that couldn't be written stays set here and waits for another try (#971)
    #[test]
    fn a_mark_that_could_not_be_kept_is_tried_again() {
        let d = scratch("retry");
        // (a file where the folder should be: nothing can be read or written under it)
        std::fs::write(d.join("blocked"), "x").unwrap();
        let (bad, good) = (d.join("blocked/marks.json"), d.join("marks.json"));
        let mut m = Marks::default();
        m.by.insert(PathBuf::from("/a/old"), red());
        m.known = m.by.clone();
        let r = m.keep_at(&bad, |by| {
            shift(by, &[(PathBuf::from("/a/old"), PathBuf::from("/a/new"))]);
        });
        assert!(r.is_err());
        assert!(m.get(Path::new("/a/new")).is_some(), "shown at its new name");
        assert!(m.again.is_some(), "and waiting to be kept");
        assert!(m.retry().is_some());
        m.keep_at(&good, |_| {}).unwrap();
        assert!(m.again.is_none() && m.retry().is_none());
        let now = Marks::load_from(&good);
        assert!(now.get(Path::new("/a/new")).is_some() && now.get(Path::new("/a/old")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// what was set on a file deleted for good is not worn by the next file of that name (#972)
    #[test]
    fn what_is_deleted_for_good_takes_its_marks_along() {
        let d = scratch("gone");
        std::fs::write(d.join("still.txt"), "x").unwrap();
        let mut m = Marks::default();
        for n in ["deleted.txt", "folder", "folder/in.txt", "folder-2", "still.txt"] {
            m.by.insert(d.join(n), red());
        }
        m.gone(&[d.join("deleted.txt"), d.join("folder"), d.join("still.txt")]);
        assert_eq!(m.by.keys().cloned().collect::<Vec<_>>(), [d.join("folder-2"), d.join("still.txt")], "only what is gone, and what was in it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn freely_placed_names_follow_a_rename() {
        let mut f = Folders::default();
        f.by.insert(PathBuf::from("/d"), Folder { free: true, at: [("x.txt".to_string(), (10.0, 20.0))].into_iter().collect(), look: None });
        f.moved(&[(PathBuf::from("/d/x.txt"), PathBuf::from("/d/y.txt"))]);
        assert_eq!(f.get(Path::new("/d")).unwrap().at.get("y.txt"), Some(&(10.0, 20.0)));
    }
}
