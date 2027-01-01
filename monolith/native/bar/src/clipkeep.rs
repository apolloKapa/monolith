//! The clipboard menu beyond its history (cliphist's): what's pinned stays on top for good, kept
//! apart (~/.local/state/monolith/clips, only yours to read), whatever the history forgets; one
//! entry taken out; and the words in copied pictures, read once each on a thread (reader.rs) and
//! found by the search like any text (Settings → Menus & launcher → Launcher).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// a row's pin and its bin, as the menu's hits: these plus the row
pub const PIN: usize = 5_000_000;
pub const BIN: usize = 6_000_000;
/// the X beside the search field, that clears the history
pub const WIPE: usize = 7_000_000;
/// the row a hit is on, whichever part of it
pub fn row(hit: usize) -> usize { if hit >= BIN { hit - BIN } else if hit >= PIN { hit - PIN } else { hit } }

/// a pinned one: its number, the history's line for it (its preview after the tab), whether it's a picture
#[derive(Clone, Debug, PartialEq)]
pub struct Pin { pub id: u64, pub line: String, pub picture: bool }
impl Pin {
    pub fn shown(&self) -> &str { self.line.split_once('\t').map_or("", |x| x.1) }
    fn was(&self) -> &str { self.line.split_once('\t').map_or("", |x| x.0) }
}

fn dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("XDG_STATE_HOME").ok().filter(|x| x.starts_with('/')).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{home}/.local/state"))).join("monolith/clips")
}
fn words_file() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("XDG_CACHE_HOME").ok().filter(|x| x.starts_with('/')).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("{home}/.cache"))).join("monolith/clip-words.json")
}
/// what it holds
pub fn file(id: u64) -> PathBuf { dir().join(format!("{id}.clip")) }

pub(crate) fn private_dir(d: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(d)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))
}
/// written whole, only yours to read
pub(crate) fn write(f: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = f.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    o.write_all(b)?;
    drop(o);
    std::fs::rename(&tmp, f)
}

/// the pinned ones, the last pinned first
pub fn pins() -> Vec<Pin> { kept().unwrap_or_default() }
/// …for changing them: None when they can't be read now (none of them is written over then). One that's
/// broken is put aside: the next pin took its place, and all of them with it
fn kept() -> Option<Vec<Pin>> {
    let f = dir().join("pins.json");
    let b = match std::fs::read(&f) { Ok(b) => b, Err(e) => return (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new) };
    match serde_json::from_slice(&b) {
        Ok(v) => Some(read(&v)),
        Err(e) => { eprintln!("clipboard: the pinned ones can't be read ({e}): put aside"); std::fs::rename(&f, f.with_extension("json.broken")).ok().map(|_| Vec::new()) }
    }
}
/// one change at a time: the control center's go on a thread of their own
static CHANGE: Mutex<()> = Mutex::new(());
fn read(v: &Value) -> Vec<Pin> {
    v.as_array().into_iter().flatten().filter_map(|p| Some(Pin { id: p["id"].as_u64()?, line: p["line"].as_str()?.to_string(), picture: p["picture"].as_bool() == Some(true) })).collect()
}
fn keep(l: &[Pin]) -> bool {
    let v = Value::Array(l.iter().map(|p| json!({ "id": p.id, "line": p.line, "picture": p.picture })).collect());
    private_dir(&dir()).and_then(|_| write(&dir().join("pins.json"), v.to_string().as_bytes())).is_ok()
}

/// whether a line of the history is this pinned one: the same entry, or the same thing copied
/// again. (What the history shows of it isn't enough: two screenshots of one size read alike, and with
/// one pinned the others were gone from the list, and binned with it)
fn same(p: &Pin, line: &str) -> bool { alike(p, line, holds) }
fn alike(p: &Pin, line: &str, holds: impl Fn(&Pin, &str) -> bool) -> bool {
    let Some((id, shown)) = line.split_once('\t') else { return false };
    shown == p.shown() && (id == p.was() || holds(p, id))
}
/// whether the history's entry holds what the pinned one does (looked at once each)
fn holds(p: &Pin, id: &str) -> bool {
    static SEEN: Mutex<Option<HashMap<(u64, String, String), bool>>> = Mutex::new(None);
    let k = (p.id, p.line.clone(), id.to_string());
    if let Some(y) = SEEN.lock().ok().and_then(|s| s.as_ref()?.get(&k).copied()) { return y; }
    let y = holds_now(p, id).unwrap_or(false);
    if let Ok(mut s) = SEEN.lock() { s.get_or_insert_with(HashMap::new).insert(k, y); }
    y
}
/// (read side by side, only as far as they are the same)
fn holds_now(p: &Pin, id: &str) -> Option<bool> {
    use std::io::Read;
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) { return None; }
    let mut kept = std::fs::File::open(file(p.id)).ok()?;
    let mut c = Command::new("cliphist").arg("decode").arg(id).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut o = c.stdout.take()?;
    let (mut a, mut b) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    let r = loop {
        let Ok(n) = o.read(&mut a) else { break false };
        if n == 0 { break kept.read(&mut b).is_ok_and(|n| n == 0); }
        if kept.read_exact(&mut b[..n]).is_err() || a[..n] != b[..n] { break false; }
    };
    drop(o);
    let _ = c.kill();
    let _ = c.wait();
    Some(r)
}
/// the history without what's pinned
pub fn rest<'a>(lines: impl Iterator<Item = &'a str>, pins: &[Pin]) -> Vec<&'a str> { rest_with(lines, pins, holds) }
fn rest_with<'a>(lines: impl Iterator<Item = &'a str>, pins: &[Pin], holds: impl Fn(&Pin, &str) -> bool) -> Vec<&'a str> { lines.filter(|l| !pins.iter().any(|p| alike(p, l, &holds))).collect() }

