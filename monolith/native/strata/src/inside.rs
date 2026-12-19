//! Archives opened like folders: what's in one is unpacked once into Strata's cache, read-only,
//! and shown there; the path bar says "… › photos.zip › inside", and files are dragged or copied
//! out as from any folder. Unpacked again only when the archive changes; forgotten after 3 days.

use crate::ops::Job;
use crate::util;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use crate::i18n::{tr, trf};

pub fn root() -> PathBuf {
    util::cache_dir().join("strata").join("inside")
}

/// the archive's own folder in the cache: the same archive (path, size, date, and the very file:
/// its number on the drive and when it last changed in any way) the same folder. By path, size
/// and date alone, another archive put in its place with the same size and date (a copy that
/// keeps dates) opened as the one before (#950)
fn slot(archive: &Path) -> Option<PathBuf> {
    let m = std::fs::metadata(archive).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    archive.hash(&mut h);
    m.len().hash(&mut h);
    m.mtime().hash(&mut h);
    m.mtime_nsec().hash(&mut h);
    // (not the drive's number: it can be another after a restart, and the copy would be lost)
    m.ino().hash(&mut h);
    m.ctime().hash(&mut h);
    m.ctime_nsec().hash(&mut h);
    Some(root().join(format!("{:016x}", h.finish())))
}

/// the folder it's shown as, when it has been unpacked already (and now counts as used). Only
/// when all of it is there: with the folder cleared away and the mark of being done left, a
/// folder that isn't there was given, at every try (#951)
pub fn ready(archive: &Path) -> Option<PathBuf> {
    let s = slot(archive)?;
    let name = archive.file_name()?;
    if !s.join(".done").is_file() || !s.join(".source").is_file() || !s.join(name).is_dir() {
        return None;
    }
    let _ = std::fs::File::options().append(true).open(s.join(".source")).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(s.join(name))
}

/// the lock file is still the one of that name: one taken away with its slot since it was
/// opened is not, and a lock on it holds nothing (#953)
fn still_there(f: &std::fs::File, lock: &Path) -> bool {
    match (f.metadata(), std::fs::metadata(lock)) {
        (Ok(a), Ok(b)) => a.ino() == b.ino() && a.dev() == b.dev(),
        _ => false,
    }
}

