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

/// the most one search finds
pub const MOST: usize = 5000;

pub enum Found {
    Some(Vec<Entry>),
    /// over: whether it stopped at MOST
    Done(bool),
}

pub struct Search {
    pub query: String,
    pub root: PathBuf,
    rx: Receiver<Found>,
    stop: Arc<AtomicBool>,
    pub done: bool,
    pub capped: bool,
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
    let n = name.to_lowercase();
    words.iter().all(|w| n.contains(w.as_str()))
}

pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// how well a name matches, for the order things are shown in: a name that is what was typed,
/// then one that starts with it, then the rest
pub fn rank(name: &str, query: &str) -> u8 {
    let (n, q) = (name.to_lowercase(), query.trim().to_lowercase());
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
    pub fn start(root: PathBuf, query: String, hidden: bool, ctx: &egui::Context) -> Search {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, w, st, ctx) = (root.clone(), words(&query), stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let capped = walk(&r2, &w, hidden, &st, &mut |batch| {
                let ok = tx.send(Found::Some(batch)).is_ok();
                ctx.request_repaint();
                ok
            });
            let _ = tx.send(Found::Done(capped));
            ctx.request_repaint();
        });
        Search { query, root, rx, stop, done: false, capped: false, fresh: true }
    }

    /// what came since last asked
    pub fn take(&mut self) -> Vec<Entry> {
        let mut out = Vec::new();
        while let Ok(f) = self.rx.try_recv() {
            match f {
                Found::Some(v) => out.extend(v),
                Found::Done(c) => {
                    self.done = true;
                    self.capped = c;
                }
            }
        }
        out
    }
}

/// the walk: a level at a time, never into links or other drives (or, unless they are shown,
/// hidden folders); `send` gets a batch every so often and says whether to go on. Whether it
/// stopped at MOST.
pub fn walk(root: &Path, words: &[String], hidden: bool, stop: &AtomicBool, send: &mut dyn FnMut(Vec<Entry>) -> bool) -> bool {
    let dev = std::fs::metadata(root).map(|m| m.dev()).ok();
    let mut level = vec![root.to_path_buf()];
    let mut batch: Vec<Entry> = Vec::new();
    let mut sent = Instant::now();
    let mut found = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        for dir in level {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !hidden && name.starts_with('.') {
                    continue;
                }
                let Ok(ft) = e.file_type() else { continue };
                let path = e.path();
                if ft.is_dir() && !ft.is_symlink() && std::fs::symlink_metadata(&path).is_ok_and(|m| Some(m.dev()) == dev) {
                    next.push(path.clone());
                }
                if matches(&name, words) {
                    if let Some(en) = entry_of(&path) {
                        batch.push(en);
                        found += 1;
                        if found >= MOST {
                            send(std::mem::take(&mut batch));
                            return true;
                        }
                    }
                }
                if !batch.is_empty() && (batch.len() >= 300 || sent.elapsed() > Duration::from_millis(60)) {
                    if !send(std::mem::take(&mut batch)) {
                        return false;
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
    false
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let capped = walk(&d, &words("REPORT"), false, &stop, &mut |b| {
            got.extend(b.into_iter().map(|e| e.path.strip_prefix(&d).unwrap().to_string_lossy().into_owned()));
            true
        });
        assert!(!capped);
        assert_eq!(got, ["Report.pdf", "a/old report.txt", "a/b/c/report final.odt"]);
        let mut all = 0;
        walk(&d, &words("report"), true, &stop, &mut |b| {
            all += b.len();
            true
        });
        assert_eq!(all, 4, "hidden ones too when they are shown");
        let mut two = 0;
        walk(&d, &words("final report"), false, &stop, &mut |b| {
            two += b.len();
            true
        });
        assert_eq!(two, 1, "every word, in any order");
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
