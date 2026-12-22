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
/// a video (not a GIF)
pub fn is_video(p: &str) -> bool { let l = p.to_lowercase(); VIDEOS.iter().any(|e| l.ends_with(&format!(".{e}"))) }
/// a video or an animated picture (shown as "Live")
pub fn is_live(p: &str) -> bool { is_video(p) || p.to_lowercase().ends_with(".gif") }
/// the file to show for a wallpaper: itself, or the still the shell made of a video
pub fn still_of(p: &str) -> String {
    let l = p.to_lowercase();
    if is_video(&l) { format!("{}/.cache/monolith/live-thumbs/{:x}.jpg", std::env::var("HOME").unwrap_or_default(), md5::compute(p.as_bytes())) } else { p.to_string() }
}

/// a still of a video (a frame that shows it, not a black first one), as a JPEG at `out`
pub fn make_still(video: &std::path::Path, out: &std::path::Path) -> bool {
    if let Some(d) = out.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = out.with_extension("part.jpg");
    let ok = crate::ff::done(std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-i"]).arg(video).args(["-vf", "thumbnail=30", "-frames:v", "1"]).arg(&tmp), crate::ff::STILL)
        && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
    let ok = ok && std::fs::rename(&tmp, out).is_ok();
    if !ok { let _ = std::fs::remove_file(&tmp); }
    ok
}

/// why a wallpaper (on the screen `output`) or a picture can't be shown, for a notification
pub fn why_not(output: &str, path: &std::path::Path) -> String {
    // (a video's still: the video's own name, not the still's)
    let of = if path.to_string_lossy().contains("/live-thumbs/") { live_for(output) } else { None };
    let f = of.as_deref().unwrap_or(path);
    if crate::ff::needed_for(f) { crate::i18n::trf("{} needs ffmpeg, which isn't installed", &[&f.display()]) } else { crate::i18n::trf("{} couldn't be read", &[&f.display()]) }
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

/// the picture for a monitor (by its name)
pub fn path_for(output: &str) -> Option<PathBuf> {
    let p = match tried(output) { Some(p) => p, None => {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
        let w = &v["wallpaper"];
        screen_own(w, output).or(w["path"].as_str())?.to_string()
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
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    let w = &v["wallpaper"];
    let p = screen_own(w, output).or(w["path"].as_str())?;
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
pub struct Live { pub src: PathBuf, pub size: (u32, u32), pub turn: u32, pub back: std::sync::mpsc::Sender<Vec<u8>>,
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
}

impl GpuPlayer {
    fn tell(&self, line: &str) {
        use std::io::Write;
        if let Ok(mut i) = self.input.lock() { if let Some(i) = i.as_mut() { let _ = i.write_all(format!("{line}\n").as_bytes()); let _ = i.flush(); } }
    }
}

impl Drop for GpuPlayer {
    fn drop(&mut self) {
        if let Ok(mut i) = self.input.lock() { i.take(); }
        if let Ok(mut c) = self.child.lock() { if let Some(mut c) = c.take() { let _ = c.kill(); let _ = c.wait(); } }
    }
}

/// the GPU players playing now (gone ones: let go by their last screen)
static PLAYERS: std::sync::Mutex<Vec<std::sync::Weak<GpuPlayer>>> = std::sync::Mutex::new(Vec::new());

impl Live {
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
    let live = |g: Arc<GpuPlayer>| Live { src: src.clone(), size: (w, h), turn, back: _back.clone(), cfg: cfg.clone(), pic: (w, h), held: None, paused: false, gpu: Some(g), shown: false, leave_out: false,
        stop: Arc::new(std::sync::atomic::AtomicBool::new(false)), child: Arc::new(std::sync::Mutex::new(None)) };
    // (shared by screens showing the same video the same way, as wide for its height: one
    // picture made fits them all)
    let key = format!("{}|{}|{}|{}|{}|{}|{}", src.display(), cfg.fps, cfg.quality, cfg.speed, cfg.fit, cfg.volume, (w as f64 / h as f64 * 100.0).round());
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
        screens: std::sync::Mutex::new(std::collections::HashMap::from([(turn, (name.clone(), false))])), dead: std::sync::atomic::AtomicBool::new(false) });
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
fn live_rate(src: &std::path::Path) -> f64 {
    let t = crate::ff::said(std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=avg_frame_rate", "-of", "csv=p=0"]).arg(src), crate::ff::FACT);
    let mut p = t.split('/');
    let (a, b) = (p.next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(0.0), p.next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(1.0));
    let r = if b > 0.0 { a / b } else { 0.0 };
    if r.is_finite() && r >= 1.0 { r.min(240.0) } else { 30.0 }
}

/// the video has sound (asked by the shell itself: a file that never answers has none, it held the
/// whole shell still)
fn has_audio(src: &std::path::Path) -> bool {
    !crate::ff::said(std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=index", "-of", "csv=p=0"]).arg(src), crate::ff::FACT).is_empty()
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
        a.extend(["-hwaccel", "auto"].iter().map(|s| s.into()));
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
    Some(Live { src, size, turn, back, cfg, pic: (w, h), held: None, paused: false, gpu: None, shown: true, leave_out: false, stop, child })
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
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(&bytes), opts);
    let got = d.decode().ok().and_then(|data| { let info = d.info()?; Pixmap::from_vec(data, IntSize::from_wh(info.width as u32, info.height as u32)?) });
    got.or_else(|| via_ffmpeg(path, "jpeg_pipe"))
}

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
    let ok = crate::ff::done(std::process::Command::new("ffmpeg").args(["-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "file", "-f", kind, "-i"]).arg(path).args(["-frames:v", "1"]).arg(&tmp), crate::ff::STILL);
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

pub fn render(path: &PathBuf, w: u32, h: u32) -> Option<Vec<u8>> {
    let src = decode_for(path, w, h)?;
    let mut out = Pixmap::new(w, h)?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    drop(src);
    let mut v = out.take();
    for px in v.chunks_exact_mut(4) { px.swap(0, 2); }
    Some(v)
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

/// the transitions there are (wallpaper.transition; "random" picks one of them each time)
pub const TRANSITIONS: &[&str] = &["fade", "slide", "wipe", "grow", "shuffle"];

/// the transition wanted and how long it takes, None with it (or animations) off
pub fn transition(v: &serde_json::Value) -> Option<(&'static str, f32)> {
    if !crate::draw::animations_on() { return None; }
    let w = &v["wallpaper"];
    let ms = w["transitionMs"].as_f64().unwrap_or(700.0).clamp(100.0, 5000.0) as f32;
    let kind = match w["transition"].as_str().unwrap_or("fade") {
        "none" => return None,
        "random" => { let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize / 1000).unwrap_or(0); TRANSITIONS[n % TRANSITIONS.len()] }
        k => TRANSITIONS.iter().copied().find(|t| *t == k).unwrap_or("fade"),
    };
    Some((kind, ms))
}

/// `a` towards `b` by `k` 256ths
#[inline]
fn mix(dst: &mut [u8], a: &[u8], b: &[u8], k: u32) {
    let j = 256 - k;
    for ((d, x), y) in dst.iter_mut().zip(a).zip(b) { *d = ((*x as u32 * j + *y as u32 * k) >> 8) as u8; }
}

/// rows `y0..` of a frame of the change (`dst`: those rows of it), `t` from 0 to 1
fn blend_rows(kind: &str, t: f32, old: &[u8], new: &[u8], dst: &mut [u8], w: usize, h: usize, y0: usize) {
    let stride = w * 4;
    let ease = |t: f32| if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
    for (r, row) in dst.chunks_exact_mut(stride).enumerate() {
        let y = y0 + r;
        let (o, n) = (&old[y * stride..(y + 1) * stride], &new[y * stride..(y + 1) * stride]);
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
/// from 0 to 1. On a few threads: a 4K frame is 33 MB to go through
pub fn blend(kind: &str, t: f32, old: &[u8], new: &[u8], out: &mut [u8], w: usize, h: usize) {
    let stride = w * 4;
    if stride == 0 || old.len() < stride * h || new.len() < stride * h || out.len() < stride * h { return; }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (i, part) in out[..stride * h].chunks_mut(rows * stride).enumerate() {
            sc.spawn(move || blend_rows(kind, t, old, new, part, w, h, i * rows));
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
                let mut out = vec![0u8; w * h * 4];
                super::blend(kind, 0.0, &old, &new, &mut out, w, h);
                assert_eq!(out, old, "{kind} {w}x{h} at 0");
                super::blend(kind, 1.0, &old, &new, &mut out, w, h);
                assert_eq!(out, new, "{kind} {w}x{h} at 1");
                for t in [0.1, 0.33, 0.5, 0.77, 0.95] { super::blend(kind, t, &old, &new, &mut out, w, h); }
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
