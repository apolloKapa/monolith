//! Where Monolith's data lives (shell/: the scripts the shell runs, the palettes, styles, emoji,
//! sounds), and what the colours depend on.

use std::path::PathBuf;

/// Monolith's data folder: MONOLITH_DATA, the one of a system package this program is part of
/// (<prefix>/bin/monolith-bar with <prefix>/share/monolith/shell: NixOS's, where it's in the Nix
/// store), the installed one, beside this checkout's build, a checkout in ~/dotfiles (the first
/// that has its scripts).
/// (A package's own comes before the home's: a copy an installer left in the home on another
/// system, or before a move to NixOS, is another version's.)
pub fn shell_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let exe = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok());
    [std::env::var("MONOLITH_DATA").ok().filter(|d| !d.is_empty()).map(PathBuf::from),
     exe.as_ref().and_then(|e| Some(e.parent()?.parent()?.join("share/monolith/shell"))),
     Some(PathBuf::from(format!("{home}/.local/share/monolith/shell"))),
     exe.as_ref().and_then(|e| Some(e.parent()?.join("../../../../shell"))), Some(PathBuf::from(format!("{home}/dotfiles/monolith/shell")))]
        .into_iter().flatten().find(|p| p.join("scripts/niri_conf.py").is_file())
}

/// Monolith as a system package (NixOS: in the Nix store): its files can't be changed, updates
/// come with the system, and nothing ran the installer in this home
pub fn packaged() -> bool {
    shell_dir().and_then(|d| d.canonicalize().ok()).is_some_and(|d| d.starts_with("/nix/store"))
}

/// a file of the system's shared data ("mime/globs2", "sounds/freedesktop/stereo/message.oga"):
/// the first there is in XDG_DATA_DIRS, then /usr/share. (NixOS has no /usr/share: its data is
/// where XDG_DATA_DIRS says.) Not found: the /usr/share path, as before.
pub fn data_file(rel: &str) -> String {
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    dirs.split(':').filter(|d| !d.is_empty()).chain(["/usr/local/share", "/usr/share"])
        .map(|d| format!("{}/{rel}", d.trim_end_matches('/'))).find(|p| std::path::Path::new(p).is_file())
        .unwrap_or_else(|| format!("/usr/share/{rel}"))
}

/// what the colours depend on: when it changes, they're made again
pub fn palette_key(v: &serde_json::Value) -> String {
    format!("{}|{}|{}|{}|{}|{}|{}", v["wallpaper"]["path"], v["wallpaper"]["screens"], v["theme"]["mode"], v["theme"]["palette"], v["theme"]["style"], v["theme"]["cyber"]["colours"], v["apps"])
}
