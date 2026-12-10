//! Sound effects (Settings → Sound → Sound effects), as the shell's core/Sounds.qml had them: short
//! sounds for clicks, switches, menus, typing in Monolith's fields, windows opening and closing,
//! apps starting, workspaces, volume steps, screenshots, locking, wallpapers, notifications going,
//! the charger. From a pack (shell/sounds/<pack>/<event>.wav, made by tools/make_sounds.py) or your
//! own folder with files of the same names; off unless switched on, every event on its own
//! (sounds.events). Played by scripts/play.sh (pw-play, paplay, ffplay or aplay: no audio library
//! here), a burst of the same sound once. And the notification sound (notifications.sound…): one of
//! Monolith's tones, the pack's chime, the system's or your own file; urgent ones an alert.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use serde_json::Value;

/// the packs that come with Monolith: (id, name)
pub const PACKS: &[(&str, &str)] = &[("soft", "Soft"), ("glass", "Glass"), ("pop", "Pop"), ("wood", "Wood"), ("custom", "Your own folder")];

/// the events: (id, name)
pub const EVENTS: &[(&str, &str)] = &[
    ("click", "Clicks"), ("toggle-on", "Switching on"), ("toggle-off", "Switching off"), ("drop", "Dropping"),
    ("open", "Opening a menu"), ("close", "Closing a menu"), ("type", "Typing"), ("erase", "Erasing"),
    ("window-open", "A window opening"), ("window-close", "A window closing"), ("launch", "Starting an app"), ("workspace", "Switching workspaces"),
    ("dismiss", "Dismissing a notification"), ("tick", "Volume and brightness steps"), ("shutter", "Screenshots"),
    ("lock", "Locking"), ("unlock", "Unlocking"), ("error", "Something went wrong"), ("wallpaper", "Wallpaper changes"),
    ("plug", "Charger plugged in"), ("unplug", "Charger unplugged"),
];

/// (the switches before there was one for every event: a kind covered a few)
pub fn legacy(name: &str) -> Option<&'static str> {
    Some(match name { "click" => "clicks", "toggle-on" | "toggle-off" => "switches", "open" | "close" => "menus", "drop" => "drops", "tick" => "volume",
        "workspace" => "workspaces", "shutter" => "screenshots", "lock" | "unlock" => "lock", "type" | "erase" => "typing", _ => return None })
}

#[derive(Default)]
pub struct Sounds {
    on: bool,
    volume: f64,
    dir: String,
    events: Value,
    script: String,
    base: String,
    last: HashMap<String, Instant>,
    notif: Value,
    /// the welcome tour's intro while it plays (stopped when you move on)
    intro: Option<std::process::Child>,
    /// next.json's time when read (read again when it changes)
    stamp: Option<SystemTime>,
    born: Option<Instant>,
    /// the effects playing now: each one waited for once it ends. They never were, and every
    /// sound played left a dead process behind for as long as the shell ran
    playing: Vec<std::process::Child>,
}

/// sounds asked for so far (played or not): a click with nothing else to say anything plays
/// "click" (`asked`, `click_if_quiet`)
static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn asked() -> u64 { ASKED.load(std::sync::atomic::Ordering::Relaxed) }
/// a press on something that can be clicked: its "click", unless it played a sound of its own
/// (opening, switching, closing…) since `before`. Most menus had no sound of their own when
/// clicked: the effects were heard in Settings and a few tools only
pub fn click_if_quiet(before: u64) { if asked() == before { play("click"); } }

fn all() -> &'static Mutex<Sounds> { static S: OnceLock<Mutex<Sounds>> = OnceLock::new(); S.get_or_init(|| Mutex::new(Sounds::default())) }
fn with<R>(f: impl FnOnce(&mut Sounds) -> R) -> R { let mut g = all().lock().unwrap_or_else(|e| e.into_inner()); g.fresh(); f(&mut g) }

