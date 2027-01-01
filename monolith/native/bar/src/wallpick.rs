//! The wallpaper picker: your wallpapers folder as a grid (small copies of them, read on threads of
//! their own only for the rows in view: wallthumb.rs), the one in use marked; a click or Enter sets it, written
//! to the setting the shell reads (wallpaper.path), so both shells agree.

use std::path::{Path, PathBuf};

use calloop::channel::Sender;
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapMut, Transform};

use crate::draw::Painter;

/// the Gallery and Classic views, the rail, the filters (#76)
#[path = "wallgal.rs"]
pub mod gal;
pub use gal::{Filter, Gal, View};

/// its size on a screen of `sw` x `sh`: all of it
pub fn size_for(sw: u32, sh: u32) -> (u32, u32) { (sw.max(600), sh.max(420)) }
/// the panel's margin: 18, more as Roundness makes its corners (24) cut in
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 18.0) }
/// thumbnails: a grid's, and the big ones (the live grid's, and the cards near the middle of the
/// gallery: made at the size they're shown there, so they're as sharp as the screen)
pub const SMALL: (u32, u32) = (384, 240);
const BIG: (u32, u32) = (768, 460);
static BIG_NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new((BIG.0 as u64) << 32 | BIG.1 as u64);
fn big_size((w, h): (u32, u32)) { BIG_NOW.store((w.clamp(320, 4096) as u64) << 32 | h.clamp(180, 2304) as u64, std::sync::atomic::Ordering::Relaxed); }
fn big_now() -> (u32, u32) { let v = BIG_NOW.load(std::sync::atomic::Ordering::Relaxed); ((v >> 32) as u32, v as u32) }
pub const BIG_KEY: usize = 1 << 40;

fn settings() -> PathBuf { PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

/// the wallpapers folder (Settings → Wallpaper, as the shell finds it)
pub fn dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let read = |p: String| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    // (typed as the field's own example has it, "~/Pictures/Wallpapers": nothing was found there)
    let full = |d: &str| match d.trim().strip_prefix('~') { Some(r) if r.is_empty() || r.starts_with('/') => PathBuf::from(format!("{home}{r}")), _ => PathBuf::from(d) };
    read(settings().to_string_lossy().to_string()).and_then(|v| v["wallpaper"]["dir"].as_str().filter(|d| !d.is_empty()).map(full))
        .or_else(|| read(format!("{home}/.config/monolith/settings.json")).and_then(|v| v["wallpaperDir"].as_str().filter(|d| !d.is_empty()).map(full)))
        .unwrap_or_else(|| crate::deskicons::own_dir("PICTURES", "Pictures", "Wallpapers"))
}

/// A wallpaper whose file isn't where it was (Downloads tidied, a folder renamed): the one of the
/// same name in the wallpapers folder takes its place. A video played on till the next start and
/// then simply stood still, with nothing said. What's still missing is returned, to be told of
pub fn find_moved() -> Vec<String> {
    let v = crate::settings::current();
    let gone = |p: &str| p.starts_with('/') && !Path::new(p).exists() && !crate::wengine::is_engine(Path::new(p));
    let path = v["wallpaper"]["path"].as_str().unwrap_or("");
    let own = v["wallpaper"]["screens"].as_object();
    if !gone(path) && !own.is_some_and(|m| m.values().any(|x| x.as_str().is_some_and(gone))) { return Vec::new(); }
    let all: Vec<PathBuf> = list().into_iter().filter(|p| !crate::wengine::is_engine(p)).collect();
    let (todo, lost) = moved(path, own, &all, &gone);
    for (k, x) in todo { crate::settings::write(k, x); }
    lost
}
fn moved(path: &str, own: Option<&serde_json::Map<String, serde_json::Value>>, all: &[PathBuf], gone: &dyn Fn(&str) -> bool) -> (Vec<(&'static str, serde_json::Value)>, Vec<String>) {
    let (mut todo, mut lost) = (Vec::new(), Vec::new());
    let mut find = |p: &str| -> Option<String> {
        let f = all.iter().find(|a| a.file_name() == Path::new(p).file_name() && !gone(&a.to_string_lossy())).map(|a| a.to_string_lossy().into_owned());
        if f.is_none() && !lost.iter().any(|l| l == p) { lost.push(p.to_string()); }
        f
    };
    if gone(path) { if let Some(f) = find(path) { todo.push(("wallpaper.path", f.into())); } }
    if let Some(m) = own {
        let mut m = m.clone();
        let mut changed = false;
        for x in m.values_mut() { if let Some(f) = x.as_str().filter(|p| gone(p)).and_then(&mut find) { *x = f.into(); changed = true; } }
        if changed { todo.push(("wallpaper.screens", m.into())); }
    }
    (todo, lost)
}
#[cfg(test)]
#[test]
fn a_wallpaper_that_moved_is_found_again() {
    let all: Vec<PathBuf> = ["/w/a.jpg", "/w/Live/cat.mp4"].iter().map(PathBuf::from).collect();
    let gone = |p: &str| p.starts_with("/d/");
    let own = serde_json::json!({"DP-1": "/d/a.jpg", "DP-2": "/w/a.jpg", "DP-3": "/d/other.png"});
    let (todo, lost) = moved("/d/cat.mp4", own.as_object(), &all, &gone);
    assert_eq!(todo[0], ("wallpaper.path", "/w/Live/cat.mp4".into()));
    assert_eq!(todo[1], ("wallpaper.screens", serde_json::json!({"DP-1": "/w/a.jpg", "DP-2": "/w/a.jpg", "DP-3": "/d/other.png"})));
    assert_eq!(lost, ["/d/other.png"]);
    assert_eq!(moved("/w/a.jpg", None, &all, &gone), (vec![], vec![]));
}

pub fn current() -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    v["wallpaper"]["path"].as_str().map(String::from)
}

/// Nothing picked yet (a new install, or a folder that was empty until now): one of the pictures
/// in the folder becomes the wallpaper, any of them, by chance. (It was the first by name: every
/// new install started with the same picture, whichever ten of the pack it had downloaded, since
/// the first name of ten taken at random is nearly always one of the pack's first few.) Written to
/// the settings, so the screens, the colours made from it, the lock and login screens and the
/// picker all read the same one. A still picture before a video. True when it picked one.
pub fn pick_first() -> bool {
    if current().is_some_and(|p| !p.is_empty()) { return false; }
    let all = list();
    let Some(p) = start_of(&all, chance()) else { return false };
    crate::settings::write("wallpaper.path", serde_json::Value::String(p.to_string_lossy().to_string()))
}

/// the one a new install starts with: one of the still pictures (`n` says which), else one of anything
fn start_of(all: &[PathBuf], n: u64) -> Option<&PathBuf> {
    let stills: Vec<&PathBuf> = all.iter().filter(|p| !moving(p)).collect();
    if stills.is_empty() { all.get((n % all.len().max(1) as u64) as usize) } else { Some(stills[(n % stills.len() as u64) as usize]) }
}

