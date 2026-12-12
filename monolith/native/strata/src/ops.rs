//! Work on files: copying, moving, the trash, deleting, renaming. Anything that can take a while
//! is a job on its own thread, with how far it is, a way to stop it, and (for what can be taken
//! back) how to undo it. Nothing is ever written over unless that was the answer to a question.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::dir::Entry;
use crate::util;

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
    pub undo: Mutex<Option<Undo>>,
}

pub type JobRef = Arc<Job>;

#[derive(Clone, Debug)]
pub enum Undo {
    /// moved or renamed: (where it is now, where it was)
    Moved(Vec<(PathBuf, PathBuf)>),
    /// put in the trash: (the file in the trash, its record, where it was)
    Trashed(Vec<(PathBuf, PathBuf, PathBuf)>),
    /// made (copies, new folders, converted files): taken back by putting them in the trash
    Made(Vec<PathBuf>),
    /// many renamed at once: (where it is now, where it was); taken back the same way, so
    /// names that were swapped round swap back
    Renamed(Vec<(PathBuf, PathBuf)>),
}

impl Undo {
    pub fn redo_says(&self) -> String {
        match self {
            // (what was put back, to go to the trash again)
            Undo::Made(_) => "Redo (to the trash)".into(),
            Undo::Trashed(_) => "Redo (put back)".into(),
            _ => self.says().replacen("Undo", "Redo", 1),
        }
    }

    pub fn says(&self) -> String {
        match self {
            Undo::Moved(v) if v.len() == 1 && v[0].0.parent() == v[0].1.parent() => "Undo rename".into(),
            Undo::Moved(_) => "Undo move".into(),
            Undo::Trashed(_) => "Undo move to trash".into(),
            Undo::Made(_) => "Undo (to the trash)".into(),
            Undo::Renamed(_) => "Undo rename".into(),
        }
    }
}

impl Job {
    pub fn fraction(&self) -> Option<f32> {
        let t = self.total.load(Ordering::Relaxed);
        (t > 0).then(|| (self.done.load(Ordering::Relaxed) as f32 / t as f32).clamp(0.0, 1.0))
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
                return Err("Stopped".into());
            }
            if !self.paused.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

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
        undo: Mutex::new(None),
    });
    let (j, ctx) = (job.clone(), ctx.clone());
    std::thread::spawn(move || {
        if let Err(e) = work(&j) {
            if !(j.stopped() && e == "Stopped") {
                *j.error.lock().unwrap() = Some(e);
            }
        }
        j.finished.store(true, Ordering::SeqCst);
        ctx.request_repaint();
    });
    job
}

fn say(e: std::io::Error, what: &str, path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned());
    let why = match e.kind() {
        std::io::ErrorKind::PermissionDenied => "you aren't allowed to".to_string(),
        std::io::ErrorKind::NotFound => "it is gone".to_string(),
        std::io::ErrorKind::StorageFull => "the drive is full".to_string(),
        std::io::ErrorKind::ReadOnlyFilesystem => "the drive can't be written to".to_string(),
        _ => e.to_string(),
    };
    format!("Couldn't {what} “{name}”: {why}")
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
    fn walk(p: &Path, stop: &AtomicBool) -> u64 {
        if stop.load(Ordering::Relaxed) {
            return 0;
        }
        let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
        if m.is_dir() {
            std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| walk(&e.path(), stop)).sum()).unwrap_or(0)
        } else {
            m.len()
        }
    }
    paths.iter().map(|p| walk(p, stop)).sum()
}

