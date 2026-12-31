//! Clips (Settings → Gaming → Clips, `monolith clip`, `monolith clips`): the last seconds of a
//! screen are kept in memory and a key saves them. gpu-screen-recorder does the keeping: the
//! graphics card encodes, the processor has next to nothing to do. Here: how it's started, asked to
//! save, what's done to a clip after (named, cut, the overlays put on it, a link made of it) and
//! the list of them. The window: clipwin.rs, painted by clippage.rs; what plays in it: clipplay.rs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// what's set (clips.*)
#[derive(Clone, PartialEq, Debug)]
pub struct Opts {
    pub on: bool, pub secs: u32, pub screen: String, pub fps: u32, pub quality: String, pub size: String,
    pub sound: bool, pub mic: bool,
    /// only in Game mode or with something fullscreen
    pub games: bool,
    /// kept on the drive, not in memory
    pub disk: bool,
    /// the performance overlay and the keys, put on the clip though they aren't on the screen
    pub hud: bool, pub pad: bool,
    /// apps whose sound stays out of it ("discord, spotify")
    pub mute: Vec<String>,
    /// all of them together at most, in GB (0: no limit)
    pub most: u32,
}
impl Opts {
    pub fn of(v: &Value) -> Opts {
        let c = &v["clips"];
        let s = |k: &str, d: &str| c[k].as_str().unwrap_or(d).to_string();
        let b = |k: &str, d: bool| c[k].as_bool().unwrap_or(d);
        Opts {
            on: b("on", false), secs: c["seconds"].as_f64().unwrap_or(60.0).clamp(10.0, 1800.0) as u32, screen: s("screen", ""),
            fps: c["fps"].as_f64().unwrap_or(60.0).clamp(24.0, 240.0) as u32, quality: s("quality", "high"), size: s("size", ""),
            sound: b("sound", true), mic: b("mic", false), games: s("when", "always") == "games", disk: s("store", "ram") == "disk",
            hud: b("hud", false), pad: b("pad", false),
            mute: s("mute", "").split(',').map(|a| a.trim().replace('|', "")).filter(|a| !a.is_empty()).collect(),
            most: v["clips"]["most"].as_f64().unwrap_or(0.0).clamp(0.0, 100_000.0) as u32,
        }
    }
    /// how much a second of it is (kbit): by how many pixels a second there are, so what's kept has
    /// a size that's known
    pub fn kbps(&self, screen: (u32, u32)) -> u32 {
        let (mut w, mut h) = (screen.0.max(640) as f64, screen.1.max(360) as f64);
        if let Some((mw, mh)) = limit(&self.size) { let k = (mw as f64 / w).min(mh as f64 / h).min(1.0); w *= k; h *= k; }
        let bits = match self.quality.as_str() { "medium" => 0.06, "best" => 0.17, _ => 0.10 };
        // (twice the pictures aren't twice the work: they look more alike)
        let rate = 60.0 * (self.fps as f64 / 60.0).powf(0.6);
        ((w * h * rate * bits / 1000.0) as u32).clamp(3_000, 150_000)
    }
    /// megabytes held all the time
    pub fn holds(&self, screen: (u32, u32)) -> u32 { ((self.kbps(screen) as u64 + 160) * self.secs as u64 / 8 / 1000) as u32 }
}
fn limit(size: &str) -> Option<(u32, u32)> { match size { "1440" => Some((2560, 1440)), "1080" => Some((1920, 1080)), "720" => Some((1280, 720)), _ => None } }

pub fn home() -> String { std::env::var("HOME").unwrap_or_default() }
pub fn folder(v: &Value) -> PathBuf {
    let t = v["clips"]["folder"].as_str().unwrap_or("").trim().to_string();
    match t.strip_prefix('~') { _ if t.is_empty() => crate::deskicons::own_dir("VIDEOS", "Videos", "Clips"), Some(r) => PathBuf::from(format!("{}{r}", home())), None if t.starts_with('/') => PathBuf::from(t), None => PathBuf::from(home()).join(t) }
}
pub fn socket() -> PathBuf { crate::secure::runtime_dir().join("monolith-clips.sock") }
pub fn log() -> PathBuf { crate::secure::runtime_dir().join("monolith-clips.log") }

/// whether clips can be kept here, and what's missing if not
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Can { Yes, NoRecorder, NoRight }
/// gpu-screen-recorder reads the screen through a helper of its own that needs a right (a file
/// capability, put on it by its package). Without it, it asks for the password at every start: never
/// started then, said instead
pub fn can() -> Can {
    let Some(_) = which("gpu-screen-recorder") else { return Can::NoRecorder };
    match which("gsr-kms-server") { Some(k) if has_right(&k) => Can::Yes, _ => Can::NoRight }
}
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| { use std::os::unix::fs::PermissionsExt; std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) }))
}
fn has_right(f: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        // (NixOS's wrapper has it in its own way: a set-uid or capability wrapper in this folder)
        if f.starts_with("/run/wrappers") || std::env::var_os("MONOLITH_CLIPS_ANYWAY").is_some() { return true; }
        let real = std::fs::canonicalize(f).unwrap_or_else(|_| f.to_path_buf());
        let Ok(p) = std::ffi::CString::new(real.as_os_str().as_bytes()) else { return false };
        unsafe { libc::getxattr(p.as_ptr(), c"security.capability".as_ptr(), std::ptr::null_mut(), 0) > 0 }
    }
    #[cfg(not(target_os = "linux"))]
    { let _ = f; false }
}

/// what this gpu-screen-recorder knows (its own usage line)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Knows { pub ipc: bool, pub meta: bool, pub cpu: bool, pub store: bool, pub session: bool }
pub fn knows() -> Knows {
    static K: std::sync::OnceLock<Knows> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        let o = Command::new("gpu-screen-recorder").arg("--help").stdin(Stdio::null()).output();
        o.map(|o| knows_from(&format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))).unwrap_or_default()
    })
}
fn knows_from(t: &str) -> Knows { Knows { ipc: t.contains("[-ipc"), meta: t.contains("[-exclude-metadata"), cpu: t.contains("[-fallback-cpu-encoding"), store: t.contains("[-replay-storage"), session: t.contains("[-ro ") } }

/// how it's started
pub fn args(o: &Opts, screen: &str, size: (u32, u32), into: &Path, k: Knows) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut put = |n: &str, v: String| { a.push(n.into()); a.push(v); };
    put("-w", screen.into());
    put("-c", "mp4".into());
    put("-r", o.secs.to_string());
    put("-f", o.fps.to_string());
    // (H.264: what a browser and Discord play as well)
    put("-k", "h264".into());
    put("-bm", "cbr".into());
    put("-q", o.kbps(size).to_string());
    // (a whole picture every second: a clip starts within a second of what was asked)
    put("-keyint", "1".into());
    put("-v", "no".into());
    if let Some((w, h)) = limit(&o.size).filter(|l| size.0 > l.0 || size.1 > l.1) { put("-s", format!("{w}x{h}")); }
    // (some apps left out: every other one's sound, in place of what the speakers get)
    let pc = if o.mute.is_empty() { "default_output".to_string() } else { o.mute.iter().map(|a| format!("app-inverse:{a}")).collect::<Vec<_>>().join("|") };
    match (o.sound, o.mic) {
        // (first both together, what any player plays; then each alone, so your voice can be left
        // out of a version later. Apps left out can't share a track with a microphone in this
        // recorder's words, so there the two are only apart, and put together once it's saved)
        (true, true) if o.mute.is_empty() => { put("-a", format!("{pc}|default_input")); put("-a", pc); put("-a", "default_input".into()); }
        (true, true) => { put("-a", pc); put("-a", "default_input".into()); }
        (true, false) => put("-a", pc),
        (false, true) => put("-a", "default_input".into()),
        _ => {}
    }
    if o.sound || o.mic { put("-ac", "aac".into()); }
    // (the names of your audio devices aren't written into it)
    if k.meta { put("-exclude-metadata", "yes".into()); }
    if k.cpu { put("-fallback-cpu-encoding", "yes".into()); }
    if k.store && o.disk { put("-replay-storage", "disk".into()); }
    if k.ipc { put("-ipc", socket().to_string_lossy().into_owned()); }
    put("-o", into.to_string_lossy().into_owned());
    // (a whole session recorded beside it, when asked for)
    if k.session && k.ipc { put("-ro", into.to_string_lossy().into_owned()); }
    a
}