/// a number by chance (the system's; the clock's and this process's when that can't be read)
fn chance() -> u64 {
    use std::io::Read;
    let mut b = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_ok() { return u64::from_ne_bytes(b); }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    (t ^ ((std::process::id() as u64) << 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 11
}

/// the pictures, videos and GIFs in the folder and the folders in it (as the shell's `find -maxdepth 2`), by path
pub fn list() -> Vec<PathBuf> {
    let d = dir();
    let mut out = Vec::new();
    let walk = |folder: &Path, deeper: bool, out: &mut Vec<PathBuf>, more: &mut Vec<PathBuf>| {
        let Ok(rd) = std::fs::read_dir(folder) else { return };
        for f in rd.flatten() {
            let p = f.path();
            // (hidden ones (".name") aren't the user's pictures: a thumbnail cache, an editor's
            // backup; they came first, as blank cards)
            if f.file_name().to_string_lossy().starts_with('.') { continue; }
            if p.is_dir() { if deeper { more.push(p); } continue; }
            // (an empty file isn't a picture: a blank card, and a fresh install could pick it)
            if std::fs::metadata(&p).is_ok_and(|m| m.len() == 0) { continue; }
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if p.is_file() && (["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) || VIDEO_EXTS.contains(&ext.as_str())) { out.push(p); }
        }
    };
    let mut subs = Vec::new();
    walk(&d, true, &mut out, &mut subs);
    for sd in subs { walk(&sd, false, &mut out, &mut Vec::new()); }
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    // (Wallpaper Engine's videos after your own, by their titles: wengine.rs)
    for it in crate::wengine::found().items { if !out.contains(&it.video) { out.push(it.video); } }
    out
}

/// what a wallpaper is called in the picker: a Wallpaper Engine one's title, else its file's name
pub fn name_of(p: &Path, ext: bool) -> String {
    crate::wengine::title_of(p).unwrap_or_else(|| (if ext { p.file_name() } else { p.file_stem() }).map(|x| x.to_string_lossy().to_string()).unwrap_or_default())
}

/// the still a video shows until it plays (the picker's card, the wallpaper before its first
/// picture, the lock and login screens): made for each video that has none, one at a time, on a
/// thread of its own; a Wallpaper Engine one from its own preview picture. True for each one
/// made: the picker is drawn again
pub fn make_stills(list: Vec<PathBuf>) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // (asked while a run was on: kept and done after it. They were dropped, and a video that came
    // in meanwhile (a Workshop download) had no card for good (#369))
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) { if let Ok(mut a) = AGAIN.lock() { *a = Some(list); } return; }
    std::thread::spawn(move || {
        let mut list = list;
        loop {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = PathBuf::from(format!("{home}/.cache/monolith/live-thumbs"));
        let _ = std::fs::create_dir_all(&dir);
        let previews: std::collections::HashMap<PathBuf, PathBuf> = crate::wengine::found().items.into_iter().filter_map(|i| Some((i.video, i.preview?))).collect();
        // (the ones without a still, in the list's order: the first cards first)
        // (a still older than its video, one replaced under the same name, is made again (#575))
        let mt = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        let todo: Vec<PathBuf> = list.iter().filter(|v| { let s = dir.join(format!("{:x}.jpg", md5::compute(v.to_string_lossy().as_bytes()))); moving(v) && (!s.is_file() || mt(&s) < mt(v)) }).cloned().collect();
        let queue = std::sync::Arc::new(std::sync::Mutex::new(todo.into_iter()));
        let previews = std::sync::Arc::new(previews);
        // (three at once, each ffmpeg on two threads: a long list done in a few seconds, the
        // processor not filled)
        let workers: Vec<_> = (0..3).map(|n| {
            let (queue, previews, dir) = (queue.clone(), previews.clone(), dir.clone());
            std::thread::spawn(move || loop {
                let Some(v) = queue.lock().ok().and_then(|mut q| q.next()) else { return };
                let out = dir.join(format!("{:x}.jpg", md5::compute(v.to_string_lossy().as_bytes())));
                let tmp = dir.join(format!(".{}-{n}.part.jpg", std::process::id()));
                let run = |args: Vec<std::ffi::OsString>| std::process::Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-threads", "2"]).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()) && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
                let frame = |from: Option<&str>, src: &Path, pick: bool| -> Vec<std::ffi::OsString> {
                    let mut a: Vec<std::ffi::OsString> = Vec::new();
                    if let Some(t) = from { a.extend(["-ss".into(), t.into()]); }
                    // (a GIF or a preview: the one picture of its first few that shows it best, not a black first one)
                    let vf = if pick { "select='not(mod(n\\,5))',scale='min(1920,iw)':-2,thumbnail=6" } else { "scale='min(1920,iw)':-2" };
                    a.extend(["-i".into(), src.as_os_str().to_owned(), "-frames:v".into(), "1".into(), "-vf".into(), vf.into(), "-q:v".into(), "3".into(), tmp.as_os_str().to_owned()]);
                    a
                };
                let gif = v.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
                // (its own preview when it's a sharp one; else a second in, else its first picture)
                let sharp = |p: &Path| std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width", "-of", "csv=p=0"]).arg(p).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default().parse::<u32>().ok().is_some_and(|w| w >= 1280);
                let ok = previews.get(&v).is_some_and(|pv| sharp(pv) && run(frame(None, pv, true)))
                    || (gif && run(frame(None, &v, true)))
                    || (!crate::wall::is_scene(&v.to_string_lossy()) && (run(frame(Some("1"), &v, false)) || run(frame(None, &v, false))))
                    || previews.get(&v).is_some_and(|pv| run(frame(None, pv, true)));
                if ok && std::fs::rename(&tmp, &out).is_ok() { remade(&v); }
                let _ = std::fs::remove_file(&tmp);
            })
        }).collect();
        for w in workers { let _ = w.join(); }
        sharp_stills(&list, &dir);
        // (the next asked meanwhile; none: done. Looked at under the lock with BUSY let go, so one
        // asked just then isn't missed)
        let next = AGAIN.lock().ok().and_then(|mut a| { let n = a.take(); if n.is_none() { BUSY.store(false, std::sync::atomic::Ordering::SeqCst); } n });
        match next { Some(l) => list = l, None => break }
        }
    });
}

/// stills asked for while a run was on
static AGAIN: std::sync::Mutex<Option<Vec<PathBuf>>> = std::sync::Mutex::new(None);

/// Wallpaper Engine's scenes come with a small square picture, blurred on the picker's
/// large card: each gets one as it looks on a screen, from the player itself, one at a time and only
/// while the picker is open (the rest the next time). One it can't take keeps what it has, and isn't
/// tried again until the wallpaper or the player changes
fn sharp_stills(list: &[PathBuf], dir: &Path) {
    let mt = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    let Some(exe) = crate::wengine::player().filter(|x| crate::wengine::player_knows(x).2) else { return };
    let made = crate::wengine::player_date(&exe);
    for v in list.iter().filter(|v| crate::wall::is_scene(&v.to_string_lossy())) {
        if !OPEN.load(std::sync::atomic::Ordering::SeqCst) { return; }
        // (new ones came in, with nothing to show yet: those first, then the rest of these)
        if AGAIN.lock().is_ok_and(|a| a.is_some()) { return; }
        let (still, no) = (still_of(v), still_of(v).with_extension("none"));
        let newest = made.max(mt(v));
        // (a web page's browser draws nothing without a screen: the player takes its picture the
        // first time it's put on (wall::play_scene))
        if crate::wengine::scene_kind(v) == Some("Web page") || crate::wengine::is_page_preset(v) { continue; }
        if mt(&no) >= newest && no.is_file() { continue; }
        if mt(&still) >= newest && crate::wall::pic_size(&still).is_some_and(|(w, _)| w >= 1280) { continue; }
        let part = dir.join(format!(".{}-s.part.jpg", std::process::id()));
        if crate::wengine::take_still(&exe, v, &part, (1920, 1080)) && std::fs::rename(&part, &still).is_ok() { let _ = std::fs::remove_file(&no); remade(v); }
        else { let _ = std::fs::remove_file(&part); let _ = std::fs::write(&no, b""); }
    }
}

/// a live wallpaper's still was made (again): the picker shows the new one
pub fn remade(p: &Path) {
    if let Ok(mut r) = REMADE.lock() { r.push(p.to_path_buf()); }
    STILLS.store(true, std::sync::atomic::Ordering::SeqCst);
    redraw();
}
static REMADE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// a video's still was made since the picker last looked (its empty cards are asked for again)
pub static STILLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the list changed on disk (a wallpaper subscribed to in Steam arrived, or went)
pub static LISTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the picker is open (the watch below looks only then)
pub static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While the picker is open (or a wallpaper picked in its Workshop view is downloading),
/// Wallpaper Engine's folders are looked at every two seconds: a wallpaper Steam finished
/// downloading shows up by itself (the picked one goes on), one unsubscribed from goes
pub fn watch() {
    static ON: std::sync::Once = std::sync::Once::new();
    ON.call_once(|| {
        let _ = std::thread::Builder::new().name("wallwatch".into()).spawn(|| {
            let mut last: Option<Vec<PathBuf>> = None;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                if crate::wengine::waited(std::time::Instant::now()) { redraw(); }
                // (also while one picked in the Workshop view is still downloading, picker closed or not)
                let open = OPEN.load(std::sync::atomic::Ordering::SeqCst);
                if !open && crate::wengine::ws(|d| d.want.is_none()) { last = None; continue; }
                let now: Vec<PathBuf> = crate::wengine::found().items.into_iter().map(|i| i.video).collect();
                if last.as_ref().is_some_and(|l| *l != now) {
                    if open { LISTED.store(true, std::sync::atomic::Ordering::SeqCst); redraw(); } else { crate::wengine::arrived(); }
                }
                last = Some(now);
            }
        });
    });
}

/// the picker's made cards kept while it's closed (only those near where it was: a few dozen)
struct Kept {
    list: Vec<PathBuf>,
    thumbs: std::collections::HashMap<usize, Option<Pixmap>>,
    tiles: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    overlays: std::collections::HashMap<usize, (u32, Pixmap)>,
    /// when the picker closed
    at: std::time::Instant,
}
thread_local! { static KEPT: std::cell::RefCell<Option<Kept>> = const { std::cell::RefCell::new(None) }; }
// (the picker's own scratch pictures, its size each (up to ~5 MB): kept between frames while it's
// open, let go with the kept cards (kept_idle))
/// the panes drawn: their key, what they look like, where they are, their picture
struct Panes { key: String, look: String, at: Vec<[f32; 4]>, pic: std::rc::Rc<gal::Sparse> }
struct Under { key: String, pic: gal::Sparse, hits: Vec<(f32, f32, f32, f32, Hit)>, rows: (i32, i32) }
struct BodyOf { key: u64, hits: Vec<(f32, f32, f32, f32, Hit)>, want: Vec<usize>, places: gal::Places }
thread_local! {
    static CHROME: std::cell::RefCell<Option<(String, gal::Sparse, Vec<(f32, f32, f32, f32, Hit)>)>> = const { std::cell::RefCell::new(None) };
    /// the panes alone, under what's written on them: a button lit up drew every one of them again
    /// (the last two of them: the one before is what a switch comes from)
    static PANES: std::cell::RefCell<Vec<Panes>> = const { std::cell::RefCell::new(Vec::new()) };
    /// what's the same in every picture of a switch from one view to another: the panes and all
    /// that's written on them but the views' own buttons (its key, its picture, its parts, and the
    /// rows on which the two views' panes differ)
    static UNDER: std::cell::RefCell<Option<Under>> = const { std::cell::RefCell::new(None) };
    static BODY: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
    /// what's in BODY while a switch goes on, and what drawing it said (its parts, the pictures it
    /// asks for, where its cards are): drawn again only when that's another one
    static BODY_OF: std::cell::RefCell<Option<BodyOf>> = const { std::cell::RefCell::new(None) };
    static LAYER: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
    // (the rail while the cards are drawn behind it)
    static OVER: std::cell::RefCell<gal::Over> = std::cell::RefCell::new(Default::default());
    // (the rail as drawn on the panel: what it says, its box's rows, its parts)
    static RAIL: std::cell::RefCell<Option<(String, Vec<u8>, Vec<(f32, f32, f32, f32, Hit)>)>> = const { std::cell::RefCell::new(None) };
}
impl Drop for State {
    fn drop(&mut self) {
        let k = Kept { list: std::mem::take(&mut self.list), thumbs: std::mem::take(&mut self.thumbs), tiles: std::mem::take(&mut self.tiles), overlays: std::mem::take(&mut self.overlays), at: std::time::Instant::now() };
        KEPT.with(|x| *x.borrow_mut() = Some(k));
    }
}
/// the kept cards let go a while after the picker closed: opened again soon after it's instant,
/// and it doesn't hold their pictures for the rest of the session (#23). The large ones (a MB and
/// more each, some 40 MB) after 10 seconds, the small ones after 45: read again from their copies
/// on disk, a few ms each. Asked once a second (services_tick)
pub fn kept_idle() {
    let age = KEPT.with(|k| k.borrow().as_ref().map_or(0, |k| k.at.elapsed().as_secs()));
    let old = age >= 45;
    if age >= 10 && !old {
        let had = KEPT.with(|k| k.borrow_mut().as_mut().is_some_and(|k| { let n = k.thumbs.len(); k.thumbs.retain(|i, _| *i < BIG_KEY); if k.thumbs.len() < n { k.thumbs.shrink_to_fit(); } k.thumbs.len() < n }));
        #[cfg(target_env = "gnu")]
        if had { unsafe { libc::malloc_trim(0); } }
        #[cfg(not(target_env = "gnu"))]
        let _ = had;
    }
    // (the scratch pictures go as soon as it's closed: they're made again in its first frame)
    let scratch = CHROME.with(|c| c.borrow().is_some()) || UNDER.with(|c| c.borrow().is_some()) || BODY.with(|b| b.borrow().is_some()) || LAYER.with(|l| l.borrow().is_some()) || RAIL.with(|r| r.borrow().is_some());
    if scratch {
        CHROME.with(|c| *c.borrow_mut() = None); PANES.with(|c| c.borrow_mut().clear()); UNDER.with(|c| *c.borrow_mut() = None); BODY_OF.with(|c| *c.borrow_mut() = None); BODY.with(|b| *b.borrow_mut() = None); LAYER.with(|l| *l.borrow_mut() = None); RAIL.with(|r| *r.borrow_mut() = None);
        OVER.with(|o| { o.take(); });
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
    if old {
        KEPT.with(|k| *k.borrow_mut() = None);
        // (Wallpaper Engine's previews with them (#41): fetched again from their files on disk)
        // (the list too, so opening it again loads it, previews and all, from the search kept on disk)
        crate::wengine::forget();
        crate::wallinfo::forget();
        // (and Wallhaven's: 360 KB a thumbnail, 24 a page, every page scrolled through stayed for
        // the rest of the session)
        wh_forget();
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

/// a video or a GIF (the Live tab)
pub fn moving(p: &Path) -> bool { crate::wall::is_scene(&p.to_string_lossy()) || p.extension().is_some_and(|e| VIDEO_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str())) }
/// the files that play (videos and GIFs): their cards show a still made from them, and play when hovered
pub const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v", "avi", "gif"];

/// the still a video or GIF shows: made by `make_stills`
pub fn still_of(p: &Path) -> PathBuf { PathBuf::from(format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", std::env::var("HOME").unwrap_or_default(), md5::compute(p.to_string_lossy().as_bytes()))) }

/// a card's picture wanted, and made (wallthumb.rs): its place in the list (a large one: + BIG_KEY)
pub type ThumbRequest = (usize, PathBuf);
pub type ThumbResult = (usize, PathBuf, Option<Pixmap>);

/// what reads the cards' pictures, several at once
pub fn worker(tx: Sender<ThumbResult>) -> crate::wallthumb::Pool { crate::wallthumb::Pool::new(tx, |i| if i >= BIG_KEY { big_now() } else { SMALL }) }

/// the screen the picker is picking for (Settings → Wallpaper → a screen's Pick); none: every screen
pub static AIM: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// one screen's own wallpaper ("" : the shared one again), as the shell's Wall.setFor
pub fn set_for(screen: &str, path: &str) -> bool {
    ask();
    let mut all = crate::settings::get("wallpaper.screens");
    if !all.is_object() { all = serde_json::json!({}); }
    let key = screen.replace('.', "_");
    if let Some(m) = all.as_object_mut() { if path.is_empty() { m.remove(&key); } else { m.insert(key, serde_json::Value::String(path.to_string())); } }
    save_pick(&[("wallpaper.screens", all)])
}

/// each wallpaper asked for (a pick, a download started): a download that ends after another was
/// asked for doesn't put itself over it (#364)
static ASKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn ask() -> u64 { ASKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 }

/// a wallpaper asked for that comes later (a download, a copy): which screen it was for, and that
/// it's still the last one asked for when it's there
pub struct Later { n: u64, aim: String, profile: serde_json::Value }
impl Later {
    /// for the screen picked in "Set on" now
    pub fn new() -> Later { Later::on(take_aim()) }
    pub fn on(aim: String) -> Later { Later { n: ask(), aim, profile: crate::settings::get("profile.current") } }
    /// put on, unless another was picked since (or another profile is on)
    pub fn put(&self, p: &Path) -> bool {
        ASKS.load(std::sync::atomic::Ordering::SeqCst) == self.n && crate::settings::raw()["profile"]["current"] == self.profile && set_to(p, &self.aim)
    }
}

/// the screen being picked for: as long as the picker's open it stays the one picked in "Set on";
/// with it closed (a download that ended since) it's taken, it lasts one choice
fn take_aim() -> String {
    let open = OPEN.load(std::sync::atomic::Ordering::SeqCst);
    AIM.lock().map(|mut a| if open { a.clone() } else { std::mem::take(&mut *a) }).unwrap_or_default()
}
/// the picker closed: the next time it opens it's for every screen again (one still on its way
/// from the Workshop keeps its own)
pub fn aim_done() { if let Ok(mut a) = AIM.lock() { a.clear(); } }

/// the screen being picked for let go when it's no longer there (a monitor unplugged since: the
/// picker showed All and still put the choice on the missing one (#365))
pub fn aim_check(screens: &[String]) {
    if let Ok(mut a) = AIM.lock() { if !a.is_empty() && !screens.iter().any(|s| *s == *a) { a.clear(); } }
}

/// set as the wallpaper: wallpaper.path in the settings, everything else as it was
pub fn set(p: &Path) -> bool {
    ask();
    set_to(p, &take_aim())
}

fn save_pick(changes: &[(&str, serde_json::Value)]) -> bool {
    let profile = crate::settings::get("profile.current");
    if !crate::settings::write_all(changes) { return false; }
    if !crate::profiles::community::remember_wallpaper(&profile) {
        crate::wengine::notify("Wallpaper changed", "Couldn’t save it for this theme.");
    }
    true
}

pub fn set_all(p: &Path) -> bool {
    ask();
    set_to(p, "")
}

/// set on `aim` ("" : every screen)
pub fn set_to(p: &Path, aim: &str) -> bool {
    crate::wengine::needs_player(p);
    if !aim.is_empty() { return set_for(aim, &p.to_string_lossy()); }
    // (every screen: each one's own choice cleared, as the shell's Wall.set)
    save_pick(&[("wallpaper.path", p.to_string_lossy().to_string().into()), ("wallpaper.screens", serde_json::json!({}))])
}

// ── the picker as wall/WallpaperPicker.qml drew it ──

/// the gear's side panel: what's pressed in it (sliders: the value comes from where)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tune { Panel, Close, Fps, FpsPick, Quality, Fit, Speed, Sound, Volume, Reset }
impl Tune { pub fn slider(self) -> bool { matches!(self, Tune::Fps | Tune::Speed | Tune::Volume) } }

/// what's under the pointer
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    /// Pictures, Live, Favourites
    Tab(usize),
    Wallhaven,
    /// which screen picks set (0: all)
    Aim(usize),
    /// Classic, Gallery or Grid
    View(View),
    /// the filters, a colour, the search and its cross, the ring (the folder read again)
    Filter(Filter), Hue(usize), Search, SearchOff, Refresh,
    /// the one you're on tried on the desktop as you go (on or off)
    Desk,
    /// the cards' room and the strip's (held to drag them), one in the strip
    Stage, FilmBar, Film(usize),
    /// the rail: put on, put on another screen (0: all of them), its star, the change's look, the
    /// playlist on or off and its settings
    Apply, ApplyOn(usize), RailStar, Trans, Playlist, PlaylistSet,
    /// dark (true) or light
    Mode(bool),
    Close,
    /// a wallpaper (its place in the whole list)
    Card(usize),
    /// a wallpaper's star
    Star(usize),
    /// a card beside the middle one: steps there
    Step(i64),
    LiveAdd, LiveOpen, LiveSound, LivePause,
    /// the Live tab's gear: the side panel tuning the live wallpaper on now; something in it
    LiveTune, Tune(Tune, i32),
    /// Wallpaper Engine's Workshop (its video wallpapers), or its store page when it isn't installed
    LiveWe,
    /// Wallhaven: the search field, an order, the kinds, sharp on my screen, a result's download, try again
    WhField, WhSort(usize), WhCats(usize), WhFit, WhGet(usize), WhRetry,
    /// the Steam Workshop (Wallpaper Engine's videos): the view, an order, the filters shown,
    /// a time range, an age rating, a resolution, a genre, another tag, filters cleared, a
    /// result, try again, Wallpaper Engine's store page
    Workshop, WsSort(usize), WsFilters, WsDays(usize), WsAge(usize), WsRes(usize), WsGenre(usize), WsMisc(usize), WsReset, WsGet(usize), WsRetry, WsInstall,
    /// the "you need Wallpaper Engine" notice: browse anyway, and don't show it again
    WsWarnOk,
    /// Settings → Wallpaper → Wallpaper Engine (how they play)
    WsSettings,
    /// the panel itself (a click there stays there)
    Panel,
    /// a wallpaper's right-click menu: what's in it, and anywhere else (it closes)
    MenuDo(MenuDo), MenuOff,
}

/// what a wallpaper's right-click menu does
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuDo {
    /// on every screen; on one of them (its place in the screens)
    Set, SetOn(usize),
    Fav, Folder, CopyPath,
    /// to the trash (yours), or its Workshop page in Steam (Wallpaper Engine's: Steam's to remove)
    Trash, Steam,
}

/// a wallpaper's right-click menu: for which (its place in the list), where it was opened
/// (logical, in the panel), unfolding (`k` 0 → 1) or folding away
pub struct CardMenu { pub card: usize, x: f32, y: f32, k: crate::draw::Tween, open: bool }

/// the file shown in the file manager, picked (FileManager1, as Dolphin, Nautilus and Thunar
/// answer), else its folder opened
pub fn show_in_folder(p: &Path) {
    let uri = format!("file://{}", p.to_string_lossy().bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>());
    let shown = zbus::blocking::Connection::session().ok().is_some_and(|c| c.call_method(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", Some("org.freedesktop.FileManager1"), "ShowItems", &(vec![uri], "")).is_ok());
    if !shown { if let Some(d) = p.parent() { if let Ok(mut c) = std::process::Command::new("xdg-open").arg(d).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { let _ = c.wait(); } } }
}

/// a Wallpaper Engine video's Workshop number (it's in Steam's folder, `…/431960/<id>/…`)
pub fn workshop_id(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let rest = s.split("/workshop/content/431960/").nth(1)?;
    let id = rest.split('/').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

pub struct State {
    pub list: Vec<PathBuf>,
    /// 0 pictures, 1 live, 2 favourites
    pub tab: usize,
    /// the views, the filters and all that moves in them (wallgal.rs)
    pub gal: Gal,
    /// the one each tab was left on (its place in the list), and the wallpaper that's on now
    left: [Option<usize>; 4],
    pub now_on: Option<String>,
    /// how far the pointer goes for one card
    pitch: f32,
    /// a touchpad's scroll over the cards, gathered till it makes a step (#374)
    pub flow_wheel: f64,
    /// each tab's grid: where it's scrolled to and going, the one picked with the keys
    pub scroll: [f32; 4],
    pub scroll_to: [f32; 4],
    /// on its way there by the clock (each picture went a third of what was left: slower the fewer
    /// of them there were); `jump`: a touchpad's move, there at once
    glide: [crate::draw::Glide; 4], wh_glide: crate::draw::Glide, pub jump: bool,
    /// the grid's rows are surfaces of their own now, and where they are (wallrows.rs)
    pub apart: Option<Apart>,
    /// how wide a place in the grid is
    cell_w: f32,
    /// cards just out of view still to be made (one a picture)
    warm: bool,
    /// counts the pictures of a hovered card's video
    pub preview_n: u64,
    pub sel: [usize; 4],
    pub keyed: bool,
    pub hover: Option<Hit>,
    pub favs: Vec<String>,
    pub thumbs: std::collections::HashMap<usize, Option<Pixmap>>,
    /// the ones whose wallpaper has a newer picture: asked for again, shown until that's here
    old: std::collections::HashSet<usize>,
    /// the grids' cards as drawn, at their size (rounded, ringed when in use or picked): by place in the list
    tiles: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    /// a live card's dark fall, name and LIVE/GIF badge, drawn once at its size (made each frame,
    /// with a mask the whole body's size, they were most of a frame)
    overlays: std::collections::HashMap<usize, (u32, Pixmap)>,
    pub tab_k: crate::draw::Tween,
    pub tab_from: usize,
    /// Wallhaven: shown in place of the tabs, its search, what's being typed, where it's scrolled,
    /// the next page wanted
    pub online: bool,
    pub wh: WhSearch,
    pub wh_typing: Option<String>,
    /// the online view is the Steam Workshop (not Wallhaven); its search; its filters shown
    pub ws: bool,
    pub ws_q: crate::wengine::Search,
    pub ws_filters: bool,
    /// each key typed in the search box (a search follows when no other comes for a moment)
    pub type_gen: u64,
    /// the "you need Wallpaper Engine" notice over the Workshop view
    pub ws_warn: bool,
    pub wh_scroll: f32, pub wh_scroll_to: f32,
    pub wh_more: bool,
    /// when each result first showed (it rises in), their cards as drawn, still animating
    pub wh_seen: std::collections::HashMap<String, std::time::Instant>,
    pub wh_tiles: std::collections::HashMap<String, Tile>,
    pub wh_anim: bool,
    /// a waiting card and its sweep, drawn once
    pub skel: Option<(u32, u32, Pixmap, Pixmap)>,
    /// when the picker opened (the spinner and the shimmer turn by it)
    pub born: std::time::Instant,
    /// a live card hovered: its video playing in it (the player, for which card) and its latest picture
    /// the gear's side panel open; a slider held (which, and its track: x, width); its value meanwhile
    /// the side menu: 0 none, 1 the live wallpapers' (the gear in Live), 2 the Workshop's (what
    /// resolution shows); `side_k` 0 → 1 as it slides in, back to 0 as it goes (`side` kept then)
    pub side: u8,
    pub side_k: crate::draw::Tween,
    pub tune_drag: Option<(Tune, f32, f32)>,
    pub tune_val: Option<(Tune, f64)>,
    pub preview_play: Option<(usize, crate::wall::Live)>,
    pub preview: Option<(usize, Pixmap)>,
    /// a wallpaper's right-click menu, open or folding away
    pub menu: Option<CardMenu>,
}

impl State {
    pub fn new(list: Vec<PathBuf>, current: Option<&str>, favs: Vec<String>, tab: usize, view: View, desk: bool) -> State {
        let mut st = State { list, tab, gal: Gal::new(view, desk), left: [None; 4], now_on: current.map(String::from), pitch: 400.0, flow_wheel: 0.0, scroll: [0.0; 4], scroll_to: [0.0; 4], sel: [0; 4], keyed: false, hover: None, favs, thumbs: Default::default(), old: Default::default(), tiles: Default::default(), overlays: Default::default(), tab_k: crate::draw::Tween::at(1.0), tab_from: tab,
            glide: Default::default(), wh_glide: Default::default(), jump: false, apart: None, cell_w: 0.0, warm: false, preview_n: 0,
            online: false, wh: WhSearch { query: String::new(), sort: "toplist".into(), cats: "100".into(), fit: true, screen: String::new() }, wh_typing: None, ws: false, ws_q: crate::wengine::Search { query: String::new(), sort: "trend".into(), days: 7, age: "Everyone".into(), res: String::new(), genres: Vec::new(), misc: Vec::new(), screen: String::new() }, ws_filters: false, type_gen: 0, ws_warn: false, wh_scroll: 0.0, wh_scroll_to: 0.0, wh_more: false,
            wh_seen: Default::default(), wh_tiles: Default::default(), wh_anim: false, skel: None, born: std::time::Instant::now(), preview_play: None, preview: None, side: 0, side_k: crate::draw::Tween::at(0.0), tune_drag: None, tune_val: None, menu: None };
        // (each tab on the wallpaper that's on, where it's in it)
        if let Some(i) = current.and_then(|c| st.list.iter().position(|p| p.to_string_lossy() == c)) { st.left = [Some(i); 4]; }
        // (the grids where they were left: not back at the top each time it opens; kept in range as
        // they're drawn)
        if let Ok(k) = LOCAL_SCROLL.lock() { st.scroll = *k; st.scroll_to = *k; }
        // (the cards made last time it was open, when the wallpapers are the same: it opens
        // with them all there, nothing made again or popping in)
        if let Some(k) = KEPT.with(|k| k.borrow_mut().take()).filter(|k| k.list == st.list) {
            (st.thumbs, st.tiles, st.overlays) = (k.thumbs, k.tiles, k.overlays);
            // (the large ones only if they're still the size they're shown at)
            let big = big_now();
            st.thumbs.retain(|k, x| *k < BIG_KEY || x.as_ref().is_none_or(|x| (x.width(), x.height()) == big));
            // (the ones that couldn't be read tried again: kept failed, a picture fixed since stayed
            // blank till the list itself changed (#122))
            let failed: Vec<usize> = st.thumbs.iter().filter(|(_, x)| x.is_none()).map(|(k, _)| *k).collect();
            for k in failed { st.thumbs.remove(&k); st.tiles.remove(&(k & !BIG_KEY)); }
        }
        st.sync();
        st
    }
    pub fn set_tab(&mut self, t: usize, speed: f32) {
        if t == self.tab { return; }
        self.tab_from = self.tab;
        self.left[self.tab] = self.focus();
        self.tab = t;
        // (a filter that says nothing in the other tab is let go: Video, and Favourites in Favourites)
        if matches!(self.gal.filter, Filter::Video | Filter::Engine) || (t == 2 && self.gal.filter == Filter::Favs) { self.gal.filter = Filter::All; }
        self.gal.switch = None;
        self.sync();
        // (its cards fly to their places, or leave: nothing slides)
        if self.gal.switch.is_some() { return; }
        self.tab_k = crate::draw::Tween::at(0.0);
        self.tab_k.go(1.0, if speed > 0.0 { 0.322 / speed } else { 0.0 }, crate::draw::OUT_CUBIC);
    }
    /// the wallpaper Enter would set
    pub fn chosen(&self) -> Option<usize> { self.focus() }
    /// still moving (frames wanted)
    /// the side menu `which` is open (or opening)
    pub fn side_on(&self, which: u8) -> bool { self.side == which && self.side_k.goal() > 0.5 }
    /// the side menu `which` opened, or closed if it's the one open
    pub fn side_toggle(&mut self, which: u8) {
        if self.side_on(which) { self.side_close(); return; }
        let from = if self.side == which { self.side_k.now() } else { 0.0 };
        self.side = which;
        self.side_k = crate::draw::Tween::at(from);
        self.side_k.go(1.0, crate::draw::ms(320.0), crate::draw::ENTER);
    }
    pub fn side_close(&mut self) {
        if self.side_k.goal() < 0.5 { return; }
        let from = self.side_k.now();
        self.side_k = crate::draw::Tween::at(from);
        self.side_k.go(0.0, crate::draw::ms(200.0), crate::draw::EXIT);
    }
    /// the right-click menu opened for `card` at `x`, `y` (logical, in the panel)
    pub fn open_menu(&mut self, card: usize, x: f32, y: f32) {
        let mut k = crate::draw::Tween::at(0.0);
        k.go(1.0, crate::draw::ms(220.0), crate::draw::ENTER);
        self.menu = Some(CardMenu { card, x, y, k, open: true });
    }
    pub fn menu_open(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.open) }
    pub fn close_menu(&mut self) {
        let Some(m) = &mut self.menu else { return };
        if !m.open { return; }
        m.open = false;
        let from = m.k.now();
        m.k = crate::draw::Tween::at(from);
        m.k.go(0.0, crate::draw::ms(140.0), crate::draw::EXIT);
    }
    /// the wallpapers listed again (one trashed, one added): every card made again, as the cards
    /// are kept by their place in the list
    /// stills made since it last looked: the cards of theirs that are there asked for again
    pub fn stills_in(&mut self) {
        let new: Vec<PathBuf> = REMADE.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
        self.thumbs.retain(|_, v| v.is_some());
        for i in self.list.iter().enumerate().filter(|(_, p)| new.contains(p)).map(|(i, _)| i) {
            for k in [i, i | BIG_KEY] { if self.thumbs.contains_key(&k) { self.old.insert(k); } }
        }
    }
    /// a card's picture is here
    pub fn thumb_in(&mut self, k: usize, pic: Option<Pixmap>) {
        if self.old.remove(&k) { let i = k & !BIG_KEY; self.tiles.remove(&i); self.gal.film_gone(i); }
        self.thumbs.insert(k, pic);
    }
    pub fn relist(&mut self, list: Vec<PathBuf>) {
        if list == self.list { return; }
        // (the ones you were on found again in the new list)
        let at = |k: Option<usize>| k.and_then(|k| self.list.get(k)).and_then(|p| list.iter().position(|q| q == p));
        // (the one you were on gone: the next one that's still there, else the one before. It went
        // back to the wallpaper in use, however far off)
        let (shown, i) = (self.gal.shown.clone(), self.sel[self.tab]);
        let here: std::collections::HashSet<&PathBuf> = list.iter().collect();
        self.left[self.tab] = shown.iter().skip(i).chain(shown.iter().take(i).rev()).copied().find(|k| self.list.get(*k).is_some_and(|p| here.contains(p)));
        self.left = self.left.map(at);
        // (a video playing in its card: the cards' numbers changed, and it played on in another's)
        (self.preview_play, self.preview, self.gal.play_asked) = (None, None, None);
        self.list = list;
        self.thumbs.clear(); self.old.clear(); self.tiles.clear(); self.overlays.clear();
        self.gal.relisted();
        self.sync();
        self.menu = None;
    }
    /// only the grid is shown, whole and in its place (not sliding in, not flying to another view)
    pub fn rows_alone(&self) -> bool { !self.online && !self.staged() && self.gal.switch.is_none() && self.tab_k.now() >= 0.999 }
    pub fn moving(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.k.moving()) || self.gal.moving || self.side_k.moving() || self.tab_k.moving() || self.warm && self.apart.is_some() || (0..4).any(|t| self.glide[t].moving() || (self.scroll[t] - self.scroll_to[t]).abs() > 0.5) || self.wh_glide.moving() || (self.wh_scroll - self.wh_scroll_to).abs() > 0.5 || (self.online && self.wh_anim) }
}

/// a grid's place now (`at`) on its way to `to`: a notch glides, a touchpad's move and a grid put
/// somewhere (another tab, one opened where it was left) are there at once
fn glided(g: &mut crate::draw::Glide, at: f32, to: f32, jump: bool) -> f32 {
    if g.to != to {
        if (g.now() - at).abs() > 0.5 { g.go(at, false); }
        g.go(to, !jump && at != to && crate::draw::animations_on());
    }
    g.now()
}

/// the grid's rows, to be put on surfaces of their own: the ones in view (whole, wherever they
/// begin), where they start and how large they are, and the rows of the screen they show in (px)
#[derive(Default, Clone)]
pub struct Apart { pub rows: Vec<RowOut>, pub x: i32, pub w: i32, pub h: i32, pub room: (i32, i32) }
/// one of them: which, where its top is on the screen, its cards
#[derive(Clone)]
pub struct RowOut { pub n: usize, pub y: i32, pub cells: Vec<Cell> }
/// a card on it: its place in the grid and in the list, where it is on the row, and all it's drawn from in a number
#[derive(Clone, Debug, PartialEq)]
pub struct Cell { pub n: usize, pub idx: usize, pub x: i32, pub w: i32, pub key: u64 }

fn fade(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = if crate::draw::look().square { 0.0 } else { r.min(w / 2.0).min(h / 2.0).max(0.0) };
    if r < 0.01 { return tiny_skia::Rect::from_xywh(x, y, w, h).map(tiny_skia::PathBuilder::from_rect); }
    rounded(x, y, w, h, r)
}
fn fill(pm: &mut PixmapMut, path: &tiny_skia::Path, c: Color) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}
fn stroke(pm: &mut PixmapMut, path: &tiny_skia::Path, c: Color, w: f32) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    pm.stroke_path(path, &paint, &tiny_skia::Stroke { width: w, ..Default::default() }, Transform::identity(), None);
}

struct Tones { frame: Color, container: Color, high: Color, highest: Color, selected: Color, text: Color, sub: Color, faint: Color, accent: Color, on_accent: Color, ow: f32, oc: Color }
fn tones(p: &Painter) -> Tones {
    let c = &p.colors;
    let text = c.text;
    let accent = c.accent;
    let (ow, oc) = crate::draw::outline(text, accent);
    Tones { frame: c.frame(), container: c.m("surface_container", (20, 20, 20), 1.0), high: c.m("surface_container_high", (26, 26, 26), 1.0), highest: c.m("surface_container_highest", (42, 42, 42), 1.0),
        selected: c.m("secondary_container", (79, 79, 79), 1.0), text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), faint: fade(text, 0.45), accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), ow, oc }
}

/// a switch (ui/Toggle.qml)
fn toggle(pm: &mut PixmapMut, t: &Tones, x: f32, mid: f32, on: bool, s: f32) {
    if let Some(path) = round_rect(x * s, (mid - 16.0) * s, 52.0 * s, 32.0 * s, 16.0 * s) { fill(pm, &path, if on { t.accent } else { t.highest }); if !on { stroke(pm, &path, t.sub, 2.0 * s); } }
    let (d, kx) = if on { (24.0, x + 52.0 - 4.0 - 24.0) } else { (16.0, x + 8.0) };
    if let Some(path) = round_rect(kx * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s) { fill(pm, &path, if on { t.on_accent } else { t.sub }); }
}

/// the round mark of the one in use (ui/Bubble.qml with a tick)
fn bubble(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, cx: f32, cy: f32, d: f32, s: f32) {
    if let Some(path) = round_rect((cx - d / 2.0) * s, (cy - d / 2.0) * s, d * s, d * s, d / 2.0 * s) { fill(pm, &path, t.accent); }
    crate::cc::glyph_f(p, pm, "check", cx, cy, d * 0.62, t.on_accent, s, false);
}

/// the star in a card's corner: there when it's a favourite or the pointer's on the card
#[allow(clippy::too_many_arguments)]
fn star(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, fav: bool, hot: bool, s: f32) {
    if !fav && !hot { return; }
    if let Some(path) = round_rect(x * s, y * s, 30.0 * s, 30.0 * s, 15.0 * s) { fill(pm, &path, if hot && !fav { fade(t.frame, 0.8) } else { fade(t.frame, 0.8) }); }
    crate::cc::glyph_f(p, pm, "star", x + 15.0, y + 15.0, 18.0, if fav { t.accent } else { t.text }, s, fav);
}

/// a picture in a rounded card, ringed in the accent when it's the one in use
#[allow(clippy::too_many_arguments)]
fn card(pm: &mut PixmapMut, t: &Tones, pic: Option<&Pixmap>, x: f32, y: f32, w: f32, h: f32, r: f32, current: bool) {
    if let Some(shape) = card_shape(x, y, w, h, r) { card_on(pm, t, pic, &shape, x, y, w, h, current); }
}
/// a card's outline, and its ring's
type Shape = (tiny_skia::Path, Option<tiny_skia::Path>);
fn card_shape(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Shape> { Some((round_rect(x, y, w, h, r)?, round_rect(x + 1.5 * (h / h), y + 1.5, w - 3.0, h - 3.0, (r - 1.5).max(0.0)))) }
/// (its shape worked out before: that asks for the style, which another thread would read anew)
#[allow(clippy::too_many_arguments)]
fn card_on(pm: &mut PixmapMut, t: &Tones, pic: Option<&Pixmap>, (path, inner): &Shape, x: f32, y: f32, w: f32, h: f32, current: bool) {
    fill(pm, path, t.container);
    if let Some(pic) = pic {
        let k = (w / pic.width() as f32).max(h / pic.height() as f32);
        let (dx, dy) = (x + (w - pic.width() as f32 * k) / 2.0, y + (h - pic.height() as f32 * k) / 2.0);
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::from_row(k, 0.0, 0.0, k, dx, dy));
        pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    if current { if let Some(inner) = inner { stroke(pm, inner, t.accent, 3.0); } }
    else if t.ow > 0.0 { stroke(pm, path, t.oc, t.ow); }
}

/// a picture laid over the canvas at whole pixels (`op` strong), cut to the canvas and to the
/// columns `clip`: opaque pixels copied, the rest blended (tiny-skia's draw took ~5 ns a pixel)
/// a Wallhaven or Workshop card made once (its picture, title and the rest that don't change),
/// with each row's fully opaque middle: drawn straight, only its rounded ends blended
pub struct Tile { pic: Pixmap, spans: Vec<(u32, u32)>, wait: bool }

impl Tile {
    fn new(pic: Pixmap) -> Tile { Tile::waiting(pic, false) }
    /// `wait`: its text has letters whose font was still being read: made again once it's there
    fn waiting(pic: Pixmap, wait: bool) -> Tile {
        let w = pic.width() as usize;
        let spans = pic.data().chunks_exact(w * 4).map(|row| {
            let a = |i: usize| row[i * 4 + 3];
            let mut l = 0; while l < w && a(l) != 255 { l += 1; }
            let mut r = w; while r > l && a(r - 1) != 255 { r -= 1; }
            // (only when everything between is solid too)
            if (l..r).all(|i| a(i) == 255) { (l as u32, r as u32) } else { (0, 0) }
        }).collect();
        Tile { pic, spans, wait }
    }
}

/// a card drawn at `x`, `y` (physical px), `op` strong: its solid middles copied as they are
fn blit_tile(pm: &mut PixmapMut, t: &Tile, x: i32, y: i32, op: f32) {
    if op < 0.999 { blit(pm, &t.pic, x, y, op, (0, i32::MAX)); return; }
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let (sw, sh) = (t.pic.width() as i32, t.pic.height() as i32);
    let src = t.pic.data();
    let dst = pm.data_mut();
    let blend = |sp: &[u8], dp: &mut [u8]| {
        let a = sp[3] as u32;
        if a == 0 { return; }
        if a == 255 { dp.copy_from_slice(sp); return; }
        let inv = 255 - a;
        for c in 0..3 { dp[c] = (sp[c] as u32 + (dp[c] as u32 * inv + 127) / 255).min(255) as u8; }
        dp[3] = (a + (dp[3] as u32 * inv + 127) / 255).min(255) as u8;
    };
    for row in 0..sh {
        let dy = y + row;
        if dy < 0 || dy >= dh { continue; }
        let (l, r) = t.spans[row as usize];
        let one = |col: i32, dst: &mut [u8]| {
            let dx = x + col;
            if dx < 0 || dx >= dw { return; }
            let (s0, d0) = (((row * sw + col) * 4) as usize, ((dy * dw + dx) * 4) as usize);
            blend(&src[s0..s0 + 4], &mut dst[d0..d0 + 4]);
        };
        if r <= l { for col in 0..sw { one(col, dst); } continue; }
        for col in 0..l as i32 { one(col, dst); }
        // (the solid run at once, clipped to the canvas)
        let (c0, c1) = ((x + l as i32).max(0), (x + r as i32).min(dw));
        if c1 > c0 {
            let s0 = ((row * sw + (c0 - x)) * 4) as usize;
            let d0 = ((dy * dw + c0) * 4) as usize;
            let n = ((c1 - c0) * 4) as usize;
            dst[d0..d0 + n].copy_from_slice(&src[s0..s0 + n]);
        }
        for col in r as i32..sw { one(col, dst); }
    }
}

fn blit(pm: &mut PixmapMut, pic: &Pixmap, x: i32, y: i32, op: f32, clip: (i32, i32)) {
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let (sw, sh) = (pic.width() as i32, pic.height() as i32);
    let (c0, c1) = (clip.0.max(0).max(x), clip.1.min(dw).min(x + sw));
    if c1 <= c0 { return; }
    let opk = (op.clamp(0.0, 1.0) * 256.0) as u32;
    let src = pic.data();
    let dst = pm.data_mut();
    for row in 0..sh {
        let dy = y + row;
        if dy < 0 || dy >= dh { continue; }
        let s0 = ((row * sw + (c0 - x)) * 4) as usize;
        let d0 = ((dy * dw + c0) * 4) as usize;
        let n = ((c1 - c0) * 4) as usize;
        let (sr, dr) = (&src[s0..s0 + n], &mut dst[d0..d0 + n]);
        for (sr, dr) in sr.chunks(64).zip(dr.chunks_mut(64)) {
        // (sixteen at a time where they're all clear, or all solid: most of a card is one or the other)
        if opk >= 256 {
            let (mut all, mut any) = (255u8, 0u8);
            for q in sr.chunks_exact(4) { all &= q[3]; any |= q[3]; }
            if any == 0 { continue; }
            if all == 255 { dr.copy_from_slice(sr); continue; }
        }
        for (sp, dp) in sr.chunks_exact(4).zip(dr.chunks_exact_mut(4)) {
            let a = if opk >= 256 { sp[3] as u32 } else { sp[3] as u32 * opk >> 8 };
            if a == 0 { continue; }
            if a == 255 { dp.copy_from_slice(sp); continue; }
            let inv = 255 - a;
            for c in 0..3 { let v = if opk >= 256 { sp[c] as u32 } else { sp[c] as u32 * opk >> 8 }; dp[c] = (v + (dp[c] as u32 * inv + 127) / 255).min(255) as u8; }
            dp[3] = (a + (dp[3] as u32 * inv + 127) / 255).min(255) as u8;
        }
        }
    }
}

pub struct Ctx<'a> {
    pub current: Option<&'a str>,
    pub screens: &'a [String],
    pub aim: usize,
    /// the screen the picker is on (its place in them)
    pub here: usize,
    pub dark: bool,
    pub live_sound: bool,
    pub live_pause: bool,
    pub dir: String,
}

/// a piece of the picker's own ground: what a menu's is made of, in this style
fn pane(pm: &mut PixmapMut, t: &Tones, [x, y, w, h]: [f32; 4], s: f32) {
    let r = PANE_R.min(h / 2.0);
    let (x, y, w, h) = ((x * s).round(), (y * s).round(), (w * s).round(), (h * s).round());
    if w < 8.0 || h < 8.0 { return; }
    // (a line's width in, as the menus' own finish is)
    let e = s.round().max(1.0);
    crate::finish::glass_pane(pm, x + e, y + e, w - 2.0 * e, h - 2.0 * e, (r - 1.0) * s);
    if t.ow > 0.0 { Painter::outlined_plain(pm, x, y, w, h, r * s, t.frame, t.ow * s, t.oc); } else { Painter::pill_plain(pm, x, y, w, h, r * s, t.frame); }
    crate::finish::panel(pm, x + e, y + e, w - 2.0 * e, h - 2.0 * e, (r - 1.0) * s, s, t.accent);
}
/// a part of it made clear again (x, y, w, h, px)
fn clear(pm: &mut PixmapMut, [x, y, w, h]: [f32; 4]) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = ((x.floor() as i32).clamp(0, pw), (y.floor() as i32).clamp(0, ph), ((x + w).ceil() as i32).clamp(0, pw), ((y + h).ceil() as i32).clamp(0, ph));
    for y in y0..y1 { let i = (y * pw) as usize * 4; pm.data_mut()[i + x0 as usize * 4..i + x1.max(x0) as usize * 4].fill(0); }
}
fn panes_now() -> Option<std::rc::Rc<gal::Sparse>> { PANES.with(|c| c.borrow().last().map(|c| c.pic.clone())) }
/// a pane's corners (logical)
pub const PANE_R: f32 = 20.0;