/// a slot held while it is unpacked (a lock beside it, so taking the slot away keeps it): the same
/// archive opened twice (two tabs, two windows) waits for the first instead of deleting its
/// half-unpacked files (#105). None when another holds it now; an error when the lock can't be
/// had at all (the cache can't be written): that looked like a lock held, and was waited for
/// without end (#949)
fn hold(s: &Path) -> Result<Option<std::fs::File>, String> {
    use std::os::unix::io::AsRawFd;
    let lock = s.with_extension("lock");
    std::fs::create_dir_all(root()).map_err(|e| trf("Strata's cache folder {} can't be made: {}", &[&(util::tilde(&root())), &e]))?;
    for _ in 0..8 {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock).map_err(|e| trf("Nothing can be written in Strata's cache folder {}: {}", &[&(util::tilde(&root())), &e]))?;
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            match e.kind() {
                std::io::ErrorKind::WouldBlock => return Ok(None),
                std::io::ErrorKind::Interrupted => continue,
                _ => return Err(trf("{} can't be locked: {}", &[&(util::tilde(&lock)), &e])),
            }
        }
        if still_there(&f, &lock) {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// a slot taken away, its lock file with it (`held`: its lock). A lock file stayed for every
/// version of every archive ever opened (#953)
fn take_away(s: &Path, _held: &std::fs::File) -> bool {
    writable(s);
    if std::fs::remove_dir_all(s).is_err() && s.exists() {
        return false;
    }
    let _ = std::fs::remove_file(s.with_extension("lock"));
    true
}

/// what's in it unpacked (a job: it can take a while); the folder it's shown as
pub fn unpack(job: &Job, archive: &Path) -> Result<PathBuf, String> {
    if let Some(p) = ready(archive) {
        return Ok(p);
    }
    let s = slot(archive).ok_or(tr("It isn't there any more"))?;
    // (being unpacked already (another tab or window): waited for)
    let _held = loop {
        if let Some(f) = hold(&s).map_err(|e| trf("It can't be opened as a folder. {}", &[&e]))? {
            break f;
        }
        job.check_stop()?;
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    if let Some(p) = ready(archive) {
        return Ok(p);
    }
    let name = archive.file_name().ok_or(tr("No name"))?;
    if s.exists() {
        writable(&s);
        std::fs::remove_dir_all(&s).map_err(|e| e.to_string())?;
    }
    let part = s.join(".part");
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    if let Err(e) = crate::convert::unpack(job, archive, &part) {
        writable(&s);
        let _ = std::fs::remove_dir_all(&s);
        return Err(e);
    }
    let place = s.join(name);
    std::fs::rename(&part, &place).map_err(|e| e.to_string())?;
    std::fs::write(s.join(".source"), archive.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // (a copy to look at: nothing written in it would go back into the archive)
    read_only(&place);
    std::fs::write(s.join(".done"), b"").map_err(|e| e.to_string())?;
    // (this one's lock is still held: it stays)
    forget_over(MOST);
    Ok(place)
}

/// how much the unpacked copies may take together
const MOST: u64 = 4 << 30;

/// the cache kept to a size: past `most` bytes the copies opened longest ago go until it fits
/// (never one opened in the last ten minutes, or one being unpacked). Nothing was taken away
/// while Strata ran: every archive looked into stayed unpacked for three days (#58)
pub fn forget_over(most: u64) {
    fn size(p: &Path, sum: &mut u64) {
        let Ok(m) = std::fs::symlink_metadata(p) else { return };
        *sum += m.blocks() * 512;
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    size(&e.path(), sum);
                }
            }
        }
    }
    let Ok(rd) = std::fs::read_dir(root()) else { return };
    let mut slots: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let s = e.path();
        if s.extension().is_some_and(|x| x == "lock") || !s.is_dir() {
            continue;
        }
        let used = std::fs::metadata(s.join(".source")).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let mut n = 0;
        size(&s, &mut n);
        slots.push((used, n, s));
    }
    let mut all: u64 = slots.iter().map(|s| s.1).sum();
    slots.sort();
    let fresh = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    for (used, n, s) in slots {
        if all <= most {
            break;
        }
        if used > fresh {
            continue;
        }
        let Ok(Some(held)) = hold(&s) else { continue };
        if take_away(&s, &held) {
            all = all.saturating_sub(n);
        }
    }
}

/// a folder in the cache: the archive it shows, and the folder that stands for the archive
pub fn source_of(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let rest = dir.strip_prefix(root()).ok()?;
    let mut c = rest.components();
    let key = c.next()?.as_os_str().to_owned();
    let name = c.next()?.as_os_str().to_owned();
    let s = root().join(key);
    let src = std::fs::read(s.join(".source")).ok()?;
    let archive = PathBuf::from(unsafe { std::ffi::OsString::from_encoded_bytes_unchecked(src) });
    Some((archive, s.join(name)))
}

/// a folder kept from before (a tab brought back) as it is now: the archive changed since, its
/// newer copy (or, not unpacked yet, the folder the archive is in) and not the old copy (#642)
pub fn fresh(dir: &Path) -> PathBuf {
    let Some((archive, top)) = source_of(dir) else { return dir.to_path_buf() };
    let rest = dir.strip_prefix(&top).map(Path::to_path_buf).unwrap_or_default();
    if slot(&archive).is_some_and(|s| top.parent() == Some(s.as_path())) {
        return dir.to_path_buf();
    }
    match ready(&archive) {
        Some(new) if new.join(&rest).is_dir() => new.join(rest),
        Some(new) => new,
        None => archive.parent().map(Path::to_path_buf).unwrap_or_else(util::home),
    }
}

/// a folder in the cache shown in a pane: its copy held (a shared lock: another window's clean-up
/// passes it by; it took one away from under a tab showing it (#643)) and counted as used now
pub fn using(dir: &Path) -> Option<std::fs::File> {
    use std::os::unix::io::AsRawFd;
    let key = dir.strip_prefix(root()).ok()?.components().next()?.as_os_str().to_owned();
    let s = root().join(key);
    let _ = std::fs::File::options().append(true).open(s.join(".source")).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    // (a copy that is gone gets no lock file of its own; and a lock on a file taken away with its
    // copy meanwhile holds nothing: looked for again (#953))
    if !s.is_dir() {
        return None;
    }
    let lock = s.with_extension("lock");
    for _ in 0..8 {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock).ok()?;
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } != 0 {
            return None;
        }
        if still_there(&f, &lock) {
            return Some(f);
        }
    }
    None
}

