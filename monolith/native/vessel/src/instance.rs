//! One Vessel at a time: starting it again (menu, dock, file manager) brings back the running one, which may
//! be hidden in the tray, and hands it the files. The same socket and message as the Python Vessel's.

use crate::store::Settings;
use crate::ui::app::AppEvent;
use crate::util;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// an installer to run, as it was set up in the run window (or with what Settings say)
#[derive(Clone, Debug, PartialEq)]
pub struct Install {
    pub path: String,
    pub name: String,
    /// "proton" or "wine"
    pub runner: String,
    /// which one ("": the default)
    pub version: String,
    /// for the game it installs
    pub mangohud: bool,
    pub gamemode: bool,
}

impl Install {
    pub fn new(path: &str, name: &str, s: &Settings) -> Self {
        let runner = if s.windows_runner == "wine" { "wine" } else { "proton" };
        Install { path: path.into(), name: name.into(), runner: runner.into(), version: String::new(), mangohud: false, gamemode: false }
    }

    fn to_json(&self) -> Value {
        json!({"path": self.path, "name": self.name, "runner": self.runner, "version": self.version,
               "mangohud": self.mangohud, "gamemode": self.gamemode})
    }

    fn from_json(v: &Value) -> Option<Self> {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let b = |k: &str| v[k].as_bool().unwrap_or(false);
        let i = Install { path: s("path"), name: s("name"), runner: s("runner"), version: s("version"), mangohud: b("mangohud"), gamemode: b("gamemode") };
        (util::isfile(&i.path) && !i.name.trim().is_empty() && ["proton", "wine"].contains(&i.runner.as_str())).then_some(i)
    }
}

pub fn socket_path() -> String {
    let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("/tmp/vessel-{}", unsafe { libc::getuid() }));
    util::join(&dir, "vessel.sock")
}

pub enum Start {
    /// another Vessel is running: it was told to show itself, and to take the files or the installer
    HandedOver,
    /// this is the one: what it listens on (None: it can't, so later starts won't find it)
    First(Option<UnixListener>),
}

/// hands `paths` (or an installer) to the Vessel that's running, or becomes it
pub fn start(paths: &[String], install: Option<&Install>) -> Start {
    let path = socket_path();
    let _ = std::fs::create_dir_all(util::dirname(&path));
    // (one start at a time from here: two at once both found nobody, and the second took the first's socket)
    let _lock = util::lock_file(&format!("{path}.lock"), 5.0);
    match UnixStream::connect(&path) {
        Ok(c) => {
            if hand_over(c, paths, install).is_ok() {
                return Start::HandedOver;
            }
        }
        // nobody listens on it: there's none yet, or it's left from a crash
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => {}
        // (somebody's there but can't be reached: the socket is theirs)
        Err(e) => {
            eprintln!("vessel: {path}: {e}");
            return Start::First(None);
        }
    }
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return Start::First(None) };
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    *OWN.lock().unwrap() = file_id(&path);
    Start::First(Some(listener))
}

fn hand_over(mut c: UnixStream, paths: &[String], install: Option<&Install>) -> std::io::Result<()> {
    c.set_write_timeout(Some(Duration::from_secs(1)))?;
    let msg = match install {
        // (the path too: an older Vessel that's still running only knows those, and asks about it)
        Some(i) => json!({"show": true, "paths": [i.path], "install": i.to_json()}),
        None => json!({"show": true, "paths": paths}),
    };
    c.write_all(format!("{msg}\n").as_bytes())
}

/// what another start asked for
fn message(data: &[u8]) -> AppEvent {
    let msg: Value = serde_json::from_slice(data).unwrap_or_default();
    if let Some(i) = Install::from_json(&msg["install"]) {
        return AppEvent::Install(i);
    }
    AppEvent::Show(msg["paths"].as_array().map(|a| {
        a.iter().filter_map(|p| p.as_str()).filter(|p| util::exists(p)).map(String::from).collect()
    }).unwrap_or_default())
}

/// listens for other starts; their messages arrive as AppEvent::Show or Install
pub fn listen(listener: UnixListener, tx: Sender<AppEvent>, wake: Arc<Mutex<Option<egui::Context>>>) {
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let _ = conn.set_read_timeout(Some(Duration::from_secs(1)));
            let mut data = Vec::new();
            let mut buf = [0u8; 65536];
            while !data.ends_with(b"\n") && data.len() < 1 << 20 {
                match conn.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => data.extend_from_slice(&buf[..n]),
                }
            }
            if tx.send(message(&data)).is_err() {
                return;
            }
            if let Some(c) = wake.lock().unwrap().as_ref() {
                c.request_repaint();
            }
        }
    });
}

