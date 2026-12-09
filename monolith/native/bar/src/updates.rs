//! New versions of Monolith, looked for as the shell looks (shell/scripts/updates.sh check, a minute
//! after starting and then every updates.interval minutes, unless updates.check is off): a newer one
//! is said once (updates.announced), with Update, which runs the update in your terminal.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Updates { next: Instant }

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

    pub fn new() -> Updates { Updates { next: Instant::now() + Duration::from_secs(60) } }

    /// looked at every second: due, it checks on a thread
    pub fn tick(&mut self) {
        if Instant::now() < self.next { return; }
        let v = settings();
        let every = v["updates"]["interval"].as_u64().unwrap_or(60).clamp(1, 60);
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
    // (up to date: the waiting update's changelog forgotten; offline (2): left as it was)
    let Some(head) = lines.first().and_then(|l| l.strip_prefix('@')) else { if o.status.code() == Some(0) { WAITING.store(false, std::sync::atomic::Ordering::Relaxed); crate::pages::upcoming_found(false); } return };
    WAITING.store(true, std::sync::atomic::Ordering::Relaxed);
    // (what the update brings: fetched for Settings → About's changelog)
    crate::pages::upcoming_found(true);
    let mut parts = head.split(' ');
    let (ver, commit) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let key = if commit.is_empty() { ver } else { commit };
    if key.is_empty() || settings()["updates"]["announced"].as_str() == Some(key) { return; }
    crate::settings::write("updates.announced", key.into());
    // (not while you're on Settings → About, which shows it with the Update button: counted as told)
    if ABOUT_OPEN.load(std::sync::atomic::Ordering::Relaxed) { return; }
    let mine = std::fs::read_to_string(dir.join("../version.txt")).unwrap_or_default().trim().to_string();
    let title = if !ver.is_empty() && !["new", "git"].contains(&ver) && ver != mine { crate::i18n::trf("A new version of Monolith ({})", &[&ver]) } else { "A new version of Monolith".into() };
    // (each change's title: the line up to its tab, the rest of its description after it)
    let log: Vec<&str> = lines[1..].iter().map(|l| l.split('\t').next().unwrap_or(l)).collect();
    let body = match log.len() { 0 => "Open Settings → About to see it".to_string(), 1 => format!("1 change: {}", log[0]), n => format!("{n} changes, the latest: {}", log[n - 1]) };
    let answer = Command::new("notify-send").args(["-a", "Monolith", "-i", "system-software-update", "-A", "update=Update", "-A", "later=Later", "--wait", &title, &body]).output();
    if answer.is_ok_and(|a| String::from_utf8_lossy(&a.stdout).trim() == "update") { update(); }
}
