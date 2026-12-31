//! Small helpers: paths, shell words, natural sorting, names from file names, time.

use regex::Regex;
use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

// ---- paths (as strings, like the library stores them) ------------------------------------------

/// this program's file, to start it again. (Updated while it runs, Linux calls the old file
/// "… (deleted)": the new one is where it was. The name was used as it came, and written into
/// shortcuts that then never started)
pub fn own_exe() -> std::io::Result<std::path::PathBuf> {
    std::env::current_exe().map(without_deleted)
}

fn without_deleted(p: std::path::PathBuf) -> std::path::PathBuf {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let Some(b) = p.as_os_str().as_bytes().strip_suffix(b" (deleted)") else { return p };
    let there = std::path::PathBuf::from(std::ffi::OsString::from_vec(b.to_vec()));
    if there.is_file() { there } else { p }
}

pub fn home() -> String {
    std::env::var("HOME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "/".into())
}

pub fn xdg(var: &str, fallback: &str) -> String {
    std::env::var(var).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| join(&home(), fallback))
}

pub fn config_home() -> String {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn data_home() -> String {
    xdg("XDG_DATA_HOME", ".local/share")
}

/// os.path.join: an absolute second part replaces the first
pub fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        return b.to_string();
    }
    if a.ends_with('/') { format!("{a}{b}") } else { format!("{a}/{b}") }
}

pub fn joins(parts: &[&str]) -> String {
    let mut out = String::new();
    for p in parts {
        out = join(&out, p);
    }
    out
}

/// os.path.dirname
pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => {
            let head = &p[..i];
            let trimmed = head.trim_end_matches('/');
            if trimmed.is_empty() { "/".into() } else { trimmed.to_string() }
        }
        None => String::new(),
    }
}

/// os.path.basename
pub fn basename(p: &str) -> String {
    match p.rfind('/') {
        Some(i) => p[i + 1..].to_string(),
        None => p.to_string(),
    }
}

/// os.path.splitext(basename)[0]
pub fn stem(p: &str) -> String {
    let b = basename(p);
    let lead = b.len() - b.trim_start_matches('.').len();
    match b[lead..].rfind('.') {
        Some(i) => b[..lead + i].to_string(),
        None => b,
    }
}

pub fn expanduser(p: &str) -> String {
    if p == "~" {
        return home();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return join(&home(), rest);
    }
    p.to_string()
}

pub fn exists(p: &str) -> bool {
    !p.is_empty() && fs::metadata(p).is_ok()
}

pub fn lexists(p: &str) -> bool {
    !p.is_empty() && fs::symlink_metadata(p).is_ok()
}

pub fn isfile(p: &str) -> bool {
    !p.is_empty() && fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

pub fn isdir(p: &str) -> bool {
    !p.is_empty() && fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

pub fn islink(p: &str) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// os.path.realpath: canonical when it exists, else made absolute as it is
pub fn realpath(p: &str) -> String {
    match fs::canonicalize(p) {
        Ok(r) => r.to_string_lossy().into_owned(),
        Err(_) => abspath(p),
    }
}

/// where a path that may not be there yet really is: the part that is there resolved, the rest as it is
pub fn resolve(p: &str) -> String {
    let full = abspath(p);
    let mut there = full.clone();
    let mut rest: Vec<String> = Vec::new();
    loop {
        if let Ok(r) = fs::canonicalize(&there) {
            return rest.iter().rev().fold(path_str(&r), |at, part| join(&at, part));
        }
        if there == "/" || there.is_empty() {
            return full;
        }
        rest.push(basename(&there));
        there = dirname(&there);
    }
}

/// is `p` the folder `root`, or something inside it? (both resolved)
pub fn within(p: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    p.trim_end_matches('/') == root || p.starts_with(&format!("{root}/"))
}

/// a lock other Vessels see too (a window and a menu shortcut are two of them); let go when it's dropped
pub struct FileLock(fs::File);

impl Drop for FileLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// waits up to `secs` for the lock on this file (made if it isn't there)
pub fn lock_file(path: &str, secs: f64) -> std::io::Result<FileLock> {
    use std::os::fd::AsRawFd;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(secs);
    loop {
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(FileLock(f));
        }
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => {}
            Some(libc::EWOULDBLOCK) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(5)),
            Some(libc::EWOULDBLOCK) => return Err(e),
            // (a drive that has no locks: without one, as it was before)
            _ => return Ok(FileLock(f)),
        }
    }
}

