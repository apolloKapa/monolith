//! Fonts: a .ttf or .otf file put in your own fonts folder (right-click → Install font), so every
//! app opened from then on can use it. Nothing system-wide, no password: the folder is yours
//! (~/.local/share/fonts), and the font cache is made again for it alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::ops::{self, JobRef};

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
/// folder itself, or one of the same name and size put there before
pub fn installed(p: &Path) -> bool {
    let d = dir();
    if p.starts_with(&d) {
        return true;
    }
    let size = |x: &Path| std::fs::metadata(x).map(|m| m.len()).ok();
    p.file_name().is_some_and(|n| size(p).is_some() && size(p) == size(&d.join(n)))
}

fn same(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => std::fs::read(a).ok().zip(std::fs::read(b).ok()).is_some_and(|(x, y)| x == y),
        _ => false,
    }
}

/// where a font goes: its own name, or "Name (2).ttf" when another font has that name already
fn place_for(d: &Path, name: &str) -> PathBuf {
    let first = d.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    (2..).map(|k| d.join(format!("{stem} ({k}){ext}"))).find(|c| !c.exists()).unwrap_or(first)
}

/// the fonts copied into the fonts folder, then the font cache made again (fc-cache). Undo puts
/// the copies in the trash
pub fn install(ctx: &egui::Context, fonts: Vec<PathBuf>) -> JobRef {
    let n = fonts.len();
    let title = if n == 1 { format!("Installing “{}”", fonts[0].file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()) } else { format!("Installing {n} fonts") };
    ops::spawn(title, ctx, move |job| {
        let d = dir();
        std::fs::create_dir_all(&d).map_err(|e| format!("couldn't make {}: {e}", d.display()))?;
        job.total.store(n as u64 + 1, Ordering::Relaxed);
        let mut made = Vec::new();
        for f in &fonts {
            if job.stopped() {
                break;
            }
            let name = f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            job.note(&name);
            let there = f.starts_with(&d) || f.file_name().is_some_and(|n| same(f, &d.join(n)));
            if !there {
                let to = place_for(&d, &name);
                // (copied beside it under another name first: a font half there is never read)
                let part = d.join(format!(".{name}.part"));
                std::fs::copy(f, &part).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    format!("couldn't copy “{name}”: {e}")
                })?;
                made.push(to);
            }
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        job.note("Updating the font cache");
        // (fontconfig would find them by itself, a little later: the cache now, for the apps
        // opened next)
        let _ = std::process::Command::new("fc-cache").arg("-f").arg(&d).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        job.done.fetch_add(1, Ordering::Relaxed);
        if !made.is_empty() {
            *job.undo.lock().unwrap() = Some(ops::Undo::Made(made));
        }
        Ok(())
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
        let d = std::env::temp_dir().join(format!("strata-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(place_for(&d, "A.ttf"), d.join("A.ttf"));
        std::fs::write(d.join("A.ttf"), b"1").unwrap();
        assert_eq!(place_for(&d, "A.ttf"), d.join("A (2).ttf"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
