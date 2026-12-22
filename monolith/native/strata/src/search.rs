//! Searching a folder and every folder in it, on a thread of its own: what is found comes back in
//! batches as it is found (the nearest first: the folder is walked a level at a time), and a new
//! search stops the old one.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::dir::{Entry, entry_of};
use crate::mime::Kind;
use crate::i18n::{tr, trf};

/// the most one search finds
pub const MOST: usize = 5000;

/// what a search narrows to besides the name: what kind, how new, how big (0: any)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub kind: u8,
    pub when: u8,
    pub size: u8,
}

pub const KINDS: [&str; 7] = [words!("Any kind"), words!("Folders"), words!("Pictures"), words!("Videos"), words!("Music"), words!("Documents"), words!("Archives")];
pub const WHENS: [&str; 5] = [words!("Any time"), words!("Today"), words!("The last 7 days"), words!("The last 30 days"), words!("This year")];
pub const SIZES: [&str; 4] = [words!("Any size"), words!("Under 1 MB"), words!("1 to 100 MB"), words!("Over 100 MB")];

impl Filters {
    pub fn any(&self) -> bool {
        *self != Filters::default()
    }

    /// does it keep this, `now` being the time
    pub fn keep(&self, e: &Entry, now: i64) -> bool {
        let kind = match self.kind {
            1 => e.is_dir,
            2 => !e.is_dir && e.kind == Kind::Image,
            3 => !e.is_dir && e.kind == Kind::Video,
            4 => !e.is_dir && e.kind == Kind::Audio,
            5 => !e.is_dir && matches!(e.kind, Kind::Document | Kind::Pdf | Kind::Text),
            6 => !e.is_dir && e.kind == Kind::Archive,
            _ => true,
        };
        let since = match self.when {
            1 => crate::util::day_start(now),
            2 => now - 7 * 86400,
            3 => now - 30 * 86400,
            4 => crate::util::year_start(now),
            _ => i64::MIN,
        };
        const MB: u64 = 1_000_000;
        // (a size asked for: folders don't have one)
        let size = match self.size {
            1 => !e.is_dir && e.size < MB,
            2 => !e.is_dir && (MB..=100 * MB).contains(&e.size),
            3 => !e.is_dir && e.size > 100 * MB,
            _ => true,
        };
        kind && e.mtime >= since && size
    }

    /// the ones set, in words: (which: 0 kind, 1 when, 2 size; what it says)
    pub fn said(&self) -> Vec<(u8, &'static str)> {
        let mut v = Vec::new();
        if self.kind > 0 {
            v.push((0, tr(KINDS[(self.kind as usize).min(KINDS.len() - 1)])));
        }
        if self.when > 0 {
            v.push((1, tr(WHENS[(self.when as usize).min(WHENS.len() - 1)])));
        }
        if self.size > 0 {
            v.push((2, tr(SIZES[(self.size as usize).min(SIZES.len() - 1)])));
        }
        v
    }

    /// one of them taken off
    pub fn without(mut self, which: u8) -> Filters {
        match which {
            0 => self.kind = 0,
            1 => self.when = 0,
            _ => self.size = 0,
        }
        self
    }
}

/// a search in words: "“webp”, Pictures, the last 7 days"
pub fn describe(text: &str, f: &Filters) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !text.trim().is_empty() {
        parts.push(format!("“{}”", text.trim()));
    }
    parts.extend(f.said().into_iter().map(|(_, s)| s.to_lowercase()));
    let mut out = parts.join(", ");
    if let Some(first) = out.chars().next() {
        let up = first.to_uppercase().to_string();
        out.replace_range(0..first.len_utf8(), &up);
    }
    out
}

/// a search kept by name (the side bar's Searches): where, the words, the filters, and whether
/// it looks in the folders inside too. ~/.config/strata/searches.json
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub name: String,
    pub dir: PathBuf,
    pub text: String,
    pub filters: Filters,
    pub below: bool,
}

fn saved_file() -> PathBuf {
    crate::util::config_dir().join("strata/searches.json")
}

/// when the list was last changed (by this window or another), to see that it was
pub fn saved_stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(saved_file()).and_then(|m| m.modified()).ok()
}

/// the file's list as it is (nothing there yet: none). One that can't be understood is an error,
/// never an empty list: that was then written over it (#883)
fn saved_in(text: &str) -> Result<Vec<serde_json::Value>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(text).map_err(|e| trf("The searches kept in {} can't be read ({}), so that file was left as it is", &[&(crate::util::tilde(&saved_file())), &e]))
}

