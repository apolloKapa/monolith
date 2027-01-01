//! Small things everything else uses: where your folders are, sizes and dates as text, names.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use crate::i18n::{tr, trf};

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
/// the shell's settings: always ~/.config's, whatever XDG_CONFIG_HOME says (the shell reads them there)
pub fn monolith_settings() -> PathBuf {
    home().join(".config/monolith/next.json")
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

const MONTHS: [&str; 12] = [words!("Jan"), words!("Feb"), words!("Mar"), words!("Apr"), words!("May"), words!("Jun"), words!("Jul"), words!("Aug"), words!("Sep"), words!("Oct"), words!("Nov"), words!("Dec")];

/// how dates are written (Settings): 0 "Today 14:02", 1 2026-12-11 14:02, 2 11 December 2026
/// 14:02, 3 the system's own (the locale's)
pub static DATE_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const LONG_MONTHS: [&str; 12] = [words!("January"), words!("February"), words!("March"), words!("April"), words!("May"), words!("June"), words!("July"), words!("August"), words!("September"), words!("October"), words!("November"), words!("December")];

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
        2 => return format!("{} {} {} {:02}:{:02}", t.tm_mday, tr(LONG_MONTHS[(t.tm_mon.clamp(0, 11)) as usize]), t.tm_year + 1900, t.tm_hour, t.tm_min),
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
        return trf("Today {}", &[&hm]);
    }
    let y = local(now() - 86400);
    if t.tm_year == y.tm_year && t.tm_yday == y.tm_yday {
        return trf("Yesterday {}", &[&hm]);
    }
    format!("{} {} {} {hm}", t.tm_mday, tr(MONTHS[(t.tm_mon.clamp(0, 11)) as usize]), t.tm_year + 1900)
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
    numbered_of(name, n, false)
}

/// …a folder's name has no ending: "monolith-8.2.7" was "monolith-8.2 (1).7" the second time
pub fn numbered_of(name: &std::ffi::OsStr, n: u32, folder: bool) -> std::ffi::OsString {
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
    let at = at.filter(|a| a + 1 < b.len() && !folder);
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
    unique_of(dir, name, false)
}

/// …for a folder's name: the number goes at its end
pub fn unique_folder(dir: &Path, name: &str) -> PathBuf {
    unique_of(dir, name.as_ref(), true)
}

/// a folder itself (not a link to one)
pub fn is_folder(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

pub fn unique_of(dir: &Path, name: &std::ffi::OsStr, folder: bool) -> PathBuf {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    for n in 1..100_000 {
        let p = dir.join(numbered_of(name, n, folder));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    // (every number taken: never the taken name itself, what is written there would replace a
    // file without asking. A number nobody has, from the clock)
    let mut n = odd_number();
    loop {
        let p = dir.join(numbered_of(name, n, folder));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
        n = n.wrapping_add(1);
    }
}

/// a big number from the clock and this process, for a name when every small one is taken
fn odd_number() -> u32 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(0);
    (t ^ (std::process::id() << 20)).max(100_000)
}

/// a small list file changed: read again, changed, written whole through a file beside it, all
/// under a lock other Strata windows wait for. One that is there but can't be read is an error,
/// not an empty list to write over it (#303, #318). `change` gives None to write nothing.
pub fn edit_file(f: &Path, change: impl FnOnce(String) -> Result<Option<String>, String>) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    // (a link, dotfiles kept in a folder of their own: the file it stands for is changed, the link stays)
    let real = std::fs::canonicalize(f);
    let f = real.as_deref().unwrap_or(f);
    let locks = if cfg!(test) { std::env::temp_dir().join("strata-test-locks") } else { config_dir().join("strata") };
    let _ = std::fs::create_dir_all(&locks);
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(locks.join(format!(".{:016x}.lock", fnv(&f.to_string_lossy())))).map_err(|e| trf("Couldn't change {}: {}", &[&(f.display()), &e]))?;
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
    let text = match std::fs::read_to_string(f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(trf("Couldn't read {}, so it was left as it is: {}", &[&(tilde(f)), &e])),
    };
    let Some(new) = change(text)? else { return Ok(()) };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = f.with_file_name(format!(".{name}.strata-{}", std::process::id()));
    // (only yours to read, if it was)
    let rights = std::fs::metadata(f).map(|m| m.permissions());
    std::fs::write(&tmp, new).and_then(|_| rights.map_or(Ok(()), |r| std::fs::set_permissions(&tmp, r))).and_then(|_| std::fs::rename(&tmp, f)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        trf("Couldn't save {}: {}", &[&(tilde(f)), &e])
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
    // (every number taken: see unique_os)
    let mut n = odd_number();
    loop {
        let tail = if ext.is_empty() { format!(" ({n})") } else { format!(" ({n}).{ext}") };
        let p = dir.join(format!("{}{tail}", cut(stem, 255usize.saturating_sub(tail.len()))));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
        n = n.wrapping_add(1);
    }
}

/// whether a folder is there, or None when that isn't known within a moment (a server that is
/// gone, a disk still waking): asked where the window waits for the answer, which froze it
pub fn dir_there(p: &Path) -> Option<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    let q = p.to_path_buf();
    std::thread::spawn(move || {
        let _ = tx.send(q.is_dir());
    });
    rx.recv_timeout(std::time::Duration::from_millis(700)).ok()
}

