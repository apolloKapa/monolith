//! What the wallpaper picker knows of a wallpaper besides its picture (#76): its size and weight,
//! four colours of it and the colour families it belongs to (the picker's colour filter), when it
//! was last on and since when it's a favourite.
//!
//! The colours come from the picture itself, read small on one quiet thread while the picker is
//! open, and are kept in ~/.cache/monolith/wall-colors.json: a folder is read once. What was on
//! and when, and the favourites' dates, are yours, not a cache: ~/.local/state/monolith/wallpapers.json

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

/// a wallpaper's facts. `w` 0: not known (a video nobody looked at yet)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info { pub w: u32, pub h: u32, pub bytes: u64, pub pal: [[u8; 3]; 4], pub hues: u8, mtime: u64 }

/// the colour families of the filter, as shown (a family's own colour, the same in every theme)
pub const HUES: [([u8; 3], &str); 8] = [([0x8f, 0x86, 0xff], "Indigo"), ([0x39, 0xd6, 0xc6], "Green"), ([0xe0, 0x5a, 0x63], "Red"), ([0xf0, 0xa3, 0x5e], "Orange"),
    ([0xff, 0x5f, 0xa2], "Pink"), ([0x66, 0xb6, 0xff], "Blue"), ([0xa4, 0x5c, 0xff], "Purple"), ([0x9a, 0x9a, 0xa2], "Grey")];

/// the family a colour is in: grey with next to no colour, else by its hue
pub fn family([r, g, b]: [u8; 3]) -> usize {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    if mx < 0.12 || d < 0.10 || d / mx.max(0.001) < 0.18 { return 7; }
    let h = 60.0 * if mx == r { ((g - b) / d).rem_euclid(6.0) } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    match h { h if !(15.0..345.0).contains(&h) => 2, h if h < 70.0 => 3, h if h < 190.0 => 1, h if h < 228.0 => 5, h if h < 256.0 => 0, h if h < 300.0 => 6, _ => 4 }
}

/// the families a picture belongs to, one bit each: the one or two most of its colour is in, grey
/// when there's hardly any. `px`: its colours, a few hundred of them
pub fn families(px: &[[u8; 3]]) -> u8 {
    if px.is_empty() { return 1 << 7; }
    // (a strong colour counts for more than a faded one: a grey street with a red sign is red to the eye)
    let mut sum = [0.0f32; 8];
    let mut coloured = 0usize;
    for c in px {
        let f = family(*c);
        if f == 7 { continue; }
        coloured += 1;
        let (mx, mn) = (c[0].max(c[1]).max(c[2]) as f32, c[0].min(c[1]).min(c[2]) as f32);
        sum[f] += 0.25 + (mx - mn) / 255.0;
    }
    if (coloured as f32) < px.len() as f32 * 0.10 { return 1 << 7; }
    let all: f32 = sum.iter().sum();
    let mut by: Vec<usize> = (0..7).collect();
    by.sort_by(|a, b| sum[*b].total_cmp(&sum[*a]));
    let mut bits = 1u8 << by[0];
    if sum[by[1]] > all * 0.28 { bits |= 1 << by[1]; }
    bits
}

fn lum(c: [f32; 3]) -> f32 { 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] }

/// four colours that stand for a picture, dark to light: its colours gathered round four of them
pub fn palette(px: &[[u8; 3]]) -> [[u8; 3]; 4] {
    if px.is_empty() { return [[0; 3]; 4]; }
    let mut all: Vec<[f32; 3]> = px.iter().map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect();
    all.sort_by(|a, b| lum(*a).total_cmp(&lum(*b)));
    let n = all.len();
    let mut mid = [0.06, 0.38, 0.68, 0.96].map(|q: f32| all[((n - 1) as f32 * q) as usize]);
    for _ in 0..8 {
        let mut sum = [[0.0f32; 4]; 4];
        for c in &all {
            let d = |m: &[f32; 3]| (0..3).map(|i| (m[i] - c[i]) * (m[i] - c[i])).sum::<f32>();
            let k = (0..4).min_by(|a, b| d(&mid[*a]).total_cmp(&d(&mid[*b]))).unwrap_or(0);
            for i in 0..3 { sum[k][i] += c[i]; }
            sum[k][3] += 1.0;
        }
        for k in 0..4 { if sum[k][3] > 0.0 { mid[k] = [sum[k][0] / sum[k][3], sum[k][1] / sum[k][3], sum[k][2] / sum[k][3]]; } }
    }
    mid.sort_by(|a, b| lum(*a).total_cmp(&lum(*b)));
    mid.map(|c| [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8])
}

