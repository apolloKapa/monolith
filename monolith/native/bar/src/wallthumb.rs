//! The wallpaper picker's cards: a small copy of each picture kept in ~/.cache/monolith/wall-thumbs,
//! made the first time its card is shown, and the threads that read them, a few cards at once. The
//! pictures themselves were read for every card each time the picker opened, one after another, and
//! in turn with the desktop's own (#83).
//!
//! A copy is a JPEG that says in its first lines (a comment, as JPEG has them) which picture it was
//! made of, that one's time and size, and its own checksum: a picture replaced since, or a copy
//! that's damaged, is made anew.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use calloop::channel::Sender;
use tiny_skia::Pixmap;

use crate::wallpick::{ThumbRequest, ThumbResult};

/// what a copy covers at least: the gallery's middle card on a screen at 200 % (1493 x 840), and
/// so every other card. One asked for larger still is made larger, once
const BOX: (u32, u32) = (1536, 864);
/// the most a copy has (a very long panorama is softer rather than huge)
const MOST: f32 = 4_500_000.0;
/// what the pictures being read at one moment may take together. One that takes more is read by itself
const ROOM: u64 = 192 << 20;
/// what all the copies may take on disk (about 2000 of them): over it the oldest go
const DISK: u64 = 512 << 20;

fn folder() -> PathBuf { PathBuf::from(format!("{}/.cache/monolith/wall-thumbs", std::env::var("HOME").unwrap_or_default())) }
fn file_of(dir: &Path, p: &Path) -> PathBuf { dir.join(format!("{:x}.jpg", md5::compute(p.as_os_str().as_encoded_bytes()))) }

/// a file as it is now: when it was written (to the nanosecond), how long it is. Exactly the same,
/// or it's another picture: one put back from a backup is older than the copy of the one before it
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp { at: (i64, i64), len: u64 }
impl Stamp {
    pub fn of(p: &Path) -> Option<Stamp> {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(p).ok()?;
        Some(Stamp { at: (m.mtime(), m.mtime_nsec()), len: m.len() })
    }
}

/// what a copy says of itself
#[derive(Clone, PartialEq, Debug)]
struct Head { stamp: Stamp, made_for: (u32, u32), sum: String, of: PathBuf }
const MARK: &str = "monolith wallpaper copy 1";
impl Head {
    fn bytes(&self) -> Vec<u8> {
        let mut b = format!("{MARK}\n{} {} {}\n{} {}\n{}\n", self.stamp.at.0, self.stamp.at.1, self.stamp.len, self.made_for.0, self.made_for.1, self.sum).into_bytes();
        b.extend_from_slice(self.of.as_os_str().as_encoded_bytes());
        b
    }
    /// from a file's start; with where the picture's own part begins. None: not one of ours
    fn read(b: &[u8]) -> Option<(Head, usize)> {
        if b.get(..4)? != [0xFF, 0xD8, 0xFF, 0xFE] { return None; }
        let end = 4 + u16::from_be_bytes([*b.get(4)?, *b.get(5)?]) as usize;
        let mut parts = b.get(6..end)?.splitn(5, |c| *c == b'\n');
        let mut line = || std::str::from_utf8(parts.next()?).ok();
        if line()? != MARK { return None; }
        let nums = |s: &str| s.split(' ').map(|n| n.parse::<i64>().ok()).collect::<Option<Vec<_>>>();
        let (s, m, sum) = (nums(line()?)?, nums(line()?)?, line()?.to_string());
        if s.len() != 3 || m.len() != 2 { return None; }
        use std::os::unix::ffi::OsStrExt;
        let of = PathBuf::from(std::ffi::OsStr::from_bytes(parts.next()?));
        Some((Head { stamp: Stamp { at: (s[0], s[1]), len: s[2] as u64 }, made_for: (m[0] as u32, m[1] as u32), sum, of }, end))
    }
}

/// the kept copy of `p` read for a card of `w` x `h`: None when there's none, it's of the picture
/// before this one, or made for smaller cards. One that can't be read is taken away
fn kept(dir: &Path, p: &Path, stamp: Stamp, (w, h): (u32, u32)) -> Option<Pixmap> {
    let file = file_of(dir, p);
    let b = std::fs::read(&file).ok()?;
    let good = Head::read(&b).filter(|(h, at)| format!("{:x}", md5::compute(&b[*at..])) == h.sum);
    let Some((head, _)) = good else { let _ = std::fs::remove_file(&file); return None };
    if head.of != p || head.stamp != stamp || head.made_for.0 < w || head.made_for.1 < h { return None; }
    let px = crate::wall::jpeg_for(&b, w, h);
    if px.is_none() { let _ = std::fs::remove_file(&file); }
    px
}

/// a copy written: beside its place first, then put there whole
fn keep(dir: &Path, p: &Path, stamp: Stamp, made_for: (u32, u32), px: &Pixmap) -> bool {
    let Some(body) = jpeg(px, 88) else { return false };
    let head = Head { stamp, made_for, sum: format!("{:x}", md5::compute(&body[2..])), of: p.to_path_buf() }.bytes();
    let Ok(n) = u16::try_from(head.len() + 2) else { return false };
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xFE];
    b.extend(n.to_be_bytes());
    b.extend(head);
    b.extend_from_slice(&body[2..]);
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(".{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&tmp, &b).is_ok() && std::fs::rename(&tmp, file_of(dir, p)).is_ok();
    if !ok { let _ = std::fs::remove_file(&tmp); }
    ok
}