/// this program's file, to start it again. (Updated while it runs, Linux calls the old file
/// "… (deleted)": the new one is where it was. The name was used as it came, and written into
/// shortcuts that then never started)
pub fn own_exe() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(without_deleted)
}

fn without_deleted(p: PathBuf) -> PathBuf {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let Some(b) = p.as_os_str().as_bytes().strip_suffix(b" (deleted)") else { return p };
    let there = PathBuf::from(std::ffi::OsString::from_vec(b.to_vec()));
    if there.is_file() { there } else { p }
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

/// text from an XML file as it is meant: the five named marks ("amp", "lt"… between & and ;) and
/// the numbered ones ("#38", "#x26"). Only the named ones were read, so a file whose & was
/// written by its number was looked for under a name with that number in it (#993)
pub fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let read = rest[1..].find(';').filter(|e| *e <= 10).and_then(|e| {
            let c = match &rest[1..1 + e] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => {
                    let n = n.strip_prefix('#')?;
                    let v = match n.strip_prefix('x') {
                        Some(h) if h.bytes().all(|b| b.is_ascii_hexdigit()) => u32::from_str_radix(h, 16).ok()?,
                        None if n.bytes().all(|b| b.is_ascii_digit()) => n.parse::<u32>().ok()?,
                        _ => return None,
                    };
                    char::from_u32(v).filter(|c| *c != '\0')?
                }
            };
            Some((c, e + 2))
        });
        match read {
            Some((c, n)) => {
                out.push(c);
                rest = &rest[n..];
            }
            // (not one of them: an & as it is)
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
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
    output_while(c, most, &|| true)
}

/// …stopped too (None) as soon as `live` says its output is no longer wanted: a quick look
/// gone on to the next thing waited for the last one's ffprobe or pdfinfo (#935)
pub fn output_while(c: &mut std::process::Command, most: std::time::Duration, live: &dyn Fn() -> bool) -> Option<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    // (a group of its own: out of time, what it started ends with it. One of those left alone
    // kept the pipe open, and the wait for the last of its words never ended (#58))
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let pid = child.id() as libc::pid_t;
    // (what it says, kept as it comes: all of it is there when the pipe closes)
    type Said = std::sync::Arc<(std::sync::Mutex<Vec<u8>>, std::sync::atomic::AtomicBool)>;
    let take = |r: Option<Box<dyn Read + Send>>| -> Said {
        let said: Said = Default::default();
        let s2 = said.clone();
        std::thread::spawn(move || {
            if let Some(mut r) = r {
                let mut buf = [0u8; 16 * 1024];
                while let Ok(n) = r.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    s2.0.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&buf[..n]);
                }
            }
            s2.1.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        said
    };
    let out = take(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = take(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let end = std::time::Instant::now() + most;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if live() && std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                if unsafe { libc::kill(-pid, libc::SIGKILL) } != 0 {
                    let _ = child.kill();
                }
                let _ = child.wait();
                return None;
            }
        }
    };
    // (it has ended: its words are all there, unless something it left behind holds the pipe.
    // That one isn't waited for: a moment for what is still on its way, no more)
    let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
    let done = |s: &Said| s.1.load(std::sync::atomic::Ordering::SeqCst);
    while !(done(&out) && done(&err)) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let words = |s: &Said| std::mem::take(&mut *s.0.lock().unwrap_or_else(|e| e.into_inner()));
    Some(std::process::Output { status, stdout: words(&out), stderr: words(&err) })
}