/// asked to save its last `secs` (None: all it has). It answers once the file is there. Needs one
/// that listens (`Knows::ipc`); an older one is told by a signal and says the file's name itself
pub fn ask_save(sock: &Path, secs: Option<u32>) -> Result<PathBuf, String> { ask(sock, "save-replay", secs).and_then(|p| p.ok_or_else(|| "no file".into())) }
/// one word to it and its answer: a file, when it has one
pub fn ask(sock: &Path, word: &str, secs: Option<u32>) -> Result<Option<PathBuf>, String> {
    use std::io::{BufRead, Write};
    let mut s = std::os::unix::net::UnixStream::connect(sock).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(90)));
    let mut q = serde_json::json!({ "id": 1, "name": word });
    if let Some(n) = secs { q["data"] = serde_json::json!({ "seconds": n }); }
    s.write_all(format!("{q}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    std::io::BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&line).map_err(|_| "no answer".to_string())?;
    if v["result"] == "ok" { Ok(v["data"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from)) } else { Err(v["data"].as_str().unwrap_or("it couldn't").to_string()) }
}

/// a name fit for a file: no slashes, no dots at the start, nothing that isn't printed
pub fn clean_name(t: &str) -> String {
    let t: String = t.chars().map(|c| if c == '/' || c == '\\' || c == '\0' || c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // (dots and spaces together: ". .final" became ".final", which the library doesn't show (#1257))
    let mut t = t.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    while t.len() > 180 { t.pop(); }
    t.trim_end().to_string()
}
/// `name.mp4` in `dir`, or `name (2).mp4` … when it's taken
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if !first.exists() { return first; }
    (2..).map(|n| dir.join(format!("{name} ({n}).{ext}"))).find(|p| !p.exists()).unwrap_or(first)
}
pub fn now_name(app: &str) -> String {
    let t = unsafe { let n = libc::time(std::ptr::null_mut()); let mut t: libc::tm = std::mem::zeroed(); libc::localtime_r(&n, &mut t); t };
    clean_name(&format!("{} {:04}-{:02}-{:02} {:02}.{:02}.{:02}", if app.is_empty() { "Clip" } else { app }, t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec))
}

// ── the clips there are ──

#[derive(Clone, PartialEq, Debug)]
pub struct Clip { pub path: PathBuf, pub name: String, pub at: u64, pub bytes: u64, pub info: Option<Info>, pub note: Note }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Info { pub secs: f64, pub w: u32, pub h: u32, pub sound: bool, pub fps: f64, pub tracks: u8 }

/// what's remembered of one: which game or app, a favourite, its link and until when, the moments
/// marked in it. In the clips' own folder (.clips.json), by the file's name, so it goes with them
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Note { pub game: String, pub fav: bool, pub link: Option<(String, u64)>, pub marks: Vec<f64>,
    /// Clips made it. (The folder may hold other videos: those are never cleared away by the limit)
    pub own: bool }
/// which file it is: its size and its time (another video put there under the same name isn't the
/// one Clips made, and was cleared away as if it were (#1254))
fn same_file(p: &Path) -> Option<[u64; 2]> {
    let m = std::fs::metadata(p).ok()?;
    Some([m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()])
}
impl Note {
    fn of(v: &Value, is: Option<[u64; 2]>) -> Note {
        Note { own: is.is_some_and(|is| v["own"] == serde_json::json!(is)), game: v["game"].as_str().unwrap_or("").chars().take(80).collect(), fav: v["fav"].as_bool() == Some(true),
            link: v["link"].as_str().and_then(link_from).zip(v["until"].as_u64()).filter(|l| l.1 > now()),
            marks: v["marks"].as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|m| m.is_finite() && *m >= 0.0).take(200).collect() }
    }
    fn json(&self, is: Option<[u64; 2]>) -> Value {
        let mut m = serde_json::Map::new();
        if !self.game.is_empty() { m.insert("game".into(), self.game.clone().into()); }
        if let Some(is) = is.filter(|_| self.own) { m.insert("own".into(), is.to_vec().into()); }
        if self.fav { m.insert("fav".into(), true.into()); }
        if let Some((l, t)) = &self.link { m.insert("link".into(), l.clone().into()); m.insert("until".into(), (*t).into()); }
        if !self.marks.is_empty() { m.insert("marks".into(), self.marks.iter().map(|x| (x * 100.0).round() / 100.0).collect::<Vec<_>>().into()); }
        Value::Object(m)
    }
}
pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
/// what's noted in a folder. Err: there's a file, but it can't be read or isn't whole
fn notes(dir: &Path) -> Result<serde_json::Map<String, Value>, String> {
    match std::fs::read(dir.join(".clips.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
/// the notes changed (read, changed, written whole; two at once wait for each other). false: they
/// weren't, and the file is as it was
fn notes_changed(dir: &Path, change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> bool {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let file = dir.join(".clips.json");
    let mut all = match notes(dir) {
        Ok(m) => m,
        // (a damaged one is put aside whole before a new one is begun: every favourite, mark and
        // game was gone with the next star (#1258))
        Err(e) => {
            let aside = (1..).map(|n| dir.join(format!(".clips.damaged-{n}.json"))).find(|p| !p.exists()).unwrap_or_default();
            if !file.is_file() || std::fs::read(&file).is_err() || std::fs::rename(&file, &aside).is_err() { eprintln!("clips: {}: {e}", file.display()); return false; }
            eprintln!("clips: {}: {e}: kept as {}", file.display(), aside.display());
            #[cfg(not(test))]
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "video-x-generic", "--", crate::i18n::tr("The clips' notes were damaged"), &crate::i18n::trf("Favourites, marks and games start anew. The old file is kept as {}", &[&aside.display()])]).spawn());
            Default::default()
        }
    };
    change(&mut all);
    let part = dir.join(".clips.json.part");
    std::fs::write(&part, Value::Object(all).to_string()).is_ok() && std::fs::rename(&part, &file).is_ok()
}
/// one's note changed
pub fn note(p: &Path, change: impl FnOnce(&mut Note)) -> bool {
    let (Some(dir), Some(name)) = (p.parent(), p.file_name().map(|n| n.to_string_lossy().into_owned())) else { return false };
    let is = same_file(p);
    notes_changed(dir, |all| {
        // (files gone since: forgotten)
        all.retain(|k, _| *k == name || dir.join(k).exists());
        let mut n = Note::of(all.get(&name).unwrap_or(&Value::Null), is);
        change(&mut n);
        if n == Note::default() { all.remove(&name); } else { all.insert(name, n.json(is)); }
    })
}
/// renamed: its note goes along
pub fn note_moved(from: &Path, to: &Path) {
    let (Some(dir), Some(a), Some(b)) = (from.parent(), from.file_name(), to.file_name()) else { return };
    let (a, b) = (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned());
    if notes(dir).is_ok_and(|m| !m.contains_key(&a)) { return; }
    notes_changed(dir, |all| if let Some(n) = all.remove(&a) { all.insert(b, n); });
}
/// the limit may take this one: Clips made it, it's still that video, and it's no favourite. Asked
/// again just before, as it can have changed since the list was made
pub fn may_go(p: &Path) -> bool {
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { return false };
    notes(dir).ok().and_then(|m| m.get(&*name.to_string_lossy()).map(|v| Note::of(v, same_file(p)))).is_some_and(|n| n.own && !n.fav)
}

/// how they're put in order
pub const ORDERS: [&str; 4] = ["Newest first", "Oldest first", "Longest first", "Biggest first"];
#[derive(Clone, PartialEq, Debug)]
pub enum Show { All, Fav, Game(String) }
/// which are shown, in which order: their places in `l`
pub fn pick(l: &[Clip], show: &Show, find: &str, order: usize) -> Vec<usize> {
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(String::from).collect();
    let mut v: Vec<usize> = (0..l.len()).filter(|i| {
        let c = &l[*i];
        (match show { Show::All => true, Show::Fav => c.note.fav, Show::Game(g) => c.note.game == *g }) && { let hay = format!("{} {}", c.name, c.note.game).to_lowercase(); words.iter().all(|w| hay.contains(w)) }
    }).collect();
    let secs = |i: &usize| l[*i].info.map_or(0.0, |i| i.secs);
    match order { 1 => v.reverse(), 2 => v.sort_by(|a, b| secs(b).total_cmp(&secs(a))), 3 => v.sort_by_key(|i| std::cmp::Reverse(l[*i].bytes)), _ => {} }
    v
}
/// the games there are clips of, the ones with the most first
pub fn games(l: &[Clip]) -> Vec<(String, usize)> {
    let mut m: Vec<(String, usize)> = Vec::new();
    for c in l { if c.note.game.is_empty() { continue; } match m.iter_mut().find(|g| g.0 == c.note.game) { Some(g) => g.1 += 1, None => m.push((c.note.game.clone(), 1)) } }
    m.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    m
}
/// what's over `most` bytes together, of those Clips made itself (the folder may be one with other
/// videos in it): the oldest go first, never a favourite nor the newest
pub fn too_much(l: &[Clip], most: u64) -> Vec<PathBuf> {
    let l: Vec<&Clip> = l.iter().filter(|c| c.note.own).collect();
    let mut sum: u64 = l.iter().map(|c| c.bytes).sum();
    let mut out = Vec::new();
    for c in l.iter().skip(1).rev() { if sum <= most { break; } if c.note.fav { continue; } sum -= c.bytes; out.push(c.path.clone()); }
    out
}

pub fn list(dir: &Path) -> Vec<Clip> {
    let known = notes(dir).unwrap_or_default();
    let mut l: Vec<Clip> = std::fs::read_dir(dir).ok().into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        if !p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["mp4", "mkv", "webm", "mov", "gif"].contains(&x.to_ascii_lowercase().as_str())) { return None; }
        let name = p.file_stem()?.to_string_lossy().into_owned();
        // (one still being made)
        if name.starts_with('.') { return None; }
        let m = std::fs::metadata(&p).ok().filter(|m| m.is_file())?;
        let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let note = p.file_name().and_then(|n| known.get(&*n.to_string_lossy())).map(|v| Note::of(v, same_file(&p))).unwrap_or_default();
        Some(Clip { name, at, bytes: m.len(), info: None, note, path: p })
    }).collect();
    l.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.name.cmp(&b.name)));
    l
}

