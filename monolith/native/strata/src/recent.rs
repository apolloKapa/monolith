//! Recent: the files the desktop's apps opened lately. The list is the one GTK apps, the file
//! choosers and the portals share (~/.local/share/recently-used.xbel): what is opened here goes
//! into it, and what other apps opened shows here. Starred: the things you starred, a list of
//! Strata's own (~/.config/strata/starred, one path a line).

use std::collections::HashSet;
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
#[cfg(test)]
pub fn parse_time(t: &str) -> Option<i64> {
    parse_ms(t).map(|ms| ms.div_euclid(1000))
}

/// …in milliseconds: its fraction kept, so two opened in one second keep their order (#578), and
/// its zone ("+02:00") taken off, so apps writing local times sort with the others (#577)
pub fn parse_ms(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, z: usize| t.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let mut rest = &t[19..];
    let mut ms = 0;
    if let Some(f) = rest.strip_prefix(['.', ',']) {
        let digits = f.bytes().take_while(u8::is_ascii_digit).count();
        let three: String = f[..digits].chars().chain(std::iter::repeat('0')).take(3).collect();
        ms = three.parse::<i64>().unwrap_or(0);
        rest = &f[digits..];
    }
    let zone = match rest.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => {
            let z = rest[1..].replace(':', "");
            let (zh, zm) = (z.get(0..2)?.parse::<i64>().ok()?, z.get(2..4).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0));
            (zh * 3600 + zm * 60) * if *sign == b'+' { 1 } else { -1 }
        }
        _ => 0,
    };
    Some((days(y, mo, d) * 86400 + h * 3600 + mi * 60 + s - zone) * 1000 + ms)
}

/// seconds since 1970 as the list writes times
#[cfg(test)]
pub fn format_time(secs: i64) -> String {
    format_ms(secs * 1000)
}

/// …from milliseconds, the fraction written (not .000000 (#578))
fn format_ms(ms: i64) -> String {
    let (secs, frac) = (ms.div_euclid(1000), ms.rem_euclid(1000));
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
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{frac:03}000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// an attribute's value in a tag's text: after any space (a line break too), in either quote,
/// spaces around its = allowed (a bookmark written so was passed over (#580))
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attr_at(tag, name).map(|(a, z)| &tag[a..z])
}

/// …where its value is in the tag
fn attr_at(tag: &str, name: &str) -> Option<(usize, usize)> {
    let b = tag.as_bytes();
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        if at == 0 || !b[at - 1].is_ascii_whitespace() {
            continue;
        }
        let mut k = at + name.len();
        while b.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        if b.get(k) != Some(&b'=') {
            continue;
        }
        k += 1;
        while b.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        let q = *b.get(k)?;
        if q != b'"' && q != b'\'' {
            continue;
        }
        let end = tag[k + 1..].find(q as char)?;
        return Some((k + 1, k + 1 + end));
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;")
}

/// the bookmarks in the list's text: (where in the text each starts and ends, its path, when it
/// was last used, in milliseconds)
fn bookmarks(text: &str) -> Vec<(usize, usize, PathBuf, i64)> {
    blocks(text).into_iter().filter_map(|(s, e, p, w)| Some((s, e, p?, w))).collect()
}

/// every bookmark, a file's or not (a web address, another computer's): None for those
fn blocks(text: &str) -> Vec<(usize, usize, Option<PathBuf>, i64)> {
    let mut out = Vec::new();
    let mut at = 0;
    // (the tag's name then any space, a line break too (#580))
    while let Some(i) = text[at..].match_indices("<bookmark").map(|(i, _)| i).find(|i| text.as_bytes().get(at + i + 9).is_some_and(u8::is_ascii_whitespace)) {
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
        let path = attr(tag, "href").map(unescape).as_deref().and_then(util::path_of_uri);
        let when = ["visited", "modified", "added"].iter().filter_map(|k| attr(tag, k).and_then(parse_ms)).max().unwrap_or(0);
        out.push((start, end, path, when));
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

/// one change to the list at a time in this Strata: two opens at once each read it, changed their
/// own copy and wrote it, the later one undoing the other (or bringing back a cleared list) (#137)
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// the list's text to change: "" when there is none yet; one that is there but can't be read
/// is an error, not an empty list to write over it (#138)
fn read_list() -> Result<String, String> {
    match std::fs::read_to_string(file()) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("Couldn't read the recent list: {e}")),
    }
}

