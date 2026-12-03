//! Where Monolith's data lives (shell/: the scripts the shell runs, the palettes, styles, emoji,
//! sounds), and what the colours depend on.

use std::path::PathBuf;

/// Monolith's data folder: MONOLITH_DATA, the installed one, beside this checkout's build, a
/// checkout in ~/dotfiles (the first that has its scripts)
pub fn shell_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    [std::env::var("MONOLITH_DATA").ok().map(PathBuf::from), Some(PathBuf::from(format!("{home}/.local/share/monolith/shell"))),
     std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("../../../../shell"))), Some(PathBuf::from(format!("{home}/dotfiles/monolith/shell")))]
        .into_iter().flatten().find(|p| p.join("scripts/niri_conf.py").is_file())
}

/// what the colours depend on: when it changes, they're made again
pub fn palette_key(v: &serde_json::Value) -> String {
    format!("{}|{}|{}|{}|{}|{}", v["wallpaper"]["path"], v["wallpaper"]["screens"], v["theme"]["mode"], v["theme"]["palette"], v["theme"]["style"], v["apps"])
}
