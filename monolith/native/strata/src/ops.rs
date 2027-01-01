//! Work on files: copying, moving, the trash, deleting, renaming. Anything that can take a while
//! is a job on its own thread, with how far it is, a way to stop it, and (for what can be taken
//! back) how to undo it. Nothing is ever written over unless that was the answer to a question.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::dir::Entry;
use crate::util;
use crate::i18n::{tr, trf};

pub struct Job {
    pub id: u64,
    pub title: String,
    /// how far: `done` of `total` (total 0: no telling, a moving bar)
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    /// held where it is until let go on (the status bar's pause button)
    pub paused: AtomicBool,
    pub finished: AtomicBool,
    /// what it is on now
    pub note: Mutex<String>,
    pub error: Mutex<Option<String>>,
    /// what it made: selected when it is done
    pub made: Mutex<Vec<PathBuf>>,
    /// folders moved into one there already, (was, now): no Undo for those, but what is in them has
    /// a new place (#771)
    pub joined: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// what it deleted for good (out of the trash: where it had been): what was set on those
    /// (a highlight, badges) goes with them (#972)
    pub gone: Mutex<Vec<PathBuf>>,
    pub undo: Mutex<Option<Undo>>,
    /// files changed in place
    pub replaced: Mutex<Vec<Changed>>,
    /// what it says once it's done, in place of its title
    pub said: Mutex<Option<String>>,
    /// when it started, and how long it was held paused since (for the time left)
    pub started: std::time::Instant,
    pub held_ms: AtomicU64,
    /// a copy or a move: from where to where (its done and total are bytes then)
    pub route: Mutex<Option<Route>>,
    /// what it didn't get to (it failed or was stopped on the first of them): tried again later
    pub left: Mutex<Vec<PathBuf>>,
    /// what the progress window says it is doing (None: not file work it shows by itself)
    pub what: Mutex<Option<What>>,
    /// what `done` and `total` count (a Unit)
    pub unit: AtomicU8,
    /// the files it has to go through and the ones it has (0 in all: not counted)
    pub items: AtomicU64,
    pub items_done: AtomicU64,
    /// how fast it goes and how long it has left, looked at by the window as it draws
    pub pace: Mutex<crate::pace::Pace>,
    /// (tests: a copy held to this many bytes a second, to be looked at on its way; 0: as fast as it goes)
    pub limit: AtomicU64,
}

/// what a job's `done` and `total` count
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// only a share of the whole (a percent)
    Parts = 0,
    Bytes = 1,
    /// files and folders
    Items = 2,
}

/// what a job is, for the progress window: "Moving 1,204 items from Downloads to Videos"
#[derive(Clone, Debug)]
pub struct What {
    /// "Moving", "Copying", "Extracting", "Deleting"… or all of it in the job's own words
    /// ("Converting 5 files to MP3") when `whole`
    pub verb: String,
    pub whole: bool,
    /// the things picked: one is named, more are counted
    pub things: usize,
    pub one: Option<String>,
    pub from: Option<PathBuf>,
    pub to: Option<PathBuf>,
}

impl What {
    pub fn new(verb: &str, sources: &[PathBuf], to: Option<&Path>) -> What {
        let one = match sources {
            [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()),
            _ => None,
        };
        What { verb: verb.to_string(), whole: false, things: sources.len(), one, from: sources.first().and_then(|p| p.parent()).map(Path::to_path_buf), to: to.map(Path::to_path_buf) }
    }

    /// in the job's own words, with where it is done
    pub fn said(title: &str, to: Option<&Path>) -> What {
        What { verb: title.to_string(), whole: true, things: 0, one: None, from: None, to: to.map(Path::to_path_buf) }
    }
}

/// a folder as the progress window names it: its own name ("Downloads"), Home, the drive's top
pub fn place_name(p: &Path) -> String {
    if p == util::home() {
        return tr("Home").into();
    }
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// where a copy or a move goes
#[derive(Clone, Debug)]
pub struct Route {
    pub sources: Vec<PathBuf>,
    pub dest: PathBuf,
    pub moving: bool,
}

pub type JobRef = Arc<Job>;

#[derive(Clone, Debug)]
pub enum Undo {
    /// moved or renamed: (where it is now, where it was)
    Moved(Vec<(PathBuf, PathBuf)>),
    /// put in the trash
    Trashed(Vec<Binned>),
    /// made (copies, new folders, converted files): taken back by putting them in the trash, each
    /// only while it is as it was made (#227)
    Made(Vec<(PathBuf, Option<Print>)>),
    /// many renamed at once: (where it is now, where it was); taken back the same way, so
    /// names that were swapped round swap back
    Renamed(Vec<(PathBuf, PathBuf)>),
    /// changed in place (turned, info taken out); taken back by swapping the two, the changed one
    /// going to the trash
    Replaced(Vec<Changed>),
}

impl Undo {
    /// how many things it holds the names of (what the list of them is kept short by)
    pub fn weight(&self) -> usize {
        match self {
            Undo::Moved(v) | Undo::Renamed(v) => v.len(),
            Undo::Trashed(v) => v.len(),
            Undo::Made(v) => v.len(),
            Undo::Replaced(v) => v.len(),
        }
    }
}

/// the list of what can be taken back kept short: the last 30, and of those only as many as
/// hold 200,000 names together (thirty renames of a big folder each kept every name twice
/// (#58)). The newest always stays
pub fn trim_undo(list: &mut Vec<Undo>) {
    while list.len() > 30 || (list.len() > 1 && list.iter().map(Undo::weight).sum::<usize>() > 200_000) {
        list.remove(0);
    }
}

/// a thing in the trash: the file there, its record, where it was, and how to know it again. The
/// trash can be emptied and another file get the same name in it: Undo put that one back (#835)
#[derive(Clone, Debug)]
pub struct Binned {
    pub file: PathBuf,
    pub info: PathBuf,
    pub origin: PathBuf,
    same: Option<Same>,
    /// what its record says (where it was, and when it went)
    record: Option<Vec<u8>>,
}

impl Binned {
    /// as it is in the trash now
    pub fn of((file, info, origin): (PathBuf, PathBuf, PathBuf)) -> Binned {
        let (same, record) = (Same::of(&file), std::fs::read(&info).ok());
        Binned { file, info, origin, same, record }
    }

    /// one picked in the trash's list, which said it went at `when`: the list may be from before
    /// another one got its name
    pub fn listed(file: PathBuf, info: PathBuf, origin: PathBuf, when: i64) -> Binned {
        let mut b = Binned::of((file, info, origin));
        let said = b.record.as_deref().map(String::from_utf8_lossy).and_then(|t| t.lines().find_map(|l| l.strip_prefix("DeletionDate=")).map(parse_iso));
        if said.is_some_and(|w| w != when) {
            b.same = None;
        }
        b
    }

    /// whether the trash still has this very thing under that name (None: nothing is there)
    fn still(&self) -> Option<bool> {
        let now = Same::of(&self.file)?;
        Some(self.same == Some(now) && self.record == std::fs::read(&self.info).ok())
    }
}

/// a file changed in place: where it is, how the changed one was when it was put there, and the
/// old one in the trash
#[derive(Clone, Debug)]
pub struct Changed {
    pub now: PathBuf,
    /// where the old one was: another ending, when its kind changed
    pub was: PathBuf,
    made: Option<Print>,
    pub old: Binned,
}

impl Changed {
    pub fn of(now: PathBuf, old: (PathBuf, PathBuf, PathBuf)) -> Changed {
        Changed::moved(now.clone(), now, old)
    }

    pub fn moved(now: PathBuf, was: PathBuf, old: (PathBuf, PathBuf, PathBuf)) -> Changed {
        Changed { made: Print::of(&now), now, was, old: Binned::of(old) }
    }
}

/// how a thing was when it was made: which file, its size and time, and (a folder) how many
/// things are in it and the latest change among them. Another app may since have put things in
/// the new folder, or another file in the copy's place: Undo then leaves it (#227)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Print {
    same: Same,
    size: u64,
    mtime: i64,
    inside: Inside,
}

/// what a Print knows of the things in a folder
#[derive(Clone, Debug, PartialEq, Eq)]
enum Inside {
    /// not a folder
    None,
    /// how many there are, and the latest change among them
    All(u64, i64),
    /// too many to look through, or some can't be read: nothing can be said of them (#836)
    Unsure,
}

/// the most things in a folder looked through to tell whether it is still as it was made
const LOOKED: u64 = 200_000;

fn nsec(m: &std::fs::Metadata) -> i64 {
    m.mtime() * 1_000_000_000 + m.mtime_nsec()
}

impl Print {
    pub fn of(p: &Path) -> Option<Print> {
        fn walk(d: &Path, budget: &mut u64, count: &mut u64, newest: &mut i64) -> Option<()> {
            for e in std::fs::read_dir(d).ok()? {
                *budget = budget.checked_sub(1)?;
                let e = e.ok()?;
                *count += 1;
                let m = e.metadata().ok()?;
                *newest = (*newest).max(nsec(&m));
                if m.is_dir() {
                    walk(&e.path(), budget, count, newest)?;
                }
            }
            Some(())
        }
        let m = std::fs::symlink_metadata(p).ok()?;
        let inside = if m.is_dir() {
            let mut budget = LOOKED;
            // (tests: a folder of this name is "too big" past five things)
            #[cfg(test)]
            if p.file_name().is_some_and(|n| n == "too-many") {
                budget = 5;
            }
            let (mut count, mut newest) = (0, nsec(&m));
            match walk(p, &mut budget, &mut count, &mut newest) {
                Some(()) => Inside::All(count, newest),
                None => Inside::Unsure,
            }
        } else {
            Inside::None
        };
        Some(Print { same: Same { dev: m.dev(), ino: m.ino(), dir: m.is_dir() }, size: if m.is_dir() { 0 } else { m.len() }, mtime: nsec(&m), inside })
    }

    /// whether it is as it was then; None: there is no telling
    fn unchanged(&self, now: &Print) -> Option<bool> {
        if self.same != now.same || self.size != now.size || self.mtime != now.mtime {
            return Some(false);
        }
        if self.inside == Inside::Unsure || now.inside == Inside::Unsure {
            return None;
        }
        Some(self.inside == now.inside)
    }
}

impl Undo {
    /// made: how each is now kept, to be compared before it goes
    pub fn made(paths: Vec<PathBuf>) -> Undo {
        Undo::Made(paths.into_iter().map(|p| {
            let print = Print::of(&p);
            (p, print)
        }).collect())
    }

    pub fn redo_says(&self) -> String {
        match self {
            // (what was put back, to go to the trash again)
            Undo::Made(_) => tr("Redo (to the trash)").into(),
            Undo::Trashed(_) => tr("Redo (put back)").into(),
            _ => self.says().replacen(tr("Undo"), tr("Redo"), 1),
        }
    }

    pub fn says(&self) -> String {
        match self {
            Undo::Moved(v) if v.len() == 1 && v[0].0.parent() == v[0].1.parent() => tr("Undo rename").into(),
            Undo::Moved(_) => tr("Undo move").into(),
            Undo::Trashed(_) => tr("Undo move to trash").into(),
            Undo::Made(_) => tr("Undo (to the trash)").into(),
            Undo::Renamed(_) => tr("Undo rename").into(),
            Undo::Replaced(_) => tr("Undo the change").into(),
        }
    }
}

impl Job {
    /// how far it is: of what it counts, else of its files (a move within a drive has no bytes
    /// to count); None: no telling
    pub fn fraction(&self) -> Option<f32> {
        let (t, i) = (self.total.load(Ordering::Relaxed), self.items.load(Ordering::Relaxed));
        if t > 0 {
            Some((self.done.load(Ordering::Relaxed) as f32 / t as f32).clamp(0.0, 1.0))
        } else {
            (i > 0).then(|| (self.items_done.load(Ordering::Relaxed) as f32 / i as f32).clamp(0.0, 1.0))
        }
    }
    pub fn unit(&self) -> Unit {
        match self.unit.load(Ordering::Relaxed) {
            1 => Unit::Bytes,
            2 => Unit::Items,
            _ => Unit::Parts,
        }
    }
    pub fn count_in(&self, u: Unit) {
        self.unit.store(u as u8, Ordering::Relaxed);
    }
    /// how long it has been at it, in seconds (paused time left out)
    pub fn ran(&self) -> f64 {
        (self.started.elapsed().as_secs_f64() - self.held_ms.load(Ordering::Relaxed) as f64 / 1000.0).max(0.0)
    }
    /// looked at by the window as it draws (a few times a second): its speed and time left are
    /// worked out from these looks (pace.rs); not while it is paused
    pub fn look(&self) {
        if self.paused.load(Ordering::Relaxed) || self.finished.load(Ordering::Relaxed) {
            return;
        }
        // (what it counts, else its files: a move within a drive)
        let (mut done, mut total) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        if total == 0 && self.items.load(Ordering::Relaxed) > 0 {
            (done, total) = (self.items_done.load(Ordering::Relaxed), self.items.load(Ordering::Relaxed));
        }
        self.pace.lock().unwrap().look(self.ran(), done, total);
    }
    /// about how long it has left, smoothed (None: still working it out, or no telling)
    pub fn left(&self) -> Option<std::time::Duration> {
        self.pace.lock().unwrap().left()
    }
    /// how fast it goes now, in what it counts a second (bytes, files); None for a share only
    pub fn speed(&self) -> Option<f64> {
        if self.unit() == Unit::Parts || self.total.load(Ordering::Relaxed) == 0 {
            return None;
        }
        self.pace.lock().unwrap().speed()
    }
    /// what the progress window says it is: "Moving 1,204 items from Downloads to Videos"
    pub fn headline(&self) -> String {
        let Some(w) = self.what.lock().unwrap().clone() else { return self.title.clone() };
        let place = |p: &Path| place_name(p);
        if w.whole {
            return match &w.to {
                Some(to) => trf("{} in {}", &[&w.verb, &(place(to))]),
                None => w.verb,
            };
        }
        // (the files in all once they are counted, as Windows says them; one thing by its name)
        let files = self.items.load(Ordering::Relaxed);
        let subject = match (&w.one, files) {
            (Some(name), n) if n <= 1 => format!("“{name}”"),
            (_, n) if n as usize > w.things => trf("{} items", &[&(crate::pace::count_text(n))]),
            (Some(name), _) => format!("“{name}”"),
            _ => trf("{} items", &[&(crate::pace::count_text(w.things as u64))]),
        };
        match (&w.from, &w.to) {
            (Some(a), Some(b)) if a == b => trf("{} {} in {}", &[&w.verb, &subject, &(place(a))]),
            (Some(a), Some(b)) => trf("{} {} from {} to {}", &[&w.verb, &subject, &(place(a)), &(place(b))]),
            (Some(a), None) => trf("{} {} from {}", &[&w.verb, &subject, &(place(a))]),
            (None, Some(b)) => trf("{} {} to {}", &[&w.verb, &subject, &(place(b))]),
            (None, None) => format!("{} {subject}", w.verb),
        }
    }
    pub fn note(&self, s: &str) {
        *self.note.lock().unwrap() = s.to_string();
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// an error to leave with, once the job has been stopped; paused, it waits here
    pub fn check_stop(&self) -> Result<(), String> {
        loop {
            if self.stopped() {
                return Err(tr("Stopped").into());
            }
            if !self.paused.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
            self.held_ms.fetch_add(120, Ordering::Relaxed);
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);
/// (tests: every job started is held to this many bytes a second; 0, as always outside them: none)
pub static LIMIT: AtomicU64 = AtomicU64::new(0);

/// a job started: `work` runs on a thread, its error (if any) kept for the window to show
pub fn spawn(title: impl Into<String>, ctx: &egui::Context, work: impl FnOnce(&Job) -> Result<(), String> + Send + 'static) -> JobRef {
    let job = Arc::new(Job {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        title: title.into(),
        done: AtomicU64::new(0),
        total: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
        paused: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        note: Mutex::new(String::new()),
        error: Mutex::new(None),
        made: Mutex::new(Vec::new()),
        joined: Mutex::new(Vec::new()),
        gone: Mutex::new(Vec::new()),
        undo: Mutex::new(None),
        replaced: Mutex::new(Vec::new()),
        said: Mutex::new(None),
        started: std::time::Instant::now(),
        held_ms: AtomicU64::new(0),
        route: Mutex::new(None),
        left: Mutex::new(Vec::new()),
        what: Mutex::new(None),
        unit: AtomicU8::new(Unit::Parts as u8),
        items: AtomicU64::new(0),
        items_done: AtomicU64::new(0),
        pace: Mutex::new(crate::pace::Pace::default()),
        limit: AtomicU64::new(LIMIT.load(Ordering::Relaxed)),
    });
    let (j, ctx) = (job.clone(), ctx.clone());
    std::thread::spawn(move || {
        // (a mistake of its own in here ends the job, said: its card went on for ever)
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&j))).unwrap_or_else(|p| {
            let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            Err(trf("Something went wrong inside Strata: {}", &[&why]))
        });
        if let Err(e) = r {
            if !(j.stopped() && e == tr("Stopped")) {
                *j.error.lock().unwrap() = Some(e);
            }
        }
        j.finished.store(true, Ordering::SeqCst);
        ctx.request_repaint();
    });
    job
}

thread_local! {
    /// what the system called the last error put in words on this thread (0: none, or it was stopped)
    static WHY: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    /// the name the last copy on this thread was for, taken by something else by the time it was made
    static TAKEN: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
/// `say`, of something new that couldn't be made at `at`: something else is there by now, noted
fn say_new(e: std::io::Error, what: &str, at: &Path) -> String {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        TAKEN.set(Some(at.to_path_buf()));
    }
    say(e, what, at)
}
/// the copy to `at` failed as something else came there meanwhile: that isn't this copy's to take away
/// (two films of one name moved to a stick at once: the second deleted the first, already moved)
fn anothers(at: &Path) -> bool {
    TAKEN.with_borrow(|t| t.as_deref() == Some(at))
}
/// what a copy couldn't take along: how many can't be copied by anyone (pipes, sockets, devices),
/// and, where it goes on past a file it can't read or write (`go_on`), what it said of each
#[derive(Default)]
struct Missed {
    skipped: usize,
    go_on: bool,
    failed: Vec<String>,
}
/// the last error was that one thing's own (its rights, a name or a kind the drive there doesn't
/// take, gone meanwhile), so the next may well work; a full or lost drive stops them all.
/// `at`: where it was going
fn its_own(at: &Path) -> bool {
    matches!(WHY.get(), libc::EACCES | libc::EPERM | libc::ENOENT | libc::ENAMETOOLONG | libc::EINVAL | libc::EILSEQ | libc::ELOOP | libc::EFBIG | libc::EOPNOTSUPP | libc::ETXTBSY)
        && at.parent().is_none_or(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir()))
}
/// …said at the end: the first, and how many more. `rest`: something was copied
pub(crate) fn say_failed(failed: &[String], rest: bool) -> String {
    let Some(first) = failed.first() else { return String::new() };
    let what = if failed.len() == 1 { first.clone() } else { trf("{}. {} more like it", &[first, &(failed.len() - 1)]) };
    if rest { trf("{}. The rest was copied", &[&what]) } else { what }
}

/// `what`: the whole sentence, "Couldn't read “{}”: {}" (the name, then why)
fn say(e: std::io::Error, what: &str, path: &Path) -> String {
    WHY.set(e.raw_os_error().unwrap_or(0));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned());
    let why = match e.kind() {
        std::io::ErrorKind::PermissionDenied => tr("you aren't allowed to").to_string(),
        std::io::ErrorKind::NotFound => tr("it is gone").to_string(),
        std::io::ErrorKind::StorageFull => tr("the drive is full").to_string(),
        std::io::ErrorKind::ReadOnlyFilesystem => tr("the drive can't be written to").to_string(),
        _ => e.to_string(),
    };
    trf(what, &[&name, &why])
}

/// what to do when the place something goes to has that name already
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    KeepBoth,
    Replace,
    Skip,
}

/// the bytes in these (folders walked): what a copy will have to move
pub fn total_size(paths: &[PathBuf], stop: &AtomicBool) -> u64 {
    measure(paths, stop).0
}

/// …with how many files that is, and how many folders (each walked)
pub fn measure(paths: &[PathBuf], stop: &AtomicBool) -> (u64, u64, u64) {
    fn walk(p: &Path, stop: &AtomicBool, n: &mut (u64, u64, u64)) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(m) = std::fs::symlink_metadata(p) else { return };
        if m.is_dir() {
            n.2 += 1;
            // (stopped: the rest of a big folder not read through either (#484))
            let Ok(rd) = std::fs::read_dir(p) else { return };
            for e in rd.flatten() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                walk(&e.path(), stop, n);
            }
        } else {
            n.0 += m.len();
            n.1 += 1;
        }
    }
    // (a folder and something in it both picked (Starred, a search): counted once (#483))
    let outer: Vec<&PathBuf> = paths.iter().filter(|p| !paths.iter().any(|q| q != *p && p.starts_with(q))).collect();
    let mut seen = std::collections::HashSet::new();
    let mut n = (0, 0, 0);
    for p in outer.into_iter().filter(|p| seen.insert(*p)) {
        walk(p, stop, &mut n);
    }
    n
}

/// the names in `sources` that `dest` has already (the question to ask before a copy or move)
#[cfg(test)]
pub fn conflicts(sources: &[PathBuf], dest: &Path) -> Vec<String> {
    clashes(sources, dest).into_iter().filter_map(|(s, _)| s.file_name().map(|n| n.to_string_lossy().into_owned())).collect()
}

/// …as (the one coming, the one there)
pub fn clashes(sources: &[PathBuf], dest: &Path) -> Vec<(PathBuf, PathBuf)> {
    sources.iter().filter(|s| s.parent() != Some(dest)).filter_map(|s| Some((s.clone(), dest.join(s.file_name()?)))).filter(|(_, there)| std::fs::symlink_metadata(there).is_ok()).collect()
}

/// gone already with a folder it was in, one of `all` too
fn went_along(p: &Path, all: &[PathBuf]) -> bool {
    std::fs::symlink_metadata(p).is_err() && all.iter().any(|q| q != p && p.starts_with(q))
}