/// the picture at `w` x `h`, cropped to fill, sharp and without grain: each point from all the
/// pixels it stands for (tiny-skia looks at 16 however many that is, and takes four times as long)
fn filled(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let (w, h) = (w.max(1), h.max(1));
    let (pw, ph) = (src.width() as f32, src.height() as f32);
    let q = (pw / w as f32).min(ph / h as f32);
    if q < 1.0 { return crate::wall::render_pixmap(src, w, h); }
    // (much larger: every few pixels' middling first)
    if q >= 4.0 { return filled(&middled(src, q as u32 / 2)?, w, h); }
    // (what each point takes of which pixels: a cubic curve as wide as four of the new ones)
    let taps = |out: u32, len: u32, off: f32| -> (usize, Vec<(usize, Vec<f32>)>) {
        let all: Vec<(usize, Vec<f32>)> = (0..out).map(|i| {
            let mid = off + (i as f32 + 0.5) * q - 0.5;
            let from = (mid - 2.0 * q).ceil().clamp(0.0, len as f32 - 1.0) as usize;
            let to = ((mid + 2.0 * q).floor().max(0.0) as usize).clamp(from, len as usize - 1);
            let mut k: Vec<f32> = (from..=to).map(|x| { let t = ((x as f32 - mid) / q).abs(); if t < 1.0 { (1.5 * t - 2.5) * t * t + 1.0 } else if t < 2.0 { ((-0.5 * t + 2.5) * t - 4.0) * t + 2.0 } else { 0.0 } }).collect();
            let sum: f32 = k.iter().sum();
            for v in &mut k { *v /= sum; }
            (from, k)
        }).collect();
        (all.iter().map(|t| t.1.len()).max().unwrap_or(1), all)
    };
    let (_, across) = taps(w, src.width(), (pw - w as f32 * q) / 2.0);
    let (deep, down) = taps(h, src.height(), (ph - h as f32 * q) / 2.0);
    let mut out = Pixmap::new(w, h)?;
    let (d, row, line) = (src.data(), src.width() as usize * 4, w as usize * 4);
    // (the rows made narrow, as many as one new row needs, each used again by the next ones)
    let mut rows = vec![0.0f32; deep * line];
    let mut made = 0;
    let mut sum = vec![0.0f32; line];
    for ((from, k), o) in down.iter().zip(out.data_mut().chunks_exact_mut(line)) {
        for y in made.max(*from)..from + k.len() {
            let s = &d[y * row..(y + 1) * row];
            for ((x, k), o) in across.iter().zip(rows[y % deep * line..][..line].chunks_exact_mut(4)) {
                let mut c = [0.0f32; 4];
                for (k, px) in k.iter().zip(s[x * 4..].chunks_exact(4)) { for i in 0..4 { c[i] += k * px[i] as f32; } }
                o.copy_from_slice(&c);
            }
            made = y + 1;
        }
        sum.fill(0.0);
        for (i, k) in k.iter().enumerate() { for (s, v) in sum.iter_mut().zip(&rows[(from + i) % deep * line..][..line]) { *s += k * v; } }
        for (o, s) in o.chunks_exact_mut(4).zip(sum.chunks_exact(4)) {
            // (no colour over its see-through part, as a pixmap has them)
            let a = (s[3] + 0.5).clamp(0.0, 255.0);
            for i in 0..3 { o[i] = (s[i] + 0.5).clamp(0.0, a) as u8; }
            o[3] = a as u8;
        }
    }
    Some(out)
}
/// each `n` x `n` pixels as one (what's left over at the edges: half on each side)
fn middled(src: &Pixmap, n: u32) -> Option<Pixmap> {
    let (w, h, n) = (src.width() / n, src.height() / n, n as usize);
    let mut out = Pixmap::new(w, h)?;
    let (d, row) = (src.data(), src.width() as usize * 4);
    let (left, top) = (src.width() as usize % n / 2, src.height() as usize % n / 2);
    let all = (n * n) as u32;
    let mut sum = vec![0u32; w as usize * 4];
    for (y, line) in out.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        sum.fill(0);
        for r in d[(top + y * n) * row..(top + (y + 1) * n) * row].chunks_exact(row) {
            for (s, px) in sum.chunks_exact_mut(4).zip(r[left * 4..].chunks_exact(n * 4)) { for q in px.chunks_exact(4) { for k in 0..4 { s[k] += q[k] as u32; } } }
        }
        for (o, s) in line.iter_mut().zip(&sum) { *o = ((s + all / 2) / all) as u8; }
    }
    Some(out)
}
/// the size of a `w` x `h` picture's copy: over all of `room` both ways, never larger than it is
fn copy_size(w: u32, h: u32, room: (u32, u32)) -> (u32, u32) {
    let (w, h) = (w as f32, h as f32);
    let k = (room.0 as f32 / w).max(room.1 as f32 / h).min((MOST / (w * h)).sqrt()).min(1.0);
    (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1))
}

/// a card's picture: its colours in the screen's order (B, G, R, A), as everything the picker draws with is
fn card(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut px = filled(src, w, h)?;
    for c in px.data_mut().chunks_exact_mut(4) { c.swap(0, 2); }
    Some(px)
}

