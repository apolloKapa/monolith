//! Tidying up: copies of the same file found in a folder (all the way down), and a map of what
//! fills a folder (or a drive), each made in the background.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use crate::i18n::{tr, trf};

// ---- copies ----------------------------------------------------------------------------------

/// the same file more than once: its size, and where each copy is (the one to keep first: the
/// oldest, else the one nearest the top)
#[derive(Clone, Debug, PartialEq)]
pub struct Copies {
    pub size: u64,
    pub files: Vec<PathBuf>,
}

pub struct Hunt {
    /// files looked at, and what it's doing ("Comparing 120 files")
    pub seen: AtomicU64,
    pub doing: Mutex<String>,
    pub got: Mutex<Option<Result<Vec<Copies>, String>>>,
    pub stop: AtomicBool,
    /// folders and files that couldn't be read: not looked at, so "no copies" isn't sure (#91)
    pub missed: AtomicU64,
}

/// every file below `dir` (not through links; not Strata's own cache), with its size
/// a file found: its size, where, which file it is on the drive (to see links), when changed
type Found = (u64, PathBuf, (u64, u64), i64);
/// one of the files of a size: where, when changed
type OfSize = (PathBuf, i64);

fn files_below(dir: &Path, stop: &AtomicBool, seen: &AtomicU64, missed: &AtomicU64, out: &mut Vec<Found>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        missed.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let own = crate::inside::root();
    for e in rd {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(e) = e else {
            missed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let p = e.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            missed.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if m.is_dir() {
            if p != own {
                files_below(&p, stop, seen, missed, out);
            }
        } else if m.is_file() && m.len() > 0 {
            seen.fetch_add(1, Ordering::Relaxed);
            out.push((m.len(), p, (m.dev(), m.ino()), m.mtime() * 1_000_000_000 + m.mtime_nsec()));
        }
    }
}

/// a file's first 64 KiB hashed (most different files differ there), or all of it; given up when
/// `stop` says so (Stop or the dialog closed: a big file wasn't read to its end (#92))
fn hash_until(p: &Path, whole: bool, stop: &AtomicBool) -> Option<[u8; 32]> {
    hash(p, whole, &|| if stop.load(Ordering::Relaxed) { Err(tr("Stopped").into()) } else { Ok(()) }).ok().flatten()
}

/// …asked before each piece whether to go on: None when it can't be read, an error when stopped
fn hash(p: &Path, whole: bool, check: &dyn Fn() -> Result<(), String>) -> Result<Option<[u8; 32]>, String> {
    let Ok(mut f) = std::fs::File::open(p) else { return Ok(None) };
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        check()?;
        let Ok(n) = f.read(&mut buf) else { return Ok(None) };
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        if !whole {
            break;
        }
    }
    Ok(Some(h.finalize().into()))
}

/// a group's ticked copies looked at again just before they go: only the ones still the same,
/// byte for byte, as a copy that stays (or, when every one is ticked, as each other) may go. A file
/// saved over since the search may be the only one with those changes (#90). (the ones that may
/// go, the ones that changed or can't be read). `check`: asked between pieces of a file; its
/// error (stopped) ends it, and it waits there while paused (#852)
pub fn still_copies(files: &[PathBuf], ticked: &std::collections::HashSet<PathBuf>, check: &dyn Fn() -> Result<(), String>) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let mut sums: Vec<(PathBuf, Option<[u8; 32]>)> = Vec::new();
    for f in files {
        let sum = if std::fs::symlink_metadata(f).is_ok_and(|m| m.is_file()) { hash(f, true, check)? } else { None };
        sums.push((f.clone(), sum));
    }
    let kept: Vec<[u8; 32]> = sums.iter().filter(|(f, _)| !ticked.contains(f)).filter_map(|(_, h)| *h).collect();
    let mut ok = Vec::new();
    let mut changed = Vec::new();
    for (f, h) in sums.iter().filter(|(f, _)| ticked.contains(f)) {
        let alike = match h {
            None => false,
            Some(h) if !kept.is_empty() || files.iter().any(|f| !ticked.contains(f)) => kept.contains(h),
            // (every one ticked: they must all still be the same)
            Some(h) => sums.iter().filter(|(g, _)| ticked.contains(g)).all(|(_, x)| x.as_ref() == Some(h)),
        };
        if alike { ok.push(f.clone()) } else { changed.push(f.clone()) }
    }
    Ok((ok, changed))
}