/// the same thing on the disk (one file reached two ways: through a link, a bind mount)
fn same_thing(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// a path with its links followed (as it is, when it can't be)
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// a file is copied in pieces this big
const CHUNK: usize = 1 << 20;
/// from here on a file is a big one: written under a passing name, and waited for by itself
const BIG: u64 = 16 << 20;

/// a thing copied, as it was when it was read
struct Copied {
    dir: bool,
    size: u64,
    mtime: i64,
    ctime: i64,
    ino: u64,
}

/// what a move copied to another drive: only these go from where they were, each only while it
/// is as it was copied (#833)
type Log = std::collections::HashMap<PathBuf, Copied>;

impl Copied {
    fn of(m: &std::fs::Metadata) -> Copied {
        Copied { dir: m.is_dir(), size: m.len(), mtime: nsec(m), ctime: m.ctime() * 1_000_000_000 + m.ctime_nsec(), ino: m.ino() }
    }

    /// the same version still (a folder: still one; what is in it is looked at by itself). (the
    /// number can be another for the same file on a network drive: its times are the same then)
    fn is(&self, m: &libc::stat) -> bool {
        let dir = m.st_mode & libc::S_IFMT == libc::S_IFDIR;
        let mtime = m.st_mtime as i64 * 1_000_000_000 + m.st_mtime_nsec as i64;
        let ctime = m.st_ctime as i64 * 1_000_000_000 + m.st_ctime_nsec as i64;
        dir == self.dir && (dir || (self.size == m.st_size as u64 && self.mtime == mtime && (self.ino == m.st_ino as u64 || self.ctime == ctime)))
    }
}

/// a file copied; how it was when it was opened to be read
fn copy_file(src: &Path, dst: &Path, job: &Job) -> Result<Copied, String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut from = std::fs::File::open(src).map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
    let meta = from.metadata().map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
    // (a link where it goes (replacing, joining folders): the link is replaced, not written through.
    // A shared folder's "notes.txt" linked to your ~/.bashrc had it written over)
    let link = std::fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink());
    if !link && same_thing(src, dst) {
        return Err(trf("“{}” is the very file it would replace", &[&(dst.display())]));
    }
    // (a file there already (joining folders): the copy is written beside it and put in its place
    // only once it is whole; a failed or stopped copy left neither the old nor the new (#81))
    let over = std::fs::symlink_metadata(dst).is_ok();
    let final_dst = dst;
    // (a big one too, though nothing is there: the computer going down, or the session ended, part way
    // left a cut-off film under its own name, looking like the whole one)
    let part = if over || meta.len() > BIG { Some(part_name(dst)) } else { None };
    let dst = part.as_deref().unwrap_or(dst);
    // (made private, its own rights given once it's all there: a 0600 file was readable by others
    // while it was copied)
    let mut to = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(dst).map_err(|e| say_new(e, words!("Couldn't write “{}”: {}"), dst))?;
    // (in pieces, each counted as it is written: a big file's bar moves all the way through it,
    // and Pause and Stop are heard within a piece)
    let mut buf = Vec::new();
    let r = (|| -> Result<(), String> {
        job.check_stop()?;
        // (on one drive that can (Btrfs, XFS, bcachefs): the new file shares the old one's data
        // until either is changed. At once however big, and no room taken)
        if job.limit.load(Ordering::Relaxed) == 0 && clone_file(&from, &to) {
            job.done.fetch_add(meta.len(), Ordering::Relaxed);
            return Ok(());
        }
        buf.resize(CHUNK, 0u8);
        // (a file with holes, a virtual computer's drive: they stay holes. Written out they took the
        // room it says it has, and could fill the drive)
        let holes = meta.blocks() * 512 < meta.len();
        let mut hole = false;
        let mut got = 0u64;
        loop {
            job.check_stop()?;
            let n = from.read(&mut buf).map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
            if n == 0 {
                // (one at its very end: its last byte makes the file as long as it is)
                if hole {
                    use std::io::{Seek, SeekFrom};
                    to.seek(SeekFrom::Current(-1)).and_then(|_| to.write_all(&[0])).map_err(|e| say(e, words!("Couldn't write “{}”: {}"), dst))?;
                }
                // (a phone or a share that stops early without a word: a move then took the
                // original away. One really made shorter meanwhile says so itself)
                if got < meta.len() && from.metadata().is_ok_and(|m| m.len() >= meta.len()) {
                    return Err(trf("“{}” ended early while it was read: not copied", &[&(src.display())]));
                }
                break;
            }
            got += n as u64;
            hole = holes && buf[..n].iter().all(|b| *b == 0) && {
                use std::io::{Seek, SeekFrom};
                to.seek(SeekFrom::Current(n as i64)).is_ok()
            };
            if !hole {
                to.write_all(&buf[..n]).map_err(|e| say(e, words!("Couldn't write “{}”: {}"), dst))?;
            }
            job.done.fetch_add(n as u64, Ordering::Relaxed);
            let limit = job.limit.load(Ordering::Relaxed);
            if limit > 0 {
                std::thread::sleep(std::time::Duration::from_secs_f64(n as f64 / limit as f64));
            }
        }
        Ok(())
    })();
    if r.is_err() {
        drop(to);
        let _ = std::fs::remove_file(dst);
        return r.map(|_| Copied::of(&meta));
    }
    // (as the administrator: no setuid or setgid copies (a stick's program made root's))
    let keep = if unsafe { libc::geteuid() } == 0 { 0o1777 } else { 0o7777 };
    // (out of an archive looked into: its look-only copies' rights aren't the file's own; yours
    // to change once copied (#104))
    let own = if src.starts_with(crate::inside::root()) { 0o200 } else { 0 };
    copy_marks(&from, &to);
    let _ = to.set_permissions(std::fs::Permissions::from_mode((meta.permissions().mode() & keep) | own));
    if let Ok(t) = meta.modified() {
        let _ = to.set_modified(t);
    }
    // (a full or lost server may only say so now: a move took the original away all the same)
    if let Err(e) = close(to) {
        let _ = std::fs::remove_file(dst);
        return Err(say(e, words!("Couldn't write “{}”: {}"), dst));
    }
    if part.is_some() {
        if over {
            if let Err(e) = std::fs::rename(dst, final_dst) {
                let _ = std::fs::remove_file(dst);
                return Err(say(e, words!("Couldn't replace “{}”: {}"), final_dst));
            }
        } else if let Err(e) = crate::rename::rename_new(dst, final_dst) {
            // (its name taken while it was copied: a free one beside it, and said)
            TAKEN.set(Some(final_dst.to_path_buf()));
            let free = util::unique_of(final_dst.parent().unwrap_or(Path::new("/")), final_dst.file_name().unwrap_or_default(), false);
            if e.kind() == std::io::ErrorKind::AlreadyExists && crate::rename::rename_new(dst, &free).is_ok() {
                WHY.set(libc::EEXIST);
                return Err(trf("“{}” was taken meanwhile: the copy is “{}”", &[&(final_dst.display()), &(free.file_name().unwrap_or_default().to_string_lossy())]));
            }
            let _ = std::fs::remove_file(dst);
            return Err(say(e, words!("Couldn't write “{}”: {}"), final_dst));
        }
    }
    Ok(Copied::of(&meta))
}