/// the players that ended collected every second while any play (they were only when the next
/// sound came: the last ones stayed in the process table as zombies, pw-play's among them)
fn sweep_soon() {
    static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ON.swap(true, std::sync::atomic::Ordering::AcqRel) { return; }
    let _ = std::thread::Builder::new().name("sounds-reap".into()).spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let mut g = all().lock().unwrap_or_else(|e| e.into_inner());
        g.playing.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        if g.intro.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) { g.intro = None; }
        if g.playing.is_empty() && g.intro.is_none() { ON.store(false, std::sync::atomic::Ordering::Release); return; }
    });
}

/// the settings read and the clock started (at the shell's start)
pub fn start() { with(|_| {}); }
/// an event's sound (when the effects, and it, are on)
pub fn play(name: &str) { with(|s| s.play(name)); }
/// a key typed in one of Monolith's fields (erasing has its own sound)
pub fn key(erase: bool) { with(|s| s.play(if erase { "erase" } else { "type" })); }
/// what happens around the shell (windows, workspaces): not in its first seconds, while the
/// lists fill in
pub fn ambient(name: &str) { with(|s| if s.born.is_some_and(|b| b.elapsed().as_secs() >= 4) { s.play(name) }); }
/// a notification's sound: its style's (urgent ones an alert)
pub fn notify(urgent: bool) { with(|s| s.notify(urgent)); }
/// the welcome tour's sounds (sounds/welcome: intro, step, done): heard even with the effects off,
/// at their volume when they're on
pub fn welcome(name: &str) {
    with(|s| {
        if let Some(mut c) = s.intro.take() { let _ = c.kill(); let _ = c.wait(); }
        let v = if s.on { s.volume } else { 0.6 };
        if v <= 0.0 || s.script.is_empty() { return; }
        let c = std::process::Command::new("sh").arg(&s.script).arg(format!("{v:.2}")).arg(format!("{}/welcome/{name}.wav", s.base))
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok();
        if name == "intro" { s.intro = c; } else if let Some(c) = c { s.playing.push(c); }
        sweep_soon();
    });
}
/// the intro stopped (the tour skipped or closed)
pub fn welcome_stop() { with(|s| if let Some(mut c) = s.intro.take() { let _ = c.kill(); let _ = c.wait(); }); }
/// an event's sound heard from Settings (its Play button), whether or not it's switched on
pub fn hear(name: &str) { with(|s| { let gain = match name { "type" | "erase" => 0.45, "tick" => 0.8, _ => 1.0 }; let f = format!("{}/{name}.wav", s.dir); s.file(&f, s.volume.max(0.15) * gain, ""); }); }
/// a notification's sound heard from Settings (Play, Urgent)
pub fn hear_notify(urgent: bool) { with(|s| s.notify(urgent)); }
/// a pack heard (Settings)
pub fn demo() { with(|s| s.demo()); }
/// whether a notification arriving makes a sound (and while something's fullscreen)
pub fn notify_on(fullscreen: bool) -> bool {
    with(|s| s.notif["sound"].as_bool() != Some(false) && (!fullscreen || s.notif["fullscreenSound"].as_bool() == Some(true)))
}

impl Sounds {
    /// the settings read again when they've changed
    fn fresh(&mut self) {
        let t = crate::settings::stamp().map(|s| s.0);
        if self.born.is_some() && t == self.stamp { return; }
        self.born.get_or_insert_with(Instant::now);
        self.stamp = t;
        let v: Value = (*crate::settings::raw()).clone();
        self.load(&v);
    }

