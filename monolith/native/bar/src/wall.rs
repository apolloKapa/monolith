//! The wallpaper: Monolith's own (Settings → Wallpaper; a monitor's own when it has one; a video's
//! still frame, the one the shell keeps), cropped to fill the monitor. Decoded on a thread of its
//! own (a 4K JPEG takes a moment), at the monitor's size: the picture itself isn't kept.

use std::path::PathBuf;
use std::time::SystemTime;

use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

fn settings() -> std::path::PathBuf { crate::settings::path() }

pub fn stamp() -> Option<SystemTime> { std::fs::metadata(settings()).ok()?.modified().ok() }

/// the videos a wallpaper can be: one list for adding, previews and playing. The picker took AVI
/// and M4V, the desktop played neither and showed no still for them (#367)
pub const VIDEOS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v", "avi"];
/// a wallpaper of Wallpaper Engine's own that isn't a video (a scene, a web page, a preset of one):
/// known by its project.json, played by linux-wallpaperengine (wengine::player) over its still
pub fn is_scene(p: &str) -> bool { p.ends_with("/project.json") }
/// a video, or one of those (not a GIF): what's shown as its still until it plays
pub fn is_video(p: &str) -> bool { let l = p.to_lowercase(); is_scene(&l) || VIDEOS.iter().any(|e| l.ends_with(&format!(".{e}"))) }
/// a video or an animated picture (shown as "Live")
pub fn is_live(p: &str) -> bool { is_video(p) || p.to_lowercase().ends_with(".gif") }
/// the file to show for a wallpaper: itself, or the still the shell made of a video
pub fn still_of(p: &str) -> String {
    let l = p.to_lowercase();
    if is_video(&l) { format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", std::env::var("HOME").unwrap_or_default(), md5::compute(p.as_bytes())) } else { p.to_string() }
}

/// the picture that shows a video best, of its first second or so: one in five looked at. (All of the
/// first 30 were held at once, on a decoder thread a core: 340 MB for a 1440p video and 780 for a 4K
/// one, a moment after each new live wallpaper)
pub const BEST_OF_FIRST: &str = "select='not(mod(n\\,5))',thumbnail=6";
/// a still of a video (a frame that shows it, not a black first one), as a JPEG at `out`
pub fn make_still(video: &std::path::Path, out: &std::path::Path) -> bool {
    if let Some(d) = out.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = out.with_extension("part.jpg");
    // (a scene or a web page: from the preview it came with)
    let shot = if is_scene(&video.to_string_lossy()) { crate::wengine::preview_of(video) } else { None };
    let video = shot.as_deref().unwrap_or(video);
    let ok = std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-threads", "2", "-i"]).arg(video).args(["-filter_threads", "2", "-vf", BEST_OF_FIRST, "-frames:v", "1"]).arg(&tmp).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
        && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
    let ok = ok && std::fs::rename(&tmp, out).is_ok();
    if !ok { let _ = std::fs::remove_file(&tmp); }
    ok
}

/// a monitor's own wallpaper in `wallpaper` (settings keep "DP.1" as "DP_1": a dot would be a step
/// in the setting's name. Looked for by the literal name only, a screen with a dot in its name lost
/// its own wallpaper (#363)); the literal name still read, as older settings may have it
pub fn screen_own<'a>(w: &'a serde_json::Value, output: &str) -> Option<&'a str> {
    w["screens"][output.replace('.', "_")].as_str().filter(|s| !s.is_empty()).or_else(|| w["screens"][output].as_str().filter(|s| !s.is_empty()))
}

/// a wallpaper shown on the desktop while it's only being looked at in the picker (#76): on these
/// screens (none named: all of them), never written to the settings, gone when the picker is
static TRYING: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
/// `p` tried on `screen` ("": every one), or nothing any more. True when that changed something
pub fn try_on(what: Option<(&str, &std::path::Path)>) -> bool {
    let new = what.map(|(s, p)| (s.to_string(), p.to_string_lossy().to_string()));
    let mut t = TRYING.lock().unwrap_or_else(|e| e.into_inner());
    if *t == new { return false; }
    *t = new;
    true
}
pub fn trying() -> bool { TRYING.lock().is_ok_and(|t| t.is_some()) }
fn tried(output: &str) -> Option<String> { TRYING.lock().ok()?.as_ref().filter(|t| t.0.is_empty() || t.0 == output).map(|t| t.1.clone()) }
/// a monitor's wallpaper as it's set (a video itself, not its still), whatever is being tried on it
pub fn set_on(output: &str) -> Option<String> {
    let v = crate::settings::current();
    screen_own(&v["wallpaper"], output).or(v["wallpaper"]["path"].as_str()).filter(|p| !p.is_empty()).map(String::from)
}

/// the settings' wallpaper part as the file has it this moment: read again only when the file is
/// another one (its number, size or time). It was read and parsed for every picture of every menu
/// and widget of Liquid glass, a tenth of a ms each, only to know which wallpaper is behind it
fn wall_part() -> Option<std::sync::Arc<serde_json::Value>> {
    use std::os::unix::fs::MetadataExt;
    type Is = (PathBuf, u64, u64, i64, i64);
    static KEPT: std::sync::Mutex<Option<(Is, std::sync::Arc<serde_json::Value>)>> = std::sync::Mutex::new(None);
    let file = settings();
    let is = |m: std::fs::Metadata| -> Is { (PathBuf::from(&file), m.ino(), m.len(), m.mtime(), m.mtime_nsec()) };
    let now = is(std::fs::metadata(&file).ok()?);
    if let Some(k) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|k| k.0 == now) { return Some(k.1.clone()); }
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).ok()?;
    let part = std::sync::Arc::new(v["wallpaper"].take());
    // (written this very moment: it may be written again with the same time and size. Not kept yet)
    let age = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) - (now.3 as f64 + now.4 as f64 / 1e9);
    if age.abs() > 0.05 && std::fs::metadata(&file).is_ok_and(|m| is(m) == now) { *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, part.clone())); }
    Some(part)
}

/// the picture for a monitor (by its name)
pub fn path_for(output: &str) -> Option<PathBuf> {
    let p = match tried(output) { Some(p) => p, None => {
        let w = wall_part()?;
        screen_own(&w, output).or(w["path"].as_str())?.to_string()
    } };
    let lower = p.to_lowercase();
    if is_video(&lower) {
        // (a video: the still the shell made of it)
        let home = std::env::var("HOME").unwrap_or_default();
        return Some(PathBuf::from(format!("{home}/.cache/monolith/live-thumbs/{:x}.jpg", md5::compute(p.as_bytes()))));
    }
    Some(PathBuf::from(p))
}

/// the video (or animated picture) a monitor's wallpaper is, when it's one: played over its still
pub fn live_for(output: &str) -> Option<PathBuf> {
    if let Some(p) = tried(output) { return (is_live(&p) && std::path::Path::new(&p).is_file()).then(|| PathBuf::from(p)); }
    let w = wall_part()?;
    let p = screen_own(&w, output).or(w["path"].as_str())?;
    (is_live(p) && std::path::Path::new(p).is_file()).then(|| PathBuf::from(p))
}

/// A video wallpaper playing: ffmpeg decodes it, cropped to fill the monitor, at the video's own
/// rate (30 pictures a second at most), over and over, and a thread hands each picture to the
/// shell (`tx`: the monitor, which playing this is, the picture). The next one is read only when
/// the shell gives the picture's memory back (`back`): held while the wallpaper isn't seen,
/// ffmpeg waits with its pipe full and does nothing.
///
/// Decoded and scaled on the graphics card (VA-API) with one thread, and sent as it is (NV12, a
/// third of the size of the screen's own format: sending that, and fetching it from the card,
/// cost several times more). Where that doesn't start (no VA-API, an older ffmpeg), decoded on
/// the processor: most of a core for a 4K video.
pub struct Live { pub src: PathBuf, pub size: (u32, u32), pub turn: u32,
    /// the screen's scale as it was started (4K at 200 % and at 100 % have the same `size`)
    pub scale: i32, pub back: std::sync::mpsc::Sender<Vec<u8>>,
    /// how it plays (Settings → Wallpaper → Live wallpapers): played again when that changes
    pub cfg: LiveCfg,
    /// the pictures' own size (smaller than the screen at a lower quality: the compositor scales them up)
    pub pic: (u32, u32),
    /// the picture on screen, kept until the screen has shown it (or while it's paused)
    pub held: Option<Vec<u8>>,
    /// held back under a full screen app
    pub paused: bool,
    /// played on the graphics card by `monolith-bar livewall` (livegpu.rs), in a surface of its
    /// own: told "pause" and "play" here; no pictures come through the shell. Shared with the
    /// other screens playing the same video the same way (its surface on this screen: `turn`)
    pub gpu: Option<std::sync::Arc<GpuPlayer>>,
    /// the GPU player is all in (its transition over): what it took over from can go
    pub shown: bool,
    /// replaced by a still: it plays its transition out once that still is under it
    pub leave_out: bool,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>, child: std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>> }

/// the graphics card player failed once (no libmpv, no EGL, …): the older way from then on
pub static GPU_BAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Who decodes the live wallpaper, as its player last said: 0 not known yet, 1 the graphics card,
/// 2 the processor (Settings then says so: it takes more memory and processor time)
pub static DECODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn live_on_cpu(_: &serde_json::Value) -> bool { DECODE.load(std::sync::atomic::Ordering::Relaxed) == 2 }

/// a GPU player (livegpu.rs): one for each video played the same way, on as many screens as show
/// it. The same video on two screens is decoded once (two players cost twice the video engine's
/// time, 150 MB each, and a core's 2 % each)
pub struct GpuPlayer {
    key: String,
    input: std::sync::Mutex<Option<std::process::ChildStdin>>,
    child: std::sync::Mutex<Option<std::process::Child>>,
    /// its screens: the number each was given (its Live's turn) → (the screen, its end expected)
    screens: std::sync::Mutex<std::collections::HashMap<u32, (String, bool)>>,
    dead: std::sync::atomic::AtomicBool,
    /// linux-wallpaperengine (play_scene), its process: it takes no words, only stops and goes on
    scene: Option<i32>,
}

impl GpuPlayer {
    /// a scene's player told about the pointer ("p <x> <y>", "b <0|1>")
    fn pointer(&self, line: &str) {
        use std::io::Write;
        if self.scene.is_none() { return; }
        if let Ok(mut i) = self.input.lock() { if let Some(i) = i.as_mut() { let _ = i.write(line.as_bytes()); } }
    }
    fn tell(&self, line: &str) {
        use std::io::Write;
        if let Some(pid) = self.scene {
            // (it and what it started for a web page: all of them, its own process group)
            let sig = match line.split(' ').next() { Some("pause") => libc::SIGSTOP, Some("play") => libc::SIGCONT, _ => return };
            if !self.dead.load(std::sync::atomic::Ordering::SeqCst) { unsafe { libc::kill(-pid, sig); } }
            return;
        }
        if let Ok(mut i) = self.input.lock() { if let Some(i) = i.as_mut() { let _ = i.write_all(format!("{line}\n").as_bytes()); let _ = i.flush(); } }
    }
}

impl Drop for GpuPlayer {
    fn drop(&mut self) {
        if let Ok(mut i) = self.input.lock() { i.take(); }
        if let Ok(mut c) = self.child.lock() { if let Some(mut c) = c.take() {
            if let Some(pid) = self.scene { unsafe { libc::kill(-pid, libc::SIGKILL); } }
            let _ = c.kill(); let _ = c.wait();
        } }
    }
}

/// the GPU players playing now (gone ones: let go by their last screen)
static PLAYERS: std::sync::Mutex<Vec<std::sync::Weak<GpuPlayer>>> = std::sync::Mutex::new(Vec::new());

impl Live {
    /// the pointer is here on this screen (logical, from its top left); a scene follows it
    pub fn pointer_at(&self, x: f64, y: f64) { if !self.paused { if let Some(g) = &self.gpu { g.pointer(&format!("p {x:.1} {y:.1}\n")); } } }
    /// the left button pressed on the wallpaper, or let go
    pub fn pointer_held(&self, on: bool) { if let Some(g) = &self.gpu { g.pointer(if on { "b 1\n" } else { "b 0\n" }); } }
    /// a line to the GPU player, about this screen ("cfg {…}", "out <kind> <ms>")
    pub fn tell(&mut self, line: &str) {
        if let Some(g) = self.gpu.as_ref() { let (verb, rest) = line.split_once(' ').unwrap_or((line, "")); g.tell(&format!("{verb} {} {rest}", self.turn)); }
    }
    /// how it plays changed: the GPU player told, nothing started again (a restart showed the
    /// wallpaper under it for a moment, each step of a slider)
    pub fn set_cfg(&mut self, cfg: LiveCfg) {
        let c = serde_json::json!({"fps": cfg.fps, "quality": cfg.quality, "speed": cfg.speed, "fit": cfg.fit, "sound": cfg.sound, "volume": cfg.volume});
        self.tell(&format!("cfg {c}"));
        self.cfg = cfg;
    }
    /// its end is expected from now on (not a failure that sends the next ones the older way)
    pub fn let_go(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(g) = self.gpu.as_ref() { if let Ok(mut m) = g.screens.lock() { if let Some(e) = m.get_mut(&self.turn) { e.1 = true; } } }
    }
    /// a GPU player told to hold still (or go on); nothing if it already does
    pub fn hold(&mut self, still: bool) {
        if self.paused == still { return; }
        self.paused = still;
        if let Some(g) = self.gpu.as_ref() { g.tell(&format!("{} {}", if still { "pause" } else { "play" }, self.turn)); }
    }
}