/// what other apps wrote on a file or a folder (Dolphin's tags, a comment, where it was downloaded
/// from), to the copy: a move to another drive lost it. A drive that keeps none: left out
#[cfg(target_os = "linux")]
fn copy_marks(from: &std::fs::File, to: &std::fs::File) {
    use std::os::fd::AsRawFd;
    let (from, to) = (from.as_raw_fd(), to.as_raw_fd());
    let mut names = vec![0u8; 1 << 16];
    let n = unsafe { libc::flistxattr(from, names.as_mut_ptr().cast(), names.len()) };
    if n <= 0 {
        return;
    }
    let mut v = vec![0u8; 1 << 16];
    for name in names[..n as usize].split_inclusive(|b| *b == 0).filter(|n| n.starts_with(b"user.")) {
        let Ok(name) = std::ffi::CStr::from_bytes_with_nul(name) else { continue };
        let n = unsafe { libc::fgetxattr(from, name.as_ptr(), v.as_mut_ptr().cast(), v.len()) };
        if n >= 0 {
            unsafe { libc::fsetxattr(to, name.as_ptr(), v.as_ptr().cast(), n as usize, 0) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn copy_marks(_: &std::fs::File, _: &std::fs::File) {}

/// the same, for a file made anew in another's place
pub(crate) fn marks_to(from: &Path, to: &Path) {
    if let (Ok(a), Ok(b)) = (std::fs::File::open(from), std::fs::File::open(to)) {
        copy_marks(&a, &b);
    }
}

/// closed, and whether all of it was written
fn close(f: std::fs::File) -> std::io::Result<()> {
    use std::os::fd::IntoRawFd;
    if unsafe { libc::close(f.into_raw_fd()) } != 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
    Ok(())
}

/// waits until what was copied to `at` is on its drive: only then may a move take the originals away
fn on_drive(at: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let f = std::fs::File::open(at.parent().unwrap_or(at))?;
        if unsafe { libc::syncfs(f.as_raw_fd()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = at;
    Ok(())
}

/// what one of a folder's things is called where it goes: its own name, or a free one when that is
/// one of the others that went before it. (a drive where "A.txt" and "a.txt" are one name: the
/// second took the first's place, and a move then removed both)
struct Names {
    /// the folder there was made for this one: whatever is in it came from here
    ours: bool,
    put: std::collections::HashMap<String, PathBuf>,
}

impl Names {
    fn place(&mut self, dir: &Path, name: &std::ffi::OsStr, folder: bool) -> PathBuf {
        let mut to = dir.join(name);
        let key = name.to_string_lossy().to_lowercase();
        if std::fs::symlink_metadata(&to).is_ok() && (self.ours || self.put.get(&key).is_some_and(|p| one_entry(p, &to))) {
            to = util::unique_of(dir, name, folder);
        }
        self.put.insert(key, to.clone());
        to
    }
}

/// two names of one thing in a folder (a drive that doesn't tell capitals apart), links not followed
fn one_entry(a: &Path, b: &Path) -> bool {
    match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// `to` is `from` itself, written with other capitals, on a drive where that is one name. (two hard
/// links with such names are two: the folder lists both)
pub fn only_capitals(from: &Path, to: &Path) -> bool {
    let low = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    from != to && from.parent() == to.parent() && low(from) == low(to) && one_entry(from, to)
        && to.parent().and_then(|d| std::fs::read_dir(d).ok()).is_some_and(|mut l| !l.any(|e| e.is_ok_and(|e| Some(e.file_name().as_os_str()) == to.file_name())))
}

/// the whole of `from` shared into `to` (empty, just made) by the file system, if it can
#[cfg(target_os = "linux")]
fn clone_file(from: &std::fs::File, to: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    // (FICLONE: _IOW(0x94, 9, int), which libc has for some kinds of computer only)
    const FICLONE: libc::c_ulong = if cfg!(any(target_arch = "mips", target_arch = "mips64", target_arch = "powerpc", target_arch = "powerpc64", target_arch = "sparc64")) { 0x8004_9409 } else { 0x4004_9409 };
    unsafe { libc::ioctl(to.as_raw_fd(), FICLONE as _, from.as_raw_fd()) == 0 }
}

#[cfg(not(target_os = "linux"))]
fn clone_file(_: &std::fs::File, _: &std::fs::File) -> bool {
    false
}

/// a free hidden name beside `p` for what is being made to take its place
fn part_name(p: &Path) -> PathBuf {
    let dir = p.parent().unwrap_or(Path::new("."));
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (short: its own name made it longer than a name may be (#774))
    util::unique(dir, &format!(".{}.strata-part", util::cut(&name, 100)))
}

/// `new` (whole, beside it) put in the place of `at`: the old one to the trash, where it can be
/// got back; on a drive without a trash it is put aside and removed only once the new one is in
/// (#81; the question said so). When it can't be, `new` is left where it is: what becomes of it is for whoever knows
/// whether it's a copy or the only one (#769); and whether the old one is back in its place
fn swap_in(new: &Path, at: &Path) -> Result<(), (String, bool)> {
    if let Err(e) = trash_one(at) {
        // (there is a trash, only it didn't take it (a full drive): nothing is replaced. It was
        // deleted for good, after "goes to the trash")
        if has_trash(at) {
            return Err((e, true));
        }
        let aside = part_name(at);
        std::fs::rename(at, &aside).map_err(|e| (say(e, words!("Couldn't replace “{}”: {}"), at), true))?;
        if let Err(e) = put_in(new, at) {
            return Err(match std::fs::rename(&aside, at) {
                Ok(()) => (say(e, words!("Couldn't replace “{}”: {}"), at), true),
                Err(_) => (trf("{} (the old one is at “{}” now)", &[&(say(e, words!("Couldn't replace “{}”: {}"), at)), &(aside.display())]), false),
            });
        }
        let _ = remove_any(&aside);
        return Ok(());
    }
    put_in(new, at).map_err(|e| (trf("{} (the old one is in the trash)", &[&(say(e, words!("Couldn't replace “{}”: {}"), at))]), false))
}

// (tests: the last step that fails, as if the drive went)
#[cfg(test)]
static SWAP_FAILS: Mutex<Option<PathBuf>> = Mutex::new(None);

// (tests: what another app does to a folder once a move has copied it)
#[cfg(test)]
static MEANWHILE: Mutex<Vec<(PathBuf, fn(&Path))>> = Mutex::new(Vec::new());

#[cfg(test)]
fn meanwhile(src: &Path) {
    let f = MEANWHILE.lock().unwrap().iter().find(|(p, _)| p == src).map(|x| x.1);
    if let Some(f) = f {
        f(src);
    }
}

fn put_in(new: &Path, at: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if SWAP_FAILS.lock().unwrap().as_deref() == Some(at) {
        return Err(std::io::Error::other("made to fail"));
    }
    std::fs::rename(new, at)
}

/// one thing copied, whatever it is (a link stays a link; a folder is gone through)
fn copy_tree(src: &Path, dst: &Path, job: &Job) -> Result<(), String> {
    let mut missed = Missed { go_on: true, ..Default::default() };
    copy_counting(src, dst, job, &mut missed, None)?;
    // (its own trouble, not the drive's: the next thing is copied all the same)
    WHY.set(libc::EOPNOTSUPP);
    if !missed.failed.is_empty() {
        return Err(say_failed(&missed.failed, true));
    }
    let skipped = missed.skipped;
    if skipped > 0 && std::fs::symlink_metadata(dst).is_ok() {
        return Err(trf(if skipped == 1 { "All of “{}” was copied but {} thing that can't be (a pipe, a socket or a device)" } else { "All of “{}” was copied but {} things that can't be (pipes, sockets, devices)" }, &[&src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &skipped]));
    }
    Ok(())
}

/// …counting what can't be copied (pipes, sockets, devices): a move must not remove those (#82);
/// and, for a move, writing down what was (`log`)
fn copy_counting(src: &Path, dst: &Path, job: &Job, missed: &mut Missed, mut log: Option<&mut Log>) -> Result<(), String> {
    WHY.set(0);
    job.check_stop()?;
    let m = std::fs::symlink_metadata(src).map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
    if m.file_type().is_symlink() {
        let target = std::fs::read_link(src).map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
        // (beside what is there first: a drive without links lost the old one and got nothing)
        let over = std::fs::symlink_metadata(dst).is_ok();
        let at = if over { part_name(dst) } else { dst.to_path_buf() };
        std::os::unix::fs::symlink(target, &at).map_err(|e| say_new(e, words!("Couldn't make “{}”: {}"), dst))?;
        if over {
            if let Err(e) = std::fs::rename(&at, dst) {
                let _ = std::fs::remove_file(&at);
                return Err(say(e, words!("Couldn't replace “{}”: {}"), dst));
            }
        }
        if let Some(l) = log {
            l.insert(src.to_path_buf(), Copied::of(&m));
        }
        job.items_done.fetch_add(1, Ordering::Relaxed);
    } else if m.is_dir() {
        let mut joined = false;
        // (joining folders: a link there to a folder somewhere else is replaced, not gone into)
        match std::fs::symlink_metadata(dst) {
            Ok(d) if d.file_type().is_symlink() => {
                std::fs::remove_file(dst).map_err(|e| say(e, words!("Couldn't replace “{}”: {}"), dst))?;
                std::fs::create_dir(dst).map_err(|e| say(e, words!("Couldn't make “{}”: {}"), dst))?;
            }
            // (joined with a folder there: its rights stay its own, for what was in it already (#87))
            Ok(d) if d.is_dir() => joined = true,
            _ => std::fs::create_dir(dst).map_err(|e| say_new(e, words!("Couldn't make “{}”: {}"), dst))?,
        }
        // (a thing in it that can't be read stops it: dropped quietly, a move then removed it (#82))
        let mut names = Names { ours: !joined, put: Default::default() };
        for e in std::fs::read_dir(src).map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))? {
            let e = e.map_err(|e| say(e, words!("Couldn't read “{}”: {}"), src))?;
            let to = names.place(dst, &e.file_name(), e.file_type().is_ok_and(|t| t.is_dir()));
            let there = missed.go_on && std::fs::symlink_metadata(&to).is_ok();
            if let Err(e) = copy_counting(&e.path(), &to, job, missed, log.as_deref_mut()) {
                // (one file nobody may read, or a link onto a stick that has none: the rest was
                // never copied)
                if !missed.go_on || job.stopped() || !its_own(&to) {
                    return Err(e);
                }
                // (a folder that couldn't be looked into: not left there empty, as if it were)
                if !there {
                    let _ = std::fs::remove_dir(&to);
                }
                missed.failed.push(e);
                job.items_done.fetch_add(1, Ordering::Relaxed);
            }
        }
        if let Some(l) = log {
            l.insert(src.to_path_buf(), Copied::of(&m));
        }
        if !joined {
            use std::os::unix::fs::PermissionsExt;
            // (its date too, once everything is in it: each folder moved to another drive was from today)
            if let (Ok(a), Ok(b)) = (std::fs::File::open(src), std::fs::File::open(dst)) {
                copy_marks(&a, &b);
                if let Ok(t) = m.modified() {
                    let _ = b.set_modified(t);
                }
            }
            let own = if src.starts_with(crate::inside::root()) { 0o700 } else { 0 };
            let _ = std::fs::set_permissions(dst, std::fs::Permissions::from_mode(m.permissions().mode() | own));
        }
    } else if m.is_file() {
        job.note(&src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let was = copy_file(src, dst, job)?;
        if let Some(l) = log {
            l.insert(src.to_path_buf(), was);
        }
        job.items_done.fetch_add(1, Ordering::Relaxed);
    } else {
        // (pipes, sockets and devices are not copied)
        missed.skipped += 1;
        job.items_done.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

/// something deleted for good, each file and folder in it counted as it goes (`done`, and the
/// files in `items_done`); paused or stopped between any two (what is gone by then is gone).
/// Folders are gone into by their own handle, never by name again, and no link is followed: a
/// folder swapped for a link to somewhere else meanwhile takes nothing there with it
fn remove_counting(p: &Path, job: &Job) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::fd::AsRawFd;
    nothing_connected(p)?;
    let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { return Err(trf("“{}” can't be deleted", &[&(p.display())])) };
    let dir = std::fs::File::open(if parent.as_os_str().is_empty() { Path::new(".") } else { parent }).map_err(|e| say(e, words!("Couldn't delete “{}”: {}"), p))?;
    let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| trf("“{}” can't be deleted", &[&(p.display())]))?;
    remove_at(dir.as_raw_fd(), &name, p, job)
}

fn remove_at(dir: libc::c_int, name: &std::ffi::CStr, path: &Path, job: &Job) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    job.check_stop()?;
    let err = |e: std::io::Error| say(e, words!("Couldn't delete “{}”: {}"), path);
    let fd = unsafe { libc::openat(dir, name.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            // (not a folder (a file, a link, whatever it points at): the name itself goes)
            Some(libc::ENOTDIR) | Some(libc::ELOOP) | Some(libc::EMLINK) => {
                job.note(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                if unsafe { libc::unlinkat(dir, name.as_ptr(), 0) } != 0 {
                    let e = std::io::Error::last_os_error();
                    if e.kind() != std::io::ErrorKind::NotFound {
                        return Err(err(e));
                    }
                }
                job.items_done.fetch_add(1, Ordering::Relaxed);
                job.done.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Some(libc::ENOENT) => Ok(()),
            _ => Err(err(e)),
        };
    }
    // (its names read first, then each taken away through the folder's handle)
    let (stream, names) = names_in(fd).map_err(err)?;
    let r = names.iter().try_for_each(|n| remove_at(fd, n, &path.join(std::ffi::OsStr::from_bytes(n.to_bytes())), job));
    unsafe { libc::closedir(stream) };
    r?;
    if unsafe { libc::unlinkat(dir, name.as_ptr(), libc::AT_REMOVEDIR) } != 0 {
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(err(e));
        }
    }
    job.done.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// a drive or a server connected inside a folder (sshfs, a bind mount): the folder isn't deleted with
/// it. It goes along to the trash with its folder, and emptying the trash emptied the server
fn nothing_connected(p: &Path) -> Result<(), String> {
    if !std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        return Ok(());
    }
    let at = real(p);
    match crate::places::mounted_dirs().into_iter().find(|m| m.starts_with(&at)) {
        Some(m) => {
            WHY.set(0);
            Err(trf("“{}” has a drive or a server connected in it (“{}”), whose files would go too: disconnect that first", &[&(p.display()), &(m.display())]))
        }
        None => Ok(()),
    }
}

/// the names in an open folder; the stream keeps the handle open until closedir
fn names_in(fd: libc::c_int) -> std::io::Result<(*mut libc::DIR, Vec<std::ffi::CString>)> {
    let stream = unsafe { libc::fdopendir(fd) };
    if stream.is_null() {
        let e = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(e);
    }
    let mut names: Vec<std::ffi::CString> = Vec::new();
    loop {
        let ent = unsafe { libc::readdir(stream) };
        if ent.is_null() {
            break;
        }
        let n = unsafe { std::ffi::CStr::from_ptr((*ent).d_name.as_ptr()) };
        if n.to_bytes() != b"." && n.to_bytes() != b".." {
            names.push(n.to_owned());
        }
    }
    Ok((stream, names))
}

/// what a move copied, taken from where it was: each thing only if it was copied and is still as
/// it was then, a folder only once it is empty. What was put there or written to meanwhile stays,
/// and is given back (#833). By each folder's own handle, as remove_counting does
fn remove_copied(p: &Path, log: &Log) -> Result<Vec<PathBuf>, String> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    fn one(dir: libc::c_int, name: &std::ffi::CStr, path: &Path, log: &Log, left: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let gone = |e: std::io::Error| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) };
        let mut m: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstatat(dir, name.as_ptr(), &mut m, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            return gone(std::io::Error::last_os_error());
        }
        let Some(was) = log.get(path).filter(|w| w.is(&m)) else {
            left.push(path.to_path_buf());
            return Ok(());
        };
        if !was.dir {
            return if unsafe { libc::unlinkat(dir, name.as_ptr(), 0) } != 0 { gone(std::io::Error::last_os_error()) } else { Ok(()) };
        }
        let fd = unsafe { libc::openat(dir, name.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
        if fd < 0 {
            return gone(std::io::Error::last_os_error());
        }
        let (stream, names) = names_in(fd)?;
        let had = left.len();
        let r = names.iter().try_for_each(|n| one(fd, n, &path.join(std::ffi::OsStr::from_bytes(n.to_bytes())), log, left));
        unsafe { libc::closedir(stream) };
        r?;
        if left.len() == had && unsafe { libc::unlinkat(dir, name.as_ptr(), libc::AT_REMOVEDIR) } != 0 {
            let e = std::io::Error::last_os_error();
            // (something came into it just now)
            if matches!(e.raw_os_error(), Some(libc::ENOTEMPTY) | Some(libc::EEXIST)) {
                left.push(path.to_path_buf());
                return Ok(());
            }
            return gone(e);
        }
        Ok(())
    }
    let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { return Err(trf("“{}” can't be removed", &[&(p.display())])) };
    let dir = std::fs::File::open(if parent.as_os_str().is_empty() { Path::new(".") } else { parent }).map_err(|e| say(e, words!("Couldn't remove “{}”: {}"), p))?;
    let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| trf("“{}” can't be removed", &[&(p.display())]))?;
    let mut left = Vec::new();
    one(dir.as_raw_fd(), &name, p, log, &mut left).map_err(|e| say(e, words!("Couldn't remove “{}”: {}"), p))?;
    Ok(left)
}

/// what is said of things a move left where they were: they changed, or came, while it went on
fn left_behind(name: &str, left: &[PathBuf]) -> String {
    let at = left[0].parent().map(util::tilde).unwrap_or_default();
    match left {
        [one] => trf("“{}” was moved, but “{}” in it changed or was added meanwhile, so that one was kept in {}", &[&name, &one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &at]),
        _ => trf("“{}” was moved, but {} things in it changed or were added meanwhile, so those were kept (the first is in {})", &[&name, &(left.len()), &at]),
    }
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => nothing_connected(p).map_err(std::io::Error::other).and_then(|_| std::fs::remove_dir_all(p)),
        Ok(_) => std::fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// a thing a move has copied to another drive, still where it was too
struct Late {
    src: PathBuf,
    target: PathBuf,
    name: String,
    log: Log,
    merge: bool,
}

/// the originals of what was copied taken away, once the copies are surely on their drive
fn take_away(late: &mut Vec<Late>, kept: &mut Vec<String>, moved: &mut Vec<(PathBuf, PathBuf)>, joined: &mut Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
    let Some(first) = late.first() else { return Ok(()) };
    if let Err(e) = on_drive(&first.target) {
        let e = say(e, words!("Couldn't write “{}”: {}"), &first.target);
        late.clear();
        return Err(e);
    }
    let mut failed = None;
    for Late { src, target, name, log, merge } in late.drain(..) {
        #[cfg(test)]
        meanwhile(&src);
        // (only what was copied goes: a file put in it or written to meanwhile was deleted with
        // the rest (#833))
        match remove_copied(&src, &log) {
            Ok(left) if !left.is_empty() => kept.push(if left[0] == src { trf("“{}” changed while it was moved, so it was copied and the original kept", &[&name]) } else { left_behind(&name, &left) }),
            // (moved by copying (another drive): Undo moves it back too, unless it was joined with
            // a folder there (#83))
            Ok(_) if !merge => moved.push((target, src)),
            // (no Undo, but stars and the collection go along (#771))
            Ok(_) => joined.push((src, target)),
            Err(e) => {
                failed.get_or_insert(e);
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// a folder joined with one on the same drive: what is in it goes there by its name alone, folders
/// that are in both the same way, a file over the one of its name. Whatever can't is left where it
/// was, with the error
fn join_over(src: &Path, dst: &Path, job: &Job) -> Result<(), String> {
    let couldnt = |e: std::io::Error| say(e, words!("Couldn't move “{}”: {}"), src);
    let mut names = Names { ours: false, put: Default::default() };
    for e in std::fs::read_dir(src).map_err(couldnt)?.collect::<Result<Vec<_>, _>>().map_err(couldnt)? {
        job.check_stop()?;
        let (from, kind) = (e.path(), e.file_type().map_err(couldnt)?);
        let to = names.place(dst, &e.file_name(), kind.is_dir());
        match std::fs::symlink_metadata(&to) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::rename::rename_new(&from, &to).map_err(couldnt)?,
            Err(e) => return Err(couldnt(e)),
            Ok(m) if m.is_dir() && kind.is_dir() => join_over(&from, &to, job)?,
            Ok(m) if !m.is_dir() && kind.is_file() && !same_thing(&from, &to) => std::fs::rename(&from, &to).map_err(couldnt)?,
            Ok(_) => return Err(couldnt(std::io::ErrorKind::AlreadyExists.into())),
        }
    }
    std::fs::remove_dir(src).map_err(couldnt)
}

/// Copies (or moves) things into a folder. A name the folder has already is handled as `policy`
/// says; copying something into the folder it is in always keeps both.
pub fn transfer(ctx: &egui::Context, sources: Vec<PathBuf>, dest: PathBuf, policy: Conflict, moving: bool) -> JobRef {
    transfer_each(ctx, sources, dest, policy, std::collections::HashMap::new(), moving)
}

/// …with an answer of its own for each thing in `each` (the conflict question, one by one);
/// the rest as `policy` says
pub fn transfer_each(ctx: &egui::Context, sources: Vec<PathBuf>, dest: PathBuf, policy: Conflict, each: std::collections::HashMap<PathBuf, Conflict>, moving: bool) -> JobRef {
    let n = sources.len();
    let what = if moving { tr("Moving") } else { tr("Copying") };
    let title = if n == 1 { trf("{} “{}”", &[&what, &sources[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()]) } else { trf("{} {} things", &[&what, &n]) };
    let route = Route { sources: sources.clone(), dest: dest.clone(), moving };
    let job = spawn(title, ctx, move |job| {
        // (a move within one drive is instant: only what must be copied is counted)
        let dest_dev = std::fs::metadata(&dest).map(|m| m.dev()).ok();
        let need: Vec<PathBuf> = sources.iter().filter(|s| !moving || std::fs::symlink_metadata(s).map(|m| m.dev()).ok() != dest_dev).cloned().collect();
        // (its bytes, and its files: each one copied counts, and each thing only given its new place)
        let (bytes, files, _) = measure(&need, &job.cancel);
        job.items.store(files + (sources.len() - need.len()) as u64, Ordering::Relaxed);
        job.total.store(bytes, Ordering::Relaxed);
        let mut moved = Vec::new();
        let mut joined = Vec::new();
        let mut made = Vec::new();
        let mut new_ones = Vec::new();
        // (what can't be copied, by name, said at the end: it was passed over without a word)
        let mut uncopied: Vec<String> = Vec::new();
        // (what a move left where it was: it changed while it was copied)
        let mut kept: Vec<String> = Vec::new();
        // (a copy goes on past what it can't read or write: what it said of each, and what to try again)
        let mut failed: Vec<String> = Vec::new();
        let mut again: Vec<PathBuf> = Vec::new();
        // (moved to another drive: copied, the originals not yet taken away)
        let mut late: Vec<Late> = Vec::new();
        let mut late_bytes = 0u64;
        let mut put: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        // (the one it is on: what it didn't get to starts there, when it fails or is stopped)
        let mut at = 0;
        let r = (|| -> Result<(), String> {
            for (k, src) in sources.iter().enumerate() {
                at = k;
                job.check_stop()?;
                let policy = each.get(src).copied().unwrap_or(policy);
                let Some(name_os) = src.file_name() else { continue };
                // (it went with its folder, picked too (a search, Starred): the rest stopped there)
                if moving && went_along(src, &sources) {
                    job.items_done.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let name = name_os.to_string_lossy().into_owned();
                // (the same folder reached another way (a link, a bind mount) is the same folder: a
                // Replace there deleted the very thing copied, or joined a folder with itself and
                // emptied every file in it)
                let same_folder = src.parent() == Some(dest.as_path()) || src.parent().is_some_and(|p| same_thing(p, &dest));
                if moving && same_folder {
                    continue;
                }
                let is_dir = std::fs::symlink_metadata(src).is_ok_and(|m| m.is_dir());
                if is_dir && (dest.starts_with(src) || real(&dest).starts_with(real(src))) {
                    return Err(trf("“{}” can't go into itself", &[&name]));
                }
                let mut target = dest.join(name_os);
                let exists = std::fs::symlink_metadata(&target).is_ok();
                // (two of the same name from different folders: the answer was about the one there
                // before. The second replaced the first one copied, and only one was left)
                // (…and "A" after "a" on a drive where they are one name)
                let low = target.to_string_lossy().to_lowercase();
                let policy = if put.contains(&target) || exists && put.iter().any(|p| p.to_string_lossy().to_lowercase() == low && one_entry(p, &target)) { Conflict::KeepBoth } else { policy };
                // (replacing a folder that holds what's going there: it went with it)
                if exists && policy == Conflict::Replace && !same_folder && real(src).starts_with(real(&target)) {
                    return Err(trf("“{}” there holds what you're putting there: not replaced", &[&name]));
                }
                let mut merge = false;
                // (replacing: made beside the old one, which goes only once the new one is whole (#81))
                let mut replace_at: Option<PathBuf> = None;
                if exists {
                    match if same_folder { Conflict::KeepBoth } else { policy } {
                        Conflict::Skip => continue,
                        Conflict::KeepBoth => target = util::unique_of(&dest, name_os, is_dir),
                        Conflict::Replace => {
                            // (a folder onto a folder: its things join the ones there)
                            // (a link to a folder isn't one: it was gone through, and what it points at emptied)
                            merge = is_dir && std::fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir());
                            if !merge {
                                replace_at = Some(target.clone());
                                target = part_name(&target);
                            }
                        }
                    }
                }
                job.note(&name);
                // (joined with a folder on the same drive: each thing in it only given its new place.
                // It was all copied first, and a drive with less room than that was "full")
                if moving && merge && std::fs::symlink_metadata(src).map(|m| m.dev()).ok() == std::fs::symlink_metadata(&target).map(|m| m.dev()).ok() {
                    let r = join_over(src, &target, job);
                    if r.is_ok() {
                        joined.push((src.clone(), target.clone()));
                        put.insert(target.clone());
                        made.push(target);
                        job.items_done.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    // (what couldn't go that way is still where it was: copied, as to another drive)
                    job.check_stop()?;
                }
                let went = if moving && !merge { crate::rename::rename_new(src, &target) } else { Err(std::io::Error::from_raw_os_error(libc::EXDEV)) };
                // (not allowed, on one drive: it was copied whole, then couldn't be removed, and stayed twice)
                if let Err(e) = &went {
                    let dev = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.dev()).ok();
                    if matches!(e.raw_os_error(), Some(libc::EACCES | libc::EPERM | libc::EROFS)) && dev(src) == dev(&dest) {
                        return Err(say(std::io::Error::from_raw_os_error(e.raw_os_error().unwrap_or(libc::EACCES)), words!("Couldn't move “{}”: {}"), src));
                    }
                }
                if let Err(e) = &went {
                    // (something came there just now: never onto it)
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        return Err(trf("There is a “{}” here already", &[&(target.file_name().unwrap_or_default().to_string_lossy())]));
                    }
                }
                if moving && went.is_err() {
                    nothing_connected(src)?;
                }
                if went.is_ok() {
                    if let Some(at) = &replace_at {
                        if let Err((e, _)) = swap_in(&target, at) {
                            // (what was moved goes back where it was; it can't: it's the only
                            // one there is, so it stays, and where is said (#769))
                            let free = std::fs::symlink_metadata(src).is_err();
                            return Err(if free && std::fs::rename(&target, src).is_ok() { e } else { trf("{}. “{}” itself is at “{}”", &[&e, &name, &(target.display())]) });
                        }
                        target = at.clone();
                    }
                    moved.push((target.clone(), src.clone()));
                    put.insert(target.clone());
                    made.push(target);
                    job.items_done.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                // (what replaces something there: whole, or the old one stays)
                let mut missed = Missed { go_on: !moving && replace_at.is_none(), ..Default::default() };
                let mut log = Log::new();
                // (wholly new there: what Undo may take back (#84))
                let fresh = replace_at.is_none() && !merge;
                TAKEN.set(None);
                if let Err(e) = copy_counting(src, &target, job, &mut missed, moving.then_some(&mut log)) {
                    let own = !moving && !job.stopped() && its_own(&target);
                    if anothers(&target) {
                        // (what's there now isn't ours: left alone, and not Undo's either)
                    } else if replace_at.is_some() {
                        let _ = remove_any(&target);
                    } else if moving && fresh {
                        // (a move stopped or failed part way through a thing: that thing is all
                        // still where it was, so the part of it copied over is taken away again.
                        // Nothing is in two places, half here and whole there)
                        let _ = remove_any(&target);
                    } else if fresh && std::fs::symlink_metadata(&target).is_ok() {
                        // (a folder stopped part way: what was made of it is listed, and Undo
                        // takes it back (#88))
                        if !own || std::fs::remove_dir(&target).is_err() {
                            made.push(target.clone());
                            new_ones.push(target);
                        }
                    }
                    if own {
                        failed.push(e);
                        again.push(src.clone());
                        continue;
                    }
                    return Err(e);
                }
                let skipped = missed.skipped;
                if !missed.failed.is_empty() {
                    failed.append(&mut missed.failed);
                    again.push(src.clone());
                }
                if let Some(at) = &replace_at {
                    // (nothing to put there: it can't be copied (#770))
                    if std::fs::symlink_metadata(&target).is_err() {
                        uncopied.push(name);
                        continue;
                    }
                    if let Err((e, back)) = swap_in(&target, at) {
                        // (a copy: what it was made of is still there)
                        if back {
                            let _ = remove_any(&target);
                            return Err(e);
                        }
                        return Err(trf("{}. The new one is at “{}”", &[&e, &(target.display())]));
                    }
                    target = at.clone();
                }
                // (a pipe, a socket or a device by itself: nothing was made (#770))
                if std::fs::symlink_metadata(&target).is_err() {
                    uncopied.push(name);
                    continue;
                }
                if skipped > 0 && !moving {
                    uncopied.push(if skipped == 1 { trf("one in “{}”", &[&name]) } else { trf("{} in “{}”", &[&skipped, &name]) });
                }
                if moving {
                    // (something in it that can't be copied: the original is kept whole (#82))
                    if skipped > 0 {
                        made.push(target);
                        return Err(trf(if skipped == 1 { "“{}” was copied, but {} thing in it (a pipe, a socket or a device) can't be, so the original was kept" } else { "“{}” was copied, but {} things in it (pipes, sockets, devices) can't be, so the original was kept" }, &[&name, &skipped]));
                    }
                    // (small files go once a good many of them are surely on the drive: one at a
                    // time each was thought written when it was only in memory, and a stick pulled
                    // out right after had neither)
                    late_bytes += log.values().map(|c| c.size).sum::<u64>();
                    late.push(Late { src: src.clone(), target: target.clone(), name, log, merge });
                    if late_bytes > 8 * BIG || late.len() >= 400 || late.last().is_some_and(|l| l.log.len() > 1) {
                        late_bytes = 0;
                        put.insert(target.clone());
                        made.push(target);
                        take_away(&mut late, &mut kept, &mut moved, &mut joined)?;
                        continue;
                    }
                } else if fresh {
                    new_ones.push(target.clone());
                }
                put.insert(target.clone());
                made.push(target);
            }
            at = sources.len();
            take_away(&mut late, &mut kept, &mut moved, &mut joined)?;
            if !failed.is_empty() {
                return Err(say_failed(&failed, !made.is_empty()));
            }
            if let Some(first) = kept.first().filter(|_| uncopied.is_empty()) {
                return Err(if kept.len() == 1 { first.clone() } else { trf("{}. {} more like it", &[&first, &(kept.len() - 1)]) });
            }
            if !uncopied.is_empty() {
                let more = uncopied.len().saturating_sub(4);
                uncopied.truncate(4);
                let n = uncopied.iter().map(|u| if u.ends_with('”') { u.clone() } else { format!("“{u}”") }).collect::<Vec<_>>().join(", ");
                let n = if more > 0 { trf("{} and {} more", &[&n, &more]) } else { n.to_string() };
                return Err(trf(if moving { "Pipes, sockets and devices can't be moved to another drive: {}. The rest was moved" } else { "Pipes, sockets and devices can't be copied: {}. The rest was copied" }, &[&n]));
            }
            Ok(())
        })();
        // (stopped, or failed further on: what was copied whole by then has moved all the same)
        let r = match take_away(&mut late, &mut kept, &mut moved, &mut joined) {
            Err(e) if r.is_ok() => Err(e),
            _ => r,
        };
        *job.joined.lock().unwrap() = joined;
        if moving {
            if !moved.is_empty() {
                *job.undo.lock().unwrap() = Some(Undo::Moved(moved));
            }
        } else if !new_ones.is_empty() {
            // (only what is wholly new is taken back: a replaced one's old one is in the trash, a
            // joined folder had things of its own (#84))
            *job.undo.lock().unwrap() = Some(Undo::made(new_ones));
        }
        *job.made.lock().unwrap() = made;
        again.extend_from_slice(&sources[at.min(sources.len())..]);
        *job.left.lock().unwrap() = again;
        r
    });
    *job.what.lock().unwrap() = Some(What::new(what, &route.sources, Some(&route.dest)));
    job.count_in(Unit::Bytes);
    *job.route.lock().unwrap() = Some(route);
    job
}

/// a copy of each beside it: "name (copy).ext", "name (copy 2).ext"…
pub fn duplicate(ctx: &egui::Context, paths: Vec<PathBuf>) -> JobRef {
    let n = paths.len();
    let title = if n == 1 { trf("Making a copy of “{}”", &[&paths[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()]) } else { trf("Making copies of {} things", &[&n]) };
    let what = What::new(tr("Copying"), &paths, paths.first().and_then(|p| p.parent()));
    let job = spawn(title, ctx, move |job| {
        let (bytes, files, _) = measure(&paths, &job.cancel);
        job.items.store(files, Ordering::Relaxed);
        job.total.store(bytes, Ordering::Relaxed);
        let mut made = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let r = (|| -> Result<(), String> {
            for src in &paths {
                job.check_stop()?;
                let (Some(dir), Some(name)) = (src.parent(), src.file_name()) else { continue };
                let target = copy_name(dir, &name.to_string_lossy(), util::is_folder(src));
                job.note(&name.to_string_lossy());
                TAKEN.set(None);
                if let Err(e) = copy_tree(src, &target, job) {
                    let own = !job.stopped() && its_own(&target);
                    // (stopped part way: what was made of it can be taken back (#88))
                    if !anothers(&target) && std::fs::symlink_metadata(&target).is_ok() && (!own || std::fs::remove_dir(&target).is_err()) {
                        made.push(target);
                    }
                    if own {
                        failed.push(e);
                        continue;
                    }
                    return Err(e);
                }
                if std::fs::symlink_metadata(&target).is_ok() {
                    made.push(target);
                } else {
                    return Err(trf("“{}” can't be copied (a pipe, a socket or a device)", &[&(name.to_string_lossy())]));
                }
            }
            if failed.is_empty() { Ok(()) } else { Err(say_failed(&failed, false)) }
        })();
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    });
    *job.what.lock().unwrap() = Some(what);
    job.count_in(Unit::Bytes);
    job
}

/// links to these, made in `dest` ("Link to name"); a relative link when it is beside its thing
/// the links made, and the error that stopped the rest: the ones made before it are still
/// listed, so they can be undone (#453)
pub fn make_links(sources: &[PathBuf], dest: &Path) -> (Vec<PathBuf>, Option<String>) {
    let mut made = Vec::new();
    for src in sources {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let target = if src.parent() == Some(dest) { PathBuf::from(&name) } else { src.clone() };
        let at = util::unique(dest, &if src.parent() == Some(dest) { trf("Link to {}", &[&name]) } else { name.clone() });
        if let Err(e) = std::os::unix::fs::symlink(&target, &at) {
            return (made, Some(say(e, words!("Couldn't make a link to “{}”: {}"), src)));
        }
        made.push(at);
    }
    (made, None)
}

/// a new thing from a template, copied as a job (a big template folder froze the window, and
/// couldn't be stopped (#452)); `made` holds it
pub fn from_template(ctx: &egui::Context, template: PathBuf, dest: PathBuf) -> JobRef {
    let name = template.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    spawn(trf("Making “{}”", &[&name]), ctx, move |job| {
        let at = util::unique_of(&dest, name.as_ref(), template.is_dir());
        let r = if template.is_dir() {
            job.total.store(total_size(std::slice::from_ref(&template), &job.cancel), Ordering::Relaxed);
            copy_tree(&template, &at, job)
        } else {
            std::fs::copy(&template, &at).map(|_| ()).map_err(|e| say(e, words!("Couldn't copy “{}”: {}"), &template))
        };
        if std::fs::symlink_metadata(&at).is_ok() {
            *job.made.lock().unwrap() = vec![at.clone()];
            *job.undo.lock().unwrap() = Some(Undo::made(vec![at]));
        }
        r
    })
}

/// the rights on these, and on everything inside the folders among them: `files` for files,
/// `dirs` for folders (read, write, open bits as chmod has them; a file's "run" bit kept as it was
/// unless `files` says)
/// rights and groups changed thing by thing (path, name, new mode, new group), with progress,
/// links never followed; the first that fails stops it, naming it and how many were done; then
/// `after` (#492)
pub fn change_each(ctx: &egui::Context, changes: Vec<(PathBuf, String, Option<u32>, Option<u32>)>, after: impl FnOnce() + Send + 'static) -> JobRef {
    spawn(tr("Changing the rights"), ctx, move |job| {
        use std::os::unix::fs::PermissionsExt;
        job.total.store(changes.len() as u64, Ordering::Relaxed);
        let mut done = 0usize;
        let mut r = Ok(());
        for (path, name, mode, gid) in &changes {
            if let Err(e) = job.check_stop() {
                r = Err(e);
                break;
            }
            let one = (|| -> Result<(), String> {
                // (a link put in its place meanwhile: not followed to what it points to)
                if std::fs::symlink_metadata(path).map_err(|e| e.to_string())?.file_type().is_symlink() {
                    return Err(tr("it is a link now").into());
                }
                if let Some(g) = gid {
                    std::os::unix::fs::lchown(path, None, Some(*g)).map_err(|e| trf("the group wasn't changed: {}", &[&e]))?;
                }
                if let Some(m) = mode {
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(*m)).map_err(|e| e.to_string())?;
                }
                Ok(())
            })();
            if let Err(why) = one {
                let before = if done == 0 { String::new() } else { trf(" ({} changed before it)", &[&done]) };
                r = Err(trf("Couldn't change “{}”: {}{}", &[&name, &why, &before]));
                break;
            }
            done += 1;
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        after();
        r
    })
}

pub fn set_rights(ctx: &egui::Context, paths: Vec<PathBuf>, files: u32, dirs: u32, keep_run: bool) -> JobRef {
    spawn(tr("Changing the rights"), ctx, move |job| {
        use std::os::unix::fs::PermissionsExt;
        // (never through a link: one checked, then swapped in for a folder while the walk went on, had
        // the change land where it pointed (as the administrator: /etc). Each folder held open and
        // gone into through its handle, each change made with no link followed)
        fn walk(p: &Path, files: u32, dirs: u32, keep_run: bool, job: &Job, errors: &mut u32) -> Result<(), String> {
            use std::os::fd::{FromRawFd, OwnedFd};
            use std::os::unix::ffi::OsStrExt;
            job.check_stop()?;
            // (one that couldn't be looked at, read or gone into is counted, not passed over: the
            // job said done with a whole folder left as it was (#494))
            let Ok(m) = std::fs::symlink_metadata(p) else {
                *errors += 1;
                return Ok(());
            };
            if m.file_type().is_symlink() {
                return Ok(());
            }
            let old = m.permissions().mode();
            let new = if m.is_dir() { dirs } else if keep_run { (files & !0o111) | (old & 0o111) } else { files };
            let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return Ok(()) };
            let chmod = |errors: &mut u32| {
                if unsafe { libc::fchmodat(libc::AT_FDCWD, c.as_ptr(), ((old & !0o777) | (new & 0o777)) as libc::mode_t, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
                    *errors += 1;
                }
            };
            if !m.is_dir() {
                chmod(errors);
                job.done.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
            // (a folder's new rights put on before going in when they let you in, after its
            // contents when they shut you out: first, they locked the walk out of it (#494))
            let lets_in = new & 0o500 == 0o500 || unsafe { libc::geteuid() } == 0;
            if lets_in {
                chmod(errors);
            }
            let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
            if fd < 0 {
                *errors += 1;
            } else {
                // (closed on every way out, a stop too: they piled up (#493))
                let fd = unsafe { OwnedFd::from_raw_fd(fd) };
                use std::os::fd::AsRawFd;
                let mut st: libc::stat = unsafe { std::mem::zeroed() };
                // (the very folder looked at, not one put there since)
                // (as u64: these are other widths on the BSDs, OpenBSD's st_dev is an i32, and it didn't compile there)
                #[allow(clippy::unnecessary_cast)]
                let same = unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } == 0 && st.st_ino as u64 == m.ino() && st.st_dev as u64 == m.dev();
                if same {
                    // (the BSDs have no /proc/self/fd: the path, just checked to be that folder)
                    let held = if cfg!(target_os = "linux") { PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd())) } else { p.to_path_buf() };
                    match std::fs::read_dir(&held) {
                        Ok(rd) => {
                            for e in rd {
                                match e {
                                    Ok(e) => walk(&held.join(e.file_name()), files, dirs, keep_run, job, errors)?,
                                    Err(_) => *errors += 1,
                                }
                            }
                        }
                        Err(_) => *errors += 1,
                    }
                }
            }
            if !lets_in {
                chmod(errors);
            }
            job.done.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        let mut errors = 0;
        for p in &paths {
            walk(p, files, dirs, keep_run, job, &mut errors)?;
        }
        if errors > 0 {
            return Err(trf("{} of them couldn't be changed or read (not yours, or not open to you)", &[&errors]));
        }
        Ok(())
    })
}

/// a free name for a copy in `dir`
pub fn copy_name(dir: &Path, name: &str, folder: bool) -> PathBuf {
    let (stem, ext) = if folder { (name, "") } else { util::split_ext(name) };
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    for n in 1..10_000 {
        let tail = if n == 1 { format!(" ({}){dot}", tr("copy")) } else { format!(" ({}){dot}", trf("copy {}", &[&n])) };
        let cand = format!("{}{tail}", util::cut(stem, 255usize.saturating_sub(tail.len())));
        let p = dir.join(cand);
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    util::unique(dir, name)
}

/// deleted for good
/// which thing a path was (the drive, the file on it, and whether a folder): something else put
/// at the path since is not the one that was asked about
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Same {
    dev: u64,
    ino: u64,
    dir: bool,
}

impl Same {
    pub fn of(p: &Path) -> Option<Same> {
        std::fs::symlink_metadata(p).ok().map(|m| Same { dev: m.dev(), ino: m.ino(), dir: m.is_dir() })
    }
}

/// deleted for good; each only if it is still the thing that was asked about. Another app may
/// have put something else there (even a full folder) while the question was open (#225)
pub fn delete(ctx: &egui::Context, paths: Vec<(PathBuf, Option<Same>)>) -> JobRef {
    let n = paths.len();
    let all: Vec<PathBuf> = paths.iter().map(|(p, _)| p.clone()).collect();
    let what = What::new(tr("Deleting"), &all, None);
    let job = spawn(if n == 1 { tr("Deleting").to_string() } else { trf("Deleting {} things", &[&n]) }, ctx, move |job| {
        // (every file and folder in them counts: a big folder's bar moves, and Pause and Stop
        // are heard inside it)
        let (_, files, folders) = measure(&all, &job.cancel);
        job.items.store(files, Ordering::Relaxed);
        job.total.store(files + folders, Ordering::Relaxed);
        let mut kept = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        for (p, was) in &paths {
            job.check_stop()?;
            let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            job.note(&name);
            let now = Same::of(p);
            // (gone already: nothing of it to delete, and what comes there this instant is not
            // what was asked about)
            if now.is_none() { continue; }
            if now != *was {
                kept.push(name);
                continue;
            }
            // (one that can't be deleted: the others all the same, and it's said at the end)
            if let Err(e) = remove_counting(p, job) {
                if job.stopped() {
                    return Err(e);
                }
                failed.push(e);
                continue;
            }
            job.gone.lock().unwrap().push(p.clone());
        }
        if !failed.is_empty() {
            return Err(say_failed(&failed, false));
        }
        match kept.as_slice() {
            [] => Ok(()),
            [one] => Err(trf("“{}” was replaced by something else after you were asked: it wasn't deleted", &[&one])),
            many => Err(trf("{} things were replaced by something else after you were asked: they weren't deleted", &[&(many.len())])),
        }
    });
    *job.what.lock().unwrap() = Some(what);
    job.count_in(Unit::Items);
    job
}

/// a new name for something, in the folder it is in; never onto a name that is taken
pub fn rename(from: &Path, new_name: &str) -> Result<PathBuf, String> {
    // (Enter with nothing typed: letters that can't be read, or a space at an end, were lost)
    if from.file_name().is_some_and(|n| n.to_string_lossy() == new_name) {
        return Ok(from.to_path_buf());
    }
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err(tr("A name can't be empty").into());
    }
    if new_name.contains('/') || new_name == "." || new_name == ".." {
        return Err(tr("A name can't have a / in it").into());
    }
    let to = from.parent().ok_or(tr("No folder"))?.join(new_name);
    if to == from {
        return Ok(to);
    }
    if only_capitals(from, &to) {
        // (through a passing name: straight from one to the other, some drives do nothing)
        let mid = part_name(from);
        std::fs::rename(from, &mid).map_err(|e| say(e, words!("Couldn't rename “{}”: {}"), from))?;
        return match std::fs::rename(&mid, &to) {
            Ok(()) => Ok(to),
            Err(e) => {
                let _ = std::fs::rename(&mid, from);
                Err(say(e, words!("Couldn't rename “{}”: {}"), from))
            }
        };
    }
    if std::fs::symlink_metadata(&to).is_ok() {
        return Err(trf("There is a “{}” here already", &[&new_name]));
    }
    crate::rename::rename_new(from, &to).map_err(|e| say(e, words!("Couldn't rename “{}”: {}"), from))?;
    Ok(to)
}

pub fn new_folder(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = util::unique_folder(dir, name);
    std::fs::create_dir(&p).map_err(|e| say(e, words!("Couldn't make “{}”: {}"), &p))?;
    Ok(p)
}

pub fn new_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = util::unique(dir, name);
    std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| say(e, words!("Couldn't make “{}”: {}"), &p))?;
    Ok(p)
}

// ---- the trash (the freedesktop one every file manager shares) ---------------------------------

fn uid() -> u32 {
    unsafe { libc::getuid() }
}

fn home_trash() -> PathBuf {
    // (unit tests never reach your own trash; the screenshots run on a scratch home)
    if cfg!(test) && std::env::var_os("STRATA_SHOTS").is_none() {
        return std::env::temp_dir().join(format!("strata-test-trash-{}", std::process::id()));
    }
    util::data_dir().join("Trash")
}

/// the top of the drive a path is on (its mount point)
fn top_of(path: &Path) -> PathBuf {
    let dev = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.dev()).ok();
    let mut at = path.parent().unwrap_or(Path::new("/")).to_path_buf();
    let d = dev(&at);
    while let Some(up) = at.parent() {
        if dev(up) != d {
            break;
        }
        at = up.to_path_buf();
    }
    at
}

/// the trash folder for something: your own when it is on the same drive, else the drive's
/// (.Trash/<uid> when the drive has a shared one, else .Trash-<uid>), with the top of that drive
/// (`path` with the folder it is in as it really is: in a linked folder the link's own drive was
/// asked, and nothing in it could be put in the trash)
fn settled(path: &Path) -> PathBuf {
    match (path.parent().map(std::fs::canonicalize), path.file_name()) {
        (Some(Ok(p)), Some(n)) => p.join(n),
        _ => path.to_path_buf(),
    }
}

/// whether what is there can go to a trash at all (some drives and shares have none)
pub fn has_trash(path: &Path) -> bool {
    trash_for(&settled(path)).is_ok()
}

fn trash_for(path: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let home = home_trash();
    std::fs::create_dir_all(home.join("files")).and_then(|_| std::fs::create_dir_all(home.join("info"))).map_err(|e| trf("The trash can't be used: {}", &[&e]))?;
    let dev = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.dev()).ok();
    if dev(path.parent().unwrap_or(Path::new("/"))) == dev(&home) {
        return Ok((home, None));
    }
    let top = top_of(path);
    let shared = top.join(".Trash");
    let dir = if std::fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.mode() & 0o1000 != 0) { shared.join(uid().to_string()) } else { top.join(format!(".Trash-{}", uid())) };
    // (one there already: only if it's yours. Another user can make .Trash-<your uid> on a drive you
    // share first, and what you put in the trash then went into a folder they own)
    if std::fs::symlink_metadata(&dir).is_ok() && !trash_mine(&dir) {
        return Err(tr("This drive's trash isn't yours: use Delete instead").into());
    }
    use std::os::unix::fs::DirBuilderExt;
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true).mode(0o700);
    b.create(dir.join("files")).and_then(|_| b.create(dir.join("info"))).map_err(|_| tr("This drive has no trash").to_string())?;
    if !trash_mine(&dir) {
        return Err(tr("This drive's trash isn't yours: use Delete instead").into());
    }
    keep_top(&top);
    Ok((dir, Some(top)))
}

/// on a drive that keeps no rights (NTFS, exFAT, FAT): every folder there shows as writable by all,
/// whoever made it, and can't be made otherwise (its trash was refused as not yours)
fn rightless(at: &Path) -> bool {
    crate::places::kind_of(at).is_some_and(|k| ["fuseblk", "ntfs", "ntfs3", "exfat", "vfat", "msdos", "msdosfs", "ntfs-3g", "fuse.exfat", "fusefs.ntfs"].contains(&k.as_str()))
}

/// a trash folder that is really yours: it and its files and info folders real folders (not links
/// to somewhere else), owned by you, nobody else let write in them. A drive (a stick, a share) can
/// bring a ".Trash-1000" whose "files" is a link to your home: emptying the trash deleted what it
/// pointed to
fn trash_mine(dir: &Path) -> bool {
    let me = uid();
    [dir.to_path_buf(), dir.join("files"), dir.join("info")].iter().all(|d| {
        std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.uid() == me && (m.mode() & 0o022 == 0 || rightless(d)))
    }) && match dir.parent() {
        // (.Trash/<uid>: the shared .Trash itself a real folder with the sticky bit)
        Some(p) if p.file_name().is_some_and(|n| n == ".Trash") => std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.mode() & 0o1000 != 0),
        _ => true,
    }
}

/// the name it has in the trash: its own, or (a long one, where ".trashinfo" and a number put
/// after it would pass the 255 bytes a name can have) cut short with a tag from the whole name.
/// The record keeps the whole path, so it comes back by its own name (#231)
fn trash_name(name: &std::ffi::OsStr) -> std::ffi::OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let b = name.as_bytes();
    const ROOM: usize = 255 - ".trashinfo".len() - " (9999)".len();
    if b.len() <= ROOM {
        return name.to_os_string();
    }
    let tag = format!("~{:08x}", util::fnv(&String::from_utf8_lossy(b)) as u32);
    let mut cut = ROOM - tag.len();
    // (not in the middle of a letter, when it is UTF-8)
    if let Ok(t) = std::str::from_utf8(b) {
        while !t.is_char_boundary(cut) {
            cut -= 1;
        }
    }
    let mut out = b[..cut].to_vec();
    out.extend_from_slice(tag.as_bytes());
    std::ffi::OsString::from_vec(out)
}

pub fn trash_one(path: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    use std::os::unix::ffi::OsStrExt;
    let name = trash_name(path.file_name().ok_or(tr("No name"))?);
    let at = settled(path);
    let (dir, top) = trash_for(&at)?;
    let said = match &top {
        Some(t) => at.strip_prefix(t).map(|r| r.to_path_buf()).unwrap_or_else(|_| at.clone()),
        None => path.to_path_buf(),
    };
    // (the name's own bytes, in the record and in the trash: one that isn't UTF-8 comes back as
    // it was (#99))
    let record = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", util::pct_encode_bytes(said.as_os_str().as_bytes()), util::iso_time(util::now()));
    for n in 0..10_000 {
        let cand = if n == 0 { name.clone() } else { util::numbered(&name, n) };
        let mut info_name = cand.clone();
        info_name.push(".trashinfo");
        let info = dir.join("info").join(info_name);
        // (the record made first, and only if no other has that name: it holds the place)
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(mut f) => {
                let file = dir.join("files").join(&cand);
                if std::fs::symlink_metadata(&file).is_ok() {
                    let _ = std::fs::remove_file(&info);
                    continue;
                }
                let r = f.write_all(record.as_bytes()).and_then(|_| std::fs::rename(path, &file));
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&info);
                    return Err(say(e, words!("Couldn't move “{}” to the trash: {}"), path));
                }
                return Ok((file, info, path.to_path_buf()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(say(e, words!("Couldn't move “{}” to the trash: {}"), path)),
        }
    }
    Err(tr("The trash is full of that name").into())
}

pub fn trash(ctx: &egui::Context, paths: Vec<PathBuf>) -> JobRef {
    let n = paths.len();
    spawn(if n == 1 { tr("Moving to the trash").to_string() } else { trf("Moving {} things to the trash", &[&n]) }, ctx, move |job| {
        job.total.store(n as u64, Ordering::Relaxed);
        let mut did = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        for p in &paths {
            // (Pause holds it here, as it does a copy (#230))
            if job.check_stop().is_err() {
                break;
            }
            if !went_along(p, &paths) {
                match trash_one(p) {
                    Ok(x) => did.push(x),
                    // (one that can't go there: the others do)
                    Err(e) => failed.push(e),
                }
            }
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        let r = if failed.is_empty() { Ok(()) } else { Err(say_failed(&failed, false)) };
        if !did.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::Trashed(did.into_iter().map(Binned::of).collect()));
        }
        r
    })
}

/// Find copies' ticked ones to the trash, each group looked at again first: a ticked file that
/// changed since the search (or that no copy left matches any more) is kept, and said (#90)
pub fn trash_copies(ctx: &egui::Context, groups: Vec<(Vec<PathBuf>, std::collections::HashSet<PathBuf>)>) -> JobRef {
    let n: usize = groups.iter().map(|g| g.1.len()).sum();
    spawn(if n == 1 { tr("Moving a copy to the trash").to_string() } else { trf("Moving {} copies to the trash", &[&n]) }, ctx, move |job| {
        job.total.store(n as u64, Ordering::Relaxed);
        let mut did = Vec::new();
        let mut kept = 0;
        let mut failed: Vec<String> = Vec::new();
        'all: for (files, ticked) in &groups {
            job.note(tr("Checking they are still the same"));
            // (Stop and Pause are heard inside a big file; a group stopped in the middle is left
            // as it is (#852))
            let Ok((ok, changed)) = crate::tidy::still_copies(files, ticked, &|| job.check_stop()) else { break };
            kept += changed.len();
            job.done.fetch_add(changed.len() as u64, Ordering::Relaxed);
            for p in ok {
                if job.check_stop().is_err() {
                    break 'all;
                }
                match trash_one(&p) {
                    Ok(x) => did.push(x),
                    Err(e) => failed.push(e),
                }
                job.done.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut r = if failed.is_empty() { Ok(()) } else { Err(say_failed(&failed, false)) };
        if !did.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::Trashed(did.into_iter().map(Binned::of).collect()));
        }
        if r.is_ok() && kept > 0 {
            r = Err(trf("{} of them changed since they were compared (or can't be read now), so they were kept", &[&kept]));
        }
        r
    })
}