    fn load(&mut self, v: &Value) {
        self.notif = v["notifications"].clone();
        let s = &v["sounds"];
        self.on = s["enabled"].as_bool() == Some(true);
        self.volume = s["volume"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
        self.events = s["events"].clone();
        let data = crate::helper::shell_dir().unwrap_or_default();
        self.base = data.join("sounds").to_string_lossy().to_string();
        self.script = data.join("scripts/play.sh").to_string_lossy().to_string();
        let pack = s["pack"].as_str().filter(|p| PACKS.iter().any(|x| x.0 == *p)).unwrap_or("soft").to_string();
        let custom = s["customDir"].as_str().unwrap_or("").replacen('~', &std::env::var("HOME").unwrap_or_default(), 1);
        self.dir = if pack == "custom" && !custom.is_empty() { custom } else { format!("{}/{}", self.base, if pack == "custom" { "soft" } else { &pack }) };
    }

    fn event_on(&self, name: &str) -> bool {
        if let Some(b) = self.events[name].as_bool() { return b; }
        !legacy(name).is_some_and(|k| self.events[k].as_bool() == Some(false))
    }

    fn play(&mut self, name: &str) {
        ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if !self.on || self.volume <= 0.0 || !self.event_on(name) { return; }
        // (a burst of the same sound plays once)
        if self.last.get(name).is_some_and(|t| t.elapsed().as_millis() < 35) { return; }
        self.last.insert(name.to_string(), Instant::now());
        let gain = match name { "type" | "erase" => 0.45, "tick" => 0.8, _ => 1.0 };
        let f = format!("{}/{name}.wav", self.dir);
        self.file(&f, self.volume * gain, "");
    }

    /// a file played (the fallback when it isn't there)
    fn file(&mut self, f: &str, v: f64, fallback: &str) {
        ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.script.is_empty() { return; }
        // (those that ended waited for; pressed fast, the oldest still sounding cut short past a
        // few at once, so a burst of clicks stays clicks and not a pile of streams)
        self.playing.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        while self.playing.len() >= 6 { let mut c = self.playing.remove(0); let _ = c.kill(); let _ = c.wait(); }
        if let Ok(c) = std::process::Command::new("sh").arg(&self.script).arg(format!("{:.2}", v.clamp(0.0, 1.0))).arg(f).arg(fallback)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { self.playing.push(c); sweep_soon(); }
    }

    /// the chosen pack heard: a little tune of it
    fn demo(&self) {
        ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = self.dir.clone();
        let (script, v) = (self.script.clone(), self.volume.max(0.1));
        std::thread::spawn(move || {
            for e in ["open", "toggle-on", "click", "close"] {
                if let Ok(mut c) = std::process::Command::new("sh").arg(&script).arg(format!("{v:.2}")).arg(format!("{dir}/{e}.wav")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { std::thread::spawn(move || { let _ = c.wait(); }); }
                std::thread::sleep(std::time::Duration::from_millis(170));
            }
        });
    }

    /// a notification's sound (whether the effects are on or not)
    fn notify(&mut self, urgent: bool) {
        let n = &self.notif;
        let style = n["soundStyle"].as_str().map(String::from).unwrap_or_else(|| if n["soundFile"].as_str().is_some_and(|f| !f.is_empty()) { "file".into() } else { "tone".into() });
        let vol = n["soundVolume"].as_f64().unwrap_or(0.8).clamp(0.05, 1.0);
        let tones = ["chime", "glass", "bubble", "marimba", "soft"];
        let tone_name = if urgent { "alert" } else { n["tone"].as_str().filter(|t| tones.contains(t)).unwrap_or("chime") };
        let tone = format!("{}/notify/{tone_name}.wav", self.base);
        match style.as_str() {
            "pack" => self.file(&format!("{}/{}.wav", self.dir, if urgent { "error" } else { "notify" }), vol, &tone),
            "tone" => self.file(&tone, vol, ""),
            _ => {
                let own = if style == "file" { n["soundFile"].as_str().unwrap_or("").to_string() } else { String::new() };
                let f = if !own.is_empty() && !urgent { own } else if urgent { crate::helper::data_file("sounds/freedesktop/stereo/dialog-warning.oga") } else { crate::helper::data_file("sounds/freedesktop/stereo/message.oga") };
                self.file(&f, vol, &tone);
            }
        }
    }
}

/// the charger: in or not (a laptop's mains supply); None without one
pub fn on_mains() -> Option<bool> {
    #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
    return crate::bsdsys::apm().map(|a| a.mains);
    #[allow(unreachable_code)]
    let rd = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if std::fs::read_to_string(p.join("type")).is_ok_and(|t| t.trim() == "Mains") {
            return std::fs::read_to_string(p.join("online")).ok().map(|o| o.trim() == "1");
        }
    }
    None
}
