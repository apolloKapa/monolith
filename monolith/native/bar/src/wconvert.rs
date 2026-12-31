//! The Convert widget: files dropped on it become the format picked on it (pictures with
//! ImageMagick, sound and video with ffmpeg), saved beside the originals; links dropped on it or
//! pasted (a video's page: YouTube, TikTok, X, Instagram, whatever yt-dlp takes) are saved as sound
//! or video in Downloads. Nothing is ever written over: a name that's taken gets " (2)", " (3)"…
//! One job at a time, on a thread; the widget shows each one's progress (JOBS) and is drawn again
//! when something moves (REDRAW, main.rs).

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::draw::Painter;
use crate::faces::{alpha, plate, rgb, Buttons, Now};
use crate::wfaces::{elide, icon, sub};
use serde_json::Value;
use tiny_skia::{Color, PixmapMut};

/// a format it makes: its id (the file's extension), its name, its group (0 pictures, 1 sound, 2 video)
pub struct Fmt { pub id: &'static str, pub name: &'static str, pub group: u8 }
const fn fm(id: &'static str, name: &'static str, group: u8) -> Fmt { Fmt { id, name, group } }

/// in the order they're offered
pub const FORMATS: &[Fmt] = &[
    fm("png", "PNG", 0), fm("jpg", "JPG", 0), fm("webp", "WebP", 0), fm("avif", "AVIF", 0), fm("bmp", "BMP", 0), fm("pdf", "PDF", 0), fm("tiff", "TIFF", 0),
    fm("mp3", "MP3", 1), fm("m4a", "M4A", 1), fm("ogg", "OGG", 1), fm("opus", "Opus", 1), fm("flac", "FLAC", 1), fm("wav", "WAV", 1),
    fm("mp4", "MP4", 2), fm("webm", "WebM", 2), fm("mkv", "MKV", 2), fm("mov", "MOV", 2), fm("gif", "GIF", 2),
];
pub const GROUPS: [&str; 3] = ["Pictures", "Sound", "Video"];
/// a new widget's (a link's most likely wish)
pub const DEFAULT: &str = "mp4";

pub fn fmt(id: &str) -> &'static Fmt { FORMATS.iter().find(|f| f.id == id).unwrap_or_else(|| fmt(DEFAULT)) }
/// the format a widget makes (its own, else the default)
pub fn format_of(o: &Value) -> &'static Fmt { fmt(o["format"].as_str().unwrap_or(DEFAULT)) }
/// the formats for the widget editor's list: (id, name)
pub fn choices() -> Vec<(String, String)> {
    FORMATS.iter().map(|f| (f.id.to_string(), format!("{} ({})", f.name, ["picture", "sound", "video"][f.group as usize]))).collect()
}

// its buttons (main.rs hands them to `press`)
/// a finished job's ×: GONE + its row (the lowest of them all)
pub const GONE: u8 = 180;
pub const PASTE: u8 = 200;
pub const FOLDER: u8 = 201;
pub const CLEAR: u8 = 202;
/// a group's tab: TAB + its group
pub const TAB: u8 = 204;
/// more jobs than rows: the page before, the next one, and all of them cancelled
pub const BACK: u8 = 207;
pub const ON: u8 = 208;
pub const STOP: u8 = 209;
/// a format's chip: CHIP + its place in FORMATS
pub const CHIP: u8 = 210;
/// a job's button (Cancel, or its folder): ROW + its row
pub const ROW: u8 = 240;

// ── the jobs ──

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    /// how far (None: can't be told) and what it's doing
    Working(Option<f32>, &'static str),
    Done(PathBuf),
    Failed(String),
    Stopped,
}
impl State { fn finished(&self) -> bool { matches!(self, State::Done(_) | State::Failed(_) | State::Stopped) } }

#[derive(Clone, Debug, PartialEq)]
pub enum Src { File(PathBuf), Link(String) }

#[derive(Clone, Debug)]
pub struct Job { pub id: u64, pub widget: String, pub name: String, pub src: Src, pub fmt: &'static str, pub state: State,
    /// a link's quality when one was picked (the Download widget): sound's bitrate in kbps, a
    /// video's height; 0 the best there is. None: the Convert widget's own (best sound, 1080p)
    pub quality: Option<u32> }

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
static GEN: AtomicU64 = AtomicU64::new(0);
static WORKING: AtomicBool = AtomicBool::new(false);
/// the programs running, each with its job and its process group (Cancel stops all it started)
static RUNNING: Mutex<Vec<(u64, i32)>> = Mutex::new(Vec::new());
/// the jobs cancelled while they ran, until what they ran has ended. Kept apart from their rows:
/// with the row cleared away, its job went on and saved its file after all (#784)
static CANCELLED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// the widget files are held over (dragged, not dropped yet)
static HOVER: Mutex<Option<String>> = Mutex::new(None);
/// a widget's note: the clipboard had nothing to take
static NOTE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// each widget's rows as last drawn: their jobs
static ROWS: Mutex<Vec<(String, Vec<u64>)>> = Mutex::new(Vec::new());
/// the page of its jobs each widget shows (none: the first)
static PAGE: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
/// asks the Convert widgets to be drawn again (a job moved on, from its thread)
/// the Convert and Download menus' lists: theirs, apart from every widget's
pub const MENU: &str = "@menu.convert";
pub const MENU_DOWN: &str = "@menu.download";
/// a menu's settings (its format, its quality): where they're kept
pub fn menu_key(tab: usize) -> &'static str { if tab == 10 { "tools.download" } else { "tools.convert" } }

pub static REDRAW: OnceLock<calloop::channel::Sender<()>> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn changed() {
    GEN.fetch_add(1, Ordering::SeqCst);
    if let Some(tx) = REDRAW.get() { let _ = tx.send(()); }
}
/// what the widgets show, as a number: it changes when they should be drawn again
pub fn stamp() -> u64 { GEN.load(Ordering::SeqCst) }

/// files held over widget `id` (None: nowhere)
pub fn hover(id: Option<&str>) {
    let mut h = lock(&HOVER);
    if h.as_deref() == id { return; }
    *h = id.map(String::from);
    drop(h);
    changed();
}
fn hovered(id: &str) -> bool { lock(&HOVER).as_deref() == Some(id) }

fn note(widget: &str, text: Option<&str>) {
    let mut n = lock(&NOTE);
    n.retain(|x| x.0 != widget);
    if let Some(t) = text { n.push((widget.into(), t.into())); }
}

/// a widget's jobs, newest first
fn list(widget: &str) -> Vec<Job> { lock(&JOBS).iter().rev().filter(|j| j.widget == widget).cloned().collect() }

/// What was dropped on widget `widget` or pasted there (a list of files, links, or text with links
/// in it): a job for each, made as `to` (a link: as video when a picture format is picked). How many
pub fn add(widget: &str, to: &'static Fmt, text: &str) -> usize {
    let (files, links) = parse(text);
    let n = files.len() + links.len();
    if n == 0 { return 0; }
    let link_to = if to.group == 0 { fmt("mp4") } else { to };
    let mut j = lock(&JOBS);
    for f in files {
        let name = f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        j.push(Job { id: NEXT.fetch_add(1, Ordering::SeqCst), widget: widget.into(), name, src: Src::File(f), fmt: to.id, state: State::Waiting, quality: None });
    }
    for l in links {
        j.push(Job { id: NEXT.fetch_add(1, Ordering::SeqCst), widget: widget.into(), name: link_name(&l), src: Src::Link(l), fmt: link_to.id, state: State::Waiting, quality: None });
    }
    let_go(&mut j);
    drop(j);
    set_page(widget, 0);
    note(widget, None);
    changed();
    kick();
    n
}

/// the oldest finished jobs let go: a few dozen kept
fn let_go(j: &mut Vec<Job>) {
    let mut over = j.iter().filter(|x| x.state.finished()).count().saturating_sub(60);
    j.retain(|x| { let go = over > 0 && x.state.finished(); if go { over -= 1; } !go });
}

/// one link saved as `to` at `quality` (the Download widget's button)
pub fn add_link(widget: &str, to: &'static Fmt, quality: u32, url: &str) {
    let mut j = lock(&JOBS);
    j.push(Job { id: NEXT.fetch_add(1, Ordering::SeqCst), widget: widget.into(), name: link_name(url), src: Src::Link(url.into()), fmt: to.id, state: State::Waiting, quality: Some(quality) });
    let_go(&mut j);
    drop(j);
    set_page(widget, 0);
    note(widget, None);
    changed();
    kick();
}

/// the files (local, existing) and links (http, https) in what was dropped or pasted, each once. All
/// of them: past 100 files or 20 links the rest were left out without a word (#766)
pub fn parse(text: &str) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut links) = (Vec::new(), Vec::new());
    let mut seen = std::collections::HashSet::new();
    let said: Vec<&str> = text.lines().map(|l| l.trim().trim_matches('\0')).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let alone = said.len() == 1;
    for l in said {
        if let Some(p) = l.strip_prefix("file://") {
            let p = p.strip_prefix("localhost").unwrap_or(p);
            let f = PathBuf::from(crate::pct_decode(p));
            if f.is_absolute() && f.is_file() && seen.insert(f.clone()) { files.push(f); }
            continue;
        }
        if l.starts_with('/') && Path::new(l).is_file() { let f = PathBuf::from(l); if seen.insert(f.clone()) { files.push(f); } continue; }
        // (an address and nothing else: just as it is, whatever it ends with)
        let whole = if alone && !l.contains(['"', '<', '>']) { address(l) } else { None };
        let found: Vec<String> = match whole { Some(u) => vec![u], None => l.split_whitespace().filter_map(link).collect() };
        for u in found { if seen.insert(PathBuf::from(&u)) { links.push(u); } }
    }
    (files, links)
}

/// A word that's a web address, the punctuation round it left off. A closing bracket that was
/// opened inside the address is the address's own: ".../clip_(live)" lost it, and was another
/// page (#767)
pub fn link(word: &str) -> Option<String> {
    let mut w = word.trim_start_matches(['<', '(', '[', '"', '\'']);
    let more = |w: &str, open: char, close: char| w.matches(close).count() > w.matches(open).count();
    while let Some(c) = w.chars().last() {
        let outside = match c { '>' | '"' | '\'' | ',' | '.' | ';' | '!' | '?' => true, ')' => more(w, '(', ')'), ']' => more(w, '[', ']'), _ => false };
        if !outside { break; }
        w = &w[..w.len() - c.len_utf8()];
    }
    address(w)
}

