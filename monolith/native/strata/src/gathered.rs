//! The collection: files and folders put together from anywhere, to copy or compress in one go.
//! Only their paths are kept (~/.config/strata/collected, one a line, as the stars are): the
//! files stay where they are, and the list stays until it is emptied.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::dir::{Entry, entry_of};
use crate::recent::{parse_stars, stars_text};
use crate::util;
use crate::i18n::trf;

fn file() -> PathBuf {
    util::config_dir().join("strata/collected")
}

pub fn all() -> Vec<PathBuf> {
    parse_stars(&std::fs::read_to_string(file()).unwrap_or_default())
}

/// when it was last changed (by this window or another)
pub fn stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(file()).and_then(|m| m.modified()).ok()
}

/// whether a thing is really gone, not only out of reach for now (a folder that can't be read, a
/// drive that answers with an error): those were taken out of the list as well (#773)
pub fn gone(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_err_and(|e| is_gone(&e))
}

fn is_gone(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ENOTDIR)
}

/// what is in it and still there
pub fn list() -> Vec<Entry> {
    all().iter().filter_map(|p| entry_of(p)).collect()
}

/// changed as it is in the file now, one window at a time
fn change(f: impl FnOnce(&mut Vec<PathBuf>)) -> Result<Vec<PathBuf>, String> {
    if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
        let mut v = all();
        f(&mut v);
        return Ok(v);
    }
    let mut out = Vec::new();
    util::edit_file(&file(), |text| {
        let mut v = parse_stars(&text);
        f(&mut v);
        let t = stars_text(&v);
        out = v;
        Ok((t != text).then_some(t))
    })
    .map_err(|e| trf("Couldn't keep the collection: {}", &[&e]))?;
    Ok(out)
}

/// these put in it, or taken out (one in it already stays where it is in the list)
pub fn put(paths: &[PathBuf], on: bool) -> Result<Vec<PathBuf>, String> {
    change(|v| {
        if on {
            let have: HashSet<PathBuf> = v.iter().cloned().collect();
            let mut new = HashSet::new();
            v.extend(paths.iter().filter(|p| !have.contains(*p) && new.insert(*p)).cloned());
        } else {
            let gone: HashSet<&PathBuf> = paths.iter().collect();
            v.retain(|p| !gone.contains(p));
        }
    })
}

pub fn clear() -> Result<Vec<PathBuf>, String> {
    change(Vec::clear)
}

/// a thing in it moved or renamed: it goes along
pub fn moved(pairs: &[(PathBuf, PathBuf)]) {
    let now = all();
    if !now.iter().any(|p| pairs.iter().any(|(from, _)| p.starts_with(from))) {
        return;
    }
    let _ = change(|v| crate::recent::follow(v, pairs));
}

/// the ones that get another name because one before them has it: (which, its new name). `dest`:
/// the folder they're copied into (None: an archive, where only their own names matter). One that
/// is in `dest` itself gets a number too, as any copy beside itself; other names there already
/// are asked about once they're copied, so they aren't counted here
pub fn renamed(paths: &[PathBuf], dest: Option<&Path>) -> Vec<(PathBuf, OsString)> {
    let mut used: HashSet<OsString> = HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        let Some(name) = p.file_name() else { continue };
        let there = |n: &std::ffi::OsStr| dest.is_some_and(|d| std::fs::symlink_metadata(d.join(n)).is_ok());
        let own = dest.is_some() && p.parent() == dest;
        if !used.contains(name) && !own {
            used.insert(name.to_os_string());
            continue;
        }
        let new = (1..100_000).map(|n| util::numbered_of(name, n, util::is_folder(p))).find(|n| !used.contains(n) && !there(n)).unwrap_or_else(|| name.to_os_string());
        used.insert(new.clone());
        out.push((p.clone(), new));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_names_are_found_before_anything_is_copied() {
        let d = std::env::temp_dir().join(format!("strata-gathered-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("into")).unwrap();
        for f in ["a/own.txt", "into/own.txt", "into/pic (1).jpg"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        let p = |s: &str| d.join(s);
        let said = |v: Vec<(PathBuf, OsString)>| v.into_iter().map(|(p, n)| (p.strip_prefix(&d).unwrap().to_string_lossy().into_owned(), n.to_string_lossy().into_owned())).collect::<Vec<_>>();
        // (in an archive: only their own names)
        assert_eq!(said(renamed(&[p("a/pic.jpg"), p("b/pic.jpg"), p("b/else.jpg"), p("c/pic.jpg")], None)), [("b/pic.jpg".into(), "pic (1).jpg".into()), ("c/pic.jpg".into(), "pic (2).jpg".into())] as [(String, String); 2]);
        // (into a folder: a number taken there is passed over, one from that folder is a copy)
        assert_eq!(said(renamed(&[p("a/pic.jpg"), p("b/pic.jpg"), p("into/own.txt")], Some(&p("into")))), [("b/pic.jpg".into(), "pic (2).jpg".into()), ("into/own.txt".into(), "own (1).txt".into())] as [(String, String); 2]);
        assert!(renamed(&[p("a/one"), p("b/two")], None).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// only what is really gone counts as gone (#773)
    #[test]
    fn out_of_reach_is_not_gone() {
        assert!(is_gone(&std::io::Error::from_raw_os_error(libc::ENOENT)) && is_gone(&std::io::Error::from_raw_os_error(libc::ENOTDIR)));
        for e in [libc::EACCES, libc::EIO, libc::ESTALE, libc::ETIMEDOUT, libc::ENOTCONN] {
            assert!(!is_gone(&std::io::Error::from_raw_os_error(e)));
        }
    }
}
