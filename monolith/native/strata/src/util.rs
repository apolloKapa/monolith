//! Small things everything else uses: where your folders are, sizes and dates as text, names.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn xdg(var: &str, def: &str) -> PathBuf {
    match std::env::var_os(var).filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => home().join(def),
    }
}
pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}
pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}
pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}
pub fn state_dir() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state")
}

/// your data folder, then the system's (icons, mime types, applications are looked for in each)
pub fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![data_dir()];
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for d in sys.split(':').filter(|d| !d.is_empty()) {
        let p = PathBuf::from(d);
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// whether a program is installed (on PATH)
pub fn has(cmd: &str) -> bool {
    which(cmd).is_some()
}

pub fn which(cmd: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var("PATH").unwrap_or_default();
    path.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join(cmd)).find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// 1536 -> "1.5 KiB"
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if v >= 100.0 { format!("{v:.0} {}", UNITS[u]) } else { format!("{v:.1} {}", UNITS[u]) }
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn local(secs: i64) -> libc::tm {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm
}

/// when the day `secs` is in began, and its year (local time)
pub fn day_start(secs: i64) -> i64 {
    let t = local(secs);
    secs - (t.tm_hour as i64 * 3600 + t.tm_min as i64 * 60 + t.tm_sec as i64)
}

pub fn year_start(secs: i64) -> i64 {
    let t = local(secs);
    day_start(secs) - t.tm_yday as i64 * 86400
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// how dates are written (Settings): 0 "Today 14:02", 1 2026-12-11 14:02, 2 11 December 2026
/// 14:02, 3 the system's own (the locale's)
pub static DATE_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const LONG_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// strftime, in the system's language and ways
pub fn strftime(secs: i64, format: &str) -> String {
    let t = local(secs);
    let Ok(f) = std::ffi::CString::new(format) else { return String::new() };
    let mut buf = vec![0u8; 256];
    let n = unsafe { libc::strftime(buf.as_mut_ptr() as *mut libc::c_char, buf.len(), f.as_ptr(), &t) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// the date the way the setting says
pub fn time_text(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let t = local(secs);
    match DATE_STYLE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => return format!("{:04}-{:02}-{:02} {:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min),
        2 => return format!("{} {} {} {:02}:{:02}", t.tm_mday, LONG_MONTHS[(t.tm_mon.clamp(0, 11)) as usize], t.tm_year + 1900, t.tm_hour, t.tm_min),
        3 => {
            // (the locale's date and time, without the seconds where it can)
            let s = strftime(secs, "%x %H:%M");
            if !s.is_empty() {
                return s;
            }
        }
        _ => {}
    }
    friendly(secs)
}

/// "Today 14:02", "Yesterday 09:11", "12 Dec 2026 14:02"
pub fn friendly(secs: i64) -> String {
    let (t, n) = (local(secs), local(now()));
    let hm = format!("{:02}:{:02}", t.tm_hour, t.tm_min);
    if t.tm_year == n.tm_year && t.tm_yday == n.tm_yday {
        return format!("Today {hm}");
    }
    let y = local(now() - 86400);
    if t.tm_year == y.tm_year && t.tm_yday == y.tm_yday {
        return format!("Yesterday {hm}");
    }
    format!("{} {} {} {hm}", t.tm_mday, MONTHS[(t.tm_mon.clamp(0, 11)) as usize], t.tm_year + 1900)
}

/// the time as a trash record writes it: 2026-12-11T14:02:33
pub fn iso_time(secs: i64) -> String {
    let t = local(secs);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
}

/// names the way people sort them: "file2" before "file10", capitals and small letters together
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    // (on the bytes, nothing allocated: it made a String of every run of digits and was most of
    // what sorting and filtering a big folder cost. The order is the same, natural_tests)
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    loop {
        match (i < x.len(), j < y.len()) {
            (false, false) => return a.cmp(b),
            (false, true) => return Ordering::Less,
            (true, false) => return Ordering::Greater,
            _ => {}
        }
        let (p, q) = (x[i], y[j]);
        if p.is_ascii_digit() && q.is_ascii_digit() {
            let ei = i + x[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            let ej = j + y[j..].iter().take_while(|c| c.is_ascii_digit()).count();
            let (mt, nt) = (a[i..ei].trim_start_matches('0'), b[j..ej].trim_start_matches('0'));
            let o = mt.len().cmp(&nt.len()).then_with(|| mt.cmp(nt));
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (ei, ej);
        } else if p < 0x80 && q < 0x80 {
            let o = p.to_ascii_lowercase().cmp(&q.to_ascii_lowercase());
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (i + 1, j + 1);
        } else {
            let (pc, qc) = (a[i..].chars().next().unwrap(), b[j..].chars().next().unwrap());
            let o = pc.to_lowercase().cmp(qc.to_lowercase());
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (i + pc.len_utf8(), j + qc.len_utf8());
        }
    }
}

/// "song.tar.gz" -> ("song", "tar.gz"); "notes" -> ("notes", ""); ".bashrc" -> (".bashrc", "")
pub fn split_ext(name: &str) -> (&str, &str) {
    let body = name.trim_start_matches('.');
    let lead = name.len() - body.len();
    let Some(dot) = body.rfind('.') else { return (name, "") };
    let mut at = lead + dot;
    // (a doubled ending: .tar.gz, .tar.xz…)
    let stem = &name[..at];
    if let Some(d2) = stem[lead..].rfind('.') {
        if &stem[lead + d2 + 1..] == "tar" {
            at = lead + d2;
        }
    }
    if at + 1 >= name.len() {
        return (name, "");
    }
    (&name[..at], &name[at + 1..])
}

/// "name (n).ext" made from a name's own bytes: one that isn't UTF-8 keeps its spelling, where
/// text made of it turned the odd bytes into "�" and named the copy something else (#99)
pub fn numbered(name: &std::ffi::OsStr, n: u32) -> std::ffi::OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let b = name.as_bytes();
    let lead = b.iter().take_while(|c| **c == b'.').count();
    let mut at = b[lead..].iter().rposition(|c| *c == b'.').map(|d| lead + d);
    // (a doubled ending: .tar.gz, .tar.xz…)
    if let Some(a) = at {
        if let Some(d2) = b[lead..a].iter().rposition(|c| *c == b'.') {
            if &b[lead + d2 + 1..a] == b"tar" {
                at = Some(lead + d2);
            }
        }
    }
    let at = at.filter(|a| a + 1 < b.len());
    let (stem, ext) = match at {
        Some(a) => (&b[..a], &b[a..]),
        None => (b, &b[b.len()..]),
    };
    // (never longer than a name may be: the name itself is cut, its number and ending kept (#774))
    let tail = format!(" ({n})").len() + ext.len();
    let mut end = stem.len().min(255usize.saturating_sub(tail));
    while end < stem.len() && end > 0 && (stem[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    let mut out = stem[..end].to_vec();
    out.extend_from_slice(format!(" ({n})").as_bytes());
    out.extend_from_slice(ext);
    std::ffi::OsString::from_vec(out)
}

/// text cut to so many bytes, between two letters
pub fn cut(s: &str, most: usize) -> &str {
    let mut end = s.len().min(most);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// `unique` for a name as its bytes are
pub fn unique_os(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    for n in 1..100_000 {
        let p = dir.join(numbered(name, n));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    first
}

/// a small list file changed: read again, changed, written whole through a file beside it, all
/// under a lock other Strata windows wait for. One that is there but can't be read is an error,
/// not an empty list to write over it (#303, #318). `change` gives None to write nothing.
pub fn edit_file(f: &Path, change: impl FnOnce(String) -> Result<Option<String>, String>) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    let locks = config_dir().join("strata");
    let _ = std::fs::create_dir_all(&locks);
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(locks.join(format!(".{:016x}.lock", fnv(&f.to_string_lossy())))).map_err(|e| format!("Couldn't change {}: {e}", f.display()))?;
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
    let text = match std::fs::read_to_string(f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Couldn't read {}, so it was left as it is: {e}", tilde(f))),
    };
    let Some(new) = change(text)? else { return Ok(()) };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = f.with_file_name(format!(".{name}.strata-{}", std::process::id()));
    std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, f)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't save {}: {e}", tilde(f))
    })
}

/// a name in `dir` nothing has yet: "name.ext", then "name (1).ext", "name (2).ext"…
pub fn unique(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = split_ext(name);
    for n in 1..100_000 {
        let tail = if ext.is_empty() { format!(" ({n})") } else { format!(" ({n}).{ext}") };
        let cand = format!("{}{tail}", cut(stem, 255usize.saturating_sub(tail.len())));
        let p = dir.join(cand);
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    first
}

/// a path as a file:// address (what the clipboard and the trash records use)
pub fn uri_of(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    format!("file://{}", pct_encode_bytes(path.as_os_str().as_bytes()))
}

/// this computer's name
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    if unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) } != 0 {
        return String::new();
    }
    let n = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

pub fn pct_encode(s: &str) -> String {
    pct_encode_bytes(s.as_bytes())
}

/// …of any bytes (a path that isn't UTF-8 kept as it is (#99))
pub fn pct_encode_bytes(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn pct_decode(s: &str) -> String {
    String::from_utf8_lossy(&pct_decode_bytes(s)).into_owned()
}

/// …to the bytes as they were
pub fn pct_decode_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

pub fn path_of_uri(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = uri.trim().strip_prefix("file://")?;
    // (file://host/path: only this computer's; another computer's path isn't one here (#309))
    let rest = if rest.starts_with('/') {
        rest
    } else {
        let slash = rest.find('/')?;
        let host = &rest[..slash];
        if !host.eq_ignore_ascii_case("localhost") && host != hostname() {
            return None;
        }
        &rest[slash..]
    };
    // (its bytes as they were: a name that isn't UTF-8 kept (#99))
    Some(PathBuf::from(std::ffi::OsString::from_vec(pct_decode_bytes(rest))))
}

/// a stable hash for cache file names
pub fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// "~/Music" for a path in your home folder
pub fn tilde(path: &Path) -> String {
    let h = home();
    match path.strip_prefix(&h) {
        Ok(r) if !h.as_os_str().is_empty() => {
            if r.as_os_str().is_empty() { "~".into() } else { format!("~/{}", r.to_string_lossy()) }
        }
        _ => path.to_string_lossy().into_owned(),
    }
}

/// "~/Music" or "$HOME/x" typed into the path bar, as a path
pub fn expand(text: &str) -> PathBuf {
    let t = text.trim();
    if t == "~" {
        return home();
    }
    if let Some(r) = t.strip_prefix("~/") {
        return home().join(r);
    }
    if let Some(p) = path_of_uri(t) {
        return p;
    }
    PathBuf::from(t)
}

/// a program's output, given `most` to finish (then stopped): None when it couldn't start or
/// took longer. stderr is read too unless it was sent elsewhere
pub fn output_within(c: &mut std::process::Command, most: std::time::Duration) -> Option<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let take = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut v);
            }
            v
        })
    };
    let out = take(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = take(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let end = std::time::Instant::now() + most;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    Some(std::process::Output { status, stdout: out.join().ok()?, stderr: err.join().ok()? })
}

/// `gio`, saying its words in English whatever the desktop's language: its answers are read
/// ("local path:", its questions); in Greek one connected was taken for failed (#719)
pub fn gio() -> std::process::Command {
    let mut c = std::process::Command::new("gio");
    c.env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C");
    c
}

/// a path typed as seen from `here`: "photos" and "../photos" there, not in the folder Strata
/// started in (#636); ".." and "." taken out
pub fn absolute_in(here: &Path, p: &Path) -> PathBuf {
    use std::path::Component;
    let joined = if p.is_absolute() { p.to_path_buf() } else { here.join(p) };
    let mut out = PathBuf::from("/");
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            _ => {}
        }
    }
    out
}

