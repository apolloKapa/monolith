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

/// the highlight colours: a name, and its colour
pub const COLOURS: [(&str, [u8; 3]); 8] = [
    ("Red", [239, 83, 80]),
    ("Orange", [255, 152, 0]),
    ("Yellow", [253, 216, 53]),
    ("Green", [102, 187, 106]),
    ("Teal", [38, 166, 154]),
    ("Blue", [66, 165, 245]),
    ("Purple", [171, 71, 188]),
    ("Pink", [236, 64, 122]),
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
        std::fs::create_dir_all(d).map_err(|e| format!("Couldn't keep it: {e}"))?;
    }
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default() + "\n").map_err(|e| format!("Couldn't keep it: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Couldn't keep it: {e}"))
}

impl Marks {
    pub fn load() -> Marks {
        Self::load_from(&marks_file())
    }

    fn load_from(f: &Path) -> Marks {
        let by = Self::parse(&std::fs::read_to_string(f).unwrap_or_default());
        Marks { known: by.clone(), by }
    }

    fn parse(text: &str) -> BTreeMap<PathBuf, Mark> {
        let j: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let mut by = BTreeMap::new();
        if let Some(o) = j.as_object() {
            for (k, v) in o {
                let m = Mark {
                    colour: v["colour"].as_str().map(String::from),
                    emblems: v["emblems"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                    icon: v["icon"].as_str().map(String::from),
                };
                if !m.empty() {
                    by.insert(PathBuf::from(k), m);
                }
            }
        }
        by
    }

    pub fn save(&mut self) -> Result<(), String> {
        if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
            return Ok(());
        }
        let mut merged = None;
        crate::util::edit_file(&marks_file(), |text| {
            let all = merge(&self.by, &self.known, Self::parse(&text));
            let out = Self::to_text(&all);
            merged = Some(all);
            Ok(Some(out))
        })?;
        if let Some(all) = merged {
            self.known = all.clone();
            self.by = all;
        }
        Ok(())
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
            o.insert(p.to_string_lossy().into_owned(), Value::Object(e));
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    pub fn get(&self, p: &Path) -> Option<&Mark> {
        self.by.get(p)
    }

    /// one thing's mark changed (and kept)
    pub fn change(&mut self, paths: &[PathBuf], f: impl Fn(&mut Mark)) -> Result<(), String> {
        for p in paths {
            let m = self.by.entry(p.clone()).or_default();
            f(m);
            if m.empty() {
                self.by.remove(p);
            }
        }
        self.save()
    }

    /// things moved or renamed (from → to): their marks go with them, and those of what is inside
    /// a folder that moved
    pub fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) -> bool {
        // (all taken out first, then put at their new places: names swapped round (a ↔ b) each
        // keep their own, where one at a time b's went over a's and back (#98))
        let mut out = Vec::new();
        for (from, to) in pairs {
            let keys: Vec<PathBuf> = self.by.keys().filter(|k| k.starts_with(from)).cloned().collect();
            for k in keys {
                if let (Some(m), Ok(rest)) = (self.by.remove(&k), k.strip_prefix(from)) {
                    out.push((if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) }, m));
                }
            }
        }
        let changed = !out.is_empty();
        self.by.extend(out);
        if changed {
            let _ = self.save();
        }
        changed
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
        let by = Self::parse(&std::fs::read_to_string(folders_file()).unwrap_or_default());
        Folders { known: by.clone(), by, failed: None }
    }

    fn parse(text: &str) -> BTreeMap<PathBuf, Folder> {
        let j: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let mut by = BTreeMap::new();
        if let Some(o) = j.as_object() {
            for (k, v) in o {
                let look = v["view"].as_str().map(|view| Look {
                    view: View::from_key(view),
                    zoom: (v["zoom"].as_f64().unwrap_or(64.0) as f32).clamp(32.0, 256.0),
                    sort: SortBy::from_key(v["sort"].as_str().unwrap_or("name")),
                    descending: v["descending"].as_bool().unwrap_or(false),
                });
                let at = v["at"].as_object().map(|a| a.iter().filter_map(|(n, xy)| Some((n.clone(), (xy[0].as_f64()? as f32, xy[1].as_f64()? as f32)))).collect()).unwrap_or_default();
                by.insert(PathBuf::from(k), Folder { look, free: v["free"].as_bool().unwrap_or(false), at });
            }
        }
        by
    }

    pub fn save(&mut self) {
        if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
            return;
        }
        let mut merged = None;
        if let Err(e) = crate::util::edit_file(&folders_file(), |text| {
            let all = merge(&self.by, &self.known, Self::parse(&text));
            let out = Self::to_text(&all);
            merged = Some(all);
            Ok(Some(out))
        }) {
            self.failed = Some(format!("The folders' views and places couldn't be kept: {e}"));
            return;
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
                o.insert(p.to_string_lossy().into_owned(), Value::Object(e));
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
                        if let Some(xy) = f.at.remove(&*fname.to_string_lossy()) {
                            places.push((fd.to_path_buf(), tname.to_string_lossy().into_owned(), xy));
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
    pub away: Vec<(usize, String)>,
}

pub fn save_tabs(k: &Kept) -> Result<(), String> {
    let splits: Vec<Value> = k.splits.iter().map(|s| s.as_ref().map(|(a, b, n)| json!([a, b, n])).unwrap_or(Value::Null)).collect();
    let away: Vec<Value> = k.away.iter().map(|(i, p)| json!([i, p])).collect();
    write(&tabs_file(), &json!({ "tabs": k.tabs, "front": k.front, "pinned": k.pinned, "splits": splits, "away": away }))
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
    let j: Value = serde_json::from_str(&text).ok()?;
    let tabs: Vec<String> = j["tabs"].as_array()?.iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let mut splits: Vec<Option<(String, String, usize)>> = j["splits"].as_array().map(|a| a.iter().map(|v| Some((v[0].as_str()?.to_string(), v[1].as_str()?.to_string(), v[2].as_u64()? as usize))).collect()).unwrap_or_default();
    splits.resize(tabs.len(), None);
    let away = j["away"].as_array().map(|a| a.iter().filter_map(|v| Some((v[0].as_u64()? as usize, v[1].as_str()?.to_string()))).collect()).unwrap_or_default();
    Some(Kept { tabs, front: j["front"].as_u64().unwrap_or(0) as usize, pinned: j["pinned"].as_u64().unwrap_or(0) as usize, splits, away })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn freely_placed_names_follow_a_rename() {
        let mut f = Folders::default();
        f.by.insert(PathBuf::from("/d"), Folder { free: true, at: [("x.txt".to_string(), (10.0, 20.0))].into_iter().collect(), look: None });
        f.moved(&[(PathBuf::from("/d/x.txt"), PathBuf::from("/d/y.txt"))]);
        assert_eq!(f.get(Path::new("/d")).unwrap().at.get("y.txt"), Some(&(10.0, 20.0)));
    }
}