/// a video wallpaper played on the graphics card (livegpu.rs) on the screen `name`, its still under
/// it in the shell's own wallpaper; None if it can't be started at all. If it fails after, an empty
/// picture comes through `tx` and the shell plays it the older way (play)
/// (`come_in`: the wallpaper transition it comes in with, over what's under it)
#[allow(clippy::too_many_arguments)]
pub fn play_gpu(src: PathBuf, w: u32, h: u32, scale: i32, turn: u32, name: String, tx: calloop::channel::Sender<LiveFrame>, cfg: LiveCfg, come_in: Option<(&str, f32)>) -> Option<Live> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    if w == 0 || h == 0 || GPU_BAD.load(Ordering::SeqCst) || std::env::var("MONOLITH_LIVE_GPU").is_ok_and(|v| v == "0") { return None; }
    let sound = cfg.sound && cfg.volume > 0.0 && has_audio(&src);
    let (_back, _) = std::sync::mpsc::channel::<Vec<u8>>();
    let live = |g: Arc<GpuPlayer>| Live { src: src.clone(), size: (w, h), turn, scale, back: _back.clone(), cfg: cfg.clone(), pic: (w, h), held: None, paused: false, gpu: Some(g), shown: false, leave_out: false,
        stop: Arc::new(std::sync::atomic::AtomicBool::new(false)), child: Arc::new(std::sync::Mutex::new(None)) };
    // (shared by the screens showing the same video the same way, whatever their shapes: each takes
    // its own part of it)
    let key = format!("{}|{}|{}|{}|{}|{}", src.display(), cfg.fps, cfg.quality, cfg.speed, cfg.fit, cfg.volume);
    let mut players = PLAYERS.lock().unwrap_or_else(|e| e.into_inner());
    players.retain(|p| p.upgrade().is_some_and(|p| !p.dead.load(Ordering::SeqCst)));
    if let Some(g) = players.iter().filter_map(|p| p.upgrade()).find(|p| p.key == key) {
        if let Ok(mut m) = g.screens.lock() { m.insert(turn, (name.clone(), false)); }
        let tr = come_in.map(|(k, ms)| format!(" {k} {ms:.0}")).unwrap_or_default();
        g.tell(&format!("add {turn} {name} {scale}{tr}"));
        if sound { g.tell(&format!("cfg {turn} {}", serde_json::json!({"fps": cfg.fps, "quality": cfg.quality, "speed": cfg.speed, "fit": cfg.fit, "sound": true, "volume": cfg.volume}))); }
        return Some(live(g));
    }
    let exe = std::env::current_exe().ok()?;
    let c = serde_json::json!({"fps": cfg.fps, "quality": cfg.quality, "speed": cfg.speed, "fit": cfg.fit, "sound": sound, "volume": cfg.volume, "scale": scale});
    let mut cmd = Command::new(exe);
    cmd.arg("livewall").arg(&name).arg(&src).env("MONOLITH_LIVE_CFG", c.to_string()).env("MONOLITH_LIVE_ID", turn.to_string());
    if let Some((kind, ms)) = come_in { cmd.env("MONOLITH_LIVE_IN", format!("{kind} {ms:.0}")); }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let input = child.stdin.take();
    let out = child.stdout.take();
    let g = Arc::new(GpuPlayer { key, input: std::sync::Mutex::new(input), child: std::sync::Mutex::new(Some(child)),
        screens: std::sync::Mutex::new(std::collections::HashMap::from([(turn, (name.clone(), false))])), dead: std::sync::atomic::AtomicBool::new(false), scene: None });
    players.push(Arc::downgrade(&g));
    drop(players);
    let weak = Arc::downgrade(&g);
    std::thread::Builder::new().name("livewall-gpu".into()).spawn(move || {
        let mut why = String::from("ended");
        let who = |id: &str| -> Option<(String, u32)> { let id: u32 = id.trim().parse().ok()?; let g = weak.upgrade()?; let m = g.screens.lock().ok()?; m.get(&id).map(|e| (e.0.clone(), id)) };
        if let Some(out) = out {
            for l in std::io::BufReader::new(out).lines() {
                let Ok(l) = l else { break };
                if let Some(e) = l.strip_prefix("fail ") { why = e.to_string(); }
                if let Some(d) = l.strip_prefix("decode ") { DECODE.store(if matches!(d.trim(), "" | "no") { 2 } else { 1 }, Ordering::Relaxed); }
                // (all in on a screen: told to the shell as a one-byte picture)
                if let Some((n, id)) = l.strip_prefix("shown ").and_then(who) { let _ = tx.send((n, id, vec![1])); }
            }
        }
        // (it ended: its screens whose end wasn't expected play the older way from now on)
        let Some(g) = weak.upgrade() else { return };
        g.dead.store(true, Ordering::SeqCst);
        let lost: Vec<(u32, String)> = g.screens.lock().map(|m| m.iter().filter(|e| !e.1 .1).map(|(id, e)| (*id, e.0.clone())).collect()).unwrap_or_default();
        if lost.is_empty() { return; }
        if let Ok(mut c) = g.child.lock() { if let Some(mut c) = c.take() { let _ = c.kill(); let _ = c.wait(); } }
        GPU_BAD.store(true, Ordering::SeqCst);
        eprintln!("live wallpaper on the graphics card stopped ({why}): played the older way");
        for (id, n) in lost { let _ = tx.send((n, id, Vec::new())); }
    }).ok()?;
    Some(live(g))
}

/// a picture that isn't all one colour (a page taken before it had loaded: all black)
pub fn shows_something(p: &std::path::Path) -> bool {
    let Some(pic) = aside(|| decode_for(&p.to_path_buf(), 160, 90)) else { return false };
    let d = pic.data();
    let first = [d[0] as i32, d[1] as i32, d[2] as i32];
    let other = d.chunks_exact(4).filter(|c| (0..3).any(|k| (c[k] as i32 - first[k]).abs() > 24)).count();
    other * 1000 > d.len() / 4 * 4
}

/// the folder a scene's player puts its temporary files in: the web one makes a new one at each start,
/// some 4 MB, and leaves it. `None`: it couldn't be made (they go where they went)
fn scene_temp(turn: u32) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let base = std::env::temp_dir();
    // (what a shell that isn't there any more left)
    for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        let n = e.file_name();
        let Some(pid) = n.to_str().and_then(scene_temp_pid) else { continue };
        if pid != std::process::id() as i32 && unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) { let _ = std::fs::remove_dir_all(e.path()); }
    }
    let d = base.join(format!("monolith-wpe-{}-{turn}", std::process::id()));
    // (made here, only yours: never one that was already there)
    std::fs::DirBuilder::new().mode(0o700).create(&d).ok().map(|_| d)
}
/// the shell that made such a folder
fn scene_temp_pid(name: &str) -> Option<i32> {
    let (pid, turn) = name.strip_prefix("monolith-wpe-")?.split_once('-')?;
    turn.parse::<u32>().ok()?;
    pid.parse::<i32>().ok().filter(|p| *p > 1)
}

/// a scene or a web page of Wallpaper Engine's on the screen `name`, played by linux-wallpaperengine
/// in a surface of its own on the background layer, over its still in the shell's own wallpaper. None:
/// that player isn't here (the still stays). Ended by itself: an empty picture of two bytes says so
pub fn play_scene(src: PathBuf, w: u32, h: u32, turn: u32, name: String, tx: calloop::channel::Sender<LiveFrame>, cfg: LiveCfg) -> Option<Live> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    if w == 0 || h == 0 { return None; }
    let exe = crate::wengine::player()?;
    let mut cmd = Command::new(&exe);
    let (layers, pointer, _) = crate::wengine::player_knows(&exe);
    cmd.args(crate::wengine::scene_args(&src, &name, &cfg, layers)?);
    // (told where the pointer is: it took every click on the desktop, the right click's menu with them)
    if pointer { cmd.arg("--pointer-stdin"); }
    cmd.stdin(if pointer { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::null()).stderr(Stdio::null());
    // (its still so far is the small preview it came with: the player takes a real one, as large as
    // the screen, for the lock and login screens and the moment before it plays next time)
    let still = PathBuf::from(still_of(&src.to_string_lossy()));
    let shot = still.with_extension(format!("{turn}.part.jpg"));
    // (or an older player took it: it drew scenes at their own size and stretched them, soft)
    let older = std::fs::metadata(&still).and_then(|m| m.modified()).ok() < crate::wengine::player_date(&exe);
    let small = older || pic_size(&still).is_none_or(|(sw, _)| sw < w * 3 / 4);
    if small { if let Some(d) = still.parent() { let _ = std::fs::create_dir_all(d); } cmd.arg("--screenshot").arg(&shot); }
    if let Some(d) = exe.parent() { cmd.current_dir(d); }
    let temp = scene_temp(turn);
    if let Some(t) = &temp { cmd.env("TMPDIR", t); }
    // (a group of its own: a web page's helpers stop and end with it. It ends with the shell)
    { use std::os::unix::process::CommandExt; cmd.process_group(0); }
    #[cfg(target_os = "linux")]
    unsafe { use std::os::unix::process::CommandExt; cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
    let Ok(mut child) = cmd.spawn() else { if let Some(t) = &temp { let _ = std::fs::remove_dir(t); } return None };
    // (held still, it reads nothing: what doesn't fit is left out, never waited for)
    let input = child.stdin.take();
    if let Some(i) = &input { use std::os::fd::AsRawFd; unsafe { let f = i.as_raw_fd(); let had = libc::fcntl(f, libc::F_GETFL); libc::fcntl(f, libc::F_SETFL, had | libc::O_NONBLOCK); } }
    let pid = child.id() as i32;
    let src2 = src.clone();
    let g = Arc::new(GpuPlayer { key: String::new(), input: std::sync::Mutex::new(input), child: std::sync::Mutex::new(Some(child)),
        screens: std::sync::Mutex::new(std::collections::HashMap::from([(turn, (name.clone(), false))])), dead: std::sync::atomic::AtomicBool::new(false), scene: Some(pid) });
    let weak = Arc::downgrade(&g);
    std::thread::Builder::new().name("livewall-scene".into()).spawn(move || {
        // (its helpers take a moment longer to end than it does)
        let tidy = move || { if let Some(t) = &temp { for ms in [700, 2500] { std::thread::sleep(std::time::Duration::from_millis(ms)); let _ = std::fs::remove_dir_all(t); } } };
        let born = std::time::Instant::now();
        let (mut said, mut kept) = (false, false);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let Some(g) = weak.upgrade() else { let _ = std::fs::remove_file(&shot); tidy(); return };
            let ended = g.child.lock().ok().is_none_or(|mut c| c.as_mut().is_none_or(|c| !matches!(c.try_wait(), Ok(None))));
            if ended {
                g.dead.store(true, Ordering::SeqCst);
                let _ = std::fs::remove_file(&shot);
                let expected = g.screens.lock().ok().is_none_or(|m| m.get(&turn).is_none_or(|e| e.1));
                if !expected { let _ = tx.send((name, turn, vec![2, 2])); }
                drop(g);
                tidy();
                return;
            }
            if small && !kept && born.elapsed().as_millis() > 6000 {
                kept = true;
                if !shows_something(&shot) || std::fs::rename(&shot, &still).is_err() { let _ = std::fs::remove_file(&shot); }
                else { crate::wallpick::remade(&src2); }
            }
            // (it says nothing when its first picture is up: a scene takes a second or two)
            if !said && born.elapsed().as_millis() > 2500 { said = true; let _ = tx.send((name.clone(), turn, vec![1])); }
        }
    }).ok()?;
    Some(Live { src, size: (w, h), turn, scale: 1, back: std::sync::mpsc::channel().0, cfg, pic: (w, h), held: None, paused: false, gpu: Some(g), shown: false, leave_out: false,
        stop: Arc::new(std::sync::atomic::AtomicBool::new(false)), child: Arc::new(std::sync::Mutex::new(None)) })
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        // (its screen let go of the shared player: its surface gone; the player itself goes with
        // its last screen)
        if let Some(g) = self.gpu.take() {
            if let Ok(mut m) = g.screens.lock() { m.remove(&self.turn); }
            g.tell(&format!("drop {}", self.turn));
        }
        if let Ok(mut c) = self.child.lock() { if let Some(c) = c.as_mut() { let _ = c.kill(); let _ = c.wait(); } }
    }
}

pub type LiveFrame = (String, u32, Vec<u8>);

/// on a laptop's battery (not charging): looked at every 10 seconds. A mouse's or a headset's
/// battery doesn't count (their scope is "Device")
pub fn on_battery() -> bool {
    static SEEN: std::sync::Mutex<Option<(std::time::Instant, bool)>> = std::sync::Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = *g { if at.elapsed() < std::time::Duration::from_secs(10) { return v; } }
    let mut on = false;
    #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
    { on = crate::bsdsys::apm().is_some_and(|a| !a.mains && !a.charging); }
    if let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") {
        let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).map(|x| x.trim().to_string()).unwrap_or_default();
        let all: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        let plugged = all.iter().any(|p| read(p, "type") == "Mains" && read(p, "online") == "1");
        on = !plugged && all.iter().any(|p| read(p, "type") == "Battery" && read(p, "scope") != "Device" && read(p, "status") == "Discharging");
    }
    *g = Some((std::time::Instant::now(), on));
    on
}