/// one picture's cards, each given as soon as it's there (None: it can't be shown), from its kept
/// copy, or from the picture itself: then its copy is made, after
fn cards(dir: &Path, p: &Path, want: &[(usize, (u32, u32))], give: &mut dyn FnMut(usize, Option<Pixmap>)) {
    let most = want.iter().fold((1, 1), |m, x| (m.0.max(x.1.0), m.1.max(x.1.1)));
    if crate::wallpick::moving(p) {
        // (a video or GIF: its still, made apart (wallpick::make_stills). One that can't be read goes, to be made anew)
        let still = crate::wallpick::still_of(p);
        let there = still.is_file();
        let src = there.then(|| crate::wall::aside(|| crate::wall::decode_for(&still, most.0, most.1))).flatten();
        if there && src.is_none() { let _ = std::fs::remove_file(&still); }
        for (i, (w, h)) in want { give(*i, src.as_ref().and_then(|s| card(s, *w, *h))); }
        return;
    }
    let stamp = Stamp::of(p);
    if let Some(px) = stamp.and_then(|s| kept(dir, p, s, most)) {
        for (i, (w, h)) in want { give(*i, card(&px, *w, *h)); }
        return;
    }
    let room = (BOX.0.max(most.0), BOX.1.max(most.1));
    let copy = crate::wall::aside(|| crate::wall::decode_for(&p.to_path_buf(), room.0, room.1)).and_then(|src| {
        let (w, h) = copy_size(src.width(), src.height(), room);
        if (w, h) == (src.width(), src.height()) { Some(src) } else { filled(&src, w, h) }
    });
    for (i, (w, h)) in want { give(*i, copy.as_ref().and_then(|s| card(s, *w, *h))); }
    // (one changed while it was read: not kept)
    if let (Some(px), Some(s)) = (copy, stamp) { if Stamp::of(p) == Some(s) { keep(dir, p, s, room, &px); } }
}

/// a picture read small (its colours are looked at): from its copy when there's one
pub fn small(p: &Path, w: u32, h: u32) -> Option<Pixmap> { kept(&folder(), p, Stamp::of(p)?, (w, h)) }

// ── the threads that read them ──

/// what's waited for, in order (the card you're on first), and what's being read. Each picture is
/// read once for all its cards, by one thread
#[derive(Default)]
struct Queue { wait: Vec<ThumbRequest>, busy: Vec<(PathBuf, u64)>, takes: HashMap<PathBuf, u64>, closed: bool }
#[derive(Debug, PartialEq)]
enum Next { Read(PathBuf, Vec<usize>), Weigh(PathBuf), Wait }
impl Queue {
    /// only what's in view now counts: what was asked for before and isn't begun is forgotten
    fn ask(&mut self, batch: Vec<ThumbRequest>) { self.wait = batch; }
    /// what a free thread does. The first in line that nobody reads yet; when there's no room for
    /// it, nothing: a smaller one after it would only keep it waiting longer
    fn next(&mut self) -> Next {
        let Some(p) = self.wait.iter().map(|x| &x.1).find(|p| !self.busy.iter().any(|b| b.0 == **p)).cloned() else { return Next::Wait };
        let Some(&takes) = self.takes.get(&p) else { return Next::Weigh(p) };
        let used: u64 = self.busy.iter().map(|b| b.1).sum();
        if used > 0 && used + takes > ROOM { return Next::Wait; }
        let mut keys = Vec::new();
        self.wait.retain(|x| x.1 != p || { keys.push(x.0); false });
        self.busy.push((p.clone(), takes));
        Next::Read(p, keys)
    }
    /// one read. Its cards that came out and were asked for again meanwhile aren't made twice; one
    /// that didn't come out (a video whose still wasn't made yet) is tried again (#370)
    fn done(&mut self, p: &Path, came: &[usize]) {
        self.busy.retain(|b| b.0 != p);
        self.takes.remove(p);
        self.wait.retain(|x| x.1 != p || !came.contains(&x.0));
    }
}

/// cards waited for or being read now, over all pickers (the colours are read when there are none)
static LEFT: AtomicUsize = AtomicUsize::new(0);
pub fn busy() -> bool { LEFT.load(Ordering::Relaxed) > 0 }

/// the picker's readers. Gone with it, each after the picture it's at
pub struct Pool { q: Arc<(Mutex<Queue>, Condvar)> }
impl Pool {
    /// `size`: how large a card is wanted now
    pub fn new(tx: Sender<ThumbResult>, size: fn(usize) -> (u32, u32)) -> Pool {
        let q: Arc<(Mutex<Queue>, Condvar)> = Default::default();
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 4);
        for _ in 0..threads {
            let (q, tx) = (q.clone(), tx.clone());
            let _ = std::thread::Builder::new().name("wallcards".into()).spawn(move || {
                // (after the shell's drawing and the desktop's own picture when the processor's full)
                #[cfg(target_os = "linux")]
                unsafe { libc::setpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t, 5); }
                run(&q, &tx, size);
            });
        }
        Pool { q }
    }
    pub fn ask(&self, batch: Vec<ThumbRequest>) {
        let mut g = self.q.0.lock().unwrap_or_else(|e| e.into_inner());
        g.ask(batch);
        LEFT.store(g.wait.len() + g.busy.len(), Ordering::Relaxed);
        self.q.1.notify_all();
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        let mut g = self.q.0.lock().unwrap_or_else(|e| e.into_inner());
        g.closed = true;
        g.wait.clear();
        LEFT.store(0, Ordering::Relaxed);
        self.q.1.notify_all();
    }
}

