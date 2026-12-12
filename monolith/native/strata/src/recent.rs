//! Recent: the files the desktop's apps opened lately. The list is the one GTK apps, the file
//! choosers and the portals share (~/.local/share/recently-used.xbel): what is opened here goes
//! into it, and what other apps opened shows here. Starred: the things you starred, a list of
//! Strata's own (~/.config/strata/starred, one path a line).

use std::path::{Path, PathBuf};

use crate::dir::{Entry, entry_of};
use crate::util;

/// the most Recent shows
const SHOWN: usize = 300;

pub fn file() -> PathBuf {
    util::data_dir().join("recently-used.xbel")
}

/// days since 1970-01-01 of a date (proleptic Gregorian)
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "2026-11-04T22:06:55.735191Z" as seconds since 1970 (UTC)
pub fn parse_time(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, z: usize| t.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    Some(days(y, mo, d) * 86400 + h * 3600 + mi * 60 + s)
}

/// seconds since 1970 as the list writes times
pub fn format_time(secs: i64) -> String {
    let (d, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // (civil from days)
    let z = d + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// an attribute's value in a tag's text
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let at = tag.find(&key)? + key.len();
    let end = tag[at..].find('"')?;
    Some(&tag[at..at + end])
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;")
}

/// the bookmarks in the list's text: (where in the text each starts and ends, its path, when it
/// was last used)
fn bookmarks(text: &str) -> Vec<(usize, usize, PathBuf, i64)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = text[at..].find("<bookmark ") {
        let start = at + i;
        let Some(tag_end) = text[start..].find('>').map(|e| start + e) else { break };
        let tag = &text[start..=tag_end];
        let end = if tag.ends_with("/>") {
            tag_end + 1
        } else {
            match text[tag_end..].find("</bookmark>") {
                Some(e) => tag_end + e + "</bookmark>".len(),
                None => break,
            }
        };
        if let Some(path) = attr(tag, "href").map(unescape).as_deref().and_then(util::path_of_uri) {
            let when = ["visited", "modified", "added"].iter().filter_map(|k| attr(tag, k).and_then(parse_time)).max().unwrap_or(0);
            out.push((start, end, path, when));
        }
        at = end;
    }
    out
}

/// what was opened lately, newest first: only what is still there
pub fn list() -> Vec<Entry> {
    let text = std::fs::read_to_string(file()).unwrap_or_default();
    let mut v = bookmarks(&text);
    v.sort_by(|a, b| b.3.cmp(&a.3));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (_, _, path, when) in v {
        if out.len() >= SHOWN {
            break;
        }
        if !seen.insert(path.clone()) {
            continue;
        }
        if let Some(mut e) = entry_of(&path) {
            e.used = when;
            out.push(e);
        }
    }
    out
}

/// written whole through a file beside it, so a reader never sees half of it
fn write(text: &str) -> Result<(), String> {
    let f = file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_extension(format!("xbel.strata-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| format!("Couldn't keep the recent list: {e}"))?;
    std::fs::rename(&tmp, &f).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't keep the recent list: {e}")
    })
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n>\n";

/// these opened just now (with Strata): put in the list, or moved to its top
pub fn add(paths: &[PathBuf]) {
    if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
        return;
    }
    let now = format_time(util::now());
    let mut text = std::fs::read_to_string(file()).unwrap_or_default();
    if !text.contains("<xbel") {
        text = format!("{HEAD}</xbel>\n");
    }
    for p in paths {
        let marks = bookmarks(&text);
        if let Some((start, end, _, _)) = marks.iter().find(|m| m.2 == *p) {
            // (there already: its times now)
            let mut block = text[*start..*end].to_string();
            for k in ["modified", "visited"] {
                if let Some(v) = attr(&block, k).map(String::from) {
                    block = block.replacen(&format!(" {k}=\"{v}\""), &format!(" {k}=\"{now}\""), 1);
                }
            }
            text.replace_range(*start..*end, &block);
            continue;
        }
        let Some(close) = text.rfind("</xbel>") else { continue };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mime = if p.is_dir() { "inode/directory".to_string() } else { crate::mime::db().of_name(&name).to_string() };
        let block = format!(
            "  <bookmark href=\"{}\" added=\"{now}\" modified=\"{now}\" visited=\"{now}\">\n    <info>\n      <metadata owner=\"http://freedesktop.org\">\n        <mime:mime-type type=\"{}\"/>\n        <bookmark:applications>\n          <bookmark:application name=\"Strata\" exec=\"&apos;strata %u&apos;\" modified=\"{now}\" count=\"1\"/>\n        </bookmark:applications>\n      </metadata>\n    </info>\n  </bookmark>\n",
            escape(&util::uri_of(p)),
            escape(if mime.is_empty() { "application/octet-stream" } else { &mime })
        );
        text.insert_str(close, &block);
    }
    let _ = write(&text);
}