/// how live wallpapers play, as Wallpaper Engine's settings: the most pictures a second (0: the
/// video's own), the quality (the share of the screen's pixels decoded), the speed, how it fits the
/// screen, and its sound (on one screen only) at a volume
#[derive(Clone, PartialEq, Debug)]
pub struct LiveCfg { pub fps: f64, pub quality: f64, pub speed: f64, pub fit: String, pub sound: bool, pub volume: f64 }

impl LiveCfg {
    /// from the settings; `sound_here`: this screen is the one that may play the sound
    pub fn from(v: &serde_json::Value, sound_here: bool) -> LiveCfg { LiveCfg::of(v, sound_here, false) }
    /// (`_engine`: once Wallpaper Engine's own settings; its wallpapers play with these now)
    pub fn of(v: &serde_json::Value, sound_here: bool, _engine: bool) -> LiveCfg {
        let w = &v["wallpaper"];
        LiveCfg {
            fps: w["liveFps"].as_f64().filter(|x| x.is_finite()).unwrap_or(30.0).clamp(0.0, 240.0).round(),
            quality: match w["liveQuality"].as_str() { Some("high") => 0.75, Some("medium") => 0.5, Some("low") => 0.34, _ => 1.0 },
            speed: (w["liveSpeed"].as_f64().filter(|x| x.is_finite()).unwrap_or(100.0) / 100.0).clamp(0.25, 3.0),
            fit: match w["liveFit"].as_str() { Some("fit") => "fit", Some("stretch") => "stretch", _ => "fill" }.into(),
            sound: sound_here && w["liveSound"].as_bool() == Some(true),
            volume: (w["liveVolume"].as_f64().filter(|x| x.is_finite()).unwrap_or(50.0) / 100.0).clamp(0.0, 1.0),
        }
    }
    /// for one wallpaper: its own settings (the picker's gear: wallpaper.liveEach) over the
    /// general ones (Wallpaper Engine's own for its wallpapers)
    pub fn for_path(v: &serde_json::Value, sound_here: bool, path: &std::path::Path) -> LiveCfg {
        LiveCfg::of(&serde_json::json!({"wallpaper": live_values(v, path)}), sound_here, false)
    }
    /// the size pictures are decoded at for a `w` x `h` screen (even, at least 2)
    pub fn pic(&self, w: u32, h: u32) -> (u32, u32) {
        let f = |x: u32| (((x as f64 * self.quality).round() as u32) & !1).clamp(2, x.max(2));
        (f(w), f(h))
    }
    /// the pictures a second wanted, for a video of `own` a second
    pub fn rate(&self, own: f64) -> f64 {
        let r = own * self.speed;
        (if self.fps > 0.0 { r.min(self.fps) } else { r.min(240.0) }).max(1.0)
    }
}

/// a video's pictures a second (ffprobe), 30 at most and when it can't be told
fn live_rate(src: &std::path::Path) -> f64 { live_info(src).map(|i| i.2).unwrap_or(30.0) }

/// A video's picture size and its pictures a second (ffprobe), kept by the file's size and date:
/// asked for each time a player starts
pub fn live_info(src: &std::path::Path) -> Option<(u32, u32, f64)> {
    type Key = (std::path::PathBuf, u64, Option<std::time::SystemTime>);
    static KEPT: std::sync::Mutex<Vec<(Key, (u32, u32, f64))>> = std::sync::Mutex::new(Vec::new());
    let md = std::fs::metadata(src).ok()?;
    let key: Key = (src.to_path_buf(), md.len(), md.modified().ok());
    if let Some(v) = KEPT.lock().ok().and_then(|k| k.iter().find(|e| e.0 == key).map(|e| e.1)) { return Some(v); }
    let t = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate", "-of", "default=nw=1"]).arg(src).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).ok()?;
    let v = live_info_of(&t)?;
    if let Ok(mut k) = KEPT.lock() { k.retain(|e| e.0 .0 != key.0); if k.len() >= 64 { k.remove(0); } k.push((key, v)); }
    Some(v)
}

/// ffprobe's "width=…", "height=…", "avg_frame_rate=a/b" lines as a size and a rate
fn live_info_of(t: &str) -> Option<(u32, u32, f64)> {
    let get = |k: &str| t.lines().find_map(|l| l.trim().strip_prefix(k).and_then(|v| v.strip_prefix('=')).map(|v| v.trim().to_string()));
    let (w, h) = (get("width")?.parse::<u32>().ok()?, get("height")?.parse::<u32>().ok()?);
    if w == 0 || h == 0 { return None; }
    let rate = get("avg_frame_rate").unwrap_or_default();
    let mut p = rate.split('/');
    let (a, b) = (p.next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(0.0), p.next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(1.0));
    let r = if b > 0.0 { a / b } else { 0.0 };
    Some((w, h, if r.is_finite() && r >= 1.0 { r.min(240.0) } else { 30.0 }))
}

/// How many threads decode a video when the processor has to (no video decoding on the graphics
/// card). Left to itself a decoder starts one a core, 16 at most, and every one holds pictures
/// of its own: a 4K picture is 12 MB, and one 4K wallpaper held 600 MB. So: as many as the video's
/// size and rate need to keep time (2 for 1080p, 4 for 4K at 30 a second, 6 at 60), and no more
pub fn decode_threads(w: u32, h: u32, rate: f64) -> u32 {
    let need = (w.max(16) as f64 * h.max(16) as f64 * rate.clamp(1.0, 240.0) / 80e6).ceil() as u32;
    let cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4);
    need.clamp(2, 6).min(cores.max(1))
}

/// the same for a file, 4 when it can't be read
pub fn decode_threads_for(src: &std::path::Path, speed: f64) -> u32 { live_info(src).map(|(w, h, r)| decode_threads(w, h, r * speed.clamp(0.25, 3.0))).unwrap_or(4) }

/// the video has sound
fn has_audio(src: &std::path::Path) -> bool {
    !std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=index", "-of", "csv=p=0"]).arg(src).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default().is_empty()
}

/// the sound slowed or sped up as the picture (atempo takes 0.5 to 2 at a time)
fn atempo(mut k: f64) -> String {
    let mut parts = Vec::new();
    while k > 2.0 { parts.push("atempo=2".to_string()); k /= 2.0; }
    while k < 0.5 { parts.push("atempo=0.5".to_string()); k /= 0.5; }
    if (k - 1.0).abs() > 0.001 { parts.push(format!("atempo={k:.4}")); }
    parts.join(",")
}

/// A video's picture as ffmpeg sends it (NV12: the brightness of each pixel, then one colour pair
/// for every four; BT.709, video range) into the screen's B, G, R, x. Whole numbers, 64ths, a
/// row at a time with the colour terms worked out first, so the compiler can do pixels in batches
pub fn nv12_to_bgrx(src: &[u8], out: &mut [u8], w: usize, h: usize) {
    let cw = w.div_ceil(2);
    if src.len() < w * h + cw * 2 * h.div_ceil(2) || out.len() < w * h * 4 { return; }
    let (ys, uv) = src.split_at(w * h);
    let (mut rv, mut gg, mut bu) = (vec![0i16; cw * 2], vec![0i16; cw * 2], vec![0i16; cw * 2]);
    for row in 0..h {
        if row % 2 == 0 {
            let c = &uv[(row / 2) * cw * 2..(row / 2 + 1) * cw * 2];
            for (i, p) in c.chunks_exact(2).enumerate() {
                let (u, v) = (p[0] as i16 - 128, p[1] as i16 - 128);
                let (r, g, b) = (115 * v, -14 * u - 34 * v, 135 * u);
                rv[2 * i] = r; rv[2 * i + 1] = r; gg[2 * i] = g; gg[2 * i + 1] = g; bu[2 * i] = b; bu[2 * i + 1] = b;
            }
        }
        let y = &ys[row * w..(row + 1) * w];
        let o = &mut out[row * w * 4..(row + 1) * w * 4];
        for (((px, y), (r, g)), b) in o.chunks_exact_mut(4).zip(y).zip(rv.iter().zip(&gg)).zip(&bu) {
            let c = (*y as i16 - 16) * 75;
            px[0] = (c.saturating_add(*b) >> 6).clamp(0, 255) as u8;
            px[1] = (c.saturating_add(*g) >> 6).clamp(0, 255) as u8;
            px[2] = (c.saturating_add(*r) >> 6).clamp(0, 255) as u8;
            px[3] = 255;
        }
    }
}

/// ffmpeg's arguments for a video as `w` x `h` pictures (NV12) on its output, `rate` a second: on
/// the graphics card, or on the processor
pub fn live_args(src: &std::path::Path, w: u32, h: u32, rate: f64, gpu: bool, cfg: &LiveCfg, sound: bool) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = ["-nostdin", "-hide_banner", "-loglevel", "error"].iter().map(|s| s.into()).collect();
    let speed = if (cfg.speed - 1.0).abs() > 0.001 { format!("setpts=PTS/{:.4},", cfg.speed) } else { String::new() };
    // (fill: cropped to the screen; fit: all of it, black bars; stretch: pulled to the screen)
    let vf = if gpu {
        a.extend(["-hwaccel", "vaapi", "-hwaccel_output_format", "vaapi", "-threads", "1"].iter().map(|s| s.into()));
        match cfg.fit.as_str() {
            "stretch" => format!("{speed}fps={rate},scale_vaapi=w={w}:h={h},hwdownload,format=nv12"),
            "fit" => format!("{speed}fps={rate},scale_vaapi=w={w}:h={h}:force_original_aspect_ratio=decrease,hwdownload,format=nv12,scale=trunc(iw/2)*2:trunc(ih/2)*2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"),
            _ => format!("{speed}fps={rate},scale_vaapi=w={w}:h={h}:force_original_aspect_ratio=increase,hwdownload,format=nv12,crop={w}:{h}"),
        }
    } else {
        // (decoded by the processor: with as many threads as the video needs, see decode_threads.
        // ffmpeg's own count, one a core, held 500 to 700 MB for a 4K video, a hover preview too)
        a.extend(["-hwaccel", "auto", "-threads"].iter().map(|s| s.into()));
        a.push(decode_threads_for(src, cfg.speed).to_string().into());
        a.extend(["-filter_threads", "2"].iter().map(|s| s.into()));
        match cfg.fit.as_str() {
            "stretch" => format!("{speed}fps={rate},scale={w}:{h}:flags=fast_bilinear,format=nv12"),
            "fit" => format!("{speed}fps={rate},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=fast_bilinear,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,format=nv12"),
            _ => format!("{speed}fps={rate},scale={w}:{h}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={w}:{h},format=nv12"),
        }
    };
    a.extend(["-stream_loop", "-1", "-i"].iter().map(|s| s.into()));
    a.push(src.into());
    a.extend(["-map", "0:v:0", "-an", "-sn", "-vf", vf.as_str()].iter().map(|s| s.into()));
    if gpu { a.extend(["-threads", "1"].iter().map(|s| s.into())); }
    a.extend(["-pix_fmt", "nv12", "-f", "rawvideo", "pipe:1"].iter().map(|s| s.into()));
    // (its sound, to the sound server as "Live wallpaper": it keeps time, and stops while the
    // picture is held)
    if sound {
        let mut af = format!("volume={:.3}", cfg.volume);
        let t = atempo(cfg.speed);
        if !t.is_empty() { af = format!("{t},{af}"); }
        a.extend(["-map", "0:a:0", "-vn", "-sn", "-af", af.as_str(), "-f", "pulse", "-name", "Monolith", "Live wallpaper"].iter().map(|s| s.into()));
    }
    a
}