/// where the tops with a trash that aren't mounts of their own are kept (a btrfs subvolume inside
/// your home): nothing else lists them, and what was trashed there was never shown again
fn tops_file() -> PathBuf {
    util::data_dir().join("strata/trash-tops")
}

fn kept_tops() -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    std::fs::read(tops_file()).unwrap_or_default().split(|b| *b == 0).filter(|b| !b.is_empty()).map(|b| PathBuf::from(std::ffi::OsStr::from_bytes(b))).collect()
}

fn keep_top(top: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let mut all = kept_tops();
    if crate::places::mount_points().iter().any(|m| m == top) || all.iter().any(|t| t == top) {
        return;
    }
    all.retain(|t| t.is_dir());
    all.push(top.to_path_buf());
    let f = tops_file();
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, all.iter().map(|t| t.as_os_str().as_bytes()).collect::<Vec<_>>().join(&0));
}

/// every trash folder there is: yours, and the ones on the other drives
fn trash_dirs() -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut v = vec![(home_trash(), None)];
    let mut tops = crate::places::mount_points();
    for t in kept_tops() {
        if !tops.contains(&t) {
            tops.push(t);
        }
    }
    for top in tops {
        for d in [top.join(format!(".Trash-{}", uid())), top.join(".Trash").join(uid().to_string())] {
            if trash_mine(&d) {
                v.push((d, Some(top.clone())));
            }
        }
    }
    v
}

/// "2026-12-11T14:02:33" as seconds
fn parse_iso(s: &str) -> i64 {
    let n: Vec<i32> = s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    if n.len() < 6 {
        return 0;
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = n[0] - 1900;
    tm.tm_mon = n[1] - 1;
    tm.tm_mday = n[2];
    tm.tm_hour = n[3];
    tm.tm_min = n[4];
    tm.tm_sec = n[5];
    tm.tm_isdst = -1;
    unsafe { libc::mktime(&mut tm) as i64 }
}

pub fn trash_list() -> Vec<Entry> {
    trash_list_counted().0
}

/// …and how many things in the trash couldn't be read (a trash folder, a record, a file): an
/// Empty Trash that left those says so, not "done" (#232)
pub fn trash_list_counted() -> (Vec<Entry>, u64) {
    let mut out = Vec::new();
    let mut unread = 0u64;
    for (dir, top) in trash_dirs() {
        let rd = match std::fs::read_dir(dir.join("info")) {
            Ok(rd) => rd,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    unread += 1;
                }
                continue;
            }
        };
        let mut paths = Vec::new();
        for e in rd {
            match e {
                Ok(e) => paths.push(e.path()),
                Err(_) => unread += 1,
            }
        }
        for info in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "trashinfo")) {
            let Some(stem) = info.file_stem() else { continue };
            // (a record named "..trashinfo" is the files folder itself: deleting "it" emptied that)
            if stem == "." || stem == ".." || stem.is_empty() {
                continue;
            }
            let file = dir.join("files").join(stem);
            let Some(mut e) = crate::dir::entry_of(&file) else {
                if std::fs::symlink_metadata(&file).is_ok() {
                    unread += 1;
                }
                continue;
            };
            let text = std::fs::read_to_string(&info).unwrap_or_default();
            let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
            let said = PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(util::pct_decode_bytes(&field("Path=").unwrap_or_default())));
            let origin = match &top {
                // (a drive's trash puts things back on that drive only: its record could say any
                // place ("/home/you/.bashrc", "../../somewhere"), and restoring wrote there)
                Some(t) => {
                    let inside = !said.is_absolute() && said.components().all(|c| matches!(c, std::path::Component::Normal(_)));
                    if inside { t.join(&said) } else { t.join(said.file_name().unwrap_or(stem)) }
                }
                None => said,
            };
            if let Some(n) = origin.file_name() {
                e.name = n.to_string_lossy().into_owned();
                e.hidden = false;
            }
            e.mtime = field("DeletionDate=").map(|d| parse_iso(&d)).unwrap_or(e.mtime);
            e.origin = Some(origin);
            e.info = Some(info);
            out.push(e);
        }
    }
    (out, unread)
}

/// out of the trash, back where it was (under another name if that one is taken by now)
pub fn restore_one(file: &Path, info: &Path, origin: &Path, job: &Job) -> Result<PathBuf, String> {
    let parent = origin.parent().ok_or(tr("No folder"))?;
    std::fs::create_dir_all(parent).map_err(|e| say(e, words!("Couldn't make “{}”: {}"), parent))?;
    // (its name as its bytes are (#99))
    let target = util::unique_of(parent, origin.file_name().ok_or(tr("No name"))?, util::is_folder(file));
    if let Err(e) = std::fs::rename(file, &target) {
        // (from another drive: KDE and others copy what they trash there into your own trash)
        if e.raw_os_error() != Some(libc::EXDEV) {
            return Err(say(e, words!("Couldn't restore “{}”: {}"), origin));
        }
        // (what changed in the trash meanwhile stays there, with its record)
        if !move_by_copy(file, &target, job)?.is_empty() {
            return Ok(target);
        }
    }
    let _ = std::fs::remove_file(info);
    Ok(target)
}

pub fn restore(ctx: &egui::Context, items: Vec<Binned>) -> JobRef {
    spawn(tr("Restoring"), ctx, move |job| {
        job.total.store(items.len() as u64, Ordering::Relaxed);
        let mut made = Vec::new();
        let mut others = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        let r = (|| -> Result<(), String> {
            for b in &items {
                job.check_stop()?;
                // (the trash was emptied and another file has that name in it now: not the one
                // to put back (#835))
                if b.still() == Some(false) {
                    others.push(b.origin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                } else {
                    match restore_one(&b.file, &b.info, &b.origin, job) {
                        Ok(p) => made.push(p),
                        // (one that can't go back (its drive isn't there): the others do)
                        Err(e) if !job.stopped() => failed.push(e),
                        Err(e) => return Err(e),
                    }
                }
                job.done.fetch_add(1, Ordering::Relaxed);
            }
            if !failed.is_empty() {
                return Err(say_failed(&failed, false));
            }
            match others.len() {
                0 => Ok(()),
                1 => Err(trf("“{}” isn't in the trash any more (another thing has its name there now), so nothing was put back for it", &[&(others[0])])),
                n => Err(trf("{} things aren't in the trash any more (others have their names there now), so nothing was put back for them", &[&n])),
            }
        })();
        // (put back: taken back by the trash again; kept once at the end, also when it stopped
        // part way, not copied whole after each one (#236))
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    })
}

/// the folders in a thing of yours made ones you may take things out of (no link followed)
fn open_up(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    if !m.is_dir() {
        return;
    }
    if m.permissions().mode() & 0o700 != 0o700 {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(m.permissions().mode() | 0o700));
    }
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
        open_up(&e.path());
    }
}