/// "16:9", "21:9"…, the nearest of the usual ones when it's close to one, else to one ("1.42:1")
pub fn ratio(w: u32, h: u32) -> String {
    if w == 0 || h == 0 { return "—".into(); }
    let r = w as f32 / h as f32;
    for (a, b, v) in [(16, 9, 16.0 / 9.0), (16, 10, 1.6), (21, 9, 64.0 / 27.0), (21, 9, 43.0 / 18.0), (32, 9, 32.0 / 9.0), (4, 3, 4.0 / 3.0), (3, 2, 1.5), (5, 4, 1.25), (1, 1, 1.0), (9, 16, 0.5625), (10, 16, 0.625), (9, 21, 27.0 / 64.0), (3, 4, 0.75), (2, 3, 2.0 / 3.0), (17, 9, 256.0 / 135.0)] {
        if (r / v - 1.0).abs() < 0.012 { return format!("{a}:{b}"); }
    }
    if r >= 1.0 { format!("{r:.2}:1") } else { format!("1:{:.2}", 1.0 / r) }
}

/// "3.1 MB"
pub fn weight(b: u64) -> String {
    let m = b as f64 / (1 << 20) as f64;
    if m >= 1024.0 { format!("{:.1} GB", m / 1024.0) } else if m >= 10.0 { format!("{m:.0} MB") } else if m >= 1.0 { format!("{m:.1} MB") } else { format!("{} KB", (b >> 10).max(1)) }
}

/// a day as "18 Oct 2026" (seconds since 1970)
pub fn day(secs: u64) -> String {
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{} {} {}", tm.tm_mday, crate::i18n::tr(MON[tm.tm_mon.clamp(0, 11) as usize]), tm.tm_year + 1900)
    }
}

fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

// ── what was on, and the favourites' dates ──

/// the last ones that were on, newest first, and since when each favourite is one
#[derive(Clone, Debug, Default, PartialEq)]
struct Past { on: Vec<(String, u64)>, favs: HashMap<String, u64> }
/// how many of the last ones are kept
const KEEP: usize = 200;

impl Past {
    fn parse(v: &Value) -> Past {
        let on = v["history"].as_array().into_iter().flatten().filter_map(|e| Some((e[0].as_str().filter(|p| !p.is_empty())?.to_string(), e[1].as_u64().unwrap_or(0)))).take(KEEP).collect();
        let favs = v["favouriteSince"].as_object().into_iter().flatten().filter_map(|(k, t)| Some((k.clone(), t.as_u64()?))).collect();
        Past { on, favs }
    }
    fn json(&self) -> Value { json!({ "history": self.on.iter().map(|(p, t)| json!([p, t])).collect::<Vec<_>>(), "favouriteSince": self.favs }) }
    /// that one is on now: first in the list. False when it was already
    fn put(&mut self, p: &str, at: u64) -> bool {
        if self.on.first().is_some_and(|f| f.0 == p) { return false; }
        self.on.retain(|x| x.0 != p);
        self.on.insert(0, (p.to_string(), at));
        self.on.truncate(KEEP);
        true
    }
}

static PAST: Mutex<Option<(PathBuf, Past)>> = Mutex::new(None);
fn past_file() -> PathBuf { PathBuf::from(format!("{}/wallpapers.json", crate::makepal::state_dir())) }
fn past<R>(f: impl FnOnce(&mut Past) -> R) -> R {
    let file = past_file();
    let mut g = PAST.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|p| p.0 != file) {
        let had = std::fs::read(&file).ok();
        let v = had.as_deref().and_then(|s| serde_json::from_slice::<Value>(s).ok()).unwrap_or(Value::Null);
        // (one that can't be understood is put aside, not written over with an empty one)
        if v.is_null() && had.is_some_and(|b| !b.is_empty()) { let _ = std::fs::rename(&file, file.with_extension("json.broken")); }
        *g = Some((file, Past::parse(&v)));
    }
    f(&mut g.as_mut().expect("just read").1)
}
/// written on a thread of its own, one at a time, always what's true then
fn past_save() {
    static ONE: Mutex<()> = Mutex::new(());
    let file = past_file();
    std::thread::spawn(move || {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let v = past(|p| p.json());
        crate::secure::write_private(&file, v.to_string().as_bytes());
    });
}