/// the picker, drawn; its parts to click (logical) and the thumbnails it wants (keys for the worker)
/// what in the header and the filters is under the pointer
fn chrome_hover(st: &State) -> Option<Hit> {
    st.hover.filter(|h| matches!(h, Hit::Tab(_) | Hit::Wallhaven | Hit::Workshop | Hit::View(_) | Hit::Mode(_) | Hit::Close | Hit::Filter(_) | Hit::Hue(_) | Hit::Search | Hit::SearchOff | Hit::Refresh | Hit::Desk | Hit::LiveAdd | Hit::LiveOpen | Hit::LiveWe | Hit::LiveTune) || (st.online && matches!(h, Hit::Aim(_))))
}
/// all that the header, the filters and the views are drawn from
fn chrome_key(st: &State, cx: &Ctx, look: &str, n: usize, hov: Option<Hit>, reading: &Option<(usize, usize)>) -> String {
    format!("{look} {} {} {} {:?} {:?} {:?} {:?} {} {} {hov:?} {:?} {} {} {:?} {n} {} {} {reading:?}", st.online, st.ws, st.tab, st.gal.view, st.gal.filter, st.gal.hue, st.gal.search, st.gal.typing, st.gal.desk, st.gal.press, cx.dark, cx.aim, cx.screens, st.list.len(), st.side_on(1))
}
fn look_key(p: &Painter, t: &Tones, w: u32, h: u32, s: f32) -> String {
    format!("{} {w}x{h} {s} {} {:?} {:?} {:?}", crate::finish::glass_stamp(), p.colors.text_hex, t.accent.to_color_u8(), t.frame.to_color_u8(), (crate::draw::corner_now(24.0 * s, w as f32, h as f32), t.ow))
}

/// The grid only scrolled, or something on its cards changed, since the menu's own picture was
/// drawn (its rows apart, wallrows.rs): where they are now and what can be pressed, that picture
/// left as it is. None: it has to be drawn
pub fn paint_moved(p: &mut Painter, w: u32, h: u32, s: f32, st: &mut State, cx: &Ctx) -> Option<(Vec<(f32, f32, f32, f32, Hit)>, Vec<usize>)> {
    st.apart.as_ref()?;
    if st.online || st.staged() || st.menu.is_some() || st.side != 0 || gal::noted(st) || st.gal.turning() || st.gal.typing { return None; }
    let t = tones(p);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    st.now_on = cx.current.map(String::from);
    let n = st.sync().len();
    if st.gal.switch.is_some() || st.gal.shown.is_empty() { return None; }
    let look = look_key(p, &t, w, h, s);
    let key = chrome_key(st, cx, &look, n, chrome_hover(st), &crate::wallinfo::progress());
    let rail = format!("{look} {}", gal::rail_key(st, cx));
    if st.gal.main_is.as_ref() != Some(&(key, rail)) { return None; }
    let mut hits = CHROME.with(|c| c.borrow().as_ref().map(|c| c.2.clone()))?;
    let over = RAIL.with(|r| r.borrow().as_ref().map(|r| r.2.clone()))?;
    gal::begin(st);
    let edge = crate::draw::pad_in(24.0, wl, hl, 12.0);
    let bar = if hl < 560.0 { None } else { gal::packed(p, st, wl, edge, s) };
    let one = bar.is_some() || gal::one_row(p, st, wl, edge, s);
    let l = gal::lay(wl, hl, edge, one, bar, cx.screens.len());
    let mut none = Pixmap::new(1, 1)?;
    let (mut bhits, mut want) = (Vec::new(), Vec::new());
    grid_view(p, &mut none.as_mut(), &t, st, cx, (l.x, l.y), l.w, l.h, s, &mut bhits, &mut want);
    grid_hits(&mut hits, bhits, (l.x, l.y, l.w, l.h));
    hits.extend(over);
    Some((hits, want))
}
/// the grid's parts as parts of the menu: only what's in its room (a card scrolled half away
/// answers for its part in view)
fn grid_hits(hits: &mut Vec<(f32, f32, f32, f32, Hit)>, its: Vec<(f32, f32, f32, f32, Hit)>, (x0, y0, _, bh): (f32, f32, f32, f32)) {
    for (bx, by, bw, h, hit) in its {
        let (ty, tb) = (by.max(0.0), (by + h).min(bh));
        if tb > ty { hits.push((bx + x0, ty + y0, bw, tb - ty, hit)); }
    }
}
/// a row of the grid drawn on its own picture (`w`×`h` px)
pub fn paint_row(p: &mut Painter, st: &mut State, cx: &Ctx, s: f32, row: &RowOut, canvas: &mut [u8], w: i32, h: i32) {
    let _c = crate::prof::Span::new("wp_row");
    let t = tones(p);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w as u32, h as u32) else { return };
    let hh = st.apart.as_ref().map_or(h, |a| a.h) as f32 / s;
    for c in &row.cells { grid_card(p, &mut pm, &t, st, cx, (c.n, c.idx), c.x as f32 / s, 0.0, c.w as f32 / s, hh, s, None); }
}