/// a folder's path being typed, completed (Tab in the path bar): the last part filled in as far
/// as the folders there agree, and the folders it could be (none: nothing there starts so)
pub fn complete_folder(typed: &str, hidden: bool) -> (String, Vec<String>) {
    if typed.trim() == "~" {
        return ("~/".into(), Vec::new());
    }
    let Some(cut) = typed.rfind('/') else { return (typed.to_string(), Vec::new()) };
    let (head, word) = typed.split_at(cut + 1);
    let dir = expand(head);
    let Ok(rd) = std::fs::read_dir(&dir) else { return (typed.to_string(), Vec::new()) };
    let mut folders: Vec<String> = rd
        .flatten()
        .filter(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| hidden || word.starts_with('.') || !n.starts_with('.'))
        .collect();
    folders.sort_by(|a, b| natural_cmp(a, b));
    // (the same letters first; else any case: "mu" finds Music)
    let mut found: Vec<String> = folders.iter().filter(|n| n.starts_with(word)).cloned().collect();
    if found.is_empty() {
        let w = word.to_lowercase();
        found = folders.into_iter().filter(|n| n.to_lowercase().starts_with(&w)).collect();
    }
    match found.as_slice() {
        [] => (typed.to_string(), found),
        [one] => (format!("{head}{one}/"), found),
        [first, rest @ ..] => {
            // (as far as they all agree, letters compared in any case)
            let mut n = first.chars().count();
            for o in rest {
                n = n.min(first.chars().zip(o.chars()).take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase())).count());
            }
            let common: String = first.chars().take(n).collect();
            if common.chars().count() > word.chars().count() { (format!("{head}{common}"), found) } else { (typed.to_string(), found) }
        }
    }
}