/// a program run to its end, given `most` (then stopped, with what it started): how it ended.
/// None when it couldn't start or took longer. A helper that never ends held its caller for
/// good: a worker, or the window itself (#58)
pub fn status_within(c: &mut std::process::Command, most: std::time::Duration) -> Option<std::process::ExitStatus> {
    use std::os::unix::process::CommandExt;
    let mut child = c.stdin(std::process::Stdio::null()).process_group(0).spawn().ok()?;
    let pid = child.id() as libc::pid_t;
    let end = std::time::Instant::now() + most;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Some(st),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                if unsafe { libc::kill(-pid, libc::SIGKILL) } != 0 {
                    let _ = child.kill();
                }
                let _ = child.wait();
                return None;
            }
        }
    }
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

/// the room left on the drive a folder is on, in bytes
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut v: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut v) } == 0).then(|| v.f_bavail as u64 * v.f_frsize as u64)
}

/// a whole file, if it is no bigger than `most` bytes now (the size a folder's list gave can be
/// old: a file that grew since was read whole, however big)
pub fn read_within(path: &Path, most: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(path).ok()?.take(most + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= most).then_some(b)
}

#[cfg(test)]
mod tests {
    fn running(what: &str) -> bool {
        std::process::Command::new("pgrep").args(["-f", what]).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
    }

    /// a helper's words come at once when it has ended, whatever it left running holds the pipe;
    /// one out of time ends with everything it started (#58)
    #[test]
    fn an_updated_program_is_found_again() {
        let d = std::env::temp_dir().join(format!("own-exe-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("app"), "x").unwrap();
        assert_eq!(without_deleted(d.join("app (deleted)")), d.join("app"));
        assert_eq!(without_deleted(d.join("gone (deleted)")), d.join("gone (deleted)"));
        assert_eq!(without_deleted(d.join("app")), d.join("app"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_helper_is_never_waited_for_past_its_time() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let o = super::output_within(std::process::Command::new("sh").args(["-c", "sleep 4.123 & echo hi"]), Duration::from_secs(20)).unwrap();
        assert_eq!(o.stdout, b"hi\n");
        assert!(t.elapsed() < Duration::from_secs(2), "waited {:?} for the one left behind", t.elapsed());
        let t = Instant::now();
        assert!(super::output_within(std::process::Command::new("sh").args(["-c", "sleep 31.457 & sleep 31.457"]), Duration::from_millis(300)).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!running("sleep 31.457"), "what it started went on");
        assert_eq!(super::status_within(std::process::Command::new("sh").args(["-c", "exit 3"]), Duration::from_secs(5)).and_then(|s| s.code()), Some(3));
        let t = Instant::now();
        assert!(super::status_within(std::process::Command::new("sh").args(["-c", "sleep 32.468 & wait"]), Duration::from_millis(200)).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!running("sleep 32.468"));
    }

    #[test]
    fn only_a_file_within_the_limit_is_read_whole() {
        let p = std::env::temp_dir().join(format!("strata-within-{}", std::process::id()));
        std::fs::write(&p, vec![1u8; 1000]).unwrap();
        assert_eq!(super::read_within(&p, 1000).map(|b| b.len()), Some(1000));
        assert!(super::read_within(&p, 999).is_none());
        let _ = std::fs::remove_file(&p);
    }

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

    /// marks in XML text by name or by number; what isn't one stays as it is (#993)
    #[test]
    fn xml_marks_are_read_by_name_and_by_number() {
        assert_eq!(xml_unescape("A&#38;B &#x26; C&amp;D"), "A&B & C&D");
        assert_eq!(xml_unescape("&lt;a&gt; &quot;b&quot; &apos;c&apos; &#228;&#x1F600;"), "<a> \"b\" 'c' ä😀");
        // (read once only: the name of a mark, written out, is not read again)
        assert_eq!(xml_unescape("&amp;lt; &amp;#38;"), "&lt; &#38;");
        for plain in ["a & b; c", "&bogus;", "&#;", "&#x;", "&#xZZ;", "&#+38;", "&#0;", "&#1114112;", "tail &", "&amp"] {
            assert_eq!(xml_unescape(plain), plain);
        }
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

/// …of any bytes (a name that isn't text)
pub fn shell_quote_bytes(s: &[u8]) -> Vec<u8> {
    let mut out = vec![b'\''];
    for b in s {
        if *b == b'\'' { out.extend(b"'\\''") } else { out.push(*b) }
    }
    out.push(b'\'');
    out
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
