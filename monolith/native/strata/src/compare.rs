//! Two folders side by side, compared: what is only on one side, what has another size, and (when
//! asked) what has the same size but other bytes inside. Only read: nothing is changed.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::dir::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diff {
    /// not on the other side
    Only,
    /// on both, another size
    Size,
    /// on both, the same size, other bytes
    Inside,
}

impl Diff {
    pub fn said(self) -> &'static str {
        match self {
            Diff::Only => "only here",
            Diff::Size => "other size",
            Diff::Inside => "other inside",
        }
    }
}

/// the two sides' things compared by name: each side's differences, and the files on both with
/// the same size (to look inside, when asked)
pub fn diffs(left: &[&Entry], right: &[&Entry]) -> (HashMap<String, Diff>, HashMap<String, Diff>, Vec<(String, PathBuf, PathBuf)>) {
    let r: HashMap<&str, &Entry> = right.iter().map(|e| (e.name.as_str(), *e)).collect();
    let l: HashSet<&str> = left.iter().map(|e| e.name.as_str()).collect();
    let (mut a, mut b, mut same) = (HashMap::new(), HashMap::new(), Vec::new());
    for e in left {
        match r.get(e.name.as_str()) {
            None => {
                a.insert(e.name.clone(), Diff::Only);
            }
            Some(o) if !e.is_dir && !o.is_dir => {
                if e.size != o.size {
                    a.insert(e.name.clone(), Diff::Size);
                    b.insert(e.name.clone(), Diff::Size);
                } else {
                    same.push((e.name.clone(), e.path.clone(), o.path.clone()));
                }
            }
            // (a folder against a file of the same name: another kind, so another size)
            Some(o) if e.is_dir != o.is_dir => {
                a.insert(e.name.clone(), Diff::Size);
                b.insert(e.name.clone(), Diff::Size);
            }
            Some(_) => {}
        }
    }
    for e in right {
        if !l.contains(e.name.as_str()) {
            b.insert(e.name.clone(), Diff::Only);
        }
    }
    (a, b, same)
}

/// are two files the same inside (read side by side, stopped at the first difference)
pub fn same_inside(a: &Path, b: &Path, stop: &AtomicBool) -> std::io::Result<bool> {
    let (mut x, mut y) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut p, mut q) = (vec![0u8; 1 << 18], vec![0u8; 1 << 18]);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let n = read_full(&mut x, &mut p)?;
        let m = read_full(&mut y, &mut q)?;
        if n != m || p[..n] != q[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(f: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = f.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

/// the same-size files looked into, on a thread: how many are done, which differ
pub struct Check {
    pub total: usize,
    pub done: AtomicUsize,
    pub differ: Mutex<HashSet<String>>,
    pub stop: AtomicBool,
    pub finished: AtomicBool,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn check(pairs: Vec<(String, PathBuf, PathBuf)>, ctx: &egui::Context) -> Arc<Check> {
    let c = Arc::new(Check { total: pairs.len(), done: AtomicUsize::new(0), differ: Mutex::new(HashSet::new()), stop: AtomicBool::new(false), finished: AtomicBool::new(false) });
    // (the thread holds only a weak hold: let go of, the check stops)
    let weak = Arc::downgrade(&c);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for (name, a, b) in pairs {
            let Some(c) = weak.upgrade() else { return };
            if c.stop.load(Ordering::Relaxed) {
                return;
            }
            // (one that can't be read counts as different: it can't be told the same)
            if !same_inside(&a, &b, &c.stop).unwrap_or(false) && !c.stop.load(Ordering::Relaxed) {
                c.differ.lock().unwrap().insert(name);
            }
            c.done.fetch_add(1, Ordering::Relaxed);
            ctx.request_repaint();
        }
        if let Some(c) = weak.upgrade() {
            c.finished.store(true, Ordering::Relaxed);
        }
        ctx.request_repaint();
    });
    c
}

/// a tab's two sides being compared
pub struct Comparing {
    /// what the marks were worked out from (each side's read and what it shows)
    pub key: Vec<u64>,
    /// looking inside the same-size files too
    pub inside: bool,
    pub check: Option<Arc<Check>>,
    /// the same-size files (what the check looks into)
    pub same: Vec<(String, PathBuf, PathBuf)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_folders_are_compared_without_a_change() {
        let d = std::env::temp_dir().join(format!("strata-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for side in ["l", "r"] {
            std::fs::create_dir_all(d.join(side).join("both")).unwrap();
        }
        std::fs::write(d.join("l/same.txt"), "abc").unwrap();
        std::fs::write(d.join("r/same.txt"), "abc").unwrap();
        std::fs::write(d.join("l/swapped.txt"), "abc").unwrap();
        std::fs::write(d.join("r/swapped.txt"), "abd").unwrap();
        std::fs::write(d.join("l/grown.txt"), "a").unwrap();
        std::fs::write(d.join("r/grown.txt"), "ab").unwrap();
        std::fs::write(d.join("l/left only.txt"), "x").unwrap();
        std::fs::write(d.join("r/right only.txt"), "y").unwrap();
        let read = |s: &str| -> Vec<Entry> { std::fs::read_dir(d.join(s)).unwrap().flatten().filter_map(|e| crate::dir::entry_of(&e.path())).collect() };
        let (l, r) = (read("l"), read("r"));
        let (a, b, same) = diffs(&l.iter().collect::<Vec<_>>(), &r.iter().collect::<Vec<_>>());
        assert_eq!(a.get("left only.txt"), Some(&Diff::Only));
        assert_eq!(b.get("right only.txt"), Some(&Diff::Only));
        assert_eq!((a.get("grown.txt"), b.get("grown.txt")), (Some(&Diff::Size), Some(&Diff::Size)));
        assert!(a.get("both").is_none() && a.get("same.txt").is_none() && a.get("swapped.txt").is_none());
        let mut names: Vec<&str> = same.iter().map(|x| x.0.as_str()).collect();
        names.sort();
        assert_eq!(names, ["same.txt", "swapped.txt"]);
        let stop = AtomicBool::new(false);
        assert!(same_inside(&d.join("l/same.txt"), &d.join("r/same.txt"), &stop).unwrap());
        assert!(!same_inside(&d.join("l/swapped.txt"), &d.join("r/swapped.txt"), &stop).unwrap());
        // (looked into on a thread: the one that differs is found)
        let ctx = egui::Context::default();
        let c = check(same, &ctx);
        for _ in 0..400 {
            if c.finished.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(c.done.load(Ordering::Relaxed), 2);
        assert_eq!(c.differ.lock().unwrap().iter().cloned().collect::<Vec<_>>(), ["swapped.txt"]);
        // (nothing changed)
        assert_eq!(std::fs::read_to_string(d.join("r/swapped.txt")).unwrap(), "abd");
        let _ = std::fs::remove_dir_all(&d);
    }
}