fn run(q: &(Mutex<Queue>, Condvar), tx: &Sender<ThumbResult>, size: fn(usize) -> (u32, u32)) {
    let dir = folder();
    let lock = || q.0.lock().unwrap_or_else(|e| e.into_inner());
    let mut g = lock();
    loop {
        if g.closed { return; }
        match g.next() {
            Next::Wait => g = q.1.wait(g).unwrap_or_else(|e| e.into_inner()),
            Next::Weigh(p) => { drop(g); let n = takes(&dir, &p); g = lock(); g.takes.insert(p, n); }
            Next::Read(p, keys) => {
                drop(g);
                let want: Vec<_> = keys.iter().map(|k| (*k, size(*k))).collect();
                let mut came = Vec::new();
                cards(&dir, &p, &want, &mut |k, px| { if px.is_some() { came.push(k); } let _ = tx.send((k, p.clone(), px)); });
                g = lock();
                g.done(&p, &came);
                if !g.closed { LEFT.store(g.wait.len() + g.busy.len(), Ordering::Relaxed); }
                // (all read: what the reading took is given back, glibc keeps it for each thread else)
                #[cfg(target_env = "gnu")]
                if g.wait.is_empty() && g.busy.is_empty() { unsafe { libc::malloc_trim(0); } }
                q.1.notify_all();
            }
        }
    }
}

/// about what reading it takes: little when its copy is there
fn takes(dir: &Path, p: &Path) -> u64 {
    if crate::wallpick::moving(p) { return 16 << 20; }
    if let (Some(s), Some(h)) = (Stamp::of(p), head_of(&file_of(dir, p))) { if h.of == p && h.stamp == s { return 12 << 20; } }
    crate::wall::takes(p, BOX.0, BOX.1)
}
fn head_of(f: &Path) -> Option<Head> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(f).ok()?.take(8 << 10).read_to_end(&mut b).ok()?;
    Head::read(&b).map(|h| h.0)
}

// ── the folder kept small ──

/// once a day, after the picker closed: the copies of pictures that are gone go, those the shell
/// before 2.0 left, and the oldest when it's all too much
pub fn tidy() {
    let _ = std::thread::Builder::new().name("walltidy".into()).spawn(|| {
        #[cfg(target_os = "linux")]
        unsafe { libc::setpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t, 15); }
        let dir = folder();
        let last = dir.join(".looked");
        let fresh = std::fs::metadata(&last).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 86_400));
        if fresh || !dir.is_dir() { return; }
        let _ = std::fs::write(&last, b"");
        tidy_in(&dir, DISK);
    });
}
fn tidy_in(dir: &Path, most: u64) {
    let old = |m: &std::fs::Metadata, secs: u64| m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > secs));
    let mut left = Vec::new();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (p, name) = (f.path(), f.file_name().to_string_lossy().to_string());
        let Ok(m) = f.metadata() else { continue };
        if !m.is_file() { continue; }
        // (only files this made, or the old shell did: its were named by the path's sum and "-960")
        let sum = |s: &str| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit());
        let go = if name.strip_suffix("-960.jpg").is_some_and(sum) { true }
            else if name.starts_with('.') && name.ends_with(".part") { old(&m, 3600) }
            else if name.strip_suffix(".jpg").is_some_and(sum) {
                match head_of(&p) {
                    // (its folder gone too: a drive that isn't plugged in, maybe. A month then)
                    Some(h) => { let gone = !h.of.exists() && (h.of.parent().is_some_and(|d| d.is_dir()) || old(&m, 30 * 86_400)); if !gone { left.push((m.modified().ok(), m.len(), p.clone())); } gone }
                    None => true,
                }
            } else { false };
        if go { let _ = std::fs::remove_file(&p); }
    }
    let mut all: u64 = left.iter().map(|f| f.1).sum();
    left.sort();
    for (_, len, p) in left { if all <= most { break; } if std::fs::remove_file(&p).is_ok() { all -= len; } }
}

// ── a JPEG written ──