/// a web address (http or https, with a host)
fn address(w: &str) -> Option<String> {
    if w.len() > 2048 || w.chars().any(|c| c.is_whitespace() || c.is_control()) { return None; }
    let low = w.to_ascii_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let name = host.split(':').next().unwrap_or("");
    let ok = name.contains('.') && name.split('.').all(|l| !l.is_empty() && !l.starts_with('-')) && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    ok.then(|| w.to_string())
}

/// a link as its row names it until its title is known: its site and path
fn link_name(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    rest.strip_prefix("www.").unwrap_or(rest).to_string()
}

/// a job's progress, drawn again when it moved a percent (or it does something else now), 12 times
/// a second at most
fn progress(id: u64, frac: Option<f32>, what: &'static str) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let frac = frac.map(|f| f.clamp(0.0, 1.0));
    let mut j = lock(&JOBS);
    let Some(x) = j.iter_mut().find(|x| x.id == id) else { return };
    let same = match &x.state {
        State::Working(f, w) => *w == what && f.map(|f| (f * 100.0) as i32) == frac.map(|f| (f * 100.0) as i32),
        State::Stopped => return,
        _ => false,
    };
    if same { return; }
    let new_step = !matches!(&x.state, State::Working(_, w) if *w == what);
    x.state = State::Working(frac, what);
    drop(j);
    let mut last = lock(&LAST);
    if new_step || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(80)) { *last = Some(Instant::now()); drop(last); changed(); }
}

fn rename(id: u64, name: &str) {
    let name = name.trim();
    if name.is_empty() { return; }
    if let Some(x) = lock(&JOBS).iter_mut().find(|x| x.id == id) { x.name = name.chars().take(200).collect(); }
    changed();
}

fn stopped(id: u64) -> bool { lock(&CANCELLED).contains(&id) }
/// a signal to every program of job `id`, and to what they started
fn signal(id: u64, sig: libc::c_int) { for (_, pid) in lock(&RUNNING).iter().filter(|r| r.0 == id && r.1 > 0) { unsafe { libc::kill(-pid, sig); } } }

/// a job stopped: taken off the list before it starts, or its program ended
pub fn stop(id: u64) {
    let mut j = lock(&JOBS);
    let Some(x) = j.iter_mut().find(|x| x.id == id) else { return };
    if !matches!(x.state, State::Waiting | State::Working(..)) { return; }
    if matches!(x.state, State::Working(..)) { lock(&CANCELLED).push(id); }
    x.state = State::Stopped;
    drop(j);
    signal(id, libc::SIGTERM);
    changed();
}

/// every job of a widget that's not done yet stopped (the waiting ones first: none of them starts
/// as the one running ends)
fn stop_all(widget: &str) {
    let mut j = lock(&JOBS);
    for x in j.iter_mut().filter(|x| x.widget == widget && x.state == State::Waiting) { x.state = State::Stopped; }
    let on: Vec<u64> = j.iter().filter(|x| x.widget == widget && !x.state.finished()).map(|x| x.id).collect();
    drop(j);
    for id in on { stop(id); }
    changed();
}

/// A job's work, on a thread of its own the worker waits for. Cancelled and not ended in 2 s: its
/// programs killed; in 4: left behind. Nothing ends a program that waits for a drive that doesn't
/// answer, and every job after it waited too (#783)
fn work(job: &Job) -> Result<PathBuf, String> {
    let (tx, rx) = mpsc::channel();
    let j = job.clone();
    std::thread::spawn(move || {
        let out = match &j.src { Src::File(f) => convert_file(&j, f), Src::Link(u) => fetch_link(&j, u) };
        lock(&CANCELLED).retain(|x| *x != j.id);
        let _ = tx.send(out);
    });
    let mut since: Option<Instant> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(out) => return out,
            Err(RecvTimeoutError::Disconnected) => return Err("Nothing came out".into()),
            Err(RecvTimeoutError::Timeout) => if stopped(job.id) {
                let t = since.get_or_insert_with(Instant::now).elapsed();
                if t >= Duration::from_secs(4) { return Err("Stopped".into()); }
                if t >= Duration::from_secs(2) { signal(job.id, libc::SIGKILL); }
            }
        }
    }
}

/// the worker started, unless it's going already (one job at a time: a dozen videos at once
/// would take the computer)
fn kick() {
    if WORKING.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(|| loop {
        let next = {
            let mut j = lock(&JOBS);
            j.iter_mut().find(|x| x.state == State::Waiting).map(|x| { x.state = State::Working(None, "Starting"); x.clone() })
        };
        let Some(job) = next else {
            WORKING.store(false, Ordering::SeqCst);
            // (one added just as this one looked: taken on here, unless another worker has started)
            if lock(&JOBS).iter().any(|x| x.state == State::Waiting) && !WORKING.swap(true, Ordering::SeqCst) { continue; }
            return;
        };
        changed();
        let out = work(&job);
        // (saved, even when Cancel came too late to stop it: what's there is shown)
        let mut j = lock(&JOBS);
        if let Some(x) = j.iter_mut().find(|x| x.id == job.id) {
            match out { Ok(p) => x.state = State::Done(p), Err(e) => if x.state != State::Stopped { x.state = State::Failed(e) } }
        }
        drop(j);
        changed();
    });
}

// ── files ──

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Picture, Sound, Video, Unknown }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool { Magick, Ffmpeg }

/// what a file is, by its extension
pub fn kind_of(ext: &str) -> Kind {
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "jpe" | "jfif" | "webp" | "avif" | "bmp" | "tif" | "tiff" | "gif" | "heic" | "heif" | "jxl" | "svg" | "ico" | "pdf" | "psd" | "tga"
        | "ppm" | "pgm" | "pbm" | "pnm" | "xcf" | "dng" | "cr2" | "nef" | "arw" | "orf" | "rw2" | "eps" => Kind::Picture,
        "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" | "wav" | "aif" | "aiff" | "wma" | "alac" | "ape" | "mka" | "wv" | "amr" | "ac3" => Kind::Sound,
        "mp4" | "m4v" | "mkv" | "webm" | "mov" | "avi" | "wmv" | "flv" | "mpg" | "mpeg" | "ts" | "m2ts" | "mts" | "3gp" | "ogv" | "vob" => Kind::Video,
        _ => Kind::Unknown,
    }
}
fn same_format(ext: &str, to: &str) -> bool {
    let norm = |e: &str| match e.to_ascii_lowercase().as_str() { "jpeg" | "jpe" | "jfif" => "jpg".to_string(), "tif" => "tiff".into(), x => x.to_string() };
    norm(ext) == norm(to)
}

/// what makes a file with extension `ext` into `to`, or why it can't be made
pub fn route(ext: &str, to: &Fmt) -> Result<Tool, String> {
    if same_format(ext, to.id) { return Err(crate::i18n::trf("It's {} already", &[&to.name])); }
    let k = kind_of(ext);
    let gif = ext.eq_ignore_ascii_case("gif");
    match (to.group, k) {
        (0, Kind::Picture | Kind::Unknown) => Ok(Tool::Magick),
        (0, Kind::Sound) => Err("Sound can't become a picture".into()),
        (0, _) => Err("A video can't become a picture".into()),
        (1, Kind::Picture) => Err("A picture has no sound".into()),
        (1, _) => Ok(Tool::Ffmpeg),
        // (a moving GIF becomes a video; a still picture becomes a GIF only)
        (_, Kind::Picture) if gif => Ok(Tool::Ffmpeg),
        (_, Kind::Picture) if to.id == "gif" => Ok(Tool::Magick),
        (_, Kind::Picture) => Err("A picture can't become a video".into()),
        (_, Kind::Sound) => Err("Sound can't become a video".into()),
        _ => Ok(Tool::Ffmpeg),
    }
}

fn os(v: &[&str]) -> Vec<OsString> { v.iter().map(OsString::from).collect() }

/// ImageMagick's arguments: `src` made into `out` as `to`. One picture out of one that moves or a
/// PDF's pages, unless what is asked for holds several
pub fn magick_args(src: &Path, out: &Path, to: &str) -> Vec<OsString> {
    let mut a = Vec::new();
    if src.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) { a.extend(os(&["-background", "none"])); }
    let mut s = src.as_os_str().to_os_string();
    if !matches!(to, "webp" | "tiff" | "pdf" | "gif") { s.push("[0]"); }
    a.push(s);
    a.push("-auto-orient".into());
    match to {
        // (JPEG and BMP have no see-through: on white, not black)
        "jpg" => a.extend(os(&["-background", "white", "-flatten", "-quality", "90"])),
        "bmp" => a.extend(os(&["-background", "white", "-flatten"])),
        "webp" => a.extend(os(&["-quality", "90"])),
        "avif" => a.extend(os(&["-quality", "70"])),
        _ => {}
    }
    a.push(out.as_os_str().to_os_string());
    a
}

