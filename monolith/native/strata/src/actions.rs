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

pub fn load() -> Vec<Custom> {
    let j: Value = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    j.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| {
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
                .collect()
        })
        .unwrap_or_default()
}

pub fn save(all: &[Custom]) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let v: Vec<Value> = all
        .iter()
        .filter(|c| !c.name.trim().is_empty() && !c.command.trim().is_empty())
        .map(|c| {
            let fr: Vec<&str> = [("folders", c.folders), ("text", c.text), ("images", c.images), ("audio", c.audio), ("video", c.video), ("other", c.other)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
            json!({ "name": c.name.trim(), "command": c.command.trim(), "patterns": c.patterns.trim(), "for": fr })
        })
        .collect();
    let f = file();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, serde_json::to_string_pretty(&Value::Array(v)).unwrap_or_default() + "\n").map_err(|e| format!("Couldn't keep them: {e}"))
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
    pub fn run(&self, paths: &[PathBuf], here: &Path) -> Result<(), String> {
        let cmd = self.command_for(paths);
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(&cmd).current_dir(here);
        util::spawn_detached(&mut c).map_err(|e| format!("Couldn't start “{}”: {e}", self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
