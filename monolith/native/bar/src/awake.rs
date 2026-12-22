//! Stay awake (the bar's coffee cup) from one start of the shell to the next. Normally it's off
//! until you click it; "Stay awake from login" has it on from the start of each session (#71). What
//! you clicked is noted in the runtime folder for this session, so a restarted shell (an update, a
//! crash) neither forgets it nor switches it on again after you switched it off.

use std::path::{Path, PathBuf};

pub const KEY: &str = "idle.awakeFromLogin";

/// this session: the window manager's own socket, made anew each time it starts. (The runtime
/// folder alone isn't enough: it can outlive a session)
fn session() -> String {
    let wl = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let p = if wl.starts_with('/') { PathBuf::from(wl) } else { crate::secure::runtime_dir().join(wl) };
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).map(|m| format!("{}-{}-{}", m.ino(), m.mtime(), m.mtime_nsec())).unwrap_or_default()
}

fn file() -> PathBuf { crate::secure::runtime_dir().join("monolith-native-awake") }

/// what was noted for this session: on, off, or nothing yet
fn noted(f: &Path, session: &str) -> Option<bool> {
    let t = std::fs::read_to_string(f).ok()?;
    let (s, on) = t.trim().rsplit_once(' ')?;
    (s == session && !session.is_empty()).then_some(on == "1")
}

fn write(f: &Path, session: &str, on: bool) { let _ = std::fs::write(f, format!("{session} {}\n", on as u8)); }

fn start(f: &Path, session: &str, from_login: bool) -> bool {
    let on = noted(f, session).unwrap_or(from_login);
    write(f, session, on);
    on
}

/// whether it's on as the shell starts
pub fn at_start() -> bool { start(&file(), &session(), crate::settings::get(KEY).as_bool() == Some(true)) }

/// switched by you
pub fn note(on: bool) { write(&file(), &session(), on); }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn on_from_login_but_a_restart_keeps_what_you_clicked() {
        let f = std::env::temp_dir().join(format!("monolith-awake-test-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        // (as it always was: off, by hand)
        assert!(!start(&f, "1-2", false));
        write(&f, "1-2", true);
        assert!(start(&f, "1-2", false), "clicked on, the shell restarted");
        assert!(!start(&f, "1-3", false), "the next login");
        // (from login)
        assert!(start(&f, "1-4", true));
        write(&f, "1-4", false);
        assert!(!start(&f, "1-4", true), "switched off, the shell restarted");
        assert!(start(&f, "1-5", true), "the next login");
        let _ = std::fs::remove_file(&f);
    }
}