/// that wallpaper is on (picked, or the playlist's turn): the picker's History
pub fn used(p: &str) { if !p.is_empty() && past(|h| h.put(p, now())) { past_save(); } }
/// the last ones that were on, newest first
pub fn history() -> Vec<String> { past(|h| h.on.iter().map(|x| x.0.clone()).collect()) }
/// starred now, or not any more
pub fn starred(p: &str, on: bool) { past(|h| if on { h.favs.insert(p.to_string(), now()); } else { h.favs.remove(p); }); past_save(); }
/// since when it's a favourite (None: starred before this was kept)
pub fn starred_since(p: &str) -> Option<u64> { past(|h| h.favs.get(p).copied()) }

// ── the pictures' colours, sizes and weights ──

#[derive(Default)]
struct Store { map: HashMap<PathBuf, Info>, read: bool, dirty: bool, first: Option<PathBuf>, queue: VecDeque<PathBuf>, total: usize, failed: std::collections::HashSet<PathBuf>,
    /// how many times the whole folder was asked for, and how many times a picture's colours changed
    asked: u64, seen: u64 }
static STORE: Mutex<Option<Store>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
fn store<R>(f: impl FnOnce(&mut Store) -> R) -> R { let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Default::default)) }
fn cache_file() -> PathBuf { PathBuf::from(format!("{}/.cache/monolith/wall-colors.json", std::env::var("HOME").unwrap_or_default())) }

fn to_json(i: &Info) -> Value { json!([i.mtime, i.bytes, i.w, i.h, i.hues, i.pal.iter().map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect::<Vec<_>>()]) }
fn from_json(v: &Value) -> Option<Info> {
    let n = |i: usize| v[i].as_u64();
    let mut pal = [[0u8; 3]; 4];
    for (k, c) in pal.iter_mut().enumerate() { let x = v[5][k].as_u64()?; *c = [(x >> 16) as u8, (x >> 8) as u8, x as u8]; }
    Some(Info { mtime: n(0)?, bytes: n(1)?, w: n(2)? as u32, h: n(3)? as u32, hues: n(4)? as u8, pal })
}

/// what's known of it already
pub fn get(p: &Path) -> Option<Info> { store(|s| s.map.get(p).copied()) }
/// the families of each of these (a filter over the whole folder: asked for once, not one by one)
pub fn with_hue(list: &[PathBuf], hue: usize) -> std::collections::HashSet<usize> { store(|s| list.iter().enumerate().filter(|(_, p)| s.map.get(*p).is_some_and(|i| i.hues >> hue & 1 == 1)).map(|(i, _)| i).collect()) }
/// how far the reading is: (done, of how many); None when there's nothing left to read
pub fn progress() -> Option<(usize, usize)> { store(|s| (!s.queue.is_empty() && s.total > 0).then(|| (s.total - s.queue.len().min(s.total), s.total))) }
/// moves on each time a picture's colours do, or one comes or goes (what a colour leaves changes with
/// it). How many are known stayed the same when a picture was replaced under its own name (#1237)
pub fn colours() -> u64 { store(|s| s.seen) }
/// known from now on (None: gone)
fn know(s: &mut Store, p: &Path, i: Option<Info>) {
    let was = match i { Some(i) => s.map.insert(p.to_path_buf(), i), None => s.map.remove(p) };
    if was != i { s.dirty = true; }
    if was.map(|w| w.hues) != i.map(|i| i.hues) { s.seen += 1; }
}
/// the pictures left to read, from the `n`th time they were asked for. Asked again meanwhile: false,
/// that one's worked out on the next turn. (By how many there are, one picture put in for another
/// kept the old list, and the new one had no colours (#1238))
fn left(s: &mut Store, n: u64, list: &[PathBuf], left: VecDeque<PathBuf>) -> bool {
    if s.asked != n || s.total != 0 { return false; }
    s.queue = left.into_iter().filter(|p| !s.failed.contains(p)).collect();
    s.total = s.queue.len();
    // (ones that are gone go from the cache too)
    let all: std::collections::HashSet<&PathBuf> = list.iter().collect();
    let gone: Vec<PathBuf> = s.map.keys().filter(|p| !all.contains(p)).cloned().collect();
    for p in gone { know(s, &p, None); }
    true
}
/// this one next, before the rest (the one in the middle: its facts are on show)
pub fn first(p: &Path) {
    let go = store(|s| { if s.map.get(p).is_some_and(|i| i.w > 0) || s.failed.contains(p) || s.first.as_deref() == Some(p) { return false; } s.first = Some(p.to_path_buf()); true });
    if go { run(); }
}
/// the whole folder's, the ones not known yet (or changed since); `again`: the ones that couldn't be read too
pub fn scan(list: &[PathBuf], again: bool) {
    store(|s| { if again { s.failed.clear(); } s.queue = list.iter().cloned().collect(); s.total = 0; s.asked += 1; });
    run();
}
/// the stills of some videos were made since: those are read now
pub fn stills(list: &[PathBuf]) {
    store(|s| s.failed.retain(|p| !crate::wallpick::moving(p)));
    if store(|s| s.queue.is_empty()) { scan(list, false); }
}
/// let go with the picker's kept pictures (what's known is in its file)
pub fn forget() { if !BUSY.load(Ordering::SeqCst) { store(|s| *s = Store::default()); } }