/// ffmpeg's arguments: `src` made into `out` as `to`, its progress on stdout
pub fn ffmpeg_args(src: &Path, out: &Path, to: &str) -> Vec<OsString> {
    let mut a = os(&["-nostdin", "-hide_banner", "-loglevel", "error", "-n", "-i"]);
    a.push(src.as_os_str().to_os_string());
    let even = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    let h264 = ["-map", "0:v:0", "-map", "0:a?", "-c:v", "libx264", "-crf", "23", "-preset", "medium", "-pix_fmt", "yuv420p", "-vf", even, "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"];
    a.extend(os(match to {
        "mp3" => &["-map", "0:a:0", "-map_metadata", "0", "-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3"],
        "m4a" => &["-map", "0:a:0", "-map_metadata", "0", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"],
        "ogg" => &["-map", "0:a:0", "-map_metadata", "0", "-c:a", "libvorbis", "-q:a", "6"],
        "opus" => &["-map", "0:a:0", "-map_metadata", "0", "-c:a", "libopus", "-b:a", "128k"],
        "flac" => &["-map", "0:a:0", "-map_metadata", "0", "-c:a", "flac", "-compression_level", "8"],
        "wav" => &["-map", "0:a:0", "-c:a", "pcm_s16le"],
        "webm" => &["-map", "0:v:0", "-map", "0:a?", "-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-c:a", "libopus", "-b:a", "128k"],
        // (MKV holds whatever the video has: copied, quick and as good as it was)
        "mkv" => &["-map", "0:v:0", "-map", "0:a?", "-c", "copy"],
        "gif" => &["-vf", "fps=12,scale='min(480,iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse", "-loop", "0", "-an"],
        _ => &h264,
    }));
    a.extend(os(&["-progress", "pipe:1", "-nostats"]));
    a.push(out.as_os_str().to_os_string());
    a
}

/// `dir`/`stem`.`ext`, else `stem (2).ext`, `stem (3).ext`…: the first name nothing has
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    // (room for " (99).ext" in a name's 255 bytes)
    let mut stem = stem.to_string();
    while stem.len() > 230 { stem.pop(); }
    let taken = |p: &Path| p.exists() || p.is_symlink();
    let first = dir.join(format!("{stem}.{ext}"));
    if !taken(&first) { return first; }
    (2..).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !taken(p)).unwrap_or(first)
}

/// `tmp` (finished) given its own name in `dir`, never over a file there: linked to a free name (a
/// name taken meanwhile fails, the next is tried), else renamed (a drive without links, FAT)
pub fn place(tmp: &Path, dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    for _ in 0..50 {
        let to = free_name(dir, stem, ext);
        match std::fs::hard_link(tmp, &to) {
            Ok(()) => { let _ = std::fs::remove_file(tmp); return Ok(to); }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                if !(to.exists() || to.is_symlink()) && std::fs::rename(tmp, &to).is_ok() { return Ok(to); }
                break;
            }
        }
    }
    let _ = std::fs::remove_file(tmp);
    Err("Couldn't save it there".into())
}

/// job `id`'s result put where it belongs, unless it was cancelled meanwhile (nothing is left then)
fn save(id: u64, tmp: &Path, dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    if stopped(id) { let _ = std::fs::remove_file(tmp); return Err("Stopped".into()); }
    place(tmp, dir, stem, ext)
}

/// a folder this user can write in
fn writable(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(dir.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0)
}

/// your Downloads folder: what ~/.config/user-dirs.dirs says, else ~/Downloads
pub fn downloads() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let conf = std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| format!("{home}/.config"));
    std::fs::read_to_string(format!("{conf}/user-dirs.dirs")).ok().and_then(|t| download_dir_from(&t, &home)).unwrap_or_else(|| PathBuf::from(format!("{home}/Downloads")))
}
fn download_dir_from(dirs: &str, home: &str) -> Option<PathBuf> {
    let l = dirs.lines().map(str::trim).find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
    let v = l["XDG_DOWNLOAD_DIR=".len()..].trim().trim_matches('"');
    let p = if let Some(rest) = v.strip_prefix("$HOME") { format!("{home}{rest}") } else { v.to_string() };
    // (set to the home folder itself: no Downloads folder of its own; ~/Downloads then)
    (p.starts_with('/') && p.trim_end_matches('/') != home.trim_end_matches('/')).then(|| PathBuf::from(p))
}

/// A program run for job `id` in its own process group (Cancel stops what it starts too); its
/// output's lines to `line` as they come. Err: why it failed (its last words, shortened)
fn run(id: u64, cmd: &mut Command, mut line: impl FnMut(&str)) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    if stopped(id) { return Err("Stopped".into()); }
    let prog = cmd.get_program().to_string_lossy().into_owned();
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let mut child = cmd.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound {
        crate::i18n::trf("Needs {}", &[&match prog.as_str() { "magick" => "ImageMagick", p => p }])
    } else { e.to_string() })?;
    let pid = child.id() as i32;
    lock(&RUNNING).push((id, pid));
    // (Cancel pressed while it started)
    if stopped(id) { unsafe { libc::kill(-pid, libc::SIGTERM); } }
    // (what it says on stderr: kept for the reason it failed; yt-dlp's converting step told)
    let err = child.stderr.take().map(|e| std::thread::spawn(move || {
        let mut kept: Vec<String> = Vec::new();
        for l in BufReader::new(e).lines().map_while(Result::ok) {
            if l.starts_with("MONOPP") { progress(id, None, "Converting"); continue; }
            kept.push(l);
            if kept.len() > 40 { kept.remove(0); }
        }
        kept.join("\n")
    }));
    if let Some(out) = child.stdout.take() { for l in BufReader::new(out).lines().map_while(Result::ok) { line(&l); } }
    let st = child.wait();
    lock(&RUNNING).retain(|r| r.1 != pid);
    let said = err.and_then(|t| t.join().ok()).unwrap_or_default();
    if stopped(id) { return Err("Stopped".into()); }
    match st {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err({ let e = short_error(&said); if e.is_empty() { crate::i18n::trf("{} stopped (code {})", &[&prog, &s.code().unwrap_or(-1)]) } else { e } }),
        Err(e) => Err(e.to_string()),
    }
}

/// a program's error, short enough for a row: its last ERROR line (else its last line), the tool's
/// own prefixes and technical tails left off, the usual ones in plain words
pub fn short_error(said: &str) -> String {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let Some(l) = lines.iter().rev().find(|l| l.starts_with("ERROR:")).or(lines.last()) else { return String::new() };
    let low = l.to_ascii_lowercase();
    let plain = [("unsupported url", "This site isn't supported"), ("drm", "It's DRM-protected: it can't be saved"), ("private video", "It's private"),
        ("sign in to confirm your age", "Needs signing in (age-restricted)"), ("sign in to confirm", "The site wants you signed in"),
        ("requested format is not available", "Not available in that format"), ("is not a valid url", "That isn't a link"),
        ("name or service not known", "No connection, or the site didn't answer"), ("temporary failure in name resolution", "No connection, or the site didn't answer"),
        ("http error 404", "Not found (404)"), ("http error 403", "The site refused (403)"), ("no video formats found", "No video there"),
        ("no decode delegate", "ImageMagick can't read that"), ("not authorized", "ImageMagick isn't allowed to make that (its policy)")];
    if let Some((_, say)) = plain.iter().find(|(k, _)| low.contains(k)) { return (*say).into(); }
    let mut t = l.trim_start_matches("ERROR:").trim();
    // ("[youtube] abc123: This video is unavailable" → "This video is unavailable")
    if t.starts_with('[') { t = t.split_once("] ").map_or(t, |x| x.1); }
    if let Some((a, b)) = t.split_once(": ") { if a.len() < 40 && !a.contains(' ') { t = b; } }
    // (ImageMagick's "magick: …" and " @ error/…"; yt-dlp's "(caused by …)" and "; please report…")
    t = t.strip_prefix("magick: ").unwrap_or(t);
    for cut in [" @ ", " (caused by", "; please report", ". Please report"] { if let Some(k) = t.find(cut) { t = &t[..k]; } }
    let t = t.trim_end_matches(['.', ' ']);
    let mut out: String = t.chars().take(90).collect();
    if t.chars().count() > 90 { out.push('…'); }
    out
}

/// how long a song or video is, seconds. Only for showing how far it is: not told in 15 s, it's
/// made without (a bar that shows no percent)
fn length_of(id: u64, f: &Path) -> Option<f64> {
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"]).arg(f);
    number_from(id, c, Duration::from_secs(15))
}

/// the number a program prints, run for job `id` as its others are (Cancel ends it too: this one
/// couldn't be, and held up every job behind it (#783)), and ended when it takes longer than `most`
fn number_from(id: u64, mut c: Command, most: Duration) -> Option<f64> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut n: Option<f64> = None;
        let _ = run(id, &mut c, |l| n = n.or(l.trim().parse().ok()));
        let _ = tx.send(n);
    });
    let t = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(n) => return n.filter(|n| *n > 0.0),
            Err(RecvTimeoutError::Timeout) if t.elapsed() < most && !stopped(id) => {}
            Err(_) => { signal(id, libc::SIGKILL); return None; }
        }
    }
}

/// ffmpeg run for job `id`: `src` into `out` as `to`, its progress shown
fn ffmpeg(id: u64, src: &Path, out: &Path, to: &str) -> Result<(), String> {
    let len = length_of(id, src);
    progress(id, len.map(|_| 0.0), "Converting");
    run(id, Command::new("ffmpeg").args(ffmpeg_args(src, out, to)), |l| {
        let us = l.strip_prefix("out_time_us=").or_else(|| l.strip_prefix("out_time_ms=")).and_then(|v| v.trim().parse::<f64>().ok());
        if let (Some(us), Some(len)) = (us, len) { progress(id, Some((us / 1e6 / len) as f32), "Converting"); }
    })
}

/// a hidden name for what's being made in `dir` (its own extension: the tools go by it)
fn part_in(dir: &Path, id: u64, ext: &str) -> PathBuf { dir.join(format!(".monolith-convert-{}-{id}.{ext}", std::process::id())) }

fn convert_file(job: &Job, src: &Path) -> Result<PathBuf, String> {
    let to = fmt(job.fmt);
    let ext = src.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let tool = route(&ext, to)?;
    if !src.is_file() { return Err("It's gone".into()); }
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "converted".into());
    // (beside it; a folder that can't be written in (a CD, someone else's): Downloads)
    let dir = src.parent().map(Path::to_path_buf).filter(|d| writable(d)).unwrap_or_else(|| { let d = downloads(); let _ = std::fs::create_dir_all(&d); d });
    let tmp = part_in(&dir, job.id, to.id);
    let done = match tool {
        Tool::Magick => { progress(job.id, None, "Converting"); run(job.id, Command::new("magick").args(magick_args(src, &tmp, to.id)), |_| {}) }
        Tool::Ffmpeg => ffmpeg(job.id, src, &tmp, to.id),
    };
    match done {
        Ok(()) if std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0) => save(job.id, &tmp, &dir, &stem, to.id),
        Ok(()) => { let _ = std::fs::remove_file(&tmp); Err("Nothing came out".into()) }
        Err(e) => { let _ = std::fs::remove_file(&tmp); Err(e) }
    }
}

