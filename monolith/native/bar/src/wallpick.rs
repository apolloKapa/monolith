//! The wallpaper picker: your wallpapers folder as a grid (the shell's own thumbnails, decoded on
//! a thread only for the rows in view), the one in use marked; a click or Enter sets it, written
//! to the setting the shell reads (wallpaper.path), so both shells agree.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use calloop::channel::Sender;
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;

/// the panel's size on a screen of `sw` x `sh` (wall/WallpaperPicker.qml: 80 and 100 in from the edges, at most 1560 x 860)
pub fn size_for(sw: u32, sh: u32) -> (u32, u32) { (sw.saturating_sub(80).clamp(600, 1560), sh.saturating_sub(100).clamp(420, 860)) }
/// the panel's margin: 18, more as Roundness makes its corners (24) cut in
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 18.0) }
/// thumbnails: a grid's, and the big ones the coverflow shows (only near the one in the middle)
pub const SMALL: (u32, u32) = (384, 240);
pub const BIG: (u32, u32) = (768, 460);
pub const BIG_KEY: usize = 1 << 40;

fn settings() -> PathBuf { PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

/// the wallpapers folder (Settings → Wallpaper, as the shell finds it)
pub fn dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let read = |p: String| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    read(settings().to_string_lossy().to_string()).and_then(|v| v["wallpaper"]["dir"].as_str().filter(|d| !d.is_empty()).map(PathBuf::from))
        .or_else(|| read(format!("{home}/.config/monolith/settings.json")).and_then(|v| v["wallpaperDir"].as_str().filter(|d| !d.is_empty()).map(PathBuf::from)))
        .unwrap_or_else(|| PathBuf::from(format!("{home}/Pictures/Wallpapers")))
}

pub fn current() -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    v["wallpaper"]["path"].as_str().map(String::from)
}

/// Nothing picked yet (a new install, or a folder that was empty until now): the first picture in
/// the folder becomes the wallpaper, as the shell showed "the first picture in the folder" until
/// one was picked (core/Wall.qml). Written to the settings, so the screens, the colours made from
/// it, the lock and login screens and the picker all read the same one. A still picture before a
/// video. True when it picked one.
pub fn pick_first() -> bool {
    if current().is_some_and(|p| !p.is_empty()) { return false; }
    let all = list();
    let Some(p) = first_of(&all) else { return false };
    crate::settings::write("wallpaper.path", serde_json::Value::String(p.to_string_lossy().to_string()))
}

/// the one a new install starts with: the first still picture, else the first of anything
fn first_of(all: &[PathBuf]) -> Option<&PathBuf> { all.iter().find(|p| !moving(p)).or(all.first()) }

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
    static AGAIN: std::sync::Mutex<Option<Vec<PathBuf>>> = std::sync::Mutex::new(None);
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
                let run = |args: Vec<std::ffi::OsString>| std::process::Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-threads", "2"]).args(args)
                    .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()) && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
                let frame = |from: Option<&str>, src: &Path, pick: bool| -> Vec<std::ffi::OsString> {
                    let mut a: Vec<std::ffi::OsString> = Vec::new();
                    if let Some(t) = from { a.extend(["-ss".into(), t.into()]); }
                    // (a GIF or a preview: the one picture of its first few that shows it best, not a black first one)
                    let vf = if pick { "thumbnail=30,scale='min(1920,iw)':-2" } else { "scale='min(1920,iw)':-2" };
                    a.extend(["-i".into(), src.as_os_str().to_owned(), "-frames:v".into(), "1".into(), "-vf".into(), vf.into(), "-q:v".into(), "3".into(), tmp.as_os_str().to_owned()]);
                    a
                };
                let gif = v.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
                // (its own preview when it's a sharp one; else a second in, else its first picture)
                let sharp = |p: &Path| std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width", "-of", "csv=p=0"]).arg(p)
                    .output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok()).is_some_and(|w| w >= 1280);
                let ok = previews.get(&v).is_some_and(|pv| sharp(pv) && run(frame(None, pv, true)))
                    || (gif && run(frame(None, &v, true)))
                    || run(frame(Some("1"), &v, false)) || run(frame(None, &v, false));
                if ok && std::fs::rename(&tmp, &out).is_ok() { STILLS.store(true, std::sync::atomic::Ordering::SeqCst); redraw(); }
                let _ = std::fs::remove_file(&tmp);
            })
        }).collect();
        for w in workers { let _ = w.join(); }
        // (the next asked meanwhile; none: done. Looked at under the lock with BUSY let go, so one
        // asked just then isn't missed)
        let next = AGAIN.lock().ok().and_then(|mut a| { let n = a.take(); if n.is_none() { BUSY.store(false, std::sync::atomic::Ordering::SeqCst); } n });
        match next { Some(l) => list = l, None => break }
        }
    });
}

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

/// a video or a GIF (the Live tab)
/// a header group's mark (the picked one's fill) going from one to another: sliding inside a
/// joined control, fading out and in between separate buttons
pub struct Mark { from: usize, from_pos: f32, to: usize, k: crate::draw::Tween, set: bool }
impl Mark {
    fn new() -> Mark { Mark { from: 0, from_pos: 0.0, to: 0, k: crate::draw::Tween::at(1.0), set: false } }
    /// where it's going now (the first time: there already)
    fn aim(&mut self, now: usize) {
        if !self.set { self.set = true; (self.from, self.from_pos, self.to) = (now, now as f32, now); return; }
        if now == self.to { return; }
        // (from where it is: one changed again before it got there slides on from there)
        self.from_pos = self.pos();
        self.from = self.to;
        self.to = now;
        self.k = crate::draw::Tween::at(0.0);
        self.k.go(1.0, crate::draw::ms(280.0), crate::draw::OUT_CUBIC);
    }
    fn pos(&self) -> f32 { let k = self.k.now(); self.from_pos + (self.to as f32 - self.from_pos) * k }
    /// how much of the mark `i` has, fading (1 - k for the one left, k for the new one)
    fn alpha(&self, i: usize) -> f32 { let k = self.k.now(); (if self.to == i { k } else { 0.0 }) + (if self.from == i && self.from != self.to { 1.0 - k } else { 0.0 }) }
    /// the marks inside a joined control of `n` (cells 0..n): one sliding when it goes from one
    /// of them to another, else fading
    fn marks(&self, n: usize) -> Vec<(f32, f32)> {
        if self.from < n && self.to < n { return vec![(self.pos(), 1.0)]; }
        let mut v = Vec::new();
        if self.from < n && self.from != self.to { v.push((self.from as f32, self.alpha(self.from))); }
        if self.to < n { v.push((self.to as f32, self.alpha(self.to))); }
        v
    }
}