/// the names in `sources` that `dest` has already (the question to ask before a copy or move)
pub fn conflicts(sources: &[PathBuf], dest: &Path) -> Vec<String> {
    sources.iter().filter(|s| s.parent() != Some(dest)).filter_map(|s| s.file_name()).filter(|n| std::fs::symlink_metadata(dest.join(n)).is_ok()).map(|n| n.to_string_lossy().into_owned()).collect()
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

fn copy_file(src: &Path, dst: &Path, job: &Job) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut from = std::fs::File::open(src).map_err(|e| say(e, "read", src))?;
    let meta = from.metadata().map_err(|e| say(e, "read", src))?;
    // (a link where it goes (replacing, joining folders): the link is replaced, not written through.
    // A shared folder's "notes.txt" linked to your ~/.bashrc had it written over)
    if std::fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(dst).map_err(|e| say(e, "replace", dst))?;
    }
    if same_thing(src, dst) {
        return Err(format!("“{}” is the very file it would replace", dst.display()));
    }
    // (made private, its own rights given once it's all there: a 0600 file was readable by others
    // while it was copied)
    let mut to = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(dst).map_err(|e| say(e, "write", dst))?;
    let mut buf = vec![0u8; 1 << 20];
    let r = (|| -> Result<(), String> {
        loop {
            job.check_stop()?;
            let n = from.read(&mut buf).map_err(|e| say(e, "read", src))?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n]).map_err(|e| say(e, "write", dst))?;
            job.done.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(())
    })();
    if r.is_err() {
        drop(to);
        let _ = std::fs::remove_file(dst);
        return r;
    }
    // (as the administrator: no setuid or setgid copies (a stick's program made root's))
    let keep = if unsafe { libc::geteuid() } == 0 { 0o1777 } else { 0o7777 };
    let _ = to.set_permissions(std::fs::Permissions::from_mode(meta.permissions().mode() & keep));
    if let Ok(t) = meta.modified() {
        let _ = to.set_modified(t);
    }
    Ok(())
}