/// the history's entry pinned: what it holds kept. Whether it could be
pub fn pin(line: &str) -> bool {
    let Some((hid, shown)) = line.split_once('\t') else { return false };
    let _one = CHANGE.lock();
    let Some(mut l) = kept() else { return false };
    if l.iter().any(|p| same(p, line)) { return true; }
    let Some(b) = decode(hid) else { return false };
    // (never one used before: its small picture is kept by its number, and the next one pinned
    // showed the picture of one taken away)
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let id = (l.iter().map(|p| p.id).max().unwrap_or(0) + 1).max(now);
    if private_dir(&dir()).and_then(|_| write(&file(id), &b)).is_err() { return false; }
    l.insert(0, Pin { id, line: line.to_string(), picture: shown.starts_with("[[ binary data ") });
    keep(&l)
}
/// not pinned any more. `back`: what it holds goes to the history again if that forgot it since
pub fn unpin(id: u64, back: bool) {
    let _one = CHANGE.lock();
    let Some(mut l) = kept() else { return };
    let Some(i) = l.iter().position(|p| p.id == id) else { return };
    let p = l.remove(i);
    if back && !history().iter().any(|x| same(&p, x)) {
        // (the history didn't take it: it stays pinned, this is the only one there is)
        if let Ok(b) = std::fs::read(file(id)) { if !feed(Command::new("cliphist").arg("store"), &b) { return; } }
    }
    if keep(&l) { let _ = std::fs::remove_file(file(id)); }
}
/// a pinned one binned: the history's own copies of it go too (using it stored it there anew, and it came
/// back into the list, a password too)
pub fn bin(id: u64, line: &str) {
    // (looked for while what it holds is still there to compare)
    let copies: Vec<String> = pins().into_iter().find(|p| p.id == id).map(|p| history().into_iter().filter(|x| same(&p, x)).collect()).unwrap_or_default();
    unpin(id, false);
    forget(line);
    for x in copies.iter().filter(|x| *x != line) { forget(x); }
}
fn history() -> Vec<String> { Command::new("cliphist").arg("list").output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect()).unwrap_or_default() }
/// what an entry of the history holds
pub fn decode(id: &str) -> Option<Vec<u8>> {
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) { return None; }
    Command::new("cliphist").arg("decode").arg(id).stderr(Stdio::null()).output().ok().filter(|o| o.status.success() && !o.stdout.is_empty()).map(|o| o.stdout)
}
fn feed(c: &mut Command, b: &[u8]) -> bool {
    let Ok(mut c) = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let ok = c.stdin.take().is_some_and(|mut i| i.write_all(b).is_ok());
    c.wait().is_ok_and(|s| s.success()) && ok
}
/// an entry out of the history, the words read off it too
pub fn forget(line: &str) -> bool {
    if let Ok(mut w) = WORDS.lock() { if let Some(m) = w.as_mut() { m.remove(line); save_words(m); } }
    feed(Command::new("cliphist").arg("delete"), format!("{line}\n").as_bytes())
}
/// the whole history gone; what's pinned stays (it's kept apart), and what was read off it
pub fn wipe() -> bool {
    let keep: Vec<String> = pins().into_iter().map(|p| p.line).collect();
    if let Ok(mut w) = WORDS.lock() { if let Some(m) = w.as_mut() { m.retain(|k, _| keep.contains(k)); save_words(m); } }
    Command::new("cliphist").arg("wipe").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
/// a pinned one on the clipboard again
pub fn copy(id: u64) {
    std::thread::spawn(move || { if let Ok(f) = std::fs::File::open(file(id)) { let _ = Command::new("wl-copy").stdin(f).stdout(Stdio::null()).stderr(Stdio::null()).status(); } });
}

// ── the words in pictures ──

/// what was read off each picture, by its line in the history (small letters; "" when it has none)
static WORDS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// some came since the search was last made; being read now
static CAME: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
/// at most this many in one go, the newest first
const AT_ONCE: usize = 40;

pub fn came() -> bool { CAME.swap(false, Ordering::Relaxed) }
pub fn words(line: &str) -> Option<String> { WORDS.lock().ok()?.as_ref()?.get(line).filter(|t| !t.is_empty()).cloned() }

fn save_words(m: &HashMap<String, String>) {
    let f = words_file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = write(&f, json!(m).to_string().as_bytes());
}

/// the pictures among these not read yet, read on a thread. As the menu opens only when the text
/// reader's models are here (they come with the capture menu's Text); `typed`: something is looked
/// for, so they're fetched if need be
pub fn look(lines: &[String], typed: bool) {
    if crate::settings::current()["search"]["clipWords"].as_bool() == Some(false) { return; }
    if !typed && !crate::reader::ready() { return; }
    let mut want: Vec<String> = Vec::new();
    {
        let Ok(mut w) = WORDS.lock() else { return };
        let m = w.get_or_insert_with(|| std::fs::read(words_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        // (what the history forgot isn't kept here either)
        let n = m.len();
        m.retain(|k, _| lines.contains(k));
        if m.len() != n { save_words(m); }
        want.extend(lines.iter().filter(|l| !m.contains_key(*l)).take(AT_ONCE).cloned());
    }
    if want.is_empty() || BUSY.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(move || {
        let dir = PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("monolith-clip");
        let _ = private_dir(&dir);
        for line in want {
            let Some(b) = line.split_once('\t').and_then(|(id, _)| decode(id)) else { continue };
            let f = dir.join("read.pic");
            let px = write(&f, &b).ok().and_then(|_| crate::wall::whole(&f));
            let _ = std::fs::remove_file(&f);
            let got = match px { Some(px) => match crate::reader::read(&px, &|_, _| {}) { Ok(l) => l.iter().map(|x| x.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "), Err(_) => break }, None => String::new() };
            if let Ok(mut w) = WORDS.lock() { if let Some(m) = w.as_mut() { m.insert(line, got.to_lowercase()); save_words(m); } }
            CAME.store(true, Ordering::Relaxed);
            crate::pages::redraw();
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}

/// the pictures' lines in the menu's list
pub fn pictures(l: &[crate::launcher::Entry]) -> Vec<String> { l.iter().filter(|e| e.icon.starts_with("clip:")).map(|e| e.id.clone()).collect() }

/// the words round what was looked for, as a picture's second line ("… total 24,90 € …")
pub fn around(text: &str, q: &str) -> Option<String> {
    let q = q.trim().to_lowercase();
    if q.is_empty() { return None; }
    let at = text.find(&q)?;
    let from = text[..at].char_indices().rev().take_while(|(_, _)| true).nth(17).map_or(0, |(i, _)| i);
    // (from the start of a word)
    let from = if from == 0 { 0 } else { text[from..at].find(' ').map_or(from, |i| from + i + 1) };
    Some(format!("{}{}", if from > 0 { "… " } else { "" }, &text[from..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_is_told_from_the_rest() {
        let p = [Pin { id: 1, line: "12\thello".into(), picture: false }, Pin { id: 2, line: "13\t[[ binary data 6 KiB png 32x20 ]]".into(), picture: true }];
        let long = format!("20\t{}", "a".repeat(100));
        let l = ["12\thello", "15\thello", "16\thello you", "17\t[[ binary data 6 KiB png 32x20 ]]", "18\t[[ binary data 6 KiB png 32x20 ]]", "19\thello", &long];
        // (15 and 17 hold what's pinned; 18 is another picture that reads the same, 19 other words)
        assert_eq!(rest_with(l.iter().copied(), &p, |_, id| id == "15" || id == "17"), ["16\thello you", l[4], "19\thello", long.as_str()]);
    }

    #[test]
    fn the_words_round_a_find() {
        assert_eq!(around("total 24", "tot").as_deref(), Some("total 24"));
        assert_eq!(around("a long line of words with the total 24,90 € in it", "TOTAL").as_deref(), Some("… words with the total 24,90 € in it"));
        assert_eq!(around("größe ünd ß weiter so immerzu große", "große").map(|t| t.ends_with("große")), Some(true));
        assert!(around("abc", "x").is_none() && around("abc", " ").is_none());
    }

    #[test]
    fn a_hit_knows_its_row() { assert_eq!((row(3), row(PIN + 4), row(BIN + 5)), (3, 4, 5)); }
}