/// the picker's made cards kept while it's closed (only those near where it was: a few dozen)
struct Kept {
    list: Vec<PathBuf>,
    thumbs: std::collections::HashMap<usize, Option<Pixmap>>,
    tiles: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    overlays: std::collections::HashMap<usize, (u32, Pixmap)>,
    cards: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    /// when the picker closed
    at: std::time::Instant,
}
thread_local! { static KEPT: std::cell::RefCell<Option<Kept>> = const { std::cell::RefCell::new(None) }; }
// (the picker's own scratch pictures, its size each (up to ~5 MB): kept between frames while it's
// open, let go with the kept cards (kept_idle))
thread_local! {
    static CHROME: std::cell::RefCell<Option<(String, Vec<u8>, Vec<(f32, f32, f32, f32, Hit)>)>> = const { std::cell::RefCell::new(None) };
    static BODY: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
    static LAYER: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
}
impl Drop for State {
    fn drop(&mut self) {
        let k = Kept { list: std::mem::take(&mut self.list), thumbs: std::mem::take(&mut self.thumbs), tiles: std::mem::take(&mut self.tiles), overlays: std::mem::take(&mut self.overlays), cards: std::mem::take(&mut self.cards), at: std::time::Instant::now() };
        KEPT.with(|x| *x.borrow_mut() = Some(k));
    }
}
/// the kept cards let go two minutes after the picker closed: opened again soon after it's
/// instant, and it doesn't hold ~15 MB of pictures for the rest of the session (#23). Asked once
/// a second (services_tick)
pub fn kept_idle() {
    let old = KEPT.with(|k| k.borrow().as_ref().is_some_and(|k| k.at.elapsed().as_secs() >= 120));
    // (the scratch pictures go as soon as it's closed: they're made again in its first frame)
    let scratch = CHROME.with(|c| c.borrow().is_some()) || BODY.with(|b| b.borrow().is_some()) || LAYER.with(|l| l.borrow().is_some());
    if scratch {
        CHROME.with(|c| *c.borrow_mut() = None); BODY.with(|b| *b.borrow_mut() = None); LAYER.with(|l| *l.borrow_mut() = None);
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
    if old {
        KEPT.with(|k| *k.borrow_mut() = None);
        // (Wallpaper Engine's previews with them (#41): fetched again from their files on disk)
        // (the list too, so opening it again loads it, previews and all, from the search kept on disk)
        crate::wengine::forget();
        // (and Wallhaven's: 360 KB a thumbnail, 24 a page, every page scrolled through stayed for
        // the rest of the session)
        wh_forget();
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

pub fn moving(p: &Path) -> bool { p.extension().is_some_and(|e| VIDEO_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str())) }
/// the files that play (videos and GIFs): their cards show a still made from them, and play when hovered
pub const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v", "avi", "gif"];

/// a thumbnail `w` x `h` (cropped to fill): the shell's (pictures' 960 px ones, videos' stills), else the picture
fn thumb(p: &Path, (w, h): (u32, u32)) -> Option<Pixmap> {
    let home = std::env::var("HOME").unwrap_or_default();
    let key = format!("{:x}", md5::compute(p.to_string_lossy().as_bytes()));
    // (a GIF too: the picture reader here reads PNG and JPEG only, so its still is made like a video's)
    let video = moving(p);
    let cached = if video { PathBuf::from(format!("{home}/.cache/monolith/live-thumbs/{key}.jpg")) } else { PathBuf::from(format!("{home}/.cache/monolith/wall-thumbs/{key}-960.jpg")) };
    // (the shell's thumbnail when it's there, newer than the picture and readable; else the picture
    // itself. A thumbnail that couldn't be read was used all the same, a blank card for good (#121),
    // and one older than a picture replaced in place kept the old look (#122))
    let mtime = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    let usable = cached.is_file() && (video || mtime(&cached) >= mtime(p));
    if usable {
        if let Some(px) = crate::wall::render(&cached, w, h) { return Pixmap::from_vec(px, IntSize::from_wh(w, h)?); }
        let _ = std::fs::remove_file(&cached);
    }
    if video { return None; }
    let px = crate::wall::render(&p.to_path_buf(), w, h)?;
    Pixmap::from_vec(px, IntSize::from_wh(w, h)?)
}

pub type ThumbRequest = (usize, PathBuf);
pub type ThumbResult = (usize, PathBuf, Option<Pixmap>);

/// Decode the latest viewport first and discard requests from views it has passed.
pub fn worker(asks: Receiver<Vec<ThumbRequest>>, tx: Sender<ThumbResult>) {
    std::thread::spawn(move || {
        let mut queue = Vec::new();
        let mut last = None;
        loop {
            if queue.is_empty() {
                match asks.recv() {
                    Ok(batch) => queue = batch,
                    Err(_) => return,
                }
            }
            loop {
                match asks.try_recv() {
                    Ok(batch) => queue = batch,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                }
            }
            if let Some(done) = &last { queue.retain(|request| request != done); }
            if queue.is_empty() { continue; }
            let (i, path) = queue.remove(0);
            let size = if i >= BIG_KEY { BIG } else { SMALL };
            let image = thumb(&path, size);
            // (only one that came out counts as done: an empty one (a video's still not made yet)
            // is made again when asked again. Asking again when the still came was dropped (#370))
            last = image.is_some().then(|| (i, path.clone()));
            if tx.send((i, path, image)).is_err() { return; }
        }
    });
}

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

/// the screen being picked for, taken (it lasts one choice)
fn take_aim() -> String { AIM.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default() }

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
fn set_to(p: &Path, aim: &str) -> bool {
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
    /// Coverflow (true) or Grid
    View(bool),
    /// dark (true) or light
    Mode(bool),
    Close,
    /// a wallpaper (its place in the whole list)
    Card(usize),
    /// a wallpaper's star
    Star(usize),
    /// a card beside the middle one in the coverflow: steps there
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
    pub flow: bool,
    /// the coverflow: where it's going (in steps, not wrapped) and where it is
    pub flow_to: f32,
    /// a touchpad's scroll in the coverflow, gathered till it makes a step (#374)
    pub flow_wheel: f64,
    pub flow_at: crate::draw::Tween,
    /// each tab's grid: where it's scrolled to and going, the one picked with the keys
    pub scroll: [f32; 3],
    pub scroll_to: [f32; 3],
    pub sel: [usize; 3],
    pub keyed: bool,
    pub hover: Option<Hit>,
    pub favs: Vec<String>,
    pub thumbs: std::collections::HashMap<usize, Option<Pixmap>>,
    /// the coverflow's cards as drawn (rounded, ringed when in use): by place in the list
    cards: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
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
    /// when the search field was last pressed (a second press soon after: all of it selected)
    pub field_press: Option<std::time::Instant>,
    pub tune_drag: Option<(Tune, f32, f32)>,
    pub tune_val: Option<(Tune, f64)>,
    pub preview_play: Option<(usize, crate::wall::Live)>,
    pub preview: Option<(usize, Pixmap)>,
    /// the header's marks: what's shown (Pictures, Live, Favourites, Wallhaven, Workshop), the
    /// screen it's set on, dark or light, coverflow or grid
    pub marks: [Mark; 4],
    /// a wallpaper's right-click menu, open or folding away
    pub menu: Option<CardMenu>,
}

impl State {
    pub fn new(list: Vec<PathBuf>, current: Option<&str>, favs: Vec<String>, tab: usize, flow: bool) -> State {
        let mut st = State { list, tab, flow, flow_to: 0.0, flow_wheel: 0.0, flow_at: crate::draw::Tween::at(0.0), scroll: [0.0; 3], scroll_to: [0.0; 3], sel: [0; 3], keyed: false, hover: None, favs, thumbs: Default::default(), cards: Default::default(), tiles: Default::default(), overlays: Default::default(), tab_k: crate::draw::Tween::at(1.0), tab_from: tab,
            online: false, wh: WhSearch { query: String::new(), sort: "toplist".into(), cats: "100".into(), fit: true, screen: String::new() }, wh_typing: None, ws: false, ws_q: crate::wengine::Search { query: String::new(), sort: "trend".into(), days: 7, age: "Everyone".into(), res: String::new(), genres: Vec::new(), misc: Vec::new(), screen: String::new() }, ws_filters: false, type_gen: 0, ws_warn: false, wh_scroll: 0.0, wh_scroll_to: 0.0, wh_more: false,
            wh_seen: Default::default(), wh_tiles: Default::default(), wh_anim: false, skel: None, born: std::time::Instant::now(), preview_play: None, preview: None, marks: [Mark::new(), Mark::new(), Mark::new(), Mark::new()], side: 0, side_k: crate::draw::Tween::at(0.0), field_press: None, tune_drag: None, tune_val: None, menu: None };
        let pics = st.of(0);
        if let Some(c) = current {
            if let Some(i) = pics.iter().position(|&k| st.list[k].to_string_lossy() == c) { st.flow_to = i as f32; st.flow_at = crate::draw::Tween::at(i as f32); st.sel[0] = i; }
            for t in 1..3 { if let Some(i) = st.of(t).iter().position(|&k| st.list[k].to_string_lossy() == c) { st.sel[t] = i; } }
        }
        // (the grids where they were left: not back at the top each time it opens; kept in range as
        // they're drawn)
        if let Ok(k) = LOCAL_SCROLL.lock() { st.scroll = *k; st.scroll_to = *k; }
        // (the cards made last time it was open, when the wallpapers are the same: it opens
        // with them all there, nothing made again or popping in)
        if let Some(k) = KEPT.with(|k| k.borrow_mut().take()).filter(|k| k.list == st.list) {
            (st.thumbs, st.tiles, st.overlays, st.cards) = (k.thumbs, k.tiles, k.overlays, k.cards);
            // (the ones that couldn't be read tried again: kept failed, a picture fixed since stayed
            // blank till the list itself changed (#122))
            let failed: Vec<usize> = st.thumbs.iter().filter(|(_, x)| x.is_none()).map(|(k, _)| *k).collect();
            for k in failed { st.thumbs.remove(&k); st.tiles.remove(&(k & !BIG_KEY)); }
        }
        st
    }
    /// a tab's wallpapers (their places in the whole list)
    pub fn of(&self, tab: usize) -> Vec<usize> {
        (0..self.list.len()).filter(|&k| match tab { 1 => moving(&self.list[k]), 2 => self.favs.iter().any(|f| *f == self.list[k].to_string_lossy()), _ => !moving(&self.list[k]) }).collect()
    }
    /// the one the coverflow has in the middle (its place in the pictures)
    pub fn flow_index(&self) -> usize { let n = self.of(0).len().max(1) as i64; (self.flow_to.round() as i64).rem_euclid(n) as usize }
    pub fn go(&mut self, d: i64, speed: f32) {
        if self.of(0).len() < 2 { return; }
        self.flow_to += d as f32;
        let distance = (self.flow_to - self.flow_at.now()).abs();
        let secs = if speed > 0.0 { 0.36 * distance.sqrt().clamp(0.7, 1.65) / speed } else { 0.0 };
        self.flow_at.go(self.flow_to, secs, crate::draw::OUT_CUBIC);
    }
    pub fn set_tab(&mut self, t: usize, speed: f32) {
        if t == self.tab { return; }
        self.tab_from = self.tab;
        self.tab = t;
        self.tab_k = crate::draw::Tween::at(0.0);
        self.tab_k.go(1.0, if speed > 0.0 { 0.322 / speed } else { 0.0 }, crate::draw::OUT_CUBIC);
    }
    /// the wallpaper Enter would set
    pub fn chosen(&self) -> Option<usize> {
        if self.tab == 0 && self.flow { return self.of(0).get(self.flow_index()).copied(); }
        self.of(self.tab).get(self.sel[self.tab]).copied()
    }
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
    pub fn relist(&mut self, list: Vec<PathBuf>) {
        if list == self.list { return; }
        self.list = list;
        self.thumbs.clear(); self.tiles.clear(); self.overlays.clear(); self.cards.clear();
        for t in 0..3 { let n = self.of(t).len(); self.sel[t] = self.sel[t].min(n.saturating_sub(1)); }
        let n = self.of(0).len().max(1) as f32;
        if self.flow_to >= n { self.flow_to = n - 1.0; self.flow_at = crate::draw::Tween::at(self.flow_to); }
        self.menu = None;
    }
    pub fn moving(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.k.moving()) || self.marks.iter().any(|m| m.k.moving()) || self.side_k.moving() || self.flow_at.moving() || self.tab_k.moving() || (0..3).any(|t| (self.scroll[t] - self.scroll_to[t]).abs() > 0.5) || (self.wh_scroll - self.wh_scroll_to).abs() > 0.5 || (self.online && self.wh_anim) }
}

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

/// a segmented choice (ui/Segmented.qml), 36 high: the picked one on a tile
#[allow(clippy::too_many_arguments)]
fn segmented(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, w: f32, opts: &[&str], picked: Option<usize>, hover: Option<usize>, s: f32) -> f32 {
    let marks: Vec<(f32, f32)> = picked.map(|i| (i as f32, 1.0)).into_iter().collect();
    segmented_m(p, pm, t, x, y, w, opts, picked, &marks, hover, s)
}
/// a joined control whose picked fill is `marks` (where, in cells, and how much of it): sliding
/// or fading from one to another
#[allow(clippy::too_many_arguments)]
fn segmented_m(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, w: f32, opts: &[&str], picked: Option<usize>, marks: &[(f32, f32)], hover: Option<usize>, s: f32) -> f32 {
    if let Some(path) = round_rect(x * s, y * s, w * s, 36.0 * s, 10.0 * s) { fill(pm, &path, t.container); if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); } }
    let cell = (w - 8.0) / opts.len() as f32;
    for i in 0..opts.len() {
        if Some(i) != picked && Some(i) == hover { let cx = x + 4.0 + i as f32 * cell; if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, 28.0 * s, 8.0 * s) { fill(pm, &path, fade(t.text, 0.08)); } }
    }
    for &(at, a) in marks {
        if a <= 0.002 { continue; }
        let cx = x + 4.0 + at * cell;
        if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, 28.0 * s, 8.0 * s) { fill(pm, &path, fade(t.selected, a.min(1.0))); }
    }
    for (i, o) in opts.iter().enumerate() {
        let cx = x + 4.0 + i as f32 * cell;
        let k = if Some(i) == picked { 5 } else { 0 };
        let tw = p.width_k(o, 11.0 * s, k) / s;
        p.text_k(pm, o, (cx + (cell - tw) / 2.0) * s, (y + 18.0) * s, 11.0 * s, t.text, k);
    }
    cell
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
    let Some(path) = round_rect(x, y, w, h, r) else { return };
    fill(pm, &path, t.container);
    if let Some(pic) = pic {
        let k = (w / pic.width() as f32).max(h / pic.height() as f32);
        let (dx, dy) = (x + (w - pic.width() as f32 * k) / 2.0, y + (h - pic.height() as f32 * k) / 2.0);
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::from_row(k, 0.0, 0.0, k, dx, dy));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    if current { if let Some(inner) = round_rect(x + 1.5 * (h / h), y + 1.5, w - 3.0, h - 3.0, (r - 1.5).max(0.0)) { stroke(pm, &inner, t.accent, 3.0); } }
    else if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow); }
}

