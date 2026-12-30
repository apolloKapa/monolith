//! Fonts: a .ttf or .otf file put in your own fonts folder (right-click → Install font), so every
//! app opened from then on can use it. Nothing system-wide, no password: the folder is yours
//! (~/.local/share/fonts), and the font cache is made again for it alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::ops::{self, JobRef};
use crate::i18n::{tr, trf};

/// font files: TrueType, OpenType and their collections
pub fn is_font(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc"))
}

/// your fonts folder ($XDG_DATA_HOME/fonts, else ~/.local/share/fonts)
pub fn dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("fonts")
}

/// already there, as the menu sees it (each frame it's open: no reading of files): in the fonts
/// folder itself. (One of the same name and size there isn't taken for it: another version of the
/// font can be that size too, and its Install was hidden (#546); the job compares them)
pub fn installed(p: &Path) -> bool {
    p.starts_with(dir())
}

fn same(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => std::fs::read(a).ok().zip(std::fs::read(b).ok()).is_some_and(|(x, y)| x == y),
        _ => false,
    }
}

/// the names it can have there: its own, then "Name (2).ttf", "Name (3).ttf"…
fn names_for(d: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let (d, first) = (d.to_path_buf(), d.join(name));
    std::iter::once(first).chain((2..10_000).map(move |k| d.join(format!("{stem} ({k}){ext}"))))
}

/// where a font goes: its own name, or "Name (2).ttf" when another font has that name already
#[cfg(test)]
fn place_for(d: &Path, name: &str) -> PathBuf {
    names_for(d, name).find(|c| !c.exists()).unwrap_or_else(|| d.join(name))
}

/// the same font there already, under its name or a numbered one (put there by an install
/// before): a second install made "A (3).ttf", the same again (#547)
fn already(d: &Path, f: &Path, name: &str) -> bool {
    names_for(d, name).take_while(|c| std::fs::symlink_metadata(c).is_ok()).any(|c| same(f, &c))
}

/// a font file that can be read: a TrueType, OpenType or collection header, with its tables in
/// the file (a broken download ending in .ttf was put in as a font (#552))
fn readable(f: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(f) else { return false };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut head = [0u8; 12];
    if file.read_exact(&mut head).is_err() {
        return false;
    }
    match &head[..4] {
        b"ttcf" => u32::from_be_bytes([head[8], head[9], head[10], head[11]]) > 0,
        [0, 1, 0, 0] | b"OTTO" | b"true" | b"typ1" => {
            let tables = u16::from_be_bytes([head[4], head[5]]) as u64;
            tables > 0 && 12 + 16 * tables <= len
        }
        _ => false,
    }
}

/// the fonts copied into the fonts folder, then the font cache made again (fc-cache). Undo puts
/// the copies in the trash
pub fn install(ctx: &egui::Context, fonts: Vec<PathBuf>) -> JobRef {
    let n = fonts.len();
    let title = if n == 1 { trf("Installing “{}”", &[&(fonts[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())]) } else { trf("Installing {} fonts", &[&n]) };
    ops::spawn(title, ctx, move |job| {
        static PART: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let d = dir();
        std::fs::create_dir_all(&d).map_err(|e| trf("couldn't make {}: {}", &[&(d.display()), &e]))?;
        job.total.store(n as u64 + 1, Ordering::Relaxed);
        let mut made = Vec::new();
        let (mut failed, mut broken) = (Vec::new(), Vec::new());
        for f in &fonts {
            if job.stopped() {
                break;
            }
            let name = f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            job.note(&name);
            if !readable(f) {
                broken.push(name);
                job.done.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if !(f.starts_with(&d) || already(&d, f, &name)) {
                // (copied beside it under a short name of this job's own first: a font half there
                // is never read; two installs at once never share it (#549), and a long name
                // never runs past the folder's limit with ".part" added (#551))
                let part = d.join(format!(".strata-font-{}-{}.part", std::process::id(), PART.fetch_add(1, Ordering::Relaxed)));
                let r = std::fs::copy(f, &part).map_err(|e| trf("couldn't copy “{}”: {}", &[&name, &e])).and_then(|_| {
                    // (the name taken with a link that fails when it's there: never over one another
                    // install took meanwhile (#549))
                    for to in names_for(&d, &name) {
                        match std::fs::hard_link(&part, &to) {
                            Ok(()) => return Ok(to),
                            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                            Err(e) => return Err(trf("couldn't copy “{}”: {}", &[&name, &e])),
                        }
                    }
                    Err(trf("couldn't find a free name for “{}”", &[&name]))
                });
                let _ = std::fs::remove_file(&part);
                match r {
                    Ok(to) => made.push(to),
                    // (the others are still put in, can be undone, and are in the cache (#548);
                    // no more tried once there's no room left)
                    Err(e) => {
                        failed.push(e);
                        if crate::util::free_space(&d).is_some_and(|b| b < 1 << 20) {
                            break;
                        }
                    }
                }
            }
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        job.note(tr("Updating the font cache"));
        // (fontconfig would find them by itself, a little later: the cache now, for the apps
        // opened next. Said when that failed (#550))
        let cache = match std::process::Command::new("fc-cache").arg("-f").arg(&d).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).output() {
            Ok(o) if o.status.success() => None,
            Ok(o) => Some(String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(tr("it failed")).trim().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(e.to_string()),
        };
        job.done.fetch_add(1, Ordering::Relaxed);
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::made(made));
        }
        let mut said: Vec<String> = Vec::new();
        if !failed.is_empty() {
            said.push(ops::say_failed(&failed, false));
        }
        if !broken.is_empty() {
            said.push(trf("Not a font that can be read, so left out: {}", &[&(broken.join(", "))]));
        }
        if let Some(c) = cache {
            said.push(trf("The font cache couldn't be updated ({}): apps may see the new fonts only a little later", &[&c]));
        }
        if said.is_empty() { Ok(()) } else { Err(said.join(". ")) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_files_are_known_by_their_ending() {
        assert!(is_font(Path::new("/x/Inter.ttf")));
        assert!(is_font(Path::new("/x/Inter.OTF")));
        assert!(is_font(Path::new("a.ttc")));
        assert!(!is_font(Path::new("a.ttf.txt")));
        assert!(!is_font(Path::new("ttf")));
    }

    #[test]
    fn a_second_font_of_the_same_name_is_numbered() {
        // (and one put there numbered before is found again, not copied a third time (#547))
        let d = std::env::temp_dir().join(format!("strata-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(place_for(&d, "A.ttf"), d.join("A.ttf"));
        std::fs::write(d.join("A.ttf"), b"1").unwrap();
        assert_eq!(place_for(&d, "A.ttf"), d.join("A (2).ttf"));
        std::fs::write(d.join("A (2).ttf"), b"22").unwrap();
        std::fs::write(d.join("new.ttf"), b"22").unwrap();
        assert!(already(&d, &d.join("new.ttf"), "A.ttf"));
        std::fs::write(d.join("new.ttf"), b"33").unwrap();
        assert!(!already(&d, &d.join("new.ttf"), "A.ttf"));
        // (a file that isn't a font isn't one, whatever its name says (#552))
        assert!(!readable(&d.join("new.ttf")));
        let mut ok = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        ok.extend_from_slice(&[0; 16]);
        std::fs::write(d.join("ok.ttf"), &ok).unwrap();
        assert!(readable(&d.join("ok.ttf")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