#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State, cx: &Ctx) -> (Vec<(f32, f32, f32, f32, Hit)>, Vec<usize>) {
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    let mut want: Vec<usize> = Vec::new();
    let t = tones(p);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    st.now_on = cx.current.map(String::from);
    let n = st.sync().len();
    gal::begin(st);
    if st.online { gal::places_clear(st); st.gal.switch = None; }
    let edge = crate::draw::pad_in(24.0, wl, hl, 12.0);
    // (all of it in one bar where it fits; else the filters and the views in a row under the header)
    let bar = if hl < 560.0 { None } else { gal::packed(p, st, wl, edge, s) };
    let one = bar.is_some() || gal::one_row(p, st, wl, edge, s);
    let l = gal::lay(wl, hl, edge, one, bar, cx.screens.len());
    let look = look_key(p, &t, w, h, s);
    let (chrome_kept, mut rail_at);
    let mut under_kept = false;
    // ── the panel, the header, the filters and the views: kept as drawn while nothing in them moves ──
    {
        let _a = crate::prof::Span::new("wp_chrome");
        let hov = chrome_hover(st);
        let reading = if st.online { None } else { crate::wallinfo::progress() };
        // (a ring turning, or being typed in: drawn each time)
        let turning = st.gal.turning() || st.gal.switch.is_some() || (st.gal.typing && crate::typed::moving());
        let key = chrome_key(st, cx, &look, n, hov, &reading);
        let kept = if turning { None } else { CHROME.with(|c| c.borrow().as_ref().filter(|c| c.0 == key && c.1.len() == canvas.len()).map(|c| { if let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) { gal::copy_all(&mut pm, &c.1); } crate::finish::real_kept("wpc", &c.0); c.2.clone() })) };
        chrome_kept = kept.is_some();
        if let Some(k) = kept { hits = k; } else {
            let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return (hits, want) };
            hits.push((0.0, 0.0, wl, hl, Hit::Panel));
            // (the whole screen, clear: only what's written or pressed has a pane under it)
            let at = gal::panes(p, st, &l, wl, s);
            let under = format!("{look} {at:?}");
            let under_key = under.clone();
            let len = pm.data_mut().len();
            let kept = PANES.with(|c| c.borrow().last().filter(|c| c.key == under && c.pic.len() == len).map(|c| c.pic.clone()));
            let layer = match kept { Some(k) => k, None => {
                let (old, room) = PANES.with(|c| { let mut c = c.borrow_mut(); let old = c.pop(); (old, c.pop().and_then(|c| std::rc::Rc::try_unwrap(c.pic).ok())) });
                // (another view or tab: only the panes that aren't in both are drawn or cleared.
                // Drawn anew, the glass was a little different each time, and all of it took 10 ms)
                let from = old.as_ref().filter(|o| st.gal.switch.is_some() && o.look == look && o.pic.len() == len);
                if let Some(o) = from {
                    gal::copy_all(&mut pm, &o.pic);
                    for b in o.at.iter().filter(|b| !at.contains(b)) { clear(&mut pm, [(b[0] - 3.0) * s, (b[1] - 3.0) * s, (b[2] + 6.0) * s, (b[3] + 6.0) * s]); }
                    for b in at.iter().filter(|b| !o.at.contains(b)) { pane(&mut pm, &t, *b, s); }
                } else {
                    crate::draw::rows(pm.data_mut(), w as usize * 4, |_, row| row.fill(0));
                    for b in &at { pane(&mut pm, &t, *b, s); }
                }
                let made = std::rc::Rc::new(gal::Sparse::of(room, pm.data_mut(), w as usize));
                PANES.with(|c| { let mut c = c.borrow_mut(); c.extend(old); c.push(Panes { key: under, look: look.clone(), at, pic: made.clone() }); });
                made
            } };
            // (on its way from one view to another: all but the views' buttons drawn once, then laid
            // as it is. The header, the filters and their words were drawn again for every picture)
            let ukey = (st.gal.switch.is_some() && !st.gal.turning() && !st.gal.typing).then(|| {
                let hov = hov.filter(|h| !matches!(h, Hit::View(_)));
                let press = st.gal.press.filter(|h| !matches!(h, Hit::View(_)));
                format!("{under_key} {:?} {:?} {:?} {hov:?} {press:?} {n} {reading:?} {:?} {}", st.gal.filter, st.gal.hue, st.gal.search, st.tab, st.gal.desk)
            });
            let had = ukey.as_ref().is_some_and(|k| UNDER.with(|u| u.borrow().as_ref().filter(|u| u.key == *k && u.pic.len() == len).map(|u| { gal::copy_all(&mut pm, &u.pic); crate::finish::real_kept("wpu", &u.key); hits = u.hits.clone(); u.rows })).is_some_and(|rows| {
                if let Some((a, k)) = st.gal.switch.as_ref().and_then(|w| w.panes.as_ref().map(|a| (a, w.k()))) { gal::copy_between(&mut pm, a, &layer, k, rows); }
                true
            }));
            under_kept = had;
            if !had {
                let was = st.gal.switch.as_ref().and_then(|w| w.panes.as_ref().map(|a| (a.clone(), w.k()))).filter(|a| !std::rc::Rc::ptr_eq(&a.0, &layer) && a.0.len() == len);
                // (where they differ: the strip's pane, under the cards; nothing's written there)
                let rows = was.as_ref().map_or((0, 0), |a| gal::rows_apart(&a.0, &layer));
                gal::copy_all(&mut pm, &layer);
                let alone = rows.1 <= rows.0 || rows.0 >= (l.y * s) as i32;
                if let Some((a, k)) = was.as_ref().filter(|_| !alone) { gal::copy_between(&mut pm, a, &layer, *k, rows); }
                gal::header(p, &mut pm, &t, st, cx, &l, wl, s, &mut hits);
                if !st.online { gal::filters(p, &mut pm, &t, st, &l, wl, s, &mut hits); }
                UNDER.with(|u| { let mut u = u.borrow_mut(); match ukey {
                    // (a button up there still on its way to its colour: not yet)
                    Some(key) if alone && !gal::chrome_moves(st) => { crate::finish::real_keep("wpu", &key); let pic = gal::Sparse::of(u.take().map(|u| u.pic).or_else(|| CHROME.with(|c| c.borrow_mut().take()).map(|c| c.1)), pm.data_mut(), w as usize); *u = Some(Under { key, pic, hits: hits.clone(), rows }); }
                    Some(_) => {}
                    // (over: its picture's room is the still one's again, below)
                    None => if let Some(u) = u.take() { CHROME.with(|c| { let mut c = c.borrow_mut(); if c.is_none() { *c = Some((String::new(), u.pic, Vec::new())); } }); },
                } });
                if let Some((a, k)) = was {
                    if alone { gal::copy_between(&mut pm, &a, &layer, k, rows); }
                }
            }
            if !st.online { gal::views(p, &mut pm, &t, st, &l, wl, s, &mut hits); }
            if !(turning || gal::chrome_moves(st)) { crate::finish::real_keep("wpc", &key); }
            CHROME.with(|c| { let mut c = c.borrow_mut(); let was = c.take().map(|c| c.1); *c = if turning || gal::chrome_moves(st) { was.map(|v| (String::new(), v, Vec::new())) } else { Some((key, gal::Sparse::of(was, pm.data_mut(), w as usize), hits.clone())) }; });
        }
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return (hits, want) };
    // ── the rail: kept the same way ──
    rail_at = None;
    // (what's on it is over the cards behind it: its parts to press come after theirs)
    let mut rail_hits = Vec::new();
    let mut over = None;
    if !st.online && !st.gal.shown.is_empty() {
        let _r = crate::prof::Span::new("wp_rail");
        let key = format!("{look} {}", gal::rail_key(st, cx));
        let b = [((l.edge * s).floor() as usize).min(w as usize), ((l.rail_y * s).floor() as usize).min(h as usize), (((l.edge + l.rail) * s).ceil() as usize).min(w as usize), (((l.rail_y + l.rail_h) * s).ceil() as usize).min(h as usize)];
        let (row, from, len) = (w as usize * 4, b[0] * 4, (b[2] - b[0]) * 4);
        let kept = RAIL.with(|r| r.borrow().as_ref().filter(|r| r.0 == key && r.1.len() == (b[3] - b[1]) * len).map(|r| {
            for (y, line) in (b[1]..b[3]).zip(r.1.chunks_exact(len.max(1))) { pm.data_mut()[y * row + from..y * row + from + len].copy_from_slice(line); }
            rail_hits.extend(r.2.iter().copied());
        })).is_some();
        if !kept {
            rail_at = Some([b[0] as i32, b[1] as i32, (b[2] - b[0]) as i32, (b[3] - b[1]) as i32]);
            let mut mine = Vec::new();
            gal::rail(p, &mut pm, &t, st, cx, &l, s, &mut mine);
            rail_hits.extend(mine.iter().copied());
            let still = !gal::rail_moves(st);
            RAIL.with(|r| *r.borrow_mut() = still.then(|| (key, (b[1]..b[3]).flat_map(|y| pm.data_mut()[y * row + from..y * row + from + len].to_vec()).collect(), mine)));
        }
        if l.sx < l.x && (st.staged() || st.gal.switch.is_some()) && b[2] > b[0] && b[3] > b[1] {
            let mut o = OVER.with(|o| o.take());
            let r = PANE_R.min(l.rail_h / 2.0);
            let (x, y) = ((l.edge * s).round() - b[0] as f32, (l.rail_y * s).round() - b[1] as f32);
            o.lift(&mut pm, b, &look, |m| Painter::pill_plain(m, x, y, (l.rail * s).round(), (l.rail_h * s).round(), r * s, Color::WHITE));
            over = Some(o);
        }
    }
    // ── what's in it: the cards, the grid (sliding in from the side its tab is on), or a shop ──
    {
        let _b = crate::prof::Span::new("wp_body");
        if st.staged() { gal::stage(p, &mut pm, &t, st, cx, &l, s, &mut hits, &mut want); }
        else {
            let (x0, y0, bw, bh) = if st.online { { let b = gal::shop(&l, wl, hl); (b[0] + pad(), b[1] + 14.0, b[2] - 2.0 * pad(), b[3] - 14.0 - pad() / 2.0) } } else { (l.x, l.y, l.w, l.h) };
            let k = if st.online { 1.0 } else { st.tab_k.now() };
            let mut bhits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
            let mut shift = 0.0;
            // (still: straight onto the panel, on the rows it has)
            if k >= 0.999 && st.gal.switch.is_none() {
                let (r0, r1) = (((y0 * s).round() as usize).min(h as usize), (((y0 + bh) * s).round() as usize).min(h as usize));
                let rows = &mut pm.data_mut()[r0 * w as usize * 4..r1 * w as usize * 4];
                if let Some(mut b) = PixmapMut::from_bytes(rows, w, (r1 - r0) as u32) {
                    if st.online && st.ws { ws_view(p, &mut b, &t, st, x0, bw, bh, s, &mut bhits); }
                    else if st.online { wh_view(p, &mut b, &t, st, x0, bw, bh, s, &mut bhits); }
                    else { grid_view(p, &mut b, &t, st, cx, (x0, y0), bw, bh, s, &mut bhits, &mut want); }
                }
            } else {
                shift = if st.tab == st.tab_from { 0.0 } else { (st.tab as f32 - st.tab_from as f32).signum() } * crate::draw::travel(70.0) * (1.0 - k);
                let (pw, ph) = ((bw * s).ceil().max(1.0) as u32, (bh * s).ceil().max(1.0) as u32);
                let body = BODY.with(|b| b.borrow_mut().take()).filter(|b| b.width() == pw && b.height() == ph).or_else(|| { BODY_OF.with(|b| *b.borrow_mut() = None); Pixmap::new(pw, ph) });
                let Some(mut body) = body else { return (hits, want) };
                // (the grid standing still under the cards flying to it, or sliding in with its tab: drawn once, and again when
                // another of its pictures is there. It was laid together anew for every picture)
                let of = Some(grid_stamp(st, &look, cx));
                let kept = of.is_some_and(|k| BODY_OF.with(|b| b.borrow().as_ref().filter(|b| b.key == k).map(|b| { bhits = b.hits.clone(); want = b.want.clone(); st.gal.places_put(&b.places); })).is_some());
                if !kept {
                    body.fill(Color::TRANSPARENT);
                    grid_view(p, &mut body.as_mut(), &t, st, cx, (0.0, y0), bw, bh, s, &mut bhits, &mut want);
                    // (its scroll may have been put right by that: known by what it is now)
                    BODY_OF.with(|b| *b.borrow_mut() = Some(BodyOf { key: grid_stamp(st, &look, cx), hits: bhits.clone(), want: want.clone(), places: st.gal.places_now() }));
                }
                // (row copies: tiny-skia's general draw was 5 ms a frame for this)
                gal::lay_flat(&mut pm, &body, ((x0 + shift) * s).round() as i32, (y0 * s).round() as i32, k, ((x0 * s) as i32, ((x0 + bw) * s).ceil() as i32));
                BODY.with(|b| *b.borrow_mut() = Some(body));
                gal::places_from(st, x0 + shift);
                gal::fly(&mut pm, &t, st, &l, s, cx.dark);
            }
            grid_hits(&mut hits, bhits, (x0 + shift, y0, bw, bh));
        }
    }
    if let Some(o) = over {
        o.lay(&mut pm);
        OVER.with(|k| k.replace(o));
        hits.push((l.edge, l.rail_y, l.rail, l.rail_h, Hit::Panel));
    }
    hits.extend(rail_hits);
    // (the live tab's gear: sound, pausing and this wallpaper's own frame rate, quality and the
    // rest, in a panel over the cards)
    if st.side == 1 && st.tab == 1 && !st.online {
        let top = l.y - 52.0;
        let (r0, r1) = (((top * s).round() as usize).min(h as usize), (((l.y + l.h) * s).round() as usize).min(h as usize));
        let mut mine = Vec::new();
        let rows = &mut pm.data_mut()[r0 * w as usize * 4..r1 * w as usize * 4];
        if let Some(mut b) = PixmapMut::from_bytes(rows, w, (r1 - r0) as u32) {
            let (pw, k, open) = (wl - l.edge, st.side_k.now(), st.side_k.goal() > 0.5);
            // (under the gear, its middle on the gear's: it was at the far right of the screen, a long way from what opened it)
            // (a small screen: all of it smaller, so its last rows aren't past the bottom)
            let tall = tune_height(p, &t, st, cx, s);
            let z = (l.h / tall).clamp(0.7, 1.0);
            let tw = (TUNE_W * z).min(pw * 0.6);
            let px = (gal::gear_x(p, st, &l, wl, s) - tw / 2.0).clamp(l.edge, (pw - tw).max(l.edge));
            side_layer(&mut b, k, open, s, px, (0.0, -14.0), &mut mine, |pm, hits| {
                let mut its = Vec::new();
                tune_panel(p, pm, &t, st, cx, (px / z, tw / z), (52.0 / z, tall.min(l.h / z)), s * z, &mut its);
                hits.extend(its.into_iter().map(|(x, y, w, h, hit)| (x * z, y * z, w * z, h * z, hit)));
            });
        }
        hits.extend(mine.into_iter().map(|(x, y, w, h, hit)| (x, y + top, w, h, hit)));
    }
    let calm = (chrome_kept || under_kept) && (st.staged() || under_kept) && progress >= 0.999 && st.menu.is_none() && st.side == 0 && !gal::noted(st);
    gal::over_all(p, &mut pm, &t, st, &l, wl, hl, s);
    card_menu(p, &mut pm, &t, st, cx, wl, hl, s, &mut hits);
    st.gal.moving |= gal::chrome_moves(st) || gal::rail_moves(st);
    // (only what's new is sent: the whole screen was 15 MB a picture on a 1440p one)
    // (the grid on rows of its own: this picture is the panes and what's on them, wherever they are)
    let own = st.apart.is_some() && progress >= 0.999 && st.menu.is_none() && st.side == 0 && !gal::noted(st);
    let at = PANES.with(|c| c.borrow().last().map(|c| c.at.clone())).unwrap_or_default();
    let had = st.gal.own_at.replace((own, at));
    let still = own && !(st.gal.turning() || st.gal.typing || gal::chrome_moves(st) || gal::rail_moves(st));
    st.gal.main_is = still.then(|| (CHROME.with(|c| c.borrow().as_ref().map(|c| c.0.clone())).unwrap_or_default(), RAIL.with(|r| r.borrow().as_ref().map(|r| r.0.clone())).unwrap_or_default()));
    if own {
        let (_, now) = st.gal.own_at.as_ref().map_or((false, &[][..]), |o| (o.0, &o.1[..]));
        let px = |b: &[f32; 4]| { let (x, y) = (((b[0] - 4.0) * s).floor() as i32, ((b[1] - 4.0) * s).floor() as i32); [x, y, ((b[0] + b[2] + 4.0) * s).ceil() as i32 - x, ((b[1] + b[3] + 4.0) * s).ceil() as i32 - y] };
        st.gal.calm = false;
        st.gal.fresh = had.filter(|o| o.0).map(|o| o.1.iter().filter(|b| !now.contains(b)).chain(now).map(px).chain(rail_at).collect());
        return (hits, want);
    }
    let was = std::mem::replace(&mut st.gal.calm, calm);
    st.gal.fresh = (calm && was).then(|| if under_kept { rail_at.into_iter().chain(gal::switch_parts(&l, wl, s)).collect() } else { rail_at.into_iter().chain(gal::moving_parts(&l, st, s)).collect() });
    if progress < 0.999 {
        // (a whole screen of it: a few rows to each core, what's clear passed over)
        let kk = (progress.clamp(0.0, 1.0) * 256.0) as u32;
        let stride = w as usize * 4;
        crate::draw::rows(pm.data_mut(), stride, |_, row| for p in row.chunks_exact_mut(4) { if p[3] != 0 { for b in p { *b = (*b as u32 * kk >> 8) as u8; } } });
    }
    (hits, want)
}

/// what a wallpaper's menu has: icon, words, what it does, a line above it, in the error colour
fn menu_items(st: &State, cx: &Ctx, card: usize) -> Vec<(&'static str, String, MenuDo, bool, bool)> {
    let Some(path) = st.list.get(card) else { return Vec::new() };
    let mut v = Vec::new();
    let many = cx.screens.len() > 1;
    v.push(("wallpaper", if many { "Set on every screen".to_string() } else { "Set as wallpaper".to_string() }, MenuDo::Set, false, false));
    if many { for (i, n) in cx.screens.iter().enumerate() { v.push(("desktop_windows", crate::i18n::trf("Set on {}", &[&(n)]), MenuDo::SetOn(i), false, false)); } }
    let fav = st.favs.iter().any(|f| *f == path.to_string_lossy());
    v.push((if fav { "star" } else { "star_outline" }, if fav { "Remove from favourites".to_string() } else { "Add to favourites".to_string() }, MenuDo::Fav, true, false));
    v.push(("folder_open", "Show in folder".to_string(), MenuDo::Folder, false, false));
    v.push(("content_copy", "Copy path".to_string(), MenuDo::CopyPath, false, false));
    if workshop_id(path).is_some() { v.push(("open_in_new", "Unsubscribe in Steam…".to_string(), MenuDo::Steam, true, false)); }
    // (one made in Wallpaper Engine's editor is a folder: only its project file went, and the rest of
    // it was left there broken)
    else if !crate::wengine::is_engine(path) { v.push(("delete", "Move to Trash".to_string(), MenuDo::Trash, true, true)); }
    v
}

/// the wallpaper's right-click menu, over everything: unfolding from where it was clicked (down,
/// or up when there isn't the room), its answers last so they're found first
#[allow(clippy::too_many_arguments)]
fn card_menu(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, wl: f32, hl: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let Some((card, mx0, my0, open, k)) = st.menu.as_ref().map(|m| (m.card, m.x, m.y, m.open, m.k.now().clamp(0.0, 1.0))) else { return };
    if !open && k <= 0.002 { st.menu = None; return; }
    let items = menu_items(st, cx, card);
    if items.is_empty() { st.menu = None; return; }
    let (row, pad, mw) = (36.0, 6.0, 236.0);
    let lines = items.iter().filter(|i| i.3).count() as f32;
    let mh = pad * 2.0 + items.len() as f32 * row + lines * 9.0;
    // (inside the panel, beside the pointer)
    let mx = mx0.clamp(8.0, (wl - mw - 8.0).max(8.0));
    let down = my0 + mh + 8.0 <= hl || my0 < hl / 2.0;
    let my = if down { my0.min(hl - mh - 8.0).max(8.0) } else { (my0 - mh).max(8.0) };
    let (pw, ph) = ((mw * s).ceil() as u32, (mh * s).ceil() as u32);
    let Some(mut layer) = Pixmap::new(pw.max(1), ph.max(1)) else { return };
    {
        let mut lm = layer.as_mut();
        let hov = st.hover;
        if let Some(path) = round_rect(0.0, 0.0, pw as f32, ph as f32, 14.0 * s) {
            fill(&mut lm, &path, t.frame);
            fill(&mut lm, &path, fade(t.container, 0.6));
            stroke(&mut lm, &path, if t.ow > 0.0 { t.oc } else { fade(t.text, 0.12) }, (t.ow.max(1.0)) * s);
        }
        let danger = p.colors.m("error", (255, 180, 171), 1.0);
        let mut y = pad;
        for (icon, label, what, line, red) in &items {
            if *line {
                if let Some(l) = round_rect(14.0 * s, (y + 4.0) * s, (mw - 28.0) * s, 1.0 * s, 0.0) { fill(&mut lm, &l, fade(t.text, 0.12)); }
                y += 9.0;
            }
            let on = hov == Some(Hit::MenuDo(*what));
            if on { if let Some(hp) = round_rect(pad * s, y * s, (mw - 2.0 * pad) * s, row * s, 10.0 * s) { fill(&mut lm, &hp, if *red { fade(danger, 0.16) } else { t.high }); } }
            let ink = if *red { danger } else { t.text };
            crate::cc::glyph_f(p, &mut lm, icon, pad + 14.0 + 9.0, y + row / 2.0, 18.0, ink, s, false);
            p.text_k(&mut lm, label, (pad + 14.0 + 28.0) * s, (y + row / 2.0) * s, 11.5 * s, ink, if on { 5 } else { 0 });
            y += row;
        }
    }
    // (unfolding: the part shown grows from the pointer's side, sliding a little and fading in)
    let shown = ((ph as f32) * (0.35 + 0.65 * k)).round().clamp(1.0, ph as f32) as u32;
    let slide = (1.0 - k) * 6.0 * if down { -1.0 } else { 1.0 };
    let row_b = pw as usize * 4;
    let (from, to) = if down { (0, shown as usize) } else { ((ph - shown) as usize, ph as usize) };
    let part: Vec<u8> = layer.data()[from * row_b..to * row_b].to_vec();
    if let Some(sz) = tiny_skia::IntSize::from_wh(pw, shown) {
        if let Some(cut) = Pixmap::from_vec(part, sz) {
            let top = if down { my } else { my + mh - shown as f32 / s };
            blit(pm, &cut, (mx * s).round() as i32, ((top + slide) * s).round() as i32, k, (0, i32::MAX));
        }
    }
    if open {
        // (a click anywhere else closes it; its rows answer first)
        hits.push((0.0, 0.0, wl, hl, Hit::MenuOff));
        let mut y = my + pad;
        for (_, _, what, line, _) in &items {
            if *line { y += 9.0; }
            hits.push((mx + pad, y, mw - 2.0 * pad, row, Hit::MenuDo(*what)));
            y += row;
        }
    }
}

/// nothing to show (ui/Empty.qml)
#[allow(clippy::too_many_arguments)]
fn empty(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, ox: f32, w: f32, h: f32, icon: &str, title: &str, sub: &str, s: f32) {
    let cy = h / 2.0 - 30.0;
    let w2 = w;
    let w = w2 + 2.0 * ox;
    crate::cc::glyph_f(p, pm, icon, w / 2.0, cy, 44.0, t.faint, s, false);
    let tw = p.width_k(title, 15.0 * s, 5) / s;
    p.text_k(pm, title, (w / 2.0 - tw / 2.0) * s, (cy + 44.0) * s, 15.0 * s, t.text, 5);
    let lines = crate::prefs::wrap(p, sub, 12.0 * s, (w * 0.6).min(560.0) * s, 4);
    for (k, l) in lines.iter().enumerate() { let lw = p.width(l, 12.0 * s) / s; p.text_k(pm, l, (w / 2.0 - lw / 2.0) * s, (cy + 70.0 + k as f32 * 17.0) * s, 12.0 * s, t.sub, 0); }
}

/// a grid's cards in the order their pictures are wanted: those in view, the nearest to `from`
/// first (rows and columns away), then the rows just out of view. It went from the row above the view down (#83)
fn nearest_first(mut asks: Vec<(usize, usize)>, from: usize, view: std::ops::Range<usize>, cols: usize) -> Vec<usize> {
    let far = |n: usize| (n / cols).abs_diff(from / cols) + (n % cols).abs_diff(from % cols);
    asks.sort_by_key(|a| (!view.contains(&a.0), far(a.0), a.0));
    asks.into_iter().map(|a| a.1).collect()
}

/// a grid of what's shown: the pictures five across, the live ones three, the favourites four
/// (fewer on a narrow screen). `at`: where it is on the picker, its rows starting at 0 here
/// which of a wallpaper's pictures its card in the grid is made of
fn grid_key(tab: usize, idx: usize, cw: f32, s: f32) -> usize { if tab == 1 || (tab >= 2 && cw * s > SMALL.0 as f32) { idx | BIG_KEY } else { idx } }

/// what the grid shows, while cards fly to it: how it looks, how far it's scrolled, which of its
/// pictures are there. (What the pointer is on and a card's video wait till they've landed)
fn grid_stamp(st: &State, look: &str, cx: &Ctx) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let tab = st.tab;
    (look, tab, st.scroll[tab].to_bits(), st.scroll_to[tab].to_bits(), st.keyed.then_some(st.sel[tab]), st.gal.shown.len(), cx.current, st.favs.len()).hash(&mut h);
    // (in any order: what's there adds up the same)
    let there = |k: usize, some: bool| { let mut h = std::collections::hash_map::DefaultHasher::new(); (k, some).hash(&mut h); h.finish() };
    st.thumbs.iter().fold(0u64, |a, (k, v)| a.wrapping_add(there(*k, v.is_some()))).hash(&mut h);
    st.gal.switch_cards().fold(0u64, |a, k| a.wrapping_add(there(k, true))).hash(&mut h);
    h.finish()
}

/// the grid's cards that aren't made yet, or not as they'd be now (`seen`: their places, whose they
/// are; `size`: how wide a place is, and a card's px), a few of them to each core
#[allow(clippy::too_many_arguments)]
fn make_tiles(st: &mut State, t: &Tones, cx: &Ctx, seen: &[(usize, usize)], tab: usize, (cw, tw, th): (f32, u32, u32), s: f32, r: f32) {
    let mut todo: Vec<(usize, bool, u32, Option<&Pixmap>)> = Vec::new();
    for &(n, idx) in seen {
        let key = grid_key(tab, idx, cw, s);
        let pic = st.thumbs.get(&key).and_then(|x| x.as_ref());
        let stamp = (pic.is_some() as u32) << 1 | ((key >= BIG_KEY) as u32) << 2 | tw << 3;
        let ring = cx.current == Some(st.list[idx].to_string_lossy().as_ref()) || (st.keyed && st.sel[tab] == n);
        if st.tiles.get(&idx).is_none_or(|c| c.0 != ring || c.1 != stamp) { todo.push((idx, ring, stamp, pic)); }
    }
    if todo.is_empty() { return; }
    let Some(shape) = card_shape(0.0, 0.0, tw as f32, th as f32, r * s) else { return };
    let make = |&(idx, ring, stamp, pic): &(usize, bool, u32, Option<&Pixmap>)| -> Option<(usize, (bool, u32, Pixmap))> {
        let mut tp = Pixmap::new(tw.max(1), th.max(1))?;
        card_on(&mut tp.as_mut(), t, pic, &shape, 0.0, 0.0, tw as f32, th as f32, ring);
        Some((idx, (ring, stamp, tp)))
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 8).min(todo.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || { let mut v = Vec::new(); while let Some(j) = todo.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { v.extend(make(j)); } v };
    let made: Vec<_> = std::thread::scope(|sc| {
        let others: Vec<_> = (1..cores).map(|_| sc.spawn(work)).collect();
        let mut v = work();
        for o in others { if let Ok(m) = o.join() { v.extend(m); } }
        v
    });
    st.tiles.extend(made);
}

/// all a card on a row of its own is drawn from, as a number: another one, and it's drawn again
#[allow(clippy::too_many_arguments)]
fn card_stamp(p: &mut Painter, st: &State, t: &Tones, c: &Cell, th: u32, size_key: usize, ring: bool, current: bool, hot: bool, fav: bool, live: bool, s: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let col = |c: Color| { let c = c.to_color_u8(); [c.red(), c.green(), c.blue(), c.alpha()] };
    (c.idx, c.w, th, ring, current, hot, fav, live, s.to_bits(), st.tiles.get(&c.idx).map(|q| (q.0, q.1)), st.thumbs.get(&size_key).map(|q| q.is_some())).hash(&mut h);
    (col(t.accent), col(t.container), col(t.frame), col(t.text), t.ow.to_bits(), col(t.oc)).hash(&mut h);
    st.preview.as_ref().filter(|q| q.0 == c.idx).map(|_| st.preview_n).hash(&mut h);
    // (its name in letters whose font is still being read: again once it's there)
    (live && !st.overlays.contains_key(&c.idx) && p.waits_for(&name_of(&st.list[c.idx], false))).hash(&mut h);
    h.finish()
}

/// what lies on a moving wallpaper's card, `ww`×`hh`, made if it isn't there yet
fn overlay(p: &mut Painter, st: &mut State, idx: usize, ww: f32, hh: f32, s: f32, shade: &mut Option<Pixmap>) {
    let r = (hh / 2.0).min(16.0);
    let (tw_, th_) = ((ww * s).round() as u32, (hh * s).round() as u32);
    let path = &st.list[idx];
    // (a dark fall at the bottom with its name, LIVE or GIF in the corner: made once)
    let ostamp = tw_ << 12 | th_.min(4095);
    if st.overlays.get(&idx).is_none_or(|o| o.0 != ostamp) {
        if let Some(mut op) = Pixmap::new(tw_.max(1), th_.max(1)) {
            let (x, y) = (0.0, 0.0);
            // (the fall is every card's: made with the first of them)
            if shade.as_ref().is_none_or(|q| (q.width(), q.height()) != (op.width(), op.height())) {
                let mut om = op.as_mut();
                if let Some(path_) = round_rect(x * s, (y + hh * 0.58) * s, ww * s, hh * 0.42 * s, 0.0) {
                    let mut paint = tiny_skia::Paint::default();
                    paint.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, (y + hh * 0.58) * s), tiny_skia::Point::from_xy(0.0, (y + hh) * s), vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 153))], tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(paint.shader);
                    let mut cm = tiny_skia::Mask::new(tw_.max(1), th_.max(1));
                    if let (Some(m), Some(rp)) = (&mut cm, round_rect(0.0, 0.0, tw_ as f32, th_ as f32, r * s)) { m.fill_path(&rp, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                    om.fill_path(&path_, &paint, tiny_skia::FillRule::Winding, Transform::identity(), cm.as_ref());
                }
                *shade = Some(op.clone());
            } else if let Some(q) = &*shade { op.data_mut().copy_from_slice(q.data()); }
            let mut om = op.as_mut();
            let mut nm = crate::i18n::theirs(&name_of(path, false));
            let room = (ww - 24.0) * s;
            nm = p.fit(&nm, 11.0 * s, 5, room);
            p.text_k(&mut om, &nm, (x + 12.0) * s, (y + hh - 12.0 - 7.0) * s, 11.0 * s, Color::WHITE, 5);
            let word = if path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("gif")) { "GIF" } else { "LIVE" };
            let bwid = 7.0 + 5.0 + p.width_k(word, 10.0 * s, 5) / s + 18.0;
            if let Some(bp) = round_rect((x + 10.0) * s, (y + 10.0) * s, bwid * s, 22.0 * s, 11.0 * s) { fill(&mut om, &bp, Color::from_rgba8(0, 0, 0, 140)); }
            if let Some(dp) = round_rect((x + 19.0) * s, (y + 17.5) * s, 7.0 * s, 7.0 * s, 3.5 * s) { fill(&mut om, &dp, crate::draw::c(0xff, 0x5a, 0x6e, 255)); }
            p.text_k(&mut om, word, (x + 31.0) * s, (y + 21.0) * s, 10.0 * s, Color::WHITE, 5);
            if !p.waits_for(&name_of(path, false)) { st.overlays.insert(idx, (ostamp, op)); }
        }
    }
}