/// things in the trash deleted for good: only the ones asked about, and each only while it is
/// still the same thing (something put in the trash meanwhile, by another window, under the same
/// name, is left) (#226)
/// `unread`: things in the trash that couldn't be read, so are left there (said at the end (#232))
pub fn purge(ctx: &egui::Context, items: Vec<(PathBuf, PathBuf, Option<Same>)>, unread: u64) -> JobRef {
    let all: Vec<PathBuf> = items.iter().map(|(f, _, _)| f.clone()).collect();
    let mut what = What::new(tr("Deleting"), &all, None);
    what.from = None;
    what.verb = tr("Deleting from the trash:").into();
    let job = spawn(tr("Deleting from the trash"), ctx, move |job| {
        let (_, files, folders) = measure(&all, &job.cancel);
        job.items.store(files, Ordering::Relaxed);
        job.total.store(files + folders, Ordering::Relaxed);
        let mut kept = 0;
        let mut failed: Vec<String> = Vec::new();
        // (where each had been, read before its record goes: what was set on it there goes too (#972))
        let had_been: std::collections::HashMap<PathBuf, PathBuf> = trash_list().into_iter().filter_map(|e| Some((e.info?, e.origin?))).collect();
        for (file, info, was) in &items {
            job.check_stop()?;
            let now = Same::of(file);
            // (gone already: only its note is left to take away)
            if now.is_none() {
                let _ = std::fs::remove_file(info);
                continue;
            }
            if now != *was {
                kept += 1;
                continue;
            }
            let mut r = remove_counting(file, job);
            // (a folder of yours nothing may be taken out of, as Go's downloads are: it could never
            // leave the trash, and nothing after it did)
            if r.is_err() && !job.stopped() && WHY.get() == libc::EACCES {
                open_up(file);
                r = remove_counting(file, job);
            }
            if let Err(e) = r {
                if job.stopped() {
                    return Err(e);
                }
                failed.push(e);
                continue;
            }
            let _ = std::fs::remove_file(info);
            if let Some(o) = had_been.get(info) {
                job.gone.lock().unwrap().push(o.clone());
            }
        }
        if !failed.is_empty() {
            return Err(say_failed(&failed, false));
        }
        if kept > 0 {
            return Err(if kept == 1 { tr("1 thing put in the trash after you were asked was kept").to_string() } else { trf("{} things put in the trash after you were asked were kept", &[&kept]) });
        }
        if unread > 0 {
            return Err(if unread == 1 { tr("1 thing in the trash couldn't be read, so it is still there").to_string() } else { trf("{} things in the trash couldn't be read, so they are still there", &[&unread]) });
        }
        Ok(())
    });
    *job.what.lock().unwrap() = Some(what);
    job.count_in(Unit::Items);
    job
}

/// moved to another drive: copied whole beside where it goes, put there under its name, and only
/// then what was copied removed from where it was; what is left of that (it changed meanwhile) is
/// given back. Stopped or failed, nothing is there under its name, so it can be tried again (#837)
fn move_by_copy(from: &Path, to: &Path, job: &Job) -> Result<Vec<PathBuf>, String> {
    let part = part_name(to);
    let (mut missed, mut log) = (Missed::default(), Log::new());
    let r = copy_counting(from, &part, job, &mut missed, Some(&mut log)).and_then(|_| {
        let skipped = missed.skipped;
        if skipped > 0 {
            return Err(trf(if skipped == 1 { "“{}” has {} thing that can't go to another drive (a pipe, a socket or a device): not moved back" } else { "“{}” has {} things that can't go to another drive (pipes, sockets, devices): not moved back" }, &[&from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &skipped]));
        }
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(trf("“{}” is there again: not moved back", &[&to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()]));
        }
        on_drive(&part).and_then(|_| crate::rename::rename_new(&part, to)).map_err(|e| say(e, words!("Couldn't put “{}” back: {}"), to))
    });
    if let Err(e) = r {
        let _ = remove_any(&part);
        return Err(e);
    }
    #[cfg(test)]
    meanwhile(from);
    remove_copied(from, &log)
}

/// the last thing done, taken back
pub fn undo(ctx: &egui::Context, what: Undo) -> JobRef {
    match what {
        Undo::Moved(pairs) => spawn(tr("Undoing"), ctx, move |job| {
            let mut made = Vec::new();
            let mut back = Vec::new();
            let mut kept: Vec<String> = Vec::new();
            // (one that can't go back doesn't keep the others from it: this Undo is used up, and
            // they'd have stayed where they are with nothing to take them back)
            let mut failed: Vec<String> = Vec::new();
            let r = (|| {
                for (now, was) in pairs.iter().rev() {
                    // (Stop stops it between things (#86))
                    job.check_stop()?;
                    if std::fs::symlink_metadata(was).is_ok() {
                        failed.push(trf("“{}” is there again: not moved back", &[&was.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()]));
                        continue;
                    }
                    if crate::rename::rename_new(now, was).is_err() {
                        let left = match move_by_copy(now, was, job) {
                            Ok(l) => l,
                            Err(e) if job.stopped() => return Err(e),
                            Err(e) => {
                                failed.push(e);
                                continue;
                            }
                        };
                        if !left.is_empty() {
                            made.push(was.clone());
                            let name = was.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            kept.push(if left[0] == *now { trf("“{}” changed while it was moved back, so it was copied and the other one kept", &[&name]) } else { left_behind(&name, &left) });
                            continue;
                        }
                    }
                    made.push(was.clone());
                    back.push((was.clone(), now.clone()));
                }
                if !failed.is_empty() {
                    return Err(say_failed(&failed, false));
                }
                kept.first().map_or(Ok(()), |k| Err(k.clone()))
            })();
            // (what was done again: moved back the other way)
            if !back.is_empty() {
                back.reverse();
                *job.undo.lock().unwrap() = Some(Undo::Moved(back));
            }
            *job.made.lock().unwrap() = made;
            r
        }),
        Undo::Trashed(items) => restore(ctx, items),
        Undo::Made(items) => spawn(tr("Undoing"), ctx, move |job| {
            let mut did = Vec::new();
            let mut left = Vec::new();
            let mut unsure = Vec::new();
            let mut failed: Vec<String> = Vec::new();
            for (p, was) in &items {
                if job.check_stop().is_err() {
                    break;
                }
                let Some(now) = Print::of(p) else { continue };
                // (changed since it was made: not ours to throw away; a folder too big to look
                // through, or not all readable, may have new things in it: left too (#836))
                let name = || p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match was.as_ref().map_or(Some(false), |w| w.unchanged(&now)) {
                    Some(true) => {}
                    Some(false) => {
                        left.push(name());
                        continue;
                    }
                    None => {
                        unsure.push(name());
                        continue;
                    }
                }
                match trash_one(p) {
                    Ok(x) => did.push(x),
                    Err(e) => failed.push(e),
                }
            }
            let mut r = if failed.is_empty() { Ok(()) } else { Err(say_failed(&failed, false)) };
            if !did.is_empty() {
                *job.undo.lock().unwrap() = Some(Undo::Trashed(did.into_iter().map(Binned::of).collect()));
            }
            if r.is_ok() && !left.is_empty() {
                r = Err(if left.len() == 1 { trf("“{}” changed since it was made, so it was left where it is", &[&(left[0])]) } else { trf("{} things changed since they were made, so they were left where they are", &[&(left.len())]) });
            }
            if let (Ok(()), Some(first)) = (&r, unsure.first()) {
                let more = if unsure.len() > 1 { trf(" (and {} more)", &[&(unsure.len() - 1)]) } else { String::new() };
                r = Err(trf("“{}”{} is too big, or not all of it can be read, to tell whether anything was added since, so it was left where it is. Delete it yourself if you don't want it", &[&first, &more]));
            }
            r
        }),
        Undo::Replaced(items) => spawn(tr("Undoing"), ctx, move |job| {
            let mut back = Vec::new();
            let mut made = Vec::new();
            let mut beside = Vec::new();
            let mut failed: Vec<String> = Vec::new();
            let r = (|| {
                for Changed { now, was, made: print, old } in &items {
                    job.check_stop()?;
                    let name = now.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    // (another file may have that name in the trash by now (#835))
                    if old.still() != Some(true) {
                        failed.push(trf("The old “{}” isn't in the trash any more", &[&name]));
                        continue;
                    }
                    let here = Print::of(now);
                    // (saved over since, by you or another app: that one is kept, and the earlier
                    // one put beside it; it went to the trash (#834). Gone: the earlier one just
                    // comes back)
                    if here.is_none() || here != *print {
                        let at = match restore_one(&old.file, &old.info, was, job) {
                            Ok(at) => at,
                            Err(e) if job.stopped() => return Err(e),
                            Err(e) => {
                                failed.push(e);
                                continue;
                            }
                        };
                        if here.is_some() {
                            beside.push((name, at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                        }
                        made.push(at);
                        continue;
                    }
                    // (the changed one to the trash, the old one back in its place; the old one
                    // can't be put back: the changed one comes back out, never neither (#228))
                    let (t2, r2, origin) = match trash_one(now) {
                        Ok(x) => x,
                        Err(e) => {
                            failed.push(e);
                            continue;
                        }
                    };
                    // (of another kind, and something has its old name by now: that isn't written over)
                    let taken = was != now && std::fs::symlink_metadata(was).is_ok();
                    let put = if taken { Err(std::io::ErrorKind::AlreadyExists.into()) } else { std::fs::rename(&old.file, was) };
                    if let Err(e) = put {
                        let why = say(e, words!("Couldn't put “{}” back: {}"), now);
                        failed.push(match std::fs::rename(&t2, now) {
                            Ok(()) => {
                                let _ = std::fs::remove_file(&r2);
                                why
                            }
                            Err(_) => trf("{}. Both are in the trash: the changed one as “{}”, the old one as “{}”", &[&why, &(t2.display()), &(old.file.display())]),
                        });
                        continue;
                    }
                    let _ = std::fs::remove_file(&old.info);
                    back.push(Changed::moved(was.clone(), now.clone(), (t2, r2, origin)));
                    made.push(was.clone());
                }
                if !failed.is_empty() {
                    return Err(say_failed(&failed, false));
                }
                match beside.first() {
                    None => Ok(()),
                    Some((name, at)) => Err(trf("“{}” was saved again since, so that one was kept; the earlier one is beside it as “{}”{}", &[&name, &at, &(if beside.len() > 1 { trf(" (and {} more like it)", &[&(beside.len() - 1)]) } else { String::new() })])),
                }
            })();
            if !back.is_empty() {
                *job.undo.lock().unwrap() = Some(Undo::Replaced(back));
            }
            *job.made.lock().unwrap() = made;
            r
        }),
        Undo::Renamed(pairs) => spawn(tr("Undoing"), ctx, move |job| {
            // (one that's gone, or whose old name something else has now, doesn't keep the others from
            // theirs: this Undo is used up, and their old names went with it)
            let (now, was, mut failed) = crate::rename::can_go_back(&pairs);
            // (Redo made of what was really done, also when it stopped part way (#341))
            let (done, err) = crate::rename::apply_names(&now, &was);
            failed.extend(err);
            let err = (!failed.is_empty()).then(|| say_failed(&failed, false));
            *job.made.lock().unwrap() = done.iter().map(|p| p.0.clone()).collect();
            if !done.is_empty() {
                *job.undo.lock().unwrap() = Some(Undo::Renamed(done));
            }
            err.map_or(Ok(()), Err)
        }),
    }
}

/// how a program's progress is told when it doesn't say it itself (Linux: read from /proc; where
/// that can't be done, there is no telling and the bar says so)
pub enum Gauge<'a> {
    None,
    /// it reads this file through (an archive unpacked): how far into it it is, in bytes; and
    /// the folder it fills, its files counted as they come
    File(&'a Path, &'a Path),
    /// it reads this many bytes in all (things packed): how many it has read
    Reads(u64),
}

/// where a program (or one it started: tar's own unpacker) is in the file it reads
fn read_place(pid: libc::pid_t, file: &Path) -> Option<u64> {
    let mut pids = vec![pid];
    if let Ok(kids) = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
        pids.extend(kids.split_whitespace().filter_map(|k| k.parse::<libc::pid_t>().ok()));
    }
    let mut at = None;
    for p in pids {
        let Ok(rd) = std::fs::read_dir(format!("/proc/{p}/fd")) else { continue };
        for e in rd.flatten() {
            if std::fs::read_link(e.path()).is_ok_and(|l| l == file) {
                let info = std::fs::read_to_string(format!("/proc/{p}/fdinfo/{}", e.file_name().to_string_lossy())).unwrap_or_default();
                if let Some(pos) = info.lines().find_map(|l| l.strip_prefix("pos:")).and_then(|v| v.trim().parse::<u64>().ok()) {
                    at = Some(at.map_or(pos, |a: u64| a.max(pos)));
                }
            }
        }
    }
    at
}

/// the files in a folder, all the way down (no further than `budget` of them)
fn count_files(dir: &Path, budget: &mut u64) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        match e.file_type() {
            Ok(t) if t.is_dir() => n += count_files(&e.path(), budget),
            Ok(_) => n += 1,
            Err(_) => {}
        }
    }
    n
}

/// how many bytes a program has read so far
fn read_so_far(pid: libc::pid_t) -> Option<u64> {
    let io = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
    io.lines().find_map(|l| l.strip_prefix("rchar:")).and_then(|v| v.trim().parse().ok())
}

/// a program held where it is, or let go on, with the ones it started
fn hold(pid: libc::pid_t, stop: bool) {
    signal_all(pid, if stop { libc::SIGSTOP } else { libc::SIGCONT });
}

/// a signal to a program run_gauged started and to everything that one started (tar's packer,
/// a script's ffmpeg): they are one group. Only the program itself heard it before, so what it
/// had started went on, or stayed held for ever, with the pipe still open (#58)
fn signal_all(pid: libc::pid_t, sig: libc::c_int) {
    if unsafe { libc::kill(-pid, sig) } != 0 {
        unsafe { libc::kill(pid, sig) };
    }
}

/// Runs a program for a job: each line it prints goes to `line`; stopping the job stops it,
/// pausing the job holds it where it is. Its last words are the error when it fails.
pub fn run(job: &Job, cmd: &mut std::process::Command, line: impl FnMut(&str)) -> Result<(), String> {
    run_gauged(job, cmd, Gauge::None, line)
}