pub fn play(src: PathBuf, w: u32, h: u32, turn: u32, name: String, tx: calloop::channel::Sender<LiveFrame>, cfg: LiveCfg) -> Option<Live> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    if w == 0 || h == 0 { return None; }
    let size = (w, h);
    let (w, h) = cfg.pic(w, h);
    let (back, free) = std::sync::mpsc::channel::<Vec<u8>>();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let child = std::sync::Arc::new(std::sync::Mutex::new(None::<std::process::Child>));
    let n = w as usize * h as usize * 4;
    let (stop2, child2, src2, cfg2) = (stop.clone(), child.clone(), src.clone(), cfg.clone());
    std::thread::Builder::new().name("livewall".into()).spawn(move || {
        let rate = cfg2.rate(live_rate(&src2));
        let sound = cfg2.sound && cfg2.volume > 0.0 && has_audio(&src2);
        // (with its sound, ffmpeg keeps time itself: the sound server takes it at its own pace)
        let step = Duration::from_secs_f64(1.0 / rate);
        let mut buf = vec![0u8; n];
        // (the picture as ffmpeg sends it: a third of the size, turned into the screen's colours here)
        let mut raw = vec![0u8; w as usize * h as usize + (w as usize).div_ceil(2) * 2 * (h as usize).div_ceil(2)];
        // (on the graphics card; if not one picture comes of that, on the processor)
        // (and with its sound first; if that plays nothing (no sound server), without it)
        let tries: Vec<(bool, bool)> = if sound { vec![(true, true), (false, true), (true, false), (false, false)] } else { vec![(true, false), (false, false)] };
        for (gpu, with_sound) in tries {
            if stop2.load(Ordering::SeqCst) { return; }
            let Ok(mut c) = Command::new("ffmpeg").args(live_args(&src2, w, h, rate, gpu, &cfg2, with_sound)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
            let Some(mut out) = c.stdout.take() else { let _ = c.kill(); let _ = c.wait(); return };
            {
                // (a bigger pipe: a picture is megabytes)
                use std::os::fd::AsRawFd;
                #[cfg(target_os = "linux")]
                unsafe { libc::fcntl(out.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20); }
                #[cfg(not(target_os = "linux"))]
                let _ = out.as_raw_fd();
            }
            match child2.lock() { Ok(mut slot) => { if stop2.load(Ordering::SeqCst) { let _ = c.kill(); let _ = c.wait(); return; } *slot = Some(c); } Err(_) => { let _ = c.kill(); return; } }
            let mut shown = 0u64;
            let mut next = Instant::now();
            while out.read_exact(&mut raw).is_ok() {
                nv12_to_bgrx(&raw, &mut buf, w as usize, h as usize);
                let now = Instant::now();
                if with_sound { next = now; } else if next > now { std::thread::sleep(next - now); next += step; } else { next = now + step; }
                if tx.send((name.clone(), turn, buf)).is_err() { return; }
                shown += 1;
                buf = match free.recv() { Ok(b) if b.len() == n => b, Ok(_) => vec![0u8; n], Err(_) => return };
            }
            // (it ended: by itself with nothing shown, the other way is tried; else that's all)
            if let Ok(mut slot) = child2.lock() { if let Some(mut c) = slot.take() { let _ = c.kill(); let _ = c.wait(); } }
            if shown > 0 || stop2.load(Ordering::SeqCst) { return; }
        }
    }).ok()?;
    Some(Live { src, size, turn, scale: 1, back, cfg, pic: (w, h), held: None, paused: false, gpu: None, shown: true, leave_out: false, stop, child })
}

pub fn decode(path: &PathBuf) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    if too_big(&bytes) { return None; }
    let _turn = if big(&bytes) { Some(turn()) } else { None };
    // (a PNG or JPEG this reader can't take (CMYK, arithmetic-coded, 12-bit, odd chunks): ffmpeg
    // makes a PNG of it. It was None, and the picker showed a blank card with nothing said (#121))
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { return Pixmap::decode_png(&bytes).ok().or_else(|| via_ffmpeg(path, "png_pipe")); }
    // (anything but a PNG or JPEG (WebP, AVIF, GIF, BMP…): made a PNG once by ffmpeg, kept. Read
    // as a JPEG it failed, and Liquid glass, with no wallpaper to bend, drew every card the slow way)
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        // (only a picture, read as the kind its first bytes say it is: see `picture_kind`)
        return via_ffmpeg(path, picture_kind(&bytes)?);
    }
    jpeg_whole(&bytes).or_else(|| via_ffmpeg(path, "jpeg_pipe"))
}

pub(crate) fn jpeg_whole(bytes: &[u8]) -> Option<Pixmap> {
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), opts);
    let data = d.decode().ok()?;
    let info = d.info()?;
    Pixmap::from_vec(data, IntSize::from_wh(info.width as u32, info.height as u32)?)
}
/// a small JPEG already in memory (the picker's copies), to be shown at `w` x `h`
pub(crate) fn jpeg_for(bytes: &[u8], w: u32, h: u32) -> Option<Pixmap> { decode_scaled(bytes, w, h).or_else(|| jpeg_whole(bytes)) }

/// a picture made a PNG by ffmpeg (once: kept by its name and time), and read
fn via_ffmpeg(path: &PathBuf, kind: &str) -> Option<Pixmap> {
    // (known by the file's own time to the nanosecond, its size and inode: by the second, a picture
    // replaced within that second brought back the one before it (#200))
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok();
    let stamp = m.as_ref().map_or(String::new(), |m| format!("{}.{}|{}|{}", m.mtime(), m.mtime_nsec(), m.len(), m.ino()));
    let out = PathBuf::from(format!("{}/.cache/monolith/decoded/{:x}.png", std::env::var("HOME").unwrap_or_default(), md5::compute(format!("{}|{stamp}", path.display()))));
    let read = |f: &PathBuf| -> Option<Pixmap> { let made = std::fs::read(f).ok()?; if too_big(&made) { return None; } Pixmap::decode_png(&made).ok() };
    if out.is_file() {
        if let Some(px) = read(&out) { return Some(px); }
        // (one that can't be read: made again, not used as it is)
        let _ = std::fs::remove_file(&out);
    }
    if let Some(d) = out.parent() { let _ = std::fs::create_dir_all(d); }
    // (a name of its own per try: two readers of one picture at once wrote over each other's)
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = out.with_extension(format!("{}-{}.part.png", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let ok = std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-f", kind, "-i"]).arg(path).args(["-frames:v", "1"]).arg(&tmp).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok || std::fs::rename(&tmp, &out).is_err() { let _ = std::fs::remove_file(&tmp); return None; }
    read(&out)
}

/// the picture `w` x `h`, cropped to fill, in the buffers' order (B, G, R, A)
/// `render` for a screen-sized picture, one at a time. A wallpaper is read whole before it's cut
/// to the screen (a 24 MP photo is 96 MB, whatever the screen), and at the start the screen's
/// wallpaper, the glass's copy of it and the lock screen's were all read at once, each on its own
/// thread: three whole photos in memory for a moment, a peak of 190 MB on a full-HD screen. In
/// turn, the peak is one photo
pub fn render_big(path: &PathBuf, w: u32, h: u32) -> Option<Vec<u8>> {
    let _turn = turn();
    render(path, w, h)
}

/// the turn itself, for more than one reading in a row (a wallpaper change reads the new picture,
/// the one it fades from, and makes the glass's copy: `render`, not `render_big`, while it's held)
/// Held by one thread at a time; a thread that holds it already gets an empty one (a reading
/// inside a reading: `decode` takes the turn itself for a big picture)
pub fn turn() -> Turn {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if HELD.with(|h| h.get()) { return Turn(None); }
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    HELD.with(|h| h.set(true));
    Turn(Some(g))
}

/// `f` without waiting for the turn: for the picker's cards, which count what they read themselves
/// (wallthumb). They stood in one line with the desktop's own picture, each waiting for the other (#83)
pub fn aside<R>(f: impl FnOnce() -> R) -> R {
    let was = HELD.with(|h| h.replace(true));
    let r = f();
    HELD.with(|h| h.set(was));
    r
}

/// about how much memory reading a picture for `w` x `h` takes, from the start of its file
pub fn takes(p: &std::path::Path, w: u32, h: u32) -> u64 {
    use std::io::Read;
    let mut b = Vec::new();
    let len = std::fs::metadata(p).map_or(0, |m| m.len());
    let _ = std::fs::File::open(p).and_then(|f| f.take(128 << 10).read_to_end(&mut b));
    let all = pic_size(p).map(|(w, h)| w as u64 * h as u64);
    len + match all {
        // (a PNG is read whole, 4 bytes a pixel; one with 16 bits a colour takes twice that beside it)
        Some(n) if b.starts_with(&[0x89, b'P', b'N', b'G']) => n * if b.get(24) == Some(&16) { 12 } else { 5 },
        Some(n) if b.starts_with(&[0xFF, 0xD8]) => {
            let (sw, sh) = size_of(&b).unwrap_or((w, h));
            let s = [8u64, 4, 2].into_iter().find(|&s| sw as u64 / s >= w as u64 && sh as u64 / s >= h as u64).unwrap_or(1);
            n / (s * s) * 8 + if progressive(&b) { n * 6 } else { 0 }
        }
        // (the other kinds: made a PNG by ffmpeg first)
        Some(n) => n * 6,
        None => 100 << 20,
    }
}
/// a JPEG sent in several passes: all of it is in memory till the last one
fn progressive(b: &[u8]) -> bool {
    let mut i = 2;
    while i + 4 < b.len() && b[i] == 0xFF {
        if (0xC0..=0xCF).contains(&b[i + 1]) && ![0xC4, 0xC8, 0xCC].contains(&b[i + 1]) { return b[i + 1] == 0xC2; }
        i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
    }
    // (its header is longer than what was looked at: the larger guess)
    true
}

// ── the screens' pictures while the picker is open ──

/// a picture at a screen's size, as it's shown (B, G, R, A). Shared: what's on, what it fades from
/// and what's kept are one copy
pub type Frame = std::sync::Arc<Vec<u8>>;
/// what the kept ones may take together (four of a 4K screen's), and how many they are at most
const KEEP: usize = 136 << 20;
const KEEP_N: usize = 8;
struct Seen { path: PathBuf, stamp: Option<crate::wallthumb::Stamp>, size: (u32, u32), px: Frame }
/// the last pictures the desktop showed, the newest last, while the picker's open: going back to
/// one, and the one a change starts from, aren't read again (#83). None: the picker's closed
static SEEN: std::sync::Mutex<Option<Vec<Seen>>> = std::sync::Mutex::new(None);
fn seen<R>(f: impl FnOnce(&mut Option<Vec<Seen>>) -> R) -> R { f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner())) }
/// kept from now on, or (`false`) all let go
pub fn keep_seen(on: bool) { let old = seen(|s| if on { s.get_or_insert_with(Vec::new); None } else { s.take() }); drop(old); }
pub fn keeping() -> bool { seen(|s| s.is_some()) }
/// a kept one, if the file is still what it was read from
pub fn seen_at(path: &std::path::Path, size: (u32, u32)) -> Option<Frame> {
    let stamp = crate::wallthumb::Stamp::of(path);
    seen(|s| {
        let s = s.as_mut()?;
        let e = s.remove(s.iter().position(|e| e.size == size && e.path == path)?);
        if e.stamp != stamp { return None; }
        let px = e.px.clone();
        s.push(e);
        Some(px)
    })
}
/// a kept one of any size (Liquid glass's copy is made from it)
pub fn seen_any(path: &std::path::Path) -> Option<(Frame, (u32, u32))> { seen(|s| s.as_ref()?.iter().rev().find(|e| e.path == path).map(|e| (e.px.clone(), e.size))) }
fn see(path: &std::path::Path, stamp: Option<crate::wallthumb::Stamp>, size: (u32, u32), px: &Frame) {
    seen(|s| {
        let Some(s) = s.as_mut() else { return };
        s.retain(|e| e.size != size || e.path != path);
        s.push(Seen { path: path.to_path_buf(), stamp, size, px: px.clone() });
        // (the oldest go, by how much they all are)
        let mut all: usize = s.iter().map(|e| e.px.len()).sum();
        while (all > KEEP || s.len() > KEEP_N) && !s.is_empty() { all -= s.remove(0).px.len(); }
    });
}
/// how many of a screen this size may be kept
pub fn seen_room((w, h): (u32, u32)) -> usize { (KEEP / (w as usize * h as usize * 4).max(1)).min(KEEP_N) }
/// the picture for a screen: a kept one, else read (the turn is the caller's), and kept
pub fn frame(path: &PathBuf, (w, h): (u32, u32)) -> Option<Frame> {
    if let Some(px) = seen_at(path, (w, h)) { return Some(px); }
    let stamp = crate::wallthumb::Stamp::of(path);
    let px = Frame::new(render(path, w, h)?);
    see(path, stamp, (w, h), &px);
    Some(px)
}

/// what each screen last asked for. A reading that waited its turn looks here first: one for a
/// picture nobody waits for any more isn't begun
static WANT: std::sync::Mutex<Vec<(String, PathBuf, (u32, u32))>> = std::sync::Mutex::new(Vec::new());
pub fn want(screen: &str, path: &std::path::Path, size: (u32, u32)) {
    let mut w = WANT.lock().unwrap_or_else(|e| e.into_inner());
    w.retain(|x| x.0 != screen);
    w.push((screen.to_string(), path.to_path_buf(), size));
}
pub fn wanted(screen: &str, path: &std::path::Path, size: (u32, u32)) -> bool { WANT.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|x| x.0 == screen && x.1 == path && x.2 == size) }

thread_local! { static HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// the turn while it's held (let go when dropped)
pub struct Turn(Option<std::sync::MutexGuard<'static, ()>>);
impl Drop for Turn {
    fn drop(&mut self) { if self.0.is_some() { HELD.with(|h| h.set(false)); } }
}

/// What kind of picture a file is, by its first bytes, as the name of the one ffmpeg reader for
/// it; None for anything that isn't a picture. A file was handed to ffmpeg to work out by itself,
/// and the picture a notification or a player names comes from another program: any of ffmpeg's
/// readers could be reached that way (playlists that name other files and addresses, containers,
/// every video format), each one more code for a crafted file to break. Now only a picture is
/// read, by the reader for its kind and no other, and from this computer's files only
pub(crate) fn picture_kind(b: &[u8]) -> Option<&'static str> {
    if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" { return Some("webp_pipe"); }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") { return Some("gif"); }
    if b.starts_with(b"BM") && b.len() >= 26 { return Some("bmp_pipe"); }
    if b.starts_with(&[b'I', b'I', 42, 0]) || b.starts_with(&[b'M', b'M', 0, 42]) { return Some("tiff_pipe"); }
    if b.starts_with(&[0xFF, 0x0A]) || b.starts_with(&[0, 0, 0, 0x0C, b'J', b'X', b'L', b' ']) { return Some("jpegxl_pipe"); }
    if b.starts_with(b"qoif") { return Some("qoi_pipe"); }
    // (AVIF and HEIC: a still picture in an ISO container, read by the mov reader)
    if b.len() >= 12 && &b[4..8] == b"ftyp" && [&b"avif"[..], b"avis", b"heic", b"heix", b"mif1", b"msf1"].contains(&&b[8..12]) { return Some("mov"); }
    None
}

