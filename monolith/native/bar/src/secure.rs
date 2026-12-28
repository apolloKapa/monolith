//! Small things for keeping what's private private: secrets wiped from memory when done with,
//! files with personal data (settings, screen time) only readable by you, and paths from other
//! programs (a notification's picture) checked before they're read.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// a secret's bytes overwritten, then emptied (a typed password: not left in freed memory)
pub fn wipe(s: &mut String) {
    // (zeros are valid UTF-8; volatile so the writes aren't optimised away)
    unsafe {
        for b in s.as_bytes_mut() { std::ptr::write_volatile(b, 0); }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    s.clear();
}

/// a String that wipes itself when dropped
pub struct Secret(pub String);
impl Drop for Secret { fn drop(&mut self) { wipe(&mut self.0); } }

/// not waiting until the disk has it: a value on its way to another (a slider held)
pub static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// written whole or not at all, readable by you alone (0600); its folder made 0700 if it's new
pub fn write_private(path: &Path, data: &[u8]) -> bool {
    // (a link into a dotfiles folder stays one: written where it points, when that folder can be)
    let real = linked_target(path);
    let (asked, path) = (path, real.as_deref().unwrap_or(path));
    if let Some(dir) = path.parent() {
        if !dir.exists() && std::fs::create_dir_all(dir).is_ok() { let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)); }
    }
    // (its own name for each write: two threads writing at once used the same one, and one's
    // half-written file could be what the other put in place)
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("native-{}-{n}", std::process::id()));
    let ok = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)
        .and_then(|mut f| { f.write_all(data)?; if LIGHT.load(std::sync::atomic::Ordering::Relaxed) { Ok(()) } else { f.sync_all() } }).is_ok();
    // (an old file kept its mode through the rename of a new one: the new one's is 0600 already)
    let done = ok && std::fs::rename(&tmp, path).is_ok() || { let _ = std::fs::remove_file(&tmp); false };
    // (the settings written: read again at once by what asks next, not when it next looks)
    if asked.ends_with(".config/monolith/next.json") { crate::settings::changed(); }
    done
}

/// where a linked file really is, if a new one can be put there (not the Nix store's)
fn linked_target(path: &Path) -> Option<std::path::PathBuf> {
    if !std::fs::symlink_metadata(path).ok()?.file_type().is_symlink() { return None; }
    let real = std::fs::canonicalize(path).ok()?;
    let dir = std::ffi::CString::new(real.parent()?.as_os_str().as_encoded_bytes()).ok()?;
    (real.is_file() && unsafe { libc::access(dir.as_ptr(), libc::W_OK) } == 0).then_some(real)
}

/// a settings file another program reads (Bedrock's), swapped in whole; a link into a dotfiles folder stays one
pub fn swap_in(path: &Path, text: &str) -> std::io::Result<()> {
    let real = linked_target(path);
    let path = real.as_deref().unwrap_or(path);
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
    let tmp = path.with_extension("new");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })
}

/// a folder of Monolith's own made private (0700): its screen time, palette state
pub fn private_dir(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(m) = std::fs::metadata(dir) {
        if m.permissions().mode() & 0o077 != 0 { let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)); }
    }
}

/// a picture another program names (a notification's): a regular file of reasonable size, not a
/// device or a kernel file (reading /dev/zero would never end)
pub fn safe_image(p: &str) -> bool {
    let path = Path::new(p);
    if !path.is_absolute() || ["/dev/", "/proc/", "/sys/", "/run/"].iter().any(|d| p.starts_with(d)) { return false; }
    match std::fs::metadata(path) { Ok(m) => m.is_file() && m.len() > 0 && m.len() <= 32 * 1024 * 1024, Err(_) => false }
}

/// at most `n` characters of `s` (on a character boundary)
pub fn cap(s: String, n: usize) -> String { if s.chars().count() <= n { s } else { s.chars().take(n).collect::<String>() + "…" } }

/// where the shell keeps its socket and scratch files: $XDG_RUNTIME_DIR (yours alone), else
/// /tmp/monolith-<uid>, made 0700 and used only if it's really yours (not a link someone left)
pub fn runtime_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("XDG_RUNTIME_DIR") { if !d.is_empty() && Path::new(&d).is_dir() { return d.into(); } }
    let uid = unsafe { libc::getuid() };
    let d = std::path::PathBuf::from(format!("/tmp/monolith-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&d);
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(&d) {
        Ok(m) if m.is_dir() && m.uid() == uid => { if m.mode() & 0o077 != 0 { let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)); } d }
        // (someone else's, or a link: a folder of our own with a random name instead)
        _ => {
            let mut t = std::path::PathBuf::from(format!("/tmp/monolith-{uid}-{}", std::process::id()));
            if std::fs::DirBuilder::new().mode(0o700).create(&t).is_err() { t = std::env::temp_dir(); }
            t
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_linked_file_stays_a_link() {
        let d = std::env::temp_dir().join(format!("monolith-secure-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dots")).unwrap();
        let (real, link) = (d.join("dots/next.json"), d.join("next.json"));
        std::fs::write(&real, "old").unwrap();
        std::os::unix::fs::symlink("dots/next.json", &link).unwrap();
        assert!(write_private(&link, b"new"));
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        swap_in(&link, "newer").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"newer");
        assert_eq!(std::fs::read_dir(real.parent().unwrap()).unwrap().count(), 1);
        // (one that points nowhere is replaced, as before)
        std::fs::remove_file(&real).unwrap();
        assert!(write_private(&link, b"again"));
        assert_eq!(std::fs::read(&link).unwrap(), b"again");
        let _ = std::fs::remove_dir_all(&d);
    }
}
