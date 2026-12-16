//! Archives opened like folders: what's in one is unpacked once into Strata's cache, read-only,
//! and shown there; the path bar says "… › photos.zip › inside", and files are dragged or copied
//! out as from any folder. Unpacked again only when the archive changes; forgotten after 3 days.

use crate::ops::Job;
use crate::util;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    util::cache_dir().join("strata").join("inside")
}

/// the archive's own folder in the cache: the same archive (path, size, date) the same folder
fn slot(archive: &Path) -> Option<PathBuf> {
    let m = std::fs::metadata(archive).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    archive.hash(&mut h);
    m.len().hash(&mut h);
    m.mtime().hash(&mut h);
    m.mtime_nsec().hash(&mut h);
    Some(root().join(format!("{:016x}", h.finish())))
}

/// the folder it's shown as, when it has been unpacked already (and now counts as used)
pub fn ready(archive: &Path) -> Option<PathBuf> {
    let s = slot(archive)?;
    let name = archive.file_name()?;
    if !s.join(".done").is_file() {
        return None;
    }
    let _ = std::fs::File::options().append(true).open(s.join(".source")).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(s.join(name))
}

/// a slot held while it is unpacked (a lock beside it, so taking the slot away keeps it): the same
/// archive opened twice (two tabs, two windows) waits for the first instead of deleting its
/// half-unpacked files (#105). None when the lock can't be had now
fn hold(s: &Path) -> Option<std::fs::File> {
    use std::os::unix::io::AsRawFd;
    let _ = std::fs::create_dir_all(root());
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(s.with_extension("lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

/// what's in it unpacked (a job: it can take a while); the folder it's shown as
pub fn unpack(job: &Job, archive: &Path) -> Result<PathBuf, String> {
    if let Some(p) = ready(archive) {
        return Ok(p);
    }
    let s = slot(archive).ok_or("It isn't there any more")?;
    // (being unpacked already (another tab or window): waited for)
    let _held = loop {
        if let Some(f) = hold(&s) {
            break f;
        }
        job.check_stop()?;
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    if let Some(p) = ready(archive) {
        return Ok(p);
    }
    let name = archive.file_name().ok_or("No name")?;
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
    Ok(place)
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
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(s.with_extension("lock")).ok()?;
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0).then_some(f)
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

fn writable(p: &Path) {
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
        // (only slots: and none being unpacked right now (it has no .source yet) (#105))
        if s.extension().is_some_and(|x| x == "lock") || !s.is_dir() {
            continue;
        }
        let Some(_held) = hold(&s) else { continue };
        let used = std::fs::metadata(s.join(".source")).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        if used < old {
            writable(&s);
            let _ = std::fs::remove_dir_all(&s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_opens_like_a_folder_once() {
        let cache = std::env::var("XDG_CACHE_HOME").unwrap_or_default();
        if !cache.contains("strata") {
            return; // (needs XDG_CACHE_HOME in a scratch folder: it unpacks there)
        }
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