// ── links ──

/// yt-dlp's arguments: `url` saved into `work` as `to` (a sound or video format's id). Your own
/// yt-dlp config left out (its output names would be another's), no cookies, one video, not a list
pub fn ytdlp_args(url: &str, work: &Path, to: &str) -> Vec<String> { ytdlp_args_q(url, work, to, None) }

/// the same at a quality picked (`q`: sound's bitrate in kbps, a video's height; 0 the best there
/// is; None as the Convert widget has it: the best sound, video up to 1080p)
pub fn ytdlp_args_q(url: &str, work: &Path, to: &str, q: Option<u32>) -> Vec<String> {
    let mut a: Vec<String> = ["--ignore-config", "--no-playlist", "--no-mtime", "--newline", "--progress", "--socket-timeout", "30",
        "--progress-template", "download:MONOP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s",
        "--progress-template", "postprocess:MONOPP", "--print", "video:MONOTITLE %(title)s", "--print", "after_move:MONOFILE %(filepath)s", "--no-simulate",
        "-o", "%(title).150B.%(ext)s"].iter().map(|s| s.to_string()).collect();
    a.push("-P".into());
    a.push(work.to_string_lossy().into_owned());
    let audio = match to { "mp3" => Some("mp3"), "m4a" => Some("m4a"), "ogg" => Some("vorbis"), "opus" => Some("opus"), "flac" => Some("flac"), "wav" => Some("wav"), _ => None };
    // (the biggest picture up to the height picked; the best there is: the biggest, whatever it's made with)
    let res = match q { None => "res:1080".to_string(), Some(0) => "res".to_string(), Some(h) => format!("res:{h}") };
    // (a bitrate picked: sound made at it; FLAC and WAV lose nothing, so have none)
    let rate = match q { Some(k) if k > 0 && !matches!(to, "flac" | "wav") => format!("{k}K"), _ => "0".to_string() };
    let more: Vec<String> = match (audio, to) {
        (Some(af), _) => vec!["-f".into(), "ba/b".into(), "-x".into(), "--audio-format".into(), af.into(), "--audio-quality".into(), rate, "--embed-metadata".into()],
        (None, "webm") => vec!["-S".into(), format!("{res},vcodec:vp9,acodec:opus"), "--merge-output-format".into(), "webm".into(), "--recode-video".into(), "webm".into()],
        (None, "mkv") => vec!["-S".into(), res, "--merge-output-format".into(), "mkv".into(), "--remux-video".into(), "mkv".into()],
        (None, "mov") => vec!["-S".into(), format!("{res},vcodec:h264,acodec:aac"), "--merge-output-format".into(), "mp4".into(), "--remux-video".into(), "mov".into()],
        // (MP4, and the GIF made from one)
        _ => vec!["-S".into(), format!("{res},vcodec:h264,acodec:aac"), "--merge-output-format".into(), "mp4".into(), "--remux-video".into(), "mp4".into()],
    };
    a.extend(more);
    a.push("--".into());
    a.push(url.into());
    a
}

/// a "MONOP downloaded total estimate" line: how far (NA where yt-dlp doesn't know)
pub fn ytdlp_progress(l: &str) -> Option<f32> {
    let mut p = l.strip_prefix("MONOP ")?.split_whitespace().map(|x| x.parse::<f64>().ok());
    let (got, total, guess) = (p.next()??, p.next().flatten(), p.next().flatten());
    let all = total.or(guess).filter(|t| *t > 0.0)?;
    Some((got / all) as f32)
}

fn fetch_link(job: &Job, url: &str) -> Result<PathBuf, String> {
    if crate::net::off() { return Err(crate::i18n::tr(crate::net::OFF).to_string()); }
    let to = fmt(job.fmt);
    let dl = downloads();
    let _ = std::fs::create_dir_all(&dl);
    if !writable(&dl) { return Err(crate::i18n::trf("Can't write in {}", &[&dl.display()])); }
    // (its own hidden folder there while it comes: yt-dlp's part files, the video before it's sound)
    let work = dl.join(format!(".monolith-convert-{}-{}", std::process::id(), job.id));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let mut file: Option<PathBuf> = None;
    progress(job.id, None, "Starting");
    let got = run(job.id, crate::net::program("yt-dlp").args(ytdlp_args_q(url, &work, to.id, job.quality)), |l| {
        if let Some(f) = ytdlp_progress(l) { progress(job.id, Some(f), "Downloading"); }
        else if let Some(t) = l.strip_prefix("MONOTITLE ") { rename(job.id, t); }
        else if let Some(f) = l.strip_prefix("MONOFILE ") { file = Some(PathBuf::from(f)); }
    });
    let out = got.and_then(|()| {
        // (the file it said, else the biggest one it left)
        let f = file.filter(|f| f.is_file() && f.starts_with(&work)).or_else(|| {
            std::fs::read_dir(&work).ok()?.flatten().map(|e| e.path())
                .filter(|p| p.is_file() && !p.extension().is_some_and(|e| e == "part" || e == "ytdl"))
                .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        }).ok_or("Nothing came")?;
        let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "download".into());
        if to.id == "gif" {
            let tmp = part_in(&work, job.id, "gif");
            ffmpeg(job.id, &f, &tmp, "gif")?;
            return save(job.id, &tmp, &dl, &stem, "gif");
        }
        let ext = f.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| to.id.into());
        save(job.id, &f, &dl, &stem, &ext)
    });
    let _ = std::fs::remove_dir_all(&work);
    out
}

// ── what's pressed ──

/// the clipboard's text (wl-paste) taken as if dropped; a note when there's nothing in it to take
fn paste(widget: String, to: &'static Fmt) {
    std::thread::spawn(move || {
        let text = clipboard();
        if add(&widget, to, &text) == 0 {
            note(&widget, Some(if text.trim().is_empty() { "The clipboard is empty" } else { "No link or file in the clipboard" }));
            changed();
        }
    });
}

/// a folder opened in the file manager
pub fn open(dir: &Path) {
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        let ok = Command::new("monolith").arg("files").arg(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|mut c| { let _ = c.wait(); }).is_ok();
        if !ok { let _ = Command::new("xdg-open").arg(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|mut c| { let _ = c.wait(); }); }
    });
}

/// the folder the newest result went to (else Downloads)
fn last_dir(widget: &str) -> PathBuf {
    list(widget).into_iter().find_map(|j| match j.state { State::Done(p) => p.parent().map(Path::to_path_buf), _ => None }).unwrap_or_else(downloads)
}

/// a button of widget `widget` pressed (`o`: its settings). Some(a format): picked, to be kept as its own
pub fn press(widget: &str, o: &Value, b: u8) -> Option<&'static str> {
    match b {
        PASTE => paste(widget.into(), format_of(o)),
        FOLDER => open(&last_dir(widget)),
        CLEAR => clear(widget),
        BACK | ON | STOP => pager_press(widget, b),
        b if (TAB..TAB + 3).contains(&b) => {
            let g = b - TAB;
            return (format_of(o).group != g).then(|| FORMATS.iter().find(|f| f.group == g).map(|f| f.id)).flatten();
        }
        b if b >= CHIP && ((b - CHIP) as usize) < FORMATS.len() && b < ROW => return Some(FORMATS[(b - CHIP) as usize].id),
        b if b >= ROW => row_press(widget, b),
        b if (GONE..PASTE).contains(&b) => row_gone(widget, b),
        _ => {}
    }
    None
}

// ── its picture ──

fn danger(p: &Painter) -> Color { rgb(p, "error", (255, 120, 110), 1.0) }
fn round(r: f32) -> f32 { if crate::draw::look().square { 0.0 } else { r } }

/// where a result went, as its row says it: "In Downloads", "In Pictures"…
fn place_name(p: &Path) -> String {
    let d = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if d.is_empty() { "Saved".into() } else { format!("In {d}") }
}

/// the buttons at the right of a widget's title, ending at `at` (right, middle): × in the corner,
/// which clears the finished jobs off the list (never their files), then `btns`. × keeps its place
/// with nothing to clear, fainter: gone, the button beside it would move under the pointer
#[allow(clippy::too_many_arguments)]
pub(crate) fn head_buttons(p: &mut Painter, pm: &mut PixmapMut, btns: &[(&str, u8)], jobs: &[Job], at: (f32, f32), s: f32, n: &Now, out: &mut Buttons) {
    let (text, (right, mid)) = (p.colors.text, at);
    let mut bx = right - 28.0;
    for (g, id) in std::iter::once(&("close", CLEAR)).chain(btns) {
        let can = *id != CLEAR || any_finished(jobs);
        if can && n.hover == Some(*id) { Painter::pill(pm, bx * s, (mid - 14.0) * s, 28.0 * s, 28.0 * s, round(14.0) * s, alpha(text, 0.12)); }
        icon(p, pm, g, (bx + 14.0) * s, mid * s, 18.0 * s, alpha(text, if can { 0.85 } else { 0.3 }), false);
        if can { out.push((bx, mid - 14.0, 28.0, 28.0, *id)); }
        bx -= 30.0;
    }
}

/// a widget's title, from `at` (left, middle) to the first of the buttons at its right: a long word
/// (Japanese, German) in a narrow card gets smaller, and is cut only when that isn't enough
pub(crate) fn head_title(p: &mut Painter, pm: &mut PixmapMut, t: &str, at: (f32, f32), s: f32, col: Color, btns: &Buttons) {
    let end = btns.iter().map(|b| b.0).fold(f32::MAX, f32::min);
    let room = ((end - at.0 - 2.0) * s).max(0.0);
    let px = (15.0 * s * (room / p.width_k(t, 15.0 * s, 3).max(1.0)).min(1.0)).max(12.0 * s);
    let t = p.fit(t, px, 3, room);
    p.text_k(pm, &t, at.0 * s, at.1 * s, px, col, 3);
}

/// the widget (`w` × `h` px, `s` px to the logical px); its buttons' boxes (logical)
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, widget: &str) -> Buttons {
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    inside(p, pm, w, h, s, n, widget)
}