/// these taken out of the list (the files themselves are left alone); all of it with None
pub fn forget(paths: Option<&[PathBuf]>) -> Result<(), String> {
    let mut text = std::fs::read_to_string(file()).unwrap_or_default();
    let marks = bookmarks(&text);
    for (start, end, path, _) in marks.iter().rev() {
        if paths.is_none_or(|ps| ps.contains(path)) {
            // (its line goes with it)
            let mut s = *start;
            while s > 0 && text.as_bytes()[s - 1] == b' ' {
                s -= 1;
            }
            let e = if text.as_bytes().get(*end) == Some(&b'\n') { end + 1 } else { *end };
            text.replace_range(s..e, "");
        }
    }
    write(&text)
}

// ---- starred -------------------------------------------------------------------------------

fn starred_file() -> PathBuf {
    util::config_dir().join("strata/starred")
}

pub fn starred() -> Vec<PathBuf> {
    std::fs::read_to_string(starred_file()).unwrap_or_default().lines().map(str::trim).filter(|l| l.starts_with('/')).map(PathBuf::from).collect()
}

pub fn starred_list() -> Vec<Entry> {
    starred().iter().filter_map(|p| entry_of(p)).collect()
}

/// these starred (or not any more)
pub fn star(paths: &[PathBuf], on: bool) -> Result<Vec<PathBuf>, String> {
    let mut v = starred();
    for p in paths {
        v.retain(|x| x != p);
        if on {
            v.push(p.clone());
        }
    }
    let f = starred_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text: String = v.iter().map(|p| format!("{}\n", p.to_string_lossy())).collect();
    if !cfg!(test) || std::env::var_os("STRATA_RECENT_TEST").is_some() {
        std::fs::write(&f, text).map_err(|e| format!("Couldn't keep the stars: {e}"))?;
    }
    Ok(v)
}

/// a starred thing moved or renamed: its star goes with it
pub fn starred_moved(pairs: &[(PathBuf, PathBuf)]) {
    let v = starred();
    if !pairs.iter().any(|(from, _)| v.iter().any(|s| s == from || s.starts_with(from))) {
        return;
    }
    let moved: Vec<PathBuf> = v
        .iter()
        .map(|s| {
            for (from, to) in pairs {
                if let Ok(rest) = s.strip_prefix(from) {
                    return if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
                }
            }
            s.clone()
        })
        .collect();
    let _ = star(&v, false);
    let _ = star(&moved, true);
}

pub fn is_starred(stars: &[PathBuf], p: &Path) -> bool {
    stars.iter().any(|s| s == p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_go_both_ways() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-11-04T22:06:55.735191Z"), Some(1_793_830_015));
        for t in [0, 1_793_830_015, 951_782_400, 4_102_444_800] {
            assert_eq!(parse_time(&format_time(t)), Some(t));
        }
    }

    #[test]
    fn the_list_is_read_added_to_and_trimmed() {
        let text = format!("{HEAD}  <bookmark href=\"file:///a/b%20c.txt\" added=\"2026-01-01T00:00:00Z\" modified=\"2026-01-02T00:00:00Z\" visited=\"2026-01-03T00:00:00Z\">\n    <info/>\n  </bookmark>\n  <bookmark href=\"file:///a/d&amp;e.png\" added=\"2026-02-01T00:00:00Z\" modified=\"2026-02-01T00:00:00Z\" visited=\"2026-02-01T00:00:00Z\"/>\n</xbel>\n");
        let b = bookmarks(&text);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].2, PathBuf::from("/a/b c.txt"));
        assert_eq!(b[0].3, parse_time("2026-01-03T00:00:00Z").unwrap());
        assert_eq!(b[1].2, PathBuf::from("/a/d&e.png"));
        assert!(text[b[0].1..].starts_with("\n  <bookmark"));
    }
}