pub fn abspath(p: &str) -> String {
    let full = if p.starts_with('/') {
        p.to_string()
    } else {
        let cwd = std::env::current_dir().map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into());
        join(&cwd, p)
    };
    normpath(&full)
}

pub fn normpath(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    format!("/{}", parts.join("/"))
}

pub fn is_executable(p: &str) -> bool {
    use std::ffi::CString;
    match CString::new(p) {
        Ok(c) => unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 },
        Err(_) => false,
    }
}

pub fn listdir(p: &str) -> Vec<String> {
    match fs::read_dir(p) {
        Ok(rd) => rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    }
}

/// shutil.which over a given PATH
pub fn which_in(name: &str, path: &str) -> Option<String> {
    if name.contains('/') {
        return (isfile(name) && is_executable(name)).then(|| name.to_string());
    }
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let cand = join(dir, name);
        if isfile(&cand) && is_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

/// os.walk, top-down: `visit(dirpath, dirnames, filenames)` may prune `dirnames`; it returns false to stop.
/// Symlinked folders are listed in dirnames but not entered (followlinks=False).
pub fn walk(root: &str, mut visit: impl FnMut(&str, &mut Vec<String>, &[String]) -> bool) {
    let mut stack = vec![root.to_string()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            let is_dir = fs::metadata(ent.path()).map(|m| m.is_dir()).unwrap_or(false);
            if is_dir { dirs.push(name) } else { files.push(name) }
        }
        if !visit(&dir, &mut dirs, &files) {
            return;
        }
        for d in dirs.iter().rev() {
            let full = join(&dir, d);
            if !islink(&full) {
                stack.push(full);
            }
        }
    }
}

// ---- shell words (Python's shlex, POSIX mode) ---------------------------------------------------

pub fn shlex_split(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\\' => {
                in_word = true;
                match chars.next() {
                    Some(n) => cur.push(n),
                    None => return Err("No escaped character".into()),
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(n) => cur.push(n),
                        None => return Err("No closing quotation".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.peek() {
                            Some('"') | Some('\\') => cur.push(chars.next().unwrap()),
                            Some(_) => cur.push('\\'),
                            None => return Err("No closing quotation".into()),
                        },
                        Some(n) => cur.push(n),
                        None => return Err("No closing quotation".into()),
                    }
                }
            }
            _ => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

pub fn shlex_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".into();
    }
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub fn shlex_join<S: AsRef<str>>(words: &[S]) -> String {
    words.iter().map(|w| shlex_quote(w.as_ref())).collect::<Vec<_>>().join(" ")
}

/// an argument as the Exec line of a .desktop file wants it: those aren't shell words. Quoted with "
/// when it has to be, a % written twice, and then what any value in such a file escapes
pub fn desktop_arg(s: &str) -> String {
    let s2 = s.replace('%', "%%");
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c)) {
        return s2;
    }
    let mut q = String::from("\"");
    for c in s2.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            q.push('\\');
        }
        q.push(c);
    }
    q.push('"');
    desktop_value(&q)
}

/// a text as a value in a .desktop file
pub fn desktop_value(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t").replace('\r', "\\r")
}

// ---- searching and natural order --------------------------------------------------------------

