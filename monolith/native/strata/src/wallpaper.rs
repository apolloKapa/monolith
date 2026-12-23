//! "Use as wallpaper" (#81): a picture or a video handed to Monolith, which puts it on as its own
//! wallpaper picker does (`monolith wallpaper set FILE`: the colours made from it, its history).
//! The file goes as one argument, never through a shell, so its name can hold anything.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::i18n::{tr, trf};
use crate::util;

/// what Monolith shows: pictures, and the ones that move (it plays them)
const KINDS: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "png", "webp", "avif", "bmp", "tif", "tiff", "gif", "mp4", "webm", "mkv", "mov", "m4v", "avi"];

/// Monolith's own command, when Monolith is on this computer. (Its settings are looked for too:
/// another program is called monolith, one that saves web pages)
pub fn monolith() -> Option<PathBuf> {
    if !util::monolith_settings().is_file() {
        return None;
    }
    Some(util::home().join(".local/bin/monolith")).filter(|p| crate::open::is_executable(p)).or_else(|| util::which("monolith"))
}

/// a file that can be the wallpaper. (Not one inside an opened archive: that copy goes away)
pub fn can(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.contains(&e.to_ascii_lowercase().as_str())) && !p.starts_with(crate::inside::root())
}

/// put on: what to say then. It waits for Monolith's answer: on a thread
pub fn set(p: &Path) -> Result<String, String> {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let quiet = || tr("Monolith didn't answer: it isn't running, or it was updated and needs a restart (monolith restart)").to_string();
    let mut c = Command::new(monolith().ok_or_else(quiet)?);
    c.args(["wallpaper", "set", "--"]).arg(p).stderr(std::process::Stdio::piped());
    // (long enough for the first picture of a big video, made before it plays)
    let Some(o) = util::output_within(&mut c, Duration::from_secs(40)) else { return Err(quiet()) };
    let (said, why) = (String::from_utf8_lossy(&o.stdout).trim().to_string(), String::from_utf8_lossy(&o.stderr).trim().to_string());
    match (o.status.code(), said.strip_prefix("ok")) {
        (Some(0), Some("")) => Ok(trf("“{}” is your wallpaper now", &[&name])),
        (Some(0), Some(screen)) => Ok(trf("“{}” is the wallpaper of {} now", &[&name, &screen.trim()])),
        (Some(3), _) => Err(quiet()),
        // (a Monolith from before it knew this: it says nothing about it)
        _ if why.is_empty() => Err(tr("This Monolith can't take a wallpaper from Strata yet: update it").to_string()),
        _ => Err(trf("Couldn't use it as wallpaper: {}", &[&why])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_and_videos_only() {
        for n in ["/a/b.jpg", "/a/B.JPEG", "/a/-x.png", "/a/two\nlines.webp", "/a/film.MP4", "/a/cat.gif"] {
            assert!(can(Path::new(n)), "{n:?}");
        }
        for n in ["/a/b.txt", "/a/jpg", "/a/b", "/a/b.svg", "/a/b.mp3"] {
            assert!(!can(Path::new(n)), "{n:?}");
        }
        assert!(!can(&crate::inside::root().join("x/b.jpg")));
    }
}
