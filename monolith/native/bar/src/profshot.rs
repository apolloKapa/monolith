//! The pictures of your profiles (Settings → Profiles & backup): each one's home screen and lock
//! screen, drawn from that profile's own settings without switching to it. A profile is tried on
//! in a process of its own (`monolith-bar look <folder>`): it works in a scratch folder that is its
//! home and its settings, has no way to the compositor, and may write nowhere else. What it drew
//! is kept in ~/.cache/monolith/profile-shots and made again only when the profile, its wallpaper
//! or Monolith changed. One at a time, behind everything else, and only while the page is open.

use crate::prefs::{Hit, Prefs};
use crate::draw::{Painter, OUT_CUBIC, mid};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapMut};

/// another number when the pictures are drawn another way (each release draws them again anyway)
const VERSION: u32 = 1;
/// how long the large and the small pictures are, and how long drawing one profile may take
const LARGE: f32 = 1440.0;
const SMALL: u32 = 640;
const LIMIT: Duration = Duration::from_secs(45);

// ── Drawn in a process of its own ──

/// the folder the pictures are kept in
fn dir() -> PathBuf { PathBuf::from(format!("{}/.cache/monolith/profile-shots", std::env::var("HOME").unwrap_or_default())) }

/// a scratch folder, only yours, gone when it's dropped (whatever became of what ran in it)
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Option<Scratch> {
        use std::os::unix::fs::DirBuilderExt;
        static N: AtomicU64 = AtomicU64::new(0);
        let base = dir();
        crate::secure::private_dir(&base);
        let d = base.join(format!("try-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::DirBuilder::new().mode(0o700).create(&d).ok()?;
        Some(Scratch(d))
    }
}
impl Drop for Scratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
/// the scratch folders of a shell that is gone (it was killed while one was in use)
fn sweep() {
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = n.strip_prefix("try-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<i32>().ok()) else { continue };
        let there = unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        if pid != std::process::id() as i32 && !there { let _ = std::fs::remove_dir_all(e.path()); }
    }
}

/// what a profile is drawn for
#[derive(Clone, Copy, PartialEq)]
enum For { You, SharedPictures }

/// the variables the process that draws may see; everything else (the compositor's sockets, the
/// session bus, whatever a terminal had set) it doesn't get
const SEEN: &[&str] = &["PATH", "LANG", "LANGUAGE", "TZ", "USER", "LOGNAME", "LD_LIBRARY_PATH", "LOCPATH", "LOCALE_ARCHIVE", "MONOLITH_ICON_FONT"];

/// `profile` (its file's text, profiles::for_picture) drawn in `at`, a scratch folder; what the
/// process says of it. `screens`: name and logical size, the main one first
fn try_on(at: &Path, name: &str, profile: &str, screens: &[(String, i32, i32)], why: For, wall: bool) -> Result<Value, String> {
    let real = std::env::var("HOME").unwrap_or_default();
    let or = |v: &str, d: &str| std::env::var(v).ok().filter(|x| x.starts_with('/')).unwrap_or_else(|| format!("{real}/{d}"));
    let (home, tmp, run) = (at.join("home"), at.join("tmp"), at.join("run"));
    let conf = home.join(".config/monolith");
    for d in [conf.join("profiles"), home.join(".config/bedrock"), home.join(".local/state/monolith"), home.join(".local/share"), home.join(".cache/monolith"), tmp.clone(), run.clone(), at.join("out")] {
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    }
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700));
    // (your own things, as every profile leaves them, and the wallpaper for one that keeps yours)
    let mut under = crate::profiles::under_picture(&crate::settings::current());
    // (a look shared without a wallpaper: not over yours)
    if !wall { if let Some(o) = under.as_object_mut() { o.remove("wallpaper"); } }
    if why == For::You { if let Some(a) = crate::avatar_path() { under["general"]["avatar"] = a.into(); } }
    let put = |f: PathBuf, t: &str| std::fs::write(f, t).map_err(|e| e.to_string());
    put(conf.join("next.json"), &under.to_string())?;
    // (the apps a dock starts with, where a profile says nothing of them: main.rs default_pinned)
    if let Some(a) = std::fs::read(format!("{real}/.config/monolith/settings.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v["dock"]["apps"].clone()).filter(Value::is_array) {
        put(conf.join("settings.json"), &json!({ "dock": { "apps": a } }).to_string())?;
    }
    put(conf.join("profiles/it.json"), profile)?;
    put(home.join(".config/bedrock/main-screen"), screens.first().map_or("", |s| s.0.as_str()))?;
    // (your own fonts and icons, only read: found where they really are)
    let data = or("XDG_DATA_HOME", ".local/share");
    for (from, to) in [(format!("{data}/fonts"), home.join(".local/share/fonts")), (format!("{real}/.fonts"), home.join(".fonts")), (format!("{real}/.icons"), home.join(".icons"))] {
        if Path::new(&from).is_dir() { let _ = std::os::unix::fs::symlink(from, to); }
    }
    let x = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;");
    let main = [std::env::var("FONTCONFIG_FILE").unwrap_or_default(), "/etc/fonts/fonts.conf".into(), "/usr/local/etc/fonts/fonts.conf".into()].into_iter().find(|f| Path::new(f).is_file()).unwrap_or_default();
    put(at.join("fonts.conf"), &format!("<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\n<include ignore_missing=\"yes\">{}</include>\n<include ignore_missing=\"yes\">{}</include>\n<dir>{}</dir>\n<dir>{}</dir>\n<cachedir>{}</cachedir>\n</fontconfig>\n",
        x(&main), x(&format!("{}/fontconfig/fonts.conf", or("XDG_CONFIG_HOME", ".config"))), x(&format!("{data}/fonts")), x(&format!("{real}/.fonts")), x(&format!("{}/fontconfig", or("XDG_CACHE_HOME", ".cache")))))?;
    put(at.join("job.json"), &json!({ "name": name, "screens": screens, "why": why as u8, "state": crate::makepal::state_dir(), "stills": format!("{real}/.cache/monolith/live-thumbs") }).to_string())?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = if exe.exists() { exe } else { PathBuf::from("/proc/self/exe") };
    let mut c = Command::new(exe);
    // (under `cargo test` this program is the tests: its own test does what `look` does)
    if cfg!(test) { c.args(["--exact", "profshot::test::the_process_that_draws", "--nocapture"]); } else { c.arg("look").arg(at); }
    c.env_clear();
    for (k, v) in std::env::vars_os() { if SEEN.iter().any(|s| k == *s) || k.to_string_lossy().starts_with("LC_") { c.env(k, v); } }
    c.env("HOME", &home).env("XDG_CONFIG_HOME", home.join(".config")).env("XDG_STATE_HOME", home.join(".local/state")).env("XDG_CACHE_HOME", home.join(".cache")).env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_RUNTIME_DIR", &run).env("TMPDIR", &tmp).env("FONTCONFIG_FILE", at.join("fonts.conf")).env("MONOLITH_LOOK", at)
        .env("XDG_DATA_DIRS", format!("{data}:{}", std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into())))
        .env("MONOLITH_ICON_THEME", crate::icons::current());
    if let Some(d) = crate::helper::shell_dir() { c.env("MONOLITH_DATA", d); }
    c.current_dir(at).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    unsafe {
        c.pre_exec(|| {
            // (a group of its own, so what it starts goes with it; behind everything else; and gone
            // when the shell is)
            libc::setpgid(0, 0);
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            #[cfg(target_os = "linux")]
            { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL); libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13); }
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let (pid, since) = (child.id() as i32, Instant::now());
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if since.elapsed() < limit() => std::thread::sleep(Duration::from_millis(20)),
            _ => { unsafe { libc::kill(-pid, libc::SIGKILL); } let _ = child.wait(); break false; }
        }
    };
    // (whatever it started and didn't wait for)
    unsafe { libc::kill(-pid, libc::SIGKILL); }
    let said = std::fs::read(at.join("out/said.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
    match said["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None if ok && said.is_object() => Ok(said),
        None => Err(crate::i18n::tr("It couldn't be drawn").to_string()),
    }
}
#[cfg(not(test))]
fn limit() -> Duration { LIMIT }
#[cfg(test)]
fn limit() -> Duration { std::env::var("LOOK_LIMIT_MS").ok().and_then(|m| m.parse().ok()).map_or(LIMIT, Duration::from_millis) }

/// this process may write in `at` alone from here on (and /dev/null), and reach nothing over the
/// network, and neither may anything it starts: the kernel's word for it (Landlock), over and above
/// the scratch folder being all it knows of. A kernel without it: as before
#[cfg(target_os = "linux")]
fn shut_in(at: &Path) {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    // (the same numbers on every kind of processor)
    const MAKE: libc::c_long = 444;
    const ADD: libc::c_long = 445;
    const ENTER: libc::c_long = 446;
    const WRITE: u64 = 1 << 1;
    unsafe {
        let abi = libc::syscall(MAKE, std::ptr::null::<u8>(), 0usize, 1u32);
        if abi < 1 { return; }
        // (write, remove, make of every kind; with later kernels moving between folders, cutting short)
        let mut fs: u64 = WRITE | (0x1fff & !0xf);
        if abi >= 2 { fs |= 1 << 13; }
        if abi >= 3 { fs |= 1 << 14; }
        let attr: [u64; 2] = [fs, if abi >= 4 { 3 } else { 0 }];
        let rules = libc::syscall(MAKE, attr.as_ptr(), if abi >= 4 { 16usize } else { 8usize }, 0u32) as i32;
        if rules < 0 { return; }
        #[repr(C, packed)]
        struct PathRule { allowed: u64, fd: i32 }
        for (p, allowed) in [(at, fs), (Path::new("/dev/null"), WRITE | (fs & (1 << 14)))] {
            let Ok(f) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_CLOEXEC).open(p) else { continue };
            let r = PathRule { allowed, fd: f.as_raw_fd() };
            libc::syscall(ADD, rules, 1u32, &r as *const PathRule, 0u32);
        }
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        libc::syscall(ENTER, rules, 0u32);
        libc::close(rules);
    }
}
#[cfg(not(target_os = "linux"))]
fn shut_in(_: &Path) {}