/// the copies in a folder, found in the background; `ctx` asked to draw again as it goes
pub fn hunt(dir: PathBuf, ctx: egui::Context) -> Arc<Hunt> {
    let h = Arc::new(Hunt { seen: AtomicU64::new(0), doing: Mutex::new(tr("Looking through the folders").into()), got: Mutex::new(None), stop: AtomicBool::new(false), missed: AtomicU64::new(0) });
    let me = h.clone();
    std::thread::spawn(move || {
        let r = copies_in(&dir, &me);
        *me.got.lock().unwrap() = Some(r);
        ctx.request_repaint();
    });
    h
}

fn copies_in(dir: &Path, me: &Hunt) -> Result<Vec<Copies>, String> {
    let mut all = Vec::new();
    files_below(dir, &me.stop, &me.seen, &me.missed, &mut all);
    // (the same size first: only those can be the same; one file linked twice isn't a copy)
    // (what is seen already kept in a set: looked for through the list, thousands of files of one
    // size took minutes (#851))
    let mut by_size: HashMap<u64, Vec<OfSize>> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for (size, p, id, t) in all {
        if me.stop.load(Ordering::Relaxed) {
            return Err(tr("Stopped").into());
        }
        if seen.insert(id) {
            by_size.entry(size).or_default().push((p, t));
        }
    }
    let maybe: Vec<(u64, Vec<OfSize>)> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    let n: usize = maybe.iter().map(|(_, v)| v.len()).sum();
    *me.doing.lock().unwrap() = trf("Comparing {} files", &[&n]);
    let mut out = Vec::new();
    for (size, files) in maybe {
        if me.stop.load(Ordering::Relaxed) {
            return Err(tr("Stopped").into());
        }
        // (their beginnings, then (for the ones still alike, when they're bigger) all of them)
        let mut by_head: HashMap<[u8; 32], Vec<(PathBuf, i64)>> = HashMap::new();
        for (p, t) in files {
            if me.stop.load(Ordering::Relaxed) {
                return Err(tr("Stopped").into());
            }
            match hash_until(&p, false, &me.stop) {
                Some(k) => by_head.entry(k).or_default().push((p, t)),
                None => {
                    me.missed.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        for (_, same) in by_head.into_iter().filter(|(_, v)| v.len() > 1) {
            let groups: Vec<Vec<(PathBuf, i64)>> = if size <= 1 << 16 {
                vec![same]
            } else {
                let mut by_all: HashMap<[u8; 32], Vec<(PathBuf, i64)>> = HashMap::new();
                for (p, t) in same {
                    if me.stop.load(Ordering::Relaxed) {
                        return Err(tr("Stopped").into());
                    }
                    match hash_until(&p, true, &me.stop) {
                        Some(k) => by_all.entry(k).or_default().push((p, t)),
                        None => {
                            me.missed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                by_all.into_values().filter(|v| v.len() > 1).collect()
            };
            for mut g in groups {
                // (the one kept: not named like a copy ("x copy.jpg", "x (1).jpg"), the oldest,
                // the nearest the top)
                g.sort_by(|a, b| copy_like(&a.0).cmp(&copy_like(&b.0)).then(a.1.cmp(&b.1)).then(a.0.components().count().cmp(&b.0.components().count())).then(a.0.cmp(&b.0)));
                out.push(Copies { size, files: g.into_iter().map(|x| x.0).collect() });
            }
        }
    }
    // (what frees the most first)
    out.sort_by(|a, b| (b.size * (b.files.len() as u64 - 1)).cmp(&(a.size * (a.files.len() as u64 - 1))).then(a.files[0].cmp(&b.files[0])));
    Ok(out)
}

/// named the way copies are: "photo copy.jpg", "photo - Copy.jpg", "photo (1).jpg", "photo(2)"
fn copy_like(p: &Path) -> bool {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = stem.trim_end();
    if stem.ends_with(" copy") || stem.ends_with("- copy") || stem.contains(" copy (") || stem.ends_with("_copy") {
        return true;
    }
    // ("(2)", and Strata's own "(copy)", "(copy 2)", in the language spoken)
    let word = tr("copy").to_lowercase();
    stem.strip_suffix(')').and_then(|s| s.rsplit_once('(')).is_some_and(|(_, n)| {
        let n = [word.as_str(), "copy"].iter().find_map(|w| n.strip_prefix(w)).map_or(n, |r| if r.is_empty() { "1" } else { r.trim_start() });
        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
    })
}

// ---- what fills it ---------------------------------------------------------------------------

/// a folder or file and the room it takes on the drive; a folder's biggest things inside it
/// (the smallest past 300 made one "N more")
#[derive(Clone, Debug)]
pub struct Node {
    /// as it is shown, and as it is called on the drive (not always text: shown, then opened by,
    /// a name that isn't UTF-8 went nowhere (#850))
    pub name: String,
    pub own: std::ffi::OsString,
    pub size: u64,
    /// how many things in it, all the way down, couldn't be read: it is at least this big (#849)
    pub unread: u64,
    pub dir: bool,
    /// the many small ones together
    pub rest: bool,
    pub kids: Vec<Node>,
}

pub struct Survey {
    pub seen: AtomicU64,
    pub got: Mutex<Option<Node>>,
    pub stop: AtomicBool,
}

/// a folder measured in the background (on its own drive only)
pub fn survey(dir: PathBuf, ctx: egui::Context) -> Arc<Survey> {
    let s = Arc::new(Survey { seen: AtomicU64::new(0), got: Mutex::new(None), stop: AtomicBool::new(false) });
    let me = s.clone();
    std::thread::spawn(move || {
        let dev = std::fs::metadata(&dir).map(|m| m.dev()).unwrap_or(0);
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.to_string_lossy().into_owned());
        let mut root = measure(&dir, name.into(), dev, &me, &mut std::collections::HashSet::new());
        root.dir = true;
        *me.got.lock().unwrap() = Some(root);
        ctx.request_repaint();
    });
    s
}

/// `linked`: the files with more than one name met so far, counted once (#93)
fn measure(p: &Path, own: std::ffi::OsString, dev: u64, me: &Survey, linked: &mut std::collections::HashSet<u64>) -> Node {
    let mut kids = Vec::new();
    let mut unread = 0;
    match std::fs::read_dir(p) {
        Err(_) => unread += 1,
        Ok(rd) => {
            for e in rd {
                if me.stop.load(Ordering::Relaxed) {
                    break;
                }
                // (gone since it was listed: not there to be counted)
                let m = e.and_then(|e| Ok((e.file_name(), e.path(), std::fs::symlink_metadata(e.path())?)));
                let (n, path, m) = match m {
                    Ok(x) => x,
                    Err(e) => {
                        unread += (e.kind() != std::io::ErrorKind::NotFound) as u64;
                        continue;
                    }
                };
                me.seen.fetch_add(1, Ordering::Relaxed);
                if m.is_dir() && m.dev() == dev {
                    kids.push(measure(&path, n, dev, me, linked));
                } else if m.is_file() {
                    // (the room it takes, not how long it says it is: a sparse file takes little. One
                    // file with two names (hard links) takes its room once)
                    let size = if m.nlink() > 1 && !linked.insert(m.ino()) { 0 } else { m.blocks() * 512 };
                    kids.push(Node { name: n.to_string_lossy().into_owned(), own: n, size, unread: 0, dir: false, rest: false, kids: Vec::new() });
                }
            }
        }
    }
    unread += kids.iter().map(|k| k.unread).sum::<u64>();
    kids.sort_by_key(|k| std::cmp::Reverse(k.size));
    if kids.len() > 300 {
        let more = kids.split_off(300);
        kids.push(Node { name: trf("{} more", &[&(more.len())]), own: Default::default(), size: more.iter().map(|k| k.size).sum(), unread: more.iter().map(|k| k.unread).sum(), dir: false, rest: true, kids: Vec::new() });
    }
    let size = kids.iter().map(|k| k.size).sum::<u64>() + std::fs::symlink_metadata(p).map(|m| m.blocks() * 512).unwrap_or(0);
    Node { name: own.to_string_lossy().into_owned(), own, size, unread, dir: true, rest: false, kids }
}

/// boxes for these sizes (biggest first) filling `r`, each as near square as can be
/// (the "squarified" treemap)
pub fn squares(sizes: &[f64], r: egui::Rect) -> Vec<egui::Rect> {
    let total: f64 = sizes.iter().sum();
    let mut out = vec![egui::Rect::NOTHING; sizes.len()];
    if total <= 0.0 || r.width() <= 0.0 || r.height() <= 0.0 {
        return out;
    }
    let scale = (r.width() as f64 * r.height() as f64) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| s * scale).collect();
    let mut left = r;
    let mut i = 0;
    while i < areas.len() {
        let side = left.width().min(left.height()) as f64;
        let worst = |a: &[f64]| -> f64 {
            let sum: f64 = a.iter().sum();
            let (mx, mn) = a.iter().fold((0f64, f64::MAX), |(x, n), v| (x.max(*v), n.min(*v)));
            if sum <= 0.0 || mn <= 0.0 {
                return f64::MAX;
            }
            (side * side * mx / (sum * sum)).max(sum * sum / (side * side * mn))
        };
        let mut j = i + 1;
        while j < areas.len() && worst(&areas[i..=j]) <= worst(&areas[i..j]) {
            j += 1;
        }
        let row = &areas[i..j];
        let sum: f64 = row.iter().sum();
        if left.width() >= left.height() {
            // (a column at the left)
            let w = (sum / left.height() as f64) as f32;
            let mut y = left.top();
            for (k, a) in row.iter().enumerate() {
                let h = (*a / w as f64) as f32;
                out[i + k] = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(w, h));
                y += h;
            }
            left.min.x += w;
        } else {
            // (a row along the top)
            let h = (sum / left.width() as f64) as f32;
            let mut x = left.left();
            for (k, a) in row.iter().enumerate() {
                let w = (*a / h as f64) as f32;
                out[i + k] = egui::Rect::from_min_size(egui::pos2(x, left.top()), egui::vec2(w, h));
                x += w;
            }
            left.min.y += h;
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(m: &Mutex<Option<T>>) {
        for _ in 0..2000 {
            if m.lock().unwrap().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("never finished");
    }

    #[test]
    fn copies_are_found_and_nothing_else() {
        let d = std::env::temp_dir().join(format!("strata-dups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut big2 = big.clone();
        *big2.last_mut().unwrap() ^= 1; // (the same size and beginning, a different end)
        std::fs::write(d.join("song.mp3"), &big).unwrap();
        std::fs::write(d.join("a/song copy.mp3"), &big).unwrap();
        std::fs::write(d.join("a/b/song (1).mp3"), &big).unwrap();
        std::fs::write(d.join("almost.mp3"), &big2).unwrap();
        std::fs::write(d.join("note.txt"), "hello").unwrap();
        std::fs::write(d.join("a/note.txt"), "hello").unwrap();
        std::fs::write(d.join("other.txt"), "world").unwrap();
        std::fs::hard_link(d.join("other.txt"), d.join("a/linked.txt")).unwrap();
        std::fs::write(d.join("empty1"), "").unwrap();
        std::fs::write(d.join("empty2"), "").unwrap();
        let h = hunt(d.clone(), egui::Context::default());
        wait(&h.got);
        let got = h.got.lock().unwrap().clone().unwrap().unwrap();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].size, 300_000);
        assert_eq!(got[0].files.len(), 3, "the near-copy isn't one");
        assert_eq!(got[1].files.len(), 2);
        assert!(got[1].files.iter().all(|f| f.file_name().unwrap() == "note.txt"));
        assert_eq!(got[0].files[0], d.join("song.mp3"), "the one kept isn't named like a copy");
        assert!(copy_like(Path::new("a/photo - Copy.jpg")) && copy_like(Path::new("photo (12).png")) && !copy_like(Path::new("Song (Live).mp3")) && !copy_like(Path::new("copyright.txt")));
        // (what Strata's own Duplicate names them)
        assert!(copy_like(Path::new("photo (copy).jpg")) && copy_like(Path::new("photo (copy 2).jpg")) && !copy_like(Path::new("photo (copy that).jpg")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// thousands of files of one size are told apart at once (#851)
    #[test]
    fn many_of_one_size() {
        let d = std::env::temp_dir().join(format!("strata-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..6000 {
            std::fs::write(d.join(format!("{i}")), format!("{i:08}")).unwrap();
        }
        std::fs::write(d.join("copy"), "00000007").unwrap();
        let h = hunt(d.clone(), egui::Context::default());
        wait(&h.got);
        let got = h.got.lock().unwrap().clone().unwrap().unwrap();
        assert!(got.len() == 1 && got[0].files.len() == 2, "{got:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_is_measured_and_mapped() {
        let d = std::env::temp_dir().join(format!("strata-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("big/inner")).unwrap();
        std::fs::write(d.join("big/inner/a.bin"), vec![1u8; 400_000]).unwrap();
        std::fs::write(d.join("small.bin"), vec![1u8; 40_000]).unwrap();
        for i in 0..320 {
            std::fs::write(d.join(format!("tiny{i}")), "x").unwrap();
        }
        let s = survey(d.clone(), egui::Context::default());
        wait(&s.got);
        let root = s.got.lock().unwrap().clone().unwrap();
        assert_eq!(root.kids[0].name, "big");
        assert!(root.kids[0].size >= 400_000 && root.kids[0].kids[0].name == "inner");
        assert_eq!(root.kids.len(), 301, "300 and the rest together");
        assert!(root.kids.last().unwrap().rest);
        // (a name that isn't text, and a folder that can't be read (#849, #850))
        use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
        let odd = std::ffi::OsStr::from_bytes(b"caf\xe9");
        std::fs::create_dir_all(d.join("big").join(odd).join("shut")).unwrap();
        std::fs::write(d.join("big").join(odd).join("b.bin"), vec![1u8; 900_000]).unwrap();
        std::fs::set_permissions(d.join("big").join(odd).join("shut"), std::fs::Permissions::from_mode(0)).unwrap();
        let s = survey(d.clone(), egui::Context::default());
        wait(&s.got);
        let root = s.got.lock().unwrap().clone().unwrap();
        assert_eq!(root.kids[0].kids[0].own, odd);
        if std::fs::read_dir(d.join("big").join(odd).join("shut")).is_err() {
            assert_eq!((root.unread, root.kids[0].unread, root.kids[0].kids[0].unread, root.kids[1].unread), (1, 1, 1, 0));
        }
        std::fs::set_permissions(d.join("big").join(odd).join("shut"), std::fs::Permissions::from_mode(0o700)).unwrap();
        // the boxes fill the space, each as big as its share
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 400.0));
        let sizes = [50.0, 25.0, 12.5, 12.5];
        let b = squares(&sizes, r);
        let area: f32 = b.iter().map(|x| x.area()).sum();
        assert!((area - r.area()).abs() < 1.0, "{area}");
        for (x, s) in b.iter().zip(sizes) {
            assert!((x.area() / r.area() - (s / 100.0) as f32).abs() < 0.001);
            assert!(r.expand(0.01).contains_rect(*x));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod still_tests {
    use super::*;

    /// a copy saved over after the search isn't a copy any more: kept (#90)
    #[test]
    fn a_changed_copy_is_kept() {
        let d = std::env::temp_dir().join(format!("strata-still-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a, b, c) = (d.join("a.txt"), d.join("b.txt"), d.join("c.txt"));
        for f in [&a, &b, &c] {
            std::fs::write(f, "same").unwrap();
        }
        let files = vec![a.clone(), b.clone(), c.clone()];
        let ticked: std::collections::HashSet<PathBuf> = [b.clone(), c.clone()].into_iter().collect();
        assert_eq!(still_copies(&files, &ticked, &|| Ok(())).unwrap(), (vec![b.clone(), c.clone()], vec![]));
        std::fs::write(&c, "edited since").unwrap();
        assert_eq!(still_copies(&files, &ticked, &|| Ok(())).unwrap(), (vec![b.clone()], vec![c.clone()]));
        // (the one kept changed: none of the ticked is a copy of it now)
        std::fs::write(&c, "same").unwrap();
        std::fs::write(&a, "the kept one changed").unwrap();
        assert_eq!(still_copies(&files, &ticked, &|| Ok(())).unwrap().0, Vec::<PathBuf>::new());
        // (every one ticked: they go only while all the same)
        let all: std::collections::HashSet<PathBuf> = files.iter().cloned().collect();
        std::fs::write(&a, "same").unwrap();
        assert_eq!(still_copies(&files, &all, &|| Ok(())).unwrap().0.len(), 3);
        std::fs::remove_file(&b).unwrap();
        assert_eq!(still_copies(&files, &all, &|| Ok(())).unwrap().0, Vec::<PathBuf>::new(), "one gone: none of them can be told the same, all kept");
        // (stopped in the middle of a big one: nothing is said of any of them (#852))
        std::fs::write(&a, vec![0u8; 1 << 20]).unwrap();
        let asked = AtomicU64::new(0);
        let stop = || if asked.fetch_add(1, Ordering::Relaxed) >= 3 { Err("Stopped".to_string()) } else { Ok(()) };
        assert!(still_copies(&files, &ticked, &stop).is_err());
        assert_eq!(asked.load(Ordering::Relaxed), 4, "heard inside the file");
        let _ = std::fs::remove_dir_all(&d);
    }
}