/// one thing copied, whatever it is (a link stays a link; a folder is gone through)
fn copy_tree(src: &Path, dst: &Path, job: &Job) -> Result<(), String> {
    job.check_stop()?;
    let m = std::fs::symlink_metadata(src).map_err(|e| say(e, "read", src))?;
    if m.file_type().is_symlink() {
        let target = std::fs::read_link(src).map_err(|e| say(e, "read", src))?;
        let _ = std::fs::remove_file(dst);
        std::os::unix::fs::symlink(target, dst).map_err(|e| say(e, "make", dst))?;
    } else if m.is_dir() {
        // (joining folders: a link there to a folder somewhere else is replaced, not gone into)
        match std::fs::symlink_metadata(dst) {
            Ok(d) if d.file_type().is_symlink() => {
                std::fs::remove_file(dst).map_err(|e| say(e, "replace", dst))?;
                std::fs::create_dir(dst).map_err(|e| say(e, "make", dst))?;
            }
            Ok(d) if d.is_dir() => {}
            _ => std::fs::create_dir(dst).map_err(|e| say(e, "make", dst))?,
        }
        for e in std::fs::read_dir(src).map_err(|e| say(e, "read", src))?.flatten() {
            copy_tree(&e.path(), &dst.join(e.file_name()), job)?;
        }
        let _ = std::fs::set_permissions(dst, m.permissions());
    } else if m.is_file() {
        job.note(&src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        copy_file(src, dst, job)?;
    }
    // (pipes, sockets and devices are not copied)
    Ok(())
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Copies (or moves) things into a folder. A name the folder has already is handled as `policy`
/// says; copying something into the folder it is in always keeps both.
pub fn transfer(ctx: &egui::Context, sources: Vec<PathBuf>, dest: PathBuf, policy: Conflict, moving: bool) -> JobRef {
    let n = sources.len();
    let what = if moving { "Moving" } else { "Copying" };
    let title = if n == 1 { format!("{what} “{}”", sources[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) } else { format!("{what} {n} things") };
    spawn(title, ctx, move |job| {
        // (a move within one drive is instant: only what must be copied is counted)
        let dest_dev = std::fs::metadata(&dest).map(|m| m.dev()).ok();
        let need: Vec<PathBuf> = sources.iter().filter(|s| !moving || std::fs::symlink_metadata(s).map(|m| m.dev()).ok() != dest_dev).cloned().collect();
        job.total.store(total_size(&need, &job.cancel), Ordering::Relaxed);
        let mut moved = Vec::new();
        let mut made = Vec::new();
        let r = (|| -> Result<(), String> {
            for src in &sources {
                job.check_stop()?;
                let Some(name) = src.file_name() else { continue };
                let name = name.to_string_lossy().into_owned();
                // (the same folder reached another way (a link, a bind mount) is the same folder: a
                // Replace there deleted the very thing copied, or joined a folder with itself and
                // emptied every file in it)
                let same_folder = src.parent() == Some(dest.as_path()) || src.parent().is_some_and(|p| same_thing(p, &dest));
                if moving && same_folder {
                    continue;
                }
                let is_dir = std::fs::symlink_metadata(src).is_ok_and(|m| m.is_dir());
                if is_dir && (dest.starts_with(src) || real(&dest).starts_with(real(src))) {
                    return Err(format!("“{name}” can't go into itself"));
                }
                let mut target = dest.join(&name);
                let exists = std::fs::symlink_metadata(&target).is_ok();
                // (replacing a folder that holds what's going there: it went with it)
                if exists && policy == Conflict::Replace && !same_folder && real(src).starts_with(real(&target)) {
                    return Err(format!("“{name}” there holds what you're putting there: not replaced"));
                }
                let mut merge = false;
                if exists {
                    match if same_folder { Conflict::KeepBoth } else { policy } {
                        Conflict::Skip => continue,
                        Conflict::KeepBoth => target = util::unique(&dest, &name),
                        Conflict::Replace => {
                            // (a folder onto a folder: its things join the ones there)
                            merge = target.is_dir() && src.is_dir() && !std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink());
                            if !merge {
                                remove_any(&target).map_err(|e| say(e, "replace", &target))?;
                            }
                        }
                    }
                }
                job.note(&name);
                if moving && !merge && std::fs::rename(src, &target).is_ok() {
                    moved.push((target.clone(), src.clone()));
                    made.push(target);
                    continue;
                }
                copy_tree(src, &target, job)?;
                if moving {
                    remove_any(src).map_err(|e| say(e, "remove", src))?;
                } else if !exists || same_folder || policy == Conflict::KeepBoth {
                    // (only what is wholly new can be taken back)
                }
                made.push(target);
            }
            Ok(())
        })();
        if moving {
            if !moved.is_empty() {
                *job.undo.lock().unwrap() = Some(Undo::Moved(moved));
            }
        } else if !made.is_empty() && policy != Conflict::Replace {
            *job.undo.lock().unwrap() = Some(Undo::Made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    })
}

/// a copy of each beside it: "name (copy).ext", "name (copy 2).ext"…
pub fn duplicate(ctx: &egui::Context, paths: Vec<PathBuf>) -> JobRef {
    let n = paths.len();
    let title = if n == 1 { format!("Making a copy of “{}”", paths[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) } else { format!("Making copies of {n} things") };
    spawn(title, ctx, move |job| {
        job.total.store(total_size(&paths, &job.cancel), Ordering::Relaxed);
        let mut made = Vec::new();
        let r = (|| -> Result<(), String> {
            for src in &paths {
                job.check_stop()?;
                let (Some(dir), Some(name)) = (src.parent(), src.file_name()) else { continue };
                let target = copy_name(dir, &name.to_string_lossy());
                job.note(&name.to_string_lossy());
                copy_tree(src, &target, job)?;
                made.push(target);
            }
            Ok(())
        })();
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::Made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        r
    })
}

/// links to these, made in `dest` ("Link to name"); a relative link when it is beside its thing
pub fn make_links(sources: &[PathBuf], dest: &Path) -> Result<Vec<PathBuf>, String> {
    let mut made = Vec::new();
    for src in sources {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        let target = if src.parent() == Some(dest) { PathBuf::from(&name) } else { src.clone() };
        let at = util::unique(dest, &if src.parent() == Some(dest) { format!("Link to {name}") } else { name.clone() });
        std::os::unix::fs::symlink(&target, &at).map_err(|e| say(e, "make a link to", src))?;
        made.push(at);
    }
    Ok(made)
}

/// a new file from a template (~/Templates): a copy, named as it is (a free name)
pub fn from_template(template: &Path, dest: &Path) -> Result<PathBuf, String> {
    let name = template.file_name().ok_or("No name")?.to_string_lossy().into_owned();
    let at = util::unique(dest, &name);
    if template.is_dir() {
        let job = Job { id: 0, title: String::new(), done: AtomicU64::new(0), total: AtomicU64::new(0), cancel: AtomicBool::new(false), paused: AtomicBool::new(false), finished: AtomicBool::new(false), note: Mutex::new(String::new()), error: Mutex::new(None), made: Mutex::new(Vec::new()), undo: Mutex::new(None) };
        copy_tree(template, &at, &job)?;
    } else {
        std::fs::copy(template, &at).map_err(|e| say(e, "copy", template))?;
    }
    Ok(at)
}

/// the rights on these, and on everything inside the folders among them: `files` for files,
/// `dirs` for folders (read, write, open bits as chmod has them; a file's "run" bit kept as it was
/// unless `files` says)
pub fn set_rights(ctx: &egui::Context, paths: Vec<PathBuf>, files: u32, dirs: u32, keep_run: bool) -> JobRef {
    spawn("Changing the rights", ctx, move |job| {
        use std::os::unix::fs::PermissionsExt;
        // (never through a link: one checked, then swapped in for a folder while the walk went on, had
        // the change land where it pointed (as the administrator: /etc). Each folder held open and
        // gone into through its handle, each change made with no link followed)
        fn walk(p: &Path, files: u32, dirs: u32, keep_run: bool, job: &Job, errors: &mut u32) -> Result<(), String> {
            use std::os::unix::ffi::OsStrExt;
            job.check_stop()?;
            let Ok(m) = std::fs::symlink_metadata(p) else { return Ok(()) };
            if m.file_type().is_symlink() {
                return Ok(());
            }
            let old = m.permissions().mode();
            let new = if m.is_dir() { dirs } else if keep_run { (files & !0o111) | (old & 0o111) } else { files };
            let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return Ok(()) };
            if unsafe { libc::fchmodat(libc::AT_FDCWD, c.as_ptr(), (old & !0o777) | (new & 0o777), libc::AT_SYMLINK_NOFOLLOW) } != 0 {
                *errors += 1;
            }
            if m.is_dir() {
                let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
                if fd >= 0 {
                    let mut st: libc::stat = unsafe { std::mem::zeroed() };
                    // (the very folder looked at, not one put there since)
                    if unsafe { libc::fstat(fd, &mut st) } == 0 && st.st_ino == m.ino() && st.st_dev == m.dev() {
                        let held = PathBuf::from(format!("/proc/self/fd/{fd}"));
                        if let Ok(rd) = std::fs::read_dir(&held) {
                            for e in rd.flatten() {
                                walk(&held.join(e.file_name()), files, dirs, keep_run, job, errors)?;
                            }
                        }
                    }
                    unsafe { libc::close(fd) };
                }
            }
            job.done.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        let mut errors = 0;
        for p in &paths {
            walk(p, files, dirs, keep_run, job, &mut errors)?;
        }
        if errors > 0 {
            return Err(format!("{errors} of them couldn't be changed: they aren't yours"));
        }
        Ok(())
    })
}

/// a free name for a copy in `dir`
pub fn copy_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = util::split_ext(name);
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    for n in 1..10_000 {
        let cand = if n == 1 { format!("{stem} (copy){dot}") } else { format!("{stem} (copy {n}){dot}") };
        let p = dir.join(cand);
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    util::unique(dir, name)
}

/// deleted for good
pub fn delete(ctx: &egui::Context, paths: Vec<PathBuf>) -> JobRef {
    let n = paths.len();
    spawn(if n == 1 { "Deleting".to_string() } else { format!("Deleting {n} things") }, ctx, move |job| {
        job.total.store(n as u64, Ordering::Relaxed);
        for p in &paths {
            job.check_stop()?;
            job.note(&p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            remove_any(p).map_err(|e| say(e, "delete", p))?;
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    })
}

/// a new name for something, in the folder it is in; never onto a name that is taken
pub fn rename(from: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("A name can't be empty".into());
    }
    if new_name.contains('/') || new_name == "." || new_name == ".." {
        return Err("A name can't have a / in it".into());
    }
    let to = from.parent().ok_or("No folder")?.join(new_name);
    if to == from {
        return Ok(to);
    }
    if std::fs::symlink_metadata(&to).is_ok() {
        return Err(format!("There is a “{new_name}” here already"));
    }
    std::fs::rename(from, &to).map_err(|e| say(e, "rename", from))?;
    Ok(to)
}

pub fn new_folder(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = util::unique(dir, name);
    std::fs::create_dir(&p).map_err(|e| say(e, "make", &p))?;
    Ok(p)
}

pub fn new_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = util::unique(dir, name);
    std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| say(e, "make", &p))?;
    Ok(p)
}

// ---- the trash (the freedesktop one every file manager shares) ---------------------------------

fn uid() -> u32 {
    unsafe { libc::getuid() }
}

fn home_trash() -> PathBuf {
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
fn trash_for(path: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let home = home_trash();
    std::fs::create_dir_all(home.join("files")).and_then(|_| std::fs::create_dir_all(home.join("info"))).map_err(|e| format!("The trash can't be used: {e}"))?;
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
        return Err("This drive's trash isn't yours: use Delete instead".into());
    }
    use std::os::unix::fs::DirBuilderExt;
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true).mode(0o700);
    b.create(dir.join("files")).and_then(|_| b.create(dir.join("info"))).map_err(|_| "This drive has no trash".to_string())?;
    if !trash_mine(&dir) {
        return Err("This drive's trash isn't yours: use Delete instead".into());
    }
    Ok((dir, Some(top)))
}

/// a trash folder that is really yours: it and its files and info folders real folders (not links
/// to somewhere else), owned by you, nobody else let write in them. A drive (a stick, a share) can
/// bring a ".Trash-1000" whose "files" is a link to your home: emptying the trash deleted what it
/// pointed to
fn trash_mine(dir: &Path) -> bool {
    let me = uid();
    [dir.to_path_buf(), dir.join("files"), dir.join("info")].iter().all(|d| {
        std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.uid() == me && m.mode() & 0o022 == 0)
    }) && match dir.parent() {
        // (.Trash/<uid>: the shared .Trash itself a real folder with the sticky bit)
        Some(p) if p.file_name().is_some_and(|n| n == ".Trash") => std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.mode() & 0o1000 != 0),
        _ => true,
    }
}

fn trash_one(path: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let name = path.file_name().ok_or("No name")?.to_string_lossy().into_owned();
    let (dir, top) = trash_for(path)?;
    let said = match &top {
        Some(t) => path.strip_prefix(t).map(|r| r.to_path_buf()).unwrap_or_else(|_| path.to_path_buf()),
        None => path.to_path_buf(),
    };
    let record = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", util::pct_encode(&said.to_string_lossy()), util::iso_time(util::now()));
    let (stem, ext) = util::split_ext(&name);
    for n in 0..10_000 {
        let cand = if n == 0 { name.clone() } else if ext.is_empty() { format!("{stem} ({n})") } else { format!("{stem} ({n}).{ext}") };
        let info = dir.join("info").join(format!("{cand}.trashinfo"));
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
                    return Err(say(e, "move to the trash", path));
                }
                return Ok((file, info, path.to_path_buf()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(say(e, "move to the trash", path)),
        }
    }
    Err("The trash is full of that name".into())
}

pub fn trash(ctx: &egui::Context, paths: Vec<PathBuf>) -> JobRef {
    let n = paths.len();
    spawn(if n == 1 { "Moving to the trash".to_string() } else { format!("Moving {n} things to the trash") }, ctx, move |job| {
        job.total.store(n as u64, Ordering::Relaxed);
        let mut did = Vec::new();
        let mut r = Ok(());
        for p in &paths {
            if job.stopped() {
                break;
            }
            match trash_one(p) {
                Ok(x) => did.push(x),
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        if !did.is_empty() {
            *job.undo.lock().unwrap() = Some(Undo::Trashed(did));
        }
        r
    })
}

/// every trash folder there is: yours, and the ones on the other drives
fn trash_dirs() -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut v = vec![(home_trash(), None)];
    for top in crate::places::mount_points() {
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
    let mut out = Vec::new();
    for (dir, top) in trash_dirs() {
        let Ok(rd) = std::fs::read_dir(dir.join("info")) else { continue };
        for info in rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "trashinfo")) {
            let Some(stem) = info.file_stem() else { continue };
            // (a record named "..trashinfo" is the files folder itself: deleting "it" emptied that)
            if stem == "." || stem == ".." || stem.is_empty() {
                continue;
            }
            let Some(mut e) = crate::dir::entry_of(&dir.join("files").join(stem)) else { continue };
            let text = std::fs::read_to_string(&info).unwrap_or_default();
            let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
            let said = PathBuf::from(util::pct_decode(&field("Path=").unwrap_or_default()));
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
    out
}

/// out of the trash, back where it was (under another name if that one is taken by now)
pub fn restore_one(file: &Path, info: &Path, origin: &Path) -> Result<PathBuf, String> {
    let parent = origin.parent().ok_or("No folder")?;
    std::fs::create_dir_all(parent).map_err(|e| say(e, "make", parent))?;
    let name = origin.file_name().ok_or("No name")?.to_string_lossy().into_owned();
    let target = util::unique(parent, &name);
    std::fs::rename(file, &target).map_err(|e| say(e, "restore", origin))?;
    let _ = std::fs::remove_file(info);
    Ok(target)
}

pub fn restore(ctx: &egui::Context, items: Vec<(PathBuf, PathBuf, PathBuf)>) -> JobRef {
    spawn("Restoring", ctx, move |job| {
        job.total.store(items.len() as u64, Ordering::Relaxed);
        let mut made = Vec::new();
        for (file, info, origin) in &items {
            job.check_stop()?;
            made.push(restore_one(file, info, origin)?);
            job.done.fetch_add(1, Ordering::Relaxed);
            // (put back: taken back by the trash again)
            *job.undo.lock().unwrap() = Some(Undo::Made(made.clone()));
        }
        *job.made.lock().unwrap() = made;
        Ok(())
    })
}

/// things in the trash deleted for good, their records with them (all of it: `items` None)
pub fn purge(ctx: &egui::Context, items: Option<Vec<(PathBuf, PathBuf)>>) -> JobRef {
    spawn(if items.is_some() { "Deleting" } else { "Emptying the trash" }, ctx, move |job| {
        let items = items.unwrap_or_else(|| trash_list().into_iter().filter_map(|e| Some((e.path, e.info?))).collect());
        job.total.store(items.len() as u64, Ordering::Relaxed);
        for (file, info) in &items {
            job.check_stop()?;
            remove_any(file).map_err(|e| say(e, "delete", file))?;
            let _ = std::fs::remove_file(info);
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    })
}

/// the last thing done, taken back
pub fn undo(ctx: &egui::Context, what: Undo) -> JobRef {
    match what {
        Undo::Moved(pairs) => spawn("Undoing", ctx, move |job| {
            let mut made = Vec::new();
            let mut back = Vec::new();
            let r = (|| {
                for (now, was) in pairs.iter().rev() {
                    if std::fs::symlink_metadata(was).is_ok() {
                        return Err(format!("“{}” is there again: not moved back", was.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                    }
                    if std::fs::rename(now, was).is_err() {
                        copy_tree(now, was, job)?;
                        remove_any(now).map_err(|e| say(e, "remove", now))?;
                    }
                    made.push(was.clone());
                    back.push((was.clone(), now.clone()));
                }
                Ok(())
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
        Undo::Made(paths) => trash(ctx, paths.into_iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).collect()),
        Undo::Renamed(pairs) => spawn("Undoing", ctx, move |job| {
            let now: Vec<PathBuf> = pairs.iter().map(|p| p.0.clone()).collect();
            let was: Vec<String> = pairs.iter().map(|p| p.1.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
            crate::rename::apply(&now, &was)?;
            *job.made.lock().unwrap() = pairs.iter().map(|p| p.1.clone()).collect();
            *job.undo.lock().unwrap() = Some(Undo::Renamed(pairs.iter().map(|(n, w)| (w.clone(), n.clone())).collect()));
            Ok(())
        }),
    }
}

/// Runs a program for a job: each line it prints goes to `line`; stopping the job stops it. Its
/// last words are the error when it fails.
pub fn run(job: &Job, cmd: &mut std::process::Command, mut line: impl FnMut(&str)) -> Result<(), String> {
    use std::io::BufRead;
    use std::process::Stdio;
    let prog = cmd.get_program().to_string_lossy().into_owned();
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start {prog}: {e}"))?;
    let pid = child.id() as libc::pid_t;
    let over = Arc::new(AtomicBool::new(false));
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
        s.spawn(move || {
            while !over2.load(Ordering::Relaxed) {
                if job.stopped() {
                    unsafe { libc::kill(pid, libc::SIGTERM) };
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        });
        if let Some(out) = child.stdout.take() {
            // (programs that draw a progress line end it with \r, not \n)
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
                    if let Some(i) = b.iter().position(|c| *c == b'\n' || *c == b'\r') {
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
        match st {
            Ok(s) if s.success() => Ok(()),
            _ => {
                let v = errs.lock().unwrap();
                let last = v.iter().rev().find(|l| !l.is_empty()).cloned().unwrap_or_else(|| "it failed".into());
                Err(format!("{prog}: {last}"))
            }
        }
    })
}

#[cfg(test)]
mod tests {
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
                copy_file(&d.join("big.bin"), &d.join("to/big.bin"), job)
            }
        });
        assert_eq!(wait(&j), None, "stopping is not an error to show");
        assert!(!d.join("to/big.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn dates_in_trash_records() {
        let t = util::now();
        assert!((parse_iso(&util::iso_time(t)) - t).abs() <= 1);
        assert_eq!(parse_iso("garbage"), 0);
    }
}