/// `picture_kind`, PNG and JPEG too (a picture from the web handed to ffmpeg to make a small one of)
pub(crate) fn picture_kind_any(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) { return Some("png_pipe"); }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) { return Some("jpeg_pipe"); }
    picture_kind(b)
}

/// a picture too large to read whole: over 120 megapixels (480 MB once read), or a side past
/// 32768. A small file can claim any size (a 60000 x 60000 PNG of one colour is a few kilobytes
/// and 14 GB read): one named by a notification took the shell down with it
pub(crate) fn too_big(bytes: &[u8]) -> bool {
    size_of(bytes).is_some_and(|(w, h)| w > 32768 || h > 32768 || w as u64 * h as u64 > 120_000_000)
}

/// a picture's size, from the start of its file (more of it when a long header comes first)
pub fn pic_size(p: &std::path::Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut b = Vec::new();
    f.by_ref().take(128 << 10).read_to_end(&mut b).ok()?;
    size_of(&b).or_else(|| webp_size(&b)).or_else(|| { f.take(16 << 20).read_to_end(&mut b).ok()?; size_of(&b) })
}
/// a WebP's (each of its three kinds says it in its own place)
fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 30 || &b[..4] != b"RIFF" || &b[8..12] != b"WEBP" { return None; }
    let n = |i: usize| b[i] as u32 | (b[i + 1] as u32) << 8 | (b[i + 2] as u32) << 16;
    match &b[12..16] {
        b"VP8X" => Some((n(24) + 1, n(27) + 1)),
        b"VP8L" => { let v = n(21) | (b[24] as u32) << 24; Some(((v & 0x3fff) + 1, (v >> 14 & 0x3fff) + 1)) }
        b"VP8 " => Some((n(26) & 0x3fff, n(27) >> 8 & 0x3fff)),
        _ => None,
    }
}

/// a picture's size from its first bytes (PNG's header, a JPEG's frame), None for anything else
fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) && bytes.len() >= 24 {
        return Some((u32::from_be_bytes(bytes[16..20].try_into().ok()?), u32::from_be_bytes(bytes[20..24].try_into().ok()?)));
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) { return None; }
    let mut i = 2;
    while i + 9 < bytes.len() {
        if bytes[i] != 0xFF { return None; }
        let m = bytes[i + 1];
        if m == 0xFF { i += 1; continue; }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        // (SOF0..SOF15 but DHT, JPG and DAC: the frame, its height then its width)
        if (0xC0..=0xCF).contains(&m) && ![0xC4, 0xC8, 0xCC].contains(&m) {
            return Some((u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32, u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32));
        }
        i += 2 + len;
    }
    None
}

/// Big pictures (over 8 megapixels, or of a kind whose size isn't known here) are read one at a
/// time, whoever reads them: the screen's wallpaper, the glass's copy, the workspace effect's,
/// the welcome tour's backdrop and a photo widget each read the same photo, at the same moment at
/// the start or on a change, and a progressive JPEG costs its whole size to read however small
/// it's wanted (86 MB for a 28-megapixel one): four of them at once was a peak of 260 MB
fn big(bytes: &[u8]) -> bool { size_of(bytes).is_none_or(|(w, h)| w as u64 * h as u64 > 8_000_000) }

/// A JPEG read at the smallest of its built-in scales (1/8, 1/4, 1/2, whole) that still covers
/// `w` x `h` on both sides, as RGBA: a 6000 x 4000 photo for a 1920 x 1080 screen is read as
/// 3000 x 2000 (24 MB, not 96), for a thumbnail as 750 x 500. Never smaller than what's shown, so the
/// picture is only ever scaled down after, as before. None: not a JPEG this decoder reads (CMYK,
/// broken), or no scale is saved: the whole reading does it then
fn decode_scaled(bytes: &[u8], w: u32, h: u32) -> Option<Pixmap> {
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    d.read_info().ok()?;
    let info = d.info()?;
    let (sw, sh) = (info.width as u32, info.height as u32);
    // (the cover crop shows a w x h window of the picture scaled by k = max(w/sw, h/sh): any read
    // whose two sides are both at least w and h covers it without being enlarged)
    let s = [8u32, 4, 2].into_iter().find(|&s| sw.div_ceil(s) >= w.max(1) && sh.div_ceil(s) >= h.max(1))?;
    let (ow, oh) = d.scale(sw.div_ceil(s).min(u16::MAX as u32) as u16, sh.div_ceil(s).min(u16::MAX as u32) as u16).ok()?;
    if (ow as u32) < w || (oh as u32) < h { return None; }
    let px = d.decode().ok()?;
    let info = d.info()?;
    let (ow, oh) = (info.width as u32, info.height as u32);
    let n = (ow * oh) as usize;
    let mut out = Vec::with_capacity(n * 4);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 if px.len() >= n * 3 => for c in px.chunks_exact(3).take(n) { out.extend_from_slice(&[c[0], c[1], c[2], 255]); },
        jpeg_decoder::PixelFormat::L8 if px.len() >= n => for &l in px.iter().take(n) { out.extend_from_slice(&[l, l, l, 255]); },
        _ => return None,
    }
    drop(px);
    Pixmap::from_vec(out, IntSize::from_wh(ow, oh)?)
}

/// the picture to be shown at `w` x `h` (cropped to fill, or fitted inside: either way no bigger
/// than that): a JPEG read only as big as that needs, anything else whole
pub fn decode_for(path: &PathBuf, w: u32, h: u32) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) && too_big(&bytes) { return None; }
    let _turn = if big(&bytes) { Some(turn()) } else { None };
    if bytes.starts_with(&[0xFF, 0xD8]) {
        if let Some(p) = decode_scaled(&bytes, w, h) { return Some(p); }
    }
    drop(bytes);
    decode(path)
}

/// `src` drawn over the whole of `out`, a stretch of its rows on each of a few threads: worked out
/// from sixteen of the picture's pixels for every one of the screen's, a 4K screen took seconds on one
pub(crate) fn spread(out: &mut Pixmap, src: &Pixmap, at: Transform) {
    let (w, h) = (out.width(), out.height());
    let n = if (w as u64 * h as u64) < 512 * 512 { 1 } else { crate::lock::hands() as u32 };
    let rows = h.div_ceil(n).max(1);
    let one = |band: &mut [u8], y: u32| {
        let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(band, w, (band.len() / (w as usize * 4)) as u32) else { return };
        pm.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, at.post_translate(0.0, -(y as f32)), None);
    };
    let one = &one;
    std::thread::scope(|sc| for (i, band) in out.data_mut().chunks_mut((rows * w * 4) as usize).enumerate() {
        if n == 1 { one(band, 0) } else { sc.spawn(move || one(band, i as u32 * rows)); }
    });
}

pub fn render(path: &PathBuf, w: u32, h: u32) -> Option<Vec<u8>> {
    let src = decode_for(path, w, h)?;
    let mut out = Pixmap::new(w, h)?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    spread(&mut out, &src, Transform::from_row(k, 0.0, 0.0, k, dx, dy));
    drop(src);
    let mut v = out.take();
    for px in v.chunks_exact_mut(4) { px.swap(0, 2); }
    Some(v)
}

/// a picture whole (a very big one smaller), blue first as the screen's own (clipkeep.rs reads it)
pub fn whole(path: &PathBuf) -> Option<Pixmap> {
    let mut px = decode_for(path, 3840, 3840)?;
    for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
    Some(px)
}

/// a picture in its own shape, at most `w` by `h` (never bigger than it is), blue first
pub fn fitted(path: &PathBuf, w: u32, h: u32) -> Option<Pixmap> {
    let src = decode_for(path, w, h)?;
    let k = (w as f32 / src.width() as f32).min(h as f32 / src.height() as f32).min(1.0);
    let (ow, oh) = (((src.width() as f32 * k).round() as u32).max(1), ((src.height() as f32 * k).round() as u32).max(1));
    let mut out = if k < 1.0 {
        let mut o = Pixmap::new(ow, oh)?;
        o.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(ow as f32 / src.width() as f32, oh as f32 / src.height() as f32), None);
        o
    } else { src };
    for p in out.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
    Some(out)
}

/// a picture drawn small (`w` x `h`, cropped to fill): the blurred washes are these drawn big
pub fn render_pixmap(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    Some(out)
}

// ── one wallpaper giving way to the next (Settings → Wallpaper → Transition) ──

/// the transitions there are (wallpaper.transition; "random", as it comes, goes through all of
/// them in a shuffled order). The live wallpapers have the same ones (livegpu.rs)
pub const TRANSITIONS: &[&str] = &["fade", "slide", "wipe", "grow", "shuffle", "diagonal", "curtain", "blinds", "slices", "sweep", "drops", "waves", "dissolve"];

/// is there one at all (off, or with animations off, there isn't)
pub fn transition_on(v: &serde_json::Value) -> bool { crate::draw::animations_on() && v["wallpaper"]["transition"].as_str() != Some("none") }

/// the transition to `what` and how long it takes, None with it (or animations) off. Shuffled:
/// each comes once before any comes again, never the same twice in a row, and the screens
/// changing to one wallpaper together all do it the same way
pub fn transition(v: &serde_json::Value, what: &str) -> Option<(&'static str, f32)> {
    if !transition_on(v) { return None; }
    let w = &v["wallpaper"];
    let ms = w["transitionMs"].as_f64().unwrap_or(700.0).clamp(100.0, 5000.0) as f32;
    let kind = match w["transition"].as_str().unwrap_or("random") {
        // (shapes sweeping over the whole screen are what Reduce motion is there to stop)
        "random" if crate::draw::reduced_motion() => "fade",
        "random" => {
            static DECK: std::sync::Mutex<Option<Deck>> = std::sync::Mutex::new(None);
            let mut d = DECK.lock().unwrap_or_else(|e| e.into_inner());
            d.get_or_insert_with(Deck::new).deal(what, std::time::Instant::now())
        }
        k => TRANSITIONS.iter().copied().find(|t| *t == k).unwrap_or("fade"),
    };
    Some((kind, ms))
}

/// the shuffled transitions still to come, and the last one dealt: what it was for, and when
struct Deck { left: Vec<&'static str>, last: Option<(&'static str, String, std::time::Instant)>, seed: u64 }
impl Deck {
    fn new() -> Deck {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Deck { left: Vec::new(), last: None, seed }
    }
    fn roll(&mut self) -> usize {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 8) as usize
    }
    fn deal(&mut self, what: &str, now: std::time::Instant) -> &'static str {
        // (the other screens, a moment later: a big picture takes a while to read)
        if let Some((k, _, _)) = self.last.as_ref().filter(|l| l.1 == what && now.duration_since(l.2).as_secs_f32() < 4.0) { return k; }
        if self.left.is_empty() {
            self.left = TRANSITIONS.to_vec();
            for i in (1..self.left.len()).rev() { let j = self.roll() % (i + 1); self.left.swap(i, j); }
            // (the next one dealt is the last of them: not the one just seen)
            let n = self.left.len();
            if n > 1 && self.last.as_ref().is_some_and(|l| l.0 == self.left[n - 1]) { self.left.swap(0, n - 1); }
        }
        let k = self.left.pop().unwrap_or("fade");
        self.last = Some((k, what.to_string(), now));
        k
    }
}

/// how soft the edge of a transition with a shape of its own is, None for those drawn another way
/// (fade, slide, wipe, grow, shuffle: blend_rows)
fn soft(kind: &str) -> Option<f32> {
    Some(match kind { "diagonal" => 0.2, "curtain" => 0.12, "blinds" => 0.08, "slices" => 0.05, "sweep" => 0.05, "drops" => 0.05, "waves" => 0.06, "dissolve" => 0.16, _ => return None })
}

/// where drops fall: across, down (shares of the screen), and when
const DROPS: [(f32, f32, f32); 7] = [(0.22, 0.30, 0.0), (0.74, 0.62, 0.08), (0.48, 0.86, 0.17), (0.88, 0.14, 0.24), (0.08, 0.80, 0.30), (0.52, 0.22, 0.36), (0.97, 0.93, 0.42)];

/// a number from 0 to 1 for a corner of the dissolve's grid
fn speck(x: i32, y: i32) -> f32 {
    let mut z = (x as u32 as u64 | (y as u32 as u64) << 32).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z ^= z >> 29; z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9); z ^= z >> 32;
    (z & 0xffff) as f32 / 65535.0
}
fn cloud(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let (i, j) = (i as i32, j as i32);
    let (a, b) = (speck(i, j) * (1.0 - u) + speck(i + 1, j) * u, speck(i, j + 1) * (1.0 - u) + speck(i + 1, j + 1) * u);
    a * (1.0 - v) + b * v
}