fn facts(p: &Path) -> Option<(u64, u64)> { let m = std::fs::metadata(p).ok()?; Some((m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs(), m.len())) }

/// a video's own size
fn video_size(p: &Path) -> (u32, u32) {
    let t = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(p).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let mut n = t.split(',').filter_map(|x| x.trim().parse::<u32>().ok());
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// everything about one of them. `whole`: a video's size too (a program started for it: only for
/// the one on show)
fn look(p: &Path, whole: bool) -> Option<Info> {
    let (mtime, bytes) = facts(p)?;
    let video = crate::wallpick::moving(p);
    let pic = if video { PathBuf::from(format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", std::env::var("HOME").unwrap_or_default(), md5::compute(p.to_string_lossy().as_bytes()))) } else { p.to_path_buf() };
    // (a video whose still isn't made yet: asked again when it is)
    let (w, h) = if video { if whole { video_size(p) } else { (0, 0) } } else { crate::wall::pic_size(&pic).unwrap_or((0, 0)) };
    // (small: a JPEG is read at an eighth, and a few hundred points of it say as much as all of it)
    // (from the picker's own copy when it made one. Not in turn with the desktop's picture, which
    // waited for this thread though it gives way to everything: only a huge one is (#83))
    let small = crate::wallthumb::small(&pic, 96, 60).or_else(|| if crate::wall::takes(&pic, 96, 60) < 64 << 20 { crate::wall::aside(|| crate::wall::decode_for(&pic, 96, 60)) } else { crate::wall::decode_for(&pic, 96, 60) })?;
    let (sw, sh) = (small.width() as usize, small.height() as usize);
    let d = small.data();
    let (nx, ny) = (36usize, 22usize);
    let mut px = Vec::with_capacity(nx * ny);
    for j in 0..ny { for i in 0..nx {
        // (each point the middling of a few beside it: one stray pixel isn't its colour)
        let (x, y) = (i * sw / nx, j * sh / ny);
        let (mut c, mut n) = ([0u32; 3], 0u32);
        for (ox, oy) in [(0, 0), (sw / nx / 2, 0), (0, sh / ny / 2), (sw / nx / 2, sh / ny / 2)] {
            let k = ((y + oy).min(sh - 1) * sw + (x + ox).min(sw - 1)) * 4;
            for q in 0..3 { c[q] += d[k + q] as u32; }
            n += 1;
        }
        px.push([(c[0] / n) as u8, (c[1] / n) as u8, (c[2] / n) as u8]);
    } }
    Some(Info { w, h, bytes, pal: palette(&px), hues: families(&px), mtime })
}

fn save() {
    let v = store(|s| { if !s.dirty { return None; } s.dirty = false; Some(Value::Object(s.map.iter().map(|(p, i)| (p.to_string_lossy().to_string(), to_json(i))).collect())) });
    if let Some(v) = v { crate::secure::write_private(&cache_file(), v.to_string().as_bytes()); }
}

/// the thread that reads them: the one on show first, then the rest in order, while the picker is
/// open. It gives way to everything else, and is gone when there's nothing left to read
fn run() {
    if BUSY.swap(true, Ordering::SeqCst) { return; }
    let _ = std::thread::Builder::new().name("wallinfo".into()).spawn(|| {
        #[cfg(target_os = "linux")]
        unsafe { libc::setpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t, 15); }
        if !store(|s| s.read) {
            let v = std::fs::read_to_string(cache_file()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
            let kept: HashMap<PathBuf, Info> = v.as_object().into_iter().flatten().filter_map(|(p, i)| Some((PathBuf::from(p), from_json(i)?))).collect();
            store(|s| { for (p, i) in kept { s.map.entry(p).or_insert(i); } s.read = true; s.seen += 1; });
            crate::wallpick::redraw();
        }
        let mut told = std::time::Instant::now();
        let mut since = 0;
        loop {
            // (the list just asked for: the ones known and unchanged taken out first, so what's
            // counted is what's really left)
            let list = store(|s| (s.total == 0 && !s.queue.is_empty()).then(|| (s.asked, s.queue.iter().cloned().collect::<Vec<_>>())));
            if let Some((n, list)) = list {
                let known = store(|s| s.map.clone());
                let rest: VecDeque<PathBuf> = list.iter().filter(|p| match (known.get(*p), facts(p)) { (Some(i), Some((m, b))) => i.mtime != m || i.bytes != b, (None, Some(_)) => true, _ => false }).cloned().collect();
                store(|s| left(s, n, &list, rest));
                crate::wallpick::redraw();
                continue;
            }
            let open = crate::wallpick::OPEN.load(Ordering::SeqCst);
            let (one, shown) = store(|s| match s.first.take() { Some(p) => (Some(p), true), None if open => (s.queue.front().cloned(), false), None => (None, false) });
            let Some(p) = one else {
                save();
                // (let go under the lock, looked at once more: one asked for just then isn't missed)
                let more = store(|s| { let m = s.first.is_some() || (open && !s.queue.is_empty()); if !m { if !open { s.queue.clear(); s.total = 0; } BUSY.store(false, Ordering::SeqCst); } m });
                if more { continue; }
                crate::wallpick::redraw();
                return;
            };
            // (the cards' pictures first: this one is then read from its small copy)
            for _ in 0..100 { if !crate::wallthumb::busy() { break; } std::thread::sleep(std::time::Duration::from_millis(30)); }
            // (known from before: only what's missing)
            let had = store(|s| s.map.get(&p).copied()).filter(|i| facts(&p) == Some((i.mtime, i.bytes)));
            let got = match had { Some(mut i) if shown && i.w == 0 => { (i.w, i.h) = video_size(&p); Some(i) } Some(i) => Some(i), None => look(&p, shown) };
            store(|s| {
                match got { Some(i) => { know(s, &p, Some(i)); if i.w == 0 && shown { s.failed.insert(p.clone()); } } None => { s.failed.insert(p.clone()); } }
                if s.queue.front() == Some(&p) { s.queue.pop_front(); } else if shown { s.queue.retain(|q| *q != p); }
            });
            since += 1;
            if since >= 300 { since = 0; save(); }
            // (told as it goes, a few times a second; the one on show at once)
            if shown || told.elapsed().as_millis() > 300 || store(|s| s.queue.is_empty()) { told = std::time::Instant::now(); crate::wallpick::redraw(); }
        }
    }).map_err(|_| BUSY.store(false, Ordering::SeqCst));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a picture replaced under its own name changes what a colour leaves (#1237), and an older
    /// reading of the folder never takes the place of a newer one of the same length (#1238)
    #[test]
    fn a_replaced_picture_is_read_and_filtered_again() {
        let mut s = Store::default();
        let (a, b) = (PathBuf::from("/w/a.png"), PathBuf::from("/w/b.png"));
        let red = Info { hues: 1 << 2, mtime: 1, ..Default::default() };
        know(&mut s, &a, Some(red));
        let n = s.seen;
        know(&mut s, &a, Some(Info { w: 100, ..red }));
        assert_eq!(s.seen, n, "its size alone changes no filter");
        know(&mut s, &a, Some(Info { hues: 1 << 5, mtime: 2, ..red }));
        assert_eq!((s.seen, s.map.len()), (n + 1, 1));
        // (the folder asked for with b in place of a, while a's list was still being gone through)
        let old = vec![a.clone()];
        (s.asked, s.queue, s.total) = (2, [b.clone()].into(), 0);
        assert!(!left(&mut s, 1, &old, old.clone().into()));
        assert_eq!(s.queue, [b.clone()]);
        assert!(left(&mut s, 2, &[b.clone()], [b.clone()].into()));
        assert_eq!((s.queue.clone(), s.total, s.map.len(), s.seen), ([b].into(), 1, 0, n + 2));
    }

    #[test]
    fn a_colour_is_in_the_family_the_eye_puts_it_in() {
        for (i, (c, name)) in HUES.iter().enumerate() { assert_eq!(family(*c), i, "{name}"); }
        assert_eq!(family([0, 0, 0]), 7);
        assert_eq!(family([255, 255, 255]), 7);
        assert_eq!(family([255, 0, 0]), 2);
        assert_eq!(family([30, 200, 40]), 1);
        assert_eq!(family([250, 230, 40]), 3);
    }

    #[test]
    fn a_picture_has_the_one_or_two_families_most_of_it_is() {
        let mut px = vec![[20u8, 20, 24]; 60];
        px.extend(vec![[220u8, 40, 50]; 40]);
        assert_eq!(families(&px), 1 << 2);
        px.extend(vec![[60u8, 150, 250]; 40]);
        assert_eq!(families(&px), 1 << 2 | 1 << 5);
        assert_eq!(families(&vec![[128u8, 128, 130]; 50]), 1 << 7);
        assert_eq!(families(&[]), 1 << 7);
    }

    #[test]
    fn a_palette_goes_from_dark_to_light() {
        let mut px = vec![[10u8, 10, 40]; 30];
        px.extend(vec![[70u8, 40, 200]; 30]);
        px.extend(vec![[190u8, 160, 250]; 30]);
        px.extend(vec![[255u8, 220, 240]; 30]);
        assert_eq!(palette(&px), [[10, 10, 40], [70, 40, 200], [190, 160, 250], [255, 220, 240]]);
        assert_eq!(palette(&vec![[9u8, 9, 9]; 3]), [[9; 3]; 4]);
    }

    #[test]
    fn ratios_and_weights_read_as_people_say_them() {
        assert_eq!((ratio(3840, 2160), ratio(1920, 1200), ratio(3440, 1440), ratio(5120, 1440), ratio(1080, 1920)), ("16:9".into(), "16:10".into(), "21:9".into(), "32:9".into(), "9:16".into()));
        assert_eq!((ratio(1000, 700), ratio(0, 10)), ("1.43:1".into(), "—".into()));
        assert_eq!((weight(3_250_000), weight(500), weight(45 << 20), weight(3 << 30)), ("3.1 MB".into(), "1 KB".into(), "45 MB".into(), "3.0 GB".into()));
    }

    #[test]
    fn the_last_one_on_comes_first_and_once() {
        let mut h = Past::default();
        assert!(h.put("a", 1)); assert!(h.put("b", 2)); assert!(!h.put("b", 3)); assert!(h.put("a", 4));
        assert_eq!(h.on, [("a".to_string(), 4), ("b".to_string(), 2)]);
        h.favs.insert("b".into(), 9);
        assert_eq!(Past::parse(&h.json()), h);
        for i in 0..300 { h.put(&i.to_string(), i); }
        assert_eq!(h.on.len(), KEEP);
        assert_eq!(Past::parse(&Value::Null), Past::default());
    }

    #[test]
    fn facts_come_back_from_the_cache_as_they_were() {
        let i = Info { w: 3840, h: 2160, bytes: 12, pal: [[1, 2, 3], [4, 5, 6], [7, 8, 9], [255, 254, 253]], hues: 0b100001, mtime: 77 };
        assert_eq!(from_json(&to_json(&i)), Some(i));
        assert_eq!(from_json(&json!([1, 2])), None);
    }
}