/// …with how far it is read off the program itself (`gauge`): the job then counts bytes
pub fn run_gauged(job: &Job, cmd: &mut std::process::Command, gauge: Gauge, mut line: impl FnMut(&str)) -> Result<(), String> {
    use std::io::BufRead;
    use std::process::Stdio;
    let prog = cmd.get_program().to_string_lossy().into_owned();
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // (it ends with this window: one held paused would wait for ever, and what it makes is only
    // put in its place by the job)
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    #[cfg(target_os = "freebsd")]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            let mut sig = libc::SIGKILL;
            libc::procctl(libc::P_PID, 0, libc::PROC_PDEATHSIG_CTL, (&mut sig as *mut libc::c_int).cast());
            Ok(())
        });
    }
    // (a group of its own: see signal_all)
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| trf("Couldn't start {}: {}", &[&prog, &e]))?;
    let pid = child.id() as libc::pid_t;
    let over = Arc::new(AtomicBool::new(false));
    let full = Arc::new(AtomicBool::new(false));
    let errs = Arc::new(Mutex::new(Vec::<String>::new()));
    let (e2, err_pipe) = (errs.clone(), child.stderr.take());
    let err_thread = std::thread::spawn(move || {
        if let Some(p) = err_pipe {
            for l in std::io::BufReader::new(p).split(b'\n').map_while(Result::ok) {
                let mut v = e2.lock().unwrap();
                v.push(String::from_utf8_lossy(&l).trim().to_string());
                if v.len() > 12 {
                    v.remove(0);
                }
            }
        }
    });
    std::thread::scope(|s| {
        let over2 = over.clone();
        // (the file it reads through, by its real name, and how big it is)
        let file = match &gauge {
            Gauge::File(f, _) => std::fs::canonicalize(f).ok().and_then(|f| Some((std::fs::metadata(&f).ok()?.len(), f))).filter(|(len, _)| *len > 0),
            _ => None,
        };
        let fills = match &gauge {
            Gauge::File(_, into) => Some(into.to_path_buf()),
            _ => None,
        };
        let reads = match gauge {
            Gauge::Reads(n) if n > 0 => Some(n),
            _ => None,
        };
        // (unpacking: never the drive's last room. An archive can hold far more than its size
        // says (a few kB that unpack to terabytes), and a full drive takes other programs down)
        let room = fills.as_deref().and_then(util::free_space);
        let floor = room.map(|r| (r / 2).min(256 << 20));
        let full2 = full.clone();
        s.spawn(move || {
            let (mut held, mut k, mut last) = (false, 0u32, 0u64);
            let (mut counted, mut rest) = (std::time::Instant::now(), std::time::Duration::ZERO);
            let mut told: Option<std::time::Instant> = None;
            while !over2.load(Ordering::Relaxed) {
                if let Some(at) = told {
                    // (told to end and still there after three seconds: ended)
                    if at.elapsed() >= std::time::Duration::from_secs(3) {
                        signal_all(pid, libc::SIGKILL);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    continue;
                }
                if k % 6 == 0 {
                    if let (Some(d), Some(floor)) = (&fills, floor) {
                        if util::free_space(d).is_some_and(|r| r < floor) {
                            full2.store(true, Ordering::Relaxed);
                        }
                    }
                }
                if job.stopped() || full2.load(Ordering::Relaxed) {
                    // (held: let go first, or it never hears it)
                    if held {
                        hold(pid, false);
                    }
                    signal_all(pid, libc::SIGTERM);
                    told = Some(std::time::Instant::now());
                    continue;
                }
                let paused = job.paused.load(Ordering::Relaxed);
                if paused != held {
                    hold(pid, paused);
                    held = paused;
                }
                if held {
                    job.held_ms.fetch_add(80, Ordering::Relaxed);
                }
                k += 1;
                if !held && k % 3 == 0 {
                    if let Some((len, f)) = &file {
                        // (a look at the end first (a zip's list of what is in it) isn't the end)
                        if let Some(at) = read_place(pid, f).filter(|at| *at < *len || last > *len / 2) {
                            job.count_in(Unit::Bytes);
                            job.total.store(*len, Ordering::Relaxed);
                            job.done.store(at.min(*len), Ordering::Relaxed);
                            last = at;
                        }
                    } else if let Some(all) = reads {
                        if let Some(n) = read_so_far(pid) {
                            if n >= all - all / 100 {
                                // (all of it read, and it works on: a packer that takes everything
                                // in first (xz, on a small folder). No telling how much longer, so
                                // none is told)
                                job.total.store(0, Ordering::Relaxed);
                                job.done.store(0, Ordering::Relaxed);
                            } else {
                                job.count_in(Unit::Bytes);
                                job.total.store(all, Ordering::Relaxed);
                                job.done.store(n, Ordering::Relaxed);
                            }
                        }
                    }
                }
                // (about once a second: the files it has made so far)
                // (a big unpacking has tens of thousands: counted less often the longer it takes, so
                // the drive isn't kept busy with it)
                if !held && k % 12 == 0 && counted.elapsed() >= rest {
                    if let Some(d) = &fills {
                        let at = std::time::Instant::now();
                        job.items_done.store(count_files(d, &mut 200_000), Ordering::Relaxed);
                        (rest, counted) = (at.elapsed() * 30, std::time::Instant::now());
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        });
        if let Some(out) = child.stdout.take() {
            // (programs that draw a progress line end it with \r, not \n; 7-Zip since 23 wipes
            // it out with backspaces: its percent was only read once it had ended)
            let mut r = std::io::BufReader::new(out);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                let mut got = false;
                while let Ok(b) = r.fill_buf() {
                    if b.is_empty() {
                        break;
                    }
                    got = true;
                    if let Some(i) = b.iter().position(|c| *c == b'\n' || *c == b'\r' || *c == 8) {
                        buf.extend_from_slice(&b[..i]);
                        r.consume(i + 1);
                        break;
                    }
                    let n = b.len();
                    buf.extend_from_slice(b);
                    r.consume(n);
                }
                if !got {
                    break;
                }
                let text = String::from_utf8_lossy(&buf);
                if !text.trim().is_empty() {
                    line(text.trim());
                }
            }
        }
        let st = child.wait();
        over.store(true, Ordering::Relaxed);
        let _ = err_thread.join();
        job.check_stop()?;
        if full.load(Ordering::Relaxed) {
            return Err(tr("The drive is nearly full: stopped before it filled up. What was unpacked so far was taken away").into());
        }
        match st {
            Ok(s) if s.success() => Ok(()),
            _ => {
                let v = errs.lock().unwrap();
                let last = v.iter().rev().find(|l| !l.is_empty()).cloned().unwrap_or_else(|| tr("it failed").into());
                Err(format!("{prog}: {last}"))
            }
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("strata-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait(j: &JobRef) -> Option<String> {
        for _ in 0..2000 {
            if j.finished.load(Ordering::SeqCst) {
                return j.error.lock().unwrap().clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the job never ended");
    }

    /// a file of the same name that came while a big one was moved there stays, whoever made it
    #[test]
    fn what_took_the_name_meanwhile_is_left_alone() {
        let d = scratch("taken");
        let Some(far) = far(&d, "taken") else { return };
        std::fs::write(d.join("film"), vec![7u8; 24 << 20]).unwrap();
        for moving in [true, false] {
            let at = far.join("film");
            let _ = std::fs::remove_file(&at);
            let j = transfer(&egui::Context::default(), vec![d.join("film")], far.clone(), Conflict::KeepBoth, moving);
            j.limit.store(40 << 20, Ordering::Relaxed);
            let t = std::time::Instant::now();
            while std::fs::read_dir(&far).unwrap().count() == 0 && t.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(2)); }
            std::fs::write(&at, "another film").unwrap();
            assert!(wait(&j).is_some());
            assert_eq!(std::fs::read_to_string(&at).unwrap(), "another film");
            assert!(d.join("film").exists());
            assert!(!j.made.lock().unwrap().contains(&at) && j.undo.lock().unwrap().is_none());
            for e in std::fs::read_dir(&far).unwrap().flatten() { std::fs::remove_file(e.path()).unwrap(); }
        }
        let _ = std::fs::remove_dir_all(&far);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a link to a folder moved (or copied) over a folder takes its place; what it points at stays whole
    #[test]
    fn a_link_to_a_folder_is_not_gone_through() {
        for moving in [true, false] {
            let d = scratch(if moving { "linkover" } else { "linkover2" });
            for p in ["real", "a", "b/Photos"] { std::fs::create_dir_all(d.join(p)).unwrap(); }
            for (p, t) in [("real/1", "mine"), ("real/2", "mine"), ("b/Photos/1", "there")] { std::fs::write(d.join(p), t).unwrap(); }
            std::os::unix::fs::symlink(d.join("real"), d.join("a/Photos")).unwrap();
            let j = transfer(&egui::Context::default(), vec![d.join("a/Photos")], d.join("b"), Conflict::Replace, moving);
            assert_eq!(wait(&j), None);
            assert_eq!((std::fs::read_to_string(d.join("real/1")).unwrap().as_str(), std::fs::read_dir(d.join("real")).unwrap().count()), ("mine", 2));
            assert!(std::fs::symlink_metadata(d.join("b/Photos")).unwrap().file_type().is_symlink());
            assert_eq!(std::fs::symlink_metadata(d.join("a/Photos")).is_err(), moving);
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn copies_keep_both_replace_and_skip() {
        let d = scratch("copy");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("src/album/disc")).unwrap();
        std::fs::write(d.join("src/album/a.txt"), "new a").unwrap();
        std::fs::write(d.join("src/album/disc/b.txt"), "b").unwrap();
        std::os::unix::fs::symlink("a.txt", d.join("src/album/link")).unwrap();
        std::fs::write(d.join("src/one.txt"), "one").unwrap();
        std::fs::create_dir_all(d.join("dst/album")).unwrap();
        std::fs::write(d.join("dst/album/a.txt"), "old a").unwrap();
        std::fs::write(d.join("dst/album/keep.txt"), "kept").unwrap();
        std::fs::write(d.join("dst/one.txt"), "old one").unwrap();
        let srcs = vec![d.join("src/album"), d.join("src/one.txt")];
        assert_eq!(conflicts(&srcs, &d.join("dst")), ["album", "one.txt"]);

        // skip: nothing there is touched
        assert_eq!(wait(&transfer(&ctx, srcs.clone(), d.join("dst"), Conflict::Skip, false)), None);
        assert_eq!(std::fs::read_to_string(d.join("dst/one.txt")).unwrap(), "old one");
        assert!(!d.join("dst/album/disc").exists());

        // keep both: new names beside the old ones
        let j = transfer(&ctx, srcs.clone(), d.join("dst"), Conflict::KeepBoth, false);
        assert_eq!(wait(&j), None);
        assert_eq!(std::fs::read_to_string(d.join("dst/one (1).txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(d.join("dst/album (1)/disc/b.txt")).unwrap(), "b");
        assert!(std::fs::symlink_metadata(d.join("dst/album (1)/link")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(d.join("dst/one.txt")).unwrap(), "old one");
        assert!(matches!(&*j.undo.lock().unwrap(), Some(Undo::Made(v)) if v.len() == 2));

        // replace: files written over, a folder joined with the one there
        assert_eq!(wait(&transfer(&ctx, srcs.clone(), d.join("dst"), Conflict::Replace, false)), None);
        assert_eq!(std::fs::read_to_string(d.join("dst/one.txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(d.join("dst/album/a.txt")).unwrap(), "new a");
        assert_eq!(std::fs::read_to_string(d.join("dst/album/keep.txt")).unwrap(), "kept");

        // into the folder it is in: a copy beside it
        assert_eq!(wait(&transfer(&ctx, vec![d.join("src/one.txt")], d.join("src"), Conflict::Replace, false)), None);
        assert_eq!(std::fs::read_to_string(d.join("src/one (1).txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(d.join("src/one.txt")).unwrap(), "one");

        // a folder into itself: refused
        let e = wait(&transfer(&ctx, vec![d.join("src/album")], d.join("src/album/disc"), Conflict::KeepBoth, false));
        assert!(e.unwrap().contains("into itself"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a long name's record fits in 255 bytes; a short one keeps its name (#231)
    /// a folder and a file in it, both picked: counted once (#483)
    #[test]
    fn sizes_count_each_file_once() {
        let d = scratch("size-once");
        std::fs::create_dir_all(d.join("f")).unwrap();
        std::fs::write(d.join("f/a"), "12345").unwrap();
        let stop = AtomicBool::new(false);
        assert_eq!(total_size(&[d.join("f"), d.join("f/a"), d.join("f")], &stop), 5);
    }

    #[test]
    fn long_names_fit_in_the_trash() {
        use std::os::unix::ffi::OsStrExt;
        let long = "é".repeat(125); // 250 bytes
        let n = trash_name(std::ffi::OsStr::new(&long));
        assert!(n.as_bytes().len() + ".trashinfo".len() + " (9999)".len() <= 255);
        assert!(std::str::from_utf8(n.as_bytes()).is_ok(), "not cut inside a letter");
        assert_eq!(trash_name(std::ffi::OsStr::new("a.txt")), "a.txt");
    }

    /// a Replace that fails keeps the old one; a whole one sends the old to the trash (#81). A move
    /// with something in it that can't be copied keeps the original (#82)
    #[test]
    fn a_failed_replace_keeps_the_old_one() {
        let d = scratch("replace-fail");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("dst/album")).unwrap();
        std::fs::write(d.join("dst/one.txt"), "old one").unwrap();
        std::fs::write(d.join("dst/album/a.txt"), "old a").unwrap();
        // (a source that can't be read: the copy fails part way)
        std::fs::write(d.join("src/one.txt"), "new one").unwrap();
        std::fs::create_dir_all(d.join("src/album")).unwrap();
        std::fs::write(d.join("src/album/a.txt"), "new a").unwrap();
        use std::os::unix::fs::PermissionsExt;
        let root = unsafe { libc::geteuid() } == 0;
        std::fs::set_permissions(d.join("src/one.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::set_permissions(d.join("src/album/a.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
        if !root {
            assert!(wait(&transfer(&ctx, vec![d.join("src/one.txt")], d.join("dst"), Conflict::Replace, false)).is_some());
            assert_eq!(std::fs::read_to_string(d.join("dst/one.txt")).unwrap(), "old one", "the old one kept");
            assert!(wait(&transfer(&ctx, vec![d.join("src/album")], d.join("dst"), Conflict::Replace, false)).is_some());
            assert_eq!(std::fs::read_to_string(d.join("dst/album/a.txt")).unwrap(), "old a", "joining folders: kept too");
            let left: Vec<String> = std::fs::read_dir(d.join("dst")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert!(left.iter().all(|n| !n.contains("strata-part")), "nothing half made left: {left:?}");
        }
        std::fs::set_permissions(d.join("src/one.txt"), std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(d.join("src/album/a.txt"), std::fs::Permissions::from_mode(0o644)).unwrap();
        // (a whole one: in its place, the old one in the (test) trash)
        let j = transfer(&ctx, vec![d.join("src/one.txt")], d.join("dst"), Conflict::Replace, false);
        assert_eq!(wait(&j), None);
        assert_eq!(std::fs::read_to_string(d.join("dst/one.txt")).unwrap(), "new one");
        let trashed = home_trash().join("files");
        assert!(std::fs::read_dir(&trashed).unwrap().flatten().any(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t == "old one")), "the old one can be got back");
        // a move of a folder holding a pipe, onto another drive's way (copied): the original kept
        std::fs::create_dir_all(d.join("src/pipes")).unwrap();
        std::fs::write(d.join("src/pipes/f.txt"), "f").unwrap();
        let fifo = std::ffi::CString::new(d.join("src/pipes/p").to_string_lossy().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
        let mut missed = Missed::default();
        let job = Job { id: 0, title: String::new(), done: AtomicU64::new(0), total: AtomicU64::new(0), cancel: AtomicBool::new(false), paused: AtomicBool::new(false), finished: AtomicBool::new(false), note: Mutex::new(String::new()), error: Mutex::new(None), made: Mutex::new(Vec::new()), joined: Mutex::new(Vec::new()), gone: Mutex::new(Vec::new()), undo: Mutex::new(None), replaced: Mutex::new(Vec::new()), said: Mutex::new(None), started: std::time::Instant::now(), held_ms: AtomicU64::new(0), route: Mutex::new(None), left: Mutex::new(Vec::new()), what: Mutex::new(None), unit: AtomicU8::new(0), items: AtomicU64::new(0), items_done: AtomicU64::new(0), pace: Mutex::new(crate::pace::Pace::default()), limit: AtomicU64::new(0) };
        copy_counting(&d.join("src/pipes"), &d.join("dst/pipes"), &job, &mut missed, None).unwrap();
        assert_eq!(missed.skipped, 1, "the pipe is counted, not quietly dropped");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// the last step of a move over another file fails: the thing moved is never deleted (#769)
    #[test]
    fn a_failed_replace_keeps_what_was_moved() {
        let d = scratch("swap");
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::write(d.join("a/x.txt"), "the only one").unwrap();
        std::fs::write(d.join("b/x.txt"), "the old one").unwrap();
        *SWAP_FAILS.lock().unwrap() = Some(d.join("b/x.txt"));
        let e = wait(&transfer(&egui::Context::default(), vec![d.join("a/x.txt")], d.join("b"), Conflict::Replace, true));
        assert!(e.is_some());
        assert_eq!(std::fs::read_to_string(d.join("a/x.txt")).unwrap(), "the only one");
        *SWAP_FAILS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&d);
    }

    /// what can't be copied is said, and nothing that isn't there is listed as made (#770)
    #[test]
    fn a_pipe_left_out_is_said() {
        let d = scratch("pipes");
        std::fs::create_dir_all(d.join("a/in")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        for p in ["a/pipe", "a/in/pipe"] {
            let c = std::ffi::CString::new(d.join(p).to_string_lossy().as_bytes()).unwrap();
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
        }
        std::fs::write(d.join("a/in/f.txt"), "f").unwrap();
        std::fs::write(d.join("a/z.txt"), "z").unwrap();
        let j = transfer(&egui::Context::default(), vec![d.join("a/pipe"), d.join("a/in"), d.join("a/z.txt")], d.join("b"), Conflict::KeepBoth, false);
        let e = wait(&j).expect("said");
        assert!(e.contains("“pipe”") && e.contains("one in “in”"), "{e}");
        assert!(d.join("b/in/f.txt").exists() && d.join("b/z.txt").exists(), "the rest is copied");
        assert_eq!(*j.made.lock().unwrap(), [d.join("b/in"), d.join("b/z.txt")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// one thing that can't be deleted, trashed or put back doesn't keep the others from it; and a
    /// read-only folder in the trash can be emptied out of it
    #[test]
    fn the_others_go_on_when_one_cannot() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 { return; }
        let d = scratch("others");
        let ctx = egui::Context::default();
        let lock = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        for p in ["shut", "free", "back"] { std::fs::create_dir_all(d.join(p)).unwrap(); }
        for p in ["shut/1.txt", "free/2.txt", "free/3.txt", "back/4.txt", "back/5.txt"] { std::fs::write(d.join(p), p).unwrap(); }
        lock(&d.join("shut"), 0o500);
        // (to the trash)
        let j = trash(&ctx, vec![d.join("shut/1.txt"), d.join("free/2.txt")]);
        let e = wait(&j).expect("said");
        assert!(e.contains("1.txt") && !d.join("free/2.txt").exists() && d.join("shut/1.txt").exists(), "{e}");
        assert!(matches!(&*j.undo.lock().unwrap(), Some(Undo::Trashed(v)) if v.len() == 1), "the one that went can be taken back");
        // (for good)
        let ask = |p: &str| (d.join(p), Same::of(&d.join(p)));
        let e = wait(&delete(&ctx, vec![ask("shut/1.txt"), ask("free/3.txt")])).expect("said");
        assert!(e.contains("1.txt") && !d.join("free/3.txt").exists() && d.join("shut/1.txt").exists(), "{e}");
        // (put back: the first one's folder can't be written to)
        let v: Vec<Binned> = ["back/4.txt", "back/5.txt"].iter().map(|p| Binned::of(trash_one(&d.join(p)).unwrap())).collect();
        let mut v = v;
        v[0].origin = d.join("shut/4.txt");
        let j = restore(&ctx, v);
        let e = wait(&j).expect("said");
        assert!(e.contains("4.txt") && d.join("back/5.txt").exists(), "{e}");
        assert_eq!(*j.made.lock().unwrap(), [d.join("back/5.txt")]);
        // (a move undone: the last one's old place is taken by now, the first goes back all the same)
        for p in ["was", "now"] { std::fs::create_dir_all(d.join(p)).unwrap(); }
        for p in ["now/a", "now/b", "was/b"] { std::fs::write(d.join(p), p).unwrap(); }
        let j = undo(&ctx, Undo::Moved(["a", "b"].iter().map(|n| (d.join("now").join(n), d.join("was").join(n))).collect()));
        let e = wait(&j).expect("said");
        assert!(e.contains("“b”") && d.join("was/a").exists() && d.join("now/b").exists(), "{e}");
        assert_eq!(std::fs::read_to_string(d.join("was/b")).unwrap(), "was/b", "never written over");
        assert!(matches!(&*j.undo.lock().unwrap(), Some(Undo::Moved(v)) if v.len() == 1));
        // (a read-only folder in the trash)
        std::fs::create_dir_all(d.join("ro/in")).unwrap();
        std::fs::write(d.join("ro/in/f"), "f").unwrap();
        lock(&d.join("ro/in"), 0o500);
        let (file, info, _) = trash_one(&d.join("ro")).unwrap();
        assert_eq!(wait(&purge(&ctx, vec![(file.clone(), info.clone(), Same::of(&file))], 0)), None);
        assert!(!file.exists() && !info.exists());
        lock(&d.join("shut"), 0o755);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// one file that can't be read (or written) doesn't end the copy: everything else is copied, it's
    /// said, and only that thing is there to try again. A move still leaves the whole thing where it was
    #[test]
    fn a_copy_goes_on_past_what_it_cannot_read() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 { return; }
        let d = scratch("goon");
        let ctx = egui::Context::default();
        let lock = |p: &str, m: u32| std::fs::set_permissions(d.join(p), std::fs::Permissions::from_mode(m)).unwrap();
        for p in ["a/album/in", "a/album/shut", "b", "c"] { std::fs::create_dir_all(d.join(p)).unwrap(); }
        for p in ["a/album/1.txt", "a/album/2.txt", "a/album/3.txt", "a/album/in/4.txt", "a/album/shut/5.txt", "a/first.txt", "a/last.txt"] { std::fs::write(d.join(p), p).unwrap(); }
        lock("a/album/2.txt", 0); lock("a/album/shut", 0); lock("a/first.txt", 0);
        let srcs = vec![d.join("a/first.txt"), d.join("a/album"), d.join("a/last.txt")];
        let j = transfer(&ctx, srcs.clone(), d.join("b"), Conflict::KeepBoth, false);
        let e = wait(&j).expect("said");
        assert!(e.contains("first.txt") && e.contains("2 more like it") && e.contains("The rest was copied"), "{e}");
        for p in ["album/1.txt", "album/3.txt", "album/in/4.txt", "last.txt"] { assert!(d.join("b").join(p).exists(), "{p}"); }
        assert!(!d.join("b/album/2.txt").exists() && !d.join("b/album/shut").exists() && !d.join("b/first.txt").exists(), "nothing half made");
        assert_eq!(*j.left.lock().unwrap(), srcs[..2].to_vec(), "what to try again");
        assert_eq!(*j.made.lock().unwrap(), [d.join("b/album"), d.join("b/last.txt")]);
        // (only it: its own words, and no "the rest")
        let e = wait(&transfer(&ctx, vec![d.join("a/first.txt")], d.join("c"), Conflict::KeepBoth, false)).expect("said");
        assert!(!e.contains("The rest"), "{e}");
        // (a copy beside it: the same)
        let e = wait(&duplicate(&ctx, srcs.clone())).expect("said");
        assert!(e.contains("first.txt") && d.join("a/last (copy).txt").exists() && d.join("a/album (copy)/3.txt").exists(), "{e}");
        // (moved to another drive: nothing of the folder goes, as before)
        if let Some(f) = far(&d, "goon") {
            assert!(wait(&transfer(&ctx, vec![d.join("a/album")], f.clone(), Conflict::KeepBoth, true)).is_some());
            assert!(!f.join("album").exists() && d.join("a/album/1.txt").exists());
            let _ = std::fs::remove_dir_all(&f);
        }
        for (p, m) in [("a/album/2.txt", 0o644), ("a/album/shut", 0o755), ("a/first.txt", 0o644)] { lock(p, m); }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a folder moved into one of the same name: what was in it is known to have moved (#771)
    #[test]
    fn a_joined_folder_tells_where_it_went() {
        let d = scratch("joined");
        std::fs::create_dir_all(d.join("a/album")).unwrap();
        std::fs::create_dir_all(d.join("b/album")).unwrap();
        std::fs::write(d.join("a/album/1.txt"), "1").unwrap();
        let j = transfer(&egui::Context::default(), vec![d.join("a/album")], d.join("b"), Conflict::Replace, true);
        assert_eq!(wait(&j), None);
        assert!(d.join("b/album/1.txt").exists() && !d.join("a/album").exists() && j.undo.lock().unwrap().is_none());
        assert_eq!(*j.joined.lock().unwrap(), [(d.join("a/album"), d.join("b/album"))]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// names nearly as long as they may be: replaced and kept beside each other all the same (#774)
    #[test]
    fn the_longest_names() {
        let d = scratch("long");
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        let name = format!("{}é.jpg", "n".repeat(248));
        assert_eq!(name.len(), 254);
        for s in ["a", "b"] {
            std::fs::write(d.join(s).join(&name), s).unwrap();
        }
        let ctx = egui::Context::default();
        assert_eq!(wait(&transfer(&ctx, vec![d.join("a").join(&name)], d.join("b"), Conflict::KeepBoth, false)), None);
        assert_eq!(wait(&transfer(&ctx, vec![d.join("a").join(&name)], d.join("b"), Conflict::Replace, false)), None);
        assert_eq!(wait(&duplicate(&ctx, vec![d.join("a").join(&name)])), None);
        let n: Vec<String> = std::fs::read_dir(d.join("b")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(n.len() == 2 && n.iter().all(|n| n.len() <= 255 && n.ends_with(".jpg")) && n.iter().any(|n| n.contains(" (1).jpg")), "{n:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a folder on another drive than `d` (None: there is none to test with)
    fn far(d: &Path, name: &str) -> Option<PathBuf> {
        let f = PathBuf::from(format!("/dev/shm/strata-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).ok()?;
        (std::fs::metadata(&f).unwrap().dev() != std::fs::metadata(d).unwrap().dev()).then_some(f)
    }

    /// a folder moved to another drive while another app puts a file in it and writes to one
    /// already copied: those two stay, the rest goes; the same for its Undo (#833)
    #[test]
    fn what_came_during_a_move_is_kept() {
        let d = scratch("came");
        let Some(far) = far(&d, "came") else { return };
        let ctx = egui::Context::default();
        for (from, to, undo) in [(d.join("one"), far.clone(), false), (d.join("two"), far.clone(), true)] {
            std::fs::create_dir_all(from.join("sub")).unwrap();
            for f in ["sub/a.txt", "sub/b.txt", "c.txt"] {
                std::fs::write(from.join(f), f).unwrap();
            }
            let meddle: fn(&Path) = |p| {
                std::fs::write(p.join("sub/new.txt"), "new").unwrap();
                std::fs::write(p.join("sub/b.txt"), "written to since").unwrap();
            };
            let at = to.join(from.file_name().unwrap());
            let (j, left) = if undo {
                let j = transfer(&ctx, vec![from.clone()], to.clone(), Conflict::KeepBoth, true);
                assert_eq!(wait(&j), None);
                assert!(!from.exists());
                MEANWHILE.lock().unwrap().push((at.clone(), meddle));
                let u = j.undo.lock().unwrap().take().unwrap();
                (super::undo(&ctx, u), at.clone())
            } else {
                MEANWHILE.lock().unwrap().push((from.clone(), meddle));
                (transfer(&ctx, vec![from.clone()], to.clone(), Conflict::KeepBoth, true), from.clone())
            };
            let e = wait(&j).expect("said");
            assert!(e.contains("2 things") && e.contains("kept"), "{e}");
            let there = if undo { &from } else { &at };
            assert_eq!(std::fs::read_to_string(there.join("sub/b.txt")).unwrap(), "sub/b.txt");
            assert!(there.join("c.txt").exists() && there.join("sub/a.txt").exists());
            assert_eq!(std::fs::read_to_string(left.join("sub/new.txt")).unwrap(), "new");
            assert_eq!(std::fs::read_to_string(left.join("sub/b.txt")).unwrap(), "written to since");
            assert!(!left.join("c.txt").exists() && !left.join("sub/a.txt").exists(), "what was copied is gone from there");
            assert!(j.undo.lock().unwrap().is_none());
        }
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&far);
    }

    /// what goes with a file or a folder to another drive: a folder's date, a file's holes (a virtual
    /// computer's drive that says it is 64 MB and takes 4 KB), what other apps wrote on it (tags)
    #[test]
    fn dates_holes_and_tags_go_along_to_another_drive() {
        let d = scratch("along-dates");
        let Some(o) = far(&d, "along") else { return };
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("f/in")).unwrap();
        let disk = std::fs::File::create(d.join("f/in/disk.img")).unwrap();
        disk.set_len(64 << 20).unwrap();
        {
            use std::os::unix::fs::FileExt;
            disk.write_all_at(b"data", 40 << 20).unwrap();
        }
        let tagged = tag_file(&d.join("f/in/disk.img"), "user.xdg.tags", b"holiday") && tag_file(&d.join("f/in"), "user.xdg.comment", b"mine");
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        for p in ["f/in", "f"] {
            std::fs::File::open(d.join(p)).unwrap().set_modified(old).unwrap();
        }
        for (moving, name) in [(false, "a"), (true, "b")] {
            std::fs::create_dir_all(o.join(name)).unwrap();
            assert_eq!(wait(&transfer(&ctx, vec![d.join("f")], o.join(name), Conflict::KeepBoth, moving)), None);
            let at = o.join(name).join("f");
            for p in [at.clone(), at.join("in")] {
                assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), old, "{p:?}");
            }
            let img = std::fs::read(at.join("in/disk.img")).unwrap();
            assert_eq!(img.len(), 64 << 20);
            assert_eq!(&img[40 << 20..(40 << 20) + 4], b"data");
            assert!(img.iter().filter(|b| **b != 0).count() == 4);
            assert!(std::fs::metadata(at.join("in/disk.img")).unwrap().blocks() * 512 < 4 << 20, "its holes were filled");
            if tagged {
                assert_eq!(tag_of(&at.join("in/disk.img"), "user.xdg.tags").as_deref(), Some(&b"holiday"[..]));
                assert_eq!(tag_of(&at.join("in"), "user.xdg.comment").as_deref(), Some(&b"mine"[..]));
            }
        }
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&o);
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn tag_file(p: &Path, k: &str, v: &[u8]) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let (p, k) = (std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap(), std::ffi::CString::new(k).unwrap());
        unsafe { libc::setxattr(p.as_ptr(), k.as_ptr(), v.as_ptr().cast(), v.len(), 0) == 0 }
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn tag_of(p: &Path, k: &str) -> Option<Vec<u8>> {
        use std::os::unix::ffi::OsStrExt;
        let (p, k) = (std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap(), std::ffi::CString::new(k).unwrap());
        let mut b = vec![0u8; 256];
        let n = unsafe { libc::getxattr(p.as_ptr(), k.as_ptr(), b.as_mut_ptr().cast(), b.len()) };
        (n >= 0).then(|| { b.truncate(n as usize); b })
    }
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn tag_file(_: &Path, _: &str, _: &[u8]) -> bool { false }
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn tag_of(_: &Path, _: &str) -> Option<Vec<u8>> { None }

    /// a folder's name has no ending: its number, or "(copy)", goes at its end
    #[test]
    fn a_folder_with_a_dot_in_its_name_is_numbered_at_its_end() {
        let d = scratch("dots");
        let ctx = egui::Context::default();
        for p in ["app-8.2.7", "to/app-8.2.7"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        std::fs::write(d.join("app-8.2.7/notes.txt"), "n").unwrap();
        assert_eq!(wait(&transfer(&ctx, vec![d.join("app-8.2.7")], d.join("to"), Conflict::KeepBoth, false)), None);
        assert!(d.join("to/app-8.2.7 (1)/notes.txt").exists());
        assert_eq!(wait(&duplicate(&ctx, vec![d.join("app-8.2.7"), d.join("app-8.2.7/notes.txt")])), None);
        assert!(d.join("app-8.2.7 (copy)/notes.txt").exists() && d.join("app-8.2.7/notes (copy).txt").exists());
        assert_eq!(new_folder(&d, "app-8.2.7").unwrap(), d.join("app-8.2.7 (1)"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// in your trash from another drive (KDE and others copy it there): it goes back all the same
    #[test]
    fn put_back_onto_another_drive() {
        let d = scratch("back");
        let ctx = egui::Context::default();
        let Some(o) = far(&d, "back") else { return };
        std::fs::create_dir_all(d.join("trash/album")).unwrap();
        std::fs::write(d.join("trash/album/a.txt"), "a").unwrap();
        std::fs::write(d.join("trash/album.trashinfo"), "[Trash Info]\nPath=/x\nDeletionDate=2026-12-01T10:00:00\n").unwrap();
        let j = restore(&ctx, vec![Binned::of((d.join("trash/album"), d.join("trash/album.trashinfo"), o.join("pictures/album")))]);
        assert_eq!(wait(&j), None);
        assert_eq!(std::fs::read_to_string(o.join("pictures/album/a.txt")).unwrap(), "a");
        assert!(!d.join("trash/album").exists() && !d.join("trash/album.trashinfo").exists());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&o);
    }

    /// what this hunt found (31 December): a linked folder's things go to the trash, a folder joined
    /// on one drive is moved and not copied, small files are moved to another drive and only then
    /// gone here, a mistake in a job ends it, and nothing is deleted through a mount
    #[test]
    fn moves_deletes_and_mistakes() {
        use std::os::unix::fs::MetadataExt;
        let d = scratch("hunt31");
        let ctx = egui::Context::default();
        // (the link on another drive than what it points at)
        if let Some(o) = far(&d, "hunt31") {
            let link = o.join("data");
            std::fs::create_dir_all(d.join("stuff")).unwrap();
            std::os::unix::fs::symlink(d.join("stuff"), &link).unwrap();
            std::fs::write(link.join("a.txt"), "a").unwrap();
            let (file, _, was) = trash_one(&link.join("a.txt")).unwrap();
            assert_eq!((std::fs::read_to_string(&file).unwrap().as_str(), was), ("a", link.join("a.txt")));
            assert!(!d.join("stuff/a.txt").exists());
            let from = d.join("photos");
            std::fs::create_dir_all(&from).unwrap();
            let all: Vec<PathBuf> = (0..30).map(|i| from.join(format!("{i}.jpg"))).collect();
            for p in &all { std::fs::write(p, p.to_string_lossy().as_bytes()).unwrap(); }
            std::fs::create_dir_all(o.join("in")).unwrap();
            let j = transfer(&ctx, all.clone(), o.join("in"), Conflict::KeepBoth, true);
            assert_eq!(wait(&j), None);
            assert_eq!((std::fs::read_dir(&from).unwrap().count(), std::fs::read_dir(o.join("in")).unwrap().count()), (0, 30));
            let Some(Undo::Moved(p)) = j.undo.lock().unwrap().take() else { panic!() };
            assert_eq!(p.len(), 30);
            let _ = std::fs::remove_dir_all(&o);
        }
        // (joined: the very same files, one replaced, the rest of what was there kept)
        for p in ["a/album/x", "b/album/x"] { std::fs::create_dir_all(d.join(p)).unwrap(); }
        for (p, t) in [("a/album/1", "new"), ("a/album/x/2", "two"), ("b/album/1", "old"), ("b/album/mine", "mine")] { std::fs::write(d.join(p), t).unwrap(); }
        let ino = std::fs::metadata(d.join("a/album/x/2")).unwrap().ino();
        let j = transfer(&ctx, vec![d.join("a/album")], d.join("b"), Conflict::Replace, true);
        assert_eq!(wait(&j), None);
        let read = |p: &str| std::fs::read_to_string(d.join(p)).unwrap();
        assert_eq!((read("b/album/1").as_str(), read("b/album/x/2").as_str(), read("b/album/mine").as_str()), ("new", "two", "mine"));
        assert!(!d.join("a/album").exists());
        assert_eq!(std::fs::metadata(d.join("b/album/x/2")).unwrap().ino(), ino, "moved, not copied");
        // (a big one: whole under its name, no passing one left)
        std::fs::write(d.join("film"), vec![7u8; 17 << 20]).unwrap();
        std::fs::create_dir_all(d.join("c")).unwrap();
        let j = transfer(&ctx, vec![d.join("film")], d.join("c"), Conflict::KeepBoth, false);
        assert_eq!(wait(&j), None);
        assert_eq!((std::fs::metadata(d.join("c/film")).unwrap().len(), std::fs::read_dir(d.join("c")).unwrap().count()), (17 << 20, 1));
        let j = spawn("x", &ctx, |_| panic!("a mistake"));
        assert!(wait(&j).is_some_and(|e| e.contains("a mistake")));
        // (/dev holds other mounts (/dev/shm); a folder of yours doesn't. Only asked, nothing deleted)
        if Path::new("/dev/shm").is_dir() { assert!(nothing_connected(Path::new("/dev")).is_err()); }
        assert!(nothing_connected(&d).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a move back from another drive stopped in the middle leaves nothing under the old name, and
    /// works the second time (#837)
    #[test]
    fn a_stopped_undo_can_be_tried_again() {
        let d = scratch("again");
        let Some(far) = far(&d, "again") else { return };
        let ctx = egui::Context::default();
        let from = d.join("album");
        std::fs::create_dir_all(&from).unwrap();
        for i in 0..40 {
            std::fs::write(from.join(format!("{i}.bin")), vec![i as u8; 1 << 20]).unwrap();
        }
        let j = transfer(&ctx, vec![from.clone()], far.clone(), Conflict::KeepBoth, true);
        assert_eq!(wait(&j), None);
        let Some(Undo::Moved(pairs)) = j.undo.lock().unwrap().take() else { panic!() };
        let job = undo(&ctx, Undo::Moved(pairs.clone()));
        job.limit.store(20 << 20, Ordering::Relaxed);
        while job.items_done.load(Ordering::Relaxed) < 1 && !job.finished.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        job.cancel.store(true, Ordering::Relaxed);
        wait(&job);
        if from.exists() {
            panic!("finished before it could be stopped, or left a part");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "no part left");
        assert_eq!(std::fs::read_dir(far.join("album")).unwrap().count(), 40);
        assert_eq!(wait(&undo(&ctx, Undo::Moved(pairs))), None);
        assert_eq!(std::fs::read_dir(&from).unwrap().count(), 40);
        assert!(!far.join("album").exists());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&far);
    }

    /// a copied folder too big to look through is left by Undo, and said (#836)
    #[test]
    fn undo_leaves_a_folder_it_cant_look_through() {
        let d = scratch("toobig");
        let f = d.join("too-many");
        std::fs::create_dir_all(f.join("in")).unwrap();
        let ctx = egui::Context::default();
        for (n, unsure) in [(3, false), (7, true)] {
            for i in 0..n {
                std::fs::write(f.join(format!("in/{i}")), "x").unwrap();
            }
            let u = Undo::made(vec![f.clone()]);
            assert_eq!(matches!(&u, Undo::Made(v) if v[0].1.as_ref().unwrap().inside == Inside::Unsure), unsure);
            if unsure {
                std::fs::write(f.join("in/new work"), "mine").unwrap();
                let e = wait(&undo(&ctx, u)).expect("said");
                assert!(e.contains("too big") && f.join("in/new work").exists(), "{e}");
            }
        }
        // (one folder in it that can't be read: the same)
        let g = d.join("locked");
        std::fs::create_dir_all(g.join("shut")).unwrap();
        let u = Undo::made(vec![g.clone()]);
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(g.join("shut"), std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(g.join("shut")).is_err() {
            assert!(wait(&undo(&ctx, u)).is_some() && g.exists());
        }
        std::fs::set_permissions(g.join("shut"), std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// the trash emptied and another file there under the same name: that one isn't put back (#835)
    // (a drive that doesn't tell capitals apart: STRATA_CASEFOLD names a folder on one)
    #[test]
    fn capitals_on_a_drive_without_them() {
        let Some(d) = std::env::var_os("STRATA_CASEFOLD").map(PathBuf::from) else { return };
        let ctx = egui::Context::default();
        let from = scratch("capitals");
        std::fs::create_dir_all(from.join("f/Sub")).unwrap();
        std::fs::create_dir_all(from.join("f/sub")).unwrap();
        for (n, t) in [("f/A.txt", "big"), ("f/a.txt", "small"), ("f/Sub/x", "1"), ("f/sub/x", "2"), ("B", "one"), ("b", "two")] {
            std::fs::write(from.join(n), t).unwrap();
        }
        fn all(d: &Path) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().flat_map(|e| if e.path().is_dir() { all(&e.path()) } else { vec![std::fs::read_to_string(e.path()).unwrap()] }).collect();
            v.sort();
            v
        }
        let has = |n: &str| std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name() == n);
        let j = transfer(&ctx, vec![from.join("f"), from.join("B"), from.join("b")], d.clone(), Conflict::Replace, true);
        assert_eq!(wait(&j), None);
        assert_eq!(all(&d), ["1", "2", "big", "one", "small", "two"]);
        assert!(!from.join("f").exists() && !from.join("b").exists());
        // joined with a folder there: what was there may be replaced, not what just came
        std::fs::create_dir(from.join("f")).unwrap();
        std::fs::write(from.join("f/C"), "new").unwrap();
        std::fs::write(from.join("f/c"), "other").unwrap();
        std::fs::write(d.join("f/c"), "old").unwrap();
        assert_eq!(wait(&transfer(&ctx, vec![from.join("f")], d.clone(), Conflict::Replace, true)), None);
        assert_eq!(all(&d), ["1", "2", "big", "new", "one", "other", "small", "two"]);
        // and a name's capitals alone can be changed
        std::fs::write(d.join("photo.jpg"), "p").unwrap();
        assert_eq!(rename(&d.join("photo.jpg"), "Photo.jpg").unwrap(), d.join("Photo.jpg"));
        assert!(has("Photo.jpg") && !has("photo.jpg"));
        assert!(crate::rename::apply_partly(&[d.join("Photo.jpg")], &["PHOTO.jpg".into()]).1.is_none());
        assert!(has("PHOTO.jpg") && !has("Photo.jpg"));
    }

    #[test]
    fn names_that_differ_in_capitals_are_two_here() {
        let d = scratch("two-names");
        std::fs::write(d.join("a"), "1").unwrap();
        std::fs::hard_link(d.join("a"), d.join("A")).unwrap();
        assert!(!only_capitals(&d.join("a"), &d.join("A")));
        assert!(rename(&d.join("a"), "A").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_went_with_its_folder_is_passed_over() {
        let ctx = egui::Context::default();
        let d = scratch("along");
        std::fs::create_dir_all(d.join("p/q")).unwrap();
        std::fs::create_dir_all(d.join("to")).unwrap();
        std::fs::write(d.join("p/q/1.jpg"), "1").unwrap();
        std::fs::write(d.join("z.jpg"), "z").unwrap();
        let picked = vec![d.join("p"), d.join("p/q/1.jpg"), d.join("z.jpg")];
        assert_eq!(wait(&transfer(&ctx, picked.clone(), d.join("to"), Conflict::KeepBoth, true)), None);
        assert!(d.join("to/p/q/1.jpg").exists() && d.join("to/z.jpg").exists());
        let there: Vec<PathBuf> = picked.iter().map(|p| d.join("to").join(p.strip_prefix(&d).unwrap())).collect();
        assert_eq!(wait(&trash(&ctx, there)), None);
        assert!(!d.join("to/z.jpg").exists());
        // one that was never there is still said
        assert!(wait(&trash(&ctx, vec![d.join("nothing")])).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_move_not_allowed_leaves_no_second_copy() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let ctx = egui::Context::default();
        let d = scratch("not-allowed");
        std::fs::create_dir_all(d.join("ro")).unwrap();
        std::fs::create_dir_all(d.join("to")).unwrap();
        std::fs::write(d.join("ro/x"), "x").unwrap();
        std::fs::set_permissions(d.join("ro"), std::fs::Permissions::from_mode(0o555)).unwrap();
        assert!(wait(&transfer(&ctx, vec![d.join("ro/x")], d.join("to"), Conflict::KeepBoth, true)).is_some());
        assert!(d.join("ro/x").exists() && !d.join("to/x").exists());
        std::fs::set_permissions(d.join("ro"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn enter_without_typing_changes_no_name() {
        use std::os::unix::ffi::OsStrExt;
        let d = scratch("same-name");
        let odd = d.join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        std::fs::write(&odd, "").unwrap();
        std::fs::write(d.join("end "), "").unwrap();
        assert_eq!(rename(&odd, "caf\u{fffd}.txt").unwrap(), odd);
        assert_eq!(rename(&d.join("end "), "end ").unwrap(), d.join("end "));
        assert!(odd.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn another_file_in_the_trash_isnt_put_back() {
        let d = scratch("reuse");
        let (file, info, origin) = (d.join("files-x.txt"), d.join("x.txt.trashinfo"), d.join("x.txt"));
        let record = |when: &str| format!("[Trash Info]\nPath={}\nDeletionDate={when}\n", origin.display());
        std::fs::write(&file, "mine").unwrap();
        std::fs::write(&info, record("2026-12-01T10:00:00")).unwrap();
        let b = Binned::of((file.clone(), info.clone(), origin.clone()));
        assert_eq!(b.still(), Some(true));
        assert_eq!(Binned::listed(file.clone(), info.clone(), origin.clone(), 5).still(), Some(false), "a list from before");
        assert_eq!(Binned::listed(file.clone(), info.clone(), origin.clone(), parse_iso("2026-12-01T10:00:00")).still(), Some(true));
        // (the same place on the drive even, as ext4 gives it again: its record tells)
        std::fs::write(&file, "another").unwrap();
        std::fs::write(&info, record("2026-12-01T11:00:00")).unwrap();
        let ctx = egui::Context::default();
        let e = wait(&undo(&ctx, Undo::Trashed(vec![b]))).expect("said");
        assert!(e.contains("another thing has its name") && !origin.exists() && file.exists() && info.exists(), "{e}");
        let b = Binned::of((file.clone(), info.clone(), origin.clone()));
        assert_eq!(wait(&undo(&ctx, Undo::Trashed(vec![b]))), None);
        assert_eq!(std::fs::read_to_string(&origin).unwrap(), "another");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a photo turned, then saved over by another app: Undo keeps that one and puts the earlier
    /// one beside it (#834)
    #[test]
    fn undo_of_an_edit_keeps_a_newer_one() {
        let d = scratch("newer");
        let ctx = egui::Context::default();
        let (now, file, info) = (d.join("p.jpg"), d.join("in-trash"), d.join("p.trashinfo"));
        let set = || {
            std::fs::write(&now, "turned").unwrap();
            std::fs::write(&file, "before").unwrap();
            std::fs::write(&info, "record").unwrap();
            Undo::Replaced(vec![Changed::of(now.clone(), (file.clone(), info.clone(), now.clone()))])
        };
        let u = set();
        std::fs::write(&now, "a newer picture").unwrap();
        let e = wait(&undo(&ctx, u)).expect("said");
        assert!(e.contains("p (1).jpg"), "{e}");
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "a newer picture");
        assert_eq!(std::fs::read_to_string(d.join("p (1).jpg")).unwrap(), "before");
        // (the changed one gone: the earlier one comes back under its own name)
        let u = set();
        std::fs::remove_file(&now).unwrap();
        assert_eq!(wait(&undo(&ctx, u)), None);
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "before");
        // (another file under the old one's name in the trash: nothing is done)
        let u = set();
        std::fs::write(&info, "another record").unwrap();
        assert!(wait(&undo(&ctx, u)).unwrap().contains("isn't in the trash"));
        assert_eq!(std::fs::read_to_string(&now).unwrap(), "turned");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Undo of something made leaves it when it changed since: a new folder with things put in
    /// it, a copy replaced by another file (#227)
    #[test]
    fn undo_leaves_what_changed_since_it_was_made() {
        let d = scratch("undo-made");
        let ctx = egui::Context::default();
        std::fs::create_dir(d.join("new folder")).unwrap();
        std::fs::write(d.join("copy.txt"), "copy").unwrap();
        std::fs::write(d.join("plain.txt"), "plain").unwrap();
        let u = Undo::made(vec![d.join("new folder"), d.join("copy.txt"), d.join("plain.txt")]);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(d.join("new folder/work.odt"), "hours of work").unwrap();
        std::fs::remove_file(d.join("copy.txt")).unwrap();
        std::fs::write(d.join("copy.txt"), "another file").unwrap();
        let j = undo(&ctx, u);
        let e = wait(&j);
        assert!(e.unwrap().contains("2 things changed"));
        assert!(d.join("new folder/work.odt").exists());
        assert_eq!(std::fs::read_to_string(d.join("copy.txt")).unwrap(), "another file");
        assert!(!d.join("plain.txt").exists(), "what is as it was made goes");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a Replace in a batch leaves Undo for the new ones (#84); a folder joined keeps its own
    /// rights (#87)
    #[test]
    fn replacing_one_keeps_undo_for_the_new_ones() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("undo-new");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("src/box")).unwrap();
        std::fs::create_dir_all(d.join("dst/box")).unwrap();
        std::fs::write(d.join("src/a.txt"), "new a").unwrap();
        std::fs::write(d.join("dst/a.txt"), "old a").unwrap();
        std::fs::write(d.join("src/b.txt"), "b").unwrap();
        std::fs::write(d.join("src/box/in.txt"), "in").unwrap();
        std::fs::set_permissions(d.join("src/box"), std::fs::Permissions::from_mode(0o777)).unwrap();
        std::fs::set_permissions(d.join("dst/box"), std::fs::Permissions::from_mode(0o700)).unwrap();
        let j = transfer(&ctx, vec![d.join("src/a.txt"), d.join("src/b.txt"), d.join("src/box")], d.join("dst"), Conflict::Replace, false);
        assert_eq!(wait(&j), None);
        assert!(matches!(&*j.undo.lock().unwrap(), Some(Undo::Made(v)) if v.len() == 1 && v[0].0 == d.join("dst/b.txt")), "{:?}", j.undo.lock().unwrap());
        assert_eq!(std::fs::metadata(d.join("dst/box")).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_to_string(d.join("dst/box/in.txt")).unwrap(), "in");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// something else put where a file was while Delete asked: left alone (#225)
    #[test]
    fn delete_leaves_what_replaced_the_one_asked_about() {
        let d = scratch("delete-same");
        let ctx = egui::Context::default();
        std::fs::write(d.join("a.txt"), "a").unwrap();
        std::fs::write(d.join("b.txt"), "b").unwrap();
        let asked: Vec<(PathBuf, Option<Same>)> = ["a.txt", "b.txt"].iter().map(|n| (d.join(n), Same::of(&d.join(n)))).collect();
        // (b.txt is now a folder with things in it)
        std::fs::remove_file(d.join("b.txt")).unwrap();
        std::fs::create_dir(d.join("b.txt")).unwrap();
        std::fs::write(d.join("b.txt/inside"), "x").unwrap();
        let j = delete(&ctx, asked);
        let e = wait(&j);
        assert!(e.unwrap().contains("replaced"));
        assert!(!d.join("a.txt").exists());
        assert!(d.join("b.txt/inside").exists());
        // (only what was deleted is told as gone: what was set on the one left stays (#972))
        assert_eq!(*j.gone.lock().unwrap(), [d.join("a.txt")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// the conflict question answered one by one: each name as it says, the rest copied, and
    /// what it didn't get to kept to try again
    #[test]
    fn each_name_its_own_answer() {
        let d = scratch("each");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("dst")).unwrap();
        for n in ["a.txt", "b.txt", "c.txt", "new.txt"] {
            std::fs::write(d.join("src").join(n), format!("new {n}")).unwrap();
        }
        for n in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(d.join("dst").join(n), format!("old {n}")).unwrap();
        }
        let srcs: Vec<PathBuf> = ["a.txt", "b.txt", "c.txt", "new.txt"].iter().map(|n| d.join("src").join(n)).collect();
        assert_eq!(clashes(&srcs, &d.join("dst")).len(), 3);
        let each: std::collections::HashMap<PathBuf, Conflict> = [(srcs[0].clone(), Conflict::Replace), (srcs[1].clone(), Conflict::Skip), (srcs[2].clone(), Conflict::KeepBoth)].into_iter().collect();
        let j = transfer_each(&ctx, srcs.clone(), d.join("dst"), Conflict::Skip, each, false);
        assert_eq!(wait(&j), None);
        let read = |n: &str| std::fs::read_to_string(d.join("dst").join(n)).unwrap();
        assert_eq!(read("a.txt"), "new a.txt");
        assert_eq!(read("b.txt"), "old b.txt");
        assert_eq!(read("c.txt"), "old c.txt");
        assert_eq!(read("c (1).txt"), "new c.txt");
        assert_eq!(read("new.txt"), "new new.txt");
        // (one was replaced (its old one in the trash): Undo takes back only the new ones (#84))
        assert!(matches!(&*j.undo.lock().unwrap(), Some(Undo::Made(v)) if v.iter().map(|x| x.0.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>() == ["c (1).txt", "new.txt"]));
        assert!(j.left.lock().unwrap().is_empty());
        let r = j.route.lock().unwrap().clone().unwrap();
        assert_eq!((r.dest, r.moving, r.sources.len()), (d.join("dst"), false, 4));

        // (a folder into itself, second of three: the rest from there is left to try again)
        std::fs::create_dir_all(d.join("src/box")).unwrap();
        let srcs = vec![d.join("src/a.txt"), d.join("src/box"), d.join("src/b.txt")];
        let j = transfer(&ctx, srcs.clone(), d.join("src/box"), Conflict::KeepBoth, false);
        assert!(wait(&j).unwrap().contains("into itself"));
        assert_eq!(*j.left.lock().unwrap(), srcs[1..].to_vec());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// the review's ways to lose files: the same folder through a link, a link where things go,
    /// replacing the folder that holds what moves
    #[test]
    fn replacing_never_eats_the_source() {
        let d = scratch("same");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("real/dir")).unwrap();
        std::fs::write(d.join("real/f.txt"), "f").unwrap();
        std::fs::write(d.join("real/dir/g.txt"), "g").unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("alias")).unwrap();
        for moving in [false, true] {
            let e = wait(&transfer(&ctx, vec![d.join("real/f.txt"), d.join("real/dir")], d.join("alias"), Conflict::Replace, moving));
            assert_eq!(e, None);
            assert_eq!(std::fs::read_to_string(d.join("real/f.txt")).unwrap(), "f", "moving {moving}");
            assert_eq!(std::fs::read_to_string(d.join("real/dir/g.txt")).unwrap(), "g", "moving {moving}");
        }
        // (a shared folder's file linked to a secret of yours: joining folders writes beside it, not through it)
        std::fs::write(d.join("secret.txt"), "secret").unwrap();
        std::fs::create_dir_all(d.join("src/proj")).unwrap();
        std::fs::create_dir_all(d.join("dst/proj")).unwrap();
        std::fs::write(d.join("src/proj/notes.txt"), "new").unwrap();
        std::os::unix::fs::symlink(d.join("secret.txt"), d.join("dst/proj/notes.txt")).unwrap();
        std::fs::create_dir_all(d.join("src/proj/sub")).unwrap();
        std::fs::write(d.join("src/proj/sub/x.txt"), "x").unwrap();
        std::fs::create_dir_all(d.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), d.join("dst/proj/sub")).unwrap();
        assert_eq!(wait(&transfer(&ctx, vec![d.join("src/proj")], d.join("dst"), Conflict::Replace, false)), None);
        assert_eq!(std::fs::read_to_string(d.join("secret.txt")).unwrap(), "secret");
        assert_eq!(std::fs::read_to_string(d.join("dst/proj/notes.txt")).unwrap(), "new");
        assert!(!d.join("elsewhere/x.txt").exists(), "a linked folder there isn't gone into");
        assert!(d.join("dst/proj/sub/x.txt").is_file());
        // (moving b/b up next to b, replacing b: refused, b/b kept)
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/b"), "inner").unwrap();
        assert!(wait(&transfer(&ctx, vec![d.join("a/b/b")], d.join("a"), Conflict::Replace, true)).is_some());
        assert_eq!(std::fs::read_to_string(d.join("a/b/b")).unwrap(), "inner");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a drive's trash only when it's really yours: a planted one whose files folder is a link isn't
    #[test]
    fn planted_trash_is_not_used() {
        let d = scratch("trash");
        let t = d.join(format!(".Trash-{}", uid()));
        std::fs::create_dir_all(t.join("info")).unwrap();
        std::fs::create_dir_all(d.join("home")).unwrap();
        std::os::unix::fs::symlink(d.join("home"), t.join("files")).unwrap();
        assert!(!trash_mine(&t), "files is a link");
        std::fs::remove_file(t.join("files")).unwrap();
        std::fs::create_dir(t.join("files")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        for x in [&t, &t.join("files"), &t.join("info")] { std::fs::set_permissions(x, std::fs::Permissions::from_mode(0o700)).unwrap(); }
        assert!(trash_mine(&t));
        std::fs::set_permissions(t.join("info"), std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!trash_mine(&t), "others may write in it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rights_change_everything_inside_but_no_link_target() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("rights");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("t/sub")).unwrap();
        std::fs::write(d.join("t/a.txt"), "a").unwrap();
        std::fs::write(d.join("t/sub/b.txt"), "b").unwrap();
        std::fs::write(d.join("outside.txt"), "o").unwrap();
        std::fs::set_permissions(d.join("outside.txt"), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(d.join("outside.txt"), d.join("t/link")).unwrap();
        assert_eq!(wait(&set_rights(&ctx, vec![d.join("t")], 0o644, 0o755, false)), None);
        let mode = |p: &str| std::fs::symlink_metadata(d.join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("t/a.txt"), mode("t/sub/b.txt"), mode("t/sub")), (0o644, 0o644, 0o755));
        assert_eq!(mode("outside.txt"), 0o600, "what a link points to isn't changed");
        // (rights that shut you out: what is inside changed first, not left as it was (#494))
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(wait(&set_rights(&ctx, vec![d.join("t")], 0o600, 0o300, false)), None);
            std::fs::set_permissions(d.join("t"), std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(d.join("t/sub"), std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!((mode("t/a.txt"), mode("t/sub/b.txt")), (0o600, 0o600));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_move_can_be_undone() {
        let d = scratch("move");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::write(d.join("a/x.txt"), "x").unwrap();
        let j = transfer(&ctx, vec![d.join("a/x.txt")], d.join("b"), Conflict::KeepBoth, true);
        assert_eq!(wait(&j), None);
        assert!(d.join("b/x.txt").exists() && !d.join("a/x.txt").exists());
        let u = j.undo.lock().unwrap().clone().unwrap();
        assert_eq!(wait(&undo(&ctx, u)), None);
        assert!(d.join("a/x.txt").exists() && !d.join("b/x.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn renames_never_write_over() {
        let d = scratch("rename");
        std::fs::write(d.join("a.txt"), "a").unwrap();
        std::fs::write(d.join("b.txt"), "b").unwrap();
        assert!(rename(&d.join("a.txt"), "b.txt").is_err());
        assert!(rename(&d.join("a.txt"), "x/y").is_err());
        assert!(rename(&d.join("a.txt"), "  ").is_err());
        assert_eq!(rename(&d.join("a.txt"), "c.txt").unwrap(), d.join("c.txt"));
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "b");
        assert_eq!(new_folder(&d, "New folder").unwrap(), d.join("New folder"));
        assert_eq!(new_folder(&d, "New folder").unwrap(), d.join("New folder (1)"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stop ends the program and what it started (tar's packer, a script's ffmpeg), and the job
    /// with them: only the program itself was told, the rest went on with the pipe open and the
    /// job waited for it (#58)
    #[test]
    fn stopping_a_job_ends_everything_its_program_started() {
        let ctx = egui::Context::default();
        let j = spawn("t", &ctx, |job| run(job, std::process::Command::new("sh").args(["-c", "sleep 47.319 & wait"]), |_| {}));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let t = std::time::Instant::now();
        j.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&j), None);
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "took {:?}", t.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!std::process::Command::new("pgrep").args(["-f", "sleep 47.319"]).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success()), "what it started went on");
    }

    /// one that ignores being asked is ended three seconds later
    #[test]
    fn a_program_that_will_not_stop_is_ended() {
        let ctx = egui::Context::default();
        let j = spawn("t", &ctx, |job| run(job, std::process::Command::new("sh").args(["-c", "trap '' TERM; sleep 48.427 & wait; sleep 48.427"]), |_| {}));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let t = std::time::Instant::now();
        j.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&j), None);
        assert!(t.elapsed() >= std::time::Duration::from_secs(2) && t.elapsed() < std::time::Duration::from_secs(8), "took {:?}", t.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!std::process::Command::new("pgrep").args(["-f", "sleep 48.427"]).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success()));
    }

    #[test]
    fn the_undo_list_is_kept_short_by_what_it_holds() {
        let small = || Undo::Moved(vec![(PathBuf::from("a"), PathBuf::from("b"))]);
        let big = |n: usize| Undo::Renamed((0..n).map(|i| (PathBuf::from(format!("a{i}")), PathBuf::from(format!("b{i}")))).collect());
        let mut l: Vec<Undo> = (0..40).map(|_| small()).collect();
        trim_undo(&mut l);
        assert_eq!(l.len(), 30);
        let mut l = vec![small(), big(150_000), small(), big(150_000)];
        trim_undo(&mut l);
        assert_eq!(l.iter().map(Undo::weight).collect::<Vec<_>>(), vec![1, 150_000]);
        // (the newest stays, however big)
        let mut l = vec![small(), big(300_000)];
        trim_undo(&mut l);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].weight(), 300_000);
    }

    #[test]
    fn a_stopped_copy_leaves_no_half_file() {
        let d = scratch("stop");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("to")).unwrap();
        std::fs::write(d.join("big.bin"), vec![7u8; 3 << 20]).unwrap();
        let j = spawn("t", &ctx, {
            let d = d.clone();
            move |job| {
                job.cancel.store(true, Ordering::Relaxed);
                copy_file(&d.join("big.bin"), &d.join("to/big.bin"), job).map(|_| ())
            }
        });
        assert_eq!(wait(&j), None, "stopping is not an error to show");
        assert!(!d.join("to/big.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a file of `mb` MiB, each MiB its own byte (a copy that mixed its pieces up would show)
    fn big(p: &Path, mb: usize) {
        let mut v = Vec::with_capacity(mb << 20);
        for k in 0..mb {
            v.extend(std::iter::repeat_n(k as u8 + 1, 1 << 20));
        }
        std::fs::write(p, v).unwrap();
    }

    #[test]
    fn a_copy_shared_on_the_drive_is_whole_and_its_own() {
        let d = scratch("clone");
        let ctx = egui::Context::default();
        big(&d.join("a.bin"), 5);
        {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(d.join("a.bin")).unwrap().write_all(b"odd end").unwrap();
        }
        let whole = std::fs::read(d.join("a.bin")).unwrap();
        let j = spawn("t", &ctx, {
            let d = d.clone();
            move |job| copy_file(&d.join("a.bin"), &d.join("b.bin"), job).map(|_| ())
        });
        assert_eq!(wait(&j), None);
        assert!(std::fs::read(d.join("b.bin")).unwrap() == whole);
        // (shared or read and written: all of it counted)
        assert_eq!(j.done.load(Ordering::Relaxed), whole.len() as u64);
        // (changing one leaves the other as it was)
        std::fs::write(d.join("a.bin"), b"changed").unwrap();
        assert!(std::fs::read(d.join("b.bin")).unwrap() == whole);
        let (f, g) = (std::fs::File::open(d.join("b.bin")).unwrap(), std::fs::File::create(d.join("c.bin")).unwrap());
        eprintln!("this drive shares data between copies: {}", clone_file(&f, &g));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a copy of `from` into `to`, held to `limit` bytes a second so it can be looked at on its way
    fn slow_copy(ctx: &egui::Context, from: PathBuf, to: PathBuf, limit: u64) -> JobRef {
        spawn("t", ctx, move |job| {
            job.limit.store(limit, Ordering::Relaxed);
            job.count_in(Unit::Bytes);
            let (bytes, files, _) = measure(std::slice::from_ref(&from), &job.cancel);
            job.total.store(bytes, Ordering::Relaxed);
            job.items.store(files, Ordering::Relaxed);
            copy_tree(&from, &to, job)
        })
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..4000 {
            if ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("never happened: {what}");
    }

    #[test]
    fn a_big_file_is_copied_in_pieces_each_counted() {
        let d = scratch("pieces");
        let ctx = egui::Context::default();
        big(&d.join("big.bin"), 8);
        let j = slow_copy(&ctx, d.join("big.bin"), d.join("copy.bin"), 40 << 20);
        // (seen on its way: more than once between nothing and all of it, never past what is written)
        let mut seen = std::collections::BTreeSet::new();
        until("the copy ended", || {
            let done = j.done.load(Ordering::Relaxed);
            let there = std::fs::metadata(d.join("copy.bin")).map(|m| m.len()).unwrap_or(0);
            assert!(done <= there + CHUNK as u64 && done % CHUNK as u64 == 0, "{done} counted, {there} written");
            seen.insert(done);
            j.finished.load(Ordering::SeqCst)
        });
        assert_eq!(wait(&j), None);
        let total = 8u64 << 20;
        assert!(seen.iter().filter(|n| **n > 0 && **n < total).count() >= 3, "{seen:?}");
        assert_eq!((j.done.load(Ordering::Relaxed), j.total.load(Ordering::Relaxed), j.fraction()), (total, total, Some(1.0)));
        assert_eq!((j.items.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed)), (1, 1));
        assert!(std::fs::read(d.join("copy.bin")).unwrap() == std::fs::read(d.join("big.bin")).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pause_holds_a_copy_where_it_is_and_resume_finishes_it() {
        let d = scratch("pause");
        let ctx = egui::Context::default();
        big(&d.join("big.bin"), 8);
        let j = slow_copy(&ctx, d.join("big.bin"), d.join("copy.bin"), 40 << 20);
        until("a part of it was copied", || j.done.load(Ordering::Relaxed) >= 2 << 20);
        j.paused.store(true, Ordering::Relaxed);
        // (the piece it was on is written out; then nothing more)
        std::thread::sleep(std::time::Duration::from_millis(200));
        let held_at = j.done.load(Ordering::Relaxed);
        assert!(held_at < 8 << 20, "held before the end");
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert_eq!(j.done.load(Ordering::Relaxed), held_at, "nothing is copied while it is paused");
        assert_eq!(std::fs::metadata(d.join("copy.bin")).unwrap().len(), held_at);
        assert!(!j.finished.load(Ordering::SeqCst));
        // (the time it was held doesn't count as time it ran: the speed stays honest)
        assert!(j.held_ms.load(Ordering::Relaxed) >= 300 && j.ran() < j.started.elapsed().as_secs_f64() - 0.3);
        j.paused.store(false, Ordering::Relaxed);
        assert_eq!(wait(&j), None);
        assert!(std::fs::read(d.join("copy.bin")).unwrap() == std::fs::read(d.join("big.bin")).unwrap(), "whole, and in order");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_cancelled_part_way_leaves_no_half_file() {
        let d = scratch("cancel");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("from/sub")).unwrap();
        std::fs::write(d.join("from/a.txt"), "a").unwrap();
        big(&d.join("from/sub/big.bin"), 8);
        std::fs::create_dir_all(d.join("to")).unwrap();
        // (a folder: the small file first or the big one, as the drive lists them)
        let j = slow_copy(&ctx, d.join("from"), d.join("to/from"), 40 << 20);
        until("a part of the big file was copied", || j.done.load(Ordering::Relaxed) >= 3 << 20);
        assert!(d.join("to/from/sub/big.bin").exists(), "being written");
        j.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&j), None, "stopping is not an error to show");
        assert!(!d.join("to/from/sub/big.bin").exists(), "the half-written file is gone");
        let left: Vec<String> = std::fs::read_dir(d.join("to/from/sub")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(left.is_empty(), "nothing else left behind: {left:?}");
        assert_eq!(std::fs::metadata(d.join("from/sub/big.bin")).unwrap().len(), 8 << 20, "the one copied from is whole");
        // (a paused one is cancelled all the same)
        let j = slow_copy(&ctx, d.join("from/sub/big.bin"), d.join("to/big.bin"), 40 << 20);
        until("a part of it was copied", || j.done.load(Ordering::Relaxed) >= 2 << 20);
        j.paused.store(true, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(150));
        j.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&j), None);
        assert!(!d.join("to/big.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// (needs a folder on another drive than the temporary files: STRATA_TEST_OTHER_DRIVE)
    #[test]
    fn a_move_to_another_drive_cancelled_part_way_is_as_if_never_started() {
        let Some(other) = std::env::var_os("STRATA_TEST_OTHER_DRIVE").map(PathBuf::from) else { return };
        let d = scratch("xmove");
        let other = other.join(format!("strata-ops-xmove-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&other);
        std::fs::create_dir_all(&other).unwrap();
        assert_ne!(std::fs::metadata(&d).unwrap().dev(), std::fs::metadata(&other).unwrap().dev(), "STRATA_TEST_OTHER_DRIVE is on the same drive");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("album")).unwrap();
        for n in ["a.bin", "b.bin", "c.bin"] {
            big(&d.join("album").join(n), 4);
        }
        std::fs::write(d.join("small.txt"), "s").unwrap();
        LIMIT.store(40 << 20, Ordering::Relaxed);
        let j = transfer(&ctx, vec![d.join("small.txt"), d.join("album")], other.clone(), Conflict::KeepBoth, true);
        LIMIT.store(0, Ordering::Relaxed);
        // (bytes, not things: 12 MiB and a byte, 4 files)
        until("it was counted", || j.total.load(Ordering::Relaxed) > 0);
        assert_eq!((j.total.load(Ordering::Relaxed), j.items.load(Ordering::Relaxed), j.unit()), ((12 << 20) + 1, 4, Unit::Bytes));
        until("half the album was copied", || j.done.load(Ordering::Relaxed) >= 6 << 20);
        j.cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&j), None);
        // (the one moved whole stays moved; the album is all still where it was, none of it there)
        assert!(other.join("small.txt").exists() && !d.join("small.txt").exists());
        assert!(!other.join("album").exists(), "no half of the album at the other end");
        for n in ["a.bin", "b.bin", "c.bin"] {
            assert_eq!(std::fs::metadata(d.join("album").join(n)).unwrap().len(), 4 << 20);
        }
        assert_eq!(*j.left.lock().unwrap(), vec![d.join("album")], "what to try again");
        // (and Undo brings the moved one back)
        let u = j.undo.lock().unwrap().clone().unwrap();
        assert_eq!(wait(&undo(&ctx, u)), None);
        assert!(d.join("small.txt").exists() && !other.join("small.txt").exists());
        // (not stopped: all of it goes, every byte and file counted)
        let j = transfer(&ctx, vec![d.join("small.txt"), d.join("album")], other.clone(), Conflict::KeepBoth, true);
        assert_eq!(wait(&j), None);
        assert_eq!((j.done.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed)), ((12 << 20) + 1, 4));
        assert!(!d.join("album").exists() && other.join("album/c.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_move_within_a_drive_is_a_rename_with_nothing_to_copy() {
        let d = scratch("rename-move");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("from/album")).unwrap();
        std::fs::create_dir_all(d.join("to")).unwrap();
        big(&d.join("from/album/a.bin"), 2);
        std::fs::write(d.join("from/x.txt"), "x").unwrap();
        let j = transfer(&ctx, vec![d.join("from/album"), d.join("from/x.txt")], d.join("to"), Conflict::KeepBoth, true);
        assert_eq!(wait(&j), None);
        // (no bytes to count; the two things given their new place)
        assert_eq!((j.total.load(Ordering::Relaxed), j.done.load(Ordering::Relaxed)), (0, 0));
        assert_eq!((j.items.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed), j.fraction()), (2, 2, Some(1.0)));
        assert!(d.join("to/album/a.bin").exists() && d.join("to/x.txt").exists() && !d.join("from/album").exists());
        assert!(j.started.elapsed().as_secs_f64() < 1.0, "over before the progress window would show");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn deleting_counts_every_file_and_can_be_paused_and_stopped_inside_a_folder() {
        let d = scratch("delete");
        let ctx = egui::Context::default();
        std::fs::create_dir_all(d.join("big/sub")).unwrap();
        std::fs::create_dir_all(d.join("elsewhere")).unwrap();
        std::fs::write(d.join("elsewhere/keep.txt"), "k").unwrap();
        for k in 0..300 {
            std::fs::write(d.join(if k % 2 == 0 { "big" } else { "big/sub" }).join(format!("f{k}.txt")), "x").unwrap();
        }
        // (a link to a folder somewhere else: the link goes, what it points at stays)
        std::os::unix::fs::symlink(d.join("elsewhere"), d.join("big/link")).unwrap();
        std::fs::write(d.join("one.txt"), "1").unwrap();
        let paths = vec![d.join("big"), d.join("one.txt")];
        let same = paths.iter().map(|p| Same::of(p)).collect::<Vec<_>>();
        let j = delete(&ctx, paths.into_iter().zip(same).collect());
        assert_eq!(wait(&j), None);
        assert!(!d.join("big").exists() && !d.join("one.txt").exists());
        assert_eq!(std::fs::read_to_string(d.join("elsewhere/keep.txt")).unwrap(), "k");
        // (302 files (the link is one), 2 folders)
        assert_eq!((j.items.load(Ordering::Relaxed), j.items_done.load(Ordering::Relaxed)), (302, 302));
        assert_eq!((j.total.load(Ordering::Relaxed), j.done.load(Ordering::Relaxed), j.unit()), (304, 304, Unit::Items));
        // (stopped inside a folder: what is gone is gone, the rest and the folder stay)
        std::fs::create_dir_all(d.join("more")).unwrap();
        for k in 0..200 {
            std::fs::write(d.join("more").join(format!("f{k}.txt")), "x").unwrap();
        }
        let j = spawn("t", &ctx, {
            let d = d.clone();
            move |job| {
                let r = std::thread::scope(|s| {
                    s.spawn(|| {
                        while job.done.load(Ordering::Relaxed) < 50 {
                            std::thread::yield_now();
                        }
                        job.cancel.store(true, Ordering::Relaxed);
                    });
                    remove_counting(&d.join("more"), job)
                });
                assert!(r.is_err());
                r
            }
        });
        assert_eq!(wait(&j), None);
        let left = std::fs::read_dir(d.join("more")).unwrap().count();
        assert!(left > 0 && left <= 150, "{left} left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_the_progress_window_says_a_job_is() {
        let ctx = egui::Context::default();
        let job = |what: What, files: u64| {
            let j = spawn("Its own title", &ctx, |_| Ok(()));
            wait(&j);
            *j.what.lock().unwrap() = Some(what);
            j.items.store(files, Ordering::Relaxed);
            j.headline()
        };
        let p = |s: &str| PathBuf::from(s);
        let many = [p("/a/Downloads/one"), p("/a/Downloads/two"), p("/a/Downloads/three")];
        assert_eq!(job(What::new("Moving", &many, Some(&p("/b/Videos"))), 1204), "Moving 1,204 items from Downloads to Videos");
        assert_eq!(job(What::new("Moving", &many, Some(&p("/b/Videos"))), 0), "Moving 3 items from Downloads to Videos", "before they are counted");
        assert_eq!(job(What::new("Copying", &many[..1], Some(&p("/b/Videos"))), 1), "Copying “one” from Downloads to Videos");
        assert_eq!(job(What::new("Copying", &many[..1], Some(&p("/b/Videos"))), 40), "Copying 40 items from Downloads to Videos", "a folder: what is in it");
        assert_eq!(job(What::new("Copying", &many[..1], Some(&p("/a/Downloads"))), 1), "Copying “one” in Downloads");
        assert_eq!(job(What::new("Deleting", &many, None), 9), "Deleting 9 items from Downloads");
        assert_eq!(job(What::new("Extracting", &[p("/a/Downloads/papers.zip")], Some(&p("/a/Downloads"))), 0), "Extracting “papers.zip” in Downloads");
        assert_eq!(job(What::said("Converting 5 files to MP3", Some(&p("/a/Music"))), 5), "Converting 5 files to MP3 in Music");
        // (not file work the window shows by itself: its own title)
        let j = spawn("Its own title", &ctx, |_| Ok(()));
        assert_eq!(j.headline(), "Its own title");
    }

    #[test]
    fn dates_in_trash_records() {
        let t = util::now();
        assert!((parse_iso(&util::iso_time(t)) - t).abs() <= 1);
        assert_eq!(parse_iso("garbage"), 0);
    }
}