/// `monolith-bar look <folder>`: the profile in that scratch folder tried on and drawn there
pub fn main(at: Option<&String>) -> i32 {
    let Some(at) = at.map(PathBuf::from) else { return 2 };
    // (not in the folders it's meant to be in: nothing at all is done)
    if !crate::settings::rehearse(&at) { return 2; }
    unsafe { libc::alarm(LIMIT.as_secs() as u32 + 15); }
    shut_in(&at);
    let said = match draw_here(&at) { Ok(v) => v, Err(e) => json!({ "error": e }) };
    std::fs::write(at.join("out/said.json"), said.to_string()).map_or(1, |_| 0)
}

/// the screen a profile's picture shows: the main one, unless the profile has widgets and has none
/// there; then the one it has most on
fn screen_for(v: &Value, screens: &[(String, i32, i32)]) -> (String, i32, i32) {
    let main = screens.first().cloned().unwrap_or((String::new(), 1920, 1080));
    let mut n: Vec<(String, usize)> = Vec::new();
    for i in v["widgets"]["items"].as_array().into_iter().flatten() {
        let on = i["screen"].as_str().unwrap_or("");
        if on.is_empty() || on == main.0 { return main; }
        match n.iter_mut().find(|x| x.0 == on) { Some(x) => x.1 += 1, None => n.push((on.into(), 1)) }
    }
    let Some(most) = n.iter().map(|x| x.1).max() else { return main };
    // (one that's plugged in before one that isn't: that one's name with the main one's size)
    let best = |there: bool| n.iter().filter(|x| x.1 == most && screens.iter().any(|s| s.0 == x.0) == there).map(|x| x.0.clone()).next();
    match best(true) { Some(b) => screens.iter().find(|s| s.0 == b).cloned().unwrap_or(main), None => (best(false).unwrap_or_default(), main.1, main.2) }
}

