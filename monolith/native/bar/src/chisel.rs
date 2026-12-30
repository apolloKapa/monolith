//! Chisel, the autoclicker: an app of its own since 8.2.8 (monolith/native/chisel), installed and
//! taken out as Strata and Vessel are (Settings → Apps → Extras, `monolith chisel install`). Up to
//! 8.2.7 it was a part of this shell. What's left here: whether it's installed, and its commands
//! for the menus, a shortcut and the lock.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// the program: Monolith's own install, else one of yours on the PATH
pub fn program() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let own = std::env::var_os("XDG_BIN_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/bin")).join("chisel");
    if own.is_file() { return Some(own); }
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).filter(|d| d.is_absolute()).map(|d| d.join("chisel")).find(|p| p.is_file()))
}

/// installed? (asked by the menus at every drawing: looked up every few seconds)
pub fn installed() -> bool {
    static SEEN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, on)) = *s { if at.elapsed() < Duration::from_secs(3) { return on; } }
    let on = program().is_some();
    *s = Some((Instant::now(), on));
    on
}

/// told `what` ("" or "show": its window; toggle, start, stop). Not installed: nothing
pub fn run(what: &str) {
    let Some(p) = program() else { return };
    let mut c = std::process::Command::new(p);
    match what { "" | "show" | "open" => {} "toggle" | "start" | "stop" => { c.arg(what); } _ => return }
    crate::reap::bg(c.stdin(std::process::Stdio::null()).spawn());
}

/// the screen locks: no click goes on behind the lock
pub fn stop() { run("stop"); }