/// when the new one gets to a place (`u` across, `v` down, 0 to 1; `asp`: how much wider than tall
/// the screen is), 0 first to 1 last. The live wallpapers' shader has the same (livegpu.rs)
fn turn_at(kind: &str, u: f32, v: f32, asp: f32) -> f32 {
    let d = match kind {
        // corner to corner
        "diagonal" => (u + v) * 0.5,
        // opening from the middle
        "curtain" => (u - 0.5).abs() * 2.0,
        // slats across the screen, each opening a little after the one before it
        "blinds" => { let q = u * 12.0; let i = q.floor().min(11.0); (q - i) * 0.5 + i / 11.0 * 0.5 }
        // leaning slices as the picker's, falling and rising in turn
        "slices" => {
            let q = (u * asp + (v - 0.5) * 0.35 + 0.175) / (asp + 0.35) * 9.0;
            let i = q.floor().clamp(0.0, 8.0);
            (if i as i32 % 2 == 0 { v } else { 1.0 - v }) * 0.6 + i / 8.0 * 0.4
        }
        // a clock's hand, once round from the top
        "sweep" => { let a = ((u - 0.5) * asp).atan2(0.5 - v) / std::f32::consts::TAU; if a < 0.0 { a + 1.0 } else { a } }
        // drops falling here and there, each spreading
        "drops" => {
            let big = asp.max(1.0);
            DROPS.iter().map(|&(x, y, at)| { let (dx, dy) = ((u - x) * asp / big, (v - y) / big); at + (dx * dx + dy * dy).sqrt() * 1.6 }).fold(9.0, f32::min) / (0.42 + 0.30 * asp.min(1.0 / asp))
        }
        // water rising
        "waves" => { let (x, y) = (u * asp, 1.0 - v); (y + 0.055 * (x * 6.0 + y * 4.0).sin() + 0.025 * (x * 13.0 + 2.0).sin() + 0.08) / 1.16 }
        // clouds of it, here and there
        "dissolve" => { let (x, y) = (u * asp, v); (cloud(x * 6.0, y * 6.0) * 0.7 + cloud(x * 19.0 + 40.0, y * 19.0) * 0.3 - 0.12) / 0.76 }
        _ => 0.0,
    };
    d.clamp(0.0, 1.0)
}

/// the steps a place's turn is counted in
const STEPS: usize = 4096;
/// every pixel's turn for a transition with a shape of its own (nothing for the others): worked
/// out once for the change, looked up in each of its pictures
pub fn turns(kind: &str, w: usize, h: usize) -> Vec<u16> {
    if soft(kind).is_none() || w == 0 || h == 0 { return Vec::new(); }
    let asp = w as f32 / h as f32;
    let mut out = vec![0u16; w * h];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8);
    // (the ones with no hard edge in them that take the longest: four pixels at a time, nobody sees)
    let by = if matches!(kind, "sweep" | "drops" | "waves" | "dissolve") { 2 } else { 1 };
    let rows = h.div_ceil(threads).max(1).next_multiple_of(2);
    std::thread::scope(|sc| {
        for (i, part) in out.chunks_mut(rows * w).enumerate() {
            sc.spawn(move || for (r, two) in part.chunks_mut(w * by).enumerate() {
                let v = ((i * rows + r * by) as f32 + 0.5) / h as f32;
                let (row, under) = two.split_at_mut(w);
                for (x, o) in row.chunks_mut(by).enumerate() { o.fill((turn_at(kind, ((x * by) as f32 + 0.5) / w as f32, v, asp) * (STEPS - 1) as f32) as u16); }
                if !under.is_empty() { under.copy_from_slice(row); }
            });
        }
    });
    out
}

/// slow, fast, slow
fn ease(t: f32) -> f32 { if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 } }

/// `a` towards `b` by `k` 256ths
#[inline]
fn mix(dst: &mut [u8], a: &[u8], b: &[u8], k: u32) {
    let j = 256 - k;
    for ((d, x), y) in dst.iter_mut().zip(a).zip(b) { *d = ((*x as u32 * j + *y as u32 * k) >> 8) as u8; }
}

/// rows `y0..` of a frame of the change (`dst`: those rows of it), `t` from 0 to 1
/// (`map`: each pixel's turn, `lut`: how far in each turn is now; both empty for the ones without)
#[allow(clippy::too_many_arguments)]
fn blend_rows(kind: &str, t: f32, old: &[u8], new: &[u8], dst: &mut [u8], w: usize, h: usize, y0: usize, map: &[u16], lut: &[u16]) {
    let stride = w * 4;
    for (r, row) in dst.chunks_exact_mut(stride).enumerate() {
        let y = y0 + r;
        let (o, n) = (&old[y * stride..(y + 1) * stride], &new[y * stride..(y + 1) * stride]);
        // (a shape of its own: pixels all in or not in yet copied, a run of them at a time)
        if !lut.is_empty() {
            let m = &map[y * w..(y + 1) * w];
            let mut x = 0;
            while x < w {
                let k = lut[m[x] as usize & (STEPS - 1)];
                if k == 0 || k == 256 {
                    let from = x;
                    while x < w && lut[m[x] as usize & (STEPS - 1)] == k { x += 1; }
                    row[from * 4..x * 4].copy_from_slice(&if k == 0 { o } else { n }[from * 4..x * 4]);
                } else { mix(&mut row[x * 4..x * 4 + 4], &o[x * 4..x * 4 + 4], &n[x * 4..x * 4 + 4], k as u32); x += 1; }
            }
            continue;
        }
        match kind {
            // the new one comes in from the right, pushing the old one out
            "slide" => {
                let off = ((ease(t) * w as f32).round() as usize).min(w) * 4;
                row[..stride - off].copy_from_slice(&o[off..]);
                row[stride - off..].copy_from_slice(&n[..off]);
            }
            // a soft edge crossing from the left, the new one behind it
            "wipe" => {
                let f = (w as f32 * 0.22).max(8.0);
                let e = ease(t) * (w as f32 + f);
                let (x0, x1) = (((e - f).max(0.0) as usize).min(w), (e.max(0.0).ceil() as usize).min(w));
                row[..x0 * 4].copy_from_slice(&n[..x0 * 4]);
                row[x1 * 4..].copy_from_slice(&o[x1 * 4..]);
                for x in x0..x1 {
                    let k = (((e - x as f32) / f).clamp(0.0, 1.0) * 256.0) as u32;
                    mix(&mut row[x * 4..x * 4 + 4], &o[x * 4..x * 4 + 4], &n[x * 4..x * 4 + 4], k);
                }
            }
            // a circle of the new one growing from the middle, soft at its rim
            "grow" => {
                let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
                let f = (w.min(h) as f32 * 0.16).max(8.0);
                let big = ease(t) * ((cx * cx + cy * cy).sqrt() + f);
                let dy = y as f32 + 0.5 - cy;
                let half = |rad: f32| if rad > dy.abs() { (rad * rad - dy * dy).sqrt() } else { 0.0 };
                let (ho, hi) = (half(big), half(big - f));
                let px = |v: f32| (v.max(0.0) as usize).min(w);
                let (a, b, c, d) = (px(cx - ho), px(cx - hi), px(cx + hi), px((cx + ho).ceil()));
                let (b, c) = (b.max(a), c.max(b.max(a)));
                let d = d.max(c);
                row[..a * 4].copy_from_slice(&o[..a * 4]);
                row[b * 4..c * 4].copy_from_slice(&n[b * 4..c * 4]);
                row[d * 4..].copy_from_slice(&o[d * 4..]);
                for x in (a..b).chain(c..d) {
                    let dx = x as f32 + 0.5 - cx;
                    let k = (((big - (dx * dx + dy * dy).sqrt()) / f).clamp(0.0, 1.0) * 256.0) as u32;
                    mix(&mut row[x * 4..x * 4 + 4], &o[x * 4..x * 4 + 4], &n[x * 4..x * 4 + 4], k);
                }
            }
            // tiles turning over one by one, in a shuffled order (each fades quickly in its turn)
            "shuffle" => {
                let cols = 16usize;
                let side = w.div_ceil(cols).max(1);
                let ty = y / side;
                for (tx, x0) in (0..w).step_by(side).enumerate() {
                    let x1 = (x0 + side).min(w);
                    // (the tile's turn: a fixed shuffle of all of them, so each comes once)
                    let mut z = ((ty * cols + tx) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    z ^= z >> 29; z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9); z ^= z >> 32;
                    let turn = (z % 1000) as f32 / 1000.0 * 0.7;
                    let k = ((t - turn) / 0.3).clamp(0.0, 1.0);
                    let k = (k * k * (3.0 - 2.0 * k) * 256.0) as u32;
                    let (a, b) = (x0 * 4, x1 * 4);
                    match k { 0 => row[a..b].copy_from_slice(&o[a..b]), 256 => row[a..b].copy_from_slice(&n[a..b]), _ => mix(&mut row[a..b], &o[a..b], &n[a..b], k) }
                }
            }
            // one fading into the other
            _ => mix(row, o, n, ((t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0) * 256.0) as u32),
        }
    }
}

/// a frame of the change from `old` to `new` (each `w` x `h`, four bytes a pixel) into `out`, `t`
/// from 0 to 1 (`map`: what `turns` made for it). On a few threads: a 4K frame is 33 MB to go through
#[allow(clippy::too_many_arguments)]
pub fn blend(kind: &str, t: f32, old: &[u8], new: &[u8], out: &mut [u8], w: usize, h: usize, map: &[u16]) {
    let stride = w * 4;
    let lut: Vec<u16> = match soft(kind).filter(|_| map.len() >= w * h) {
        Some(f) => { let e = ease(t.clamp(0.0, 1.0)) * (1.0 + f); (0..STEPS).map(|i| (((e - i as f32 / (STEPS - 1) as f32) / f).clamp(0.0, 1.0) * 256.0).round() as u16).collect() }
        None => Vec::new(),
    };
    let lut = &lut[..];
    if stride == 0 || old.len() < stride * h || new.len() < stride * h || out.len() < stride * h { return; }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, part) in out[..stride * h].chunks_mut(rows * stride).enumerate() {
            sc.spawn(move || blend_rows(kind, t, old, new, part, w, h, i * rows, map, lut));
        }
    });
}

