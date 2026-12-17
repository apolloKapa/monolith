//! New versions of Monolith, looked for as the shell looks (shell/scripts/updates.sh check, a minute
//! after starting and then every updates.interval minutes, unless updates.check is off): a newer one
//! is said once (updates.announced), with Update, which runs the update in your terminal.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// `last`: when it last looked (or started); `every`: the minutes it waits, as last read
pub struct Updates { next: Instant, last: Instant, every: u64 }

/// Settings → Updates: Check every (minutes, 1 to 60; written as 20 or 20.0)
fn interval() -> u64 { crate::settings::get("updates.interval").as_f64().map_or(60, |m| m.round().max(1.0) as u64).clamp(1, 60) }

fn settings() -> serde_json::Value {
    (*crate::settings::current()).clone()
}

/// the shell's folder (its scripts and version), next to the entry file the helper uses
fn shell_dir() -> Option<PathBuf> { crate::helper::shell_dir() }

/// the update itself, in a terminal (the script's own update: the installer of the new version)
pub fn update() {
    let Some(dir) = shell_dir() else { return };
    let script = dir.join("scripts/updates.sh");
    // (a system package, NixOS's: updated with the system. Said, with the two commands that do it)
    let cmd = if crate::helper::packaged() { "monolith install; echo; echo 'You can close this window.'; read -r _" }
        else { "sh \"$1\" update \"$2\"; echo; echo 'Done. You can close this window.'; read -r _" };
    // (your terminal as words, the script and folder as arguments: nothing built into a shell line)
    let t = crate::launcher::terminal_argv();
    let Some((first, rest)) = t.split_first() else { return };
    crate::reap::bg(Command::new(first).args(rest).args(["sh", "-c", cmd, "_"]).arg(&script).arg(&dir).spawn());
}

impl Updates {
    /// looked for now (Settings → Updates & about: Check)
    pub fn check_now(&mut self) { self.next = Instant::now(); self.tick(); }

    pub fn new() -> Updates {
        // (Bedrock updated under a session that's still on the old one: said once a login)
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(12));
            if !crate::umbriel::bedrock_outdated() { return; }
            let mark = crate::secure::runtime_dir().join("monolith-bedrock-outdated");
            if mark.exists() || !crate::secure::write_private(&mark, b"said") { return; }
            crate::reap::bg(Command::new("notify-send").args(["-a", "Monolith", "-i", "system-software-update",
                crate::i18n::tr("Log out and back in to finish the update"),
                crate::i18n::tr("Bedrock was updated, but the one that's running is still the old one: its new keys and fixes come with your next login.")]).spawn());
        });
        Updates { next: Instant::now() + Duration::from_secs(60), last: Instant::now(), every: interval() }
    }

    /// looked at every second: due, it checks on a thread
    pub fn tick(&mut self) {
        // (the interval changed: the next check by the new one, from the last. Shortened from an
        // hour to a minute just after a check, it still waited the hour (#339))
        let every = interval();
        if every != self.every {
            self.every = every;
            self.next = self.next.min(self.last + Duration::from_secs(every * 60));
        }
        if Instant::now() < self.next { return; }
        let v = settings();
        self.last = Instant::now();
        self.next = Instant::now() + Duration::from_secs(every * 60);
        if v["updates"]["check"].as_bool() == Some(false) { return; }
        let Some(dir) = shell_dir() else { return };
        // (installed by Nix: updated with the flake, never by itself)
        if dir.canonicalize().is_ok_and(|d| d.starts_with("/nix/store")) { return; }
        std::thread::spawn(move || check(&dir));
    }
}

/// a newer Monolith is out (the last check found one): the bar's Monolith updates module lights up
pub static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings is open on its About page (set by the window as it draws)
pub static ABOUT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn check(dir: &std::path::Path) {
    let Ok(o) = Command::new("sh").arg(dir.join("scripts/updates.sh")).arg("check").arg(dir).output() else { return };
    let text = String::from_utf8_lossy(&o.stdout).to_string();
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    // (the bar's dot, About and its changelog all from this one answer (#337); up to date:
    // the waiting update's changelog forgotten; offline (2) or failed: left as it was)
    crate::pages::about_found(&text, o.status.code().unwrap_or(-1));
    let Some(head) = lines.first().and_then(|l| l.strip_prefix('@')) else { return };
    let mut parts = head.split(' ');
    let (ver, commit) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let key = if commit.is_empty() { ver } else { commit };
    if key.is_empty() || settings()["updates"]["announced"].as_str() == Some(key) { return; }
    // (not while you're on Settings → About, which shows it with the Update button: counted as told)
    if ABOUT_OPEN.load(std::sync::atomic::Ordering::Relaxed) { crate::settings::write("updates.announced", key.into()); return; }
    // (one notice up for it at a time; counted as told only once it was shown. Kept as told before
    // notify-send ran, a notice that failed meant no word of that update ever (#338))
    static SHOWING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    if SHOWING.lock().is_ok_and(|s| *s == key) { return; }
    if let Ok(mut s) = SHOWING.lock() { *s = key.to_string(); }
    struct Done; impl Drop for Done { fn drop(&mut self) { if let Ok(mut s) = SHOWING.lock() { s.clear(); } } }
    let _done = Done;
    let mine = std::fs::read_to_string(dir.join("../version.txt")).unwrap_or_default().trim().to_string();
    let title = if !ver.is_empty() && !["new", "git"].contains(&ver) && ver != mine { crate::i18n::trf("A new version of Monolith ({})", &[&ver]) } else { "A new version of Monolith".into() };
    // (each change's title: the line up to its tab, the rest of its description after it)
    let log: Vec<&str> = lines[1..].iter().map(|l| l.split('\t').next().unwrap_or(l)).collect();
    let body = match log.len() { 0 => "Open Settings → About to see it".to_string(), 1 => crate::i18n::trf("1 change: {}", &[&log[0]]), n => crate::i18n::trf("{} changes, the latest: {}", &[&n, &log[n - 1]]) };
    let answer = Command::new("notify-send").args(["-a", "Monolith", "-i", "system-software-update", "-A", "update=Update", "-A", "later=Later", "--wait", &title, &body]).output();
    let Ok(a) = answer else { return };
    if !a.status.success() { return; }
    crate::settings::write("updates.announced", key.into());
    if String::from_utf8_lossy(&a.stdout).trim() == "update" { update(); }
}
