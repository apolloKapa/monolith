//! Your own menu items (as Thunar's custom actions): a name, a command, and what they are for
//! (folders, kinds of files, name patterns). Kept in ~/.config/strata/actions.json.
//!
//! In the command: %f the first thing, %F all of them, %d the folder of the first, %D the folders
//! of all, %n the first's name, %N all the names, %% a %. Each is quoted for the shell.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::dir::Entry;
use crate::mime::Kind;
use crate::util;
use crate::i18n::{tr, trf};

#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub name: String,
    pub command: String,
    /// name patterns, "; " between them ("*" or empty: any)
    pub patterns: String,
    pub folders: bool,
    pub text: bool,
    pub images: bool,
    pub audio: bool,
    pub video: bool,
    pub other: bool,
}

impl Default for Custom {
    fn default() -> Self {
        Custom { name: String::new(), command: String::new(), patterns: "*".into(), folders: true, text: true, images: true, audio: true, video: true, other: true }
    }
}

fn file() -> PathBuf {
    util::config_dir().join("strata/actions.json")
}

/// the list as this window last read or wrote it: a save takes out what was taken out here and
/// adds what was added here, over the list in the file now, so another window's are kept (#443)
static KNOWN: std::sync::Mutex<Vec<Custom>> = std::sync::Mutex::new(Vec::new());

/// menu items that ran and failed, to be said
static FAILED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn failed() -> Vec<String> {
    FAILED.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
}

pub fn load() -> Vec<Custom> {
    let v = parse(&std::fs::read_to_string(file()).unwrap_or_default()).unwrap_or_default();
    if let Ok(mut k) = KNOWN.lock() {
        *k = v.clone();
    }
    v
}

