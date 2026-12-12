//! The files you copied or cut. Kept here, and offered to the rest of the desktop as a list of
//! file addresses (text/uri-list, through wl-copy or xclip when there is one), so files copied
//! here paste in another file manager and theirs paste here.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::util;

#[derive(Default)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    /// the list as it was offered to the desktop: the same list read back is ours
    offered: String,
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// tests and the offscreen screenshots never touch the real clipboard
fn live() -> bool {
    !cfg!(test) && std::env::var_os("STRATA_NO_CLIPBOARD").is_none()
}

fn offer(mime: &str, text: &str) {
    if !live() {
        return;
    }
    let mut c = if wayland() && util::has("wl-copy") {
        let mut c = Command::new("wl-copy");
        c.args(["--type", mime]);
        c
    } else if util::has("xclip") {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", mime, "-i"]);
        c
    } else {
        return;
    };
    if let Ok(mut child) = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(text.as_bytes());
        }
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn read(mime: &str) -> Option<String> {
    if !live() {
        return None;
    }
    let o = if wayland() && util::has("wl-paste") {
        Command::new("wl-paste").args(["--no-newline", "--type", mime]).stderr(Stdio::null()).output().ok()?
    } else if util::has("xclip") {
        Command::new("xclip").args(["-selection", "clipboard", "-t", mime, "-o"]).stderr(Stdio::null()).output().ok()?
    } else {
        return None;
    };
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned()).filter(|s| !s.is_empty())
}

/// the text on the clipboard (for pasting into a name or the path bar)
pub fn text() -> Option<String> {
    let t = read("text/plain;charset=utf-8").or_else(|| read("text/plain")).or_else(|| read("UTF8_STRING"))?;
    // (files that were copied come as addresses: typed into a field they are plain paths)
    Some(t.lines().map(|l| util::path_of_uri(l.trim()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n"))
}

impl Clip {
    pub fn set(&mut self, paths: Vec<PathBuf>, cut: bool) {
        self.offered = paths.iter().map(|p| util::uri_of(p)).collect::<Vec<_>>().join("\r\n");
        offer("text/uri-list", &self.offered);
        self.paths = paths;
        self.cut = cut;
    }

    /// what a paste would bring: (the files, whether they were cut). Files copied in another
    /// app since ours win.
    pub fn get(&self) -> (Vec<PathBuf>, bool) {
        if let Some(list) = read("text/uri-list") {
            let same = list.trim() == self.offered.trim();
            if !same {
                let v: Vec<PathBuf> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(util::path_of_uri).collect();
                if !v.is_empty() {
                    return (v, false);
                }
            }
        }
        (self.paths.clone(), self.cut)
    }

    pub fn clear(&mut self) {
        self.paths.clear();
        self.cut = false;
        self.offered.clear();
    }
}
