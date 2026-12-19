//! Two folders side by side, compared: what is only on one side, what has another size, and (when
//! asked) what has the same size but other bytes inside. Only read: nothing is changed.

use crate::i18n::tr;
use std::collections::HashMap;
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
    /// not compared: one couldn't be read, or its name is there more than once
    Unsure,
}

impl Diff {
    pub fn said(self) -> &'static str {
        match self {
            Diff::Only => tr("only here"),
            Diff::Size => tr("other size"),
            Diff::Inside => tr("other inside"),
            Diff::Unsure => tr("not compared"),
        }
    }
}

type Marks = HashMap<PathBuf, Diff>;

/// the two sides' things compared: each side's differences, by path, and the files on both with
/// the same size (to look inside, when asked). `roots`: the two folders. What is found below them
/// is matched by where it is in each; without one (a list like the collection), by its name, and
/// a name there more than once can't be told apart (#763)
pub fn diffs(left: &[&Entry], right: &[&Entry], roots: Option<(&Path, &Path)>) -> (Marks, Marks, Vec<(PathBuf, PathBuf)>) {
    let sided = |v: &[&Entry], root: Option<&Path>| -> Vec<PathBuf> {
        v.iter().map(|e| root.and_then(|r| e.path.strip_prefix(r).ok()).map_or_else(|| PathBuf::from(&e.name), Path::to_path_buf)).collect()
    };
    let (lk, rk) = (sided(left, roots.map(|r| r.0)), sided(right, roots.map(|r| r.1)));
    let by = |keys: &[PathBuf]| {
        let mut m: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            m.entry(k.clone()).or_default().push(i);
        }
        m
    };
    let (lm, rm) = (by(&lk), by(&rk));
    let (mut a, mut b, mut same) = (HashMap::new(), HashMap::new(), Vec::new());
    for (k, ls) in &lm {
        let Some(rs) = rm.get(k) else {
            a.extend(ls.iter().map(|&i| (left[i].path.clone(), Diff::Only)));
            continue;
        };
        if ls.len() > 1 || rs.len() > 1 {
            a.extend(ls.iter().map(|&i| (left[i].path.clone(), Diff::Unsure)));
            b.extend(rs.iter().map(|&i| (right[i].path.clone(), Diff::Unsure)));
            continue;
        }
        let (e, o) = (left[ls[0]], right[rs[0]]);
        // (a folder against a file of the same name: another kind, so another size)
        if e.is_dir != o.is_dir || !e.is_dir && e.size != o.size {
            a.insert(e.path.clone(), Diff::Size);
            b.insert(o.path.clone(), Diff::Size);
        } else if !e.is_dir {
            same.push((e.path.clone(), o.path.clone()));
        }
    }
    for (k, rs) in &rm {
        if !lm.contains_key(k) {
            b.extend(rs.iter().map(|&i| (right[i].path.clone(), Diff::Only)));
        }
    }
    same.sort();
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
    /// the pairs that aren't the same, and why not when they couldn't be read (#761)
    pub differ: Mutex<Vec<(PathBuf, PathBuf, Option<String>)>>,
    pub stop: AtomicBool,
    pub finished: AtomicBool,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn check(pairs: Vec<(PathBuf, PathBuf)>, ctx: &egui::Context) -> Arc<Check> {
    let c = Arc::new(Check { total: pairs.len(), done: AtomicUsize::new(0), differ: Mutex::new(Vec::new()), stop: AtomicBool::new(false), finished: AtomicBool::new(false) });
    // (the thread holds only a weak hold: let go of, the check stops)
    let weak = Arc::downgrade(&c);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for (a, b) in pairs {
            let Some(c) = weak.upgrade() else { return };
            if c.stop.load(Ordering::Relaxed) {
                return;
            }
            let found = same_inside(&a, &b, &c.stop);
            if c.stop.load(Ordering::Relaxed) {
                return;
            }
            match found {
                Ok(true) => {}
                Ok(false) => c.differ.lock().unwrap().push((a, b, None)),
                Err(e) => c.differ.lock().unwrap().push((a, b, Some(e.to_string()))),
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
}

impl Comparing {
    /// the look inside stopped, in the middle of a file too: the thread holds it until its pair is
    /// done, so letting go of it alone read on to the end (#762)
    pub fn stop(&mut self) {
        if let Some(c) = self.check.take() {
            c.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Comparing {
    fn drop(&mut self) {
        self.stop();
    }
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
        let (a, b, same) = diffs(&l.iter().collect::<Vec<_>>(), &r.iter().collect::<Vec<_>>(), Some((&d.join("l"), &d.join("r"))));
        let name = |m: &Marks, n: &str| m.iter().find(|(p, _)| p.ends_with(n)).map(|x| *x.1);
        assert_eq!(name(&a, "left only.txt"), Some(Diff::Only));
        assert_eq!(name(&b, "right only.txt"), Some(Diff::Only));
        assert_eq!((name(&a, "grown.txt"), name(&b, "grown.txt")), (Some(Diff::Size), Some(Diff::Size)));
        assert!(name(&a, "both").is_none() && name(&a, "same.txt").is_none() && name(&a, "swapped.txt").is_none());
        let mut names: Vec<&str> = same.iter().map(|x| x.0.file_name().unwrap().to_str().unwrap()).collect();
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
        assert_eq!(*c.differ.lock().unwrap(), [(d.join("l/swapped.txt"), d.join("r/swapped.txt"), None)]);
        // (nothing changed)
        assert_eq!(std::fs::read_to_string(d.join("r/swapped.txt")).unwrap(), "abd");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// the same name in two folders below: each with its own (#763); in a list without one folder
    /// over it: not guessed
    #[test]
    fn the_same_name_twice() {
        let d = std::env::temp_dir().join(format!("strata-compare-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (p, t) in [("l/A/p.jpg", "one"), ("l/B/p.jpg", "two"), ("r/A/p.jpg", "one"), ("r/B/p.jpg", "longer")] {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), t).unwrap();
        }
        let e = |p: &str| crate::dir::entry_of(&d.join(p)).unwrap();
        let (l, r) = ([e("l/A/p.jpg"), e("l/B/p.jpg")], [e("r/A/p.jpg"), e("r/B/p.jpg")]);
        let (l, r): (Vec<&Entry>, Vec<&Entry>) = (l.iter().collect(), r.iter().collect());
        let (a, b, same) = diffs(&l, &r, Some((&d.join("l"), &d.join("r"))));
        assert_eq!(a, HashMap::from([(d.join("l/B/p.jpg"), Diff::Size)]));
        assert_eq!(b, HashMap::from([(d.join("r/B/p.jpg"), Diff::Size)]));
        assert_eq!(same, [(d.join("l/A/p.jpg"), d.join("r/A/p.jpg"))]);
        let (a, b, same) = diffs(&l, &r, None);
        assert!(same.is_empty() && a.len() == 2 && b.len() == 2 && a.values().chain(b.values()).all(|x| *x == Diff::Unsure));
        // (one that can't be read is said so, not called different (#761))
        let c = check(vec![(d.join("l/A/p.jpg"), d.join("r/gone.jpg"))], &egui::Context::default());
        for _ in 0..400 {
            if c.finished.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(c.differ.lock().unwrap()[0].2.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// turned off in the middle of a pair: it stops there (#762)
    #[test]
    fn turned_off_it_stops_at_once() {
        let z = PathBuf::from("/dev/zero");
        let mut c = Comparing { key: Vec::new(), inside: true, check: Some(check(vec![(z.clone(), z)], &egui::Context::default())) };
        let weak = Arc::downgrade(c.check.as_ref().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(weak.upgrade().is_some());
        c.stop();
        for _ in 0..400 {
            if weak.upgrade().is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("still reading");
    }
}