/// a card drawn onto the coverflow turned `turn` degrees about its upright middle, `size` big,
/// `op` strong, centred on `cx`, `cy` (as Qt's Rotation with the screen 1024 away). Straight on, a
/// plain copy; turned, column by column: each column of the screen finds the card's column it
/// shows and draws it as tall as its distance makes it. Its box (physical px)
#[allow(clippy::too_many_arguments)]
fn turned(pm: &mut PixmapMut, pic: &Pixmap, cx: f32, cy: f32, size: f32, turn: f32, op: f32, s: f32, clip: (f32, f32)) -> (f32, f32, f32, f32) {
    let (cw, ch) = (pic.width() as f32, pic.height() as f32);
    if turn.abs() < 0.05 && (size - 1.0).abs() < 0.002 {
        let (x, y) = ((cx - cw / 2.0).round(), (cy - ch / 2.0).round());
        blit(pm, pic, x as i32, y as i32, op, (clip.0.floor() as i32, clip.1.ceil() as i32));
        return (x, y, cw, ch);
    }
    if turn.abs() < 0.05 {
        let (w, h) = (cw * size, ch * size);
        let (x, y) = (cx - w / 2.0, cy - h / 2.0);
        let q = if (size - 1.0).abs() < 0.002 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
        let tr = if q == FilterQuality::Nearest { Transform::from_translate(x.round(), y.round()) } else { Transform::from_row(size, 0.0, 0.0, size, x, y) };
        // (cut at the room's sides)
        let mask = if x < clip.0 || x + w > clip.1 {
            let mut m = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(mm), Some(r)) = (&mut m, tiny_skia::Rect::from_ltrb(clip.0, 0.0, clip.1, pm.height() as f32)) { mm.fill_path(&tiny_skia::PathBuilder::from_rect(r), tiny_skia::FillRule::Winding, false, Transform::identity()); }
            m
        } else { None };
        pm.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint { opacity: op, quality: q, ..Default::default() }, tr, mask.as_ref());
        return (x, y, w, h);
    }
    let (sn, cs) = turn.to_radians().sin_cos();
    let d = 1024.0 * s;
    let f = |u: f32| d / (d - u * sn);
    let xs = |u: f32| cx + size * u * cs * f(u);
    let (xa, xb) = (xs(-cw / 2.0), xs(cw / 2.0));
    let (l, r) = (xa.min(xb).floor().max(clip.0).max(0.0) as i32, (xa.max(xb).ceil().min(clip.1) as i32).min(pm.width() as i32));
    let hmax = size * ch / 2.0 * f(-cw / 2.0).max(f(cw / 2.0));
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let sw = pic.width() as i32;
    let src = pic.data();
    let opk = (op.clamp(0.0, 1.0) * 256.0) as u32;
    let dst = pm.data_mut();
    for px in l..r {
        // (the card's column under this one: X - cx = size u cos f(u), solved for u)
        let a = (px as f32 + 0.5 - cx) / (size * cs * d);
        let u = a * d / (1.0 + a * sn);
        let sx = (u + cw / 2.0).floor() as i32;
        if sx < 0 || sx >= sw { continue; }
        let hh = size * ch / 2.0 * f(u);
        if hh < 0.5 { continue; }
        let (top, bot) = ((cy - hh).max(0.0), (cy + hh).min(dh as f32));
        let k = ch / (2.0 * hh);
        let mut py = top.floor() as i32;
        while (py as f32) < bot {
            if py >= 0 && py < dh {
                let sy = (((py as f32 + 0.5) - (cy - hh)) * k).floor() as i32;
                if sy >= 0 && sy < ch as i32 {
                    let si = ((sy * sw + sx) * 4) as usize;
                    let di = ((py * dw + px) * 4) as usize;
                    let sa = src[si + 3] as u32 * opk >> 8;
                    if sa > 0 {
                        let inv = 255 - sa;
                        for c in 0..3 { dst[di + c] = ((src[si + c] as u32 * opk >> 8) + (dst[di + c] as u32 * inv + 127) / 255).min(255) as u8; }
                        dst[di + 3] = (sa + (dst[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
                    }
                }
            }
            py += 1;
        }
    }
    let _ = dw;
    (l as f32, cy - hmax, (r - l) as f32, 2.0 * hmax)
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

/// where the coverflow puts a card `t` along its path (0 left edge … 0.5 middle … 1 right edge):
/// how far across (0–1), turned, how big, how far forward, how strong
fn flow_at(t: f32) -> (f32, f32, f32, f32, f32) {
    let stops: [(f32, f32, f32, f32, f32, f32); 5] = [(0.0, 0.0, 62.0, 0.6, 0.0, 0.3), (0.38, 0.33, 48.0, 0.78, 5.0, 0.75), (0.5, 0.5, 0.0, 1.0, 10.0, 1.0), (0.62, 0.67, -48.0, 0.78, 5.0, 0.75), (1.0, 1.0, -62.0, 0.6, 0.0, 0.3)];
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let k = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
            let l = |p: f32, q: f32| p + (q - p) * k;
            return (l(a.1, b.1), l(a.2, b.2), l(a.3, b.3), l(a.4, b.4), l(a.5, b.5));
        }
    }
    (1.0, -62.0, 0.6, 0.0, 0.3)
}

pub struct Ctx<'a> {
    pub current: Option<&'a str>,
    pub screens: &'a [String],
    pub aim: usize,
    pub dark: bool,
    pub live_sound: bool,
    pub live_pause: bool,
    pub dir: String,
    pub speed: f32,
}