/// this Vessel's own socket (its device and inode), while it's the running one
static OWN: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn file_id(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// stops being the running Vessel. Takes away its own socket only: after a restart the one there is the new
/// Vessel's
pub fn close() {
    let own = OWN.lock().unwrap().take();
    if own.is_some() && own == file_id(&socket_path()) {
        let _ = std::fs::remove_file(socket_path());
    }
}

/// this Vessel's socket, out of the way while a new one starts (restart)
pub struct Aside(Option<String>);

/// moves this Vessel's own socket aside: the next start becomes the running Vessel. This one still listens on it
pub fn step_aside() -> Aside {
    let path = socket_path();
    let _lock = util::lock_file(&format!("{path}.lock"), 5.0);
    let own = *OWN.lock().unwrap();
    let aside = format!("{path}.{}", std::process::id());
    Aside((own.is_some() && own == file_id(&path) && std::fs::rename(&path, &aside).is_ok()).then_some(aside))
}

impl Aside {
    /// the new one runs: this one's socket isn't needed any more
    pub fn leave(self) {
        if let Some(aside) = self.0 {
            let _ = std::fs::remove_file(aside);
            *OWN.lock().unwrap() = None;
        }
    }

    /// the new one didn't start: this is the running Vessel again
    pub fn back(self) {
        let Some(aside) = self.0 else { return };
        let path = socket_path();
        let _lock = util::lock_file(&format!("{path}.lock"), 5.0);
        // (somebody started another one in between: that's the one now)
        if UnixStream::connect(&path).is_ok() || std::fs::rename(&aside, &path).is_err() {
            let _ = std::fs::remove_file(aside);
            *OWN.lock().unwrap() = None;
        }
    }
}

/// waits a moment for a new Vessel to become the running one. Why it didn't, when it ended instead
pub fn wait_for_next(mut child: std::process::Child) -> Option<String> {
    let end = std::time::Instant::now() + Duration::from_secs(4);
    let why = loop {
        if util::lexists(&socket_path()) {
            break None;
        }
        match child.try_wait() {
            Ok(Some(st)) if st.success() => break Some("it ended at once".to_string()),
            Ok(Some(st)) => break Some(format!("it ended at once ({st})")),
            _ => {}
        }
        // (still starting, on a slow disk: it'll get there)
        if std::time::Instant::now() >= end {
            break None;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    if why.is_none() {
        crate::runners::reap(child);
    }
    why
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn an_installer_goes_to_the_vessel_that_runs() {
        let h = scratch::home();
        let exe = scratch::put(&util::join(&h.dir, "setup.exe"), "MZ");
        let Start::First(Some(listener)) = start(&[], None) else { panic!("it's the first") };
        let (tx, rx) = std::sync::mpsc::channel();
        listen(listener, tx, Default::default());
        let own = file_id(&socket_path());
        // Install in the run window: what was picked there arrives, and the socket is still the window's
        let i = Install { path: exe.clone(), name: "My game".into(), runner: "wine".into(), version: "/w/bin/wine".into(), mangohud: true, gamemode: false };
        assert!(matches!(start(&[], Some(&i)), Start::HandedOver));
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            AppEvent::Install(got) => assert_eq!(got, i),
            _ => panic!("not an installer"),
        }
        assert_eq!(file_id(&socket_path()), own);
        assert!(matches!(start(std::slice::from_ref(&exe), None), Start::HandedOver));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), AppEvent::Show(p) if p == [exe.clone()]));
        // an installer it can't run is left at the file
        let odd = format!("{{\"paths\": [\"{exe}\"], \"install\": {{\"path\": \"{exe}\", \"name\": \"x\", \"runner\": \"native\"}}}}");
        assert!(matches!(message(odd.as_bytes()), AppEvent::Show(p) if p.len() == 1));
        // closing takes its own socket away, and never another's
        std::fs::remove_file(socket_path()).unwrap();
        let _new = UnixListener::bind(socket_path()).unwrap();
        close();
        assert!(util::exists(&socket_path()));
    }

    #[test]
    fn a_socket_left_from_a_crash_is_taken_over() {
        let _h = scratch::home();
        drop(UnixListener::bind(socket_path()).unwrap());
        assert!(matches!(start(&[], None), Start::First(Some(_))));
        close();
        assert!(!util::lexists(&socket_path()));
    }
}