/// a file given to ffmpeg by its name: never read as an option or as an address of another kind
fn file_arg(p: &Path) -> std::ffi::OsString { let mut o = std::ffi::OsString::from("file:"); o.push(p); o }

pub fn info(p: &Path) -> Option<Info> {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height,avg_frame_rate", "-of", "json"]).arg(file_arg(p)).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    info_from(&serde_json::from_slice(&o.stdout).ok()?)
}
fn info_from(v: &Value) -> Option<Info> {
    let streams = v["streams"].as_array()?;
    let pic = streams.iter().find(|s| s["codec_type"] == "video")?;
    let secs: f64 = v["format"]["duration"].as_str()?.parse().ok()?;
    let fps = pic["avg_frame_rate"].as_str().and_then(|t| t.split_once('/')).and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)).filter(|f| f.is_finite() && *f > 0.0).unwrap_or(60.0);
    Some(Info { secs, w: pic["width"].as_u64()? as u32, h: pic["height"].as_u64()? as u32, sound: streams.iter().any(|s| s["codec_type"] == "audio"), fps, tracks: streams.iter().filter(|s| s["codec_type"] == "audio").count().min(9) as u8 })
}

fn cache() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from(home()).join(".cache"));
    base.join("monolith/clips")
}
fn key(c: &Clip) -> String {
    // (FNV-1a over the path, its time and size: a clip changed gets new pictures)
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in format!("{}|{}|{}", c.path.display(), c.at, c.bytes).bytes() { h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3); }
    format!("{h:016x}")
}
pub const THUMB: (u32, u32) = (480, 270);
/// how many pictures the timeline shows, and how big each is
pub const STRIP: u32 = 12;
pub const STRIP_H: u32 = 135;
/// one picture's place in the strip
pub fn strip_part(n: u32) -> [u32; 4] { let w = STRIP_H * 16 / 9; [n.min(STRIP - 1) * w, 0, w, STRIP_H] }

fn picture(file: &Path, make: impl FnOnce(&Path) -> Command) -> Option<tiny_skia::Pixmap> {
    let read = || std::fs::read(file).ok().and_then(|b| tiny_skia::Pixmap::decode_png(&b).ok());
    if let Some(p) = read() { return Some(p); }
    let _ = std::fs::create_dir_all(file.parent()?);
    let part = file.with_extension("part.png");
    let ok = make(&part).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if ok { let _ = std::fs::rename(&part, file); } else { let _ = std::fs::remove_file(&part); }
    read()
}
fn quiet() -> Command { let mut c = Command::new("nice"); c.args(["-n", "12", "ffmpeg", "-v", "error", "-nostdin", "-y"]); c }

/// how long it is and a picture of it (kept in ~/.cache/monolith/clips)
pub fn look(c: &Clip) -> (Option<Info>, Option<tiny_skia::Pixmap>) {
    let i = info(&c.path);
    let at = i.map_or(0.0, |i| i.secs * 0.5);
    let pic = picture(&cache().join(format!("{}.png", key(c))), |out| {
        let mut q = quiet();
        q.args(["-ss", &format!("{at:.2}"), "-i"]).arg(file_arg(&c.path)).args(["-frames:v", "1", "-vf", &format!("scale={0}:{1}:force_original_aspect_ratio=increase,crop={0}:{1}", THUMB.0, THUMB.1)]).arg(out);
        q
    });
    (i, pic)
}
/// the pictures along its timeline, side by side
pub fn strip(c: &Clip, i: &Info) -> Option<tiny_skia::Pixmap> {
    let w = STRIP_H * 16 / 9;
    picture(&cache().join(format!("{}-strip2.png", key(c))), |out| {
        let mut q = quiet();
        // (only its whole pictures are looked at, one a second: a long clip took as long as playing it)
        if i.secs > 14.0 { q.args(["-skip_frame", "nokey"]); }
        q.arg("-i").arg(file_arg(&c.path)).args(["-an", "-frames:v", "1", "-vf", &format!("fps={:.5},scale={w}:{STRIP_H}:force_original_aspect_ratio=increase,crop={w}:{STRIP_H},tile={STRIP}x1", STRIP as f64 / i.secs.max(0.2))]).arg(out);
        q
    })
}
/// pictures of clips that aren't there any more, gone
pub fn tidy(l: &[Clip]) {
    let keep: std::collections::HashSet<String> = l.iter().map(key).collect();
    for e in std::fs::read_dir(cache()).ok().into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.len() >= 16 && n.is_ascii() && n.ends_with(".png") && !keep.contains(&n[..16]) { let _ = std::fs::remove_file(e.path()); }
    }
}

// ── changing one ──

/// what's cut: only this stays, or this goes
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cut { Keep, Out }

/// what makes the video: the processor's (the sharpest for its size), else the graphics card's
#[derive(Clone, PartialEq, Debug)]
pub enum Enc { X264, Vaapi(String), Nvenc, OpenH264 }
pub fn encoder() -> Option<Enc> {
    static E: std::sync::OnceLock<Option<Enc>> = std::sync::OnceLock::new();
    E.get_or_init(|| {
        let o = Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        let has = |n: &str| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|w| w == n);
        if has("libx264") { return Some(Enc::X264); }
        // (listed isn't working: tried on one picture)
        let node = std::fs::read_dir("/dev/dri").ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).min();
        let mut l: Vec<Enc> = Vec::new();
        if let (true, Some(n)) = (has("h264_vaapi"), node) { l.push(Enc::Vaapi(n.to_string_lossy().into_owned())); }
        if has("h264_nvenc") { l.push(Enc::Nvenc); }
        if has("libopenh264") { l.push(Enc::OpenH264); }
        l.into_iter().find(|e| {
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-nostdin"]).args(e.before()).args(["-f", "lavfi", "-i", "color=black:s=640x360:d=0.1", "-vf", &format!("null{}", e.tail())]).args(e.args()).args(["-f", "null", "-"]);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        })
    }).clone()
}
impl Enc {
    fn before(&self) -> Vec<String> { match self { Enc::Vaapi(n) => vec!["-vaapi_device".into(), n.clone()], _ => vec![] } }
    /// at the end of the picture's filters
    fn tail(&self) -> &'static str { match self { Enc::Vaapi(_) => ",format=nv12,hwupload", _ => ",format=yuv420p" } }
    fn args(&self) -> Vec<String> {
        // (half the processor at most: a clip is often saved in the middle of a game)
        let half = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(2).to_string();
        let l: &[&str] = match self {
            Enc::X264 => &["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-threads", &half],
            Enc::Vaapi(_) => &["-c:v", "h264_vaapi", "-qp", "20"],
            Enc::Nvenc => &["-c:v", "h264_nvenc", "-cq", "20"],
            Enc::OpenH264 => &["-c:v", "libopenh264", "-b:v", "20M"],
        };
        l.iter().map(|s| s.to_string()).collect()
    }
    /// at `kbps` (0: by quality)
    fn args_for(&self, kbps: u32) -> Vec<String> {
        if kbps == 0 { return self.args(); }
        let half = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(2).to_string();
        let (b, m, u) = (format!("{kbps}k"), format!("{}k", kbps * 5 / 4), format!("{}k", kbps * 2));
        let l: &[&str] = match self {
            Enc::X264 => &["-c:v", "libx264", "-preset", "fast", "-threads", &half],
            Enc::Vaapi(_) => &["-c:v", "h264_vaapi", "-rc_mode", "VBR"],
            Enc::Nvenc => &["-c:v", "h264_nvenc"],
            Enc::OpenH264 => &["-c:v", "libopenh264"],
        };
        l.iter().map(|s| s.to_string()).chain(["-b:v".into(), b, "-maxrate".into(), m, "-bufsize".into(), u]).collect()
    }
}