/// the picker, drawn; its parts to click (logical) and the thumbnails it wants (keys for the worker)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State, cx: &Ctx) -> (Vec<(f32, f32, f32, f32, Hit)>, Vec<usize>) {
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    let mut want: Vec<usize> = Vec::new();
    let t = tones(p);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let header_hover = st.hover.filter(|h| matches!(h, Hit::Tab(_) | Hit::Wallhaven | Hit::Workshop | Hit::Aim(_) | Hit::View(_) | Hit::Mode(_) | Hit::Close));
    // (the header's marks: where each is going; while any moves, the header is drawn each frame)
    st.marks[0].aim(if st.online { if st.ws { 4 } else { 3 } } else { st.tab });
    st.marks[1].aim(cx.aim);
    st.marks[2].aim(if cx.dark { 0 } else { 1 });
    st.marks[3].aim(if st.flow { 0 } else { 1 });
    let mk = st.marks.iter().map(|m| if m.k.moving() { format!("{:.3}", m.k.now()) } else { String::new() }).collect::<Vec<_>>().join(",");
    let chrome_key = format!("{} {w}x{h} {s} {mk} {} {} {} {} {} {} {:?} {:?} {} {} {} {} {}", crate::finish::glass_stamp(), st.online, st.ws, st.tab, st.flow, cx.aim, cx.dark, header_hover, cx.screens, cx.dir, st.of(0).len(), st.of(1).len(), st.of(2).len(), p.colors.text_hex);
    let _a = crate::prof::Span::new("wp_chrome");
    let kept = CHROME.with(|c| c.borrow().as_ref().filter(|c| c.0 == chrome_key && c.1.len() == canvas.len()).map(|c| { canvas.copy_from_slice(&c.1); c.2.clone() }));
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return (hits, want) };
    if let Some(kh) = kept { hits = kh; } else {
    pm.data_mut().fill(0);
    hits.push((0.0, 0.0, wl, hl, Hit::Panel));
    // the panel
    if let Some(path) = round_rect(0.0, 0.0, w as f32, h as f32, 24.0 * s) { fill(&mut pm, &path, t.frame); if t.ow > 0.0 { stroke(&mut pm, &path, t.oc, t.ow * s); } }
    crate::finish::glass_pane(&mut pm, s, s, w as f32 - 2.0 * s, h as f32 - 2.0 * s, 23.0 * s);
    let (x0, y0, cwid) = (pad(), pad(), wl - 2.0 * pad());
    let hov = st.hover;
    // ── the header: 40 high ──
    let mid = y0 + 20.0;
    let mut x = x0;
    crate::cc::glyph_f(p, &mut pm, "wallpaper", x + 11.0, mid, 22.0, t.accent, s, true);
    x += 22.0 + 5.0;
    x += p.text_k(&mut pm, "Wallpaper", x * s, mid * s, 18.0 * s, t.text, 5) / s - x + 5.0 + 10.0;
    let tab_opts = ["Pictures", "Live", "Favourites"];
    let tab_hover = match hov { Some(Hit::Tab(i)) => Some(i), _ => None };
    let cell = segmented_m(p, &mut pm, &t, x, y0 + 2.0, 330.0, &tab_opts, if st.online { None } else { Some(st.tab) }, &st.marks[0].marks(3), tab_hover, s);
    for i in 0..3 { hits.push((x + 4.0 + i as f32 * cell, y0 + 2.0, cell, 36.0, Hit::Tab(i))); }
    x += 330.0 + 5.0;
    {
        let tw = p.width("Wallhaven", 11.0 * s) / s;
        let bw = 18.0 + 6.0 + tw + 26.0;
        let on = st.online && !st.ws;
        let a = st.marks[0].alpha(3);
        if let Some(path) = round_rect(x * s, (y0 + 2.0) * s, bw * s, 36.0 * s, 10.0 * s) { fill(&mut pm, &path, if hov == Some(Hit::Wallhaven) && !on { t.high } else { t.container }); if a > 0.002 { fill(&mut pm, &path, fade(t.selected, a.min(1.0))); } }
        crate::cc::glyph_f(p, &mut pm, "travel_explore", x + 13.0 + 9.0, mid, 18.0, t.text, s, false);
        p.text_k(&mut pm, "Wallhaven", (x + 13.0 + 24.0) * s, mid * s, 11.0 * s, t.text, if on { 5 } else { 0 });
        hits.push((x, y0 + 2.0, bw, 36.0, Hit::Wallhaven));
        x += bw + 5.0;
        // (the Steam Workshop: Wallpaper Engine's video wallpapers)
        let on = st.online && st.ws;
        let bw = 18.0 + 6.0 + p.width("Workshop", 11.0 * s) / s + 26.0;
        let a = st.marks[0].alpha(4);
        if let Some(path) = round_rect(x * s, (y0 + 2.0) * s, bw * s, 36.0 * s, 10.0 * s) { fill(&mut pm, &path, if hov == Some(Hit::Workshop) && !on { t.high } else { t.container }); if a > 0.002 { fill(&mut pm, &path, fade(t.selected, a.min(1.0))); } }
        crate::cc::glyph_f(p, &mut pm, "sports_esports", x + 13.0 + 9.0, mid, 18.0, t.text, s, false);
        p.text_k(&mut pm, "Workshop", (x + 13.0 + 24.0) * s, mid * s, 11.0 * s, t.text, if on { 5 } else { 0 });
        hits.push((x, y0 + 2.0, bw, 36.0, Hit::Workshop));
        x += bw + 5.0;
    }
    if cx.screens.len() > 1 {
        x += 10.0;
        x += p.text_k(&mut pm, "Set on", x * s, mid * s, 11.0 * s, t.sub, 0) / s - x + 5.0;
        let mut opts: Vec<&str> = vec!["All"];
        opts.extend(cx.screens.iter().map(|x| x.as_str()));
        let sw = 90.0 * opts.len() as f32;
        let aim_hover = match hov { Some(Hit::Aim(i)) => Some(i), _ => None };
        let c2 = segmented_m(p, &mut pm, &t, x, y0 + 2.0, sw, &opts, Some(cx.aim), &st.marks[1].marks(opts.len()), aim_hover, s);
        for i in 0..opts.len() { hits.push((x + 4.0 + i as f32 * c2, y0 + 2.0, c2, 36.0, Hit::Aim(i))); }
        x += sw + 5.0;
    }
    // (from the right: close, dark or light, coverflow or grid)
    let mut rx = x0 + cwid - 36.0;
    if hov == Some(Hit::Close) { if let Some(path) = round_rect(rx * s, (y0 + 2.0) * s, 36.0 * s, 36.0 * s, 10.0 * s) { fill(&mut pm, &path, t.high); } }
    crate::cc::glyph_f(p, &mut pm, "close", rx + 18.0, mid, 20.0, t.text, s, false);
    hits.push((rx, y0 + 2.0, 36.0, 36.0, Hit::Close));
    rx -= 5.0 + 160.0;
    let mode_hover = match hov { Some(Hit::Mode(d)) => Some(if d { 0 } else { 1 }), _ => None };
    let c3 = segmented_m(p, &mut pm, &t, rx, y0 + 2.0, 160.0, &["Dark", "Light"], Some(if cx.dark { 0 } else { 1 }), &st.marks[2].marks(2), mode_hover, s);
    hits.push((rx + 4.0, y0 + 2.0, c3, 36.0, Hit::Mode(true)));
    hits.push((rx + 4.0 + c3, y0 + 2.0, c3, 36.0, Hit::Mode(false)));
    if st.tab == 0 && !st.online {
        rx -= 5.0 + 180.0;
        let view_hover = match hov { Some(Hit::View(f)) => Some(if f { 0 } else { 1 }), _ => None };
        let c4 = segmented_m(p, &mut pm, &t, rx, y0 + 2.0, 180.0, &["Coverflow", "Grid"], Some(if st.flow { 0 } else { 1 }), &st.marks[3].marks(2), view_hover, s);
        hits.push((rx + 4.0, y0 + 2.0, c4, 36.0, Hit::View(true)));
        hits.push((rx + 4.0 + c4, y0 + 2.0, c4, 36.0, Hit::View(false)));
    }
    // (what's in the tab: in between, cut to the room)
    {
        let pics = st.of(0).len();
        let info = if st.online && st.ws { "Wallpaper Engine's video wallpapers on the Steam Workshop   ·   subscribe in Steam and it goes on by itself".to_string() } else if st.online { format!("wallhaven.cc   ·   {}", crate::i18n::trf("The download button saves it to {} and puts it on", &[&cx.dir])) } else { match st.tab {
            1 => { let n = st.of(1).len(); format!("{}   ·   {}", if n == 1 { crate::i18n::tr("1 live wallpaper").to_string() } else { crate::i18n::trf("{} live wallpapers", &[&n]) }, crate::i18n::tr("Hover to preview")) }
            2 => { let n = st.of(2).len(); format!("{}   ·   {}", if n == 1 { crate::i18n::tr("1 favourite").to_string() } else { crate::i18n::trf("{} favourites", &[&n]) }, crate::i18n::tr("S or the star to add or remove")) }
            _ => format!("{}   ·   {}", cx.dir, crate::i18n::trf("{} pictures", &[&pics])),
        } };
        let room = (rx - 5.0 - (x + 8.0)) * s;
        let mut info = info;
        info = p.fit(&info, 11.0 * s, 0, room);
        if room > 20.0 { p.text_k(&mut pm, &info, (x + 8.0) * s, mid * s, 11.0 * s, t.sub, 0); }
    }
    CHROME.with(|c| *c.borrow_mut() = Some((chrome_key.clone(), pm.data_mut().to_vec(), hits.clone())));
    }
    let (x0, y0, cwid) = (pad(), pad(), wl - 2.0 * pad());
    // ── the tab's content: under the header; sliding in from the side it's on ──
    let body_y = y0 + 40.0 + 12.0;
    let body_h = hl - pad() - body_y;
    let k = st.tab_k.now();
    let shift = (st.tab as f32 - st.tab_from as f32).signum() * 70.0 * (1.0 - k);
    drop(_a);
    let _b = crate::prof::Span::new("wp_body");
    // (still, and not the live tab with its bar: straight onto the panel, on the rows the body has)
    if k >= 0.999 && (st.tab != 1 || st.online) {
        let (r0, r1) = (((body_y * s).round() as usize).min(h as usize), (((body_y + body_h) * s).round() as usize).min(h as usize));
        let mut bhits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
        {
            let data = pm.data_mut();
            let rows = &mut data[r0 * w as usize * 4..r1 * w as usize * 4];
            if let Some(mut b) = PixmapMut::from_bytes(rows, w, (r1 - r0) as u32) {
                match st.tab {
                    _ if st.online && st.ws => ws_view(p, &mut b, &t, st, x0, cwid, body_h, s, &mut bhits),
                    _ if st.online => wh_view(p, &mut b, &t, st, x0, cwid, body_h, s, &mut bhits),
                    0 if st.flow => flow_view(p, &mut b, &t, st, cx, x0, cwid, body_h, s, &mut bhits, &mut want),
                    tab => grid_view(p, &mut b, &t, st, cx, tab, x0, cwid, body_h, s, &mut bhits, &mut want),
                }
            }
        }
        for (bx, by, bw, bh, hit) in bhits {
            let (ty, tb) = (by.max(0.0), (by + bh).min(body_h));
            if tb > ty { hits.push((bx + x0, ty + body_y, bw, tb - ty, hit)); }
        }
        card_menu(p, &mut pm, &t, st, cx, wl, hl, s, &mut hits);
        if progress < 0.999 {
            let kk = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * kk / 255) as u8; }
        }
        return (hits, want);
    }
    let (bw_, bh_) = ((cwid * s).ceil() as u32, (body_h * s).ceil() as u32);
    let mut body = BODY.with(|b| b.borrow_mut().take()).filter(|b| b.width() == bw_.max(1) && b.height() == bh_.max(1)).or_else(|| Pixmap::new(bw_.max(1), bh_.max(1)));
    let Some(mut body) = body.take() else { return (hits, want) };
    body.fill(Color::TRANSPARENT);
    let mut bhits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    {
        let mut b = body.as_mut();
        match st.tab {
            0 if st.flow => flow_view(p, &mut b, &t, st, cx, 0.0, cwid, body_h, s, &mut bhits, &mut want),
            tab => grid_view(p, &mut b, &t, st, cx, tab, 0.0, cwid, body_h, s, &mut bhits, &mut want),
        }
    }
    let op = if k < 0.999 { k } else { 1.0 };
    // (row copies: tiny-skia's general draw was 5 ms a frame for this)
    blit(&mut pm, &body, ((x0 + shift) * s).round() as i32, (body_y * s).round() as i32, op, (0, i32::MAX));
    BODY.with(|b| *b.borrow_mut() = Some(body));
    for (bx, by, bw, bh, hit) in bhits {
        // (only what's in the room: a card scrolled half away answers for its part in view)
        let (ty, tb) = ((by).max(0.0), (by + bh).min(body_h));
        if tb > ty { hits.push((bx + x0 + shift, ty + body_y, bw, tb - ty, hit)); }
    }
    card_menu(p, &mut pm, &t, st, cx, wl, hl, s, &mut hits);
    if progress < 0.999 {
        let kk = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * kk / 255) as u8; }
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
    else { v.push(("delete", "Move to Trash".to_string(), MenuDo::Trash, true, true)); }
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