/// a text as it's searched in: big and small letters the same, both small sigmas too (a title that ends in Σ
/// has ς there, what is typed has σ)
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        match c {
            'ς' => out.push('σ'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

/// where each script's digits 0 to 9 start
const ZEROS: &[u32] = &[0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6, 0xE50,
    0xED0, 0xF20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620,
    0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10, 0x1D7CE, 0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6];

/// a digit of any script as 0 to 9. (Not ² or ½ or Ⅳ: those stand for a number but aren't digits of one)
fn digit(c: char) -> Option<char> {
    let c = c as u32;
    ZEROS.iter().find(|z| (**z..**z + 10).contains(&c)).and_then(|z| char::from_digit(c - z, 10))
}

/// compares like Python's [int(t) if t.isdigit() else t.lower() for t in re.split(r"(\d+)", s)]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ka = natural_key(a);
    let kb = natural_key(b);
    for (x, y) in ka.iter().zip(kb.iter()) {
        let o = match (x, y) {
            (Chunk::Num(p), Chunk::Num(q)) => {
                let p = p.trim_start_matches('0');
                let q = q.trim_start_matches('0');
                p.len().cmp(&q.len()).then_with(|| p.cmp(q))
            }
            (Chunk::Text(p), Chunk::Text(q)) => p.cmp(q),
            (Chunk::Num(_), Chunk::Text(_)) => Ordering::Less,
            (Chunk::Text(_), Chunk::Num(_)) => Ordering::Greater,
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    ka.len().cmp(&kb.len())
}

enum Chunk {
    Text(String),
    Num(String),
}

fn natural_key(s: &str) -> Vec<Chunk> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut digits = false;
    for c in s.chars() {
        let n = digit(c);
        let d = n.is_some();
        if d != digits {
            out.push(if digits { Chunk::Num(std::mem::take(&mut cur)) } else { Chunk::Text(std::mem::take(&mut cur).to_lowercase()) });
            digits = d;
        }
        cur.push(n.unwrap_or(c));
    }
    out.push(if digits { Chunk::Num(cur) } else { Chunk::Text(cur.to_lowercase()) });
    if digits {
        out.push(Chunk::Text(String::new()));
    }
    out
}

// ---- names -----------------------------------------------------------------------------------

macro_rules! re {
    ($name:ident, $pat:expr) => {
        pub static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(NON_ALNUM, r"[^A-Za-z0-9]+");
re!(NOT_LOWER_ALNUM, r"[^a-z0-9]");
re!(SEPARATORS, r"[-_.]+");
re!(ARCH_WORDS, r"(?i)\b(x64|x86|x86 64|win64|win32|appimage|amd64|linux)\b");
re!(TRAILING_VERSION, r"(\s+v?\d+(\s+\d+)*)+\s*$");
re!(SPACES, r"\s+");
re!(ARCHIVE_SUFFIX, r"(?i)(\.part0*1)?\.(zip|rar|7z|tar|tgz|txz|tbz2|tar\.\w+|7z\.001)$");
re!(BRACKETS, r"[\[({].*?[\])}]");
re!(VERSION_TAIL, r"(?i)\b(v|ver|version|build)\s*\d[\d ]*\b.*$");
re!(RELEASE_WORDS, r"(?i)\b(x64|x86|win64|win32|windows|linux|portable|repack|gog|steamrip|multi\d*)\b");
re!(TRAILING_NUMBERS, r"(\s+\d+)+\s*$");
re!(BAD_DIR_CHARS, r#"[/\\:*?"<>|]+"#);

pub fn slug(name: &str) -> String {
    let s = NON_ALNUM.replace_all(name, "-").trim_matches('-').to_lowercase();
    if s.is_empty() { "game".into() } else { s }
}

/// …for a folder of its own: a name mostly in other letters (東方, Ведьмак 3) keeps next to nothing of itself,
/// so all of those shared one; they get a few letters made from the whole name
pub fn folder_slug(name: &str) -> String {
    let (latin, other) = name.chars().filter(|c| c.is_alphabetic()).fold((0, 0), |(a, b), c| if c.is_ascii() { (a + 1, b) } else { (a, b + 1) });
    if other <= latin {
        return slug(name);
    }
    let sum = name.trim().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{}-{:06x}", slug(name), (sum ^ (sum >> 32)) & 0xff_ffff)
}

fn squash(s: &str) -> String {
    NOT_LOWER_ALNUM.replace_all(&s.to_lowercase(), "").into_owned()
}

/// a space between a lower-case letter and the capital after it (CamelCase → Camel Case)
fn split_camel(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if prev_lower && c.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(c);
        prev_lower = c.is_ascii_lowercase();
    }
    out
}

/// Python's str.islower(): has cased letters and none of them upper-case
fn is_lower(s: &str) -> bool {
    s.chars().any(|c| c.is_lowercase()) && !s.chars().any(|c| c.is_uppercase())
}

pub fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// a name from an executable's path: its file name, or its folder's for generic names
pub fn guess_name(path: &str) -> String {
    let base = stem(path);
    const GENERIC: &[&str] = &["game", "launcher", "start", "play", "setup", "run", "main", "app", "client", "win64",
        "bin", "binaries", "x64", "shipping"];
    let mut words = SEPARATORS.replace_all(&base, " ").trim().to_string();
    let mut parent = path.to_string();
    if GENERIC.contains(&squash(&base).as_str()) || base.to_lowercase().ends_with("-win64-shipping") {
        for _ in 0..4 {
            parent = dirname(&parent);
            let pname = basename(&parent);
            if !pname.is_empty() && !GENERIC.contains(&squash(&pname).as_str()) {
                words = SEPARATORS.replace_all(&pname, " ").trim().to_string();
                break;
            }
        }
    }
    let words = split_camel(&words);
    let words = ARCH_WORDS.replace_all(&words, "").into_owned();
    let words = TRAILING_VERSION.replace_all(words.trim(), "").into_owned();
    let mut words = SPACES.replace_all(&words, " ").trim().to_string();
    if words.is_empty() {
        words = base;
    }
    if is_lower(&words) { cap_first(&words) } else { words }
}

/// a game name from an archive's file name: without extensions, part numbers, [tags] and versions
pub fn archive_name(path: &str) -> String {
    let full = basename(path);
    let base = ARCHIVE_SUFFIX.replace(&full, "").into_owned();
    let base = BRACKETS.replace_all(&base, " ").into_owned();
    let base = SEPARATORS.replace_all(&base, " ").into_owned();
    let base = VERSION_TAIL.replace(&base, "").into_owned();
    let base = RELEASE_WORDS.replace_all(&base, "").into_owned();
    let base = TRAILING_NUMBERS.replace(base.trim(), "").into_owned();
    let mut base = SPACES.replace_all(&base, " ").trim().to_string();
    if base.is_empty() {
        base = full;
    }
    if is_lower(&base) { cap_first(&base) } else { base }
}

pub fn unique_dir(parent: &str, name: &str) -> String {
    let mut name = BAD_DIR_CHARS.replace_all(name, " ").trim().to_string();
    if name.is_empty() {
        name = "Game".into();
    }
    let mut path = join(parent, &name);
    let mut n = 2;
    while lexists(&path) {
        path = join(parent, &format!("{name} ({n})"));
        n += 1;
    }
    path
}

// ---- time ------------------------------------------------------------------------------------

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn now_secs() -> i64 {
    now() as i64
}

fn local_tm(ts: i64) -> libc::tm {
    let t: libc::time_t = ts as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm
}

pub fn strftime(fmt: &str, ts: i64) -> String {
    let tm = local_tm(ts);
    let mut buf = vec![0u8; 128];
    let cfmt = std::ffi::CString::new(fmt).unwrap_or_default();
    let n = unsafe { libc::strftime(buf.as_mut_ptr() as *mut libc::c_char, buf.len(), cfmt.as_ptr(), &tm) };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// time.ctime()
pub fn ctime(ts: i64) -> String {
    let tm = local_tm(ts);
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {:2} {:02}:{:02}:{:02} {}", DAYS[tm.tm_wday as usize % 7], MONTHS[tm.tm_mon as usize % 12],
            tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_year + 1900)
}

/// the day a moment falls on here, counted from 1 January 1970. (By its date: the day a clock goes forward has
/// only 23 hours)
fn local_day(ts: i64) -> i64 {
    let tm = local_tm(ts);
    let (y, m, d) = (tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64);
    // (the year from March on, so its leap day is the last one)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub fn human_time(secs: i64) -> String {
    if secs < 60 {
        return if secs > 0 { "under a minute".into() } else { "never".into() };
    }
    let (h, m) = ((secs / 60) / 60, (secs / 60) % 60);
    if h > 0 { format!("{h}h {m}m") } else { format!("{m}m") }
}

pub fn human_when(ts: i64) -> String {
    when(ts, now_secs())
}

fn when(ts: i64, now: i64) -> String {
    if ts == 0 {
        return "never".into();
    }
    let days = local_day(now) - local_day(ts);
    match days {
        d if d <= 0 => "today".into(),
        1 => "yesterday".into(),
        d if d < 30 => format!("{d} days ago"),
        _ => strftime("%d %b %Y", ts),
    }
}

pub fn random_hex(n: usize) -> String {
    let mut buf = vec![0u8; n.div_ceil(2)];
    let _ = getrandom::fill(&mut buf);
    let mut s = hex::encode(buf);
    s.truncate(n);
    s
}

pub fn new_id() -> String {
    random_hex(12)
}

/// the environment, without what isn't text (reading it all at once panics over one such variable)
pub fn env_vars() -> impl Iterator<Item = (String, String)> {
    std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// a home of their own for the tests that read and write files: never the user's
#[cfg(test)]
pub mod scratch {
    use super::*;
    use std::sync::{Mutex, MutexGuard, Once};

    static ONE: Mutex<()> = Mutex::new(());
    static ENV: Once = Once::new();

    pub struct Home {
        pub dir: String,
        _one: MutexGuard<'static, ()>,
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// an empty home, for one test at a time
    pub fn home() -> Home {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = join(&path_str(&std::env::temp_dir()), &format!("vessel-test-{}", std::process::id()));
        set(&dir);
        // (a program the test before started may still be writing in it: till it's really gone)
        for _ in 0..100 {
            if fs::remove_dir_all(&dir).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for d in [".config", ".local/share", "run", "bin"] {
            fs::create_dir_all(join(&dir, d)).unwrap();
        }
        // (only these from the system: no Wine, no notifications, nothing that opens a window)
        for tool in ["sh", "sleep", "tar", "gzip", "unzip", "bsdtar"] {
            if let Some(p) = which_in(tool, "/usr/bin:/bin") {
                std::os::unix::fs::symlink(p, join(&join(&dir, "bin"), tool)).unwrap();
            }
        }
        Home { dir, _one: one }
    }

    /// uses the home at `dir` (a test's, in a process that test started)
    pub fn set(dir: &str) {
        ENV.call_once(|| unsafe {
            for (k, v) in [("HOME", ""), ("XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", ".local/share"), ("XDG_STATE_HOME", ".local/state"),
                           ("XDG_CACHE_HOME", ".cache"), ("XDG_RUNTIME_DIR", "run"), ("PATH", "bin")] {
                std::env::set_var(k, join(dir, v).trim_end_matches('/'));
            }
            for k in ["WAYLAND_DISPLAY", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "HYPRLAND_INSTANCE_SIGNATURE", "NIRI_SOCKET", "BEDROCK_SOCKET", "APPIMAGE", "VESSEL_BSDTAR"] {
                std::env::remove_var(k);
            }
        });
        assert_eq!(home_dir(), dir, "the tests' home");
    }

    fn home_dir() -> String {
        super::home()
    }

    /// a file with its folders
    pub fn put(path: &str, text: &str) -> String {
        fs::create_dir_all(dirname(path)).unwrap();
        fs::write(path, text).unwrap();
        path.to_string()
    }

    /// a program (a shell script)
    pub fn script(path: &str, text: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        put(path, &format!("#!/bin/sh\n{text}\n"));
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string()
    }

    /// a Proton that isn't one: it sleeps, and its wineserver writes down which prefix it was asked to end
    pub fn proton(dir: &str) -> String {
        script(&join(dir, "proton"), "exec sleep 60");
        script(&join(dir, "files/bin/wineserver"), &format!("echo \"$WINEPREFIX $@\" >> {}", join(dir, "asked")));
        script(&join(dir, "files/bin/wine"), "exit 0");
        put(&join(dir, "version"), "1");
        put(&join(dir, "toolmanifest.vdf"), "x");
        put(&join(dir, "files/lib/wine/ntdll"), "x");
        put(&join(dir, "files/share/default_pfx/system.reg"), "x");
        dir.to_string()
    }

    pub fn wait(what: &str, mut until: impl FnMut() -> bool) {
        for _ in 0..1000 {
            if until() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn names_in_other_letters_get_folders_of_their_own() {
        let all = ["東方", "Σκάκι", "Тетрис", "Ведьмак 3", "Сталкер 3", "Ведьмак 3 GOTY", "Сталкер 3 GOTY"].map(folder_slug);
        let one: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(one.len(), all.len(), "{all:?}");
        assert!(all.iter().all(|s| s.is_ascii()));
        assert_eq!(folder_slug("Ведьмак 3"), folder_slug("ведьмак 3 "));
        for same in ["Pokémon Red", "Portal 2", "3", ""] {
            assert_eq!(folder_slug(same), slug(same));
        }
    }

    #[test]
    fn names() {
        assert_eq!(guess_name("/g/Hollow Knight/hollow_knight.exe"), "Hollow knight");
        assert_eq!(guess_name("/g/Some Game/Binaries/Win64/Game-Win64-Shipping.exe"), "Some Game");
        assert_eq!(guess_name("/x/SuperMeatBoy.exe"), "Super Meat Boy");
        assert_eq!(guess_name("/x/game_v1.2.exe"), "Game");
        assert_eq!(archive_name("/d/Cool_Game-v1.2.3 [GOG].part1.rar"), "Cool Game");
        assert_eq!(archive_name("/d/hades.zip"), "Hades");
    }

    #[test]
    fn shell() {
        assert_eq!(shlex_split(r#"VAR=1 "a b" 'c d' e\ f %command%"#).unwrap(),
                   vec!["VAR=1", "a b", "c d", "e f", "%command%"]);
        assert!(shlex_split("'oops").is_err());
        assert_eq!(shlex_join(&["a b", "c", "it's"]), r#"'a b' c 'it'"'"'s'"#);
    }

    #[test]
    fn natural() {
        let mut v = vec!["GE-Proton10-9", "GE-Proton10-10", "GE-Proton9-27"];
        v.sort_by(|a, b| natural_cmp(b, a));
        assert_eq!(v, vec!["GE-Proton10-10", "GE-Proton10-9", "GE-Proton9-27"]);
        // digits of other scripts are numbers too; what only looks like one is text
        assert_eq!(natural_cmp("Game ９", "Game 10"), Ordering::Less);
        assert_eq!(natural_cmp("Game １０", "Game 9"), Ordering::Greater);
        assert_eq!(natural_cmp("Game ٠٠٩", "Game 9"), Ordering::Equal);
        assert_eq!(natural_cmp("Game 2", "Game ²"), Ordering::Less);
        assert_eq!(natural_cmp("Game 10²", "Game 10"), Ordering::Greater);
    }

    #[test]
    fn searching() {
        let has = |title: &str, typed: &str| fold(title).contains(&fold(typed));
        for (title, typed) in [("ΟΔΟΣ", "οσ"), ("ΟΔΟΣ", "ος"), ("οδός", "ΟΔΌΣ"), ("Οδος μας", "οσ μ"), ("STRASSE", "straße"), ("Hades II", "hades i")] {
            assert!(has(title, typed), "{typed} in {title}");
        }
        assert!(!has("ΟΔΟΣ", "ον"));
    }

    #[test]
    fn desktop_files() {
        assert_eq!(desktop_arg("/usr/bin/vessel"), "/usr/bin/vessel");
        assert_eq!(desktop_arg("/home/me/My Apps/100%/Vessel.AppImage"), "\"/home/me/My Apps/100%%/Vessel.AppImage\"");
        assert_eq!(desktop_arg(""), "\"\"");
        assert_eq!(desktop_arg("it's"), "\"it's\"");
        // ($ and \ are escaped for the quotes, and that \ once more as any is in such a file)
        assert_eq!(desktop_arg("a$b"), "\"a\\\\$b\"");
        assert_eq!(desktop_arg("a\\b"), "\"a\\\\\\\\b\"");
    }

    /// the days around both clock changes, as Athens has them (in a process of its own: the time zone is the
    /// whole process's)
    #[test]
    fn days_around_a_clock_change() {
        const ZONE: &str = "EET-2EEST,M3.5.0/3,M10.5.0/4";
        if std::env::var("TZ").as_deref() != Ok(ZONE) {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "util::tests::days_around_a_clock_change"]).env("TZ", ZONE).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            return;
        }
        // (29 March 2026 00:00 in Athens is 28 March 22:00 UTC)
        let march = 1_774_735_200;
        assert_eq!(strftime("%d %H:%M", march), "29 00:00");
        assert_eq!(strftime("%d %H:%M", march + 82_800), "30 00:00");
        assert_eq!(when(march, march + 82_800), "yesterday");
        assert_eq!(when(march + 82_799, march + 82_800), "yesterday");
        assert_eq!(when(march + 82_800, march + 82_801), "today");
        assert_eq!(when(march - 86_400, march + 82_800 + 3600), "2 days ago");
        // 25 October 2026 has 25 hours
        let october = 1_792_875_600;
        assert_eq!(strftime("%d %H:%M", october), "25 00:00");
        assert_eq!(when(october, october + 89_999), "today");
        assert_eq!(when(october, october + 90_000), "yesterday");
        assert_eq!(when(october - 1, october + 90_000), "2 days ago");
        // (and over a year's end and a leap day)
        assert_eq!(local_day(1_709_250_000) - local_day(1_709_250_000 - 86_400), 1);
        assert_eq!(local_day(0), 0);
    }

    #[test]
    fn paths() {
        assert_eq!(dirname("/a/b/c.exe"), "/a/b");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(basename("/a/b/c.exe"), "c.exe");
        assert_eq!(stem("/a/b/c.tar.gz"), "c.tar");
        assert_eq!(join("/a", "/b"), "/b");
    }

    #[test]
    fn real_places() {
        let h = scratch::home();
        let real = join(&h.dir, "real");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, join(&h.dir, "link")).unwrap();
        // through a link, and to something that isn't there yet
        assert_eq!(resolve(&join(&h.dir, "link/new/deep")), resolve(&join(&real, "new/deep")));
        assert!(within("/g/Games", "/g/Games/") && within("/g/Games/x", "/g/Games"));
        assert!(!within("/g/Games2", "/g/Games") && !within("/g", "/g/Games") && within("/x", "/"));
    }
}

re!(NUMBERS, r"\d+");