/// ffmpeg's words for a cut of `i` seconds from `a` to `b`
pub fn cut_args(from: &Path, to: &Path, i: &Info, a: f64, b: f64, what: Cut, e: &Enc) -> Vec<std::ffi::OsString> {
    let mut l: Vec<std::ffi::OsString> = e.before().into_iter().map(Into::into).collect();
    let mut put = |x: &[&str]| l.extend(x.iter().map(|s| std::ffi::OsString::from(*s)));
    if what == Cut::Keep {
        put(&["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a), "-i"]);
        l.push(file_arg(from));
        l.extend(["-map", "0:v:0", "-map", "0:a?", "-vf", &format!("null{}", e.tail())].iter().map(|s| std::ffi::OsString::from(*s)));
    } else {
        put(&["-i"]);
        l.push(file_arg(from));
        // (what's before it, then what's after; one of them may be nothing)
        let parts: Vec<(f64, f64)> = [(0.0, a), (b, i.secs)].into_iter().filter(|p| p.1 - p.0 > 0.05).collect();
        let mut f = String::new();
        for (n, p) in parts.iter().enumerate() {
            f += &format!("[0:v:0]trim={:.3}:{:.3},setpts=PTS-STARTPTS[v{n}];", p.0, p.1);
            for t in 0..i.tracks { f += &format!("[0:a:{t}]atrim={:.3}:{:.3},asetpts=PTS-STARTPTS[a{n}t{t}];", p.0, p.1); }
        }
        for n in 0..parts.len() { f += &format!("[v{n}]"); for t in 0..i.tracks { f += &format!("[a{n}t{t}]"); } }
        f += &format!("concat=n={}:v=1:a={}[v]", parts.len(), i.tracks);
        for t in 0..i.tracks { f += &format!("[a{t}]"); }
        f += &format!(";[v]null{}[out]", e.tail());
        l.extend(["-filter_complex", &f, "-map", "[out]"].iter().map(|s| std::ffi::OsString::from(*s)));
        for t in 0..i.tracks { l.extend(["-map".into(), format!("[a{t}]")].iter().map(std::ffi::OsString::from)); }
    }
    l.extend(e.args().into_iter().map(Into::into));
    l.extend(["-c:a", "aac", "-b:a", "192k", "-map_metadata", "-1", "-movflags", "+faststart", "-progress", "pipe:1", "-f", "mp4"].iter().map(|s| std::ffi::OsString::from(*s)));
    l.push(file_arg(to));
    l
}

/// ffmpeg run to its end, `done` told how far it is (0..1); what it writes on goes to `feed`
fn run(l: &[std::ffi::OsString], secs: f64, feed: Option<Box<dyn FnOnce(std::process::ChildStdin) + Send>>, done: &mut dyn FnMut(f32)) -> Result<(), String> {
    use std::io::{BufRead, Read};
    let mut c = Command::new("nice");
    c.args(["-n", "15", "ffmpeg", "-v", "error", "-y"]);
    if feed.is_none() { c.arg("-nostdin"); }
    let mut c = c.args(l).stdin(if feed.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| crate::i18n::tr("ffmpeg isn't installed").to_string())?;
    let writer = match (feed, c.stdin.take()) { (Some(f), Some(i)) => Some(std::thread::spawn(move || f(i))), _ => None };
    let mut err = c.stderr.take();
    let said = std::thread::spawn(move || { let mut t = String::new(); if let Some(e) = &mut err { let _ = e.take(20_000).read_to_string(&mut t); let _ = std::io::copy(e, &mut std::io::sink()); } t });
    if let Some(o) = c.stdout.take() {
        for line in std::io::BufReader::new(o).lines().map_while(Result::ok) {
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|t| t.parse::<f64>().ok()) { done((us / 1e6 / secs.max(0.1)).clamp(0.0, 1.0) as f32); }
        }
    }
    let st = c.wait().map_err(|e| e.to_string())?;
    if let Some(w) = writer { let _ = w.join(); }
    let said = said.join().unwrap_or_default();
    if st.success() { Ok(()) } else { Err(said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg stopped").chars().take(160).collect()) }
}

/// a part of it as a clip of its own beside it; the one it came from stays as it is
pub fn cut(c: &Clip, i: &Info, a: f64, b: f64, what: Cut, done: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let e = encoder().ok_or_else(|| crate::i18n::tr("This computer's ffmpeg can't make H.264 videos").to_string())?;
    let (a, b) = (a.max(0.0), b.min(i.secs));
    let long = if what == Cut::Keep { b - a } else { i.secs - (b - a) };
    if long < 0.2 { return Err(crate::i18n::tr("Nothing would be left").to_string()); }
    let dir = c.path.parent().ok_or("no folder")?;
    let part = dir.join(format!(".{}.part", key(c)));
    let r = run(&cut_args(&c.path, &part, i, a, b, what, &e), long, None, done);
    if let Err(m) = r { let _ = std::fs::remove_file(&part); return Err(m); }
    let base = clean_name(&format!("{} {}", c.name.trim_end_matches(" (cut)"), "(cut)"));
    let to = free_path(dir, &base, "mp4");
    std::fs::rename(&part, &to).map_err(|e| e.to_string())?;
    // (the moments marked in it are where they are now)
    let marks: Vec<f64> = c.note.marks.iter().filter_map(|m| match what { Cut::Keep => (*m >= a && *m <= b).then_some(m - a), Cut::Out => if *m < a { Some(*m) } else if *m > b { Some(m - (b - a)) } else { None } }).collect();
    note(&to, |n| { n.game = c.note.game.clone(); n.marks = marks; n.own = true; });
    Ok(to)
}

/// the overlays put on it: pictures `w`×`h` made by `draw` for each moment (seconds from the start),
/// each part of them (its box in the picture) laid where it belongs on the video
pub struct Lay { pub from: [u32; 4], pub to: (i32, i32) }
pub fn lay_over(file: &Path, i: &Info, size: (u32, u32), lays: &[Lay], fps: u32, draw: Box<dyn FnMut(f64, &mut [u8]) + Send>) -> Result<(), String> {
    let e = encoder().ok_or("no encoder")?;
    let part = file.with_file_name(format!(".{}.part", file.file_stem().unwrap_or_default().to_string_lossy()));
    let mut l: Vec<std::ffi::OsString> = e.before().into_iter().map(Into::into).collect();
    l.push("-i".into());
    l.push(file_arg(file));
    l.extend(["-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{}x{}", size.0, size.1), "-r", &fps.to_string(), "-i", "pipe:0", "-filter_complex"].iter().map(|s| std::ffi::OsString::from(*s)));
    let mut f = format!("[1:v]split={}", lays.len());
    for n in 0..lays.len() { f += &format!("[s{n}]"); }
    for (n, y) in lays.iter().enumerate() { f += &format!(";[s{n}]crop={}:{}:{}:{}[c{n}]", y.from[2], y.from[3], y.from[0], y.from[1]); }
    // (the pictures' colours are already times how solid they are)
    for (n, y) in lays.iter().enumerate() { f += &format!(";{}[c{n}]overlay={}:{}:alpha=premultiplied:eof_action=repeat[o{n}]", if n == 0 { "[0:v:0]".into() } else { format!("[o{}]", n - 1) }, y.to.0, y.to.1); }
    f += &format!(";[o{}]null{}[out]", lays.len() - 1, e.tail());
    l.push(f.into());
    l.extend(["-map", "[out]", "-map", "0:a?"].iter().map(|s| std::ffi::OsString::from(*s)));
    l.extend(e.args().into_iter().map(Into::into));
    l.extend(["-c:a", "copy", "-map_metadata", "-1", "-movflags", "+faststart", "-progress", "pipe:1", "-t", &format!("{:.3}", i.secs), "-f", "mp4"].iter().map(|s| std::ffi::OsString::from(*s)));
    l.push(file_arg(&part));
    let frames = (i.secs * fps as f64).ceil() as u32 + 1;
    let mut draw = draw;
    let feed = move |mut to: std::process::ChildStdin| {
        use std::io::Write;
        let mut b = vec![0u8; (size.0 * size.1 * 4) as usize];
        for n in 0..frames { b.fill(0); draw(n as f64 / fps as f64, &mut b); if to.write_all(&b).is_err() { return; } }
    };
    if let Err(m) = run(&l, i.secs, Some(Box::new(feed)), &mut |_| {}) { let _ = std::fs::remove_file(&part); return Err(m); }
    std::fs::rename(&part, file).map_err(|e| e.to_string())
}

// ── a version of it, made to be shared ──

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Shape { #[default] Same, Tall, TallWhole, Square }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fit { #[default] Full, Mb(u32), Gif }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Heard { #[default] All, NoMic, Off }
/// how: its shape, how big its file may be, how fast it plays, what's heard, words on it
#[derive(Clone, PartialEq, Debug)]
pub struct Make { pub shape: Shape, pub fit: Fit, pub speed: f64, pub heard: Heard, pub text: String, pub top: bool }
impl Default for Make { fn default() -> Make { Make { shape: Shape::Same, fit: Fit::Full, speed: 1.0, heard: Heard::All, text: String::new(), top: false } } }
impl Make {
    /// the video's size before it's made smaller for its file: (wide, tall), even numbers
    pub fn frame(&self, i: &Info) -> (u32, u32) {
        let (w, h) = (i.w.max(2), i.h.max(2));
        let (w, h) = match self.shape { Shape::Same => (w, h), Shape::Tall | Shape::TallWhole => { let t = h.max(w * 9 / 16); (t * 9 / 16, t) }, Shape::Square => { let n = w.min(h); (n, n) } };
        (w.max(2) & !1, h.max(2) & !1)
    }
    /// where the picture's kept part is, of the whole (0..1): what the window shows round it
    pub fn kept(&self, i: &Info) -> [f64; 4] {
        if matches!(self.shape, Shape::Same | Shape::TallWhole) { return [0.0, 0.0, 1.0, 1.0]; }
        let (f, (w, h)) = (self.frame(i), (i.w.max(1) as f64, i.h.max(1) as f64));
        let k = (f.0 as f64 / w).max(f.1 as f64 / h);
        let (cw, ch) = ((f.0 as f64 / k / w).min(1.0), (f.1 as f64 / k / h).min(1.0));
        [(1.0 - cw) / 2.0, (1.0 - ch) / 2.0, cw, ch]
    }
    /// its size in the end, frames a second and kilobits a second (0: by quality), for `secs` of it
    pub fn plan(&self, i: &Info, secs: f64) -> ((u32, u32), f64, u32) {
        let (w, h) = self.frame(i);
        let fps = i.fps.min(60.0);
        let small = |most: f64, fps: f64, kbps: u32| { let k = (most / w.min(h) as f64).min(1.0); ((((w as f64 * k) as u32).max(2) & !1, ((h as f64 * k) as u32).max(2) & !1), fps, kbps) };
        match self.fit {
            Fit::Full => ((w, h), fps, 0),
            Fit::Gif => small(if secs > 12.0 { 270.0 } else { 360.0 }, if secs > 12.0 { 10.0 } else { 15.0 }, 0),
            Fit::Mb(mb) => {
                let sound = if self.heard == Heard::Off || !i.sound { 0.0 } else { 112.0 };
                let kbps = (mb as f64 * 8000.0 * 0.93 / secs.max(0.5) - sound).clamp(60.0, 60_000.0);
                // (as big as it stays clean at that many bits: 0.045 a pixel, less and it's all blocks)
                for (side, f) in [(1440.0, fps), (1080.0, fps), (720.0, fps), (720.0, fps.min(30.0)), (480.0, fps.min(30.0)), (360.0, fps.min(30.0))] {
                    let p = small(side, f, kbps as u32);
                    if kbps * 1000.0 / (p.0.0 as f64 * p.0.1 as f64 * f) >= 0.045 { return p; }
                }
                small(270.0, fps.min(24.0), kbps as u32)
            }
        }
    }
}
/// its picture's and its sound's filters: `[0:v:0]` to `[out]`, a track to `[a]`; `words`: a picture
/// of the text laid on it as the second input
pub fn make_filter(m: &Make, i: &Info, secs: f64, words: bool, tail: &str) -> (String, bool) {
    let ((w, h), fps, _) = m.plan(i, secs);
    let mut f = format!("[0:v:0]setpts=(PTS-STARTPTS)/{:.3},fps={fps:.3}", m.speed);
    f += &match m.shape {
        Shape::Same => format!(",scale={w}:{h}:flags=bicubic[p]"),
        Shape::Tall | Shape::Square => format!(",scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}[p]"),
        // (all of it across, itself blurred above and below. Blurred small: it's blurred anyway)
        Shape::TallWhole => { let (sw, sh) = ((w / 8).max(2) & !1, (h / 8).max(2) & !1); format!(",split[x][y];[x]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},gblur=sigma=4,eq=brightness=-0.08,scale={w}:{h}:flags=bilinear[bg];[y]scale={w}:-2:flags=bicubic[fg];[bg][fg]overlay=0:(H-h)/2[p]") }
    };
    if words { f += ";[p][1:v]overlay=0:0:format=auto[q]"; } else { f += ";[p]null[q]"; }
    if m.fit == Fit::Gif { f += ";[q]split[g1][g2];[g1]palettegen=stats_mode=diff[pal];[g2][pal]paletteuse=dither=bayer:bayer_scale=4[out]"; return (f, false); }
    f += &format!(";[q]setsar=1{tail}[out]");
    if m.heard == Heard::Off || !i.sound { return (f, false); }
    let track = if m.heard == Heard::NoMic && i.tracks > 1 { if i.tracks > 2 { 1 } else { 0 } } else { 0 };
    let mut sp = Vec::new();
    let mut s = m.speed;
    while s < 0.5 { sp.push("atempo=0.5".to_string()); s /= 0.5; }
    while s > 2.0 { sp.push("atempo=2".to_string()); s /= 2.0; }
    sp.push(format!("atempo={s:.3}"));
    f += &format!(";[0:a:{track}]asetpts=PTS-STARTPTS,{}[a]", sp.join(","));
    (f, true)
}
/// it made, as a clip of its own: `a` to `b` of it. `words` paints the text for that size (a PNG)
pub fn make(c: &Clip, i: &Info, a: f64, b: f64, m: &Make, words: Option<Box<dyn Fn(u32, u32) -> Option<Vec<u8>>>>, done: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let secs = (b - a).max(0.05) / m.speed;
    let gif = m.fit == Fit::Gif;
    let e = if gif { Enc::X264 } else { encoder().ok_or_else(|| crate::i18n::tr("This computer's ffmpeg can't make H.264 videos").to_string())? };
    let dir = c.path.parent().ok_or("no folder")?;
    let part = dir.join(format!(".{}.part", key(c)));
    let png = crate::secure::runtime_dir().join(format!("monolith-clip-words-{}.png", std::process::id()));
    let (size, _, kbps) = m.plan(i, secs);
    // (text that can't be put on it stops it: the video came out without, as if none was asked for (#1256))
    let words = match words.filter(|_| !m.text.trim().is_empty()) {
        None => false,
        Some(w) => {
            let put = w(size.0, size.1).ok_or_else(|| crate::i18n::tr("The text couldn't be drawn").to_string()).and_then(|d| std::fs::write(&png, d).map_err(|e| e.to_string()));
            if let Err(e) = put { let _ = std::fs::remove_file(&png); return Err(format!("{}: {e}", crate::i18n::tr("The text couldn't be put on the video"))); }
            true
        }
    };
    let (f, sound) = make_filter(m, i, secs, words, e.tail());
    let mut rate = kbps;
    let mut r = Err(String::new());
    for _ in 0..3 {
        let mut l: Vec<std::ffi::OsString> = e.before().into_iter().map(Into::into).collect();
        let put = |l: &mut Vec<std::ffi::OsString>, x: &[&str]| l.extend(x.iter().map(|s| std::ffi::OsString::from(*s)));
        put(&mut l, &["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a), "-i"]);
        l.push(file_arg(&c.path));
        if words { put(&mut l, &["-i"]); l.push(file_arg(&png)); }
        put(&mut l, &["-filter_complex", &f, "-map", "[out]"]);
        if sound { put(&mut l, &["-map", "[a]", "-c:a", "aac", "-b:a", if kbps > 0 { "96k" } else { "192k" }, "-ac", "2"]); }
        if gif { put(&mut l, &["-loop", "0", "-progress", "pipe:1", "-f", "gif"]); } else {
            l.extend(e.args_for(rate).into_iter().map(Into::into));
            put(&mut l, &["-map_metadata", "-1", "-movflags", "+faststart", "-progress", "pipe:1", "-f", "mp4"]);
        }
        l.push(file_arg(&part));
        r = run(&l, secs, None, done);
        // (over what was asked for: again, with that much less. A limit is a limit)
        let got = std::fs::metadata(&part).map_or(0, |m| m.len());
        match m.fit { Fit::Mb(mb) if r.is_ok() && got > mb as u64 * 1_000_000 => { rate = (rate as f64 * mb as f64 * 1e6 / got as f64 * 0.95) as u32; r = Err(crate::i18n::tr("It couldn't be made that small: take a shorter part").to_string()); } _ => break }
    }
    let _ = std::fs::remove_file(&png);
    if let Err(m) = r { let _ = std::fs::remove_file(&part); return Err(m); }
    let kind = match (m.fit, m.shape) { (Fit::Gif, _) => "GIF".to_string(), (Fit::Mb(n), Shape::Same) => format!("{n} MB"), (_, Shape::Tall | Shape::TallWhole) => "tall".into(), (_, Shape::Square) => "square".into(), _ => "edit".into() };
    let to = free_path(dir, &clean_name(&format!("{} ({kind})", c.name)), if gif { "gif" } else { "mp4" });
    std::fs::rename(&part, &to).map_err(|e| e.to_string())?;
    let g = c.note.game.clone();
    note(&to, |n| { n.game = g; n.own = true; });
    Ok(to)
}

/// several put one after the other, the oldest first, all at the first one's size
pub fn join(l: &[Clip], done: &mut dyn FnMut(f32)) -> Result<PathBuf, String> {
    let e = encoder().ok_or_else(|| crate::i18n::tr("This computer's ffmpeg can't make H.264 videos").to_string())?;
    // (one that can't be read is named: they were joined without it, as if that was all of them (#1255))
    let read: Vec<(&Clip, Option<Info>)> = l.iter().map(|c| (c, info(&c.path))).collect();
    let bad: Vec<&str> = read.iter().filter(|c| c.1.is_none()).map(|c| c.0.name.as_str()).collect();
    if !bad.is_empty() { return Err(crate::i18n::trf("Couldn't be read: {}. Leave it out and join the others.", &[&bad.join(", ")])); }
    let all: Vec<(&Clip, Info)> = read.into_iter().filter_map(|(c, i)| Some((c, i?))).collect();
    if all.len() < 2 { return Err(crate::i18n::tr("Pick two clips or more").to_string()); }
    let (first, i0) = all.first().ok_or_else(|| crate::i18n::tr("It couldn't be read").to_string())?;
    let (w, h, fps) = (i0.w & !1, i0.h & !1, i0.fps.min(60.0));
    let mut a: Vec<std::ffi::OsString> = e.before().into_iter().map(Into::into).collect();
    let mut f = String::new();
    for (n, (c, i)) in all.iter().enumerate() {
        a.push("-i".into());
        a.push(file_arg(&c.path));
        f += &format!("[{n}:v:0]setpts=PTS-STARTPTS,fps={fps:.3},scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p[v{n}];");
        // (one without sound is silent for as long as it lasts)
        f += &if i.sound { format!("[{n}:a:0]asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,apad,atrim=0:{:.3}[a{n}];", i.secs) } else { format!("anullsrc=r=48000:cl=stereo,atrim=0:{:.3}[a{n}];", i.secs) };
    }
    for n in 0..all.len() { f += &format!("[v{n}][a{n}]"); }
    f += &format!("concat=n={}:v=1:a=1[v][a];[v]null{}[out]", all.len(), e.tail());
    a.extend(["-filter_complex", &f, "-map", "[out]", "-map", "[a]", "-c:a", "aac", "-b:a", "192k"].iter().map(|s| std::ffi::OsString::from(*s)));
    a.extend(e.args().into_iter().map(Into::into));
    let dir = first.path.parent().ok_or("no folder")?;
    let part = dir.join(format!(".{}.part", key(first)));
    a.extend(["-map_metadata", "-1", "-movflags", "+faststart", "-progress", "pipe:1", "-f", "mp4"].iter().map(|s| std::ffi::OsString::from(*s)));
    a.push(file_arg(&part));
    if let Err(m) = run(&a, all.iter().map(|c| c.1.secs).sum(), None, done) { let _ = std::fs::remove_file(&part); return Err(m); }
    let game = first.note.game.clone();
    let to = free_path(dir, &now_name(&if game.is_empty() { crate::i18n::tr("Joined").to_string() } else { format!("{game} {}", crate::i18n::tr("joined")) }), "mp4");
    std::fs::rename(&part, &to).map_err(|e| e.to_string())?;
    note(&to, |n| { n.game = game; n.own = true; });
    Ok(to)
}

/// the picture at `t`, as it is in the video, into the screenshots' folder
pub fn picture_at(c: &Clip, t: f64) -> Result<PathBuf, String> {
    let dir = PathBuf::from(crate::capture::folder());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = free_path(&dir, &clean_name(&format!("{} {}", c.name, clock(t, true).replace(':', "."))), "png");
    let ok = quiet().args(["-ss", &format!("{:.3}", t.max(0.0)), "-i"]).arg(file_arg(&c.path)).args(["-frames:v", "1"]).arg(file_arg(&to)).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
    if ok && to.exists() { Ok(to) } else { Err(crate::i18n::tr("The picture couldn't be saved").to_string()) }
}

/// apps left out and a microphone come as two tracks: put together as the first one, which is what
/// players and websites play (the pictures untouched)
pub fn mix_first(p: &Path) -> bool {
    let part = p.with_extension("mix.mp4");
    let ok = quiet().arg("-i").arg(file_arg(p)).args(["-filter_complex", "[0:a:0][0:a:1]amix=inputs=2:duration=longest:normalize=0,alimiter=limit=0.97[m]", "-map", "0:v:0", "-map", "[m]", "-map", "0:a", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]).arg(file_arg(&part)).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
    if ok { std::fs::rename(&part, p).is_ok() } else { let _ = std::fs::remove_file(&part); false }
}

// ── a link ──

/// Litterbox: anyone with the link can watch it, and it's gone by itself after these hours
pub const HOST: &str = "litterbox.catbox.moe";
const UPLOAD: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
/// the most it takes
pub const BIGGEST: u64 = 1_000_000_000;
pub const LASTS: [(&str, &str); 4] = [("1h", "1 hour"), ("12h", "12 hours"), ("24h", "1 day"), ("72h", "3 days")];
/// the same in seconds
pub fn lasts_secs(l: &str) -> u64 { l.trim_end_matches('h').parse::<u64>().unwrap_or(1) * 3600 }

/// what it answered: its own address, or not
pub fn link_from(t: &str) -> Option<String> {
    let t = t.trim();
    let rest = t.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    (host == "catbox.moe" || host.ends_with(".catbox.moe")).then_some(())?;
    (!path.is_empty() && t.len() < 200 && path.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))).then(|| t.to_string())
}
/// the kind it goes under: its own (a GIF called .mp4 plays nowhere)
fn share_ext(p: &Path) -> &'static str {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["webm", "gif", "mkv", "mov"].into_iter().find(|k| *k == e).unwrap_or("mp4")
}
/// sent there, only ever when the button was pressed. The file goes under a name that says nothing
/// (not the clip's own: it can have the game or a window's title in it)
pub fn share(c: &Clip, lasts: &str, done: &mut dyn FnMut(f32)) -> Result<String, String> {
    use std::io::Read;
    if crate::net::off() { return Err(crate::i18n::tr("Internet lookups are off (Settings → General)").to_string()); }
    if c.bytes > BIGGEST { return Err(crate::i18n::tr("It's over 1 GB: cut it shorter first").to_string()); }
    let lasts = LASTS.iter().find(|l| l.0 == lasts).map_or("72h", |l| l.0);
    let dir = crate::secure::runtime_dir().join(format!("monolith-share-{}", std::process::id()));
    crate::secure::private_dir(&dir);
    let ext = share_ext(&c.path);
    let plain = dir.join(format!("clip.{ext}"));
    let _ = std::fs::remove_file(&plain);
    std::os::unix::fs::symlink(&c.path, &plain).map_err(|e| e.to_string())?;
    let mut form = std::ffi::OsString::from("fileToUpload=@");
    form.push(&plain);
    let r = (|| {
        let mut k = crate::net::curl().args(["-#", "-S", "--fail", "--proto", "=https", "--max-time", "3600", "--connect-timeout", "20", "--max-filesize", "10000", "--form-string", "reqtype=fileupload", "--form-string", &format!("time={lasts}"), "-F"]).arg(&form).arg(UPLOAD)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| crate::i18n::tr("curl isn't installed").to_string())?;
        let mut last = String::new();
        if let Some(mut e) = k.stderr.take() {
            let (mut b, mut word) = ([0u8; 512], String::new());
            while let Ok(n) = e.read(&mut b) {
                if n == 0 { break; }
                for ch in String::from_utf8_lossy(&b[..n]).chars() {
                    if ch != '\r' && ch != '\n' { if word.len() < 400 { word.push(ch); } continue; }
                    match word.trim().trim_start_matches(['#', '=', 'O', '-', ' ']).strip_suffix('%').and_then(|t| t.trim().parse::<f32>().ok()) { Some(p) => done((p / 100.0).clamp(0.0, 1.0)), None => if word.contains("curl:") { last = word.clone(); } }
                    word.clear();
                }
            }
            if word.contains("curl:") { last = word; }
        }
        let mut said = String::new();
        if let Some(o) = k.stdout.take() { let _ = o.take(4000).read_to_string(&mut said); }
        let ok = k.wait().is_ok_and(|s| s.success());
        match link_from(&said) { Some(l) if ok => Ok(l), _ => Err(if last.is_empty() { crate::i18n::tr("It didn't take the clip. Try again in a while").to_string() } else { last.replacen("curl: ", "", 1).chars().take(160).collect() }) }
    })();
    let _ = std::fs::remove_file(&plain);
    let _ = std::fs::remove_dir(&dir);
    r
}

pub fn copy_text(t: &str) -> bool { copy("text/plain;charset=utf-8", t) }
/// the file itself on the clipboard: pasted into Discord, a file manager
pub fn copy_file(p: &Path) -> bool { copy("text/uri-list", &format!("{}\r\n", uri(p))) }
fn copy(kind: &str, t: &str) -> bool {
    use std::io::Write;
    let Ok(mut c) = Command::new("wl-copy").args(["-t", kind]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let put = c.stdin.take().is_some_and(|mut i| i.write_all(t.as_bytes()).is_ok());
    c.wait().is_ok_and(|s| s.success()) && put
}
pub fn uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut o = String::from("file://");
    for b in p.as_os_str().as_bytes() { if b.is_ascii_alphanumeric() || b"/._-~".contains(b) { o.push(*b as char); } else { o += &format!("%{b:02X}"); } }
    o
}
/// to the wastebasket (never gone for good from here)
pub fn trash(p: &Path) -> bool { Command::new("gio").arg("trash").arg("--").arg(p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }

/// "0:07", "12:40"; with tenths while a cut is set
pub fn clock(s: f64, tenths: bool) -> String {
    let s = s.max(0.0);
    let t = if tenths { (s * 10.0).round() / 10.0 } else { s.floor() };
    let (m, r) = ((t / 60.0).floor(), t % 60.0);
    if tenths { format!("{m:.0}:{r:04.1}") } else { format!("{m:.0}:{:02.0}", r.floor()) }
}

// ── what the overlays showed, second by second ──

/// what was pressed and the numbers there were, for the ones put on a clip afterwards
#[derive(Clone, Default)]
pub struct Diary { pub keys: std::collections::VecDeque<(Instant, u32, bool)>, pub nums: std::collections::VecDeque<(Instant, crate::gamehud::Now)> }
impl Diary {
    /// older than the clip can reach: gone. (Some seconds more, so a key held at its start is known)
    pub fn forget(&mut self, secs: u32, now: Instant) {
        let old = Duration::from_secs(secs as u64 + 20);
        while self.keys.front().is_some_and(|k| now.duration_since(k.0) > old) { self.keys.pop_front(); }
        while self.nums.front().is_some_and(|k| now.duration_since(k.0) > old) { self.nums.pop_front(); }
    }
    pub fn nums_at(&self, t: Instant) -> Option<&crate::gamehud::Now> { self.nums.iter().rev().find(|n| n.0 <= t).or(self.nums.front()).map(|n| &n.1) }
}

#[cfg(test)]
mod test {
    use super::*;
    fn opts(j: Value) -> Opts { Opts::of(&serde_json::json!({ "clips": j })) }
    fn s(l: &[std::ffi::OsString]) -> String { l.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ") }

    #[test]
    fn off_until_asked_and_started_as_set() {
        let o = opts(Value::Null);
        assert!(!o.on && o.secs == 60 && o.sound && !o.mic && !o.hud);
        let all = Knows { ipc: true, meta: true, cpu: true, store: true, session: false };
        let a = args(&o, "DP-1", (2560, 1440), Path::new("/v"), all).join(" ");
        assert!(a.starts_with("-w DP-1 -c mp4 -r 60 -f 60 -k h264 -bm cbr -q 22118 "), "{a}");
        assert!(a.contains("-a default_output ") && !a.contains("default_input") && !a.contains(" -s ") && a.contains("-exclude-metadata yes") && a.ends_with("-o /v"), "{a}");
        let o = opts(serde_json::json!({ "seconds": 30, "mic": true, "size": "1080", "store": "disk", "fps": 120 }));
        let a = args(&o, "DP-1", (2560, 1440), Path::new("/v"), all).join(" ");
        assert!(a.contains("-a default_output|default_input -a default_output -a default_input") && a.contains("-s 1920x1080") && a.contains("-replay-storage disk") && a.contains("-r 30 -f 120"), "{a}");
        // (an old one is never given a word it doesn't know, and nothing is made bigger)
        let a = args(&o, "DP-2", (1280, 720), Path::new("/v"), Knows::default()).join(" ");
        assert!(!a.contains("-ipc") && !a.contains("metadata") && !a.contains("fallback") && !a.contains("storage") && !a.contains(" -s "), "{a}");
        assert!(knows_from("usage: x [-ipc socket_path] [-replay-storage ram|disk]") == Knows { ipc: true, store: true, ..Default::default() });
    }
    #[test]
    fn what_is_held_is_known() {
        let o = opts(Value::Null);
        assert!((150..190).contains(&o.holds((2560, 1440))), "{}", o.holds((2560, 1440)));
        assert!(opts(serde_json::json!({ "size": "720" })).holds((2560, 1440)) < 60);
        assert!(opts(serde_json::json!({ "seconds": 99999 })).secs == 1800);
    }
    #[test]
    fn names_stay_in_the_folder() {
        assert!(!clean_name("../../etc/passwd").contains('/') && !clean_name("..hidden").starts_with('.'));
        assert_eq!(clean_name("  osu!\n  a  "), "osu! a");
        assert_eq!(clean_name("///"), "");
        assert_eq!((clean_name(". .final"), clean_name(" . .. "), clean_name("a.b")), ("final".into(), "".into(), "a.b".into()));
    }
    #[test]
    fn only_the_hosts_own_links() {
        assert_eq!(link_from("https://litter.catbox.moe/abc123.mp4\n").as_deref(), Some("https://litter.catbox.moe/abc123.mp4"));
        for bad in ["", "No file", "http://litter.catbox.moe/a.mp4", "https://evil.example/a.mp4", "https://catbox.moe.evil.example/a", "https://litter.catbox.moe/a b", "https://litter.catbox.moe/"] { assert!(link_from(bad).is_none(), "{bad}"); }
    }
    #[test]
    fn times_read_well() {
        assert_eq!((clock(7.4, false), clock(760.0, false), clock(59.96, true), clock(7.25, true)), ("0:07".into(), "12:40".into(), "1:00.0".into(), "0:07.3".to_string()));
        assert_eq!(uri(Path::new("/a b/ü.mp4")), "file:///a%20b/%C3%BC.mp4");
    }
    #[test]
    fn a_cut_says_what_stays() {
        let i = Info { secs: 30.0, w: 1920, h: 1080, sound: true, fps: 60.0, tracks: 1 };
        let k = s(&cut_args(Path::new("/-x.mp4"), Path::new("/o"), &i, 2.0, 5.5, Cut::Keep, &Enc::X264));
        assert!(k.contains("-ss 2.000 -t 3.500 -i file:/-x.mp4") && k.ends_with("file:/o"), "{k}");
        let o = s(&cut_args(Path::new("/x"), Path::new("/o"), &i, 2.0, 5.5, Cut::Out, &Enc::X264));
        assert!(o.contains("trim=0.000:2.000") && o.contains("trim=5.500:30.000") && o.contains("concat=n=2:v=1:a=1"), "{o}");
        // (from the start: one part left, and no sound to ask for)
        let o = s(&cut_args(Path::new("/x"), Path::new("/o"), &Info { sound: false, tracks: 0, ..i }, 0.0, 5.5, Cut::Out, &Enc::X264));
        assert!(o.contains("concat=n=1:v=1:a=0") && !o.contains("atrim"), "{o}");
    }
    #[test]
    fn apps_can_stay_out_of_it() {
        let all = Knows { ipc: true, session: true, ..Default::default() };
        let a = args(&opts(serde_json::json!({ "mute": " Discord, ,spotify|x" })), "DP-1", (1920, 1080), Path::new("/v"), all).join(" ");
        assert!(a.contains("-a app-inverse:Discord|app-inverse:spotifyx -ac") && a.ends_with("-o /v -ro /v"), "{a}");
        let a = args(&opts(serde_json::json!({ "mute": "discord", "mic": true })), "DP-1", (1920, 1080), Path::new("/v"), all).join(" ");
        assert!(a.contains("-a app-inverse:discord -a default_input -ac"), "{a}");
    }
    fn clip(name: &str, game: &str, at: u64, bytes: u64) -> Clip { Clip { path: format!("/c/{name}.mp4").into(), name: name.into(), at, bytes, info: Some(Info { secs: bytes as f64, ..Default::default() }), note: Note { game: game.into(), own: true, ..Default::default() } } }
    #[test]
    fn found_ordered_and_kept_small() {
        let mut l = vec![clip("d", "osu!", 40, 1), clip("c", "VRChat", 30, 9), clip("b win", "osu!", 20, 5), clip("a", "", 10, 3)];
        l[2].note.fav = true;
        assert_eq!(pick(&l, &Show::All, "", 0), [0, 1, 2, 3]);
        assert_eq!(pick(&l, &Show::Game("osu!".into()), "", 1), [2, 0]);
        assert_eq!(pick(&l, &Show::Fav, "", 0), [2]);
        assert_eq!(pick(&l, &Show::All, "OSU win", 0), [2]);
        assert_eq!(pick(&l, &Show::All, "", 3), [1, 2, 3, 0]);
        assert_eq!(games(&l), [("osu!".to_string(), 2), ("VRChat".to_string(), 1)]);
        // (18 in all: the oldest go, never the favourite, never the newest)
        assert_eq!(too_much(&l, 100), Vec::<PathBuf>::new());
        assert_eq!(too_much(&l, 10), [PathBuf::from("/c/a.mp4"), PathBuf::from("/c/c.mp4")]);
        assert_eq!(too_much(&l, 0).len(), 2);
        // (a video that only happens to be in the folder isn't counted and never goes)
        l[3].note.own = false;
        assert_eq!(too_much(&l, 0), [PathBuf::from("/c/c.mp4")]);
    }
    #[test]
    fn what_is_noted_stays_with_the_file() {
        let d = std::env::temp_dir().join(format!("monolith-clipnotes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.mp4"), d.join("b.mp4"));
        std::fs::write(&a, "x").unwrap();
        note(&a, |n| { n.game = "osu!".into(); n.fav = true; n.marks = vec![1.234]; n.link = Some(("https://litter.catbox.moe/a.mp4".into(), now() + 60)); });
        assert_eq!(list(&d)[0].note, Note { game: "osu!".into(), fav: true, own: false, marks: vec![1.23], link: Some(("https://litter.catbox.moe/a.mp4".into(), list(&d)[0].note.link.clone().unwrap().1)) });
        note_moved(&a, &b);
        std::fs::rename(&a, &b).unwrap();
        // (a link that's run out, or isn't one, is no link)
        note(&b, |n| n.link = Some(("https://litter.catbox.moe/a.mp4".into(), now() - 1)));
        let l = list(&d);
        assert!(l.len() == 1 && l[0].note.fav && l[0].note.link.is_none());
        // (one Clips made is known by more than its name: another put there isn't its own (#1254))
        assert!(note(&b, |n| n.own = true) && list(&d)[0].note.own && !may_go(&b));
        note(&b, |n| n.fav = false);
        let c = d.join("c.mp4");
        std::fs::rename(&b, &c).unwrap();
        note_moved(&b, &c);
        assert!(may_go(&c) && note(&c, |n| n.game = "x".into()) && may_go(&c));
        std::fs::write(&c, "another video").unwrap();
        assert!(!may_go(&c) && !list(&d)[0].note.own && note(&c, |n| n.marks = vec![1.0]) && !may_go(&c));
        // (a damaged file is kept beside the new one (#1258))
        std::fs::write(d.join(".clips.json"), "broken").unwrap();
        assert_eq!(list(&d)[0].note, Note::default());
        assert!(note(&c, |n| n.fav = true) && list(&d)[0].note.fav);
        assert_eq!(std::fs::read_to_string(d.join(".clips.damaged-1.json")).unwrap(), "broken");
        // (one that can't be read at all is left alone)
        std::fs::remove_file(d.join(".clips.json")).unwrap();
        std::fs::create_dir(d.join(".clips.json")).unwrap();
        assert!(!note(&c, |n| n.fav = true) && d.join(".clips.json").is_dir());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn versions_are_planned() {
        let i = Info { secs: 30.0, w: 2560, h: 1440, sound: true, fps: 60.0, tracks: 3 };
        let m = |shape, fit| Make { shape, fit, ..Default::default() };
        assert_eq!(m(Shape::Same, Fit::Full).plan(&i, 30.0), ((2560, 1440), 60.0, 0));
        assert_eq!(m(Shape::Tall, Fit::Full).plan(&i, 30.0).0, (810, 1440));
        assert_eq!(m(Shape::Square, Fit::Full).plan(&i, 30.0).0, (1440, 1440));
        let k = m(Shape::Tall, Fit::Full).kept(&i);
        assert!((k[2] - 810.0 / 2560.0).abs() < 0.01 && k[3] > 0.99 && (k[0] * 2.0 + k[2] - 1.0).abs() < 1e-9, "{k:?}");
        let (s, f, b) = m(Shape::Same, Fit::Mb(10)).plan(&i, 30.0);
        assert!(s == (1280, 720) && f <= 60.0 && (2000..2500).contains(&b), "{s:?} {f} {b}");
        assert!(m(Shape::Same, Fit::Mb(10)).plan(&i, 600.0).0.1 <= 270);
        let f = make_filter(&Make { speed: 0.25, heard: Heard::NoMic, ..Default::default() }, &i, 30.0, true, ",format=yuv420p");
        assert!(f.0.contains("[0:a:1]") && f.0.contains("atempo=0.5,atempo=0.500") && f.0.contains("[p][1:v]overlay") && f.1, "{}", f.0);
        assert!(!make_filter(&Make { heard: Heard::Off, ..Default::default() }, &i, 30.0, false, "").1);
    }
    /// every kind of version made of a real video, two joined (needs ffmpeg)
    #[test]
    fn real_versions_are_made() {
        if which("ffmpeg").is_none() || encoder().is_none() { return; }
        let dir = std::env::temp_dir().join(format!("monolith-clips-make-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("one.mp4");
        assert!(Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-f", "lavfi", "-i", "sine=d=4", "-map", "0", "-map", "1", "-map", "1", "-map", "1", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]).arg(&f).status().unwrap().success());
        std::fs::write(dir.join("silent.txt"), "").unwrap();
        let c = list(&dir).remove(0);
        let i = info(&f).unwrap();
        assert_eq!(i.tracks, 3);
        let go = |m: Make| { let p = make(&c, &i, 1.0, 3.0, &m, Some(Box::new(|w, h| { let mut p = tiny_skia::Pixmap::new(w, h)?; p.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 90)); p.encode_png().ok() })), &mut |_| {}).unwrap(); let b = std::fs::metadata(&p).unwrap().len(); (info(&p).unwrap(), b, p) };
        let (t, _, _) = go(Make { shape: Shape::TallWhole, text: "gg".into(), ..Default::default() });
        assert!((t.w, t.h) == (202, 360) && (t.secs - 2.0).abs() < 0.2 && t.tracks == 1, "{t:?}");
        let (t, _, _) = go(Make { shape: Shape::Square, speed: 0.5, heard: Heard::NoMic, ..Default::default() });
        assert!((t.w, t.h) == (360, 360) && (t.secs - 4.0).abs() < 0.2, "{t:?}");
        let (t, b, _) = go(Make { fit: Fit::Mb(1), heard: Heard::Off, ..Default::default() });
        assert!(b <= 1_000_000 && !t.sound, "{b} {t:?}");
        let (_, b, g) = go(Make { fit: Fit::Gif, ..Default::default() });
        assert!(b > 1000 && g.extension().is_some_and(|e| e == "gif"));
        // (cut out of the middle: every track is still there; joined: as long as both)
        let o = cut(&c, &i, 1.0, 3.0, Cut::Out, &mut |_| {}).unwrap();
        assert_eq!(info(&o).unwrap().tracks, 3);
        let two: Vec<Clip> = list(&dir).into_iter().filter(|x| x.path == f || x.path == o).collect();
        let j = info(&join(&two, &mut |_| {}).unwrap()).unwrap();
        assert!((j.secs - 6.0).abs() < 0.3 && j.sound, "{j:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// a real video cut both ways, looked at, laid over (needs ffmpeg)
    #[test]
    fn a_real_clip_is_cut_and_laid_over() {
        if which("ffmpeg").is_none() || encoder().is_none() { return; }
        let dir = std::env::temp_dir().join(format!("monolith-clips-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("it's a, clip;.mp4");
        assert!(Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", "color=blue:s=640x360:r=30:d=6", "-f", "lavfi", "-i", "sine=d=6", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]).arg(&f).status().unwrap().success());
        let l = list(&dir);
        assert_eq!(l.len(), 1);
        let i = info(&f).unwrap();
        assert!((i.secs - 6.0).abs() < 0.2 && i.sound && (i.w, i.h) == (640, 360), "{i:?}");
        let mut far = 0.0;
        let k = cut(&l[0], &i, 1.0, 3.0, Cut::Keep, &mut |p| far = p).unwrap();
        assert!((info(&k).unwrap().secs - 2.0).abs() < 0.15 && far > 0.5, "{far}");
        let o = cut(&l[0], &i, 1.0, 3.0, Cut::Out, &mut |_| {}).unwrap();
        assert!((info(&o).unwrap().secs - 4.0).abs() < 0.2 && o != k);
        assert!(cut(&l[0], &i, 0.0, 6.0, Cut::Out, &mut |_| {}).is_err());
        // (red in the middle for the last three seconds only)
        lay_over(&f, &i, (64, 32), &[Lay { from: [0, 0, 32, 32], to: (100, 50) }, Lay { from: [32, 0, 32, 32], to: (300, 50) }], 30, Box::new(|t, b| if t >= 3.0 { b.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 255, 255])) })).unwrap();
        let at = |t: &str| { let q = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-ss", t, "-i"]).arg(&f).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout; let p = |x: usize, y: usize| { let n = (y * 640 + x) * 3; (q[n], q[n + 2]) }; [p(116, 66), p(316, 66), p(200, 66)] };
        let (a, b) = (at("1"), at("5"));
        assert!(a.iter().all(|p| p.0 < 60 && p.1 > 180), "{a:?}");
        assert!(b[0].0 > 180 && b[1].0 > 180 && b[2].0 < 60, "{b:?}");
        assert!(info(&f).unwrap().sound, "its sound is kept");
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| { let n = e.file_name(); let n = n.to_string_lossy(); n.starts_with('.') && n != ".clips.json" }), "parts left");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// what's sent goes under its own kind
    #[test]
    fn a_shared_clip_keeps_its_kind() {
        for (f, e) in [("a.mp4", "mp4"), ("a.GIF", "gif"), ("b.mkv", "mkv"), ("c.webm", "webm"), ("d.mov", "mov"), ("e", "mp4")] { assert_eq!(share_ext(Path::new(f)), e); }
    }

    #[test]
    fn the_recorder_is_asked_and_answers() {
        use std::io::{BufRead, Write};
        let p = std::env::temp_dir().join(format!("monolith-clips-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let l = std::os::unix::net::UnixListener::bind(&p).unwrap();
        let t = std::thread::spawn(move || (0..2).map(|n| {
            let (s, _) = l.accept().unwrap();
            let mut q = String::new();
            std::io::BufReader::new(s.try_clone().unwrap()).read_line(&mut q).unwrap();
            (&s).write_all(if n == 0 { b"{\"id\":1,\"result\":\"ok\",\"data\":\"/v/R.mp4\"}\n" } else { b"{\"id\":1,\"result\":\"error\",\"data\":\"nothing yet\"}\n" }).unwrap();
            q
        }).collect::<Vec<_>>());
        assert_eq!(ask_save(&p, Some(30)), Ok(PathBuf::from("/v/R.mp4")));
        assert_eq!(ask_save(&p, None), Err("nothing yet".into()));
        let q = t.join().unwrap();
        assert!(q[0].contains("\"seconds\":30") && !q[1].contains("seconds"));
        let _ = std::fs::remove_file(&p);
    }
}