fn read_only(p: &Path) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    if m.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                read_only(&e.path());
            }
        }
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o555));
    } else if m.is_file() {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(m.permissions().mode() & 0o555));
    }
}

pub(crate) fn writable(p: &Path) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    if m.is_dir() {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                writable(&e.path());
            }
        }
    }
}

/// the ones not opened for 3 days taken away (at the start, in the background)
pub fn forget_old() {
    let Ok(rd) = std::fs::read_dir(root()) else { return };
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400);
    for e in rd.flatten() {
        let s = e.path();
        // (a lock file whose slot is gone, left by a version before or a clean-up by hand: taken
        // away too, unless somebody holds it (#953))
        if s.extension().is_some_and(|x| x == "lock") {
            let slot = s.with_extension("");
            if !slot.is_dir() {
                if let Ok(Some(_held)) = hold(&slot) {
                    if !slot.exists() {
                        let _ = std::fs::remove_file(&s);
                    }
                }
            }
            continue;
        }
        // (only slots: and none being unpacked right now (it has no .source yet) (#105))
        if !s.is_dir() {
            continue;
        }
        let Ok(Some(held)) = hold(&s) else { continue };
        let used = std::fs::metadata(s.join(".source")).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        if used < old {
            take_away(&s, &held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (both tests work in the one cache folder, and the second empties it)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// past its size the cache lets the copies opened longest ago go, never a fresh one (#58)
    #[test]
    fn the_cache_is_kept_to_a_size() {
        let cache = std::env::var("XDG_CACHE_HOME").unwrap_or_default();
        if !cache.contains("strata") {
            return;
        }
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let slot = |name: &str, age: u64| {
            let s = root().join(name);
            std::fs::create_dir_all(s.join("x.zip")).unwrap();
            std::fs::write(s.join("x.zip/big"), vec![1u8; 300_000]).unwrap();
            std::fs::write(s.join(".source"), b"/x.zip").unwrap();
            let f = std::fs::File::options().append(true).open(s.join(".source")).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
            s
        };
        let (old, older, fresh) = (slot("size-old", 4000), slot("size-older", 9000), slot("size-fresh", 5));
        forget_over(700_000);
        assert!(!older.exists() && old.exists() && fresh.exists(), "the one opened longest ago goes first");
        forget_over(1);
        assert!(!old.exists(), "the next oldest");
        assert!(fresh.exists(), "one opened in the last ten minutes stays");
        writable(&fresh);
        let _ = std::fs::remove_dir_all(&fresh);
    }

    /// a lock that can't be had at all is an error at once, not a lock somebody holds (#949)
    #[test]
    fn a_cache_that_cannot_be_written_says_so_and_is_not_waited_for() {
        let cache = std::env::var("XDG_CACHE_HOME").unwrap_or_default();
        if !cache.contains("strata") {
            return;
        }
        let d = std::env::temp_dir().join(format!("strata-inside-lock-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // (a file where the cache folder should be: no lock file can be made in it)
        std::fs::write(d.join("blocked"), "x").unwrap();
        assert!(hold(&d.join("blocked/0123")).is_err());
        // (held by another: that is waited for)
        let first = hold(&d.join("0123")).unwrap();
        assert!(first.is_some());
        assert!(matches!(hold(&d.join("0123")), Ok(None)));
        drop(first);
        assert!(matches!(hold(&d.join("0123")), Ok(Some(_))));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// another archive put in its place with the same size and the same date is not the one
    /// that was unpacked (#950)
    #[test]
    fn an_archive_put_in_anothers_place_is_not_taken_for_it() {
        let d = std::env::temp_dir().join(format!("strata-inside-same-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (zip, other) = (d.join("x.zip"), d.join("other"));
        let when = std::time::SystemTime::now() - std::time::Duration::from_secs(5000);
        std::fs::write(&zip, b"first one").unwrap();
        std::fs::File::options().append(true).open(&zip).unwrap().set_modified(when).unwrap();
        let before = slot(&zip).unwrap();
        assert_eq!(slot(&zip).unwrap(), before, "the same archive, the same folder");
        std::fs::write(&other, b"second 1.").unwrap();
        std::fs::File::options().append(true).open(&other).unwrap().set_modified(when).unwrap();
        std::fs::rename(&other, &zip).unwrap();
        let m = std::fs::metadata(&zip).unwrap();
        assert_eq!((m.len(), m.modified().unwrap()), (9, when), "size and date as before");
        assert_ne!(slot(&zip).unwrap(), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a copy with its folder cleared away is not given as ready, and one taken away takes its
    /// lock file along (#951, #953)
    #[test]
    fn a_copy_cleared_halfway_is_not_ready_and_no_lock_file_is_left() {
        let cache = std::env::var("XDG_CACHE_HOME").unwrap_or_default();
        if !cache.contains("strata") {
            return;
        }
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("strata-inside-half-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let zip = d.join("x.zip");
        std::fs::write(&zip, b"not really one").unwrap();
        let s = slot(&zip).unwrap();
        std::fs::create_dir_all(&s).unwrap();
        std::fs::write(s.join(".done"), b"").unwrap();
        assert!(ready(&zip).is_none(), "only the mark of being done: not ready");
        std::fs::write(s.join(".source"), zip.as_os_str().as_encoded_bytes()).unwrap();
        assert!(ready(&zip).is_none(), "no folder: not ready");
        std::fs::create_dir_all(s.join("x.zip")).unwrap();
        assert_eq!(ready(&zip), Some(s.join("x.zip")));
        // (shown in a pane: held, with a lock file; not opened for three days and let go: taken
        // away, the lock file too)
        let shown = using(&s.join("x.zip"));
        assert!(shown.is_some() && s.with_extension("lock").is_file());
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(4 * 86400);
        std::fs::File::options().append(true).open(s.join(".source")).unwrap().set_modified(old).unwrap();
        forget_old();
        assert!(s.is_dir(), "one shown in a pane stays");
        drop(shown);
        // (and a lock file left from before, its slot long gone)
        std::fs::write(root().join("0000000000000bad.lock"), b"").unwrap();
        forget_old();
        assert!(!s.exists() && !s.with_extension("lock").exists(), "the slot and its lock file");
        assert!(!root().join("0000000000000bad.lock").exists(), "a lock file without a slot");
        assert!(using(&s.join("x.zip")).is_none() && !s.with_extension("lock").exists(), "none made for a copy that is gone");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_archive_opens_like_a_folder_once() {
        let cache = std::env::var("XDG_CACHE_HOME").unwrap_or_default();
        if !cache.contains("strata") {
            return; // (needs XDG_CACHE_HOME in a scratch folder: it unpacks there)
        }
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("strata-inside-{}", std::process::id()));
        std::fs::create_dir_all(d.join("src/sub")).unwrap();
        std::fs::write(d.join("src/a.txt"), "hello").unwrap();
        std::fs::write(d.join("src/sub/b.txt"), "deep").unwrap();
        assert!(std::process::Command::new("7z").args(["a", "-bd", "-y"]).arg(d.join("x.zip")).arg(d.join("src/a.txt")).arg(d.join("src/sub")).stdout(std::process::Stdio::null()).status().unwrap().success());
        let zip = d.join("x.zip");
        assert!(ready(&zip).is_none());
        let ctx = egui::Context::default();
        let z = zip.clone();
        let j = crate::ops::spawn("t", &ctx, move |job| unpack(job, &z).map(|_| ()));
        while !j.finished.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(*j.error.lock().unwrap(), None);
        let place = ready(&zip).expect("unpacked once");
        assert_eq!(place.file_name().unwrap(), "x.zip");
        assert_eq!(std::fs::read_to_string(place.join("sub/b.txt")).unwrap(), "deep");
        assert!(std::fs::write(place.join("new.txt"), "x").is_err(), "a copy to look at, not to write in");
        let (src, top) = source_of(&place.join("sub")).unwrap();
        assert_eq!((src, top), (zip.clone(), place.clone()));
        // the archive changed: unpacked again
        std::fs::write(d.join("src/a.txt"), "changed").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(std::process::Command::new("7z").args(["a", "-bd", "-y"]).arg(&zip).arg(d.join("src/a.txt")).stdout(std::process::Stdio::null()).status().unwrap().success());
        assert!(ready(&zip).is_none(), "the changed archive isn't the one unpacked");
        writable(&root());
        let _ = std::fs::remove_dir_all(root());
        let _ = std::fs::remove_dir_all(&d);
    }
}