/// a column range of a picture laid over the canvas with rounded corners (`r`), darkened by
/// `dim` (256: as it is): a tall strip of a wide picture, its middle part
#[allow(clippy::too_many_arguments)]
fn strip(pm: &mut PixmapMut, pic: &Pixmap, sx0: i32, sw: i32, ph: i32, dx: i32, dy: i32, r: f32, dim: u32, clip: (i32, i32)) {
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let pw = pic.width() as i32;
    let source_top = (pic.height() as i32 - ph) / 2;
    let src = pic.data();
    let dst = pm.data_mut();
    for row in 0..ph {
        let y = dy + row;
        if y < 0 || y >= dh { continue; }
        // (how far in the corners cut this row)
        let cy = if (row as f32) < r { r - row as f32 - 0.5 } else if (row as f32) > ph as f32 - r { row as f32 + 0.5 - (ph as f32 - r) } else { 0.0 };
        let inset = if cy > 0.0 { r - (r * r - cy * cy).max(0.0).sqrt() } else { 0.0 };
        let (a, b) = ((dx as f32 + inset).ceil() as i32, (dx as f32 + sw as f32 - inset).floor() as i32);
        let (a, b) = (a.max(clip.0).max(0), b.min(clip.1).min(dw));
        if b <= a { continue; }
        let (s0, s1) = (sx0 + (a - dx), sx0 + (b - dx));
        let (s0, s1) = (s0.clamp(0, pw), s1.clamp(0, pw));
        if s1 <= s0 { continue; }
        let a = dx + (s0 - sx0);
        let sr = &src[(((source_top + row) * pw + s0) * 4) as usize..(((source_top + row) * pw + s1) * 4) as usize];
        let dr = &mut dst[((y * dw + a) * 4) as usize..((y * dw + a + (s1 - s0)) * 4) as usize];
        if dim >= 256 { dr.copy_from_slice(sr); }
        else { for (d, sp) in dr.chunks_exact_mut(4).zip(sr.chunks_exact(4)) { d[0] = (sp[0] as u32 * dim >> 8) as u8; d[1] = (sp[1] as u32 * dim >> 8) as u8; d[2] = (sp[2] as u32 * dim >> 8) as u8; d[3] = sp[3]; } }
    }
}