/// what's on it, without its card: the same in the Convert menu, which the bar's module opens (#86)
pub fn inside(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, widget: &str) -> Buttons {
    let (text, subc, accent, on) = (p.colors.text, sub(p), p.colors.accent, p.colors.ink);
    let (lw, lh) = (w / s, h / s);
    let pad = 14.0;
    let to = format_of(n.o);
    let mut out: Buttons = Vec::new();
    let jobs = if n.editing { Vec::new() } else { list(widget) };
    // (a button: a pill under it while the pointer's on it)
    let hov = |id: u8| n.hover == Some(id);

    // the title, and paste, the folder, clear at its right
    let mid = 27.0;
    icon(p, pm, "swap_horiz", (pad + 9.0) * s, mid * s, 20.0 * s, accent, true);
    head_buttons(p, pm, &[("content_paste", PASTE), ("folder_open", FOLDER)], &jobs, (lw - pad, mid), s, n, &mut out);
    head_title(p, pm, "Convert", (pad + 26.0, mid), s, text, &out);

    // pictures, sound or video; under it that group's formats
    let (ty, th) = (48.0, 26.0);
    let seg = (lw - 2.0 * pad - 8.0) / 3.0;
    for (g, name) in GROUPS.iter().enumerate() {
        let (x, id, sel) = (pad + g as f32 * (seg + 4.0), TAB + g as u8, to.group == g as u8);
        let fill = if sel { accent } else if hov(id) { alpha(text, 0.14) } else { alpha(text, 0.07) };
        Painter::pill(pm, x * s, ty * s, seg * s, th * s, round(th / 2.0) * s, fill);
        let px = 12.0 * s;
        let t = elide(p, name, px, 3, (seg - 8.0) * s);
        let tw = p.width_k(&t, px, 3);
        p.text_k(pm, &t, x * s + (seg * s - tw) / 2.0, (ty + th / 2.0) * s, px, if sel { on } else { text }, 3);
        out.push((x, ty, seg, th, id));
    }
    let (mut cx, mut cy, ch) = (pad, ty + th + 8.0, 24.0);
    for (i, f) in FORMATS.iter().enumerate().filter(|(_, f)| f.group == to.group) {
        let px = 12.0 * s;
        let cw = p.width_k(f.name, px, 0) / s + 18.0;
        if cx + cw > lw - pad && cx > pad { cx = pad; cy += ch + 6.0; }
        let (id, sel) = (CHIP + i as u8, f.id == to.id);
        if sel { Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, round(ch / 2.0) * s, accent); }
        else { Painter::outlined(pm, cx * s, cy * s, cw * s, ch * s, round(ch / 2.0) * s, alpha(text, if hov(id) { 0.12 } else { 0.03 }), s, alpha(text, 0.22)); }
        p.text_k(pm, f.name, (cx + 9.0) * s, (cy + ch / 2.0) * s, px, if sel { on } else { text }, 0);
        out.push((cx, cy, cw, ch, id));
        cx += cw + 6.0;
    }

    // what was dropped, or where to drop
    let (ax, ay) = (pad, cy + ch + 10.0);
    let (aw, ah) = (lw - 2.0 * pad, lh - ay - pad);
    let over = hovered(widget);
    if ah < 24.0 { return out; }
    let r = round(crate::draw::theme_corner(ah, 12.0));
    if jobs.is_empty() {
        let (fill, line) = if over { (alpha(accent, 0.16), accent) } else { (alpha(text, 0.03), alpha(text, 0.2)) };
        Painter::outlined(pm, ax * s, ay * s, aw * s, ah * s, r * s, fill, s, line);
        let said = lock(&NOTE).iter().find(|x| x.0 == widget).map(|x| x.1.clone());
        let lines: Vec<(String, f32, Color, u8)> = {
            let mut v = vec![((if over { "Drop to convert" } else { "Drop files or a link" }).to_string(), 13.0, text, 3)];
            match said {
                Some(t) => v.push((t, 11.0, danger(p), 0)),
                None => v.push((match to.group {
                    0 => crate::i18n::trf("A {} beside each picture", &[&to.name]),
                    _ => crate::i18n::trf("{}: files beside them, links in Downloads", &[&to.name]),
                }, 11.0, subc, 0)),
            }
            v
        };
        let room = (aw - 20.0) * s;
        let icon_px = if ah >= 92.0 { 26.0 } else { 0.0 };
        let mut rows: Vec<(String, f32, Color, u8)> = Vec::new();
        for (t, px, c, k) in lines { for l in crate::faces::wrap_pub(p, crate::i18n::tr(&t), px * s, room, k) { rows.push((l, px, c, k)); } }
        let total: f32 = icon_px + if icon_px > 0.0 { 6.0 } else { 0.0 } + rows.iter().map(|r| r.1 + 5.0).sum::<f32>();
        let mut y = ay + ((ah - total) / 2.0).max(4.0);
        if icon_px > 0.0 { icon(p, pm, "upload_file", (ax + aw / 2.0) * s, (y + icon_px / 2.0) * s, icon_px * s, if over { accent } else { alpha(text, 0.6) }, false); y += icon_px + 6.0; }
        for (l, px, c, k) in rows {
            if y + px > ay + ah - 2.0 { break; }
            let t = elide(p, &l, px * s, k, room);
            let tw = p.width_k(&t, px * s, k);
            p.text_k(pm, &t, (ax + aw / 2.0) * s - tw / 2.0, (y + px / 2.0 + 1.0) * s, px * s, c, k);
            y += px + 5.0;
        }
        lock(&ROWS).retain(|x| x.0 != widget);
        return out;
    }
    if over { Painter::outlined(pm, (ax - 4.0) * s, (ay - 4.0) * s, (aw + 8.0) * s, (ah + 8.0) * s, (r + 4.0) * s, alpha(accent, 0.12), s, accent); }
    job_rows(p, pm, &jobs, (ax, ay, aw, ah), s, n, widget, &mut out);
    out
}

/// Which of a widget's jobs (their places in `jobs`) its `fit` rows show on page `page`; that page,
/// and how many there are. The one running comes first, on every page when there's a second row:
/// the oldest runs first, the newest is listed first, and with more jobs than rows what was
/// running, its Cancel too, was below the edge (#782)
fn on_page(jobs: &[Job], fit: usize, page: usize) -> (Vec<usize>, usize, usize) {
    let busy = |k: &usize| matches!(jobs[*k].state, State::Working(..));
    let mut order: Vec<usize> = (0..jobs.len()).filter(busy).collect();
    let on = order.len();
    order.extend((0..jobs.len()).filter(|k| !busy(k)));
    if order.len() <= fit || fit == 0 { order.truncate(fit); return (order, 0, 1); }
    let kept = on.min(fit - 1);
    let each = fit - kept;
    let pages = (order.len() - kept).div_ceil(each);
    let page = page.min(pages - 1);
    let rest: Vec<usize> = order[kept..].iter().skip(page * each).take(each).copied().collect();
    order.truncate(kept);
    order.extend(rest);
    (order, page, pages)
}
fn page_of(widget: &str) -> usize { lock(&PAGE).iter().find(|x| x.0 == widget).map_or(0, |x| x.1) }
fn set_page(widget: &str, page: usize) {
    let mut p = lock(&PAGE);
    p.retain(|x| x.0 != widget);
    if page > 0 { p.push((widget.into(), page)); }
}
/// the buttons under a widget's jobs: a page back or on, or all of them cancelled
pub(crate) fn pager_press(widget: &str, b: u8) {
    match b {
        BACK => set_page(widget, page_of(widget).saturating_sub(1)),
        ON => set_page(widget, page_of(widget) + 1),
        _ => { stop_all(widget); return; }
    }
    changed();
}