/// a card of the grid: its picture, its name and marks, its star. `n`: its place in the grid, and in the list
#[allow(clippy::too_many_arguments)]
fn grid_card(p: &mut Painter, lm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, (n, idx): (usize, usize), x: f32, y: f32, ww: f32, hh: f32, s: f32, shades: Option<&mut Option<Pixmap>>) {
    let tab = st.tab;
    let path = &st.list[idx];
    let current = cx.current == Some(path.to_string_lossy().as_ref());
    let keyed = st.keyed && st.sel[tab] == n;
    let live = moving(path);
    let size_key = grid_key(tab, idx, st.cell_w, s);
    let mut own = None;
    let shade: &mut Option<Pixmap> = shades.unwrap_or(&mut own);
    // (a look, not a copy: copying every card's picture each frame was most of a frame)
    let has_pic = st.thumbs.get(&size_key).is_some_and(|x| x.is_some());
    let hot = matches!(st.hover, Some(Hit::Card(i)) | Some(Hit::Star(i)) if i == idx);
    let r = (hh / 2.0).min(16.0);
    // (drawn once at its size, then copied: scaling every card again each frame was slow)
    let (tw_, th_) = ((ww * s).round() as u32, (hh * s).round() as u32);
    let ring = current || keyed;
    if let Some((_, _, tp)) = st.tiles.get(&idx) { blit(lm, tp, (x * s).round() as i32, (y * s).round() as i32, 1.0, (0, i32::MAX)); }
    // (hovered: its video playing in the card)
    if let Some((_, pv)) = st.preview.as_ref().filter(|p| p.0 == idx) { card(lm, t, Some(pv), (x * s).round(), (y * s).round(), tw_ as f32, th_ as f32, r * s, ring); }
    let shown = has_pic || st.preview.as_ref().is_some_and(|p| p.0 == idx);
    // (a picture that couldn't be read says so: the card was blank with nothing said (#121))
    if !live && !shown && st.thumbs.get(&size_key).is_some_and(|x| x.is_none()) {
        crate::cc::glyph_f(p, lm, "broken_image", x + ww / 2.0, y + hh / 2.0 - 8.0, 30.0, t.faint, s, false);
        let msg = "Can't show this picture";
        let mw = p.width_k(msg, 10.5 * s, 0) / s;
        if mw < ww - 12.0 { p.text_k(lm, msg, (x + (ww - mw) / 2.0) * s, (y + hh / 2.0 + 22.0) * s, 10.5 * s, t.faint, 0); }
    }
    if live {
        if !shown { crate::cc::glyph_f(p, lm, "movie", x + ww / 2.0, y + hh / 2.0, 40.0, t.faint, s, false); }
        overlay(p, st, idx, ww, hh, s, shade);
        if let Some((_, op)) = st.overlays.get(&idx) { blit(lm, op, (x * s).round() as i32, (y * s).round() as i32, 1.0, (0, i32::MAX)); }
    }
    if current { bubble(p, lm, t, x + ww - 10.0 - 13.0, y + 10.0 + 13.0, 26.0, s); }
    let fav = st.is_fav(idx);
    let (sx, sy) = (x + if tab == 0 { 5.0 } else { 6.0 }, y + if live { 34.0 } else if tab == 0 { 5.0 } else { 6.0 });
    star(p, lm, t, sx, sy, fav, hot, s);
}

#[allow(clippy::too_many_arguments)]
fn grid_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, at: (f32, f32), w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, want: &mut Vec<usize>) {
    let (items, tab, ox) = (st.sync(), st.tab, at.0);
    gal::places_clear(st);
    let (top, gh) = (0.0, h);
    if items.is_empty() { gal::grid_empty(p, pm, t, st, ox, w, h, s); return; }
    let cols = |each: f32, most: f32| (w / each).round().clamp(2.0, most) as usize;
    let (cols, ratio, margin) = match tab { 1 => (cols(330.0, 3.0), 0.6, 6.0), 2 => (cols(280.0, 4.0), 0.62, 6.0), _ => (cols(215.0, 5.0), 0.64, 5.0) };
    st.gal.cols = cols;
    big_size((((w / cols as f32) * s).max(BIG.0 as f32) as u32, ((w / cols as f32) * ratio * s).max(BIG.1 as f32) as u32));
    let cw = w / cols as f32;
    let ch = cw * ratio;
    st.cell_w = cw;
    let rows = items.len().div_ceil(cols);
    let last_ok = items.len().max(1) - 1;
    let max = (rows as f32 * ch - gh).max(0.0);
    st.scroll_to[tab] = st.scroll_to[tab].clamp(0.0, max);
    // (keys: the picked one kept in view)
    if st.keyed {
        let r = (st.sel[tab].min(last_ok) / cols) as f32;
        if r * ch < st.scroll_to[tab] { st.scroll_to[tab] = r * ch; }
        if (r + 1.0) * ch > st.scroll_to[tab] + gh { st.scroll_to[tab] = (r + 1.0) * ch - gh; }
    }
    // (from where there still is something: it was left far down a folder that has far fewer now, and
    // the rows began after the last picture. The shell went down)
    st.scroll[tab] = glided(&mut st.glide[tab], st.scroll[tab].clamp(0.0, max), st.scroll_to[tab], st.jump).clamp(0.0, max);
    let sc = st.scroll[tab];
    let first = ((sc / ch).floor().max(0.0) as usize) * cols;
    let last = ((((sc + gh) / ch).ceil() as usize + 1) * cols).min(items.len());
    // (a wallpaper put on changes the theme's colours: the rings go along)
    let tint = Some([t.accent.to_color_u8(), t.container.to_color_u8()]);
    if st.gal.tint != tint { st.gal.tint = tint; st.tiles.clear(); }
    let mut keep = Vec::new();
    // (the grid cut to its room)
    let gx0 = 0.0;
    let _ = gx0;
    {
        let lm: &mut PixmapMut = pm;
        // (the picked card first when it's in view, then outwards from it; else from the top)
        let from = Some(st.sel[tab]).filter(|n| st.keyed && (first..last).contains(n)).unwrap_or(first);
        let mut asks = Vec::new();
        let mut shade: Option<Pixmap> = None;
        let apart = st.apart.is_some();
        if let Some(a) = &mut st.apart { *a = Apart { rows: Vec::new(), x: (ox * s).floor() as i32, w: (w * s).ceil() as i32, h: ((ch - 2.0 * margin) * s).round() as i32, room: (((top + at.1) * s).round() as i32, ((top + at.1 + gh) * s).round() as i32) }; }
        // (the cards not made yet, on several cores: one after another they were a stop of 40 ms as
        // the grid came. The ones flying in too: they're needed the moment they land)
        let seen: Vec<(usize, usize)> = items.iter().copied().enumerate().take(last).skip(first.saturating_sub(cols)).collect();
        // (the rows out of view, on their own: a card of them at a time, so the next one is ready when it
        // comes. All five at once were a stop of two or three pictures)
        let out = |n: usize| { let y = (n / cols) as f32 * ch - sc; apart && (y + ch - margin <= 0.0 || y + margin >= gh) };
        let (tw_, th_) = (((cw - 2.0 * margin) * s).round() as u32, ((ch - 2.0 * margin) * s).round() as u32);
        let not_yet = |st: &State, idx: usize| st.thumbs.get(&grid_key(tab, idx, cw, s)).is_some_and(|x| x.is_some())
            && (st.tiles.get(&idx).is_none_or(|q| q.1 & 2 == 0 || q.1 >> 3 != tw_) || moving(&st.list[idx]) && st.overlays.get(&idx).is_none_or(|o| o.0 != tw_ << 12 | th_.min(4095)));
        let mut wait = seen.iter().filter(|q| out(q.0) && not_yet(st, q.1)).copied();
        let next = wait.next();
        let more = wait.next().is_some();
        st.warm = more;
        let ready: Vec<(usize, usize)> = seen.iter().filter(|q| !out(q.0) || Some(**q) == next).copied().collect();
        if let Some((_, idx)) = next.filter(|q| moving(&st.list[q.1])) { overlay(p, st, idx, cw - 2.0 * margin, ch - 2.0 * margin, s, &mut shade); }
        make_tiles(st, t, cx, &ready, tab, (cw, ((cw - 2.0 * margin) * s).round() as u32, ((ch - 2.0 * margin) * s).round() as u32), s, ((ch - 2.0 * margin) / 2.0).min(16.0));
        for (n, idx) in seen {
            keep.push(idx);
            let (gx, gy) = (ox + (n % cols) as f32 * cw, top + (n / cols) as f32 * ch - sc);
            let (x, y, ww, hh) = (gx + margin, gy + margin, cw - 2.0 * margin, ch - 2.0 * margin);
            let path = &st.list[idx];
            let current = cx.current == Some(path.to_string_lossy().as_ref());
            let keyed = st.keyed && st.sel[tab] == n;
            let live = moving(path);
            let size_key = grid_key(tab, idx, cw, s);
            if !st.thumbs.contains_key(&size_key) || st.old.contains(&size_key) { asks.push((n, size_key)); }
            let (rw, rc) = if cx.current == Some(path.to_string_lossy().as_ref()) || (st.keyed && st.sel[tab] == n) { (3.0, t.accent) } else if t.ow > 0.0 { (t.ow, t.oc) } else { (0.0, crate::draw::c(0, 0, 0, 0)) };
            gal::ringed(st, idx, rw, rc);
            // (on its way here from the row: drawn by that)
            if st.gal.switch.as_ref().is_some_and(|w| w.has(idx)) {
                gal::place(st, idx, x, y + at.1, ww, hh);
                hits.push((gx - ox, gy, cw, ch, Hit::Card(idx)));
                continue;
            }
            let hot = matches!(st.hover, Some(Hit::Card(i)) | Some(Hit::Star(i)) if i == idx);
            let fav = st.is_fav(idx);
            if apart {
                let own = Cell { n, idx, x: ((n % cols) as f32 * cw * s + margin * s).round() as i32, w: tw_ as i32, key: 0 };
                let key = card_stamp(p, st, t, &own, th_, size_key, current || keyed, current, hot, fav, live, s);
                let row = n / cols;
                if let Some(a) = &mut st.apart {
                    if a.rows.last().is_none_or(|r| r.n != row) { a.rows.push(RowOut { n: row, y: ((y + at.1) * s).round() as i32, cells: Vec::new() }); }
                    if let Some(r) = a.rows.last_mut() { r.cells.push(Cell { key, ..own }); }
                }
            } else { grid_card(p, lm, t, st, cx, (n, idx), x, y, ww, hh, s, Some(&mut shade)); }
            let (sx, sy) = (x + if tab == 0 { 5.0 } else { 6.0 }, y + if live { 34.0 } else if tab == 0 { 5.0 } else { 6.0 });
            gal::place(st, idx, x, y + at.1, ww, hh);
            hits.push((gx - ox, gy, cw, ch, Hit::Card(idx)));
            if fav || hot { hits.push((sx - ox, sy, 30.0, 30.0, Hit::Star(idx))); }
        }
        want.extend(nearest_first(asks, from, first..last, cols));
    }
    // (thumbnails far from view let go)
    let lo = first.saturating_sub(cols * 8);
    let hi = (last + cols * 8).min(items.len());
    let mut near: std::collections::HashSet<usize> = items[lo.min(hi)..hi].iter().copied().collect();
    if let Some(w) = &st.gal.switch { near.extend(w.cards()); }
    st.thumbs.retain(|k, _| near.contains(&(*k & !BIG_KEY)));
    let lo2 = first.saturating_sub(cols * 3);
    let hi2 = (last + cols * 3).min(items.len());
    let near2: std::collections::HashSet<usize> = items[lo2.min(hi2)..hi2].iter().copied().collect();
    st.tiles.retain(|k, _| near2.contains(k));
    st.overlays.retain(|k, _| near2.contains(k));
    let _ = keep;
    // (the star's hits first: they're over their cards)
    hits.sort_by_key(|h| match h.4 { Hit::Star(_) => 1u8, Hit::Tune(..) => 2, _ => 0 });
}

use tiny_skia::Color;

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    pb.finish()
}

// ── Wallhaven (wall/WallhavenView.qml): search wallhaven.cc, download one and put it on ──

pub struct WhItem { pub id: String, pub path: String, pub thumb: String, pub res: String }
#[derive(Default)]
pub struct WhData {
    pub items: Vec<WhItem>,
    pub page: u32, pub last: u32,
    /// "idle", "loading", "more", "done", "error"
    pub phase: &'static str,
    pub error: String,
    /// a picture's download: "loading", "done", "failed"
    pub downloads: std::collections::HashMap<String, &'static str>,
    /// each one's thumbnail and when it came (it fades in)
    pub thumbs: std::collections::HashMap<String, (Option<Pixmap>, std::time::Instant)>,
    /// results shown from the last time while the new ones come
    pub stale: bool,
    /// a search on its way
    busy: bool,
    /// what's been asked for, to know a newer search came
    asked: u64,
}
pub static WH: std::sync::Mutex<Option<WhData>> = std::sync::Mutex::new(None);
/// asks the picker to be drawn again (results, thumbnails, downloads arriving)
pub static REDRAW: std::sync::OnceLock<Sender<()>> = std::sync::OnceLock::new();
pub fn redraw() { if let Some(tx) = REDRAW.get() { let _ = tx.send(()); } }
/// Wallhaven's results and their thumbnails let go (the picker closed a while): opened again,
/// the search kept on disk is shown and its thumbnails read again from their files
pub fn wh_forget() { wh(|d| if !d.busy { d.thumbs.clear(); d.items.clear(); d.page = 0; d.last = 1; d.phase = "idle"; d.stale = false; }); }
pub fn wh<R>(f: impl FnOnce(&mut WhData) -> R) -> R { let mut g = WH.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(|| WhData { phase: "idle", last: 1, ..Default::default() })) }

/// the search: what's typed, the order, the kinds, only pictures sharp on the biggest screen
/// how far down Wallhaven [0] and the Workshop [1] were scrolled when last left (another tab, the
/// picker closed): they open there again, their results being kept too, instead of at the top
pub static ONLINE_SCROLL: std::sync::Mutex<[f32; 2]> = std::sync::Mutex::new([0.0; 2]);
/// the view shown now (Wallhaven or the Workshop) noted as left where it is
pub fn keep_scroll(st: &State) {
    if st.online && !st.ws_warn { if let Ok(mut k) = ONLINE_SCROLL.lock() { k[st.ws as usize] = st.wh_scroll_to; } }
    // (Pictures, Live and Favourites' grids too: the picker opens again where you'd scrolled to)
    if let Ok(mut k) = LOCAL_SCROLL.lock() { *k = st.scroll_to; }
}
/// how far down each of the picker's own tabs' grids was when it was last closed or left
pub static LOCAL_SCROLL: std::sync::Mutex<[f32; 4]> = std::sync::Mutex::new([0.0; 4]);
pub fn kept_scroll(ws: bool) -> f32 { ONLINE_SCROLL.lock().map(|k| k[ws as usize]).unwrap_or(0.0) }

#[derive(Clone)]
pub struct WhSearch { pub query: String, pub sort: String, pub cats: String, pub fit: bool, pub screen: String }

fn enc(q: &str) -> String { q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

fn wh_url(q: &WhSearch, page: u32) -> String {
    let sort = if !q.query.trim().is_empty() && q.sort == "toplist" { "relevance".to_string() } else { q.sort.clone() };
    let mut url = format!("https://wallhaven.cc/api/v1/search?q={}&categories={}&purity=100&sorting={sort}&order=desc&page={page}", enc(q.query.trim()), q.cats);
    if q.sort == "toplist" { url.push_str("&topRange=1y"); }
    if q.fit && !q.screen.is_empty() { url.push_str(&format!("&atleast={}", q.screen)); }
    url
}
fn wh_dir() -> String { format!("{}/.cache/monolith/wallhaven", std::env::var("HOME").unwrap_or_default()) }
/// a page's results read into the list; the ones new to it (id, thumbnail address)
fn wh_take(d: &mut WhData, v: &serde_json::Value, page: u32) -> Vec<(String, String)> {
    let mut fresh = Vec::new();
    for r in v["data"].as_array().into_iter().flatten() {
        let id = r["id"].as_str().unwrap_or("").to_string();
        let path = r["path"].as_str().unwrap_or("").to_string();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) || !path.starts_with("https://w.wallhaven.cc/") || d.items.iter().any(|x| x.id == id) { continue; }
        let thumb = r["thumbs"]["large"].as_str().unwrap_or("").to_string();
        if thumb.starts_with("https://th.wallhaven.cc/") { fresh.push((id.clone(), thumb.clone())); }
        d.items.push(WhItem { id, path, thumb, res: r["resolution"].as_str().unwrap_or("").to_string() });
    }
    d.page = v["meta"]["current_page"].as_u64().unwrap_or(page as u64) as u32;
    d.last = v["meta"]["last_page"].as_u64().unwrap_or(d.page as u64) as u32;
    fresh
}
/// thumbnails fetched six at a time (kept in the cache folder), each shown as it comes
fn wh_thumbs(list: Vec<(String, String)>, n: u64) {
    let list = std::sync::Arc::new(std::sync::Mutex::new(list));
    for _ in 0..6 {
        let list = list.clone();
        std::thread::spawn(move || loop {
            let Some((id, url)) = list.lock().ok().and_then(|mut l| if l.is_empty() { None } else { Some(l.remove(0)) }) else { return };
            if wh(|d| d.asked != n || d.thumbs.contains_key(&id)) { continue; }
            let f = format!("{}/{id}.jpg", wh_dir());
            if !std::path::Path::new(&f).is_file() {
                let part = format!("{f}.part");
                let ok = crate::net::curl().args(["-fsSL", "--proto", "=https", "--max-time", "20", "-A", "Monolith", "-o", &part, &url]).status().is_ok_and(|s| s.success());
                if ok { let _ = std::fs::rename(&part, &f); } else { let _ = std::fs::remove_file(&part); }
            }
            let pic = crate::wall::render(&PathBuf::from(&f), SMALL.0, SMALL.1).and_then(|px| Pixmap::from_vec(px, IntSize::from_wh(SMALL.0, SMALL.1)?));
            wh(|d| { d.thumbs.insert(id, (pic, std::time::Instant::now())); });
            redraw();
        });
    }
}

/// the first page (`fresh`) or the next. A fresh search shows what the same search found last time
/// at once (kept on disk) while it asks again
pub fn wh_load(fresh: bool, q: WhSearch) {
    let first_url = wh_url(&q, 1);
    let kept = format!("{}/last-{:x}.json", wh_dir(), md5::compute(first_url.as_bytes()));
    let (page, n, shown) = {
        let mut g = WH.lock().unwrap_or_else(|e| e.into_inner());
        let d = g.get_or_insert_with(|| WhData { phase: "idle", last: 1, ..Default::default() });
        if d.busy && !fresh { return; }
        // (a new search: the old one's thumbnails go too, ~360 KB each, 24 a page; they stayed, #23)
        if fresh { d.items.clear(); d.thumbs.clear(); d.page = 0; d.last = 1; d.asked += 1; d.stale = false; }
        if d.page >= d.last && !fresh { return; }
        d.busy = true;
        d.phase = if fresh { "loading" } else { "more" };
        let mut shown = Vec::new();
        if fresh {
            if let Some(v) = std::fs::read(&kept).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) { shown = wh_take(d, &v, 1); d.stale = true; d.phase = "done"; }
        }
        (if fresh { 1 } else { d.page + 1 }, d.asked, shown)
    };
    if !shown.is_empty() { wh_thumbs(shown, n); }
    redraw();
    std::thread::spawn(move || {
        let url = wh_url(&q, page);
        // (the next page: asked again a few times when the network or their limit says no. After one
        // refusal the list just ended there)
        let mut tries = if page > 1 { 5 } else { 1 };
        let out = loop {
            let out = crate::net::curl().args(["-fsS", "--proto", "=https", "--max-time", "25", "-A", "Monolith", &url]).output();
            tries -= 1;
            if tries == 0 || out.as_ref().is_ok_and(|o| o.status.success()) || wh(|d| d.asked) != n { break out; }
            std::thread::sleep(std::time::Duration::from_secs(6));
        };
        let (code, body) = out.map(|o| (o.status.code().unwrap_or(1), o.stdout)).unwrap_or((1, Vec::new()));
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("wallhaven {url} -> curl {code}, {} bytes", body.len()); }
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let ok = code == 0 && v["data"].is_array();
        if ok && page == 1 { let _ = std::fs::create_dir_all(wh_dir()); let _ = std::fs::write(&kept, &body); }
        let mut fresh_items = Vec::new();
        wh(|d| {
            if d.asked != n { return; }
            d.busy = false;
            if !ok {
                // (what was kept stays up; else why it failed)
                if d.stale || page > 1 { d.phase = "done"; return; }
                d.phase = "error";
                d.error = if code == 22 { "Wallhaven is busy or limiting searches. Try again in a minute.".into() } else if code == 0 { "Wallhaven sent something unexpected. Try again in a moment.".into() } else { "Couldn't reach Wallhaven. Check your connection.".into() };
                return;
            }
            let replaced = page == 1 && d.stale;
            if replaced { d.items.clear(); d.stale = false; }
            fresh_items = wh_take(d, &v, page);
            // (the last time's results replaced: only the thumbnails still shown stay)
            if replaced { let shown: std::collections::HashSet<String> = d.items.iter().map(|i| i.id.clone()).collect(); d.thumbs.retain(|id, _| shown.contains(id)); }
            d.phase = "done";
        });
        redraw();
        wh_thumbs(fresh_items, n);
    });
}