#[cfg(test)]
mod try_test {
    use super::*;
    /// one tried from the picker is what its screen shows, on that screen alone, till it's let go
    #[test]
    fn a_wallpaper_tried_is_shown_and_gone_again() {
        let dir = std::env::temp_dir().join(format!("monolith-try-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (pic, vid) = (dir.join("a.jpg"), dir.join("b.mp4"));
        std::fs::write(&vid, b"x").unwrap();
        assert!(try_on(Some(("TRY-1", &pic))) && !try_on(Some(("TRY-1", &pic))) && trying());
        assert_eq!((path_for("TRY-1"), live_for("TRY-1"), tried("TRY-2")), (Some(pic.clone()), None, None));
        assert!(try_on(Some(("TRY-1", &vid))));
        assert_eq!(live_for("TRY-1"), Some(vid));
        assert!(try_on(None) && !try_on(None) && !trying());
        assert_eq!(tried("TRY-1"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_webp_says_its_size() {
        let head = |kind: &[u8; 4], rest: &[u8]| { let mut b = b"RIFF\0\0\0\0WEBP".to_vec(); b.extend(kind); b.extend([0; 4]); b.extend(rest); b.resize(40, 0); b };
        assert_eq!(webp_size(&head(b"VP8X", &[0, 0, 0, 0, 0xff, 0x0e, 0, 0x6f, 0x08, 0])), Some((3840, 2160)));
        let v: u32 = 1919 | 1079 << 14;
        let mut l = vec![0x2f]; l.extend(v.to_le_bytes());
        assert_eq!(webp_size(&head(b"VP8L", &l)), Some((1920, 1080)));
        assert_eq!(webp_size(&head(b"VP8 ", &[0, 0, 0, 0x9d, 0x01, 0x2a, 0x00, 0x05, 0xd0, 0x02])), Some((1280, 720)));
        assert_eq!(webp_size(b"no"), None);
    }
}

#[cfg(test)]
mod scene_temp_test {
    use super::*;
    /// a player's folder is known by its name, one a gone shell left is cleared, no other is touched
    #[test]
    fn only_what_a_gone_shell_left_is_cleared() {
        assert_eq!(scene_temp_pid("monolith-wpe-4321-7"), Some(4321));
        for n in ["monolith-wpe-", "monolith-wpe-4321", "monolith-wpe-1-7", "monolith-wpe--5-7", "monolith-wpe-4321-7x", "other-4321-7"] { assert_eq!(scene_temp_pid(n), None, "{n}"); }
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        let old = std::env::temp_dir().join(format!("monolith-wpe-{}-1", gone.id()));
        gone.wait().unwrap();
        std::fs::create_dir_all(old.join("Dictionaries")).unwrap();
        let mine = scene_temp(990_001).unwrap();
        assert!(!old.exists() && mine.is_dir() && scene_temp(990_001).is_none());
        let next = scene_temp(990_002).unwrap();
        assert!(mine.is_dir());
        for d in [mine, next] { std::fs::remove_dir(d).unwrap(); }
    }
}

#[cfg(test)]
mod live_test {
    /// grey stays grey, black and white land on black and white, a strong red is red; odd sizes
    /// stay inside the picture; and how long a 1440p picture takes is said (cargo test -- --nocapture)
    #[test]
    fn nv12_colours() {
        let one = |y: u8, u: u8, v: u8| { let mut o = [0u8; 16]; super::nv12_to_bgrx(&[y, y, y, y, u, v], &mut o, 2, 2); [o[2], o[1], o[0]] };
        assert_eq!(one(16, 128, 128), [0, 0, 0]);
        let w = one(235, 128, 128); assert!(w.iter().all(|c| *c >= 254), "{w:?}");
        let g = one(126, 128, 128); assert!(g[0] == g[1] && g[1] == g[2] && (126..=130).contains(&g[0]), "{g:?}");
        let r = one(63, 102, 240); assert!(r[0] > 240 && r[1] < 12 && r[2] < 12, "{r:?}");
        for (w, h) in [(5usize, 3usize), (1, 1), (64, 37)] {
            let src = vec![90u8; w * h + w.div_ceil(2) * 2 * h.div_ceil(2)];
            let mut out = vec![0u8; w * h * 4];
            super::nv12_to_bgrx(&src, &mut out, w, h);
            assert!(out.chunks_exact(4).all(|p| p[3] == 255));
        }
        let (w, h) = (2560usize, 1440usize);
        let src: Vec<u8> = (0..w * h * 3 / 2).map(|i| (i * 7 % 251) as u8).collect();
        let mut out = vec![0u8; w * h * 4];
        let t = std::time::Instant::now();
        for _ in 0..20 { super::nv12_to_bgrx(&src, &mut out, w, h); }
        eprintln!("nv12 to bgrx 2560x1440: {:.2} ms a picture", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
    }
}

#[cfg(test)]
mod live_args_test {
    use super::*;
    /// every way it can play, run for real (ffmpeg, VA-API where there is one): pictures of the
    /// right size come out. The sound goes nowhere (the null output) instead of the speakers
    #[test]
    #[ignore]
    fn plays() {
        let dir = std::env::temp_dir().join(format!("monolith-live-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("v.mp4");
        assert!(std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x800:rate=60", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "3", "-pix_fmt", "yuv420p", "-shortest"]).arg(&src).status().unwrap().success());
        assert!(has_audio(&src));
        for fit in ["fill", "fit", "stretch"] {
            for (q, speed, fps) in [("full", 100.0, 30.0), ("medium", 150.0, 0.0), ("low", 50.0, 24.0)] {
                let v = serde_json::json!({"wallpaper": {"liveFit": fit, "liveQuality": q, "liveSpeed": speed, "liveFps": fps, "liveSound": true, "liveVolume": 40}});
                let cfg = LiveCfg::from(&v, true);
                let (w, h) = cfg.pic(2560, 1440);
                let rate = cfg.rate(live_rate(&src));
                for gpu in [true, false] {
                    let mut a: Vec<String> = live_args(&src, w, h, rate, gpu, &cfg, true).into_iter().map(|x| x.to_string_lossy().to_string()).collect();
                    let k = a.iter().position(|x| x == "pulse").unwrap();
                    a[k] = "null".into();
                    a.truncate(k + 1);
                    a.push("-".into());
                    let out = std::process::Command::new("timeout").arg("4").arg("ffmpeg").args(&a).output().unwrap();
                    let frame = (w as usize * h as usize) * 3 / 2;
                    let n = out.stdout.len() / frame;
                    eprintln!("{fit} {q} speed {speed} fps {fps} gpu {gpu}: {w}x{h} @ {rate}: {n} pictures {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or(""));
                    assert!(n >= 10, "{fit} {q} gpu {gpu}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod transition_test {
    /// every transition starts as the old picture and ends as the new one, and never reads or
    /// writes outside the frame on the way (odd sizes too)
    #[test]
    fn starts_old_ends_new() {
        for (w, h) in [(64usize, 36usize), (37, 23), (1, 1), (5, 300)] {
            let old: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
            let new: Vec<u8> = (0..w * h * 4).map(|i| 255 - (i % 239) as u8).collect();
            for kind in super::TRANSITIONS {
                let map = super::turns(kind, w, h);
                assert_eq!(map.is_empty(), super::soft(kind).is_none(), "{kind}");
                let mut out = vec![0u8; w * h * 4];
                super::blend(kind, 0.0, &old, &new, &mut out, w, h, &map);
                assert_eq!(out, old, "{kind} {w}x{h} at 0");
                super::blend(kind, 1.0, &old, &new, &mut out, w, h, &map);
                assert_eq!(out, new, "{kind} {w}x{h} at 1");
                for t in [0.1, 0.33, 0.5, 0.77, 0.95] { super::blend(kind, t, &old, &new, &mut out, w, h, &map); }
            }
        }
    }
    /// shuffled: all of them before one comes again, never the same twice in a row; the screens
    /// changing to one wallpaper together get the same
    #[test]
    fn shuffled_goes_through_them_all() {
        let mut d = super::Deck::new();
        let now = std::time::Instant::now();
        let mut last = "";
        for round in 0..40 {
            let mut seen = std::collections::HashSet::new();
            for i in 0..super::TRANSITIONS.len() {
                let what = format!("{round}-{i}");
                let k = d.deal(&what, now);
                assert_ne!(k, last, "the same one twice");
                assert!(seen.insert(k), "{k} again before the rest");
                assert_eq!(d.deal(&what, now), k, "another screen");
                last = k;
            }
        }
        // (the same wallpaper put on again later: a new one)
        assert_ne!(d.deal("39-12", now + std::time::Duration::from_secs(9)), last);
    }
    /// each shape uses the whole time: some of it in early, some late, and moving all along
    #[test]
    fn shapes_fill_the_whole_time() {
        for (w, h) in [(640usize, 360usize), (360, 640), (860, 360)] {
            for kind in super::TRANSITIONS.iter().filter(|k| super::soft(k).is_some()) {
                let mut m = super::turns(kind, w, h);
                m.sort_unstable();
                let at = |p: f32| m[((m.len() - 1) as f32 * p) as usize] as f32 / (super::STEPS - 1) as f32;
                eprintln!("{kind} {w}x{h}: {:.2} {:.2} {:.2} {:.2} {:.2}", at(0.0), at(0.1), at(0.5), at(0.9), at(1.0));
                assert!(at(0.0) < 0.08 && at(1.0) > 0.9, "{kind} {w}x{h}");
                assert!(at(0.98) < 1.0 && at(0.02) >= 0.0 && at(0.04) > 0.0, "{kind} {w}x{h}: a lot of it at once");
                assert!((0.25..0.75).contains(&at(0.5)), "{kind} {w}x{h}");
            }
        }
    }
    /// how long a picture of each takes at 2560x1440 (cargo test -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn transition_speed() {
        let (w, h) = (2560usize, 1440usize);
        let (old, new) = (vec![40u8; w * h * 4], vec![200u8; w * h * 4]);
        let mut out = vec![0u8; w * h * 4];
        for kind in super::TRANSITIONS {
            let a = std::time::Instant::now();
            let map = super::turns(kind, w, h);
            let made = a.elapsed();
            let a = std::time::Instant::now();
            for i in 0..40 { super::blend(kind, i as f32 / 39.0, &old, &new, &mut out, w, h, &map); }
            eprintln!("{kind:9} its map {:5.1} ms, {:4.2} ms a picture", made.as_secs_f32() * 1000.0, a.elapsed().as_secs_f32() * 25.0);
        }
    }
    /// pictures of each on its way, to look at (MONOLITH_TRANS_OUT=a folder)
    #[test]
    #[ignore]
    fn transition_pictures() {
        let Some(dir) = std::env::var_os("MONOLITH_TRANS_OUT") else { return };
        let (w, h) = (320usize, 180usize);
        let paint = |c: [u8; 3]| (0..w * h).flat_map(|i| { let k = 0.6 + 0.4 * ((i / w) as f32 / h as f32); [(c[2] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[0] as f32 * k) as u8, 255] }).collect::<Vec<u8>>();
        let (old, new) = (paint([40, 60, 110]), paint([250, 170, 90]));
        for kind in super::TRANSITIONS {
            let map = super::turns(kind, w, h);
            for (i, t) in [0.3f32, 0.42, 0.5, 0.58, 0.7].iter().enumerate() {
                let mut out = vec![0u8; w * h * 4];
                super::blend(kind, *t, &old, &new, &mut out, w, h, &map);
                for p in out.chunks_exact_mut(4) { p.swap(0, 2); }
                let pm = tiny_skia::Pixmap::from_vec(out, tiny_skia::IntSize::from_wh(w as u32, h as u32).unwrap()).unwrap();
                pm.save_png(std::path::Path::new(&dir).join(format!("{kind}-{i}.png"))).unwrap();
            }
        }
    }
}

// ── each live wallpaper's own settings (the picker's gear) ──

/// a wallpaper's key in wallpaper.liveEach
pub fn each_key(p: &std::path::Path) -> String { format!("{:x}", md5::compute(p.to_string_lossy().as_bytes())) }

/// a wallpaper's own settings as they are (fps, quality, fit, speed, sound, volume: only those set)
pub fn each_of(v: &serde_json::Value, p: &std::path::Path) -> serde_json::Value { v["wallpaper"]["liveEach"][each_key(p)].clone() }

/// how a wallpaper plays, as the general settings say it (liveFps, liveQuality, …), its own over them
pub fn live_values(v: &serde_json::Value, p: &std::path::Path) -> serde_json::Value {
    let w = &v["wallpaper"];
    let mut out = serde_json::json!({"liveFps": w["liveFps"], "liveQuality": w["liveQuality"], "liveSpeed": w["liveSpeed"], "liveFit": w["liveFit"], "liveSound": w["liveSound"], "liveVolume": w["liveVolume"]});
    let own = each_of(v, p);
    for (k, to) in [("fps", "liveFps"), ("quality", "liveQuality"), ("speed", "liveSpeed"), ("fit", "liveFit"), ("sound", "liveSound"), ("volume", "liveVolume")] {
        if !own[k].is_null() { out[to] = own[k].clone(); }
    }
    out
}

/// one of a wallpaper's own settings set (None: back to the general one; all None: the entry goes)
pub fn each_write(p: &std::path::Path, field: Option<&str>, val: Option<serde_json::Value>) {
    let mut all = crate::settings::get("wallpaper.liveEach");
    if !all.is_object() { all = serde_json::json!({}); }
    let key = each_key(p);
    if let Some(m) = all.as_object_mut() {
        match field {
            None => { m.remove(&key); }
            Some(f) => {
                let e = m.entry(key.clone()).or_insert_with(|| serde_json::json!({}));
                if !e.is_object() { *e = serde_json::json!({}); }
                if let Some(o) = e.as_object_mut() {
                    match val { Some(x) => { o.insert(f.into(), x); } None => { o.remove(f); } }
                    // (its path too, to know whose it is)
                    o.insert("path".into(), serde_json::Value::String(p.to_string_lossy().to_string()));
                    if o.len() == 1 { m.remove(&key); }
                }
            }
        }
    }
    crate::settings::write("wallpaper.liveEach", all);
}

/// a video's own pictures a second, read once (on a thread: None until then, and the picker's
/// drawn again when it's known)
pub fn own_fps(p: &std::path::Path) -> Option<f64> {
    // (a scene is drawn as often as it's asked to be)
    if is_scene(&p.to_string_lossy()) { return Some(144.0); }
    static KNOWN: std::sync::Mutex<Option<std::collections::HashMap<std::path::PathBuf, f64>>> = std::sync::Mutex::new(None);
    static ASKED: std::sync::Mutex<Option<std::collections::HashSet<std::path::PathBuf>>> = std::sync::Mutex::new(None);
    if let Some(r) = KNOWN.lock().ok().and_then(|k| k.as_ref().and_then(|k| k.get(p).copied())) { return Some(r); }
    let first = ASKED.lock().map(|mut a| a.get_or_insert_with(Default::default).insert(p.to_path_buf())).unwrap_or(false);
    if first {
        let p = p.to_path_buf();
        std::thread::spawn(move || {
            let r = live_rate(&p).round().max(1.0);
            if let Ok(mut k) = KNOWN.lock() { k.get_or_insert_with(Default::default).insert(p, r); }
            crate::wallpick::redraw();
        });
    }
    None
}

#[cfg(test)]
mod scaled_tests {
    use std::path::PathBuf;
    /// MONOLITH_TEST_JPEG=<a big photo> cargo test --release -- --ignored --nocapture scaled:
    /// the screen-sized picture read at a scale is the picture read whole (to a few levels), and
    /// the peak memory it took
    #[test]
    #[ignore]
    fn scaled_read_is_the_whole_read() {
        let Some(p) = std::env::var_os("MONOLITH_TEST_JPEG").map(PathBuf::from) else { return };
        let hwm = || std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM")).map(|l| l.to_string())).unwrap_or_default();
        let (w, h) = (1920u32, 1080u32);
        let t = std::time::Instant::now();
        let scaled = super::render(&p, w, h).expect("scaled");
        eprintln!("scaled: {:?} {}", t.elapsed(), hwm());
        let t = std::time::Instant::now();
        let src = super::decode(&p).expect("whole");
        let whole = super::render_pixmap(&src, w, h).expect("whole render");
        eprintln!("whole:  {:?} {}", t.elapsed(), hwm());
        let mut whole = whole.take();
        for px in whole.chunks_exact_mut(4) { px.swap(0, 2); }
        let diff: u64 = scaled.iter().zip(&whole).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64).sum();
        let mean = diff as f64 / scaled.len() as f64;
        eprintln!("mean difference {mean:.2} levels");
        assert!(mean < 3.0, "{mean}");
    }
}

#[cfg(test)]
mod turn_tests {
    #[test]
    fn sizes_are_read_and_the_turn_is_taken_once_per_thread() {
        // (a PNG header and a baseline JPEG's frame)
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&4000u32.to_be_bytes()); png.extend_from_slice(&3000u32.to_be_bytes());
        assert_eq!(super::size_of(&png), Some((4000, 3000)));
        assert!(super::big(&png));
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xC2, 0, 11, 8, 0x04, 0x38, 0x07, 0x80, 3, 0, 0, 0, 0];
        assert_eq!(super::size_of(&jpg), Some((1920, 1080)));
        assert!(!super::big(&jpg));
        // (held, then asked again on the same thread: no wait)
        let a = super::turn();
        let b = super::turn();
        assert!(a.0.is_some() && b.0.is_none());
        drop(b);
        // (another thread waits for it, and gets it once it's let go)
        let t = std::thread::spawn(|| { let x = super::turn(); x.0.is_some() });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!t.is_finished());
        drop(a);
        assert!(t.join().unwrap());
    }
}

#[cfg(test)]
mod untrusted_tests {
    use super::*;

    /// only pictures are handed to ffmpeg, each to the reader for its kind
    #[test]
    fn only_pictures_are_read() {
        assert_eq!(picture_kind(b"RIFF\x10\0\0\0WEBPVP8 "), Some("webp_pipe"));
        assert_eq!(picture_kind(b"GIF89a\x01\0\x01\0"), Some("gif"));
        assert_eq!(picture_kind(b"\0\0\0\x1cftypavif\0\0\0\0"), Some("mov"));
        // (a playlist that names other files and addresses, a script, a video container: not pictures)
        assert_eq!(picture_kind(b"#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:0\nfile:///etc/passwd\n"), None);
        assert_eq!(picture_kind(b"ffconcat version 1.0\nfile /etc/passwd\n"), None);
        assert_eq!(picture_kind(b"\x1aE\xdf\xa3\x01\0\0\0\0\0\0\x1fB\x86\x81\x01"), None);
        assert_eq!(picture_kind(b"\0\0\0\x20ftypisom\0\0\x02\0"), None);
        assert_eq!(picture_kind(b""), None);
        assert_eq!(picture_kind_any(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10]), Some("png_pipe"));
        assert_eq!(picture_kind_any(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpeg_pipe"));
    }

    /// a small file that claims an enormous picture is refused before it's read
    #[test]
    fn a_picture_too_large_is_refused() {
        let png = |w: u32, h: u32| { let mut b = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R']; b.extend(w.to_be_bytes()); b.extend(h.to_be_bytes()); b.extend([8, 6, 0, 0, 0]); b };
        assert!(too_big(&png(60000, 60000)));
        assert!(too_big(&png(40000, 10)));
        assert!(!too_big(&png(7680, 4320)));
        assert!(!too_big(&png(11648, 8736)));
        let dir = std::env::temp_dir().join(format!("monolith-bomb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bomb.png");
        std::fs::write(&f, png(60000, 60000)).unwrap();
        assert!(decode(&f).is_none());
        assert!(decode_for(&f, 64, 64).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// the other kinds of picture still open (where there's an ffmpeg to make and read them),
    /// and a playlist named like one doesn't
    #[test]
    fn other_pictures_still_open() {
        let have = std::process::Command::new("ffmpeg").arg("-version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        if !have { return; }
        let dir = std::env::temp_dir().join(format!("monolith-kinds-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["webp", "gif", "bmp"] {
            let f = dir.join(format!("p.{ext}"));
            let made = std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=red:size=64x48", "-frames:v", "1"]).arg(&f).status().is_ok_and(|s| s.success());
            if !made { continue; }
            let pm = decode(&f).unwrap_or_else(|| panic!("a real .{ext} didn't open"));
            assert_eq!((pm.width(), pm.height()), (64, 48), "{ext}");
        }
        let f = dir.join("list.webp");
        std::fs::write(&f, "#EXTM3U\n#EXTINF:1,\n/etc/hostname\n").unwrap();
        assert!(decode(&f).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod odd_pictures_tests {
    /// (#121: a JPEG the reader here can't take, CMYK, and a WebP: read through ffmpeg). Run by
    /// hand with WALL_TEST_DIR holding cmyk.jpg and p.webp, HOME a scratch folder
    #[test]
    fn cmyk_jpeg_and_webp_are_read() {
        let Ok(d) = std::env::var("WALL_TEST_DIR") else { return };
        for f in ["cmyk.jpg", "p.webp"] {
            let px = super::decode(&std::path::PathBuf::from(format!("{d}/{f}"))).unwrap_or_else(|| panic!("{f} not read"));
            assert_eq!((px.width(), px.height()), (64, 48), "{f}");
        }
    }
}

#[cfg(test)]
mod seen_tests {
    use super::*;
    /// what the picker's preview keeps: used while the file's the same, bounded by how much it is
    /// altogether, the ones last shown kept, nothing kept once the picker's closed
    #[test]
    fn the_pictures_kept_for_browsing_are_bounded_and_let_go() {
        let dir = std::env::temp_dir().join(format!("monolith-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |i: usize| dir.join(format!("{i}.png"));
        for i in 0..3 { let mut p = Pixmap::new(40, 20).unwrap(); p.fill(tiny_skia::Color::from_rgba8(i as u8 * 90, 10, 200, 255)); p.save_png(at(i)).unwrap(); }
        // (closed: read, not kept)
        assert!(frame(&at(0), (32, 16)).is_some() && !keeping() && seen_at(&at(0), (32, 16)).is_none());
        keep_seen(true);
        let a = frame(&at(0), (32, 16)).unwrap();
        assert_eq!(a[..4], [200, 10, 0, 255]);
        assert!(std::sync::Arc::ptr_eq(&a, &frame(&at(0), (32, 16)).unwrap()));
        assert!(seen_at(&at(0), (16, 16)).is_none() && seen_any(&at(0)).is_some_and(|s| s.1 == (32, 16)));
        // (the file replaced: read again)
        std::fs::copy(at(1), at(0)).unwrap();
        assert!(seen_at(&at(0), (32, 16)).is_none());
        assert_eq!(frame(&at(0), (32, 16)).unwrap()[..4], [200, 10, 90, 255]);
        // (four 4K ones have room, not five; the one looked at last stays)
        keep_seen(false);
        keep_seen(true);
        let big = (3840, 2160);
        assert_eq!(seen_room(big), 4);
        let px = Frame::new(vec![0; 3840 * 2160 * 4]);
        let none = |i: usize| PathBuf::from(format!("/nowhere/{i}"));
        for i in 0..4 { see(&none(i), None, big, &px); }
        assert!(seen_at(&none(0), big).is_some());
        see(&none(4), None, big, &px);
        assert_eq!([0, 1, 2, 3, 4].map(|i| seen_at(&none(i), big).is_some()), [true, false, true, true, true]);
        keep_seen(false);
        assert!(!keeping() && seen_at(&none(0), big).is_none() && std::sync::Arc::strong_count(&px) == 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// a reading that waited its turn knows whether anybody still wants it
    #[test]
    fn only_the_newest_wish_of_a_screen_counts() {
        let (a, b) = (PathBuf::from("a"), PathBuf::from("b"));
        want("WANT-1", &a, (4, 4));
        want("WANT-2", &a, (4, 4));
        want("WANT-1", &b, (4, 4));
        assert!(!wanted("WANT-1", &a, (4, 4)) && wanted("WANT-1", &b, (4, 4)) && wanted("WANT-2", &a, (4, 4)));
        assert!(!wanted("WANT-1", &b, (5, 4)) && !wanted("WANT-3", &a, (4, 4)));
    }

    /// what a picture takes to read: a progressive JPEG all of itself, a baseline one its small size
    #[test]
    fn a_picture_says_what_it_takes() {
        let dir = std::env::temp_dir().join(format!("monolith-takes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jpg = |kind: u8, w: u16, h: u16| { let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, kind, 0, 11, 8]; b.extend(h.to_be_bytes()); b.extend(w.to_be_bytes()); b.extend([3, 0, 0, 0, 0, 0, 0, 0]); b };
        let f = dir.join("a.jpg");
        let mb = |b: Vec<u8>| { std::fs::write(&f, b).unwrap(); takes(&f, 1536, 864) >> 20 };
        assert_eq!(mb(jpg(0xC0, 3840, 2160)), 15);
        assert!(mb(jpg(0xC2, 3840, 2160)) > 50);
        assert!(mb(jpg(0xC2, 8688, 5792)) > 192);
        assert!(mb(jpg(0xC0, 7680, 4320)) < 20);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn a_video_is_read_from_ffprobe() {
        assert_eq!(live_info_of("width=3840\nheight=2160\navg_frame_rate=60/1\n"), Some((3840, 2160, 60.0)));
        let (w, h, r) = live_info_of("avg_frame_rate=24000/1001\nheight=1080\nwidth=1920\n").unwrap();
        assert_eq!((w, h), (1920, 1080));
        assert!((r - 23.976).abs() < 0.01);
        // (no rate said: 30; no size: nothing)
        assert_eq!(live_info_of("width=640\nheight=360\navg_frame_rate=0/0\n"), Some((640, 360, 30.0)));
        assert_eq!(live_info_of("avg_frame_rate=30/1\n"), None);
        assert_eq!(live_info_of(""), None);
    }

    #[test]
    fn the_processor_decodes_with_few_threads() {
        let cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4);
        let t = |w, h, r| decode_threads(w, h, r);
        assert_eq!(t(1920, 1080, 30.0), 2.min(cores));
        assert_eq!(t(1920, 1080, 60.0), 2.min(cores));
        assert_eq!(t(2560, 1440, 60.0), 3.min(cores));
        assert_eq!(t(3840, 2160, 30.0), 4.min(cores));
        assert_eq!(t(3840, 2160, 60.0), 6.min(cores));
        // (never one a core, however big)
        assert!(t(7680, 4320, 120.0) <= 6);
        assert!(t(0, 0, 0.0) >= 1);
    }

    #[test]
    fn the_older_player_is_told_its_threads() {
        let cfg = LiveCfg { fps: 30.0, quality: 1.0, speed: 1.0, fit: "fill".into(), sound: false, volume: 0.5 };
        let a: Vec<String> = live_args(std::path::Path::new("/nonexistent/video.mp4"), 640, 360, 30.0, false, &cfg, false).into_iter().map(|x| x.to_string_lossy().to_string()).collect();
        let k = a.iter().position(|x| x == "-threads").expect("threads");
        // (a file that can't be read: 4; and before the input, where it's the decoder's)
        assert_eq!(a[k + 1], "4");
        assert!(k < a.iter().position(|x| x == "-i").unwrap());
    }

    /// drawn in stretches on threads: the picture it is drawn whole, no seam between them
    #[test]
    fn spread_is_the_picture_whole() {
        let mut src = Pixmap::new(700, 433).unwrap();
        for (i, p) in src.data_mut().chunks_exact_mut(4).enumerate() { let v = (i as u32).wrapping_mul(2654435761); p.copy_from_slice(&[v as u8, (v >> 9) as u8, (v >> 17) as u8, 255]); }
        let (w, h) = (1280u32, 721u32);
        let k = (w as f32 / 700.0).max(h as f32 / 433.0);
        let at = Transform::from_row(k, 0.0, 0.0, k, (w as f32 - 700.0 * k) / 2.0, (h as f32 - 433.0 * k) / 2.0);
        let (mut a, mut b) = (Pixmap::new(w, h).unwrap(), Pixmap::new(w, h).unwrap());
        a.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, at, None);
        spread(&mut b, &src, at);
        let worst = a.data().iter().zip(b.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
        assert!(worst <= 2, "off by {worst}");
        assert!(b.data().chunks_exact(4).all(|p| p[3] == 255));
    }

    /// how long a screen's wallpaper takes, in parts: WALLPIC=file, printed
    #[test]
    #[ignore]
    fn wallpaper_time() {
        let p = PathBuf::from(std::env::var("WALLPIC").unwrap());
        for (w, h) in [(1920u32, 1080u32), (2560, 1440), (2160, 3840), (3840, 2160)] {
            let t = std::time::Instant::now(); let src = decode_for(&p, w, h).unwrap(); let t1 = t.elapsed();
            let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32); let at = Transform::from_scale(k, k);
            let mut o = Pixmap::new(w, h).unwrap();
            let t = std::time::Instant::now(); o.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, at, None); let t2 = t.elapsed();
            let t = std::time::Instant::now(); spread(&mut o, &src, at); let t3 = t.elapsed();
            println!("{w}x{h} from {}x{}: read {t1:.0?}, one thread {t2:.0?}, spread {t3:.0?}", src.width(), src.height());
        }
    }
}