/// written whole through a file beside it, so a reader never sees half of it
fn write(text: &str) -> Result<(), String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let f = file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // (a name of its own each time (#137))
    let tmp = f.with_extension(format!("xbel.strata-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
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
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(util::now() * 1000);
    let now = format_ms(now_ms);
    let Ok(mut text) = read_list() else { return };
    if !text.contains("<xbel") {
        text = format!("{HEAD}</xbel>\n");
    }
    // (an empty list written <xbel version="1.0"/>: opened up, else nothing was ever put in (#581))
    if !text.contains("</xbel>") {
        if let Some(i) = text.find("<xbel") {
            if let Some(e) = text[i..].find("/>").map(|e| i + e) {
                if !text[i..e].contains('>') {
                    text.replace_range(e..e + 2, ">\n</xbel>");
                }
            }
        }
    }
    for p in paths {
        let marks = bookmarks(&text);
        if let Some((start, end, _, _)) = marks.iter().find(|m| m.2 == *p) {
            // (there already: its times now)
            let block = reopened(&text[*start..*end], &now);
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

/// a bookmark opened again: its times now (put in when it had none: one with only "added" kept
/// its old place (#579)), and Strata's own line in its apps counted up, or put in (#582)
fn reopened(block: &str, now: &str) -> String {
    let tag_end = block.find('>').unwrap_or(block.len());
    let (mut tag, mut rest) = (block[..tag_end].to_string(), block[tag_end..].to_string());
    for k in ["modified", "visited"] {
        match attr_at(&tag, k) {
            Some((a, z)) => tag.replace_range(a..z, now),
            None => {
                let at = if tag.ends_with('/') { tag.len() - 1 } else { tag.len() };
                tag.insert_str(at, &format!(" {k}=\"{now}\""));
            }
        }
    }
    let strata = rest.match_indices("<bookmark:application").map(|(i, _)| i).find(|i| {
        let e = rest[*i..].find('>').map_or(rest.len(), |e| i + e);
        attr(&rest[*i..e], "name") == Some("Strata")
    });
    match strata {
        Some(i) => {
            let e = rest[i..].find('>').map_or(rest.len(), |e| i + e);
            let mut app = rest[i..e].to_string();
            if let Some((a, z)) = attr_at(&app, "modified") {
                app.replace_range(a..z, now);
            }
            if let Some((a, z)) = attr_at(&app, "count") {
                let n = app[a..z].trim().parse::<u64>().unwrap_or(0) + 1;
                app.replace_range(a..z, &n.to_string());
            }
            rest.replace_range(i..e, &app);
        }
        None => {
            let line = format!("<bookmark:application name=\"Strata\" exec=\"&apos;strata %u&apos;\" modified=\"{now}\" count=\"1\"/>");
            if let Some(i) = rest.find("</bookmark:applications>") {
                rest.insert_str(i, &format!("  {line}\n        "));
            }
        }
    }
    tag + &rest
}

/// these taken out of the list (the files themselves are left alone); all of it with None
pub fn forget(paths: Option<&[PathBuf]>) -> Result<(), String> {
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let mut text = read_list()?;
    // (all of it: what isn't a file here too (web addresses, other computers'), as the
    // question said (#139))
    let marks = blocks(&text);
    for (start, end, path, _) in marks.iter().rev() {
        if paths.is_none_or(|ps| path.as_ref().is_some_and(|p| ps.contains(p))) {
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

/// the first line of the list as written now: each path a line, its bytes kept whole (\\ \n
/// and bytes that aren't text written as escapes). Without it, a list of before: a line each,
/// as it is
const STARS_V2: &str = "# strata starred 2";

/// a path as a line of the list
fn star_line(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for chunk in p.as_os_str().as_bytes().utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out
}

/// …and back
fn star_path(line: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let (b, mut out, mut i) = (line.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b'x' if line.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some() => {
                    out.push(u8::from_str_radix(&line[i + 2..i + 4], 16).unwrap_or(0));
                    i += 4;
                    continue;
                }
                c => out.push(c),
            }
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

/// the list's text read: names kept as they are, a space at the end too ("notes " is not
/// "notes" (#584))
pub(crate) fn parse_stars(text: &str) -> Vec<PathBuf> {
    let mut lines = text.lines();
    let v2 = text.starts_with(STARS_V2);
    if v2 {
        lines.next();
    }
    lines.filter(|l| l.starts_with('/')).map(|l| if v2 { star_path(l) } else { PathBuf::from(l.trim_end_matches('\r')) }).collect()
}

pub(crate) fn stars_text(v: &[PathBuf]) -> String {
    let mut t = format!("{STARS_V2}\n");
    for p in v {
        t.push_str(&star_line(p));
        t.push('\n');
    }
    t
}

pub fn starred() -> Vec<PathBuf> {
    parse_stars(&std::fs::read_to_string(starred_file()).unwrap_or_default())
}

/// when the list was last changed (by this window or another), to see that it was
pub fn starred_stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(starred_file()).and_then(|m| m.modified()).ok()
}

pub fn starred_list() -> Vec<Entry> {
    starred().iter().filter_map(|p| entry_of(p)).collect()
}

/// these starred (or not any more)
pub fn star(paths: &[PathBuf], on: bool) -> Result<Vec<PathBuf>, String> {
    change_stars(|v| {
        for p in paths {
            v.retain(|x| x != p);
            if on {
                v.push(p.clone());
            }
        }
    })
}

/// the list changed as it is in the file now, one window at a time, written whole: two windows
/// each wrote their own copy, the later one's star the only one left (#586); one that couldn't be
/// read stops the change, not taken for an empty list (#585)
fn change_stars(f: impl FnOnce(&mut Vec<PathBuf>)) -> Result<Vec<PathBuf>, String> {
    if cfg!(test) && std::env::var_os("STRATA_RECENT_TEST").is_none() {
        let mut v = starred();
        f(&mut v);
        return Ok(v);
    }
    let mut out = Vec::new();
    util::edit_file(&starred_file(), |text| {
        let mut v = parse_stars(&text);
        f(&mut v);
        let t = stars_text(&v);
        out = v;
        Ok((t != text).then_some(t))
    })
    .map_err(|e| format!("Couldn't keep the stars: {e}"))?;
    Ok(out)
}

/// the paths in a list that went somewhere else, changed to where they are now. One put in another's
/// place: in the list once, not twice (#772)
pub(crate) fn follow(v: &mut Vec<PathBuf>, pairs: &[(PathBuf, PathBuf)]) {
    for s in v.iter_mut() {
        if let Some((rest, to)) = pairs.iter().find_map(|(from, to)| s.strip_prefix(from).ok().map(|r| (r.to_path_buf(), to))) {
            *s = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
        }
    }
    let mut had = HashSet::new();
    v.retain(|p| had.insert(p.clone()));
}

/// a starred thing moved or renamed: its star goes with it
pub fn starred_moved(pairs: &[(PathBuf, PathBuf)]) {
    if !pairs.iter().any(|(from, _)| starred().iter().any(|s| s == from || s.starts_with(from))) {
        return;
    }
    // (one write of the whole list: taking all out, then putting them back, lost them all when
    // the second write failed (#140))
    let _ = change_stars(|v| follow(v, pairs));
}

pub fn is_starred(stars: &[PathBuf], p: &Path) -> bool {
    stars.iter().any(|s| s == p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// clearing all of it sees what isn't a file too (#139)
    #[test]
    fn every_bookmark_is_seen() {
        let text = format!("{HEAD}  <bookmark href=\"file:///tmp/a.txt\" added=\"2026-01-01T00:00:00Z\"/>\n  <bookmark href=\"sftp://box/x\" added=\"2026-01-01T00:00:00Z\"/>\n</xbel>\n");
        assert_eq!(bookmarks(&text).len(), 1);
        assert_eq!(blocks(&text).len(), 2);
    }

    #[test]
    fn times_go_both_ways() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        // (a zone taken off (#577); the fraction kept (#578))
        assert!(parse_ms("2026-01-01T12:00:00+02:00") < parse_ms("2026-01-01T11:00:00Z"));
        assert_eq!(parse_ms("1970-01-01T01:00:00.250+01:00"), Some(250));
        assert_eq!(format_ms(1250), "1970-01-01T00:00:01.250000Z");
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
        assert_eq!(b[0].3, parse_ms("2026-01-03T00:00:00Z").unwrap());
        assert_eq!(b[1].2, PathBuf::from("/a/d&e.png"));
        assert!(text[b[0].1..].starts_with("\n  <bookmark"));
        // (single quotes, a line break before them (#580))
        let odd = format!("{HEAD}  <bookmark\n    href='file:///a/x.txt' added='2026-03-01T00:00:00Z'/>\n</xbel>\n");
        assert_eq!(bookmarks(&odd)[0].2, PathBuf::from("/a/x.txt"));
    }

    /// names kept whole: a space at the end, a line break, bytes that aren't text (#584)
    #[test]
    fn stars_keep_odd_names() {
        use std::os::unix::ffi::OsStrExt;
        let odd = vec![PathBuf::from("/a/notes "), PathBuf::from("/a/notes"), PathBuf::from("/a/two\nlines"), PathBuf::from(std::ffi::OsStr::from_bytes(b"/a/\xff\\x")), PathBuf::from("/a/x\\n")];
        assert_eq!(parse_stars(&stars_text(&odd)), odd);
        assert_eq!(parse_stars("/old/one\n/old/two \n"), vec![PathBuf::from("/old/one"), PathBuf::from("/old/two ")], "a list of before still read");
    }

    /// opened again: times there or not, and Strata's own line counted (#579, #582)
    #[test]
    fn reopened_bookmarks_move_up() {
        let now = "2026-05-05T00:00:00.000000Z";
        let b = reopened("<bookmark href=\"file:///a\" added=\"2020-01-01T00:00:00Z\">\n<info><metadata><bookmark:applications>\n<bookmark:application name=\"gedit\" count=\"3\"/>\n</bookmark:applications></metadata></info>\n</bookmark>", now);
        assert_eq!(attr(&b, "visited"), Some(now));
        assert!(b.contains("name=\"Strata\"") && b.contains("count=\"1\""), "{b}");
        let again = reopened(&b, "2026-06-06T00:00:00.000000Z");
        assert!(again.contains("count=\"2\"") && again.contains("count=\"3\""), "{again}");
        let selfclosed = reopened("<bookmark href='file:///b' added='2020-01-01T00:00:00Z'/>", now);
        assert_eq!(attr(&selfclosed, "visited"), Some(now));
        assert!(selfclosed.ends_with("/>"), "{selfclosed}");
    }

    /// a listed file put in the place of another listed one: one line, where the first was (#772)
    #[test]
    fn a_list_follows_and_has_each_once() {
        let p = |s: &str| PathBuf::from(s);
        let mut v = vec![p("/A/song.ogg"), p("/c"), p("/B/song.ogg"), p("/A/in/x")];
        follow(&mut v, &[(p("/A/song.ogg"), p("/B/song.ogg")), (p("/A/in"), p("/D"))]);
        assert_eq!(v, [p("/B/song.ogg"), p("/c"), p("/D/x")]);
    }
}