/// one downloaded into the wallpapers folder (as wallhaven-<id>) and put on
pub fn wh_download(id: String, url: String) {
    if wh(|d| d.downloads.get(&id) == Some(&"loading")) { return; }
    wh(|d| { d.downloads.insert(id.clone(), "loading"); });
    // (where it goes, as it was when it was clicked: taken when it was done, it went to the screen
    // picked since, or to All, clearing every screen's own (#364))
    let later = Later::new();
    redraw();
    std::thread::spawn(move || {
        let ext = url.rsplit('.').next().map(|e| e.to_lowercase()).filter(|e| ["jpg", "jpeg", "png", "webp"].contains(&e.as_str())).unwrap_or_else(|| "jpg".into());
        let d = dir();
        let _ = std::fs::create_dir_all(&d);
        let f = d.join(format!("wallhaven-{id}.{ext}"));
        let part = d.join(format!("wallhaven-{id}.{ext}.part"));
        let ok = f.is_file() && std::fs::metadata(&f).is_ok_and(|m| m.len() > 0) || {
            let r = crate::net::curl().args(["-fsSL", "--proto", "=https", "--max-time", "180", "-A", "Monolith", "-o"]).arg(&part).arg(&url).status().is_ok_and(|s| s.success());
            if r { std::fs::rename(&part, &f).is_ok() } else { let _ = std::fs::remove_file(&part); false }
        };
        if ok { later.put(&f); LISTED.store(true, std::sync::atomic::Ordering::SeqCst); }
        wh(|w| { w.downloads.insert(id, if ok { "done" } else { "failed" }); });
        redraw();
    });
}

/// the Wallhaven view: the search bar, then the results four across with each one's size and a
/// download button; more come as you scroll to the end
#[allow(clippy::too_many_arguments)]
fn wh_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let mid = 20.0;
    // the bar: the search field, the order, the kinds, sharp on my screen
    let fit_label = "Sharp on my screen";
    let fit_w = 18.0 + 6.0 + p.width(fit_label, 11.0 * s) / s + 24.0;
    // (a narrow picker, a screen at 200 %: the two groups give way first, or the last button was off
    // its edge)
    let k = ((w - 200.0 - fit_w - 30.0) / 630.0).clamp(0.5, 1.0);
    let (sort_w, cats_w) = (360.0 * k, 270.0 * k);
    let field_w = (w - sort_w - cats_w - fit_w - 30.0).max(120.0);
    {
        let typing = st.wh_typing.as_ref();
        let text = typing.cloned().unwrap_or_else(|| st.wh.query.clone());
        if let Some(path) = round_rect(ox * s, 0.0, field_w * s, 40.0 * s, 10.0 * s) {
            fill(pm, &path, t.container);
            if typing.is_some() { stroke(pm, &path, t.accent, 2.0 * s); } else if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); }
        }
        let (shown, col) = if text.is_empty() { ("Search Wallhaven: forest, city at night, minimal…".to_string(), t.sub) } else { (text.clone(), t.text) };
        let room = (field_w - 28.0) * s;
        let mut sh = shown;
        if p.width(&sh, 12.0 * s) > room { if text.is_empty() { while !sh.is_empty() && p.width(&format!("{sh}…"), 12.0 * s) > room { sh.pop(); } sh.push('…'); } else { while !sh.is_empty() && p.width(&format!("…{sh}"), 12.0 * s) > room { sh.remove(0); } sh = format!("…{sh}"); } }
        // (being typed in, all of it showing: its letters arrive one by one, typed.rs. Cut at its
        // start it moves along as a whole, so it's drawn as it is)
        if typing.is_some() {
            let tid = crate::draw::mid("typed-wallhaven", 0);
            let end = p.typed_in(pm, tid, &text, (ox + 14.0) * s, mid * s, 12.0 * s, room, t.text, 0, false) / s;
            let ha = crate::typed::hint(tid, text.is_empty());
            if ha > 0.01 { let hint = if text.is_empty() { sh.clone() } else { "Search Wallhaven…".to_string() }; p.text_k(pm, &hint, (ox + 14.0) * s, mid * s, 12.0 * s, crate::typed::faded(t.sub, ha), 0); }
            if let Some(c) = round_rect((end + 1.0 - ha) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0) { fill(pm, &c, t.accent); }
        } else {
            let end = p.text_k(pm, &sh, (ox + 14.0) * s, mid * s, 12.0 * s, col, 0) / s;
            if typing.is_some() { if let Some(c) = round_rect((if text.is_empty() { ox + 14.0 } else { end + 1.0 }) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0) { fill(pm, &c, t.accent); } }
        }
        hits.push((0.0, 0.0, field_w, 40.0, Hit::WhField));
    }
    let mut x = field_w + 10.0;
    let sorts = ["toplist", "date_added", "views", "random"];
    let sh = match st.hover { Some(Hit::WhSort(i)) => Some(i), _ => None };
    let c = segmented_h(p, pm, t, ox + x, 0.0, sort_w, 40.0, &["Top", "Latest", "Most viewed", "Random"], sorts.iter().position(|x| *x == st.wh.sort), sh, s);
    for i in 0..4 { hits.push((x + 4.0 + i as f32 * c, 0.0, c, 40.0, Hit::WhSort(i))); }
    x += sort_w + 10.0;
    let cats = ["100", "010", "110"];
    let ch_ = match st.hover { Some(Hit::WhCats(i)) => Some(i), _ => None };
    let c2 = segmented_h(p, pm, t, ox + x, 0.0, cats_w, 40.0, &["General", "Anime", "Both"], cats.iter().position(|x| *x == st.wh.cats), ch_, s);
    for i in 0..3 { hits.push((x + 4.0 + i as f32 * c2, 0.0, c2, 40.0, Hit::WhCats(i))); }
    x += cats_w + 10.0;
    if let Some(path) = round_rect((ox + x) * s, 0.0, fit_w * s, 40.0 * s, 10.0 * s) { fill(pm, &path, if st.wh.fit { t.selected } else if st.hover == Some(Hit::WhFit) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, if st.wh.fit { "check" } else { "fit_screen" }, ox + x + 12.0 + 9.0, mid, 18.0, t.text, s, false);
    p.text_k(pm, fit_label, (ox + x + 12.0 + 24.0) * s, mid * s, 11.0 * s, t.text, 0);
    hits.push((x, 0.0, fit_w, 40.0, Hit::WhFit));
    // the results
    let top = 40.0 + 14.0;
    let gh = h - top;
    let now = std::time::Instant::now();
    // (No animations: the spinner and the shimmer stand still; what's loading shows once it's in)
    let still = crate::draw::still();
    let turning = if still { 0.0 } else { st.born.elapsed().as_secs_f32() };
    let spin = (turning * 360.0) % 360.0;
    let shimmer = (turning / 1.4).fract();
    let cw = w / 4.0;
    let chh = cw * 0.62;
    // (the bar stays over the results: whatever scrolls up under it is cut away after, there)
    let keep_rows = ((top * s).round() as usize * pm.width() as usize * 4).min(pm.data_mut().len());
    let keep: Vec<u8> = pm.data_mut()[..keep_rows].to_vec();
    let hits_from = hits.len();
    let mut used: Vec<String> = Vec::new();
    'res: {
        let g = WH.lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = g.as_ref() else { break 'res };
        let mut anim = !still && (d.phase == "loading" || d.phase == "more" || d.downloads.values().any(|x| *x == "loading"));
        if d.items.is_empty() {
            if d.phase == "loading" || d.phase == "idle" {
                // (cards waiting, shimmering, and the spinner over them)
                for n in 0..((gh / chh).ceil() as usize * 4).min(16) {
                    let (x, y) = (ox + (n % 4) as f32 * cw + 6.0, top + (n / 4) as f32 * chh + 6.0);
                    if y > h { break; }
                    skeleton(pm, t, &mut st.skel, x, y, cw - 12.0, chh - 12.0, shimmer, n, s);
                }
                spinner(pm, t.accent, ox + w / 2.0, top + gh / 2.0 - 18.0, 30.0, spin, s);
                let lw = p.width_k("Searching Wallhaven…", 13.0 * s, 5) / s;
                if let Some(bp) = round_rect((ox + w / 2.0 - lw / 2.0 - 14.0) * s, (top + gh / 2.0 + 8.0) * s, (lw + 28.0) * s, 30.0 * s, 15.0 * s) { fill(pm, &bp, fade(t.frame, 0.9)); }
                p.text_k(pm, "Searching Wallhaven…", (ox + w / 2.0 - lw / 2.0) * s, (top + gh / 2.0 + 23.0) * s, 13.0 * s, t.text, 5);
                drop(g);
                st.wh_anim = !still;
                break 'res;
            }
            let (icon, title, sub) = match d.phase {
                "error" if crate::net::off() => ("cloud_off", crate::net::OFF, crate::net::AGAIN.into()),
                "error" => ("cloud_off", "Wallhaven didn't answer", d.error.clone()),
                _ => ("image_search", "Nothing found", if st.wh.fit { "Try other words, or turn off \"Sharp on my screen\" to see smaller pictures too.".into() } else { "Try other words.".into() }),
            };
            drop(g);
            empty(p, pm, t, ox, w, h + top, icon, title, &sub, s);
            if title == "Wallhaven didn't answer" {
                let bw = crate::prefs::button_w(p, "Try again", "refresh", s);
                let by = (h + top) / 2.0 + 120.0;
                crate::prefs::button(p, pm, ox + (w - bw) / 2.0, by, bw, "Try again", "refresh", t.accent, t.on_accent, (st.hover == Some(Hit::WhRetry)) as u8 as f32, 0.0, s);
                hits.push(((w - bw) / 2.0, by - 20.0, bw, 40.0, Hit::WhRetry));
            }
            st.wh_anim = false;
            break 'res;
        }
        let rows = d.items.len().div_ceil(4);
        let foot = if d.phase == "more" { 60.0 } else { 10.0 };
        let max = (rows as f32 * chh + foot - gh).max(0.0);
        st.wh_scroll_to = st.wh_scroll_to.clamp(0.0, max);
        st.wh_scroll = glided(&mut st.wh_glide, st.wh_scroll, st.wh_scroll_to, st.jump);
        let sc = st.wh_scroll;
        st.wh_more = d.phase == "done" && !d.stale && d.page < d.last && sc + gh > rows as f32 * chh - chh * 1.5;
        let first = ((sc / chh).floor().max(0.0) as usize) * 4;
        let last = ((((sc + gh) / chh).ceil() as usize + 1) * 4).min(d.items.len());
        // (animations off: there at once. At 0.05 each card took 8 s to come in)
        let speed = if crate::draw::animations_on() { crate::draw::anim_speed() } else { 1e6 };
        // (cards made for about a millisecond and a half a frame at most: a long way scrolled at once
        // doesn't stop it, the rest come on the next frames)
        let mut make_ms = 0.0;
        for n in first..last {
            let it = &d.items[n];
            // (each one rises in as it first shows, one after another; its picture fades in as it comes)
            let born = *st.wh_seen.entry(it.id.clone()).or_insert_with(|| now + std::time::Duration::from_millis(if crate::draw::animations_on() { ((n % 12) as u64 * 35).min(400) } else { 0 }));
            let e = if now < born { 0.0 } else { (now.duration_since(born).as_secs_f32() * speed / 0.38).min(1.0) };
            let e = 1.0 - (1.0 - e).powi(3);
            let (gx, gy) = ((n % 4) as f32 * cw, top + (n / 4) as f32 * chh - sc);
            let (x, y, ww, hh) = (gx + 6.0, gy + 6.0 + 18.0 * (1.0 - e), cw - 12.0, chh - 12.0);
            if gy + chh < top { continue; }
            if e < 1.0 { anim = true; }
            if e <= 0.0 { hits.push((gx, gy, cw, chh, Hit::WhGet(n))); continue; }
            let r = (hh / 2.0).min(22.0);
            let hov = st.hover == Some(Hit::WhGet(n));
            let thumb = d.thumbs.get(&it.id);
            let te = thumb.filter(|x| x.0.is_some()).map_or(0.0, |x| (now.duration_since(x.1).as_secs_f32() * speed / 0.3).min(1.0));
            // (one that couldn't be had isn't waited for: the picker drew without end)
            let gone = thumb.is_some_and(|x| x.0.is_none());
            if te < 1.0 && !gone && (!still || thumb.is_some()) { anim = true; }
            let key = format!("{}|{}x{}", it.id, (ww * s) as u32, (hh * s) as u32);
            let made_now = st.wh_tiles.contains_key(&key);
            if te < 1.0 || !made_now { skeleton_op(pm, t, &mut st.skel, ox + x, y, ww, hh, shimmer, n, e, s); }
            if let Some(pic) = thumb.and_then(|x| x.0.as_ref()) {
                if !made_now && make_ms < 1.5 {
                    let mk = std::time::Instant::now();
                    if let Some(mut tp) = Pixmap::new((ww * s).round() as u32, (hh * s).round() as u32) {
                        let (tw, th) = (tp.width() as f32, tp.height() as f32);
                        card(&mut tp.as_mut(), t, Some(pic), 0.0, 0.0, tw, th, r * s, false);
                        // (its size, bottom left: made with the card, once)
                        let res = it.res.replace('x', " × ");
                        let rw = p.width(&res, 10.0 * s) / s + 16.0;
                        if let Some(bp) = round_rect(10.0 * s, (hh - 10.0 - 24.0) * s, rw * s, 24.0 * s, 10.0 * s) { fill(&mut tp.as_mut(), &bp, Color::from_rgba8(0, 0, 0, 140)); }
                        p.text_k(&mut tp.as_mut(), &res, 18.0 * s, (hh - 10.0 - 12.0) * s, 10.0 * s, Color::WHITE, 0);
                        st.wh_tiles.insert(key.clone(), Tile::new(tp));
                    }
                    make_ms += mk.elapsed().as_secs_f64() * 1e3;
                }
                if let Some(tp) = st.wh_tiles.get(&key) { blit_tile(pm, tp, ((ox + x) * s).round() as i32, (y * s).round() as i32, e * te); } else { anim = true; }
            }
            used.push(key);
            if hov { if let Some(path) = round_rect((ox + x) * s + 1.0, y * s + 1.0, ww * s - 2.0, hh * s - 2.0, r * s - 1.0) { stroke(pm, &path, fade(t.accent, 0.9), 2.0 * s); } }
            // (the download button, bottom right)
            let state = d.downloads.get(&it.id).copied().unwrap_or("");
            let (bx, by) = (x + ww - 8.0 - 40.0, y + hh - 8.0 - 40.0);
            let fillc = match state { "done" => t.accent, "failed" => p.colors.m("error", (255, 180, 171), 1.0), _ => if hov { t.accent } else { Color::from_rgba8(0, 0, 0, 153) } };
            if let Some(bp) = round_rect((ox + bx) * s, by * s, 40.0 * s, 40.0 * s, 12.0 * s) { fill(pm, &bp, fade(fillc, e)); }
            let ink = if state == "done" || (hov && state.is_empty()) { t.on_accent } else { Color::WHITE };
            if state == "loading" { spinner(pm, fade(Color::WHITE, e), ox + bx + 20.0, by + 20.0, 18.0, spin, s); }
            else { crate::cc::glyph_f(p, pm, match state { "done" => "check", "failed" => "refresh", _ => "download" }, ox + bx + 20.0, by + 20.0, 22.0, fade(ink, e), s, false); }
            hits.push((gx, gy, cw, chh, Hit::WhGet(n)));
        }
        if d.phase == "more" { spinner(pm, t.accent, ox + w / 2.0, top + rows as f32 * chh - sc + 30.0, 24.0, spin, s); }
        if d.stale || d.phase == "loading" {
            // (old results up while new ones come: a small spinner by the search)
            spinner(pm, t.accent, ox + w - 14.0, top - 7.0 - 14.0 + 7.0, 12.0, spin, s);
            anim |= !still;
        }
        drop(g);
        st.wh_anim = anim;
    }
    pm.data_mut()[..keep_rows].copy_from_slice(&keep);
    for hh in hits[hits_from..].iter_mut() { let b = hh.1 + hh.3; hh.1 = hh.1.max(top); hh.3 = (b - hh.1).max(0.0); }
    let_go_tiles(st, &used);
}

/// the cards made, let go of once there are many, all but the ones in view (the ones in view
/// would have to be made again on the next frame, all at once)
fn let_go_tiles(st: &mut State, used: &[String]) {
    if st.wh_tiles.len() > 64 { st.wh_tiles.retain(|k, _| used.contains(k)); }
}

/// a row of chips that wrap (the Workshop's filters): each one's hit made by `hit`; the height used
#[allow(clippy::too_many_arguments)]
fn chips(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, ox: f32, x: f32, y: f32, w: f32, opts: &[&str], on: &dyn Fn(usize) -> bool, hover: Option<Hit>, hit: &dyn Fn(usize) -> Hit, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let (ch, gap) = (30.0, 6.0);
    let (mut cx, mut cy) = (x, y);
    for (i, o) in opts.iter().enumerate() {
        let sel = on(i);
        let cw = p.width(o, 11.0 * s) / s + 28.0 + if sel { 18.0 } else { 0.0 };
        if cx + cw > x + w && cx > x { cx = x; cy += ch + gap; }
        let h = hover == Some(hit(i));
        if let Some(path) = round_rect((ox + cx) * s, cy * s, cw * s, ch * s, 15.0 * s) {
            fill(pm, &path, if sel { t.accent } else if h { t.high } else { t.container });
            if !sel && t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); }
        }
        let ink = if sel { t.on_accent } else { t.text };
        let mut tx = cx + 14.0;
        if sel { crate::cc::glyph_f(p, pm, "check", ox + tx + 7.0, cy + ch / 2.0, 15.0, ink, s, false); tx += 18.0; }
        p.text_k(pm, o, (ox + tx) * s, (cy + ch / 2.0) * s, 11.0 * s, ink, if sel { 5 } else { 0 });
        hits.push((cx, cy, cw, ch, hit(i)));
        cx += cw + gap;
    }
    cy + ch - y
}

/// `text` cut with "…" to fit `room` (physical px): the longest start that fits, found by halving
fn fit_text(p: &mut Painter, text: &str, size: f32, weight: u8, room: f32) -> String {
    if p.width_k(text, size, weight) <= room { return text.to_string(); }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if p.width_k(&format!("{}…", &text[..ends.get(mid).copied().unwrap_or(text.len())]), size, weight) <= room { lo = mid; } else { hi = mid - 1; }
    }
    format!("{}…", &text[..ends.get(lo).copied().unwrap_or(text.len())])
}

fn short_num(n: u64) -> String { if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else if n >= 10_000 { format!("{}k", n / 1000) } else if n >= 1000 { format!("{:.1}k", n as f64 / 1e3) } else { n.to_string() } }
fn short_size(b: u64) -> String { if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else if b >= 1 << 20 { format!("{} MB", b >> 20) } else if b > 0 { format!("{} KB", (b >> 10).max(1)) } else { String::new() } }

/// the Steam Workshop view: the search bar (words, order, the Filters button), the filters when
/// shown, then Wallpaper Engine's video wallpapers four across with their titles, sizes and
/// subscribers; more come as you scroll to the end. A card: on as the wallpaper when Steam has it,
/// else its page in Steam to subscribe
#[allow(clippy::too_many_arguments)]
fn ws_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    if !st.ws_warn {
        ws_body(p, pm, t, st, ox, w, h, s, hits);
        if st.side == 2 { let k = st.side_k.now(); side_layer(pm, k, st.side_k.goal() > 0.5, s, ox + w - 340.0f32.min(w * 0.6), (48.0, 0.0), hits, |pm, hits| res_panel(p, pm, t, st, ox, w, h, s, hits)); }
        return;
    }
    // (Wallpaper Engine not installed: the notice alone, nothing of the Workshop under it)
    if let Some(path) = round_rect(ox * s, 0.0, w * s, h * s, 16.0 * s) { fill(pm, &path, fade(t.frame, 0.82)); }
    // (the last hit that fits wins: this one first, under the notice's buttons)
    hits.push((0.0, 0.0, w, h, Hit::Panel));
    let (cw, ch) = (640.0_f32.min(w - 40.0), 250.0);
    let (cx, cy) = (ox + (w - cw) / 2.0, (h - ch) / 2.0);
    if let Some(path) = round_rect(cx * s, cy * s, cw * s, ch * s, 24.0 * s) { fill(pm, &path, t.container); stroke(pm, &path, fade(t.accent, 0.6), 1.5 * s); }
    crate::cc::glyph_f(p, pm, "warning", cx + 28.0 + 14.0, cy + 40.0, 28.0, t.accent, s, true);
    p.text_k(pm, "You need Wallpaper Engine for this", (cx + 70.0) * s, (cy + 40.0) * s, 17.0 * s, t.text, 5);
    let lines = ["The Workshop's wallpapers are made for Wallpaper Engine, a paid app", "on Steam, and Steam only downloads them for people who own it and", "have it installed. Install it in Steam and this opens; it never has", "to run: Monolith plays its video wallpapers itself."];
    for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, (cx + 28.0) * s, (cy + 88.0 + i as f32 * 22.0) * s, 12.0 * s, t.sub, 0); }
    let by = cy + ch - 28.0 - 20.0;
    let hv = st.hover;
    let b1 = crate::prefs::button_w(p, "Get it on Steam", "open_in_new", s);
    crate::prefs::button(p, pm, cx + 28.0, by, b1, "Get it on Steam", "open_in_new", t.accent, t.on_accent, (hv == Some(Hit::WsInstall)) as u8 as f32, 0.0, s);
    hits.push((cx + 28.0 - ox, by - 20.0, b1, 40.0, Hit::WsInstall));
    let b2 = crate::prefs::button_w(p, "Back", "arrow_back", s);
    crate::prefs::button(p, pm, cx + 28.0 + b1 + 10.0, by, b2, "Back", "arrow_back", t.highest, t.text, (hv == Some(Hit::WsWarnOk)) as u8 as f32, 0.0, s);
    hits.push((cx + 28.0 + b1 + 10.0 - ox, by - 20.0, b2, 40.0, Hit::WsWarnOk));
}