fn draw_here(at: &Path) -> Result<Value, String> {
    let job: Value = std::fs::read(at.join("job.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let screens: Vec<(String, i32, i32)> = serde_json::from_value(job["screens"].clone()).unwrap_or_default();
    let why = job["why"].as_u64().unwrap_or(0);
    // (a theme's widgets go where they would on your screens: there's no window manager to ask here)
    let _ = crate::profiles::community::fit::PRETEND.set(screens.iter().map(|s| (s.0.clone(), s.1.max(0) as u32, s.2.max(0) as u32)).collect());
    crate::profiles::apply(job["name"].as_str().unwrap_or(""))?;
    crate::settings::changed();
    let v = crate::prefs::load();
    let (screen, w, h) = if why != For::SharedPictures as u64 { screen_for(&v, &screens) } else { screens.first().cloned().unwrap_or((String::new(), 1920, 1080)) };
    // (a video wallpaper: its still, the one there is or one made now)
    let live = crate::wall::live_for(&screen).filter(|f| crate::wall::is_video(&f.to_string_lossy()));
    let show = crate::wall::path_for(&screen);
    if let (Some(video), Some(still)) = (&live, &show) {
        let _ = std::fs::create_dir_all(still.parent().unwrap_or(at));
        let have = still.file_name().map(|n| Path::new(job["stills"].as_str().unwrap_or("")).join(n));
        let mt = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        let kept = have.is_some_and(|f| mt(&f).is_some() && mt(&f) >= mt(video) && std::fs::copy(&f, still).is_ok());
        if !kept { crate::wall::make_still(video, still); }
    }
    crate::makepal::rehearse(&v, Path::new(job["state"].as_str().unwrap_or("")));
    use crate::profiles::community::preview;
    let own = why == For::You as u64;
    let made = preview::pictures(&screen, w, h, &v, own, if own { LARGE } else { 1920.0 })?;
    let save = |pic: Pixmap, n: &str| -> Result<(), String> {
        let f = at.join(format!("out/{n}"));
        std::fs::write(f.with_extension("png"), preview::png(pic)?).map_err(|e| e.to_string())?;
        if !own { return Ok(()); }
        // (kept as JPEG, a tenth of the size; without ffmpeg the PNG stays as it is, and the small
        // one is read from it)
        let small = at.join(format!("out/{n}-small.jpg"));
        let ok = Command::new("ffmpeg").args(["-loglevel", "error", "-y", "-threads", "2", "-i"]).arg(f.with_extension("png")).args(["-q:v", "3", "-pix_fmt", "yuvj444p"]).arg(f.with_extension("jpg"))
            .args(["-vf", &format!("scale=w={SMALL}:h={SMALL}:force_original_aspect_ratio=decrease:flags=area"), "-q:v", "3", "-pix_fmt", "yuvj444p"]).arg(&small)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if !ok { let _ = std::fs::remove_file(&small); std::fs::rename(f.with_extension("png"), f.with_extension("jpg")).map_err(|e| e.to_string())?; }
        Ok(())
    };
    let size = [made.home.width(), made.home.height()];
    save(made.home, "home")?;
    save(made.lock, "lock")?;
    // (which picture it's over, to know when it changed: a community theme's own is in its file)
    let from = live.or(show).filter(|f| !f.starts_with(at));
    Ok(json!({ "wall": from, "size": size, "nowall": made.wallpaper.is_none() }))
}

/// the look of a saved profile (None: the one you're on) as a shared theme shows it: its home and
/// lock screens as PNGs, only the widgets anybody may see. Takes a few seconds: not on the shell's
/// own thread
/// (`wall`: whether a wallpaper goes with it)
pub fn shared_pictures(profile: Option<&str>, screen: &str, w: i32, h: i32, wall: bool) -> Result<(Vec<u8>, Vec<u8>), String> {
    let at = Scratch::new().ok_or_else(|| crate::i18n::tr("No room for it in ~/.cache/monolith").to_string())?;
    let (name, text) = the_file(profile)?;
    try_on(&at.0, &name, &as_it_came(&text), &[(screen.to_string(), w, h)], For::SharedPictures, wall)?;
    let get = |n: &str| std::fs::read(at.0.join("out").join(n)).map_err(|e| e.to_string());
    Ok((get("home.png")?, get("lock.png")?))
}
/// a theme from somebody else without what you changed in it: that isn't shared (#1227)
fn as_it_came(text: &str) -> String {
    let Ok(mut j) = serde_json::from_str::<Value>(text) else { return text.to_string() };
    if !j["community"].is_object() { return text.to_string(); }
    if let Some(o) = j.as_object_mut() { for k in crate::profiles::community::share::YOURS { o.remove(k); } }
    j.to_string()
}
fn the_file(profile: Option<&str>) -> Result<(String, String), String> {
    let Some(name) = profile else { return Ok(("Now".into(), json!({ "name": "Now", "data": *crate::settings::current() }).to_string())) };
    let f = crate::profiles::files().into_iter().find(|f| f.0 == name).ok_or_else(|| crate::i18n::trf("No profile called “{}”", &[&name]))?;
    let text = crate::profiles::for_picture(&f.1, name).ok_or_else(|| crate::i18n::trf("Couldn't read “{}”", &[&name]))?;
    Ok((name.to_string(), text))
}

// ── Kept as files ──

fn md5_of(b: &[u8]) -> String { format!("{:x}", md5::compute(b)) }
fn key_of(file: &Path) -> String { md5_of(file.as_os_str().as_encoded_bytes()) }
fn stat_of(f: &str) -> Value {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(f).map_or(Value::Null, |m| json!([m.mtime(), m.mtime_nsec(), m.len()]))
}
/// what a profile's pictures were drawn from, as far as it's known before they are
fn stamp(file: &Path, shape: i32, now: &Value) -> Value {
    let b = std::fs::read(file).unwrap_or_default();
    // (one that keeps your wallpaper: the one you have now is in its picture)
    let j: Value = serde_json::from_slice(&b).unwrap_or_default();
    let own = j["localWallpaper"]["path"].is_string() || j["wallpaperWebp"].is_string() || j["wallpaperWebp"].is_object() || (j["wallpaper"].as_bool() != Some(false) && j["data"]["wallpaper"]["path"].as_str().is_some_and(|p| !p.is_empty()));
    let under = if own { Value::Null } else { json!([now["wallpaper"]["path"], now["wallpaper"]["screens"]]) };
    // (a theme from the site leaves your dock's apps alone: they're in its picture)
    let under = if j["community"].is_object() { json!([under, now["dock"]["pinned"]]) } else { under };
    json!({ "by": format!("{VERSION} {}", crate::pages::version()), "file": md5_of(&b), "shape": shape, "under": under })
}
fn read_side(key: &str) -> Value { std::fs::read(dir().join(format!("{key}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
/// the pictures kept are still this profile's: nothing they were made from has changed. (One that
/// couldn't be drawn: asked again a day later)
fn fresh(side: &Value, stamp: &Value, day: u64) -> bool {
    side["from"] == *stamp && match side["failed"].as_u64() {
        Some(d) => d == day,
        // (a live wallpaper's still too: a sharper one may have come since)
        None => side["wall"].as_str().is_none_or(|w| side["wallstat"] == stat_of(w) && (side["still"].is_null() || side["still"] == still_stat(w))),
    }
}
/// a live wallpaper's still as it is now (a picture: none)
fn still_stat(w: &str) -> Value { if crate::wall::is_video(w) { stat_of(&crate::wall::still_of(w)) } else { Value::Null } }
/// the wallpaper a profile names (none: it keeps yours, or has its own in its file)
fn wanted_wall(file: &Path) -> Option<String> {
    let j: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let p = j["data"]["wallpaper"]["path"].as_str().filter(|p| !p.is_empty() && !j["community"].is_object())?;
    Some(match p.strip_prefix("~/") { Some(r) => format!("{}/{r}", std::env::var("HOME").unwrap_or_default()), None => p.to_string() })
}
fn today() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) }
fn file_of(key: &str, lock: bool, small: bool) -> PathBuf { dir().join(format!("{key}-{}{}.jpg", if lock { "lock" } else { "home" }, if small { "-small" } else { "" })) }

/// a profile's pictures made anew and put in place of the ones there were
fn make(name: &str, file: &Path, screens: &[(String, i32, i32)], was: &Value) {
    let key = key_of(file);
    let done = (|| -> Result<Value, String> {
        let text = crate::profiles::for_picture(file, name).ok_or("It isn't a profile")?;
        let at = Scratch::new().ok_or("No room")?;
        let said = try_on(&at.0, name, &text, screens, For::You, true)?;
        for lock in [false, true] {
            for small in [true, false] {
                let from = at.0.join("out").join(format!("{}{}.jpg", if lock { "lock" } else { "home" }, if small { "-small" } else { "" }));
                let to = file_of(&key, lock, small);
                if small && !from.exists() { let _ = std::fs::remove_file(&to); continue; }
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&from, std::fs::Permissions::from_mode(0o600));
                std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
            }
        }
        Ok(said)
    })();
    // (what it was made from changed meanwhile, another wallpaper or profile put on: what's in the
    // picture isn't known then. Kept as the older look's, it came back later as the right one)
    let now = stamp(file, was["shape"].as_i64().unwrap_or(178) as i32, &crate::settings::current());
    let stamp = &if now == *was { now } else { Value::Null };
    let side = match done {
        Ok(said) => {
            // (a wallpaper that isn't there now, on a drive not plugged in: which one it was, so
            // the picture is made again once it's back. A video's was never looked for again)
            let wall = said["wall"].as_str().map(str::to_string).or_else(|| wanted_wall(file));
            json!({ "from": stamp, "wall": wall, "wallstat": wall.as_deref().map(stat_of), "still": wall.as_deref().map(still_stat), "size": said["size"] })
        }
        Err(e) => {
            eprintln!("monolith-bar: no picture of the profile “{name}”: {e}");
            for lock in [false, true] { for small in [false, true] { let _ = std::fs::remove_file(file_of(&key, lock, small)); } }
            json!({ "from": stamp, "failed": today() })
        }
    };
    crate::secure::write_private(&dir().join(format!("{key}.json")), side.to_string().as_bytes());
}
/// pictures of profiles that are gone
fn prune(keys: &[String]) {
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("try-") { continue; }
        if !keys.iter().any(|k| n.starts_with(k.as_str())) { let _ = std::fs::remove_file(e.path()); }
    }
}

// ── Asked for by the page, made on a thread ──

/// a picture shown: which profile's, its lock screen, large; the box it goes in (pixels)
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Ask { name: String, lock: bool, large: bool, w: u32, h: u32 }
/// (Pic: its last word: it was tried and couldn't be drawn)
enum Got { Pic(Ask, Option<Pixmap>, bool), Anew(String) }
#[derive(Default)]
struct Work { asks: Vec<Ask>, check: bool, running: bool, screens: Vec<(String, i32, i32)>, seen: Vec<String> }
static WORK: Mutex<Work> = Mutex::new(Work { asks: Vec::new(), check: false, running: false, screens: Vec::new(), seen: Vec::new() });
static GOT: Mutex<Vec<Got>> = Mutex::new(Vec::new());
/// the page is in front of you: nothing new is drawn for one that isn't
static OPEN: AtomicBool = AtomicBool::new(false);
/// tells the shell a picture came (the Settings window is drawn again, nothing read again)
pub static READY: std::sync::OnceLock<smithay_client_toolkit::reexports::calloop::channel::Sender<()>> = std::sync::OnceLock::new();

fn work() -> std::sync::MutexGuard<'static, Work> { WORK.lock().unwrap_or_else(|e| e.into_inner()) }
fn hand(g: Got) {
    GOT.lock().unwrap_or_else(|e| e.into_inner()).push(g);
    if let Some(t) = READY.get() { let _ = t.send(()); }
}
/// something to do: the thread started unless it's at work already
fn go(w: &mut Work) {
    if w.running { return; }
    w.running = true;
    if std::thread::Builder::new().name("profile-shots".into()).spawn(worker).is_err() { w.running = false; }
}
fn worker() {
    let mut todo: Vec<(String, PathBuf, Value)> = Vec::new();
    loop {
        let mut w = work();
        // the pictures asked for, the last asked first (what's on screen now)
        if let Some(a) = w.asks.pop() {
            let file = crate::profiles::files().into_iter().find(|f| f.0 == a.name).map(|f| f.1);
            drop(w);
            let key = file.map(|f| key_of(&f)).unwrap_or_default();
            let pic = load(&a, &key);
            let failed = pic.is_none() && !read_side(&key)["failed"].is_null();
            hand(Got::Pic(a, pic, failed));
            continue;
        }
        if !OPEN.load(Ordering::SeqCst) { w.running = false; w.check = false; return; }
        let screens = w.screens.clone();
        // which profiles' pictures are of an older look, or missing
        if std::mem::take(&mut w.check) {
            drop(w);
            let (all, now, day) = (crate::profiles::files(), crate::settings::current(), today());
            let shape = screens.first().map_or(178, |s| s.1 * 100 / s.2.max(1));
            todo = all.iter().filter_map(|(n, f, ..)| { let st = stamp(f, shape, &now); (!fresh(&read_side(&key_of(f)), &st, day)).then(|| (n.clone(), f.clone(), st)) }).collect();
            prune(&all.iter().map(|f| key_of(&f.1)).collect::<Vec<_>>());
            continue;
        }
        if todo.is_empty() { w.running = false; return; }
        // (the ones on screen before the ones further down)
        let at = todo.iter().position(|t| w.seen.contains(&t.0)).unwrap_or(0);
        drop(w);
        let (name, file, st) = todo.remove(at);
        make(&name, &file, &screens, &st);
        hand(Got::Anew(name));
    }
}
/// a picture read and made to fit; cropped to fill a small box, whole inside a large one
fn load(a: &Ask, key: &str) -> Option<Pixmap> {
    let (small, big) = (file_of(key, a.lock, true), file_of(key, a.lock, false));
    // (the small one only where it's shown no bigger than it is: a card's picture is up to 640 wide now, twice that on a 200 % screen)
    let f = if !a.large && a.w <= SMALL && small.exists() { small } else { big };
    if !f.exists() { return None; }
    let (w, h) = if a.large { let s = read_side(key)["size"].clone(); fit(s[0].as_f64().unwrap_or(16.0) as f32, s[1].as_f64().unwrap_or(9.0) as f32, a.w as f32, a.h as f32) } else { (a.w, a.h) };
    Pixmap::from_vec(crate::wall::render(&f, w, h)?, tiny_skia::IntSize::from_wh(w, h)?)
}
/// the largest `w` x `h` shape in a box
fn fit(w: f32, h: f32, bw: f32, bh: f32) -> (u32, u32) {
    let k = (bw / w.max(1.0)).min(bh / h.max(1.0));
    ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32)
}

// ── On the page ──

/// one profile's card: its words and its buttons (prefs.rs dyn_rows)
#[derive(Clone)]
pub struct Card { pub name: String, pub on: bool, pub desc: String, pub acts: [(&'static str, &'static str, &'static str); 4] }

#[derive(Default)]
struct Shelf {
    cards: HashMap<String, Card>,
    /// the pictures in memory: by profile, lock screen, large
    pics: HashMap<(String, bool, bool), Held>,
    /// the one seen large, and whether it's going
    big: Option<(String, bool, bool)>,
    /// what the page showed when the profiles were last looked through
    sig: String, looked: Option<Instant>, shape: Option<(Instant, f32)>, gone: Option<Instant>, swept: bool,
}
/// a picture in memory: what was asked for, what came, that there's none to come, when it was last used
struct Held { ask: Ask, pic: Option<Rc<Pixmap>>, failed: bool, used: Instant }
thread_local! { static SHELF: std::cell::RefCell<Shelf> = std::cell::RefCell::new(Shelf::default()); }
fn shelf<R>(f: impl FnOnce(&mut Shelf) -> R) -> R { SHELF.with(|s| f(&mut s.borrow_mut())) }

/// the profiles there are, as the page is about to show them
pub fn set(cards: Vec<Card>) { shelf(|s| { s.cards = cards.into_iter().map(|c| (c.name.clone(), c)).collect(); s.looked = None; }); }

/// what came since the last look
fn take() {
    let got = std::mem::take(&mut *GOT.lock().unwrap_or_else(|e| e.into_inner()));
    if got.is_empty() { return; }
    shelf(|s| for g in got {
        match g {
            Got::Pic(a, pic, failed) => { if let Some(x) = s.pics.get_mut(&(a.name.clone(), a.lock, a.large)) { if x.ask == a { x.pic = pic.map(Rc::new); x.failed = failed; } } }
            // (drawn anew: read again. The one there is stays till the new one comes)
            Got::Anew(n) => for (k, x) in s.pics.iter_mut() { if k.0 == n { ask(&x.ask); } },
        }
    });
}
fn ask(a: &Ask) { let mut w = work(); w.asks.retain(|x| x != a); w.asks.push(a.clone()); go(&mut w); }
/// a picture for a box that size: the one in memory, else None and it's on its way (or, true, there
/// is none to come)
fn pic(name: &str, lock: bool, large: bool, w: u32, h: u32) -> (Option<Rc<Pixmap>>, bool) {
    shelf(|s| {
        let a = Ask { name: name.into(), lock, large, w, h };
        let key = (name.to_string(), lock, large);
        if let Some(x) = s.pics.get_mut(&key) {
            x.used = Instant::now();
            if x.ask != a { ask(&a); x.ask = a; }
            return (x.pic.clone(), x.failed);
        }
        // (with very many profiles: the ones longest out of sight let go)
        // (and no more than 16 MB of them: they're up to 0.9 MB each now, not 80 kB)
        let bytes = |s: &Shelf| s.pics.values().filter_map(|x| x.pic.as_ref()).map(|p| p.data().len()).sum::<usize>();
        while s.pics.len() >= 40 || (s.pics.len() > 8 && bytes(s) > 16 << 20) { let Some(k) = s.pics.iter().min_by_key(|x| x.1.used).map(|x| x.0.clone()) else { break }; s.pics.remove(&k); }
        ask(&a);
        s.pics.insert(key, Held { ask: a, pic: None, failed: false, used: Instant::now() });
        (None, false)
    })
}

/// the page is being drawn: the profiles looked through once each time it's opened, and when one,
/// or the wallpaper, changed while it is
fn tend(st: &Prefs) {
    take();
    let was = OPEN.swap(true, Ordering::SeqCst);
    // (each card, each frame: the files looked at twice a second at most, and at once after a change)
    if was && shelf(|s| s.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(500))) { return; }
    let sig = format!("{:?}|{}|{}", crate::profiles::files().iter().map(|f| (f.2, f.3)).collect::<Vec<_>>(), st.v["wallpaper"]["path"], st.v["wallpaper"]["screens"]);
    let new = shelf(|s| { s.gone = None; s.looked = Some(Instant::now()); let new = !was || s.sig != sig; s.sig = sig; new });
    if !new { return; }
    let screens = screens();
    let mut w = work();
    w.screens = screens;
    w.check = true;
    w.seen.clear();
    go(&mut w);
}
/// your screens, the main one first (as you picked it, else the largest)
fn screens() -> Vec<(String, i32, i32)> {
    let mut all: Vec<(String, i32, i32)> = crate::pages::SCREENS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|s| (s.0.clone(), s.1 as i32, s.2 as i32)).collect();
    let picked = crate::prefs::main_screen_wanted();
    all.sort_by_key(|s| (Some(&s.0) != picked.as_ref(), -(s.1 as i64 * s.2 as i64), s.0.clone()));
    all
}
/// once a second: the page left, its pictures go a little later (back to what the shell used)
pub fn idle(open: bool) {
    if !OPEN.load(Ordering::SeqCst) && !shelf(|s| s.gone.is_some() || !s.swept) { return; }
    let let_go = shelf(|s| {
        if !std::mem::replace(&mut s.swept, true) { std::thread::spawn(sweep); }
        if open { s.gone = None; return false; }
        OPEN.store(false, Ordering::SeqCst);
        s.big = None;
        if s.pics.is_empty() { s.gone = None; return false; }
        let since = *s.gone.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(15) { return false; }
        s.pics = HashMap::new();
        s.gone = None;
        true
    });
    if let_go {
        GOT.lock().unwrap_or_else(|e| e.into_inner()).clear();
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

/// where everything on a card goes (logical, from its top left)
#[derive(Debug, Clone, PartialEq)]
struct Lay { h: f32, home: [f32; 4], lock: [f32; 4], text: [f32; 3], btns: Vec<(f32, f32)> }
/// `shape`: a screen's width by its height; `pad`: the room inside the card's edge; `btns`: each
/// button's width; `words`: how tall the name and the date are in a given width
fn lay(w: f32, shape: f32, pad: f32, btns: &[f32], words: impl Fn(f32) -> f32) -> Lay {
    const GAP: f32 = 10.0;
    const B: f32 = 40.0;
    let all: f32 = btns.iter().sum::<f32>() + 6.0 * (btns.len().max(1) - 1) as f32;
    // (the two pictures side by side across the whole card, as big as it lets them be: they were
    // 108 high beside the words, too small to tell one desktop from another. `TALL` at most: a
    // 16:9 screen's is 640 wide then, the size the small pictures are kept in)
    let inner = (w - pad * 2.0).max(60.0);
    let w1 = ((inner - GAP) / 2.0).min(TALL * shape).floor().max(1.0);
    let h1 = (w1 / shape).floor().max(1.0);
    let ty = pad + h1 + 12.0;
    let pics = ([pad, pad, w1, h1], [pad + w1 + GAP, pad, w1, h1]);
    // under them the words, and the buttons beside the words when there's room for both
    let tw = inner - all - 18.0;
    if tw >= 180.0 {
        let row = words(tw).max(B);
        let mut bx = pad + inner - all;
        let by = ty + row - B;
        let btns = btns.iter().map(|b| { let at = (bx, by); bx += b + 6.0; at }).collect();
        return Lay { h: ty + row + pad, home: pics.0, lock: pics.1, text: [pad, ty, tw], btns };
    }
    // a narrow page: the buttons under the words, in as many rows as they take
    let mut y = ty + words(inner) + 10.0;
    let mut x = pad;
    let at = btns.iter().map(|b| {
        if x > pad && x + b > pad + inner + 0.5 { x = pad; y += B + 6.0; }
        let at = (x, y);
        x += b + 6.0;
        at
    }).collect();
    Lay { h: y + B + pad, home: pics.0, lock: pics.1, text: [pad, ty, inner], btns: at }
}
/// the tallest a card's pictures get
const TALL: f32 = 360.0;

/// a profile's card (`pm` None: only how tall it is)
#[allow(clippy::too_many_arguments)]
pub fn card(p: &mut Painter, pm: Option<&mut PixmapMut>, name: &str, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let Some(c) = shelf(|sh| sh.cards.get(name).cloned()) else { return 0.0 };
    let ow_oc = crate::draw::outline(p.colors.text, p.colors.accent);
    let shape = screens_shape();
    // (Roundness: nothing in the card nearer its corners than they allow)
    let pad = crate::draw::pad_in(12.0, w, 152.0, 12.0);
    let bw: Vec<f32> = c.acts.iter().map(|b| crate::prefs::button_w(p, b.0, b.1, s)).collect();
    let on = crate::i18n::tr("The one you're on");
    let pp = std::cell::RefCell::new(&mut *p);
    let lines = |tw: f32| (crate::pages::wrap(&mut pp.borrow_mut(), &c.desc, 11.0 * s, tw * s)).into_iter().take(3).collect::<Vec<_>>();
    let l = lay(w, shape, pad, &bw, |tw| 20.0 + if c.on { 20.0 } else { 0.0 } + lines(tw).len() as f32 * 15.0);
    let desc = lines(l.text[2]);
    let Some(pm) = pm else { return l.h };
    tend(st);
    { let mut w = work(); if !w.seen.contains(&c.name) { if w.seen.len() >= 6 { w.seen.remove(0); } w.seen.push(c.name.clone()); } }
    let (container, high, highest, text, sub, accent) = crate::pages::tones(p);
    let (ow, oc) = ow_oc;
    crate::prefs::boxed(pm, x, y, w, l.h, 12.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
    for (lock, b) in [(false, l.home), (true, l.lock)] {
        let hit = Hit::Set("shot:big", crate::prefs::intern(&format!("{}{}", if lock { "L" } else { "H" }, c.name)));
        let (bx, by) = (((x + b[0]) * s).round(), ((y + b[1]) * s).round());
        let (pw, ph) = ((b[2] * s).round().max(1.0), (b[3] * s).round().max(1.0));
        let r = corner(10.0, b[2], b[3]).min(b[3] * 0.25);
        let (got, failed) = pic(&c.name, lock, false, pw as u32, ph as u32);
        let none = got.is_none();
        // (what's there till it comes, the same size: nothing on the page moves)
        let k = st.motion.to(mid("shot-in", key_num(&c.name, lock)), got.is_some() as u8 as f32, 220.0, OUT_CUBIC);
        if k < 0.999 {
            crate::draw::exact(|| Painter::pill(pm, bx, by, pw, ph, r * s, crate::draw::lerp(container, highest, 0.45)));
            crate::cc::glyph_f(p, pm, if failed { "error" } else if lock { "lock" } else { "wallpaper" }, bx / s + b[2] / 2.0, by / s + b[3] / 2.0, (b[3] * 0.26).clamp(16.0, 30.0), with(sub, 0.55), s, false);
        }
        if let Some(pic) = &got { stamp_on(pm, pic, bx, by, r * s, k); }
        let hk = st.motion.to(mid("shot-h", key_num(&c.name, lock)), (st.hover.as_ref() == Some(&hit) && !none) as u8 as f32, 150.0, OUT_CUBIC);
        let (lw, lc) = if hk > 0.003 { (1.0 + hk, crate::draw::lerp(with(text, 0.16), accent, hk)) } else { (1.0, with(text, 0.16)) };
        ring(pm, bx, by, pw, ph, r * s, lw * s, lc);
        if !none { hits.push((x + b[0], y + b[1], b[2], b[3], hit)); }
    }
    let (tx, tw) = (x + l.text[0], l.text[2]);
    let mut ty = y + l.text[1] + 9.0;
    let title = p.fit(&c.name, 14.0 * s, 5, tw * s);
    p.text_k(pm, &title, tx * s, ty * s, 14.0 * s, text, 5);
    ty += 19.0;
    if c.on {
        crate::cc::glyph_f(p, pm, "check_circle", tx + 7.0, ty, 14.0, accent, s, true);
        let t = p.fit(&on, 11.0 * s, 5, (tw - 20.0) * s);
        p.text_k(pm, &t, (tx + 19.0) * s, ty * s, 11.0 * s, accent, 5);
        ty += 20.0;
    }
    for d in &desc { p.text_k(pm, d, tx * s, ty * s, 11.0 * s, sub, 0); ty += 15.0; }
    for (i, b) in c.acts.iter().enumerate() {
        let (bx, by) = (x + l.btns[i].0, y + l.btns[i].1 + 20.0);
        let hit = Hit::Set("act", b.2);
        let hk = st.motion.to(mid("shot-b", key_num(&c.name, false) * 4 + i), (st.hover.as_ref() == Some(&hit)) as u8 as f32, 150.0, OUT_CUBIC);
        let dn = st.motion.to(mid("shot-d", key_num(&c.name, false) * 4 + i), (st.pressed.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
        if b.0.is_empty() {
            // (delete, an icon alone: the danger's tint under the pointer)
            if hk > 0.003 { Painter::pill(pm, bx * s, (by - 20.0) * s, 40.0 * s, 40.0 * s, 10.0 * s, with(p.colors.m("error", (255, 180, 171), 1.0), 0.2 * hk)); }
            crate::cc::glyph_f(p, pm, b.1, bx + 20.0, by, 20.0, text, s, false);
        } else {
            let first = i == 0 && !c.on;
            crate::prefs::button(p, pm, bx, by, bw[i], b.0, b.1, if first { accent } else { highest }, if first { p.colors.m("on_primary", (0, 0, 0), 1.0) } else { text }, hk, dn, s);
        }
        hits.push((bx, by - 20.0, bw[i], 40.0, hit));
    }
    l.h
}
/// a picture's corner: Roundness and the style's, square in a style that cuts its corners
fn corner(r: f32, w: f32, h: f32) -> f32 { if crate::draw::look().chamfer { 0.0 } else { crate::draw::drawn_corner(r, w, h) } }
fn with(mut c: tiny_skia::Color, k: f32) -> tiny_skia::Color { c.set_alpha((c.alpha() * k).clamp(0.0, 1.0)); c }
fn key_num(name: &str, lock: bool) -> usize { (mid(name, lock as usize) >> 3) as usize & 0xffff_ffff }
/// the main screen's shape (a very wide or tall one kept to what a card has room for)
fn screens_shape() -> f32 {
    if let Some((t, v)) = shelf(|s| s.shape) { if t.elapsed() < Duration::from_secs(2) { return v; } }
    let v = screens().first().map_or(16.0 / 9.0, |s| s.1 as f32 / s.2.max(1) as f32).clamp(0.5, 2.4);
    shelf(|s| s.shape = Some((Instant::now(), v)));
    v
}
/// a rounded box's edge, inside it
#[allow(clippy::too_many_arguments)]
fn ring(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, lw: f32, col: tiny_skia::Color) {
    let r = (r - lw / 2.0).max(0.0);
    let Some(path) = rounded(x + lw / 2.0, y + lw / 2.0, w - lw, h - lw, r) else { return };
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: lw, ..Default::default() }, tiny_skia::Transform::identity(), None);
}
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if !(w > 0.0 && h > 0.0) { return None; }
    let k = 0.5523 * r;
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(x + r, y); b.line_to(x + w - r, y); b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r); b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h); b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r); b.cubic_to(x, y + r - k, x + r - k, y, x + r, y); b.close();
    b.finish()
}
/// a picture in rounded corners, `k` of it seen
pub(crate) fn stamp_on(pm: &mut PixmapMut, pic: &Pixmap, x: f32, y: f32, r: f32, k: f32) {
    let Some(path) = rounded(x, y, pic.width() as f32, pic.height() as f32, r) else { return };
    let paint = tiny_skia::Paint { anti_alias: true, shader: tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Nearest, k.clamp(0.0, 1.0), tiny_skia::Transform::from_translate(x, y)), ..Default::default() };
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}