fn shown(all: &[serde_json::Value]) -> Vec<Saved> {
    all.iter().filter_map(|v| {
        let n = |k: &str| v[k].as_u64().unwrap_or(0).min(9) as u8;
        // (a folder whose name isn't text: its bytes as an address; "dir" is then only how it
        // looks (#886))
        let dir = match v["dirUri"].as_str().and_then(crate::util::path_of_uri) {
            Some(d) => d,
            None => PathBuf::from(v["dir"].as_str()?),
        };
        Some(Saved { name: v["name"].as_str()?.to_string(), dir, text: v["text"].as_str().unwrap_or("").to_string(), filters: Filters { kind: n("kind"), when: n("when"), size: n("size") }, below: v["below"].as_bool().unwrap_or(true) })
    }).collect()
}

pub fn saved() -> Result<Vec<Saved>, String> {
    match std::fs::read_to_string(saved_file()) {
        Ok(t) => Ok(shown(&saved_in(&t)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(trf("The searches kept in {} can't be read: {}", &[&(crate::util::tilde(&saved_file())), &e])),
    }
}

/// one search kept under its name (in the place of one called that), or (None) forgotten; only
/// that one, in the list as it is in the file by now: another window may have kept one since
/// (#882). The list as it is then: what the side bar shows, so never one that wasn't written
/// (#884)
pub fn change(name: &str, new: Option<&Saved>) -> Result<Vec<Saved>, String> {
    // (tests keep nothing, unless they are on a scratch home that asks)
    if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
        return Ok(new.cloned().into_iter().collect());
    }
    change_in(&saved_file(), name, new)
}

fn change_in(f: &Path, name: &str, new: Option<&Saved>) -> Result<Vec<Saved>, String> {
    let mut now = Vec::new();
    crate::util::edit_file(f, |text| {
        let mut all = saved_in(&text)?;
        let at = all.iter().position(|v| v["name"].as_str() == Some(name));
        all.retain(|v| v["name"].as_str() != Some(name));
        if let Some(x) = new {
            let mut j = serde_json::json!({ "name": x.name, "dir": x.dir.to_string_lossy(), "text": x.text, "kind": x.filters.kind, "when": x.filters.when, "size": x.filters.size, "below": x.below });
            if x.dir.to_str().is_none() {
                j["dirUri"] = crate::util::uri_of(&x.dir).into();
            }
            all.insert(at.unwrap_or(all.len()).min(all.len()), j);
        }
        now = shown(&all);
        Ok(Some(serde_json::to_string_pretty(&all).map_err(|e| e.to_string())? + "\n"))
    })?;
    Ok(now)
}

pub enum Found {
    Some(Vec<Entry>),
    /// over: whether it stopped at MOST, and how many folders or things couldn't be read (#174)
    Done(bool, u64),
}

pub struct Search {
    pub query: String,
    pub filters: Filters,
    pub root: PathBuf,
    /// whether hidden things were looked in
    pub hidden: bool,
    rx: Receiver<Found>,
    stop: Arc<AtomicBool>,
    pub done: bool,
    pub capped: bool,
    /// folders or things it couldn't read: "nothing matches" isn't sure then (#174)
    pub skipped: u64,
    /// nothing has come yet: what the folder shows is still on show
    pub fresh: bool,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// does a name match what was typed: every word typed is in it, whatever the capitals
pub fn matches(name: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    // (an ASCII name: looked through as it is, no lowered copy made of each of thousands. A word
    // that isn't ASCII once lowered can't be in it)
    if name.is_ascii() {
        return words.iter().all(|w| w.is_ascii() && (w.is_empty() || name.as_bytes().windows(w.len()).any(|s| s.eq_ignore_ascii_case(w.as_bytes()))));
    }
    let n = fold(name);
    words.iter().all(|w| n.contains(w.as_str()))
}

/// lowered for matching: a Greek final sigma (ς, what Σ lowers to at a word's end) counted as σ,
/// so "ΟΣ" finds "ΟΣΑ.txt" (#177)
pub fn fold(s: &str) -> String {
    s.to_lowercase().replace('ς', "σ")
}

pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(fold).collect()
}

/// how well a name matches, for the order things are shown in: a name that is what was typed,
/// then one that starts with it, then the rest
pub fn rank(name: &str, query: &str) -> u8 {
    let (n, q) = (fold(name), fold(query.trim()));
    let stem = crate::util::split_ext(&n).0.to_string();
    if n == q || stem == q {
        0
    } else if n.starts_with(&q) {
        1
    } else {
        2
    }
}

impl Search {
    pub fn start(root: PathBuf, query: String, filters: Filters, hidden: bool, ctx: &egui::Context) -> Search {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, w, st, ctx) = (root.clone(), words(&query), stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (capped, skipped) = walk(&r2, &w, &filters, hidden, &st, &mut |batch| {
                let ok = tx.send(Found::Some(batch)).is_ok();
                ctx.request_repaint();
                ok
            });
            let _ = tx.send(Found::Done(capped, skipped));
            ctx.request_repaint();
        });
        Search { query, filters, root, hidden, rx, stop, done: false, capped: false, skipped: 0, fresh: true }
    }

    /// what came since last asked
    pub fn take(&mut self) -> Vec<Entry> {
        let mut out = Vec::new();
        while let Ok(f) = self.rx.try_recv() {
            match f {
                Found::Some(v) => out.extend(v),
                Found::Done(c, k) => {
                    self.done = true;
                    self.capped = c;
                    self.skipped = k;
                }
            }
        }
        out
    }
}