/// a widget's jobs, the one running first, then the newest first, in the box `at` (left, top,
/// wide, high): each with its name, what's happening, how far, and its buttons (Cancel; or its
/// folder and ×); under them, when there are more than fit, the page and its arrows, and Cancel all. The
/// Convert widget's and the Download widget's
pub(crate) fn job_rows(p: &mut Painter, pm: &mut PixmapMut, jobs: &[Job], at: (f32, f32, f32, f32), s: f32, n: &Now, widget: &str, out: &mut Buttons) {
    let (ax, ay, mut aw, ah) = at;
    let (text, subc, accent) = (p.colors.text, sub(p), p.colors.accent);
    let hov = |id: u8| n.hover == Some(id);
    let rh = 40.0;
    let fits = |h: f32| (((h + 0.5) / rh).max(0.0) as usize).min(15);
    // (more than fit: a line under them for the pages; with room for one row only, its arrows
    // beside that row)
    let (mut fit, line) = (fits(ah), 28.0);
    let more = jobs.len() > fit && fit > 0;
    let under = more && fits(ah - line) > 0;
    if under { fit = fits(ah - line); }
    if more && !under { aw -= 48.0; }
    let (which, page, pages) = on_page(jobs, fit, page_of(widget));
    set_page(widget, page);
    if more {
        let bh = 24.0;
        let (bx, by, bw) = if under { (ax, ay + ah - bh, 28.0) } else { (ax + aw + 4.0, ay + 8.0, 22.0) };
        for (g, id, x, can) in [("chevron_left", BACK, bx, page > 0), ("chevron_right", ON, bx + bw, page + 1 < pages)] {
            if can && hov(id) { Painter::pill(pm, x * s, by * s, bw * s, bh * s, round(bh / 2.0) * s, alpha(text, 0.12)); }
            icon(p, pm, g, (x + bw / 2.0) * s, (by + bh / 2.0) * s, 18.0 * s, alpha(text, if can { 0.85 } else { 0.3 }), false);
            if can { out.push((x, by, bw, bh, id)); }
        }
        if under {
            let t = crate::i18n::trf("{} of {}", &[&(page + 1), &pages]);
            p.text_k(pm, &t, (bx + 62.0) * s, (by + bh / 2.0) * s, 11.0 * s, subc, 0);
            let used = 62.0 + p.width_k(&t, 11.0 * s, 0) / s + 10.0;
            if jobs.iter().filter(|j| !j.state.finished()).count() > 1 && aw - used > 40.0 {
                let t = elide(p, crate::i18n::tr("Cancel all"), 11.0 * s, 3, (aw - used - 18.0) * s);
                let w = p.width_k(&t, 11.0 * s, 3) / s + 18.0;
                let x = ax + aw - w;
                Painter::outlined(pm, x * s, by * s, w * s, bh * s, round(bh / 2.0) * s, alpha(text, if hov(STOP) { 0.14 } else { 0.04 }), s, alpha(text, 0.22));
                p.text_k(pm, &t, (x + 9.0) * s, (by + bh / 2.0) * s, 11.0 * s, text, 3);
                out.push((x, by, w, bh, STOP));
            }
        }
    }
    let mut ids = Vec::new();
    let mut y = ay;
    for (k, j) in which.iter().map(|k| &jobs[*k]).enumerate() {
        let mid = y + rh / 2.0;
        let (g, gc) = match &j.state {
            State::Waiting => ("schedule", subc),
            State::Working(..) => (if matches!(j.src, Src::Link(_)) { "download" } else { "sync" }, accent),
            State::Done(_) => ("check_circle", accent),
            State::Failed(_) => ("error", danger(p)),
            State::Stopped => ("close", subc),
        };
        icon(p, pm, g, (ax + 10.0) * s, mid * s, 18.0 * s, gc, matches!(j.state, State::Done(_) | State::Failed(_)));
        // (its buttons at the right: Cancel while it's to come; then ×, and its folder once made)
        let id = ROW + k as u8;
        let gone = GONE + k as u8;
        let done = matches!(j.state, State::Done(_));
        let working = matches!(j.state, State::Waiting | State::Working(..));
        let bw = if working { p.width_k(crate::i18n::tr("Cancel"), 11.0 * s, 3) / s + 18.0 } else if done { 54.0 } else { 26.0 };
        let bxx = ax + aw - bw;
        if working {
            Painter::outlined(pm, bxx * s, (mid - 12.0) * s, bw * s, 24.0 * s, round(12.0) * s, alpha(text, if hov(id) { 0.14 } else { 0.04 }), s, alpha(text, 0.22));
            p.text_k(pm, "Cancel", (bxx + 9.0) * s, mid * s, 11.0 * s, text, 3);
        } else {
            for (g, id, x) in [("folder_open", id, bxx), ("close", gone, ax + aw - 26.0)].into_iter().skip(!done as usize) {
                if hov(id) { Painter::pill(pm, x * s, (mid - 13.0) * s, 26.0 * s, 26.0 * s, round(13.0) * s, alpha(text, 0.12)); }
                icon(p, pm, g, (x + 13.0) * s, mid * s, 16.0 * s, alpha(text, 0.8), false);
                out.push((x, mid - 13.0, 26.0, 26.0, id));
            }
        }
        if working { out.push((bxx, mid - 13.0, bw, 26.0, id)); }
        ids.push(j.id);
        // its name, and what's happening under it
        let (tx, room) = (ax + 26.0, (aw - 26.0 - bw - 8.0).max(10.0));
        let name = elide(p, &j.name, 12.5 * s, 3, room * s);
        p.text_k(pm, &name, tx * s, (mid - 7.0) * s, 12.5 * s, text, 3);
        let (said, col) = match &j.state {
            State::Waiting => (crate::i18n::trf("Waiting · {}", &[&fmt(j.fmt).name]), subc),
            State::Working(Some(f), what) => (format!("{} {} · {} %", crate::i18n::tr(what), fmt(j.fmt).name, (f * 100.0).floor() as i32), subc),
            State::Working(None, what) => (format!("{}… {}", crate::i18n::tr(what), fmt(j.fmt).name), subc),
            State::Done(f) => (format!("{} · {}", crate::i18n::tr(&place_name(f)), f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()), subc),
            State::Failed(e) => (e.clone(), danger(p)),
            State::Stopped => ("Stopped".into(), subc),
        };
        let said = elide(p, &said, 11.0 * s, 0, room * s);
        p.text_k(pm, &said, tx * s, (mid + 8.0) * s, 11.0 * s, col, 0);
        // (how far, as a thin line under it)
        if let State::Working(Some(f), _) = j.state {
            Painter::pill(pm, tx * s, (y + rh - 3.0) * s, room * s, 2.5 * s, round(1.25) * s, alpha(text, 0.12));
            if f > 0.0 { Painter::pill(pm, tx * s, (y + rh - 3.0) * s, (room * f).max(2.5) * s, 2.5 * s, round(1.25) * s, accent); }
        }
        y += rh;
    }
    let mut rows = lock(&ROWS);
    rows.retain(|x| x.0 != widget);
    rows.push((widget.into(), ids));
}

