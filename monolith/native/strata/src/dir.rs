//! What a folder holds (read on a thread of its own), how it is sorted, and the watch on it:
//! the list re-reads itself when something in the folder changes.

use std::collections::HashMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use crate::mime::{self, Kind};
use crate::util;
use crate::i18n::tr;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Dir(PathBuf),
    Trash,
    /// what was opened lately (the desktop's shared list, recently-used.xbel)
    Recent,
    /// the files and folders starred
    Starred,
    /// the ones put together to copy or compress in one go (gathered.rs)
    Collection,
}

impl Place {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Place::Dir(p) => Some(p),
            Place::Trash | Place::Recent | Place::Starred | Place::Collection => None,
        }
    }
    pub fn title(&self) -> String {
        match self {
            Place::Trash => tr("Trash").into(),
            Place::Recent => tr("Recent").into(),
            Place::Starred => tr("Starred").into(),
            Place::Collection => tr("Collection").into(),
            Place::Dir(p) if *p == util::home() => tr("Home").into(),
            Place::Dir(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub link: bool,
    pub broken: bool,
    pub hidden: bool,
    pub exec: bool,
    /// a file's bytes; a folder's number of things (None: not counted)
    pub size: u64,
    pub count: Option<u32>,
    pub mtime: i64,
    /// which file it is and when to the nanosecond (inode, ns): a picture replaced by another of
    /// the same size within the second isn't taken for the old one (#268)
    pub stamp: u64,
    pub mime: String,
    pub kind: Kind,
    /// in the trash: where it was, and its record
    pub origin: Option<PathBuf>,
    pub info: Option<PathBuf>,
    /// when it was last opened, in milliseconds (Recent: what it is sorted by), 0: not known
    pub used: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Size,
    Modified,
    Type,
}

impl SortBy {
    pub const ALL: [SortBy; 4] = [SortBy::Name, SortBy::Size, SortBy::Modified, SortBy::Type];
    pub fn name(self) -> &'static str {
        match self {
            SortBy::Name => tr("Name"),
            SortBy::Size => tr("Size"),
            SortBy::Modified => tr("Modified"),
            SortBy::Type => tr("Type"),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            SortBy::Name => "name",
            SortBy::Size => "size",
            SortBy::Modified => "modified",
            SortBy::Type => "type",
        }
    }
    pub fn from_key(k: &str) -> SortBy {
        SortBy::ALL.into_iter().find(|s| s.key() == k).unwrap_or(SortBy::Name)
    }
}

pub fn entry_of(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let lm = std::fs::symlink_metadata(path).ok()?;
    let link = lm.file_type().is_symlink();
    let (m, broken) = if link {
        match std::fs::metadata(path) {
            Ok(m) => (m, false),
            Err(_) => (lm, true),
        }
    } else {
        (lm, false)
    };
    let is_dir = m.is_dir();
    let mime = if is_dir {
        "inode/directory".to_string()
    } else if !m.is_file() && !broken {
        "inode/special".to_string()
    } else {
        mime::db().of_name(&name).to_string()
    };
    let exec = !is_dir && m.permissions().mode() & 0o111 != 0;
    let mime = if mime.is_empty() && exec { "application/x-executable".to_string() } else { mime };
    Some(Entry {
        hidden: name.starts_with('.'),
        kind: mime::kind_of(&mime),
        name,
        path: path.to_path_buf(),
        is_dir,
        link,
        broken,
        exec,
        size: if is_dir { 0 } else { m.len() },
        count: None,
        mtime: m.mtime(),
        stamp: m.ino().wrapping_mul(1_000_000_007) ^ m.mtime_nsec() as u64,
        mime,
        origin: None,
        info: None,
        used: 0,
    })
}

/// how many things a folder holds (stops counting at 9999)
fn count(path: &Path) -> Option<u32> {
    Some(std::fs::read_dir(path).ok()?.take(9999).count() as u32)
}

pub fn list(place: &Place) -> Result<Vec<Entry>, String> {
    match place {
        Place::Trash => Ok(crate::ops::trash_list()),
        Place::Recent => Ok(crate::recent::list()),
        Place::Starred => Ok(crate::recent::starred_list()),
        Place::Collection => Ok(crate::gathered::list()),
        Place::Dir(dir) => {
            let rd = std::fs::read_dir(dir).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => tr("This folder is gone").to_string(),
                std::io::ErrorKind::PermissionDenied => tr("You aren't allowed to look in this folder").to_string(),
                _ => e.to_string(),
            })?;
            let mut out: Vec<Entry> = rd.flatten().filter_map(|e| entry_of(&e.path())).collect();
            // (the first few hundred folders say how much is in them)
            let mut budget = 400;
            for e in out.iter_mut().filter(|e| e.is_dir) {
                if budget == 0 {
                    break;
                }
                budget -= 1;
                e.count = count(&e.path);
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
pub fn sort(v: &mut [Entry], by: SortBy, descending: bool, folders_first: bool) {
    sort_with(v, by, descending, folders_first, None);
}

/// …with folders' totals (as the Size column shows them) when there are: by Size, a folder goes
/// by its total; one not counted yet goes after the counted ones whichever way it is sorted, by
/// how many things it holds among those (#201)
pub fn sort_with(v: &mut [Entry], by: SortBy, descending: bool, folders_first: bool, totals: Option<&dyn Fn(&Entry) -> Option<u64>>) {
    let totals: Vec<Option<u64>> = match (by, totals) {
        (SortBy::Size, Some(f)) => v.iter().map(|e| if e.is_dir { f(e) } else { Some(e.size) }).collect(),
        _ => Vec::new(),
    };
    let mut order: Vec<usize> = (0..v.len()).collect();
    let cmp = |ia: usize, ib: usize| -> std::cmp::Ordering {
        let (a, b) = (&v[ia], &v[ib]);
        if folders_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let name = || util::natural_cmp(&a.name, &b.name);
        if !totals.is_empty() {
            let o = match (totals[ia], totals[ib]) {
                (Some(x), Some(y)) => x.cmp(&y).then_with(|| a.count.cmp(&b.count)).then_with(name),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => a.count.cmp(&b.count).then_with(name),
            };
            return if descending { o.reverse() } else { o };
        }
        let o = match by {
            SortBy::Name => name(),
            SortBy::Size => a.size.cmp(&b.size).then_with(|| a.count.cmp(&b.count)).then_with(name),
            SortBy::Modified => a.mtime.cmp(&b.mtime).then_with(name),
            // (the trash's "Was in" and a search's "In" column sort by the folder they show; a
            // folder's own things all have the same one, so by their type (#202))
            SortBy::Type => {
                fn folder(e: &Entry) -> Option<&Path> {
                    e.origin.as_deref().and_then(Path::parent).or(e.path.parent())
                }
                folder(a).cmp(&folder(b)).then_with(|| a.mime.cmp(&b.mime)).then_with(name)
            }
        };
        if descending { o.reverse() } else { o }
    };
    order.sort_by(|&a, &b| cmp(a, b));
    // (put in that order where they are, without copies: slot i takes what was at order[i])
    let mut done = vec![false; v.len()];
    for start in 0..v.len() {
        if done[start] {
            continue;
        }
        let mut at = start;
        loop {
            done[at] = true;
            let from = order[at];
            if from == start {
                break;
            }
            v.swap(at, from);
            at = from;
        }
    }
}

/// a folder read on its own thread; the answer comes back with the number it was asked with,
/// so an answer for a folder already left is dropped
pub struct Loader {
    tx: Sender<(u64, Place, Result<Vec<Entry>, String>)>,
    pub rx: Receiver<(u64, Place, Result<Vec<Entry>, String>)>,
}

impl Loader {
    pub fn new() -> Loader {
        let (tx, rx) = channel();
        Loader { tx, rx }
    }
    pub fn load(&self, id: u64, place: Place, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = list(&place);
            let _ = tx.send((id, place, r));
            ctx.request_repaint();
        });
    }
}

/// The folders on show, watched (inotify on Linux, kqueue on the BSDs): `changed` gives the ones
/// something happened in. Elsewhere nothing is watched, and F5 re-reads.
pub struct Watcher {
    fd: i32,
    // (inotify: watch number → folder. kqueue: the folder's own open file → folder)
    map: Arc<Mutex<HashMap<i32, PathBuf>>>,
    rx: Receiver<PathBuf>,
}

#[cfg(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
const KQUEUE: bool = true;

impl Watcher {
    #[cfg(target_os = "linux")]
    pub fn new(ctx: &egui::Context) -> Watcher {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        let map: Arc<Mutex<HashMap<i32, PathBuf>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = channel();
        if fd >= 0 {
            let (map2, ctx) = (map.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
                    if n <= 0 {
                        break;
                    }
                    let mut at = 0usize;
                    let (mut any, mut urgent) = (false, false);
                    while at + std::mem::size_of::<libc::inotify_event>() <= n as usize {
                        let ev = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at) as *const libc::inotify_event) };
                        let mut map = map2.lock().unwrap();
                        if let Some(p) = map.get(&ev.wd) {
                            any |= tx.send(p.clone()).is_ok();
                            // (another window's moves: at once, not after the wait (#118))
                            urgent |= p.ends_with("strata-moves");
                        }
                        // (the folder gone (or its drive): its watch ended, so taken out; one made
                        // again at that path is watched anew, not taken as watched already (#178))
                        if ev.mask & libc::IN_IGNORED != 0 {
                            map.remove(&ev.wd);
                        }
                        drop(map);
                        at += std::mem::size_of::<libc::inotify_event>() + ev.len as usize;
                    }
                    if urgent {
                        ctx.request_repaint();
                    } else if any {
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                }
            });
        }
        Watcher { fd, map, rx }
    }

    /// (the BSDs: a kqueue, each folder held open and its changes asked for: an entry made,
    /// removed or renamed in it is a write to the folder)
    #[cfg(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
    pub fn new(ctx: &egui::Context) -> Watcher {
        let fd = unsafe { libc::kqueue() };
        let map: Arc<Mutex<HashMap<i32, PathBuf>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = channel();
        if fd >= 0 {
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
            let (map2, ctx) = (map.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut evs: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
                loop {
                    let n = unsafe { libc::kevent(fd, std::ptr::null(), 0, evs.as_mut_ptr(), evs.len() as _, std::ptr::null()) };
                    if n < 0 {
                        if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                            continue;
                        }
                        break;
                    }
                    let mut any = false;
                    for ev in &evs[..n as usize] {
                        if let Some(p) = map2.lock().unwrap().get(&(ev.ident as i32)) {
                            any |= tx.send(p.clone()).is_ok();
                        }
                    }
                    if any {
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                }
            });
        }
        Watcher { fd, map, rx }
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")))]
    pub fn new(_ctx: &egui::Context) -> Watcher {
        let (_tx, rx) = channel();
        Watcher { fd: -1, map: Arc::new(Mutex::new(HashMap::new())), rx }
    }

    /// the folders to watch now: the ones no longer on show are let go
    pub fn set(&mut self, dirs: &[PathBuf]) {
        #[cfg(target_os = "linux")]
        {
            if self.fd < 0 {
                return;
            }
            let mut map = self.map.lock().unwrap();
            let gone: Vec<i32> = map.iter().filter(|(_, p)| !dirs.contains(p)).map(|(wd, _)| *wd).collect();
            for wd in gone {
                unsafe { libc::inotify_rm_watch(self.fd, wd) };
                map.remove(&wd);
            }
            for d in dirs {
                if map.values().any(|p| p == d) {
                    continue;
                }
                let Ok(c) = std::ffi::CString::new(d.as_os_str().as_encoded_bytes()) else { continue };
                let mask = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
                let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
                if wd >= 0 {
                    map.insert(wd, d.clone());
                }
            }
        }
        #[cfg(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
        {
            let _ = KQUEUE;
            if self.fd < 0 {
                return;
            }
            let mut map = self.map.lock().unwrap();
            // (a folder let go: its file closed, which takes it out of the kqueue too)
            let gone: Vec<i32> = map.iter().filter(|(_, p)| !dirs.contains(p)).map(|(f, _)| *f).collect();
            for f in gone {
                unsafe { libc::close(f) };
                map.remove(&f);
            }
            for d in dirs {
                if map.values().any(|p| p == d) {
                    continue;
                }
                let Ok(c) = std::ffi::CString::new(d.as_os_str().as_encoded_bytes()) else { continue };
                let f = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
                if f < 0 {
                    continue;
                }
                let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
                ev.ident = f as _;
                ev.filter = libc::EVFILT_VNODE;
                ev.flags = libc::EV_ADD | libc::EV_CLEAR;
                ev.fflags = libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_ATTRIB | libc::NOTE_EXTEND;
                if unsafe { libc::kevent(self.fd, &ev, 1, std::ptr::null_mut(), 0, std::ptr::null()) } < 0 {
                    unsafe { libc::close(f) };
                    continue;
                }
                map.insert(f, d.clone());
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")))]
        let _ = dirs;
    }

    pub fn changed(&mut self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = Vec::new();
        while let Ok(p) = self.rx.try_recv() {
            if !v.contains(&p) {
                v.push(p);
            }
        }
        v
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // (kqueue: the folders' own files too)
        #[cfg(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
        for f in self.map.lock().unwrap().keys() {
            unsafe { libc::close(*f) };
        }
        if self.fd >= 0 {
            unsafe { libc::close(self.fd) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_then_natural_names() {
        let d = std::env::temp_dir().join(format!("strata-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("zeta")).unwrap();
        std::fs::create_dir_all(d.join("Alpha")).unwrap();
        for (n, len) in [("b10.txt", 5), ("b2.txt", 50), (".hidden", 1), ("song.flac", 500)] {
            std::fs::write(d.join(n), vec![0u8; len]).unwrap();
        }
        std::fs::write(d.join("zeta/inside"), "").unwrap();
        let mut v = list(&Place::Dir(d.clone())).unwrap();
        sort(&mut v, SortBy::Name, false, true);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "zeta", ".hidden", "b2.txt", "b10.txt", "song.flac"]);
        assert_eq!(v[1].count, Some(1));
        assert!(v[2].hidden);
        assert_eq!(v[5].kind, Kind::Audio);
        sort(&mut v, SortBy::Size, true, true);
        let names: Vec<&str> = v.iter().filter(|e| !e.is_dir).map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["song.flac", "b2.txt", "b10.txt", ".hidden"]);
        // (folders by their totals as shown; one not counted yet after, either way (#201))
        let big = |e: &Entry| match e.name.as_str() {
            "Alpha" => Some(9_000_000),
            _ => None,
        };
        sort_with(&mut v, SortBy::Size, true, true, Some(&big));
        assert_eq!(v[0].name, "Alpha");
        sort_with(&mut v, SortBy::Size, false, true, Some(&big));
        assert_eq!(v[0].name, "Alpha", "not counted yet: last, whichever way");
        let small = |e: &Entry| if e.name == "zeta" { Some(1) } else { Some(5) };
        sort_with(&mut v, SortBy::Size, true, true, Some(&small));
        assert_eq!(v[0].name, "Alpha");
        assert!(list(&Place::Dir(d.join("missing"))).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
    #[test]
    fn a_change_in_a_watched_folder_is_seen() {
        let d = std::env::temp_dir().join(format!("strata-watch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ctx = egui::Context::default();
        let mut w = Watcher::new(&ctx);
        w.set(&[d.clone()]);
        std::fs::write(d.join("new.txt"), "x").unwrap();
        let mut seen = Vec::new();
        for _ in 0..40 {
            seen = w.changed();
            if !seen.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert_eq!(seen, vec![d.clone()]);
        // (that one write is seen twice, made and closed: the second may come a moment later)
        std::thread::sleep(std::time::Duration::from_millis(80));
        let _ = w.changed();
        w.set(&[]);
        std::fs::write(d.join("more.txt"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(w.changed().is_empty(), "a folder let go is no longer watched");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod bench_sort {
    use super::*;
    /// (by hand, release: --ignored bench_refilter_parts) what a letter typed in the filter costs
    #[test]
    #[ignore]
    fn bench_refilter_parts() {
        let mut v: Vec<Entry> = (0..50_000).map(|i| {
            let name = format!("file-{i:05}.txt");
            Entry { path: PathBuf::from(format!("/x/{name}")), name, is_dir: false, link: false, broken: false, hidden: false, exec: false, size: 1, count: None, mtime: 0, stamp: 0, mime: "text/plain".into(), kind: Kind::Text, origin: None, info: None, used: 0 }
        }).collect();
        sort(&mut v, SortBy::Name, false, true);
        let t = std::time::Instant::now();
        sort(&mut v, SortBy::Name, false, true);
        println!("sort, already sorted: {:?}", t.elapsed());
        let words = crate::search::words("file-4");
        let t = std::time::Instant::now();
        let n = v.iter().filter(|e| crate::search::matches(&e.name, &words)).count();
        println!("filter ({n} match): {:?}", t.elapsed());
    }
}
