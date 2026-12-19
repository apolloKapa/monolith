//! org.freedesktop.FileManager1: how browsers ("Show in folder"), the desktop shell and other apps
//! ask the file manager to show a folder, or a file in its folder. `strata --service` owns the
//! name (D-Bus starts it on the first call, from its .service file) and opens a window per call;
//! it goes away by itself after a few quiet minutes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::util;

const NAME: &str = "org.freedesktop.FileManager1";
const QUIET: u64 = 300;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// a window of ours, opened by itself (with the activation token, so it is given the focus)
fn open(args: Vec<String>, token: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.args(args);
    if !token.is_empty() {
        c.env("XDG_ACTIVATION_TOKEN", token).env("DESKTOP_STARTUP_ID", token);
    }
    let _ = util::spawn_detached(&mut c);
}

/// the local paths among the addresses (file:// ones, or plain paths): all of them, not the first
/// 16 (#610), up to `most`
fn paths(uris: &[String], most: usize) -> Vec<String> {
    uris.iter()
        .filter_map(|u| if u.starts_with('/') { Some(PathBuf::from(u)) } else { util::path_of_uri(u) })
        .filter(|p| p.exists() || p.parent().is_some_and(|d| d.is_dir()))
        .take(most)
        // (passed on as addresses: decoded exactly, a name ending in a space kept (plain, it was
        // trimmed, and "report " became "report" (#717)), and one that isn't text too)
        .map(|p| util::uri_of(&p))
        .collect()
}

struct Fm1 {
    last: Arc<AtomicU64>,
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Fm1 {
    fn show_folders(&self, uris: Vec<String>, startup_id: &str) {
        self.last.store(now(), Ordering::Relaxed);
        // (each folder a tab: a few hundred at most)
        let p = paths(&uris, 256);
        if !p.is_empty() {
            open(p, startup_id);
        }
    }

    fn show_items(&self, uris: Vec<String>, startup_id: &str) {
        self.last.store(now(), Ordering::Relaxed);
        let p = paths(&uris, 100_000);
        if !p.is_empty() {
            open(std::iter::once("--select".to_string()).chain(p).collect(), startup_id);
        }
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: &str) {
        self.last.store(now(), Ordering::Relaxed);
        let p = paths(&uris, 100_000);
        if !p.is_empty() {
            open(std::iter::once("--properties".to_string()).chain(p).collect(), startup_id);
        }
    }
}

/// serves the name until it has been quiet a while; Err when the name could not be had
pub fn run() -> Result<(), String> {
    let last = Arc::new(AtomicU64::new(now()));
    let _conn = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.name(NAME))
        .and_then(|b| b.serve_at("/org/freedesktop/FileManager1", Fm1 { last: last.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("couldn't take {NAME} on the session bus: {e}"))?; // (not words)
    while now().saturating_sub(last.load(Ordering::Relaxed)) < QUIET {
        std::thread::sleep(Duration::from_secs(5));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_paths() {
        let d = std::env::temp_dir();
        let f = d.join("strata-svc-test.txt");
        std::fs::write(&f, "x").unwrap();
        let got = paths(&[util::uri_of(&f), f.to_string_lossy().into_owned(), "https://example.org/a".into(), "file:///no/such/place/at/all".into()], 16);
        let _ = std::fs::remove_file(&f);
        assert_eq!(got, vec![util::uri_of(&f); 2]);
        // (a name ending in a space comes back exactly (#717))
        let sp = d.join("strata-svc report ");
        assert_eq!(util::path_of_uri(&paths(&[util::uri_of(&sp)], 16)[0]), Some(sp));
    }
}