/// what the other widget of this engine needs of it
pub(crate) fn jobs_of(widget: &str) -> Vec<Job> { list(widget) }
pub(crate) fn any_finished(jobs: &[Job]) -> bool { jobs.iter().any(|j| j.state.finished()) }
pub(crate) fn no_rows(widget: &str) { lock(&ROWS).retain(|x| x.0 != widget); }
pub(crate) fn said(widget: &str) -> Option<String> { lock(&NOTE).iter().find(|x| x.0 == widget).map(|x| x.1.clone()) }
pub(crate) fn say(widget: &str, text: Option<&str>) { note(widget, text); changed(); }
pub(crate) fn is_over(widget: &str) -> bool { hovered(widget) }
pub(crate) fn rounded(r: f32) -> f32 { round(r) }
pub(crate) fn red(p: &Painter) -> Color { danger(p) }
/// the clipboard's text (wl-paste), on the thread that asks: 4 MB of it at most, tens of thousands
/// of files
pub(crate) fn clipboard() -> String {
    const MOST: usize = 4 << 20;
    Command::new("wl-paste").arg("-n").stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok().map(|mut c| {
        let mut t = Vec::new();
        if let Some(o) = c.stdout.take() { let _ = o.take(MOST as u64 + 1).read_to_end(&mut t); }
        let _ = c.kill();
        let _ = c.wait();
        // (cut short: at a space or a line's end, not in the middle of an address)
        if t.len() > MOST { let end = t.iter().rposition(|b| b.is_ascii_whitespace()).unwrap_or(0); t.truncate(end); }
        String::from_utf8_lossy(&t).into_owned()
    }).unwrap_or_default()
}
/// the job in a widget's row `k`, as last drawn
fn in_row(widget: &str, k: usize) -> Option<Job> {
    let id = lock(&ROWS).iter().find(|r| r.0 == widget).and_then(|r| r.1.get(k).copied())?;
    lock(&JOBS).iter().find(|j| j.id == id).cloned()
}
/// a finished job's × pressed (`b`: GONE + its row): off the list. What it made stays where it is
pub(crate) fn row_gone(widget: &str, b: u8) {
    let Some(job) = in_row(widget, (b - GONE) as usize).filter(|j| j.state.finished()) else { return };
    lock(&JOBS).retain(|j| j.id != job.id);
    changed();
}
/// a job's button pressed (`b`: ROW + its row): Cancel, or its folder
pub(crate) fn row_press(widget: &str, b: u8) {
    let Some(job) = in_row(widget, (b - ROW) as usize) else { return };
    match job.state {
        State::Waiting | State::Working(..) => stop(job.id),
        State::Done(p) => if let Some(d) = p.parent() { open(d) },
        _ => {}
    }
}
/// a widget's finished jobs let go (the list only: their files stay)
pub(crate) fn clear(widget: &str) { lock(&JOBS).retain(|j| j.widget != widget || !j.state.finished()); note(widget, None); changed(); }
pub(crate) fn folder(widget: &str) { open(&last_dir(widget)); }

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = PathBuf::from(format!("/tmp/claude-1000/convert-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_name_thats_taken_gets_a_number() {
        let d = scratch("names");
        assert_eq!(free_name(&d, "photo", "png"), d.join("photo.png"));
        std::fs::write(d.join("photo.png"), "a").unwrap();
        assert_eq!(free_name(&d, "photo", "png"), d.join("photo (2).png"));
        std::fs::write(d.join("photo (2).png"), "b").unwrap();
        assert_eq!(free_name(&d, "photo", "png"), d.join("photo (3).png"));
        // (a dangling link is taken too)
        std::os::unix::fs::symlink(d.join("nowhere"), d.join("photo (3).png")).unwrap();
        assert_eq!(free_name(&d, "photo", "png"), d.join("photo (4).png"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn placing_never_writes_over() {
        let d = scratch("place");
        std::fs::write(d.join("song.mp3"), "mine").unwrap();
        let tmp = d.join(".part.mp3");
        std::fs::write(&tmp, "new").unwrap();
        let got = place(&tmp, &d, "song", "mp3").unwrap();
        assert_eq!(got, d.join("song (2).mp3"));
        assert_eq!(std::fs::read_to_string(d.join("song.mp3")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(&got).unwrap(), "new");
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn links_and_files_are_found() {
        let d = scratch("parse");
        std::fs::write(d.join("a b.png"), "x").unwrap();
        let uris = format!("file://{}/a%20b.png\r\nfile://{}/missing.png\r\n# a comment\r\nhttps://www.youtube.com/watch?v=abc\r\n", d.display(), d.display());
        let (f, l) = parse(&uris);
        assert_eq!(f, vec![d.join("a b.png")]);
        assert_eq!(l, vec!["https://www.youtube.com/watch?v=abc".to_string()]);
        // (links in a sentence, the punctuation round them left off; the same one once)
        let (_, l) = parse("look (https://vm.tiktok.com/ZM123/), and <https://x.com/a/status/1>. https://vm.tiktok.com/ZM123/");
        assert_eq!(l, vec!["https://vm.tiktok.com/ZM123/".to_string(), "https://x.com/a/status/1".to_string()]);
        for bad in ["ftp://a.com/x", "https://", "https://nohost/x", "javascript:alert(1)", "http://a..b/", "https://-x.com\u{7}"] { assert_eq!(link(bad), None, "{bad}"); }
        assert!(link("HTTP://Example.com:8080/v").is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn everything_dropped_is_taken() {
        // (#766: the 101st file and the 21st link were left out)
        let d = scratch("many");
        let mut text = String::new();
        for k in 0..101 { let f = d.join(format!("{k}.png")); std::fs::write(&f, "x").unwrap(); text += &format!("file://{}\n", f.display()); }
        assert_eq!(parse(&format!("{text}{text}")).0.len(), 101);
        let links: String = (0..21).map(|k| format!("https://a.example/{k}\n")).collect();
        let (_, l) = parse(&links);
        assert_eq!((l.len(), l[20].as_str()), (21, "https://a.example/20"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_link_keeps_its_own_brackets() {
        let one = |t: &str| parse(t).1;
        // (#767: an address by itself, as it is)
        for u in ["https://example.org/clip_(live)", "https://example.org/Yahoo!", "https://example.org/a_(b)_(c).", "https://example.org/x[1]"] {
            assert_eq!(one(u), vec![u.to_string()]);
            assert_eq!(one(&format!("# a comment\r\n {u}\r\n")), vec![u.to_string()]);
        }
        // (in a sentence: its own brackets kept, the ones round it and the full stop left off)
        for t in ["see https://example.org/clip_(live), it's good", "see (https://example.org/clip_(live)).", "<https://example.org/clip_(live)>", "\"https://example.org/clip_(live)\"", "listen: [https://example.org/clip_(live)]"] {
            assert_eq!(one(t), vec!["https://example.org/clip_(live)".to_string()], "{t}");
        }
    }

    #[test]
    fn the_running_job_is_always_in_sight() {
        // (16 files: the first one runs, and was 16th in the list, under 15 rows at most (#782))
        let job = |id: u64, state: State| Job { id, widget: "p".into(), name: String::new(), src: Src::Link(String::new()), fmt: "mp3", state, quality: None };
        let mut jobs: Vec<Job> = (2..=16).rev().map(|id| job(id, State::Waiting)).collect();
        jobs.push(job(1, State::Working(None, "Starting")));
        for fit in 1..=15 {
            let (first, _, pages) = on_page(&jobs, fit, 0);
            assert_eq!(jobs[first[0]].id, 1);
            assert!(pages > 1);
            // (every job on some page, what's running on each of them from two rows on)
            let mut seen: Vec<u64> = Vec::new();
            for page in 0..pages {
                let (w, at, _) = on_page(&jobs, fit, page);
                assert!(at == page && !w.is_empty() && w.len() <= fit);
                assert!(fit == 1 || jobs[w[0]].id == 1);
                seen.extend(w.iter().map(|k| jobs[*k].id));
            }
            seen.sort();
            seen.dedup();
            assert_eq!(seen, (1..=16).collect::<Vec<_>>());
        }
        // (a page past the last, the jobs gone meanwhile: the last one; all in sight: one page)
        assert_eq!(on_page(&jobs, 4, 99).1, 4);
        assert_eq!(on_page(&jobs[13..], 3, 2), (vec![2, 0, 1], 0, 1));
        assert_eq!(on_page(&jobs, 0, 0), (vec![], 0, 1));
    }

    /// both widgets with 16 files in them, at their own size and smaller: what runs is the first
    /// row with its Cancel, and the pages are gone through by their arrows. ($CONVERT_SHOTS: a
    /// folder the pictures are kept in)
    #[test]
    fn the_rows_and_their_pages_as_drawn() {
        let media = crate::widgets::Media::default();
        let c = crate::widgets::Ctx { sys: Default::default(), weather: None, feed: &[], editing: false, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.5, avatar: None, lyrics: None, levels: &[], hold: None, fp: Default::default() };
        let mut p = Painter::new();
        for (kind, w, h, under) in [("convert", 340u32, 280u32, true), ("convert", 340, 190, false), ("convert", 250, 240, false), ("convert", 250, 290, true), ("download", 340, 380, false), ("download", 340, 470, true)] {
            let me = format!("shot-{kind}-{w}x{h}");
            let job = |k: u64| Job { id: 9300 + k, widget: me.clone(), name: format!("Holiday clip {k}.mov"), src: Src::File(PathBuf::from("/x")), fmt: "mp4", state: if k == 1 { State::Working(Some(0.42), "Converting") } else if k == 2 && under { State::Working(None, "Starting") } else { State::Failed("It's gone".into()) }, quality: None };
            lock(&JOBS).extend((1..=16).map(job));
            let spec = crate::widgets::Spec { id: me.clone(), kind: kind.into(), face: "default".into(), screen: String::new(), x: 0.0, y: 0.0, w, h, opts: serde_json::json!({ "background": "normal", "format": "mp4" }), dh: 0.0 };
            let mut draw = |name: &str| {
                let mut buf = vec![0u8; (w * h * 4 * 4) as usize];
                let b = crate::widgets::paint(&mut p, &mut buf, w * 2, h * 2, 2.0, &spec, &c);
                if let Ok(dir) = std::env::var("CONVERT_SHOTS") { let _ = tiny_skia::PixmapRef::from_bytes(&buf, w * 2, h * 2).unwrap().to_owned().save_png(format!("{dir}/{me}{name}.png")); }
                b
            };
            let rows = || lock(&ROWS).iter().find(|r| r.0 == me).map(|r| r.1.clone()).unwrap_or_default();
            let b = draw("-1");
            let has = |b: &Buttons, id: u8| b.iter().any(|x| x.4 == id);
            assert!(has(&b, ROW) && has(&b, ON) && !has(&b, BACK), "{me}: {b:?}");
            assert!(rows()[..rows().len().min(2)].contains(&9301), "{me}: {:?}", rows());
            // (two of them not done: all can be cancelled at once, when there's the line for it)
            assert_eq!(has(&b, STOP), under, "{me}");
            assert!(b.iter().all(|x| x.0 >= 0.0 && x.0 + x.2 <= w as f32 && x.1 + x.3 <= h as f32), "{me}: {b:?}");
            // (none over another)
            for (k, x) in b.iter().enumerate() { for y in &b[k + 1..] { assert!(x.0 + x.2 <= y.0 + 0.5 || y.0 + y.2 <= x.0 + 0.5 || x.1 + x.3 <= y.1 + 0.5 || y.1 + y.3 <= x.1 + 0.5, "{me}: {x:?} {y:?}"); } }
            let first = rows();
            row_or_page(kind, &me, ON);
            let b = draw("-2");
            assert!(has(&b, BACK), "{me}");
            assert!(rows() != first && (!under || rows()[0] >= 9301 && rows()[0] <= 9302), "{me}: {:?}", rows());
            row_or_page(kind, &me, BACK);
            draw("-1");
            assert_eq!(rows(), first, "{me}");
            lock(&JOBS).retain(|j| j.widget != me);
        }
    }
    fn row_or_page(kind: &str, widget: &str, b: u8) {
        if kind == "convert" { press(widget, &Value::Null, b); } else { crate::wdownload::press(widget, &Value::Null, b); }
    }

    /// × beside a finished one takes that one off the list, × in the corner all of them; the files
    /// stay, and so does what's still running
    #[test]
    fn the_crosses_clear_the_list_and_keep_the_files() {
        let media = crate::widgets::Media::default();
        let c = crate::widgets::Ctx { sys: Default::default(), weather: None, feed: &[], editing: false, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.5, avatar: None, lyrics: None, levels: &[], hold: None, fp: Default::default() };
        let mut p = Painter::new();
        let dir = std::env::temp_dir().join(format!("monolith-cross-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (kind, w, h) in [("download", 340u32, 470u32), ("convert", 340, 380), ("convert", 250, 380)] {
            let me = format!("cross-{kind}-{w}");
            let file = |k: u64| dir.join(format!("Holiday {k}.mp4"));
            for k in 1..=3 { std::fs::write(file(k), b"film").unwrap(); }
            let job = |k: u64, state: State| Job { id: 9400 + k, widget: me.clone(), name: format!("Holiday clip {k}"), src: Src::Link("https://a.example/x".into()), fmt: "mp4", state, quality: None };
            {
                let mut j = lock(&JOBS);
                j.extend((1..=3).map(|k| job(k, State::Done(file(k)))));
                j.push(job(4, State::Working(Some(0.4), "Downloading")));
            }
            let spec = crate::widgets::Spec { id: me.clone(), kind: kind.into(), face: "default".into(), screen: String::new(), x: 0.0, y: 0.0, w, h, opts: serde_json::json!({ "background": "normal", "format": "mp4" }), dh: 0.0 };
            let mut draw = |name: &str| {
                let mut buf = vec![0u8; (w * h * 4 * 4) as usize];
                let b = crate::widgets::paint(&mut p, &mut buf, w * 2, h * 2, 2.0, &spec, &c);
                if let Ok(dir) = std::env::var("CONVERT_SHOTS") { let _ = tiny_skia::PixmapRef::from_bytes(&buf, w * 2, h * 2).unwrap().to_owned().save_png(format!("{dir}/{me}{name}.png")); }
                b
            };
            let left = || lock(&JOBS).iter().filter(|j| j.widget == me).map(|j| j.id).collect::<Vec<_>>();
            let b = draw("-1");
            let has = |b: &Buttons, id: u8| b.iter().any(|x| x.4 == id);
            // (the first row still runs: its Cancel, no ×)
            assert!(has(&b, ROW) && !has(&b, GONE) && has(&b, ROW + 1) && has(&b, GONE + 1), "{me}: {b:?}");
            // (the corner is ×'s)
            let x = b.iter().find(|x| x.4 == CLEAR).unwrap();
            assert!(b.iter().filter(|y| y.1 < 40.0).all(|y| y.0 <= x.0), "{me}: {b:?}");
            for (k, x) in b.iter().enumerate() { for y in &b[k + 1..] { assert!(x.0 + x.2 <= y.0 + 0.5 || y.0 + y.2 <= x.0 + 0.5 || x.1 + x.3 <= y.1 + 0.5 || y.1 + y.3 <= x.1 + 0.5, "{me}: {x:?} {y:?}"); } }
            row_or_page(kind, &me, GONE);
            assert_eq!(left(), [9401, 9402, 9403, 9404], "{me}: the running one has no ×");
            row_or_page(kind, &me, GONE + 1);
            assert_eq!(left(), [9401, 9402, 9404], "{me}");
            draw("-2");
            row_or_page(kind, &me, CLEAR);
            assert_eq!(left(), [9404], "{me}");
            assert!(!has(&draw("-3"), CLEAR), "{me}");
            for k in 1..=3 { assert_eq!(std::fs::read(file(k)).unwrap(), b"film"); }
            lock(&JOBS).retain(|j| j.widget != me);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_slow_probe_is_ended() {
        let sh = |t: &str| { let mut c = Command::new("sh"); c.args(["-c", t]); c };
        assert_eq!(number_from(9101, sh("echo 12.5"), Duration::from_secs(5)), Some(12.5));
        // (no answer in time: made without)
        let t = Instant::now();
        assert_eq!(number_from(9102, sh("sleep 20; echo 3"), Duration::from_millis(300)), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        // (Cancel while it's asked (#783))
        lock(&JOBS).push(Job { id: 9103, widget: "probe".into(), name: String::new(), src: Src::Link(String::new()), fmt: "mp3", state: State::Working(None, "Starting"), quality: None });
        let t = Instant::now();
        std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(300)); stop(9103); });
        assert_eq!(number_from(9103, sh("sleep 20; echo 3"), Duration::from_secs(15)), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        let t = Instant::now();
        while lock(&RUNNING).iter().any(|r| (9101..=9103).contains(&r.0)) { assert!(t.elapsed() < Duration::from_secs(5), "left running"); std::thread::sleep(Duration::from_millis(20)); }
    }

    #[test]
    fn a_cancelled_job_stays_cancelled_with_its_row_gone() {
        // (#784: cancelled, then the row cleared, while its length was still being asked)
        let d = scratch("gone");
        lock(&JOBS).push(Job { id: 9201, widget: "gone".into(), name: String::new(), src: Src::Link(String::new()), fmt: "mp3", state: State::Working(None, "Starting"), quality: None });
        stop(9201);
        clear("gone");
        assert!(list("gone").is_empty() && stopped(9201));
        // (nothing more is started, and nothing saved)
        assert_eq!(run(9201, Command::new("touch").arg(d.join("started")), |_| {}), Err("Stopped".into()));
        std::fs::write(d.join(".part.mp3"), "x").unwrap();
        assert!(save(9201, &d.join(".part.mp3"), &d, "song", "mp3").is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn each_file_goes_to_its_tool() {
        assert_eq!(route("jpg", fmt("png")), Ok(Tool::Magick));
        assert_eq!(route("HEIC", fmt("jpg")), Ok(Tool::Magick));
        assert!(route("jpeg", fmt("jpg")).is_err());
        assert!(route("tif", fmt("tiff")).is_err());
        assert_eq!(route("mkv", fmt("mp3")), Ok(Tool::Ffmpeg));
        assert_eq!(route("flac", fmt("opus")), Ok(Tool::Ffmpeg));
        assert_eq!(route("gif", fmt("mp4")), Ok(Tool::Ffmpeg));
        assert_eq!(route("png", fmt("gif")), Ok(Tool::Magick));
        assert!(route("png", fmt("mp3")).is_err());
        assert!(route("mp3", fmt("mp4")).is_err());
        assert!(route("mp4", fmt("png")).is_err());
        // (a name without a known extension: tried, the tool says if it can't)
        assert_eq!(route("", fmt("webp")), Ok(Tool::Magick));
    }

    #[test]
    fn arguments_for_each_format() {
        let (src, out) = (Path::new("/p/in put.mov"), Path::new("/p/.x.mp3"));
        let a: Vec<String> = ffmpeg_args(src, out, "mp3").iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(a[a.iter().position(|x| x == "-i").unwrap() + 1], "/p/in put.mov");
        assert!(a.contains(&"-n".into()) && a.contains(&"libmp3lame".into()));
        assert_eq!(a.last().unwrap(), "/p/.x.mp3");
        let v: Vec<String> = ffmpeg_args(src, Path::new("/p/o.mp4"), "mp4").iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert!(v.contains(&"libx264".into()) && v.contains(&"+faststart".into()));
        let m: Vec<String> = magick_args(Path::new("/p/a.gif"), Path::new("/p/o.png"), "png").iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(m[0], "/p/a.gif[0]");
        let m: Vec<String> = magick_args(Path::new("/p/a.png"), Path::new("/p/o.pdf"), "pdf").iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(m[0], "/p/a.png");
        let m: Vec<String> = magick_args(Path::new("/p/a.png"), Path::new("/p/o.jpg"), "jpg").iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert!(m.contains(&"-flatten".into()));
        let y = ytdlp_args("https://youtu.be/x", Path::new("/d/w"), "mp3");
        assert!(y.windows(2).any(|w| w[0] == "--audio-format" && w[1] == "mp3"));
        assert!(y.contains(&"--ignore-config".into()) && !y.iter().any(|x| x.contains("cookies")));
        assert_eq!(&y[y.len() - 2..], &["--".to_string(), "https://youtu.be/x".to_string()]);
        let y = ytdlp_args("https://youtu.be/x", Path::new("/d/w"), "ogg");
        assert!(y.windows(2).any(|w| w[0] == "--audio-format" && w[1] == "vorbis"));
        let y = ytdlp_args("https://youtu.be/x", Path::new("/d/w"), "webm");
        assert!(y.windows(2).any(|w| w[0] == "--recode-video" && w[1] == "webm"));
    }

    #[test]
    fn progress_and_errors_read() {
        assert_eq!(ytdlp_progress("MONOP 50 200 NA"), Some(0.25));
        assert_eq!(ytdlp_progress("MONOP 50 NA 100"), Some(0.5));
        assert_eq!(ytdlp_progress("MONOP 50 NA NA"), None);
        assert_eq!(short_error("[youtube] x: Downloading\nERROR: [youtube] aaaaaaaaaaa: This video is unavailable"), "This video is unavailable");
        assert_eq!(short_error("ERROR: Unsupported URL: https://example.com/"), "This site isn't supported");
        assert_eq!(short_error("ERROR: [generic] nothing: Unable to download webpage: HTTP Error 404: Not Found (caused by <HTTPError 404>)"), "Not found (404)");
        assert_eq!(short_error("magick: improper image header `/p/a.png' @ error/png.c/ReadPNGImage/4092."), "improper image header `/p/a.png'");
        let long = format!("ERROR: {}", "word ".repeat(40));
        assert!(short_error(&long).chars().count() <= 91);
    }

    #[test]
    fn downloads_from_user_dirs() {
        assert_eq!(download_dir_from("XDG_DOWNLOAD_DIR=\"$HOME/Fichiers\"\n", "/home/u"), Some(PathBuf::from("/home/u/Fichiers")));
        assert_eq!(download_dir_from("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", "/home/u"), None);
        assert_eq!(download_dir_from("XDG_DESKTOP_DIR=\"$HOME/Desktop\"\n", "/home/u"), None);
    }

    /// the real tools, when they're here: a picture and a sound converted, the originals kept, a
    /// second time beside the first
    #[test]
    fn converts_with_the_real_tools() {
        let have = |p: &str| Command::new(p).arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok();
        let d = scratch("real");
        if have("magick") {
            assert!(Command::new("magick").args(["-size", "40x30", "xc:red"]).arg(d.join("red.png")).status().unwrap().success());
            let before = std::fs::read(d.join("red.png")).unwrap();
            let job = Job { id: 9001, widget: "t".into(), name: "red.png".into(), src: Src::File(d.join("red.png")), fmt: "jpg", state: State::Working(None, "Starting"), quality: None };
            assert_eq!(convert_file(&job, &d.join("red.png")).unwrap(), d.join("red.jpg"));
            assert_eq!(convert_file(&job, &d.join("red.png")).unwrap(), d.join("red (2).jpg"));
            assert_eq!(std::fs::read(d.join("red.png")).unwrap(), before);
            let pdf = Job { fmt: "pdf", ..job.clone() };
            if let Ok(p) = convert_file(&pdf, &d.join("red.png")) { assert_eq!(p, d.join("red.pdf")); }
        }
        if have("ffmpeg") {
            assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=duration=1"]).arg(d.join("beep.wav")).status().unwrap().success());
            let job = Job { id: 9002, widget: "t".into(), name: "beep.wav".into(), src: Src::File(d.join("beep.wav")), fmt: "mp3", state: State::Working(None, "Starting"), quality: None };
            assert_eq!(convert_file(&job, &d.join("beep.wav")).unwrap(), d.join("beep.mp3"));
            assert!(std::fs::metadata(d.join("beep.mp3")).unwrap().len() > 0);
            let bad = Job { fmt: "mp4", ..job.clone() };
            assert!(convert_file(&bad, &d.join("beep.wav")).is_err());
        }
        // (nothing half-made left behind)
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".monolith-convert")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a long conversion shows how far it is, and Cancel stops it with nothing left behind
    #[test]
    fn progress_then_cancel() {
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() { return; }
        let d = scratch("cancel");
        assert!(Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=40", "-c:v", "libx264", "-preset", "ultrafast"]).arg(d.join("clip.mp4")).status().unwrap().success());
        let uris = format!("file://{}/clip.mp4\n", d.display());
        assert_eq!(add("cancel-test", fmt("webm"), &uris), 1);
        let id = || lock(&JOBS).iter().find(|j| j.widget == "cancel-test").map(|j| (j.id, j.state.clone())).unwrap();
        let t = Instant::now();
        let mut seen = None;
        while t.elapsed() < Duration::from_secs(60) {
            if let (_, State::Working(Some(f), _)) = id() { if f > 0.0 { seen = Some(f); break; } }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(seen.is_some(), "no progress: {:?}", id().1);
        // (two more behind it, then Cancel all: none of them starts)
        for n in ["b", "c"] { std::fs::copy(d.join("clip.mp4"), d.join(format!("{n}.mp4"))).unwrap(); }
        assert_eq!(add("cancel-test", fmt("webm"), &format!("{}/b.mp4\n{}/c.mp4", d.display(), d.display())), 2);
        press("cancel-test", &Value::Null, STOP);
        assert!(list("cancel-test").iter().all(|j| j.state == State::Stopped));
        for n in ["b", "c"] { std::fs::remove_file(d.join(format!("{n}.mp4"))).unwrap(); }
        let t = Instant::now();
        while lock(&RUNNING).iter().any(|r| r.0 == id().0) && t.elapsed() < Duration::from_secs(10) { std::thread::sleep(Duration::from_millis(50)); }
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(id().1, State::Stopped);
        let left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["clip.mp4".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