/// the pictures as tall strips side by side, the picked one opened out wide in the middle; the
/// strips around it narrow as they get further, its name and where it is under it
#[allow(clippy::too_many_arguments)]
fn flow_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, want: &mut Vec<usize>) {
    let pics = st.of(0);
    let n = pics.len();
    if n == 0 { empty(p, pm, t, ox, w, h, "wallpaper", "No pictures yet", "Put pictures in your wallpapers folder (Settings → Wallpaper) and they show up here.", s); return; }
    let fh = h - 34.0;
    let big = (w * 0.60).min((fh - 24.0) * 1.65);
    let card_h = big / 1.65;
    let narrow = (w * 0.135).clamp(70.0, 212.0);
    let gap = (w * 0.011).clamp(8.0, 18.0);
    let at = st.flow_at.now();
    let base = at.floor() as i64;
    let reach = ((w / 2.0) / (narrow + gap)).ceil() as i64 + 2;
    let ks: Vec<i64> = ((base - reach)..=(base + reach + 1)).filter(|k| n >= 2 * reach as usize + 2 || ((*k - base).abs() as usize) <= n / 2).collect();
    // (each one's width: wide as it nears the middle)
    let open = |k: i64| (1.0 - (k as f32 - at).abs()).clamp(0.0, 1.0);
    let ease = |e: f32| e * e * (3.0 - 2.0 * e);
    let width = |k: i64| narrow + (big - narrow) * ease(open(k));
    // (lined up, then moved so the point where `at` is sits in the middle)
    let mut lefts: Vec<(i64, f32, f32)> = Vec::new();
    let mut x = 0.0;
    for &k in &ks { let wk = width(k); lefts.push((k, x, wk)); x += wk + gap; }
    let centre_of = |k: i64| lefts.iter().find(|l| l.0 == k).map(|l| l.1 + l.2 / 2.0).unwrap_or(0.0);
    let frac = at - base as f32;
    let here = centre_of(base) + (centre_of(base + 1) - centre_of(base)) * frac;
    let shift = w / 2.0 - here;
    let (pcw, pch) = ((big * s).round() as u32, (card_h * s).round() as u32);
    let hero_top = (fh - card_h) / 2.0;
    let mid_k = st.flow_to.round() as i64;
    let centre = at.round() as i64;
    let index = |k: i64| pics[k.rem_euclid(n as i64) as usize];
    let mut keep: Vec<usize> = ((base - reach - 2)..=(base + reach + 3)).map(index).collect();
    // Decode the destination and its nearest neighbours before the outer strips.
    for k in [mid_k, centre, mid_k - 1, mid_k + 1, centre - 1, centre + 1] {
        let idx = index(k);
        keep.push(idx);
        for key in [idx, idx | BIG_KEY] {
            if !st.thumbs.contains_key(&key) && !want.contains(&key) { want.push(key); }
        }
    }
    let clip = ((ox * s).floor() as i32, ((ox + w) * s).ceil() as i32);
    for &(k, lx, wk) in &lefts {
        let x0 = lx + shift;
        if x0 + wk < -2.0 || x0 > w + 2.0 { continue; }
        let idx = index(k);
        let current = cx.current == Some(st.list[idx].to_string_lossy().as_ref());
        let bigt = st.thumbs.get(&(idx | BIG_KEY)).and_then(Option::as_ref);
        if bigt.is_none() && !st.thumbs.contains_key(&idx) && !want.contains(&idx) { want.push(idx); }
        let pic = bigt.or_else(|| st.thumbs.get(&idx).and_then(Option::as_ref));
        let stamp = if bigt.is_some() { 2 } else if pic.is_some() { 1 } else { 0 };
        if st.cards.get(&idx).is_none_or(|c| c.1 != stamp || c.2.width() != pcw || c.2.height() != pch) {
            let Some(mut cp) = Pixmap::new(pcw.max(1), pch.max(1)) else { continue };
            card(&mut cp.as_mut(), t, pic, 0.0, 0.0, pcw as f32, pch as f32, 0.0, false);
            st.cards.insert(idx, (false, stamp, cp));
        }
        let Some((_, _, cp)) = st.cards.get(&idx) else { continue };
        let e = open(k);
        let sw = (wk * s).round() as i32;
        let distance = (k as f32 - at).abs();
        let depth = ease((1.0 - distance / 2.0).clamp(0.0, 1.0));
        let tile_h = card_h * (0.52 + 0.48 * depth);
        let top = hero_top + (card_h - tile_h) / 2.0;
        let tile_px = (tile_h * s).round() as i32;
        let dim = (256.0 * (0.76 + 0.24 * depth)) as u32;
        let (dx, dy) = (((ox + x0) * s).round() as i32, (top * s).round() as i32);
        strip(pm, cp, (pcw as i32 - sw) / 2, sw, tile_px, dx, dy, 14.0 * s, dim, clip);
        if current {
            if let Some(path) = round_rect(dx as f32 + 1.5, dy as f32 + 1.5, sw as f32 - 3.0, tile_px as f32 - 3.0, 14.0 * s - 1.5) { stroke(pm, &path, t.accent, 3.0); }
            if e > 0.6 { bubble(p, pm, t, ox + x0 + wk - 12.0 - 14.0, top + 12.0 + 14.0, 28.0, s); }
        }
        let hit = if k == mid_k { Hit::Card(idx) } else { Hit::Step(k - mid_k) };
        hits.push((x0, top, wk, tile_h, hit));
        if k == mid_k && e > 0.9 {
            let fav = st.favs.iter().any(|f| *f == st.list[idx].to_string_lossy());
            let (sx, sy) = (ox + x0 + 12.0, top + 12.0);
            star(p, pm, t, sx, sy, fav, true, s);
            hits.push((sx - ox, sy, 30.0, 30.0, Hit::Star(idx)));
        }
    }
    st.cards.retain(|k, _| keep.contains(k));
    st.thumbs.retain(|k, _| keep.contains(&(*k & !BIG_KEY)));
    let i = centre.rem_euclid(n as i64) as usize;
    let name = name_of(&st.list[pics[i]], true);
    let label = format!("{name}   ·   {} / {n}", i + 1);
    let lw = p.width(&label, 11.0 * s) / s;
    p.text_k(pm, &label, ((w - lw) / 2.0 + ox) * s, (hero_top + card_h + 24.0) * s, 11.0 * s, t.sub, 0);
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

/// a grid: the pictures five across, the live ones three (with their bar of buttons), the favourites four
#[allow(clippy::too_many_arguments)]
fn grid_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, tab: usize, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, want: &mut Vec<usize>) {
    let items = st.of(tab);
    let top = if tab == 1 { 40.0 + 12.0 } else { 0.0 };
    let gh = h - top;
    if items.is_empty() {
        let (icon, title, sub) = match tab {
            1 => ("animated_images", "No live wallpapers yet", "Add a video (mp4, webm, mkv, mov) or a GIF and it plays behind your windows, or get some from Wallpaper Engine: the video wallpapers you subscribe to in Steam show up here by themselves."),
            2 => ("star", "No favourites yet", "Star a wallpaper (the star in a card's corner, or S on the one you're on) and it shows up here. The playlist can play just your favourites too."),
            _ => ("wallpaper", "No pictures yet", "Put pictures in your wallpapers folder (Settings → Wallpaper) and they show up here."),
        };
        empty(p, pm, t, ox, w, h, icon, title, sub, s);
        if tab != 1 { return; }
    }
    let (cols, ratio, margin) = match tab { 1 => (3usize, 0.6, 6.0), 2 => (4, 0.62, 6.0), _ => (5, 0.64, 5.0) };
    let cw = w / cols as f32;
    let ch = cw * ratio;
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
    // (eased towards where it's going, a little more each frame)
    let d = st.scroll_to[tab] - st.scroll[tab];
    st.scroll[tab] += if d.abs() < 0.5 { d } else { d * 0.3 };
    let sc = st.scroll[tab];
    let first = ((sc / ch).floor().max(0.0) as usize) * cols;
    let last = ((((sc + gh) / ch).ceil() as usize + 1) * cols).min(items.len());
    let mut keep = Vec::new();
    // (the grid cut to its room)
    let gx0 = 0.0;
    let _ = gx0;
    {
        let lm: &mut PixmapMut = pm;
        for (n, &idx) in items.iter().enumerate().take(last).skip(first.saturating_sub(cols)) {
            keep.push(idx);
            let (gx, gy) = (ox + (n % cols) as f32 * cw, top + (n / cols) as f32 * ch - sc);
            let (x, y, ww, hh) = (gx + margin, gy + margin, cw - 2.0 * margin, ch - 2.0 * margin);
            let path = &st.list[idx];
            let current = cx.current == Some(path.to_string_lossy().as_ref());
            let keyed = st.keyed && st.sel[tab] == n;
            let live = moving(path);
            let size_key = if tab == 1 || (tab == 2 && cw * s > SMALL.0 as f32) { idx | BIG_KEY } else { idx };
            if !st.thumbs.contains_key(&size_key) { want.push(size_key); }
            // (a look, not a copy: copying every card's picture each frame was most of a frame)
            let has_pic = st.thumbs.get(&size_key).is_some_and(|x| x.is_some());
            let hot = matches!(st.hover, Some(Hit::Card(i)) | Some(Hit::Star(i)) if i == idx);
            let r = (hh / 2.0).min(16.0);
            // (drawn once at its size, then copied: scaling every card again each frame was slow)
            let (tw_, th_) = ((ww * s).round() as u32, (hh * s).round() as u32);
            let stamp = (has_pic as u32) << 1 | ((size_key >= BIG_KEY) as u32) << 2 | tw_ << 3;
            let ring = current || keyed;
            if st.tiles.get(&idx).is_none_or(|c| c.0 != ring || c.1 != stamp) {
                if let Some(mut tp) = Pixmap::new(tw_.max(1), th_.max(1)) {
                    let pic = st.thumbs.get(&size_key).and_then(|x| x.as_ref());
                    card(&mut tp.as_mut(), t, pic, 0.0, 0.0, tw_ as f32, th_ as f32, r * s, ring);
                    st.tiles.insert(idx, (ring, stamp, tp));
                }
            }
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
                // (a dark fall at the bottom with its name, LIVE or GIF in the corner: made once)
                let ostamp = tw_ << 12 | th_.min(4095);
                if st.overlays.get(&idx).is_none_or(|o| o.0 != ostamp) {
                    if let Some(mut op) = Pixmap::new(tw_.max(1), th_.max(1)) {
                        let mut om = op.as_mut();
                        let (x, y) = (0.0, 0.0);
                        if let Some(path_) = round_rect(x * s, (y + hh * 0.58) * s, ww * s, hh * 0.42 * s, 0.0) {
                            let mut paint = tiny_skia::Paint::default();
                            paint.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, (y + hh * 0.58) * s), tiny_skia::Point::from_xy(0.0, (y + hh) * s), vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 153))], tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(paint.shader);
                            let mut cm = tiny_skia::Mask::new(tw_.max(1), th_.max(1));
                            if let (Some(m), Some(rp)) = (&mut cm, round_rect(0.0, 0.0, tw_ as f32, th_ as f32, r * s)) { m.fill_path(&rp, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                            om.fill_path(&path_, &paint, tiny_skia::FillRule::Winding, Transform::identity(), cm.as_ref());
                        }
                        let mut nm = name_of(path, false);
                        let room = (ww - 24.0) * s;
                        nm = p.fit(&nm, 11.0 * s, 5, room);
                        p.text_k(&mut om, &nm, (x + 12.0) * s, (y + hh - 12.0 - 7.0) * s, 11.0 * s, Color::WHITE, 5);
                        let word = if path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("gif")) { "GIF" } else { "LIVE" };
                        let bwid = 7.0 + 5.0 + p.width_k(word, 10.0 * s, 5) / s + 18.0;
                        if let Some(bp) = round_rect((x + 10.0) * s, (y + 10.0) * s, bwid * s, 22.0 * s, 11.0 * s) { fill(&mut om, &bp, Color::from_rgba8(0, 0, 0, 140)); }
                        if let Some(dp) = round_rect((x + 19.0) * s, (y + 17.5) * s, 7.0 * s, 7.0 * s, 3.5 * s) { fill(&mut om, &dp, Color::from_rgba8(0xff, 0x5a, 0x6e, 255)); }
                        p.text_k(&mut om, word, (x + 31.0) * s, (y + 21.0) * s, 10.0 * s, Color::WHITE, 5);
                        if !p.waits_for(&name_of(path, false)) { st.overlays.insert(idx, (ostamp, op)); }
                    }
                }
                if let Some((_, op)) = st.overlays.get(&idx) { blit(lm, op, (x * s).round() as i32, (y * s).round() as i32, 1.0, (0, i32::MAX)); }
            }
            if current && (tab != 0) { bubble(p, lm, t, x + ww - 10.0 - 13.0, y + 10.0 + 13.0, 26.0, s); }
            let fav = st.favs.iter().any(|f| *f == path.to_string_lossy());
            let (sx, sy) = (x + if tab == 0 { 5.0 } else { 6.0 }, y + if live { 34.0 } else if tab == 0 { 5.0 } else { 6.0 });
            star(p, lm, t, sx, sy, fav, hot, s);
            hits.push((gx - ox, gy, cw, ch, Hit::Card(idx)));
            if fav || hot { hits.push((sx - ox, sy, 30.0, 30.0, Hit::Star(idx))); }
        }
    }
    if tab == 1 {
        // (cards scrolled up under it: gone there)
        let cut = ((top * s).round() as usize * pm.width() as usize * 4).min(pm.data_mut().len());
        pm.data_mut()[..cut].fill(0);
        // the live tab's bar: add a video, its folder, sound, pausing under fullscreen apps
        let mid = 20.0;
        let bw = crate::prefs::button_w(p, "Add video…", "add", s);
        let hk = (st.hover == Some(Hit::LiveAdd)) as u8 as f32;
        crate::prefs::button(p, pm, 0.0, mid, bw, "Add video…", "add", t.accent, t.on_accent, hk, 0.0, s);
        hits.push((0.0, 0.0, bw, 40.0, Hit::LiveAdd));
        let bw2 = crate::prefs::button_w(p, "Open folder", "folder_open", s);
        let hk2 = (st.hover == Some(Hit::LiveOpen)) as u8 as f32;
        crate::prefs::button(p, pm, bw + 8.0, mid, bw2, "Open folder", "folder_open", t.highest, t.text, hk2, 0.0, s);
        hits.push((bw + 8.0, 0.0, bw2, 40.0, Hit::LiveOpen));
        // (Wallpaper Engine: its Workshop, where a subscribe is all it takes; "Workshop" when there's little room)
        let we_label = if w >= 980.0 { "Wallpaper Engine" } else { "Workshop" };
        let bw3 = crate::prefs::button_w(p, we_label, "travel_explore", s);
        let hk3 = (st.hover == Some(Hit::LiveWe)) as u8 as f32;
        crate::prefs::button(p, pm, bw + bw2 + 16.0, mid, bw3, we_label, "travel_explore", t.highest, t.text, hk3, 0.0, s);
        hits.push((bw + bw2 + 16.0, 0.0, bw3, 40.0, Hit::LiveWe));
        // (the gear, at the edge: sound, pausing and this wallpaper's own frame rate, quality and
        // the rest, in the side menu)
        let gx = w - 40.0;
        if let Some(path) = round_rect(gx * s, 0.0, 40.0 * s, 40.0 * s, 10.0 * s) { fill(pm, &path, if st.side_on(1) { t.selected } else if st.hover == Some(Hit::LiveTune) { t.high } else { t.container }); }
        crate::cc::glyph_f(p, pm, "settings", gx + 20.0, mid, 20.0, t.text, s, false);
        hits.push((gx, 0.0, 40.0, 40.0, Hit::LiveTune));
        if st.side == 1 { let k = st.side_k.now(); side_layer(pm, k, st.side_k.goal() > 0.5, s, w - 340.0f32.min(w * 0.6), hits, |pm, hits| tune_panel(p, pm, t, st, cx, w, h, s, hits)); }
    }
    // (thumbnails far from view let go)
    let lo = first.saturating_sub(cols * 8);
    let hi = (last + cols * 8).min(items.len());
    let near: std::collections::HashSet<usize> = items[lo..hi].iter().copied().collect();
    if tab != 0 || !st.flow { st.thumbs.retain(|k, _| near.contains(&(*k & !BIG_KEY))); }
    let lo2 = first.saturating_sub(cols * 3);
    let hi2 = (last + cols * 3).min(items.len());
    let near2: std::collections::HashSet<usize> = items[lo2..hi2].iter().copied().collect();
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
pub static LOCAL_SCROLL: std::sync::Mutex<[f32; 3]> = std::sync::Mutex::new([0.0; 3]);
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
                let ok = std::process::Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "20", "-A", "Monolith", "-o", &part, &url]).status().is_ok_and(|s| s.success());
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
        let out = std::process::Command::new("curl").args(["-fsS", "--proto", "=https", "--max-time", "25", "-A", "Monolith", &url]).output();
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
                if d.stale { d.phase = "done"; return; }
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
    let (n, aim) = (ask(), take_aim());
    let profile = crate::settings::get("profile.current");
    redraw();
    std::thread::spawn(move || {
        let ext = url.rsplit('.').next().map(|e| e.to_lowercase()).filter(|e| ["jpg", "jpeg", "png", "webp"].contains(&e.as_str())).unwrap_or_else(|| "jpg".into());
        let d = dir();
        let _ = std::fs::create_dir_all(&d);
        let f = d.join(format!("wallhaven-{id}.{ext}"));
        let part = d.join(format!("wallhaven-{id}.{ext}.part"));
        let ok = f.is_file() && std::fs::metadata(&f).is_ok_and(|m| m.len() > 0) || {
            let r = std::process::Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "180", "-A", "Monolith", "-o"]).arg(&part).arg(&url).status().is_ok_and(|s| s.success());
            if r { std::fs::rename(&part, &f).is_ok() } else { let _ = std::fs::remove_file(&part); false }
        };
        if ok && ASKS.load(std::sync::atomic::Ordering::SeqCst) == n && crate::settings::raw()["profile"]["current"] == profile { set_to(&f, &aim); }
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
    let field_w = (w - 360.0 - 270.0 - fit_w - 30.0).max(200.0);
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
        if typing.is_some() && !sh.starts_with('…') {
            let tid = crate::draw::mid("typed-wallhaven", 0);
            let end = p.typed(pm, tid, &text, (ox + 14.0) * s, mid * s, 12.0 * s, t.text, 0) / s;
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
    let c = segmented_h(p, pm, t, ox + x, 0.0, 360.0, 40.0, &["Top", "Latest", "Most viewed", "Random"], sorts.iter().position(|x| *x == st.wh.sort), sh, s);
    for i in 0..4 { hits.push((x + 4.0 + i as f32 * c, 0.0, c, 40.0, Hit::WhSort(i))); }
    x += 370.0;
    let cats = ["100", "010", "110"];
    let ch_ = match st.hover { Some(Hit::WhCats(i)) => Some(i), _ => None };
    let c2 = segmented_h(p, pm, t, ox + x, 0.0, 270.0, 40.0, &["General", "Anime", "Both"], cats.iter().position(|x| *x == st.wh.cats), ch_, s);
    for i in 0..3 { hits.push((x + 4.0 + i as f32 * c2, 0.0, c2, 40.0, Hit::WhCats(i))); }
    x += 280.0;
    if let Some(path) = round_rect((ox + x) * s, 0.0, fit_w * s, 40.0 * s, 10.0 * s) { fill(pm, &path, if st.wh.fit { t.selected } else if st.hover == Some(Hit::WhFit) { t.high } else { t.container }); }
    crate::cc::glyph_f(p, pm, if st.wh.fit { "check" } else { "fit_screen" }, ox + x + 12.0 + 9.0, mid, 18.0, t.text, s, false);
    p.text_k(pm, fit_label, (ox + x + 12.0 + 24.0) * s, mid * s, 11.0 * s, t.text, 0);
    hits.push((x, 0.0, fit_w, 40.0, Hit::WhFit));
    // the results
    let top = 40.0 + 14.0;
    let gh = h - top;
    let now = std::time::Instant::now();
    let spin = (st.born.elapsed().as_secs_f32() * 360.0) % 360.0;
    let shimmer = (st.born.elapsed().as_secs_f32() / 1.4).fract();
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
        let mut anim = d.phase == "loading" || d.phase == "more" || d.downloads.values().any(|x| *x == "loading");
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
                st.wh_anim = true;
                break 'res;
            }
            let (icon, title, sub) = match d.phase {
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
        let dd = st.wh_scroll_to - st.wh_scroll;
        st.wh_scroll += if dd.abs() < 0.5 { dd } else { dd * 0.3 };
        let sc = st.wh_scroll;
        st.wh_more = d.phase == "done" && !d.stale && d.page < d.last && sc + gh > rows as f32 * chh - chh * 1.5;
        let first = ((sc / chh).floor().max(0.0) as usize) * 4;
        let last = ((((sc + gh) / chh).ceil() as usize + 1) * 4).min(d.items.len());
        let speed = crate::draw::anim_speed().max(0.05);
        // (cards made for about a millisecond and a half a frame at most: a long way scrolled at once
        // doesn't stop it, the rest come on the next frames)
        let mut make_ms = 0.0;
        for n in first..last {
            let it = &d.items[n];
            // (each one rises in as it first shows, one after another; its picture fades in as it comes)
            let born = *st.wh_seen.entry(it.id.clone()).or_insert_with(|| now + std::time::Duration::from_millis(((n % 12) as u64 * 35).min(400)));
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
            if te < 1.0 { anim = true; }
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
            anim = true;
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
        if st.side == 2 { let k = st.side_k.now(); side_layer(pm, k, st.side_k.goal() > 0.5, s, ox + w - 340.0f32.min(w * 0.6), hits, |pm, hits| res_panel(p, pm, t, st, ox, w, h, s, hits)); }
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
    let sort_w = 560.0;
    let nf = st.ws_q.filters_on();
    let f_label = if nf > 0 { crate::i18n::trf("Filters · {}", &[&(nf)]) } else { "Filters".to_string() };
    let f_w = 18.0 + 6.0 + p.width(&f_label, 11.0 * s) / s + 26.0;
    let field_w = (w - sort_w - f_w - 40.0 - 30.0).max(200.0);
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
        if typing.is_some() && !sh.starts_with('…') {
            let tid = crate::draw::mid("typed-workshop", 0);
            let end = p.typed(pm, tid, &text, (ox + 14.0) * s, mid * s, 12.0 * s, t.text, 0) / s;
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
    let spin = (st.born.elapsed().as_secs_f32() * 360.0) % 360.0;
    let shimmer = (st.born.elapsed().as_secs_f32() / 1.4).fract();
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
        let mut anim = d.phase == "loading" || d.phase == "more" || !d.pending.is_empty();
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
                st.wh_anim = true;
                break 'res;
            }
            let err = d.phase == "error";
            let (icon, title, sub) = if err { ("cloud_off", "The Workshop didn't answer", d.error.clone()) } else { ("image_search", "Nothing found", if st.ws_q.filters_on() > 0 { "Try other words, or fewer filters.".to_string() } else { "Try other words.".to_string() }) };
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
        let dd = st.wh_scroll_to - st.wh_scroll;
        st.wh_scroll += if dd.abs() < 0.5 { dd } else { dd * 0.3 };
        let sc = st.wh_scroll;
        st.wh_more = d.phase == "done" && !d.stale && d.page < d.last && sc + gh > rows as f32 * chh - chh * 1.5;
        let first = ((sc / chh).floor().max(0.0) as usize) * 4;
        let last = ((((sc + gh) / chh).ceil() as usize + 1) * 4).min(d.items.len());
        let speed = crate::draw::anim_speed().max(0.05);
        let current = crate::settings::get("wallpaper.path").as_str().unwrap_or_default().to_string();
        let mut make_ms = 0.0;
        for n in first..last {
            let it = &d.items[n];
            let key_id = format!("ws:{}", it.id);
            let born = *st.wh_seen.entry(key_id.clone()).or_insert_with(|| now + std::time::Duration::from_millis(((n % 12) as u64 * 35).min(400)));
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
            if te < 1.0 { anim = true; }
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
                    let nm = fit_text(p, &it.title, 11.5 * s, 5, room);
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
            let pending = d.pending.contains(&it.id);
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
        if d.stale || d.phase == "loading" { stale_spin = true; anim = true; }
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
    fn a_new_install_starts_with_the_first_still_picture() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(first_of(&[p("/w/Live/a.mp4"), p("/w/b.gif"), p("/w/c.jpg"), p("/w/d.png")]), Some(&p("/w/c.jpg")));
        assert_eq!(first_of(&[p("/w/Live/a.mp4"), p("/w/Live/b.webm")]), Some(&p("/w/Live/a.mp4")));
        assert_eq!(first_of(&[]), None);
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

/// the gear's side panel: the live wallpaper on now, its own frame rate (1 to the video's own),
/// quality, fit, speed, sound and volume over the general settings, and back to those
#[allow(clippy::too_many_arguments)]
/// a side menu drawn by `f`, `k` of the way in: sliding in from the right as it fades in (on a
/// layer of its own while it moves); pressable only while open or opening
/// (`left`: where the menu starts, in pixels: only from there is the layer cleared and laid
/// over. A layer the whole body's size made and laid over each frame was most of the slide)
#[allow(clippy::too_many_arguments)]
fn side_layer(pm: &mut PixmapMut, k: f32, open: bool, s: f32, left: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, f: impl FnOnce(&mut PixmapMut, &mut Vec<(f32, f32, f32, f32, Hit)>)) {
    let k = k.clamp(0.0, 1.0);
    if k <= 0.002 { return; }
    let mut mine = Vec::new();
    let dx = (1.0 - k) * 48.0;
    if k >= 0.998 { f(pm, &mut mine); }
    else {
        let (w, h) = (pm.width(), pm.height());
        let Some(mut layer) = LAYER.with(|l| l.borrow_mut().take()).filter(|l| l.width() == w && l.height() == h).or_else(|| Pixmap::new(w, h)) else { return };
        let x0 = ((left * s).floor() as i32 - 4).clamp(0, w as i32) as usize;
        for row in layer.data_mut().chunks_exact_mut(w as usize * 4) { row[x0 * 4..].fill(0); }
        f(&mut layer.as_mut(), &mut mine);
        let sx = (dx * s).round() as i32;
        blit(pm, &layer, sx, 0, k, (x0 as i32 + sx, i32::MAX));
        LAYER.with(|l| *l.borrow_mut() = Some(layer));
    }
    if open { hits.extend(mine.into_iter().map(|(x, y, w, h, hit)| (x + dx, y, w, h, hit))); }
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

fn tune_panel(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let (pw, py) = (340.0f32.min(w * 0.6), 52.0);
    let (px, ph) = (w - pw, (h - py).max(100.0));
    if let Some(path) = round_rect(px * s, py * s, pw * s, ph * s, 16.0 * s) {
        fill(pm, &path, Color::from_rgba8(0, 0, 0, 70));
    }
    if let Some(path) = round_rect((px + 2.0) * s, (py + 2.0) * s, (pw - 4.0) * s, (ph - 4.0) * s, 15.0 * s) { fill(pm, &path, t.frame); fill(pm, &path, fade(t.container, 0.6)); stroke(pm, &path, fade(t.text, 0.08), 1.0 * s); }
    // (a click on it stays on it: the cards under it don't take it)
    hits.push((px, py, pw, ph, Hit::Tune(Tune::Panel, 0)));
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
        y += 34.0;
        for line in ["Put on a live wallpaper, then tune", "its frame rate, quality and the rest here."] { p.text_k(pm, line, lx * s, y * s, 11.0 * s, t.sub, 0); y += 18.0; }
        return;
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
        let cell = segmented(p, pm, t, lx, y, iw, opts, Some(now), hov, s);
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
}