/// the walk: a level at a time, never into links or other drives (or, unless they are shown,
/// hidden folders); `send` gets a batch every so often and says whether to go on. Whether it
/// stopped at MOST, and how many folders or things in them couldn't be read
pub fn walk(root: &Path, words: &[String], filters: &Filters, hidden: bool, stop: &AtomicBool, send: &mut dyn FnMut(Vec<Entry>) -> bool) -> (bool, u64) {
    // (nothing asked for: nothing found, not everything)
    if words.is_empty() && !filters.any() {
        return (false, 0);
    }
    let mut skipped = 0u64;
    let now = crate::util::now();
    let dev = std::fs::metadata(root).map(|m| m.dev()).ok();
    let mut level = vec![root.to_path_buf()];
    let mut batch: Vec<Entry> = Vec::new();
    let mut sent = Instant::now();
    let mut found = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        for dir in level {
            if stop.load(Ordering::Relaxed) {
                return (false, skipped);
            }
            let Ok(rd) = std::fs::read_dir(&dir) else {
                skipped += 1;
                continue;
            };
            for (n, e) in rd.enumerate() {
                // (a new search stops this one inside a big folder too, not only between them (#175))
                if n % 256 == 255 && stop.load(Ordering::Relaxed) {
                    return (false, skipped);
                }
                let Ok(e) = e else {
                    skipped += 1;
                    continue;
                };
                let name = e.file_name().to_string_lossy().into_owned();
                if !hidden && name.starts_with('.') {
                    continue;
                }
                let Ok(ft) = e.file_type() else {
                    skipped += 1;
                    continue;
                };
                let path = e.path();
                if ft.is_dir() && !ft.is_symlink() && std::fs::symlink_metadata(&path).is_ok_and(|m| Some(m.dev()) == dev) {
                    next.push(path.clone());
                }
                if words.is_empty() || matches(&name, words) {
                    if let Some(en) = entry_of(&path).filter(|en| filters.keep(en, now)) {
                        batch.push(en);
                        found += 1;
                        if found >= MOST {
                            send(std::mem::take(&mut batch));
                            return (true, skipped);
                        }
                    }
                }
                if !batch.is_empty() && (batch.len() >= 300 || sent.elapsed() > Duration::from_millis(60)) {
                    if !send(std::mem::take(&mut batch)) {
                        return (false, skipped);
                    }
                    sent = Instant::now();
                }
            }
        }
        level = next;
    }
    if !batch.is_empty() {
        send(batch);
    }
    (false, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the kept searches: two windows, a file that can't be read, a folder whose name isn't text
    #[test]
    fn kept_searches_are_never_lost() {
        use std::os::unix::ffi::OsStrExt;
        let d = std::env::temp_dir().join(format!("strata-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("searches.json");
        let one = |name: &str, dir: &Path| Saved { name: name.into(), dir: dir.into(), text: "x".into(), filters: Filters::default(), below: false };
        // (an old file, with something in it this one doesn't know: kept)
        std::fs::write(&f, r#"[{"name":"Old","dir":"/a","text":"t"},{"later":1}]"#).unwrap();
        let names = |v: &[Saved]| v.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&change_in(&f, "One", Some(&one("One", Path::new("/1")))).unwrap()), ["Old", "One"]);
        // (the other window, which never heard of One (#882))
        assert_eq!(names(&change_in(&f, "Two", Some(&one("Two", Path::new("/2")))).unwrap()), ["Old", "One", "Two"]);
        assert_eq!(names(&change_in(&f, "One", None).unwrap()), ["Old", "Two"]);
        assert!(std::fs::read_to_string(&f).unwrap().contains("later"));
        // (bytes that aren't text (#886))
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/caf\xe9 x"));
        let v = change_in(&f, "Odd", Some(&one("Odd", odd))).unwrap();
        assert_eq!(v[2].dir, odd);
        assert_eq!(shown(&saved_in(&std::fs::read_to_string(&f).unwrap()).unwrap())[2].dir, odd);
        // (broken: an error, and left byte for byte (#883))
        for bad in ["[{\"name\":", "{\"a\":1}"] {
            std::fs::write(&f, bad).unwrap();
            assert!(change_in(&f, "New", Some(&one("New", Path::new("/n")))).is_err());
            assert!(change_in(&f, "Two", None).is_err());
            assert_eq!(std::fs::read_to_string(&f).unwrap(), bad);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn it_finds_what_is_below_nearest_first() {
        let d = std::env::temp_dir().join(format!("strata-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b/c")).unwrap();
        std::fs::create_dir_all(d.join(".secret")).unwrap();
        for f in ["Report.pdf", "a/old report.txt", "a/b/c/report final.odt", ".secret/report.txt", "a/other.txt"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::os::unix::fs::symlink(&d, d.join("a/loop")).unwrap();
        let stop = AtomicBool::new(false);
        let mut got: Vec<String> = Vec::new();
        let (capped, _) = walk(&d, &words("REPORT"), &Filters::default(), false, &stop, &mut |b| {
            got.extend(b.into_iter().map(|e| e.path.strip_prefix(&d).unwrap().to_string_lossy().into_owned()));
            true
        });
        assert!(!capped);
        assert_eq!(got, ["Report.pdf", "a/old report.txt", "a/b/c/report final.odt"]);
        let mut all = 0;
        walk(&d, &words("report"), &Filters::default(), true, &stop, &mut |b| {
            all += b.len();
            true
        });
        assert_eq!(all, 4, "hidden ones too when they are shown");
        let mut two = 0;
        walk(&d, &words("final report"), &Filters::default(), false, &stop, &mut |b| {
            two += b.len();
            true
        });
        assert_eq!(two, 1, "every word, in any order");
        // (narrowed: only documents; nothing typed, only what the filters keep)
        let mut docs = 0;
        walk(&d, &words("report"), &Filters { kind: 5, ..Default::default() }, false, &stop, &mut |b| {
            docs += b.len();
            true
        });
        assert_eq!(docs, 3, "a PDF, a text file and an ODT are documents");
        let mut big = 0;
        walk(&d, &[], &Filters { size: 3, ..Default::default() }, false, &stop, &mut |b| {
            big += b.len();
            true
        });
        assert_eq!(big, 0, "nothing over 100 MB");
        let mut none = 0;
        walk(&d, &[], &Filters::default(), false, &stop, &mut |b| {
            none += b.len();
            true
        });
        assert_eq!(none, 0, "nothing asked for, nothing found");
        assert_eq!(rank("report.pdf", "Report"), 0);
        assert_eq!(rank("reports 2026", "report"), 1);
        assert_eq!(rank("old report", "report"), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod match_tests {
    use super::*;
    /// the quick way for ASCII names finds what the lowered copy found
    #[test]
    fn same_as_lowering() {
        let names = ["File-42.TXT", "notes.md", "Été.png", "KELVIN", "ab", "", "a b c", "IMG_0001.JPG"];
        let queries = ["file", "42 txt", "TXT", "été", "e", "k", "img 0001", "zz", "a c", "b", "notes.md", "s.m"];
        for n in names {
            for q in queries {
                let w = words(q);
                let slow = !w.is_empty() && w.iter().all(|x| n.to_lowercase().contains(x.as_str()));
                assert_eq!(matches(n, &w), slow, "{n:?} / {q:?}");
            }
        }
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    #[test]
    fn filters_keep_what_they_say() {
        let now = crate::util::now();
        let e = |name: &str, dir: bool, size: u64, age: i64| {
            let mime = if dir { String::new() } else { crate::mime::db().of_name(name).to_string() };
            Entry { name: name.into(), path: PathBuf::from(name), is_dir: dir, link: false, broken: false, hidden: false, exec: false, size, count: None, mtime: now - age, stamp: 0, kind: if dir { Kind::Folder } else { crate::mime::kind_of(&mime) }, mime, origin: None, info: None, used: 0 }
        };
        let photo = e("a.webp", false, 300_000, 3600);
        let old_film = e("b.mkv", false, 500_000_000, 400 * 86400);
        let folder = e("Trips", true, 0, 60);
        let pics_week = Filters { kind: 2, when: 2, size: 0 };
        assert!(pics_week.keep(&photo, now));
        assert!(!pics_week.keep(&old_film, now) && !pics_week.keep(&folder, now));
        assert!(Filters { kind: 3, size: 3, ..Default::default() }.keep(&old_film, now));
        assert!(!Filters { when: 4, ..Default::default() }.keep(&old_film, now), "not this year");
        assert!(Filters { kind: 1, when: 1, ..Default::default() }.keep(&folder, now));
        assert!(!Filters { size: 1, ..Default::default() }.keep(&folder, now), "folders have no size");
        assert!(!Filters::default().any() && pics_week.any());
        assert_eq!(describe("webp", &pics_week), "“webp”, pictures, the last 7 days");
        assert_eq!(describe("", &Filters { kind: 4, ..Default::default() }), "Music");
        assert_eq!(pics_week.without(0), Filters { kind: 0, when: 2, size: 0 });
    }
}
