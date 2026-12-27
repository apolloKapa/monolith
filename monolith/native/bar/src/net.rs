//! The one door to the internet (#70). Everything the shell itself asks online goes through here:
//! the weather and the place it's for, lyrics, covers, the GitHub widget, the wallpaper sites, the
//! community themes, translation, the text reader's models, update checks, the ping on the control
//! center and downloads in the widgets. Settings → General → Internet lookups off: the programs
//! that would ask are never started, whoever wants them, and the places that show something from
//! there say so. (What isn't the shell asking: your browser and apps opened from it, and what you
//! run in a terminal, an update or an installer.) `only_here` holds everybody to it.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub const KEY: &str = "internet.on";
/// said where something from the internet would be: short, and with where it's switched
pub const OFF: &str = "Internet lookups are off";
pub const WHERE: &str = "Internet lookups are off (Settings → General)";
/// under a heading that has already said it
pub const AGAIN: &str = "Switch them on in Settings → General to look here.";

/// a program that can't be there: starting it fails at once, as one that isn't installed does
const NOWHERE: &str = "/dev/null/internet-lookups-are-off";

/// whether lookups are switched off. (A settings file that can't be read just now changes nothing:
/// off stays off)
pub fn off() -> bool {
    static LAST: AtomicBool = AtomicBool::new(false);
    let v = crate::settings::raw();
    if v.is_object() { LAST.store(said_off(&v), Ordering::Relaxed); }
    LAST.load(Ordering::Relaxed)
}
fn said_off(v: &serde_json::Value) -> bool { v["internet"]["on"].as_bool() == Some(false) }

fn door(name: &str, off: bool) -> Command { Command::new(if off { NOWHERE } else { name }) }

/// a program that asks the internet: curl, ping, yt-dlp
pub fn program(name: &str) -> Command { door(name, off()) }
pub fn curl() -> Command { program("curl") }

/// curl to a service on this computer (Ollama): not the internet, so never switched off. Kept
/// to this computer: `path` goes on 127.0.0.1's own address, past any proxy
pub fn curl_here(port: u16, path: &str) -> Command {
    let mut c = Command::new("curl");
    c.args(["--proto", "=http", "--noproxy", "*"]).arg(format!("http://127.0.0.1:{port}{path}"));
    c
}

/// a script of Monolith's that may ask the internet (its git and curl) as well as do other work:
/// off, the script runs and those two get nowhere
pub fn script(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new("sh");
    c.arg(path);
    if off() { shut(&mut c); }
    c
}
fn shut(c: &mut Command) {
    for k in ["http_proxy", "https_proxy", "all_proxy", "HTTPS_PROXY", "ALL_PROXY"] { c.env(k, "http://127.0.0.1:9"); }
    for k in ["no_proxy", "NO_PROXY"] { c.env_remove(k); }
    c.env("GIT_ALLOW_PROTOCOL", "file").env("MONOLITH_OFFLINE", "1");
}

/// a program on this computer that listens on a port (OpenRGB's server): never further than here
pub type Here = std::net::TcpStream;
pub fn here(port: u16) -> Option<Here> {
    use std::time::Duration;
    let s = Here::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(600)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(4))).ok()?;
    let _ = s.set_nodelay(true);
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn on_unless_switched_off() {
        for v in [json!({}), json!({ "internet": {} }), json!({ "internet": { "on": true } }), json!({ "internet": { "on": null } })] { assert!(!said_off(&v), "{v}"); }
        assert!(said_off(&json!({ "internet": { "on": false } })));
    }

    #[test]
    fn off_nothing_starts() {
        assert_eq!(door("curl", false).get_program(), "curl");
        for name in ["curl", "ping", "yt-dlp"] { assert!(door(name, true).arg("https://example.invalid").output().is_err(), "{name}"); }
    }

    /// a script's git and curl get nowhere (no network is needed to see it: both refuse by themselves)
    #[test]
    fn off_a_scripts_git_is_refused() {
        let mut c = Command::new("sh");
        c.args(["-c", "git ls-remote https://example.invalid/x.git 2>&1; echo \"$https_proxy $MONOLITH_OFFLINE\""]);
        shut(&mut c);
        let Ok(o) = c.output() else { return };
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        assert!(t.contains("http://127.0.0.1:9 1"), "{t}");
        if crate::launcher::on_path("git") { assert!(t.contains("not allowed"), "{t}"); }
    }

    /// Nobody asks the internet on their own: the programs that can are named in this file alone,
    /// and the shell has no sockets of its own to the network
    #[test]
    fn only_here() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut seen = 0;
        let mut todo = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = todo.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten() {
                let p = f.path();
                if p.is_dir() { todo.push(p); continue; }
                if p.extension().is_none_or(|e| e != "rs") || p.file_name().is_some_and(|n| n == "net.rs") { continue; }
                seen += 1;
                let t = std::fs::read_to_string(&p).unwrap();
                for bad in ["curl", "wget", "ping", "yt-dlp", "aria2c", "gallery-dl", "ssh"] {
                    assert!(!t.contains(&format!("Command::new(\"{bad}\")")), "{}: {bad} goes through net.rs", p.display());
                }
                for bad in ["TcpStream", "UdpSocket", "ToSocketAddrs"] { assert!(!t.contains(bad), "{}: {bad} goes round net.rs", p.display()); }
            }
        }
        assert!(seen > 100, "looked at {seen} files");
    }
}