/// the list in the file's text; a file that doesn't read as one is an error (#446)
fn parse(text: &str) -> Result<Vec<Custom>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let j: Value = serde_json::from_str(text).map_err(|e| trf("Your menu items file doesn't read ({}), so it was left as it is", &[&e]))?;
    let Some(a) = j.as_array() else { return Err(tr("Your menu items file isn't a list, so it was left as it is").into()) };
    // (one that doesn't read is an error too: written back without it, it was lost)
    a.iter()
        .map(|v| {
            let on = |k: &str| v["for"].as_array().is_none_or(|f| f.iter().any(|x| x.as_str() == Some(k)));
            Some(Custom {
                name: v["name"].as_str()?.to_string(),
                command: v["command"].as_str()?.to_string(),
                patterns: v["patterns"].as_str().unwrap_or("*").to_string(),
                folders: on("folders"),
                text: on("text"),
                images: on("images"),
                audio: on("audio"),
                video: on("video"),
                other: on("other"),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| tr("An item in your menu items file has no name or command, so the file was left as it is").to_string())
}

/// the list in the file now, less what was taken out here, with what was added here
fn merge(ours: &[Custom], known: &[Custom], disk: Vec<Custom>) -> Vec<Custom> {
    let mut out: Vec<Custom> = disk.into_iter().filter(|c| !known.contains(c) || ours.contains(c)).collect();
    for c in ours {
        if !known.contains(c) && !out.contains(c) {
            out.push(c.clone());
        }
    }
    out
}

pub fn save(all: &[Custom]) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let all: Vec<Custom> = all.iter().filter(|c| !c.name.trim().is_empty() && !c.command.trim().is_empty()).map(|c| Custom { name: c.name.trim().into(), command: c.command.trim().into(), patterns: c.patterns.trim().into(), ..c.clone() }).collect();
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let mut merged = Vec::new();
    util::edit_file(&file(), |text| {
        merged = merge(&all, &known, parse(&text)?);
        Ok(Some(to_text(&merged)))
    })?;
    *known = merged;
    Ok(())
}

fn to_text(all: &[Custom]) -> String {
    let v: Vec<Value> = all
        .iter()
        .filter(|c| !c.name.trim().is_empty() && !c.command.trim().is_empty())
        .map(|c| {
            let fr: Vec<&str> = [("folders", c.folders), ("text", c.text), ("images", c.images), ("audio", c.audio), ("video", c.video), ("other", c.other)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
            json!({ "name": c.name.trim(), "command": c.command.trim(), "patterns": c.patterns.trim(), "for": fr })
        })
        .collect();
    serde_json::to_string_pretty(&Value::Array(v)).unwrap_or_default() + "\n"
}

impl Custom {
    fn fits_one(&self, e: &Entry) -> bool {
        let kind_ok = if e.is_dir {
            self.folders
        } else {
            match e.kind {
                Kind::Image => self.images,
                Kind::Audio => self.audio,
                Kind::Video => self.video,
                Kind::Text | Kind::Document | Kind::Pdf => self.text,
                _ => self.other,
            }
        };
        let pats: Vec<&str> = self.patterns.split(';').map(str::trim).filter(|p| !p.is_empty()).collect();
        kind_ok && (pats.is_empty() || pats.iter().any(|p| util::glob_match(p, &e.name, false)))
    }

    /// for all of these (each has to fit)
    pub fn fits(&self, sel: &[Entry]) -> bool {
        !sel.is_empty() && sel.iter().all(|e| self.fits_one(e))
    }

    /// the command with the things put in
    pub fn command_for(&self, paths: &[PathBuf]) -> String {
        let q = |p: &Path| util::shell_quote(&p.to_string_lossy());
        let name = |p: &Path| util::shell_quote(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let dir = |p: &Path| q(p.parent().unwrap_or(Path::new("/")));
        let first = paths.first().cloned().unwrap_or_default();
        let mut out = String::new();
        let mut cs = self.command.chars().peekable();
        while let Some(c) = cs.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match cs.next() {
                Some('f') => out.push_str(&q(&first)),
                Some('F') => out.push_str(&paths.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ")),
                Some('d') => out.push_str(&dir(&first)),
                Some('D') => out.push_str(&paths.iter().map(|p| dir(p)).collect::<Vec<_>>().join(" ")),
                Some('n') => out.push_str(&name(&first)),
                Some('N') => out.push_str(&paths.iter().map(|p| name(p)).collect::<Vec<_>>().join(" ")),
                Some('%') => out.push('%'),
                Some(o) => {
                    out.push('%');
                    out.push(o);
                }
                None => out.push('%'),
            }
        }
        out
    }

    /// started, in the folder of the first thing (or the folder itself)
    /// started; one that then fails (its program missing, an error) is said later, with the
    /// last thing it wrote, through `failed` (#448)
    pub fn run(&self, paths: &[PathBuf], here: &Path, ctx: &egui::Context) -> Result<(), String> {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        let cmd = self.command_for(paths);
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(&cmd).current_dir(here).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = c.spawn().map_err(|e| trf("Couldn't start “{}”: {}", &[&self.name, &e]))?;
        let (name, ctx) = (self.name.clone(), ctx.clone());
        std::thread::spawn(move || {
            // (what it writes read as it comes, the last of it kept: a program that writes a lot
            // never waits on a full pipe)
            let mut last: Vec<u8> = Vec::new();
            if let Some(mut err) = child.stderr.take() {
                let mut buf = [0u8; 4096];
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    last.extend_from_slice(&buf[..n]);
                    if last.len() > 8192 {
                        last.drain(..last.len() - 4096);
                    }
                }
            }
            let Ok(st) = child.wait() else { return };
            if !st.success() && st.code().is_some() {
                let text = String::from_utf8_lossy(&last).into_owned();
                let said = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
                let msg = if said.is_empty() { trf("“{}” didn't work (it ended with {})", &[&name, &(st.code().unwrap_or(-1))]) } else { trf("“{}” didn't work: {}", &[&name, &said]) };
                if let Ok(mut f) = FAILED.lock() {
                    f.push(msg);
                }
                ctx.request_repaint();
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// another window's items kept; an edit here replaces its old one; a file that doesn't
    /// read is an error, not an empty list (#443, #446)
    #[test]
    fn two_windows_items_are_both_kept() {
        let c = |n: &str| Custom { name: n.into(), command: "true".into(), ..Default::default() };
        let known = vec![c("a"), c("b")];
        let ours = vec![c("a2"), c("b")];
        let disk = vec![c("a"), c("b"), c("other")];
        assert_eq!(merge(&ours, &known, disk), vec![c("b"), c("other"), c("a2")]);
        assert!(parse("{ not json").is_err());
        assert!(parse("[{\"name\": \"x\"}]").is_err());
        assert_eq!(parse("").unwrap(), vec![]);
    }

    #[test]
    fn things_are_put_in_quoted() {
        let c = Custom { command: "gimp %F; echo %n in %d %%".into(), ..Default::default() };
        let got = c.command_for(&[PathBuf::from("/p/it's here.png"), PathBuf::from("/q/b.png")]);
        assert_eq!(got, "gimp '/p/it'\\''s here.png' '/q/b.png'; echo 'it'\\''s here.png' in '/p' %");
    }

    #[test]
    fn what_they_are_for() {
        let mut e = crate::dir::entry_of(Path::new("/etc/hostname")).unwrap_or_else(|| crate::dir::entry_of(Path::new("/etc")).unwrap());
        e.name = "song.flac".into();
        e.is_dir = false;
        e.kind = Kind::Audio;
        let c = Custom { patterns: "*.flac; *.mp3".into(), ..Default::default() };
        assert!(c.fits(std::slice::from_ref(&e)));
        let no_audio = Custom { audio: false, ..c.clone() };
        assert!(!no_audio.fits(std::slice::from_ref(&e)));
        e.name = "song.ogg".into();
        assert!(!c.fits(&[e]));
    }
}