#[allow(clippy::too_many_arguments)]
fn ws_body(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::wengine::{AGES, DAYS, GENRES, MISC, SORTS};
    let mid = 20.0;
    let nf = st.ws_q.filters_on();
    let f_label = if nf > 0 { crate::i18n::trf("Filters · {}", &[&(nf)]) } else { "Filters".to_string() };
    let f_w = 18.0 + 6.0 + p.width(&f_label, 11.0 * s) / s + 26.0;
    let sort_w = (w - 200.0 - f_w - 40.0 - 30.0).clamp(300.0, 560.0);
    let field_w = (w - sort_w - f_w - 40.0 - 30.0).max(120.0);
    {
        let typing = st.wh_typing.as_ref();
        let text = typing.cloned().unwrap_or_else(|| st.ws_q.query.clone());
        if let Some(path) = round_rect(ox * s, 0.0, field_w * s, 40.0 * s, 10.0 * s) {
            fill(pm, &path, t.container);
            if typing.is_some() { stroke(pm, &path, t.accent, 2.0 * s); } else if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); }
        }
        let (shown, col) = if text.is_empty() { ("Search the Workshop: rain, city, anime, space…".to_string(), t.sub) } else { (text.clone(), t.text) };
        let room = (field_w - 28.0) * s;
        let mut sh = shown;
        if p.width(&sh, 12.0 * s) > room { if text.is_empty() { while !sh.is_empty() && p.width(&format!("{sh}…"), 12.0 * s) > room { sh.pop(); } sh.push('…'); } else { while !sh.is_empty() && p.width(&format!("…{sh}"), 12.0 * s) > room { sh.remove(0); } sh = format!("…{sh}"); } }
        if typing.is_some() {
            let tid = crate::draw::mid("typed-workshop", 0);
            let end = p.typed_in(pm, tid, &text, (ox + 14.0) * s, mid * s, 12.0 * s, room, t.text, 0, false) / s;
            let ha = crate::typed::hint(tid, text.is_empty());
            if ha > 0.01 { let hint = if text.is_empty() { sh.clone() } else { "Search the Workshop…".to_string() }; p.text_k(pm, &hint, (ox + 14.0) * s, mid * s, 12.0 * s, crate::typed::faded(t.sub, ha), 0); }
            if let Some(c) = round_rect((end + 1.0 - ha) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0) { fill(pm, &c, t.accent); }
        } else {
            let end = p.text_k(pm, &sh, (ox + 14.0) * s, mid * s, 12.0 * s, col, 0) / s;
            if typing.is_some() { if let Some(c) = round_rect((if text.is_empty() { ox + 14.0 } else { end + 1.0 }) * s, (mid - 9.0) * s, 1.5 * s, 18.0 * s, 0.0) { fill(pm, &c, t.accent); } }
        }
        hits.push((0.0, 0.0, field_w, 40.0, Hit::WhField));
    }
    let mut x = field_w + 10.0;
    let names: Vec<&str> = SORTS.iter().map(|x| x.1).collect();
    let sh = match st.hover { Some(Hit::WsSort(i)) => Some(i), _ => None };
    let c = segmented_h(p, pm, t, ox + x, 0.0, sort_w, 40.0, &names, SORTS.iter().position(|x| x.0 == st.ws_q.sort), sh, s);
    for i in 0..SORTS.len() { hits.push((x + 4.0 + i as f32 * c, 0.0, c, 40.0, Hit::WsSort(i))); }
    x += sort_w + 10.0;
    if let Some(path) = round_rect((ox + x) * s, 0.0, f_w * s, 40.0 * s, 10.0 * s) { fill(pm, &path, if st.ws_filters || nf > 0 { t.selected } else if st.hover == Some(Hit::WsFilters) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, if st.ws_filters { "close" } else { "filter_alt" }, ox + x + 12.0 + 9.0, mid, 18.0, t.text, s, false);
    p.text_k(pm, &f_label, (ox + x + 12.0 + 24.0) * s, mid * s, 11.0 * s, t.text, if nf > 0 { 5 } else { 0 });
    hits.push((x, 0.0, f_w, 40.0, Hit::WsFilters));
    // (how they play: frame rate, quality, sound… in Settings)
    x += f_w + 10.0;
    if let Some(path) = round_rect((ox + x) * s, 0.0, 40.0 * s, 40.0 * s, 10.0 * s) { fill(pm, &path, if st.side_on(2) || !st.ws_q.res.is_empty() { t.selected } else if st.hover == Some(Hit::WsSettings) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, "settings", ox + x + 20.0, mid, 20.0, t.text, s, false);
    hits.push((x, 0.0, 40.0, 40.0, Hit::WsSettings));
    let mut top = 40.0 + 14.0;
    // (Wallpaper Engine not installed: Steam won't download what's subscribed to)
    let (installed, steam) = crate::wengine::ws(|d| (d.installed, d.steam));
    if !installed {
        let msg = if steam { "Install Wallpaper Engine in Steam so Steam can download what you subscribe to. It never has to run." } else { "These are downloaded by Steam: install Steam, then Wallpaper Engine in it. It never has to run." };
        if let Some(path) = round_rect(ox * s, top * s, w * s, 44.0 * s, 12.0 * s) { fill(pm, &path, t.high); }
        crate::cc::glyph_f(p, pm, "info", ox + 14.0 + 10.0, top + 22.0, 20.0, t.accent, s, false);
        p.text_k(pm, msg, (ox + 44.0) * s, (top + 22.0) * s, 11.5 * s, t.text, 0);
        let bw = crate::prefs::button_w(p, "Get it in Steam", "open_in_new", s);
        crate::prefs::button(p, pm, ox + w - bw - 6.0, top + 22.0, bw, "Get it in Steam", "open_in_new", t.accent, t.on_accent, (st.hover == Some(Hit::WsInstall)) as u8 as f32, 0.0, s);
        hits.push((w - bw - 6.0, top + 2.0, bw, 40.0, Hit::WsInstall));
        top += 44.0 + 12.0;
    }
    // the filters, over the results
    if st.ws_filters {
        let lab = 130.0;
        let cw = w - lab - 10.0;
        let mut y = top + 4.0;
        let hv = st.hover;
        let row = |p: &mut Painter, pm: &mut PixmapMut, y: f32, name: &str, sub: &str| {
            p.text_k(pm, name, (ox + 4.0) * s, (y + 15.0) * s, 12.0 * s, t.text, 5);
            if !sub.is_empty() { p.text_k(pm, sub, (ox + 4.0) * s, (y + 31.0) * s, 10.0 * s, t.sub, 0); }
        };
        let q = st.ws_q.clone();
        let popular = q.sort == "trend";
        row(p, pm, y, "Time range", if popular { "for Popular" } else { "Popular only" });
        let days: Vec<&str> = DAYS.iter().map(|d| d.1).collect();
        y += chips(p, pm, t, ox, lab, y, cw, &days, &|i| popular && DAYS[i].0 == q.days, hv, &Hit::WsDays, s, hits) + 18.0;
        row(p, pm, y, "Age rating", "");
        y += chips(p, pm, t, ox, lab, y, cw, AGES, &|i| AGES[i] == q.age, hv, &Hit::WsAge, s, hits) + 18.0;
        row(p, pm, y, "Genres", "only these: none picked, any");
        y += chips(p, pm, t, ox, lab, y, cw, GENRES, &|i| q.genres.iter().any(|g| g == GENRES[i]), hv, &Hit::WsGenre, s, hits) + 18.0;
        row(p, pm, y, "Other", "all picked must match");
        y += chips(p, pm, t, ox, lab, y, cw, MISC, &|i| q.misc.iter().any(|g| g == MISC[i]), hv, &Hit::WsMisc, s, hits) + 22.0;
        let bw = crate::prefs::button_w(p, "Clear filters", "restart_alt", s);
        crate::prefs::button(p, pm, ox + lab, y + 20.0, bw, "Clear filters", "restart_alt", t.highest, t.text, (hv == Some(Hit::WsReset)) as u8 as f32, 0.0, s);
        hits.push((lab, y, bw, 40.0, Hit::WsReset));
        let bw2 = crate::prefs::button_w(p, "Show results", "check", s);
        crate::prefs::button(p, pm, ox + lab + bw + 10.0, y + 20.0, bw2, "Show results", "check", t.accent, t.on_accent, (hv == Some(Hit::WsFilters)) as u8 as f32, 0.0, s);
        hits.push((lab + bw + 10.0, y, bw2, 40.0, Hit::WsFilters));
        p.text_k(pm, "Only video wallpapers are shown: scenes and web wallpapers only play in Wallpaper Engine itself.", (ox + lab) * s, (y + 62.0) * s, 10.5 * s, t.sub, 0);
        st.wh_anim = false;
        return;
    }
    // the results
    let gh = h - top;
    let now = std::time::Instant::now();
    // (No animations: the spinner and the shimmer stand still; what's loading shows once it's in)
    let still = crate::draw::still();
    let turning = if still { 0.0 } else { st.born.elapsed().as_secs_f32() };
    let spin = (turning * 360.0) % 360.0;
    let shimmer = (turning / 1.4).fract();
    let cw = w / 4.0;
    let chh = cw * 0.62;
    // (the bar stays over the results: whatever scrolls up under it is cut away after, there)
    let keep_rows = ((top * s).round() as usize * pm.width() as usize * 4).min(pm.data_mut().len());
    let keep: Vec<u8> = pm.data_mut()[..keep_rows].to_vec();
    let hits_from = hits.len();
    let mut stale_spin = false;
    let mut used: Vec<String> = Vec::new();
    'res: {
        let g = crate::wengine::WS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = g.as_ref() else { break 'res };
        let mut anim = !still && (d.phase == "loading" || d.phase == "more" || !d.pending.is_empty());
        if d.items.is_empty() {
            if d.phase == "loading" || d.phase == "idle" {
                for n in 0..((gh / chh).ceil() as usize * 4).min(16) {
                    let (x, y) = (ox + (n % 4) as f32 * cw + 6.0, top + (n / 4) as f32 * chh + 6.0);
                    if y > h { break; }
                    skeleton(pm, t, &mut st.skel, x, y, cw - 12.0, chh - 12.0, shimmer, n, s);
                }
                spinner(pm, t.accent, ox + w / 2.0, top + gh / 2.0 - 18.0, 30.0, spin, s);
                let lw = p.width_k("Searching the Workshop…", 13.0 * s, 5) / s;
                if let Some(bp) = round_rect((ox + w / 2.0 - lw / 2.0 - 14.0) * s, (top + gh / 2.0 + 8.0) * s, (lw + 28.0) * s, 30.0 * s, 15.0 * s) { fill(pm, &bp, fade(t.frame, 0.9)); }
                p.text_k(pm, "Searching the Workshop…", (ox + w / 2.0 - lw / 2.0) * s, (top + gh / 2.0 + 23.0) * s, 13.0 * s, t.text, 5);
                drop(g);
                st.wh_anim = !still;
                break 'res;
            }
            let err = d.phase == "error";
            let err = err && !crate::net::off();
            let (icon, title, sub) = if d.phase == "error" && !err { ("cloud_off", crate::net::OFF, crate::net::AGAIN.to_string()) } else if err { ("cloud_off", "The Workshop didn't answer", d.error.clone()) } else { ("image_search", "Nothing found", if st.ws_q.filters_on() > 0 { "Try other words, or fewer filters.".to_string() } else { "Try other words.".to_string() }) };
            drop(g);
            empty(p, pm, t, ox, w, h + top, icon, title, &sub, s);
            if err {
                let bw = crate::prefs::button_w(p, "Try again", "refresh", s);
                let by = (h + top) / 2.0 + 120.0;
                crate::prefs::button(p, pm, ox + (w - bw) / 2.0, by, bw, "Try again", "refresh", t.accent, t.on_accent, (st.hover == Some(Hit::WsRetry)) as u8 as f32, 0.0, s);
                hits.push(((w - bw) / 2.0, by - 20.0, bw, 40.0, Hit::WsRetry));
            }
            st.wh_anim = false;
            break 'res;
        }
        let rows = d.items.len().div_ceil(4);
        let foot = if d.phase == "more" { 60.0 } else { 10.0 };
        let max = (rows as f32 * chh + foot - gh).max(0.0);
        st.wh_scroll_to = st.wh_scroll_to.clamp(0.0, max);
        st.wh_scroll = glided(&mut st.wh_glide, st.wh_scroll, st.wh_scroll_to, st.jump);
        let sc = st.wh_scroll;
        st.wh_more = d.phase == "done" && !d.stale && d.page < d.last && sc + gh > rows as f32 * chh - chh * 1.5;
        let first = ((sc / chh).floor().max(0.0) as usize) * 4;
        let last = ((((sc + gh) / chh).ceil() as usize + 1) * 4).min(d.items.len());
        // (animations off: there at once. At 0.05 each card took 8 s to come in)
        let speed = if crate::draw::animations_on() { crate::draw::anim_speed() } else { 1e6 };
        let current = crate::settings::get("wallpaper.path").as_str().unwrap_or_default().to_string();
        let mut make_ms = 0.0;
        for n in first..last {
            let it = &d.items[n];
            let key_id = format!("ws:{}", it.id);
            let born = *st.wh_seen.entry(key_id.clone()).or_insert_with(|| now + std::time::Duration::from_millis(if crate::draw::animations_on() { ((n % 12) as u64 * 35).min(400) } else { 0 }));
            let e = if now < born { 0.0 } else { (now.duration_since(born).as_secs_f32() * speed / 0.38).min(1.0) };
            let e = 1.0 - (1.0 - e).powi(3);
            let (gx, gy) = ((n % 4) as f32 * cw, top + (n / 4) as f32 * chh - sc);
            let (x, y, ww, hh) = (gx + 6.0, gy + 6.0 + 18.0 * (1.0 - e), cw - 12.0, chh - 12.0);
            if gy + chh < top { continue; }
            if e < 1.0 { anim = true; }
            if e <= 0.0 { hits.push((gx, gy, cw, chh, Hit::WsGet(n))); continue; }
            let r = (hh / 2.0).min(22.0);
            let hov = st.hover == Some(Hit::WsGet(n));
            let thumb = d.thumbs.get(&it.id);
            let te = thumb.map_or(0.0, |x| (now.duration_since(x.1).as_secs_f32() * speed / 0.3).min(1.0));
            let gone = thumb.is_some_and(|x| x.0.is_none());
            if te < 1.0 && !gone && (!still || thumb.is_some()) { anim = true; }
            let key = format!("{key_id}|{}x{}", (ww * s) as u32, (hh * s) as u32);
            if !p.waiting() && st.wh_tiles.get(&key).is_some_and(|t| t.wait) { st.wh_tiles.remove(&key); }
            let made_now = st.wh_tiles.contains_key(&key);
            if !made_now || te < 1.0 { skeleton_op(pm, t, &mut st.skel, ox + x, y, ww, hh, shimmer, n, e, s); }
            if thumb.is_some() && !made_now && make_ms < 1.5 {
                let mk = std::time::Instant::now();
                if let Some(mut tp) = Pixmap::new((ww * s).round() as u32, (hh * s).round() as u32) {
                    let (tw, th) = (tp.width() as f32, tp.height() as f32);
                    let pic = thumb.and_then(|x| x.0.as_ref());
                    card(&mut tp.as_mut(), t, pic, 0.0, 0.0, tw, th, r * s, false);
                    if pic.is_none() { crate::cc::glyph_f(p, &mut tp.as_mut(), "movie", tw / s / 2.0, th / s / 2.0, 40.0, t.faint, s, false); }
                    // (a dark fall at the bottom for the title)
                    if let Some(path_) = round_rect(0.0, th * 0.5, tw, th * 0.5, 0.0) {
                        let mut paint = tiny_skia::Paint::default();
                        paint.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, th * 0.5), tiny_skia::Point::from_xy(0.0, th), vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 170))], tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(paint.shader);
                        let mut cm = tiny_skia::Mask::new(tp.width(), tp.height());
                        if let (Some(m), Some(rp)) = (&mut cm, round_rect(0.0, 0.0, tw, th, r * s)) { m.fill_path(&rp, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                        tp.fill_path(&path_, &paint, tiny_skia::FillRule::Winding, Transform::identity(), cm.as_ref());
                    }
                    // (title and what it is, bottom left: made with the card, once; cut to fit by
                    // halving the guesses, not a letter at a time)
                    let room = (ww - 24.0 - 48.0) * s;
                    let nm = fit_text(p, &crate::i18n::theirs(&it.title), 11.5 * s, 5, room);
                    p.text_k(&mut tp.as_mut(), &nm, 14.0 * s, (hh - 34.0) * s, 11.5 * s, Color::WHITE, 5);
                    let meta: Vec<String> = [it.res.clone(), short_size(it.size), if it.subs > 0 { format!("{} subscribers", short_num(it.subs)) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect();
                    let meta = fit_text(p, &meta.join("  ·  "), 10.0 * s, 0, room);
                    p.text_k(&mut tp.as_mut(), &meta, 14.0 * s, (hh - 16.0) * s, 10.0 * s, Color::from_rgba8(255, 255, 255, 190), 0);
                    let wait = p.waits_for(&nm) || p.waits_for(&meta);
                    st.wh_tiles.insert(key.clone(), Tile::waiting(tp, wait));
                }
                make_ms += mk.elapsed().as_secs_f64() * 1e3;
            }
            if let Some(tp) = st.wh_tiles.get(&key) { blit_tile(pm, tp, ((ox + x) * s).round() as i32, (y * s).round() as i32, e * te); } else if thumb.is_some() { anim = true; }
            used.push(key);
            let local = d.local.contains(&it.id);
            let using = local && !current.is_empty() && current.contains(&format!("/431960/{}/", it.id));
            if hov || using { if let Some(path) = round_rect((ox + x) * s + 1.0, y * s + 1.0, ww * s - 2.0, hh * s - 2.0, r * s - 1.0) { stroke(pm, &path, fade(t.accent, if using { 1.0 } else { 0.9 }), 2.0 * s); } }
            let pending = d.pending.contains_key(&it.id);
            let (bx, by) = (x + ww - 8.0 - 40.0, y + hh - 8.0 - 40.0);
            let fillc = if local { t.accent } else if hov { t.accent } else { Color::from_rgba8(0, 0, 0, 153) };
            if let Some(bp) = round_rect((ox + bx) * s, by * s, 40.0 * s, 40.0 * s, 12.0 * s) { fill(pm, &bp, fade(fillc, e)); }
            let ink = if local || hov { t.on_accent } else { Color::WHITE };
            if pending { spinner(pm, fade(Color::WHITE, e), ox + bx + 20.0, by + 20.0, 18.0, spin, s); }
            else { crate::cc::glyph_f(p, pm, if using { "check" } else if local { "wallpaper" } else { "add" }, ox + bx + 20.0, by + 20.0, 22.0, fade(ink, e), s, false); }
            // (on the card: what pressing it does)
            if hov && !pending {
                let tip = if local { if using { "Your wallpaper" } else { "Set as wallpaper" } } else { "Subscribe in Steam" };
                let tw2 = p.width_k(tip, 10.5 * s, 5) / s + 20.0;
                if let Some(bp) = round_rect((ox + x + 10.0) * s, (y + 10.0) * s, tw2 * s, 24.0 * s, 12.0 * s) { fill(pm, &bp, Color::from_rgba8(0, 0, 0, 170)); }
                p.text_k(pm, tip, (ox + x + 20.0) * s, (y + 22.0) * s, 10.5 * s, Color::WHITE, 5);
            } else if pending {
                let tip = "Waiting for Steam…";
                let tw2 = p.width_k(tip, 10.5 * s, 5) / s + 20.0;
                if let Some(bp) = round_rect((ox + x + 10.0) * s, (y + 10.0) * s, tw2 * s, 24.0 * s, 12.0 * s) { fill(pm, &bp, Color::from_rgba8(0, 0, 0, 170)); }
                p.text_k(pm, tip, (ox + x + 20.0) * s, (y + 22.0) * s, 10.5 * s, Color::WHITE, 5);
            }
            hits.push((gx, gy, cw, chh, Hit::WsGet(n)));
        }
        if d.phase == "more" { spinner(pm, t.accent, ox + w / 2.0, top + rows as f32 * chh - sc + 30.0, 24.0, spin, s); }
        if d.stale || d.phase == "loading" { stale_spin = true; anim |= !still; }
        drop(g);
        st.wh_anim = anim;
    }
    pm.data_mut()[..keep_rows].copy_from_slice(&keep);
    for hh in hits[hits_from..].iter_mut() { let b = hh.1 + hh.3; hh.1 = hh.1.max(top); hh.3 = (b - hh.1).max(0.0); }
    if stale_spin { spinner(pm, t.accent, ox + w - 14.0, top - 14.0, 12.0, spin, s); }
    let_go_tiles(st, &used);
}

/// a turning arc (the loading mark), `d` across, `deg` round
fn spinner(pm: &mut PixmapMut, c: Color, cx: f32, cy: f32, d: f32, deg: f32, s: f32) {
    let r = d / 2.0 * s;
    let mut pb = tiny_skia::PathBuilder::new();
    let steps = 40;
    for i in 0..=steps {
        let a = (deg + i as f32 / steps as f32 * 270.0).to_radians();
        let (x, y) = (cx * s + r * a.cos(), cy * s + r * a.sin());
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: (d * 0.12).max(2.0) * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
    }
}

/// a card waiting for its picture: the container's colour with a soft light sweeping across
/// (both drawn once and copied: a gradient filled each frame cost 11 ms)
#[allow(clippy::too_many_arguments)]
fn skeleton(pm: &mut PixmapMut, t: &Tones, cache: &mut Option<(u32, u32, Pixmap, Pixmap)>, x: f32, y: f32, w: f32, h: f32, phase: f32, n: usize, s: f32) { skeleton_op(pm, t, cache, x, y, w, h, phase, n, 1.0, s); }
#[allow(clippy::too_many_arguments)]
fn skeleton_op(pm: &mut PixmapMut, t: &Tones, cache: &mut Option<(u32, u32, Pixmap, Pixmap)>, x: f32, y: f32, w: f32, h: f32, phase: f32, n: usize, op: f32, s: f32) {
    let r = (h / 2.0).min(22.0);
    let (pw, ph) = ((w * s).round() as u32, (h * s).round() as u32);
    if cache.as_ref().is_none_or(|c| c.0 != pw || c.1 != ph) {
        let (Some(mut base), Some(mut band)) = (Pixmap::new(pw.max(1), ph.max(1)), Pixmap::new(((w * 0.9 * s).round() as u32).max(1), ph.max(1))) else { return };
        if let Some(path) = round_rect(0.0, 0.0, pw as f32, ph as f32, r * s) { fill(&mut base.as_mut(), &path, t.container); }
        let bw = band.width() as f32;
        if let (Some(shader), Some(rect)) = (tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, 0.0), tiny_skia::Point::from_xy(bw, 0.0),
            vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba(1.0, 1.0, 1.0, 0.0).unwrap()), tiny_skia::GradientStop::new(0.5, fade(t.text, 0.07)), tiny_skia::GradientStop::new(1.0, Color::from_rgba(1.0, 1.0, 1.0, 0.0).unwrap())],
            tiny_skia::SpreadMode::Pad, Transform::identity()), tiny_skia::Rect::from_xywh(0.0, 0.0, bw, ph as f32)) {
            let mut paint = tiny_skia::Paint::default();
            paint.shader = shader;
            band.fill_rect(rect, &paint, Transform::identity(), None);
        }
        *cache = Some((pw, ph, base, band));
    }
    let Some((_, _, base, band)) = cache.as_ref() else { return };
    let (dx, dy) = ((x * s).round() as i32, (y * s).round() as i32);
    blit(pm, base, dx, dy, op, (0, i32::MAX));
    // (the sweep, a little later for each card along; kept off the round corners)
    let ph_ = (phase + (n % 4) as f32 * 0.08 + (n / 4) as f32 * 0.05).fract();
    let bx = dx as f32 + (ph_ * 2.0 - 0.5) * pw as f32 - band.width() as f32 / 2.0;
    let rr = (r * s) as i32;
    blit(pm, band, bx.round() as i32, dy, op, (dx + rr, dx + pw as i32 - rr));
}