/// in the order a JPEG keeps a block's 64 values
const ZIGZAG: [u8; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];
/// the standard's own tables (ITU T.81, annex K): how coarsely each value is kept, light and
/// colour; and the codes: how many of each length, then what they stand for
const LIGHT: [u8; 64] = [16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99];
const COLOUR: [u8; 64] = [17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99];
const FIRST_L: ([u8; 16], &[u8]) = ([0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const FIRST_C: ([u8; 16], &[u8]) = ([0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
const REST_L: ([u8; 16], &[u8]) = ([0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125], &[
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa]);
const REST_C: ([u8; 16], &[u8]) = ([0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119], &[
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa]);

/// each value's code and its length
fn codes((lens, vals): ([u8; 16], &[u8])) -> [(u16, u8); 256] {
    let mut t = [(0, 0); 256];
    let (mut code, mut at) = (0u32, 0);
    for (l, n) in lens.iter().enumerate() {
        for _ in 0..*n { t[vals[at] as usize] = (code as u16, l as u8 + 1); code += 1; at += 1; }
        code <<= 1;
    }
    t
}

/// bits put one after another, as a JPEG wants them (a 0 after each 0xFF)
struct Bits { out: Vec<u8>, acc: u64, n: u32 }
impl Bits {
    #[inline]
    fn put(&mut self, v: u32, n: u8) {
        self.acc = self.acc << n | v as u64;
        self.n += n as u32;
        while self.n >= 8 {
            self.n -= 8;
            let b = (self.acc >> self.n) as u8;
            self.out.push(b);
            if b == 0xFF { self.out.push(0); }
        }
    }
    /// a value as its size and its bits
    fn value(v: i32) -> (u32, u8) {
        let n = (32 - v.unsigned_abs().leading_zeros()) as u8;
        ((if v < 0 { v - 1 } else { v }) as u32 & ((1u32 << n) - 1), n)
    }
}

/// a block of 8 x 8 (around 0) as how much of each wave is in it
fn waves(b: &[f32; 64], c: &[[f32; 8]; 8]) -> [f32; 64] {
    let (mut t, mut o) = ([0.0f32; 64], [0.0f32; 64]);
    for u in 0..8 { for y in 0..8 { let k = c[u][y]; for x in 0..8 { t[u * 8 + x] += k * b[y * 8 + x]; } } }
    for r in 0..8 { for x in 0..8 { let k = t[r * 8 + x]; for v in 0..8 { o[r * 8 + v] += k * c[v][x]; } } }
    o
}

/// the picture as a JPEG (its colours at half the size each way, as cameras keep them)
fn jpeg(px: &Pixmap, quality: u32) -> Option<Vec<u8>> {
    let (w, h) = (px.width() as usize, px.height() as usize);
    if w > 65535 || h > 65535 { return None; }
    let k = if quality < 50 { 5000 / quality.max(1) } else { 200 - quality.min(100) * 2 };
    let coarse = [LIGHT, COLOUR].map(|t| t.map(|q| ((q as u32 * k + 50) / 100).clamp(1, 255) as u8));
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0];
    for (i, t) in coarse.iter().enumerate() { out.extend([0xFF, 0xDB, 0, 67, i as u8]); out.extend(ZIGZAG.map(|z| t[z as usize])); }
    out.extend([0xFF, 0xC0, 0, 17, 8, (h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for (id, t) in [(0x00, FIRST_L), (0x10, REST_L), (0x01, FIRST_C), (0x11, REST_C)] {
        out.extend([0xFF, 0xC4]); out.extend((19 + t.1.len() as u16).to_be_bytes()); out.push(id); out.extend(t.0); out.extend(t.1);
    }
    out.extend([0xFF, 0xDA, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let tables = [(codes(FIRST_L), codes(REST_L)), (codes(FIRST_C), codes(REST_C))];
    let mut wave = [[0.0f32; 8]; 8];
    for (u, r) in wave.iter_mut().enumerate() { for (x, c) in r.iter_mut().enumerate() { *c = if u == 0 { 0.125f32.sqrt() } else { 0.5 * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos() }; } }
    let fine = coarse.map(|t| t.map(|q| 1.0 / q as f32));
    let mut bits = Bits { out, acc: 0, n: 0 };
    let mut last = [0i32; 3];
    let mut block = |bits: &mut Bits, b: &[f32; 64], part: usize| {
        let kind = (part > 0) as usize;
        let f = waves(b, &wave);
        let mut q = [0i32; 64];
        for i in 0..64 { q[i] = (f[i] * fine[kind][i]).round() as i32; }
        let (first, rest) = &tables[kind];
        let (v, n) = Bits::value(q[0] - last[part]);
        last[part] = q[0];
        let c = first[n as usize]; bits.put(c.0 as u32, c.1); bits.put(v, n);
        let mut zeros = 0u8;
        for z in &ZIGZAG[1..] {
            let v = q[*z as usize];
            if v == 0 { zeros += 1; continue; }
            while zeros > 15 { let c = rest[0xF0]; bits.put(c.0 as u32, c.1); zeros -= 16; }
            let (v, n) = Bits::value(v.clamp(-1023, 1023));
            let c = rest[(zeros << 4 | n) as usize]; bits.put(c.0 as u32, c.1); bits.put(v, n);
            zeros = 0;
        }
        if zeros > 0 { let c = rest[0]; bits.put(c.0 as u32, c.1); }
    };
    let d = px.data();
    // (16 x 16 at a time: four blocks of light, one of each colour. Past the edge: the edge again)
    for my in (0..h).step_by(16) { for mx in (0..w).step_by(16) {
        let mut light = [[0.0f32; 64]; 4];
        let (mut blue, mut red) = ([0.0f32; 64], [0.0f32; 64]);
        for y in 0..16 { for x in 0..16 {
            let i = ((my + y).min(h - 1) * w + (mx + x).min(w - 1)) * 4;
            let (r, g, b) = (d[i] as f32, d[i + 1] as f32, d[i + 2] as f32);
            light[y / 8 * 2 + x / 8][y % 8 * 8 + x % 8] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
            let c = y / 2 * 8 + x / 2;
            blue[c] += (-0.168_736 * r - 0.331_264 * g + 0.5 * b) / 4.0;
            red[c] += (0.5 * r - 0.418_688 * g - 0.081_312 * b) / 4.0;
        } }
        for b in &light { block(&mut bits, b, 0); }
        block(&mut bits, &blue, 1);
        block(&mut bits, &red, 2);
    } }
    if bits.n > 0 { let n = 8 - bits.n as u8; bits.put((1 << n) - 1, n); }
    let mut out = bits.out;
    out.extend([0xFF, 0xD9]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a scratch folder of its own, gone at the end
    struct Dir(PathBuf);
    impl Dir { fn new(name: &str) -> Dir { let d = std::env::temp_dir().join(format!("monolith-thumb-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Dir(d) } }
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn picture(w: u32, h: u32, seed: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        let mut n = seed.wrapping_mul(0x9E37_79B9) | 1;
        for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() {
            n ^= n << 13; n ^= n >> 17; n ^= n << 5;
            let (x, y, k) = (i as u32 % w, i as u32 / w, n % 24);
            c.copy_from_slice(&[(x * 200 / w + k) as u8, (y * 200 / h + k) as u8, ((x + y + seed * 40) % 256) as u8 / 2 + 60, 255]);
        }
        p
    }
    fn apart(a: &Pixmap, b: &Pixmap) -> f64 {
        assert_eq!((a.width(), a.height()), (b.width(), b.height()));
        a.data().iter().zip(b.data()).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.data().len() as f64
    }
    fn cards_of(dir: &Path, p: &Path, want: &[(usize, (u32, u32))]) -> Vec<(usize, Option<(u32, u32)>)> {
        let mut got = Vec::new();
        cards(dir, p, want, &mut |i, px| got.push((i, px.map(|x| (x.width(), x.height())))));
        got
    }

    /// what's written reads back as the picture, by both readers here, odd sizes too
    #[test]
    fn a_jpeg_written_reads_back() {
        for (w, h) in [(64u32, 48u32), (333, 217), (1, 1), (17, 5), (1536, 864)] {
            // (smooth: the colours are kept at half the size)
            let mut p = Pixmap::new(w, h).unwrap();
            for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() { let (x, y) = (i as u32 % w, i as u32 / w); c.copy_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 255 - (x * 255 / w) as u8, 255]); }
            let b = jpeg(&p, 88).unwrap();
            let whole = crate::wall::jpeg_for(&b, w, h).unwrap();
            // (a few pixels in all: the colours at half the size are far off)
            if w * h < 1000 { continue; }
            assert!(apart(&p, &whole) < 12.0, "{w}x{h}: {}", apart(&p, &whole));
            let mut d = jpeg_decoder::Decoder::new(&b[..]);
            let other = d.decode().unwrap();
            let e = other.chunks_exact(3).zip(p.data().chunks_exact(4)).map(|(a, b)| (0..3).map(|k| (a[k] as f64 - b[k] as f64).powi(2)).sum::<f64>()).sum::<f64>() / (w * h * 3) as f64;
            assert!(e < 16.0, "{w}x{h}: {e}");
        }
        // (noise at the finest: every code used, long runs of nothing too)
        let mut p = picture(256, 256, 9);
        for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() { if i % 7 == 0 { c[0] = 255; c[1] = 0; } if i % 11 == 0 { c[2] = 0; } }
        for q in [5, 50, 100] { let b = jpeg(&p, q).unwrap(); assert!(jpeg_decoder::Decoder::new(&b[..]).decode().is_ok() && crate::wall::jpeg_for(&b, 256, 256).is_some(), "{q}"); }
        for t in [REST_L, REST_C] {
            assert_eq!(t.0.iter().map(|n| *n as usize).sum::<usize>(), t.1.len());
            let c = codes(t);
            for run in 0..16 { for size in 1..11 { assert!(c[run << 4 | size].1 > 0, "{run} {size}"); } }
            assert!(c[0].1 > 0 && c[0xF0].1 > 0);
        }
    }

    /// made once, used after; made anew for a picture replaced (by an older one too) and for a
    /// copy that's damaged or cut short; nothing half-written left
    #[test]
    fn a_copy_is_made_once_and_only_used_while_its_true() {
        let d = Dir::new("copy");
        let (dir, p) = (d.0.join("thumbs"), d.0.join("a picture.png"));
        picture(2000, 1200, 1).save_png(&p).unwrap();
        let want = [(7usize, (384u32, 240u32)), (8, (1400, 800))];
        assert_eq!(cards_of(&dir, &p, &want), vec![(7, Some((384, 240))), (8, Some((1400, 800)))]);
        let f = file_of(&dir, &p);
        let at = |f: &Path| std::fs::metadata(f).unwrap().modified().unwrap();
        let first = at(&f);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // (used: not written again, and it's the picture)
        std::thread::sleep(std::time::Duration::from_millis(20));
        cards_of(&dir, &p, &want);
        assert_eq!(at(&f), first);
        let copy = kept(&dir, &p, Stamp::of(&p).unwrap(), (1400, 800)).unwrap();
        assert_eq!((copy.width(), copy.height()), (1536, 922));
        assert!(apart(&filled(&picture(2000, 1200, 1), 384, 240).unwrap(), &filled(&copy, 384, 240).unwrap()) < 12.0);
        // (damaged: a byte in the middle, then cut short: gone, then made again)
        for cut in [false, true] {
            let mut b = std::fs::read(&f).unwrap();
            if cut { b.truncate(b.len() / 2); } else { let m = b.len() / 2; b[m] ^= 0x5A; }
            std::fs::write(&f, b).unwrap();
            assert!(kept(&dir, &p, Stamp::of(&p).unwrap(), (384, 240)).is_none() && !f.exists());
            assert!(cards_of(&dir, &p, &want).iter().all(|c| c.1.is_some()) && f.exists());
        }
        // (another picture under its name, with an older date)
        picture(2000, 1200, 5).save_png(&p).unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000)).unwrap();
        assert!(kept(&dir, &p, Stamp::of(&p).unwrap(), (384, 240)).is_none());
        cards_of(&dir, &p, &want);
        let copy = kept(&dir, &p, Stamp::of(&p).unwrap(), (384, 240)).unwrap();
        assert!(apart(&filled(&picture(2000, 1200, 5), 384, 240).unwrap(), &filled(&copy, 384, 240).unwrap()) < 12.0);
        // (larger cards than it was made for: made larger, once)
        cards_of(&dir, &p, &[(1, (1900, 1100))]);
        assert!(kept(&dir, &p, Stamp::of(&p).unwrap(), (1900, 1100)).is_some());
        // (not a picture: said so, no copy)
        let bad = d.0.join("bad.png");
        std::fs::write(&bad, b"nothing").unwrap();
        assert_eq!(cards_of(&dir, &bad, &want), vec![(7, None), (8, None)]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    /// made smaller it's the same picture: flat stays flat, a slope a slope, in the right place,
    /// and see-through ones have no colour over their see-through part
    #[test]
    fn a_picture_made_smaller_is_the_same_picture() {
        let mut p = Pixmap::new(1000, 600).unwrap();
        for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() { let x = (i % 1000 / 5) as u8; c.copy_from_slice(&[x, 77, 200, 255]); }
        for (w, h) in [(1000, 600), (900, 540), (384, 240), (333, 111), (100, 60), (7, 5)] {
            let s = filled(&p, w, h).unwrap();
            let q = (1000.0 / w as f32).min(600.0 / h as f32);
            let off = (1000.0 - w as f32 * q) / 2.0;
            for (i, c) in s.data().chunks_exact(4).enumerate() {
                assert_eq!(c[1..], [77, 200, 255], "{w}x{h}");
                let x = off + ((i as u32 % w) as f32 + 0.5) * q;
                let edge = x < 2.6 * q + 5.0 || x > 995.0 - 2.6 * q;
                assert!((c[0] as f32 - (x / 5.0 - 0.5)).abs() < if edge { 6.0 + q } else { 1.6 }, "{w}x{h} {x}: {}", c[0]);
            }
        }
        for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() { if i % 1000 / 10 % 2 == 0 { c.fill(0); } }
        assert!(filled(&p, 640, 384).unwrap().data().chunks_exact(4).all(|c| c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3]));
    }

    /// a card is what the picker drew before: the picture read for its size, its colours in the
    /// screen's order. From the picture and from its copy
    #[test]
    fn a_card_has_the_screens_colours() {
        let d = Dir::new("colours");
        let p = d.0.join("orange.png");
        let mut px = Pixmap::new(1700, 1000).unwrap();
        for c in px.data_mut().chunks_exact_mut(4) { c.copy_from_slice(&[250, 120, 10, 255]); }
        px.save_png(&p).unwrap();
        let was = crate::wall::render(&p, 384, 240).unwrap();
        for _ in 0..2 {
            cards(&d.0.join("thumbs"), &p, &[(0, (384, 240))], &mut |_, c| {
                let c = c.unwrap();
                assert!(c.data().iter().zip(&was).all(|(a, b)| a.abs_diff(*b) <= 3), "{:?} {:?}", &c.data()[..4], &was[..4]);
            });
        }
    }

    #[test]
    fn a_copy_is_as_large_as_the_cards_need() {
        assert_eq!(copy_size(3840, 2160, BOX), (1536, 864));
        assert_eq!(copy_size(800, 450, BOX), (800, 450));
        assert_eq!(copy_size(2160, 3840, BOX), (1536, 2731));
        let (w, h) = copy_size(20000, 2000, BOX);
        assert!(w * h < 4_600_000 && w > h * 9, "{w} {h}");
    }

    /// the copies of pictures that are gone go, and the oldest over the limit; nobody else's files
    #[test]
    fn the_folder_is_kept_small() {
        let d = Dir::new("tidy");
        let dir = d.0.join("thumbs");
        let pics: Vec<PathBuf> = (0..4).map(|i| d.0.join(format!("{i}.png"))).collect();
        for (i, p) in pics.iter().enumerate() {
            picture(320, 200, i as u32).save_png(p).unwrap();
            cards_of(&dir, p, &[(0, (384, 240))]);
            std::fs::File::options().write(true).open(file_of(&dir, p)).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(1000 - i as u64 * 100)).unwrap();
        }
        let away = PathBuf::from("/nowhere-at-all/drive/x.png");
        assert!(keep(&dir, &away, Stamp { at: (1, 1), len: 1 }, BOX, &picture(64, 40, 1)));
        std::fs::write(dir.join("0036787972447a5465c8f596afec9261-960.jpg"), b"x").unwrap();
        std::fs::write(dir.join("mine.jpg"), b"x").unwrap();
        std::fs::remove_file(&pics[2]).unwrap();
        tidy_in(&dir, u64::MAX);
        let there = |p: &Path| file_of(&dir, p).exists();
        assert_eq!([0, 1, 2, 3].map(|i| there(&pics[i])), [true, true, false, true]);
        assert!(there(&away) && dir.join("mine.jpg").exists() && !dir.join("0036787972447a5465c8f596afec9261-960.jpg").exists());
        let len = |p: &Path| std::fs::metadata(file_of(&dir, p)).unwrap().len();
        tidy_in(&dir, len(&pics[1]) + len(&pics[3]) + len(&away));
        assert_eq!([0, 1, 3].map(|i| there(&pics[i])), [false, true, true]);
    }

    /// MONOLITH_TEST_JPEG=<a 4K one> … --ignored --nocapture card_speed: what each part of a card takes
    #[test]
    #[ignore]
    fn card_speed() {
        let Some(p) = std::env::var_os("MONOLITH_TEST_JPEG").map(PathBuf::from) else { return };
        let d = Dir::new("speed");
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        for _ in 0..2 {
            let t = std::time::Instant::now(); let src = crate::wall::decode_for(&p, BOX.0, BOX.1).unwrap(); let a = ms(t);
            let t = std::time::Instant::now(); let c = filled(&src, 1536, 864).unwrap(); let b = ms(t);
            let t = std::time::Instant::now(); filled(&c, 747, 420).unwrap(); let e = ms(t);
            let t = std::time::Instant::now(); filled(&c, 384, 240).unwrap(); let f = ms(t);
            let t = std::time::Instant::now(); keep(&d.0, &p, Stamp::of(&p).unwrap(), BOX, &c); let g = ms(t);
            let t = std::time::Instant::now(); kept(&d.0, &p, Stamp::of(&p).unwrap(), (747, 420)).unwrap(); let h = ms(t);
            let t = std::time::Instant::now(); kept(&d.0, &p, Stamp::of(&p).unwrap(), (384, 240)).unwrap(); let i = ms(t);
            let b_ = std::fs::read(file_of(&d.0, &p)).unwrap();
            let t = std::time::Instant::now(); md5::compute(&b_); let j = ms(t);
            eprintln!("read {}x{} {a:.1}, to its copy {b:.1}, a large card {e:.1}, a small one {f:.1}, written {g:.1} ({} KB); the copy read {h:.1} / {i:.1}, its sum {j:.1}", src.width(), src.height(), b_.len() >> 10);
        }
    }

    fn ask(list: &[(usize, &str)]) -> Vec<ThumbRequest> { list.iter().map(|(k, p)| (*k, PathBuf::from(p))).collect() }
    fn weighed(q: &mut Queue, list: &[(&str, u64)]) { for (p, n) in list { q.takes.insert(p.into(), n << 20); } }
    fn read(p: &str, keys: &[usize]) -> Next { Next::Read(p.into(), keys.to_vec()) }

    /// the first asked first, each picture once for all its cards; a new list takes the old one's place
    #[test]
    fn the_nearest_card_is_read_first_and_the_newest_view_counts() {
        let mut q = Queue::default();
        q.ask(ask(&[(100, "m"), (101, "r"), (0, "m"), (1, "r"), (2, "l")]));
        assert_eq!(q.next(), Next::Weigh("m".into()));
        weighed(&mut q, &[("m", 20), ("r", 20), ("l", 20), ("z", 20)]);
        assert_eq!(q.next(), read("m", &[100, 0]));
        assert_eq!(q.next(), read("r", &[101, 1]));
        // (moved on: "l" isn't wanted any more; "m" is being read, not begun twice)
        q.ask(ask(&[(9, "z"), (100, "m")]));
        assert_eq!(q.next(), read("z", &[9]));
        assert_eq!(q.next(), Next::Wait);
        q.done(Path::new("m"), &[100, 0]);
        assert_eq!(q.next(), Next::Wait);
        // (one that didn't come out and is asked for again: again)
        q.ask(ask(&[(1, "r")]));
        q.done(Path::new("r"), &[]);
        weighed(&mut q, &[("r", 20)]);
        assert_eq!(q.next(), read("r", &[1]));
    }

    /// no more at once than there's room for; a huge one by itself, not passed by the ones after it
    #[test]
    fn huge_pictures_are_read_by_themselves() {
        let mut q = Queue::default();
        q.ask(ask(&[(1, "a"), (2, "huge"), (3, "b")]));
        weighed(&mut q, &[("a", 30), ("huge", 900), ("b", 30)]);
        assert_eq!(q.next(), read("a", &[1]));
        assert_eq!(q.next(), Next::Wait);
        q.done(Path::new("a"), &[1]);
        assert_eq!(q.next(), read("huge", &[2]));
        assert_eq!(q.next(), Next::Wait);
        q.done(Path::new("huge"), &[2]);
        assert_eq!(q.next(), read("b", &[3]));
    }

    /// the threads end to end: every card asked for comes, and they're gone with the picker
    #[test]
    fn the_readers_give_every_card() {
        let d = Dir::new("pool");
        let list: Vec<ThumbRequest> = (0..9).map(|i| { let p = d.0.join(format!("{i}.gif")); (i, p) }).collect();
        let (tx, rx) = calloop::channel::channel();
        let pool = Pool::new(tx, |_| (64, 40));
        pool.ask(list.clone());
        let mut got: Vec<usize> = (0..9).map(|_| rx.recv().unwrap().0).collect();
        got.sort();
        assert_eq!(got, (0..9).collect::<Vec<_>>());
        drop(pool);
        assert!(rx.recv().is_err());
    }
}