/// one seen large over the whole window, over everything else drawn
pub fn over(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, st: &mut Prefs) {
    let Some((name, lock, going)) = shelf(|sh| sh.big.clone()) else { return };
    if st.file() != "Profiles" { shelf(|sh| sh.big = None); return; }
    take();
    let id = mid("shot-over", 0);
    let k = st.motion.arrive(id, 0.0, if going { 0.0 } else { 1.0 }, 0.0, if going { 130.0 } else { 200.0 }, OUT_CUBIC);
    if going && k <= 0.004 {
        shelf(|sh| { sh.big = None; sh.pics.retain(|k, _| !k.2); });
        st.motion.forget(id);
        return;
    }
    // (what's drawn already goes behind a veil: only there, so the window keeps its own shape)
    let f = p.colors.frame();
    let v = 0.93 * k;
    let ch = [f.blue(), f.green(), f.red()].map(|c| c * v);
    // (a see-through window goes nearly solid under it: the words below the picture are read on it)
    let see = p.colors.panel.alpha().clamp(0.05, 1.0) * 255.0;
    for px in pm.data_mut().chunks_exact_mut(4) {
        let a = px[3] as f32;
        if a == 0.0 { continue; }
        let to = a + ((a / see).min(1.0) * 255.0 - a).max(0.0) * v;
        for i in 0..3 { px[i] = (px[i] as f32 * (1.0 - v) + to * ch[i]).min(to) as u8; }
        px[3] = to as u8;
    }
    let (bw, bh) = ((w - 80.0).max(80.0), (h - 124.0).max(60.0));
    let (small, large) = (shelf(|sh| sh.pics.get(&(name.clone(), lock, false)).and_then(|x| x.pic.clone())), pic(&name, lock, true, (bw * s) as u32, (bh * s) as u32).0);
    let shape = large.as_ref().or(small.as_ref()).map_or((16.0, 9.0), |x| (x.width() as f32, x.height() as f32));
    let (pw, ph) = fit(shape.0, shape.1, (bw * s).floor(), (bh * s).floor());
    let (cx, cy) = (w * s / 2.0, (36.0 + bh / 2.0) * s);
    let grow = 0.96 + 0.04 * k;
    let (dw, dh) = (pw as f32 * grow, ph as f32 * grow);
    let (x, y) = ((cx - dw / 2.0).round(), (cy - dh / 2.0).round());
    let r = corner(14.0, dw / s, dh / s).min(28.0) * s;
    // (the small one stretched until the large one is read: it's there at once)
    if let (Some(src), Some(path)) = (large.as_ref().or(small.as_ref()), rounded(x, y, dw, dh, r)) {
        let t = tiny_skia::Transform::from_row(dw / src.width() as f32, 0.0, 0.0, dh / src.height() as f32, x, y);
        let q = if large.is_some() && k > 0.999 { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
        let paint = tiny_skia::Paint { anti_alias: true, shader: tiny_skia::Pattern::new(src.as_ref().as_ref(), tiny_skia::SpreadMode::Pad, q, k, t), ..Default::default() };
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        ring(pm, x, y, dw, dh, r, s, with(p.colors.text, 0.2 * k));
    }
    let (text, sub) = (p.colors.text, p.colors.m("on_surface_variant", (160, 160, 160), 1.0));
    let line = |p: &mut Painter, pm: &mut PixmapMut, t: &str, at: f32, px: f32, c, b| { let t = p.fit(t, px * s, b, (w - 60.0) * s); let tw = p.width_k(&t, px * s, b); p.text_k(pm, &t, (w * s - tw) / 2.0, at * s, px * s, with(c, k), b); };
    let what = crate::i18n::tr(if lock { "Lock screen" } else { "Home screen" });
    line(p, pm, &format!("{name}  ·  {what}"), h - 58.0, 14.0, text, 5);
    line(p, pm, &crate::i18n::tr("Click or press Esc to close"), h - 36.0, 11.0, sub, 0);
}
/// while one is seen large, the window has one thing to press: all of it, to close it
pub fn only(hits: &mut Vec<(f32, f32, f32, f32, Hit)>, w: f32, h: f32) { if is_big() { *hits = vec![(0.0, 0.0, w, h, Hit::Set("shot:close", ""))]; } }
fn shut() -> bool { shelf(|s| match &mut s.big { Some(b) => { b.2 = true; true } None => false }) }
/// a press in the Settings window: a picture opened, or the open one closed (true: that was all)
pub fn press(hit: &Hit) -> bool {
    if shut() { return true; }
    let Hit::Set("shot:big", which) = hit else { return false };
    shelf(|s| s.big = Some((which[1..].to_string(), which.starts_with('L'), false)));
    true
}
/// a key while one is seen large: Esc, Enter and Space close it, the rest do nothing
pub fn key(sym: smithay_client_toolkit::seat::keyboard::Keysym) -> bool {
    use smithay_client_toolkit::seat::keyboard::Keysym;
    if !is_big() { return false; }
    if matches!(sym, Keysym::Escape | Keysym::Return | Keysym::KP_Enter | Keysym::space) { shut(); }
    true
}
pub fn is_big() -> bool { shelf(|s| s.big.is_some()) }

#[cfg(test)]
mod test {
    use super::*;

    /// a wallpaper that wasn't there when the picture was made: made again once it is
    #[test]
    fn a_wallpaper_that_comes_back_is_drawn() {
        let d = std::env::temp_dir().join(format!("monolith-shot-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (f, wall) = (d.join("p.json"), d.join("w.mp4"));
        std::fs::write(&f, json!({ "data": { "wallpaper": { "path": wall } } }).to_string()).unwrap();
        let w = wanted_wall(&f).unwrap();
        assert_eq!(w, wall.to_string_lossy());
        let side = json!({ "from": 1, "wall": w, "wallstat": stat_of(&w) });
        assert!(fresh(&side, &json!(1), 0));
        std::fs::write(&wall, "x").unwrap();
        assert!(!fresh(&side, &json!(1), 0));
        std::fs::write(&f, json!({ "data": {} }).to_string()).unwrap();
        assert_eq!(wanted_wall(&f), None);
        let _ = std::fs::remove_dir_all(&d);
    }


    /// what `monolith-bar look` does, for the tests (try_on starts this test alone)
    #[test]
    fn the_process_that_draws() {
        if let Ok(at) = std::env::var("MONOLITH_LOOK") { std::process::exit(main(Some(&at))); }
    }

    /// a test run again by itself with a home of its own; false: this is that run
    fn alone(test: &str, more: &[(&str, &str)]) -> bool {
        if std::env::var_os("PROFSHOT_HOME").is_some() { return false; }
        let home = std::env::temp_dir().join(format!("profshot-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let ok = Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("profshot::test::{test}"), "--nocapture"])
            .env("HOME", &home).env("PROFSHOT_HOME", &home).env_remove("XDG_CONFIG_HOME").env_remove("XDG_STATE_HOME").env_remove("XDG_CACHE_HOME").env_remove("XDG_DATA_HOME").env_remove("XDG_RUNTIME_DIR")
            .env("BEDROCK_SOCKET", home.join("not-for-you")).envs(more.iter().copied()).status().unwrap().success();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(ok);
        true
    }
    /// every file and link in a home but the kept pictures: name, contents, when it was written
    fn all_of(home: &Path) -> Vec<(PathBuf, String, std::time::SystemTime)> {
        let (mut out, mut todo) = (Vec::new(), vec![home.to_path_buf()]);
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                // (and dconf's own mark: the shell asking for the icon theme, as it does at every start)
                if p == dir() || p == home.join(".cache/dconf") { continue; }
                if p.is_dir() { todo.push(p); continue; }
                out.push((p.clone(), md5_of(&std::fs::read(&p).unwrap()), std::fs::metadata(&p).unwrap().modified().unwrap()));
            }
        }
        out.sort();
        out
    }
    fn picture(f: &Path, rgb: (u8, u8, u8)) {
        let mut p = Pixmap::new(480, 270).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(rgb.0, rgb.1, rgb.2, 255));
        p.save_png(f).unwrap();
    }
    fn save(name: &str, v: Value) -> PathBuf {
        let d = PathBuf::from(std::env::var("HOME").unwrap()).join(".config/monolith/profiles");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join(format!("{name}.json"));
        std::fs::write(&f, v.to_string()).unwrap();
        f
    }
    fn near(a: &[u8], b: (u8, u8, u8)) -> bool { [b.2, b.1, b.0].iter().zip(a).all(|(x, y)| x.abs_diff(*y) < 14) }
    fn shown(f: &Path, lock: bool) -> Option<Pixmap> { load(&Ask { name: String::new(), lock, large: false, w: 320, h: 180 }, &key_of(f)) }

    #[test]
    fn every_kind_of_profile_is_drawn_and_the_home_is_left_alone() {
        if alone("every_kind_of_profile_is_drawn_and_the_home_is_left_alone", &[]) { return; }
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        for d in ["Pictures", ".config/bedrock", ".config/niri/config", ".local/state/monolith"] { std::fs::create_dir_all(home.join(d)).unwrap(); }
        for (n, c) in [("red", (180, 40, 40)), ("green", (30, 150, 60)), ("blue", (36, 67, 160))] { picture(&home.join(format!("Pictures/{n}.png")), c); }
        std::fs::write(home.join(".config/bedrock/config.toml"), "[general]\nmine = true\n").unwrap();
        std::fs::write(home.join(".config/niri/config/keybinds.kdl"), "mine").unwrap();
        std::fs::write(home.join(".local/state/monolith/shell-palette.json"), "{\"mine\":1}").unwrap();
        // (the look you're on: another wallpaper, a bar nobody else has, things that are yours)
        assert!(crate::settings::replace_all(&json!({ "wallpaper": { "path": home.join("Pictures/red.png") }, "bar": { "height": 77 }, "notes": [{ "id": "1", "content": "PRIVATENOTE" }], "profile": { "current": "Now" } })));
        let clock = json!({ "items": [{ "type": "clock", "x": 0.4, "y": 0.4 }, { "type": "notes", "x": 0.1, "y": 0.1, "screen": "GONE-1" }] });
        let own = save("Own", json!({ "name": "Own", "wallpaper": true, "data": { "wallpaper": { "path": "~/Pictures/green.png" }, "widgets": clock, "theme": { "style": "cyberpunk" } } }));
        let keeps = save("Keeps", json!({ "name": "Keeps", "wallpaper": false, "data": { "theme": { "mode": "light" } } }));
        let full = save("Full", json!({ "name": "Full", "data": { "wallpaper": { "path": "~/Pictures/blue.png" }, "theme": { "style": "material" }, "bar": { "height": 44 } }, "files": { "bedrock": "[general]\nmine = false\n", "keys-niri": "theirs" } }));
        let lost = save("Lost", json!({ "name": "Lost", "data": { "wallpaper": { "path": "~/Pictures/nowhere.png" }, "dock": { "enabled": false } } }));
        let old = save("Old", json!({ "data": {} }));
        let theme = save("Theme", json!({ "name": "Theme", "community": { "bar.height": 34 } }));
        let video = home.join("Pictures/clip.mp4");
        let has_video = Command::new("ffmpeg").args(["-loglevel", "error", "-f", "lavfi", "-i", "color=c=0x2443a0:s=320x180:d=1", "-pix_fmt", "yuv420p"]).arg(&video).status().is_ok_and(|s| s.success());
        let live = save("Video", json!({ "name": "Video", "data": { "wallpaper": { "path": "~/Pictures/clip.mp4" } } }));
        let nothing = save("Nothing", json!({ "name": "Nothing", "saved": "x" }));
        let broken = save("Broken", json!({}));
        std::fs::write(&broken, "{ \"name\": \"Bro").unwrap();

        let looks = json!({ "bar.height": 34, "widgets.items": [{ "type": "date", "id": "community-0", "x": 0.4, "y": 0.4 }] });
        save("Came", json!({ "name": "Came", "community": looks }));
        save("Moved", json!({ "name": "Moved", "community": looks, "localLayouts": { "widgets.items": [{ "type": "date", "id": "community-0", "x": 0.1, "y": 0.8 }] }, "localWallpaper": { "path": "~/Pictures/green.png" } }));

        let before = all_of(&home);
        let screens = vec![("A-1".to_string(), 1280, 720), ("B-1".to_string(), 1080, 1920)];
        let now = crate::settings::current();
        let draw = |n: &str, f: &Path| { let st = stamp(f, 178, &now); make(n, f, &screens, &st); let side = read_side(&key_of(f)); assert!(fresh(&side, &st, today()), "{n} would be drawn again: {side}"); side };
        for (n, f, colour) in [("Own", &own, Some((30, 150, 60))), ("Keeps", &keeps, Some((180, 40, 40))), ("Full", &full, Some((36, 67, 160))), ("Lost", &lost, None), ("Old", &old, None), ("Theme", &theme, Some((180, 40, 40)))] {
            let side = draw(n, f);
            assert!(side["failed"].is_null(), "{n}: {side}");
            let (h, l) = (shown(f, false).unwrap(), shown(f, true).unwrap());
            assert_ne!(h.data(), l.data(), "{n}: the lock screen is its own picture");
            // (a place with nothing on it: the profile's own wallpaper, not today's)
            if let Some(c) = colour { let at = (130 * 320 + 250) * 4; assert!(near(&h.data()[at..at + 3], c), "{n}: {:?}", &h.data()[at..at + 3]); }
            assert!(std::fs::metadata(file_of(&key_of(f), false, false)).unwrap().len() < 1 << 20);
        }
        if has_video {
            let side = draw("Video", &live);
            assert!(side["wall"].as_str().unwrap().ends_with("clip.mp4"), "{side}");
            let h = shown(&live, false).unwrap();
            let at = (130 * 320 + 250) * 4;
            assert!(near(&h.data()[at..at + 3], (36, 67, 160)), "{:?}", &h.data()[at..at + 3]);
        }
        // (no profile in it, or half a file: said so, no picture, and not tried again and again)
        for (n, f) in [("Nothing", &nothing), ("Broken", &broken)] { assert!(draw(n, f)["failed"].is_u64()); assert!(shown(f, false).is_none()); }

        // shared: that profile's settings and look, nothing that's yours
        let b = crate::profiles::community::share::bundle(Some("Full"), &screens[0]).unwrap().file;
        let head: Value = serde_json::from_slice(&b[..b.iter().position(|c| *c == 10).unwrap()]).unwrap();
        assert!(!head.to_string().contains("PRIVATE") && head["settings"]["bar.height"] == 44, "{head}");
        let (h, l) = shared_pictures(Some("Own"), "A-1", 1280, 720, true).unwrap();
        assert!(Pixmap::decode_png(&h).is_ok_and(|p| (p.width(), p.height()) == (1280, 720)) && Pixmap::decode_png(&l).is_ok() && h != l);
        assert!(shared_pictures(None, "A-1", 1280, 720, true).is_ok());
        // (a theme from somebody else: drawn as it goes out, without what you moved in it, and
        // without your wallpaper when it has none (#1227))
        let (came, moved) = (shared_pictures(Some("Came"), "A-1", 1280, 720, false).unwrap(), shared_pictures(Some("Moved"), "A-1", 1280, 720, false).unwrap());
        assert!(came.0 == moved.0, "what was moved shows in what's shared");
        let px = Pixmap::decode_png(&moved.0).unwrap();
        let at = ((600 * 1280 + 1000) * 4) as usize;
        assert!(!near(&px.data()[at..at + 3], (40, 40, 180)) && !near(&px.data()[at..at + 3], (60, 150, 30)), "a wallpaper that doesn't go with it: {:?}", &px.data()[at..at + 3]);
        let said = |n: &str| crate::profiles::community::share::bundle(Some(n), &screens[0]).map(|b| b.left);
        assert_eq!((said("Came"), said("Moved"), said("Own")), (Ok(false), Ok(true), Ok(false)));
        // (words on a text widget go with it, and its picture shows them; a note's don't, in either)
        let words = |n: &str, kind: &str, t: &str| save(n, json!({ "name": n, "data": { "widgets": { "items": [{ "type": kind, "x": 0.2, "y": 0.2, "w": 500, "h": 300, "opts": { "textContent": t } }] } } }));
        for (n, k, t) in [("Words", "text", "One thing"), ("Others", "text", "Something else"), ("Note", "notes", "One thing"), ("Notes", "notes", "Something else")] { words(n, k, t); }
        let sent = |n: &str| { let b = crate::profiles::community::share::bundle(Some(n), &screens[0]).unwrap(); (serde_json::from_slice::<Value>(&b.file[..b.file.iter().position(|c| *c == 10).unwrap()]).unwrap(), b.widgets) };
        let (w, note) = (sent("Words"), sent("Note"));
        assert!(w.1 && w.0["format"] == "monolith-share-v3" && w.0["content"] == json!({ "widgets.items": [{ "at": 0, "text": "One thing" }] }), "{}", w.0);
        assert!(!note.1 && note.0["format"] == "monolith-share-v2" && !note.0.to_string().contains("One thing"));
        let home_of = |n: &str| shared_pictures(Some(n), "A-1", 1280, 720, true).unwrap().0;
        assert!(home_of("Words") != home_of("Others") && home_of("Note") == home_of("Notes"));
        // (one for the site's tests: words, a picture that's see-through, a picture on the lock screen)
        if let Some(to) = std::env::var_os("MONOLITH_WORDS_SHARE") {
            let mut p = Pixmap::new(900, 900).unwrap();
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(240, 160, 40, 255);
            p.fill_path(&tiny_skia::PathBuilder::from_circle(450.0, 450.0, 380.0).unwrap(), &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            p.save_png(home.join("Pictures/disc.png")).unwrap();
            save("Others", json!({ "name": "Others", "data": { "wallpaper": { "path": "~/Pictures/green.png" }, "widgets": { "items": [
                { "type": "text", "x": 0.05, "y": 0.1, "w": 500, "h": 200, "opts": { "textContent": "Good morning,\nstay hydrated", "cyberLabel": "Note" } }, { "type": "clock", "x": 0.6, "y": 0.1 },
                { "type": "image", "x": 0.05, "y": 0.5, "w": 300, "h": 300, "opts": { "imagePath": "~/Pictures/disc.png" } }] },
                "lock": { "items": [{ "type": "image", "x": 0.1, "y": 0.1, "w": 300, "h": 200, "opts": { "imagePath": "~/Pictures/blue.png" } }] } } }));
            let b = crate::profiles::community::share::bundle(Some("Others"), &screens[0]).unwrap();
            assert!(b.widgets && b.lost == 0);
            std::fs::write(to, b.file).unwrap();
            std::fs::remove_file(home.join("Pictures/disc.png")).unwrap();
        }
        for n in ["Words", "Others", "Note", "Notes"] { std::fs::remove_file(crate::profiles::files().into_iter().find(|f| f.0 == n).unwrap().1).unwrap(); }
        assert!(shared_pictures(Some("Nobody"), "A-1", 1280, 720, true).is_err());

        assert_eq!(all_of(&home), before, "something in the home was touched");
        assert!(!std::fs::read_dir(dir()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("try-")), "a scratch folder was left");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(file_of(&key_of(&own), false, false)).unwrap().permissions().mode() & 0o777, 0o600);

        // the wallpaper it's over changed, or the one it keeps from you: drawn again
        let st = stamp(&own, 178, &now);
        picture(&home.join("Pictures/green.png"), (1, 2, 3));
        assert!(!fresh(&read_side(&key_of(&own)), &st, today()));
        assert_ne!(stamp(&keeps, 178, &json!({ "wallpaper": { "path": "/other.png" } })), stamp(&keeps, 178, &now));
        assert_eq!(stamp(&full, 178, &json!({ "wallpaper": { "path": "/other.png" } })), stamp(&full, 178, &now));
        prune(&[key_of(&own)]);
        assert!(file_of(&key_of(&own), true, false).exists() && !file_of(&key_of(&full), true, false).exists());
    }

    #[test]
    fn one_that_takes_too_long_is_stopped_and_cleaned_up() {
        if alone("one_that_takes_too_long_is_stopped_and_cleaned_up", &[("LOOK_LIMIT_MS", "5")]) { return; }
        let f = save("Slow", json!({ "name": "Slow", "data": {} }));
        make("Slow", &f, &[("A-1".into(), 1280, 720)], &json!({}));
        assert!(read_side(&key_of(&f))["failed"].is_u64());
        assert_eq!(std::fs::read_dir(dir()).unwrap().count(), 1, "only the note that it failed");
        // (a shell that was killed left one: gone at the next start, one in use stays)
        let mut c = Command::new("true").spawn().unwrap();
        let dead = c.id();
        c.wait().unwrap();
        let (gone, used) = (dir().join(format!("try-{dead}-0")), dir().join(format!("try-{}-9", std::process::id())));
        for d in [&gone, &used] { std::fs::create_dir_all(d.join("home")).unwrap(); }
        sweep();
        assert!(!gone.exists() && used.exists());
    }

    #[test]
    fn it_works_in_its_scratch_folder_or_not_at_all() {
        if alone("it_works_in_its_scratch_folder_or_not_at_all", &[]) { return; }
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let f = save("One", json!({ "name": "One", "data": { "bar": { "height": 50 } } }));
        assert!(crate::settings::replace_all(&json!({ "bar": { "height": 40 } })));
        let before = all_of(&home);
        let at = home.join(".cache/monolith/profile-shots/try-1-1");
        std::fs::create_dir_all(at.join("home/.config/monolith/profiles")).unwrap();
        // (its home is the real one: refused, whatever else is right)
        assert_eq!(main(Some(&at.to_string_lossy().into_owned())), 2);
        assert!(!crate::settings::rehearsing());
        let set = |inside: bool| for (k, d) in [("HOME", "home"), ("XDG_CONFIG_HOME", "home/.config"), ("XDG_STATE_HOME", "home/s"), ("XDG_CACHE_HOME", "home/c"), ("XDG_DATA_HOME", "home/d"), ("XDG_RUNTIME_DIR", "run")] {
            let _ = std::fs::create_dir_all(at.join(d));
            // (this run is this test alone, and nothing else in it reads them meanwhile)
            unsafe { std::env::set_var(k, if inside { at.join(d) } else { home.join(".config") }); }
        };
        set(true);
        assert!(crate::settings::rehearse(&at) && crate::settings::may_switch());
        std::fs::copy(&f, at.join("home/.config/monolith/profiles/One.json")).unwrap();
        assert!(crate::profiles::apply("One").is_ok());
        assert_eq!(crate::settings::path(), at.join("home/.config/monolith/next.json"));
        // (its folders pointed back at the real ones after all: nothing's switched)
        set(false);
        assert!(!crate::settings::may_switch() && crate::profiles::apply("One").is_err());
        // (and the kernel keeps it in)
        #[cfg(target_os = "linux")]
        {
            shut_in(&at);
            assert!(std::fs::write(at.join("in"), "x").is_ok() && std::fs::write("/dev/null", "x").is_ok());
            let kernel = unsafe { libc::syscall(444, std::ptr::null::<u8>(), 0usize, 1u32) } >= 1;
            if kernel {
                assert!(std::fs::write(home.join("out"), "x").is_err() && std::fs::remove_file(&f).is_err());
                assert!(!Command::new("rm").arg("-f").arg(&f).stderr(Stdio::null()).status().unwrap().success());
            }
        }
        unsafe { std::env::set_var("HOME", &home); }
        assert_eq!(all_of(&home), before);
    }

    #[test]
    fn a_card_fits_its_page() {
        let btns = [96.0, 96.0, 110.0, 40.0];
        for shape in [0.5, 1.25, 1.6, 16.0 / 9.0, 2.4] {
            for pad in [12.0, 16.0, 24.0] {
                for (w, btns) in [(864.0, btns), (700.0, btns), (560.0, btns), (420.0, btns), (300.0, btns), (864.0, [130.0, 150.0, 160.0, 40.0])] {
                    let words = |tw: f32| if tw < 200.0 { 90.0 } else { 55.0 };
                    let l = lay(w, shape, pad, &btns, words);
                    let mut all = vec![l.home, l.lock, [l.text[0], l.text[1], l.text[2], words(l.text[2])]];
                    all.extend(l.btns.iter().zip(btns).map(|(b, bw)| [b.0, b.1, bw, 40.0]));
                    for (i, a) in all.iter().enumerate() {
                        assert!(a[0] >= pad - 0.6 && a[1] >= pad - 0.6 && a[0] + a[2] <= w - pad + 0.6 && a[1] + a[3] <= l.h - pad + 0.6, "{w} {shape} {pad}: part {i} {a:?} out of {l:?}");
                        for (j, b) in all.iter().enumerate().skip(i + 1) {
                            assert!(a[0] + a[2] <= b[0] + 0.6 || b[0] + b[2] <= a[0] + 0.6 || a[1] + a[3] <= b[1] + 0.6 || b[1] + b[3] <= a[1] + 0.6, "{w} {shape} {pad}: {i} and {j} overlap in {l:?}");
                        }
                    }
                    assert_eq!(l.home[1..], [l.lock[1], l.lock[2], l.lock[3]]);
                }
            }
        }
        // (the usual page: the two pictures across the card, the words and the buttons in a row under them)
        let l = lay(864.0, 16.0 / 9.0, 12.0, &[96.0, 96.0, 96.0, 40.0], |_| 50.0);
        assert!(l.home[2] > 400.0 && l.lock[0] + l.lock[2] > 864.0 - 14.0, "{l:?}");
        assert!(l.text[1] > l.home[1] + l.home[3] && l.btns.iter().all(|b| b.1 > l.home[1] + l.home[3] && (b.1 - l.btns[0].1).abs() < 0.1), "{l:?}");
        // (a very wide one: no taller than TALL; a screen on its side too)
        assert!(lay(2400.0, 16.0 / 9.0, 12.0, &[96.0, 96.0, 96.0, 40.0], |_| 50.0).home[3] <= TALL);
        assert!(lay(864.0, 0.5, 12.0, &[96.0, 96.0, 96.0, 40.0], |_| 50.0).home[3] <= TALL);
    }

    #[test]
    fn the_screen_a_profile_is_drawn_for() {
        let s = vec![("A".to_string(), 1920, 1080), ("B".to_string(), 1080, 1920)];
        let on = |l: &[&str]| screen_for(&json!({ "widgets": { "items": l.iter().map(|n| json!({ "screen": n })).collect::<Vec<_>>() } }), &s);
        assert_eq!(on(&[]).0, "A");
        assert_eq!(on(&["B", "", "B"]).0, "A");
        assert_eq!(on(&["B", "A", "B"]).0, "A");
        assert_eq!(on(&["B", "C", "B"]), s[1]);
        assert_eq!(on(&["C", "C", "B"]), ("C".to_string(), 1920, 1080));
        assert_eq!(on(&["C", "B"]).0, "B");
        assert_eq!(fit(1920.0, 1080.0, 1000.0, 1000.0), (1000, 563));
        assert_eq!(fit(1080.0, 1920.0, 1000.0, 960.0), (540, 960));
    }
}