/// a segmented choice `hh` high
#[allow(clippy::too_many_arguments)]
fn segmented_h(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, w: f32, hh: f32, opts: &[&str], picked: Option<usize>, hover: Option<usize>, s: f32) -> f32 {
    if let Some(path) = round_rect(x * s, y * s, w * s, hh * s, 10.0 * s) { fill(pm, &path, t.container); if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); } }
    let cell = (w - 8.0) / opts.len() as f32;
    for (i, o) in opts.iter().enumerate() {
        let cx = x + 4.0 + i as f32 * cell;
        if Some(i) == picked { if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, (hh - 8.0) * s, 8.0 * s) { fill(pm, &path, t.selected); } }
        else if Some(i) == hover { if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, (hh - 8.0) * s, 8.0 * s) { fill(pm, &path, fade(t.text, 0.08)); } }
        let k = if Some(i) == picked { 5 } else { 0 };
        let tw = p.width_k(o, 11.0 * s, k) / s;
        p.text_k(pm, o, (cx + (cell - tw) / 2.0) * s, (y + hh / 2.0) * s, 11.0 * s, t.text, k);
    }
    cell
}

#[cfg(test)]
mod first_test {
    use super::*;
    #[test]
    fn a_new_install_starts_with_one_of_the_still_pictures() {
        let p = |s: &str| PathBuf::from(s);
        // (any of the still pictures, by the number; a video only when there's nothing else)
        let mixed = [p("/w/Live/a.mp4"), p("/w/b.gif"), p("/w/c.jpg"), p("/w/d.png"), p("/w/e.webp")];
        assert_eq!((start_of(&mixed, 0), start_of(&mixed, 1), start_of(&mixed, 2), start_of(&mixed, 3)), (Some(&p("/w/c.jpg")), Some(&p("/w/d.png")), Some(&p("/w/e.webp")), Some(&p("/w/c.jpg"))));
        assert_eq!((start_of(&[p("/w/Live/a.mp4"), p("/w/Live/b.webm")], 0), start_of(&[p("/w/Live/a.mp4"), p("/w/Live/b.webm")], 5)), (Some(&p("/w/Live/a.mp4")), Some(&p("/w/Live/b.webm"))));
        assert_eq!(start_of(&[], 7), None);
        // (the numbers differ from one start to the next: twenty of them are never all the same)
        let n: std::collections::HashSet<u64> = (0..20).map(|_| chance() % 10).collect();
        assert!(n.len() > 1);
    }
}

/// a file asked for with whichever chooser there is (zenity, kdialog, yad, qarma): Ok(None) when
/// it was cancelled, Err when there's no chooser that works
pub fn ask_file(title: &str, filter: &str, exts: &[&str], start: &str) -> Result<Option<String>, ()> {
    use std::process::{Command, Stdio};
    let globs: Vec<String> = exts.iter().flat_map(|e| [format!("*.{e}"), format!("*.{}", e.to_uppercase())]).collect();
    let start = if start.ends_with('/') { start.to_string() } else { format!("{start}/") };
    let tries: Vec<(&str, Vec<String>)> = vec![
        ("zenity", vec!["--file-selection".into(), format!("--title={title}"), format!("--filename={start}"), format!("--file-filter={filter} | {}", globs.join(" ")), "--file-filter=All files | *".into()]),
        ("kdialog", vec!["--title".into(), title.into(), "--getopenfilename".into(), start.clone(), format!("{filter} ({})", globs.join(" "))]),
        ("yad", vec!["--file".into(), format!("--title={title}"), format!("--filename={start}"), format!("--file-filter={filter} | {}", globs.join(" "))]),
        ("qarma", vec!["--file-selection".into(), format!("--title={title}"), format!("--filename={start}")]),
    ];
    for (tool, args) in tries {
        let Ok(o) = Command::new(tool).args(&args).stdin(Stdio::null()).stderr(Stdio::null()).output() else { continue };
        let f = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if o.status.success() && !f.is_empty() { return Ok(Some(f)); }
        // (1: cancelled; anything else: it didn't start, the next one)
        if o.status.code() == Some(1) { return Ok(None); }
    }
    Err(())
}

const TUNE_W: f32 = 340.0;
/// how tall the gear's panel is: as its rows end, written once where nothing is seen (a size worked
/// out by hand was too small as soon as a line took two: the last words stood under the panel)
fn tune_height(p: &mut Painter, t: &Tones, st: &mut State, cx: &Ctx, s: f32) -> f32 {
    let mut dot = [0u8; 4];
    let Some(mut pm) = PixmapMut::from_bytes(&mut dot, 1, 1) else { return 660.0 };
    tune_rows(p, &mut pm, t, st, cx, (0.0, TUNE_W), 0.0, s, &mut Vec::new()) + 20.0
}
/// the gear's side panel: the live wallpaper on now, its own frame rate (1 to the video's own),
/// quality, fit, speed, sound and volume over the general settings, and back to those
#[allow(clippy::too_many_arguments)]
/// a side menu drawn by `f`, `k` of the way in: sliding in from `from` away as it fades in (on a
/// layer of its own while it moves); pressable only while open or opening
/// (`left`: where the menu starts, in pixels: only from there is the layer cleared and laid
/// over. A layer the whole body's size made and laid over each frame was most of the slide)
#[allow(clippy::too_many_arguments)]
fn side_layer(pm: &mut PixmapMut, k: f32, open: bool, s: f32, left: f32, from: (f32, f32), hits: &mut Vec<(f32, f32, f32, f32, Hit)>, f: impl FnOnce(&mut PixmapMut, &mut Vec<(f32, f32, f32, f32, Hit)>)) {
    let k = k.clamp(0.0, 1.0);
    if k <= 0.002 { return; }
    let mut mine = Vec::new();
    let (dx, dy) = ((1.0 - k) * from.0, (1.0 - k) * from.1);
    if k >= 0.998 { f(pm, &mut mine); }
    else {
        let (w, h) = (pm.width(), pm.height());
        let Some(mut layer) = LAYER.with(|l| l.borrow_mut().take()).filter(|l| l.width() == w && l.height() == h).or_else(|| Pixmap::new(w, h)) else { return };
        let x0 = ((left * s).floor() as i32 - 4).clamp(0, w as i32) as usize;
        for row in layer.data_mut().chunks_exact_mut(w as usize * 4) { row[x0 * 4..].fill(0); }
        f(&mut layer.as_mut(), &mut mine);
        let sx = (dx * s).round() as i32;
        blit(pm, &layer, sx, (dy * s).round() as i32, k, (x0 as i32 + sx, i32::MAX));
        LAYER.with(|l| *l.borrow_mut() = Some(layer));
    }
    if open { hits.extend(mine.into_iter().map(|(x, y, w, h, hit)| (x + dx, y + dy, w, h, hit))); }
}

/// the Workshop's side menu (its gear): which resolution shows, only that one
#[allow(clippy::too_many_arguments)]
fn res_panel(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let (pw, py) = (340.0f32.min(w * 0.6), 52.0);
    let (px, ph) = (w - pw, (h - py).max(100.0));
    if let Some(path) = round_rect((ox + px) * s, py * s, pw * s, ph * s, 16.0 * s) { fill(pm, &path, Color::from_rgba8(0, 0, 0, 70)); }
    if let Some(path) = round_rect((ox + px + 2.0) * s, (py + 2.0) * s, (pw - 4.0) * s, (ph - 4.0) * s, 15.0 * s) { fill(pm, &path, t.frame); fill(pm, &path, fade(t.container, 0.6)); stroke(pm, &path, fade(t.text, 0.08), 1.0 * s); }
    hits.push((px, py, pw, ph, Hit::Panel));
    let (lx, iw) = (px + 20.0, pw - 40.0);
    let mut y = py + 30.0;
    p.text_k(pm, "Show only", (ox + lx) * s, y * s, 14.0 * s, t.text, 5);
    let cbx = px + pw - 16.0 - 32.0;
    if let Some(path) = round_rect((ox + cbx) * s, (y - 16.0) * s, 32.0 * s, 32.0 * s, 16.0 * s) { fill(pm, &path, if st.hover == Some(Hit::WsSettings) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, "close", ox + cbx + 16.0, y, 18.0, t.text, s, false);
    hits.push((cbx, y - 16.0, 32.0, 32.0, Hit::WsSettings));
    y += 22.0;
    p.text_k(pm, "Wallpapers made for this resolution", (ox + lx) * s, y * s, 11.0 * s, t.sub, 0);
    y += 22.0;
    let q = st.ws_q.clone();
    let mut res: Vec<String> = vec!["Any".into(), if q.screen.is_empty() { "My screen".into() } else { crate::i18n::trf("My screen ({})", &[&(q.screen.replace('x', " × "))]) }];
    use crate::wengine::RESOLUTIONS;
    res.extend(RESOLUTIONS.iter().map(|r| r.to_string()));
    let res_r: Vec<&str> = res.iter().map(|x| x.as_str()).collect();
    chips(p, pm, t, ox, lx, y, iw, &res_r, &|i| match i { 0 => q.res.is_empty(), 1 => q.res == "screen", _ => q.res == RESOLUTIONS[i - 2] }, st.hover, &Hit::WsRes, s, hits);
}

fn tune_panel(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, (px, pw): (f32, f32), (py, ph): (f32, f32), s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    if let Some(path) = round_rect(px * s, py * s, pw * s, ph * s, 16.0 * s) {
        fill(pm, &path, Color::from_rgba8(0, 0, 0, 70));
    }
    if let Some(path) = round_rect((px + 2.0) * s, (py + 2.0) * s, (pw - 4.0) * s, (ph - 4.0) * s, 15.0 * s) { fill(pm, &path, t.frame); fill(pm, &path, fade(t.container, 0.6)); stroke(pm, &path, fade(t.text, 0.08), 1.0 * s); }
    // (a click on it stays on it: the cards under it don't take it)
    hits.push((px, py, pw, ph, Hit::Tune(Tune::Panel, 0)));
    tune_rows(p, pm, t, st, cx, (px, pw), py, s, hits);
}

/// what's on it, from `py` down: where the last row ends
#[allow(clippy::too_many_arguments)]
fn tune_rows(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, (px, pw): (f32, f32), py: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let (lx, iw) = (px + 20.0, pw - 40.0);
    let mut y = py + 30.0;
    p.text_k(pm, "Live wallpapers", lx * s, y * s, 14.0 * s, t.text, 5);
    let cbx = px + pw - 16.0 - 32.0;
    if let Some(path) = round_rect(cbx * s, (y - 16.0) * s, 32.0 * s, 32.0 * s, 16.0 * s) { fill(pm, &path, if st.hover == Some(Hit::Tune(Tune::Close, 0)) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, "close", cbx + 16.0, y, 18.0, t.text, s, false);
    hits.push((cbx, y - 16.0, 32.0, 32.0, Hit::Tune(Tune::Close, 0)));
    // (all of them: sound, pausing under fullscreen apps)
    y += 40.0;
    for (label, on, hit) in [("Sound", cx.live_sound, Hit::LiveSound), ("Pause when covered", cx.live_pause, Hit::LivePause)] {
        p.text_k(pm, label, lx * s, y * s, 12.0 * s, t.text, 5);
        toggle(pm, t, lx + iw - 52.0, y, on, s);
        hits.push((lx - 10.0, y - 16.0, iw + 20.0, 32.0, hit));
        y += 38.0;
    }
    if let Some(d) = round_rect(lx * s, (y - 12.0) * s, iw * s, 1.0 * s, 0.0) { fill(pm, &d, fade(t.text, 0.1)); }
    y += 22.0;
    p.text_k(pm, "This wallpaper", lx * s, y * s, 14.0 * s, t.text, 5);
    let path = cx.current.map(std::path::PathBuf::from).filter(|p| moving(p));
    let Some(path) = path else {
        y += 28.0;
        let mut end = y;
        for part in ["Put on a live wallpaper, then tune", "its frame rate, quality and the rest here."] {
            let part = crate::i18n::tr(part).to_string();
            for line in crate::faces::wrap_pub(p, &part, 11.0 * s, iw * s, 0) { let line = crate::i18n::as_it_is(|| line); p.text_k(pm, &line, lx * s, y * s, 11.0 * s, t.sub, 0); end = y + 8.0; y += 18.0; }
        }
        return end;
    };
    y += 22.0;
    let mut nm = name_of(&path, false);
    let room = iw * s;
    nm = p.fit(&nm, 11.0 * s, 0, room);
    p.text_k(pm, &nm, lx * s, y * s, 11.0 * s, t.sub, 0);
    let v = crate::settings::current();
    let vals = crate::wall::live_values(&v, &path);
    let own = crate::wall::each_of(&v, &path);
    let held = |k: Tune| st.tune_val.filter(|x| x.0 == k).map(|x| x.1);
    let max = crate::wall::own_fps(&path);
    let maxf = max.unwrap_or(60.0).max(1.0);
    // (a slider: its label and value over it, the track; the value from where it's pressed, in main)
    let mut slider = |p: &mut Painter, pm: &mut PixmapMut, y: &mut f32, label: &str, value: String, mine: bool, frac: f32, kind: Tune, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        p.text_k(pm, label, lx * s, *y * s, 12.0 * s, t.text, 5);
        let vw = p.width_k(&value, 11.0 * s, 5) / s;
        p.text_k(pm, &value, (lx + iw - vw) * s, *y * s, 11.0 * s, if mine { t.accent } else { t.sub }, 5);
        *y += 22.0;
        let f = frac.clamp(0.0, 1.0);
        if let Some(tr) = round_rect(lx * s, (*y - 3.0) * s, iw * s, 6.0 * s, 3.0 * s) { fill(pm, &tr, t.highest); }
        if let Some(tr) = round_rect(lx * s, (*y - 3.0) * s, (iw * f).max(6.0) * s, 6.0 * s, 3.0 * s) { fill(pm, &tr, t.accent); }
        let kx = lx + iw * f;
        let hot = st.hover == Some(Hit::Tune(kind, 0)) || st.tune_drag.is_some_and(|d| d.0 == kind);
        let d = if hot { 20.0 } else { 18.0 };
        if let Some(k) = round_rect((kx - d / 2.0) * s, (*y - d / 2.0) * s, d * s, d * s, d / 2.0 * s) { fill(pm, &k, t.accent); }
        hits.push((lx - 10.0, *y - 14.0, iw + 20.0, 28.0, Hit::Tune(kind, 0)));
        *y += 30.0;
    };
    y += 30.0;
    // frame rate: 1 to the video's own
    let fps_set = vals["liveFps"].as_f64().unwrap_or(30.0);
    let fps = held(Tune::Fps).unwrap_or(if fps_set <= 0.0 { maxf } else { fps_set.min(maxf) });
    let ftext = if max.is_none() { format!("{fps:.0} fps") } else if fps >= maxf { format!("{fps:.0} fps · its own") } else { format!("{fps:.0} fps") };
    slider(p, pm, &mut y, "Frame rate", ftext, !own["fps"].is_null(), if maxf > 1.0 { ((fps - 1.0) / (maxf - 1.0)) as f32 } else { 1.0 }, Tune::Fps, hits);
    // (quick picks up to its own)
    let picks: Vec<u32> = [15u32, 24, 30, 60, 120, 144, 165, 240].into_iter().filter(|&n| (n as f64) < maxf).collect();
    let mut labels: Vec<String> = picks.iter().map(|n| n.to_string()).collect();
    labels.push(format!("Own ({maxf:.0})"));
    let refs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
    let picked_fps = fps.round() as u32;
    let used = chips(p, pm, t, 0.0, lx, y - 6.0, iw, &refs, &|i| if i < picks.len() { picks[i] == picked_fps } else { fps >= maxf }, st.hover, &|i| Hit::Tune(Tune::FpsPick, if i < picks.len() { picks[i] as i32 } else { 0 }), s, hits);
    y += used + 22.0;
    // quality, fit
    for (label, kind, opts, now) in [
        ("Quality", Tune::Quality, ["Full", "High", "Medium", "Low"].as_slice(), match vals["liveQuality"].as_str() { Some("high") => 1, Some("medium") => 2, Some("low") => 3, _ => 0 }),
        ("Fit", Tune::Fit, ["Fill", "Fit", "Stretch"].as_slice(), match vals["liveFit"].as_str() { Some("fit") => 1, Some("stretch") => 2, _ => 0 }),
    ] {
        let mine = !own[if kind == Tune::Quality { "quality" } else { "fit" }].is_null();
        p.text_k(pm, label, lx * s, y * s, 12.0 * s, t.text, 5);
        if mine { let ow_ = p.width("its own", 10.0 * s) / s; p.text_k(pm, "its own", (lx + iw - ow_) * s, y * s, 10.0 * s, t.accent, 0); }
        y += 14.0;
        let hov = match st.hover { Some(Hit::Tune(k, i)) if k == kind => Some(i as usize), _ => None };
        let cell = segmented_h(p, pm, t, lx, y, iw, 36.0, opts, Some(now), hov, s);
        for i in 0..opts.len() { hits.push((lx + 4.0 + i as f32 * cell, y, cell, 36.0, Hit::Tune(kind, i as i32))); }
        y += 36.0 + 26.0;
    }
    // speed
    let sp = held(Tune::Speed).unwrap_or(vals["liveSpeed"].as_f64().unwrap_or(100.0)).clamp(25.0, 300.0);
    slider(p, pm, &mut y, "Speed", format!("{sp:.0}%"), !own["speed"].is_null(), ((sp - 25.0) / 275.0) as f32, Tune::Speed, hits);
    // sound and its volume
    let snd = vals["liveSound"].as_bool() == Some(true);
    p.text_k(pm, "Sound", lx * s, y * s, 12.0 * s, t.text, 5);
    toggle(pm, t, lx + iw - 52.0, y, snd, s);
    hits.push((lx + iw - 52.0, y - 16.0, 52.0, 32.0, Hit::Tune(Tune::Sound, 0)));
    y += 34.0;
    let vol = held(Tune::Volume).unwrap_or(vals["liveVolume"].as_f64().unwrap_or(50.0)).clamp(0.0, 100.0);
    slider(p, pm, &mut y, "Volume", format!("{vol:.0}%"), !own["volume"].is_null(), (vol / 100.0) as f32, Tune::Volume, hits);
    // back to the general settings
    let mine_any = own.as_object().is_some_and(|o| o.keys().any(|k| k != "path"));
    let label = "Use the general settings";
    let bw = crate::prefs::button_w(p, label, "restart_alt", s);
    let hk = (st.hover == Some(Hit::Tune(Tune::Reset, 0))) as u8 as f32;
    y += 2.0;
    crate::prefs::button(p, pm, lx, y, bw, label, "restart_alt", if mine_any { t.highest } else { t.container }, if mine_any { t.text } else { t.faint }, hk, 0.0, s);
    if mine_any { hits.push((lx, y - 20.0, bw, 40.0, Hit::Tune(Tune::Reset, 0))); }
    y + 20.0
}

#[cfg(test)]
mod order_tests {
    /// the grid left far down a large folder, opened on a small one (or most of it gone while it's
    /// open), and one put in the trash: it's drawn, and you're on the next one
    #[test]
    fn a_grid_far_down_a_folder_that_got_small() {
        let many = |n: usize| (0..n).map(|i| std::path::PathBuf::from(format!("/w/{i:04}.png"))).collect::<Vec<_>>();
        let mut p = crate::draw::Painter::new();
        let t = super::tones(&p);
        let cx = super::Ctx { current: None, screens: &[], aim: 0, here: 0, dark: true, live_sound: false, live_pause: false, dir: String::new() };
        let mut pm = tiny_skia::Pixmap::new(1200, 700).unwrap();
        let mut draw = |st: &mut super::State| super::grid_view(&mut p, &mut pm.as_mut(), &t, st, &cx, (0.0, 0.0), 1200.0, 700.0, 1.0, &mut Vec::new(), &mut Vec::new());
        let mut st = super::State::new(many(900), Some("/w/0002.png"), Vec::new(), 0, super::View::Grid, false);
        draw(&mut st);
        (st.scroll[0], st.scroll_to[0], st.jump) = (9000.0, 9000.0, true);
        draw(&mut st);
        assert!(st.scroll[0] > 8000.0, "{}", st.scroll[0]);
        st.jump = false;
        st.relist(many(60));
        draw(&mut st);
        assert!(st.scroll[0] >= 0.0 && st.scroll[0] < 4000.0, "{}", st.scroll[0]);
        // (the 30th put in the trash)
        st.sel[0] = 30;
        let mut less = many(60);
        less.remove(30);
        st.relist(less.clone());
        assert_eq!(st.focus().map(|i| less[i].clone()), Some("/w/0031.png".into()));
        // (the last one: the one before)
        st.sel[0] = 58;
        less.pop();
        st.relist(less.clone());
        assert_eq!(st.focus().map(|i| less[i].clone()), Some("/w/0058.png".into()));
    }
    /// a grid's pictures: the picked one's first, outwards from it, what's out of view last
    #[test]
    fn a_grids_cards_are_asked_for_from_the_picked_one_outwards() {
        let all = |a: std::ops::Range<usize>| a.map(|n| (n, n * 10)).collect::<Vec<_>>();
        // (five across, rows 1 to 3 in view, the row above asked for too)
        let o = super::nearest_first(all(0..20), 12, 5..20, 5);
        assert_eq!(o[..5], [120, 70, 110, 130, 170]);
        assert_eq!(o.len(), 20);
        assert!(o[15..].iter().all(|n| *n < 50));
        assert_eq!(super::nearest_first(all(0..10), 0, 0..10, 5)[..3], [0, 10, 50]);
        assert_eq!(super::nearest_first(vec![(7, 1), (3, 2)], 3, 0..10, 5), [2, 1]);
    }
}