/// a program started on its own: it outlives this window and never becomes a zombie of it
pub fn spawn_detached(cmd: &mut std::process::Command) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a name that isn't UTF-8 keeps its bytes in a numbered copy and in an address (#99); another
    /// computer's address isn't a path here (#309)
    #[test]
    fn typed_paths_are_from_the_folder_shown() {
        let here = Path::new("/home/u/Pictures");
        assert_eq!(absolute_in(here, Path::new("photos")), PathBuf::from("/home/u/Pictures/photos"));
        assert_eq!(absolute_in(here, Path::new("../Music/./a")), PathBuf::from("/home/u/Music/a"));
        assert_eq!(absolute_in(here, Path::new("/etc/../tmp")), PathBuf::from("/tmp"));
    }

    #[test]
    fn odd_names_keep_their_bytes() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let odd = std::ffi::OsString::from_vec(b"caf\xe9.tar.gz".to_vec());
        assert_eq!(numbered(&odd, 2).as_bytes(), b"caf\xe9 (2).tar.gz");
        assert_eq!(numbered(std::ffi::OsStr::new(".bashrc"), 1), ".bashrc (1)");
        assert_eq!(numbered(std::ffi::OsStr::new("a."), 1), "a. (1)");
        let p = Path::new("/tmp").join(&odd);
        assert_eq!(path_of_uri(&uri_of(&p)).unwrap(), p);
        assert_eq!(path_of_uri("file://localhost/etc/x").unwrap(), Path::new("/etc/x"));
        assert!(path_of_uri("file://some-other-box/etc/x").is_none());
    }

    #[test]
    fn folders_are_completed() {
        let d = std::env::temp_dir().join(format!("strata-complete-{}", std::process::id()));
        for f in ["Music", "Musicals", "Movies", ".config", "Pictures"] {
            std::fs::create_dir_all(d.join(f)).unwrap();
        }
        std::fs::write(d.join("Mustard.txt"), "a file").unwrap();
        let at = |w: &str| format!("{}/{w}", d.display());
        // (one folder: all of it, and a slash to go on)
        assert_eq!(complete_folder(&at("Pi"), false).0, at("Pictures/"));
        // (several: as far as they agree, and which they are; files aren't offered)
        let (text, found) = complete_folder(&at("Mu"), false);
        assert_eq!(text, at("Music"));
        assert_eq!(found, vec!["Music".to_string(), "Musicals".to_string()]);
        // (any case when the same letters find none)
        assert_eq!(complete_folder(&at("pic"), false).0, at("Pictures/"));
        // (nothing: left as it was)
        assert_eq!(complete_folder(&at("Zz"), false), (at("Zz"), Vec::new()));
        // (hidden folders only when asked for, or typed with their dot)
        assert!(complete_folder(&at(""), false).1.iter().all(|n| !n.starts_with('.')));
        assert_eq!(complete_folder(&at(".c"), false).0, at(".config/"));
        assert_eq!(complete_folder("~", false).0, "~/");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_sort_like_people_expect() {
        let mut v = vec!["file10.txt", "File2.txt", "file1.txt", "apple", "Banana", "file02.txt"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["apple", "Banana", "file1.txt", "File2.txt", "file02.txt", "file10.txt"]);
    }

    #[test]
    fn endings() {
        assert_eq!(split_ext("song.mp3"), ("song", "mp3"));
        assert_eq!(split_ext("back.up.tar.gz"), ("back.up", "tar.gz"));
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext(".config.json"), (".config", "json"));
        assert_eq!(split_ext("notes"), ("notes", ""));
        assert_eq!(split_ext("odd."), ("odd.", ""));
    }

    #[test]
    fn addresses_round_trip() {
        let p = Path::new("/home/someone/My Music/50% off #1 (é).flac");
        let u = uri_of(p);
        assert!(u.starts_with("file:///home/someone/My%20Music/50%25%20off%20%231%20%28"));
        assert_eq!(path_of_uri(&u).unwrap(), p);
        assert_eq!(path_of_uri("file://localhost/tmp/x").unwrap(), Path::new("/tmp/x"));
        assert_eq!(pct_decode("100%"), "100%");
        assert_eq!(pct_decode("a%2"), "a%2");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1536), "1.5 KiB");
        assert_eq!(size_text(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn a_free_name() {
        let d = std::env::temp_dir().join(format!("strata-unique-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(unique(&d, "a.txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), "").unwrap();
        assert_eq!(unique(&d, "a.txt"), d.join("a (1).txt"));
        std::fs::write(d.join("a (1).txt"), "").unwrap();
        assert_eq!(unique(&d, "a.txt"), d.join("a (2).txt"));
        std::fs::write(d.join("x.tar.gz"), "").unwrap();
        assert_eq!(unique(&d, "x.tar.gz"), d.join("x (1).tar.gz"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// a name against a pattern as shells have them: * anything, ? one, [abc] / [a-z] / [!x] one of
pub fn glob_match(pattern: &str, name: &str, case: bool) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = if case { (pattern.chars().collect(), name.chars().collect()) } else { (pattern.to_lowercase().chars().collect(), name.to_lowercase().chars().collect()) };
    fn class(p: &[char], c: char) -> Option<(bool, usize)> {
        // (the class's end, and whether c is in it)
        let mut i = 1;
        let not = matches!(p.get(1), Some('!') | Some('^'));
        if not {
            i += 1;
        }
        let mut hit = false;
        let mut first = true;
        while i < p.len() && (p[i] != ']' || first) {
            first = false;
            if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
                if p[i] <= c && c <= p[i + 2] {
                    hit = true;
                }
                i += 3;
            } else {
                if p[i] == c {
                    hit = true;
                }
                i += 1;
            }
        }
        (i < p.len()).then_some((hit != not, i + 1))
    }
    fn go(p: &[char], n: &[char]) -> bool {
        let (mut pi, mut ni) = (0, 0);
        let mut back: Option<(usize, usize)> = None;
        while ni < n.len() {
            let step = match p.get(pi) {
                Some('*') => {
                    back = Some((pi, ni));
                    pi += 1;
                    continue;
                }
                Some('?') => Some(pi + 1),
                Some('[') => match class(&p[pi..], n[ni]) {
                    Some((true, len)) => Some(pi + len),
                    Some((false, _)) => None,
                    None => (n[ni] == '[').then_some(pi + 1),
                },
                Some(c) => (*c == n[ni]).then_some(pi + 1),
                None => None,
            };
            match step {
                Some(np) => {
                    pi = np;
                    ni += 1;
                }
                None => match back {
                    Some((bp, bn)) => {
                        pi = bp + 1;
                        ni = bn + 1;
                        back = Some((bp, bn + 1));
                    }
                    None => return false,
                },
            }
        }
        p[pi..].iter().all(|c| *c == '*')
    }
    go(&p, &n)
}

/// a user's name (its number when it has none)
pub fn user_name(uid: u32) -> String {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let r = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r == 0 && !out.is_null() && !pw.pw_name.is_null() {
        unsafe { std::ffi::CStr::from_ptr(pw.pw_name) }.to_string_lossy().into_owned()
    } else {
        uid.to_string()
    }
}

/// a group's name (its number when it has none)
pub fn group_name(gid: u32) -> String {
    let mut gr: libc::group = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16384];
    let mut out: *mut libc::group = std::ptr::null_mut();
    let r = unsafe { libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r == 0 && !out.is_null() && !gr.gr_name.is_null() {
        unsafe { std::ffi::CStr::from_ptr(gr.gr_name) }.to_string_lossy().into_owned()
    } else {
        gid.to_string()
    }
}

/// the groups you are in (a file of yours can be given to any of them)
pub fn my_groups() -> Vec<(u32, String)> {
    let n = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
    let mut v = vec![0 as libc::gid_t; n.max(0) as usize];
    let n = unsafe { libc::getgroups(v.len() as libc::c_int, v.as_mut_ptr()) };
    v.truncate(n.max(0) as usize);
    let me = unsafe { libc::getegid() };
    if !v.contains(&me) {
        v.insert(0, me);
    }
    v.sort();
    v.dedup();
    v.into_iter().map(|g| (g, group_name(g))).collect()
}

/// a word for sh, quoted so nothing in it is taken as the shell's
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod glob_tests {
    use super::*;

    #[test]
    fn patterns_match_as_shells_have_them() {
        assert!(glob_match("*.jpg", "Photo 1.JPG", false));
        assert!(!glob_match("*.jpg", "Photo 1.JPG", true));
        assert!(glob_match("photo-?.jpg", "photo-3.jpg", false));
        assert!(!glob_match("photo-?.jpg", "photo-13.jpg", false));
        assert!(glob_match("[a-c]*", "beach.png", false));
        assert!(!glob_match("[!a-c]*", "beach.png", false));
        assert!(glob_match("*", "", false));
        assert!(glob_match("a*b*c", "aXXbYYc", false));
        assert!(!glob_match("a*b*c", "aXXbYY", false));
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn dates_are_written_as_asked() {
        let t = 1_700_000_000;
        DATE_STYLE.store(1, std::sync::atomic::Ordering::Relaxed);
        assert!(time_text(t).starts_with("2023-11-1"));
        DATE_STYLE.store(2, std::sync::atomic::Ordering::Relaxed);
        assert!(time_text(t).contains("November 2023"));
        DATE_STYLE.store(0, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod natural_tests {
    use std::cmp::Ordering;
    /// the order as it was (allocating): the new one must agree on every pair
    fn old_natural_cmp(a: &str, b: &str) -> Ordering {
        let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
        loop {
            match (x.peek().copied(), y.peek().copied()) {
                (None, None) => return a.cmp(b),
                (None, _) => return Ordering::Less,
                (_, None) => return Ordering::Greater,
                (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                    let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                        let mut s = String::new();
                        while let Some(c) = it.peek().copied().filter(|c| c.is_ascii_digit()) {
                            s.push(c);
                            it.next();
                        }
                        s
                    };
                    let (m, n) = (take(&mut x), take(&mut y));
                    let (mt, nt) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                    let o = mt.len().cmp(&nt.len()).then_with(|| mt.cmp(nt));
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                (Some(p), Some(q)) => {
                    let o = p.to_lowercase().cmp(q.to_lowercase());
                    if o != Ordering::Equal {
                        return o;
                    }
                    x.next();
                    y.next();
                }
            }
        }
    }

    #[test]
    fn same_order_as_before() {
        let names = ["file-2.txt", "file-10.txt", "File-2.txt", "file-02.txt", "file-002.txt", "a", "A", "ab", "a1", "a01", "a1b", "a10b", "", "0", "00", "007", "7", "été", "Été", "etE", "Ünïcödé", "ünïcödé9", "ünïcödé10", "日本2", "日本10", "x٣", "x3", "K", "k", "ǅ", "ǆ", "song.tar.gz", "Song.tar.gz", "IMG_0001.JPG", "IMG_1.jpg", "img_0001.jpg", "99999999999999999999999", "100000000000000000000000", "a b", "a  b", "a-b", "a_b", ".hidden", "..x"];
        for x in names {
            for y in names {
                assert_eq!(super::natural_cmp(x, y), old_natural_cmp(x, y), "{x:?} vs {y:?}");
            }
        }
        assert_eq!(super::natural_cmp("file-2", "file-10"), Ordering::Less);
    }
}
