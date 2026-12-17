//! The side bar: your folders (Home, Documents, Music… wherever your desktop says they are), the
//! trash, your bookmarks (the list GTK file managers and file choosers share, so a bookmark made
//! here shows in them and theirs here), and the drives, mounted or not.

use std::path::{Path, PathBuf};

use crate::dir::Place;
use crate::util;

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub name: String,
    pub place: Place,
    pub icons: Vec<String>,
    pub bookmark: bool,
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// the icon names for a folder: the special ones (Music, Downloads…) have their own
pub fn folder_icons(path: &Path) -> Vec<String> {
    for (dir, icons) in user_dirs() {
        if dir == path {
            return icons;
        }
    }
    if path == util::home() {
        return names(&["user-home", "folder-home", "folder"]);
    }
    names(&["folder", "inode-directory"])
}

/// your named folders, from ~/.config/user-dirs.dirs, with their icons
/// one of the desktop's own folders (user-dirs.dirs: "TEMPLATES", "DESKTOP", "PICTURES"…)
pub fn user_dir(key: &str, def: &str) -> PathBuf {
    let home = util::home();
    let text = std::fs::read_to_string(util::config_dir().join("user-dirs.dirs")).unwrap_or_default();
    text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=")).map(|v| v.trim().trim_matches('"').to_string())).map(|v| match v.strip_prefix("$HOME") {
        Some(r) => home.join(r.trim_start_matches('/')),
        None => PathBuf::from(v),
    }).unwrap_or_else(|| home.join(def))
}

fn user_dirs() -> Vec<(PathBuf, Vec<String>)> {
    static DIRS: std::sync::OnceLock<Vec<(PathBuf, Vec<String>)>> = std::sync::OnceLock::new();
    DIRS.get_or_init(|| {
        let home = util::home();
        let text = std::fs::read_to_string(util::config_dir().join("user-dirs.dirs")).unwrap_or_default();
        let get = |key: &str, def: &str| -> PathBuf {
            text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=")).map(|v| v.trim().trim_matches('"').to_string())).map(|v| match v.strip_prefix("$HOME") {
                Some(r) => home.join(r.trim_start_matches('/')),
                None => PathBuf::from(v),
            }).unwrap_or_else(|| home.join(def))
        };
        [
            ("DESKTOP", "Desktop", &["user-desktop", "folder-desktop", "folder"][..]),
            ("DOCUMENTS", "Documents", &["folder-documents", "folder"]),
            ("DOWNLOAD", "Downloads", &["folder-download", "folder-downloads", "folder"]),
            ("MUSIC", "Music", &["folder-music", "folder"]),
            ("PICTURES", "Pictures", &["folder-pictures", "folder-images", "folder"]),
            ("VIDEOS", "Videos", &["folder-videos", "folder-video", "folder"]),
        ]
        .into_iter()
        .map(|(k, d, i)| (get(k, d), names(i)))
        .filter(|(p, _)| *p != home)
        .collect()
    })
    .clone()
}

/// where things saved go when the app doesn't say
pub fn downloads() -> Option<PathBuf> {
    user_dirs().into_iter().find(|(_, i)| i.iter().any(|n| n == "folder-download")).map(|(p, _)| p).filter(|p| p.is_dir())
}

pub fn fixed() -> Vec<Spot> {
    let home = util::home();
    let mut v = vec![Spot { name: "Home".into(), place: Place::Dir(home.clone()), icons: names(&["user-home", "folder-home", "folder"]), bookmark: false }];
    for (p, icons) in user_dirs() {
        if p.is_dir() {
            v.push(Spot { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), place: Place::Dir(p), icons, bookmark: false });
        }
    }
    v.push(Spot { name: "Trash".into(), place: Place::Trash, icons: names(&["user-trash", "trashcan_empty", "folder"]), bookmark: false });
    v
}

fn bookmarks_file() -> PathBuf {
    util::config_dir().join("gtk-3.0/bookmarks")
}

/// your bookmarks, less the ones the list above shows anyway
pub fn bookmarks() -> Vec<Spot> {
    let fixed = fixed();
    let text = std::fs::read_to_string(bookmarks_file()).unwrap_or_default();
    let mut out: Vec<Spot> = Vec::new();
    for l in text.lines() {
        let (uri, label) = match l.trim().split_once(' ') {
            Some((u, n)) => (u, Some(n.trim().to_string())),
            None => (l.trim(), None),
        };
        let Some(p) = util::path_of_uri(uri) else { continue };
        let place = Place::Dir(p.clone());
        if fixed.iter().any(|s| s.place == place) || out.iter().any(|s| s.place == place) {
            continue;
        }
        let name = label.filter(|n| !n.is_empty()).unwrap_or_else(|| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()));
        out.push(Spot { name, place, icons: names(&["folder", "inode-directory"]), bookmark: true });
    }
    out
}

pub fn add_bookmark(path: &Path) -> Result<(), String> {
    let uri = util::uri_of(path);
    // (read again and written whole under a lock, one that can't be read left alone (#303, #318))
    util::edit_file(&bookmarks_file(), |mut text| {
        if text.lines().any(|l| l.split(' ').next() == Some(uri.as_str())) {
            return Ok(None);
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&uri);
        text.push('\n');
        Ok(Some(text))
    })
}

pub fn remove_bookmark(path: &Path) -> Result<(), String> {
    util::edit_file(&bookmarks_file(), |text| {
        let kept: Vec<&str> = text.lines().filter(|l| l.split(' ').next().and_then(util::path_of_uri).as_deref() != Some(path)).collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        Ok(Some(out))
    })
}

// ---- drives ----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub name: String,
    /// /dev/…, "" for what has none (a network share)
    pub device: String,
    pub mount: Option<PathBuf>,
    pub removable: bool,
}

const REAL_FS: &[&str] = &[
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "zfs", "bcachefs", "iso9660", "udf", "nfs", "nfs4", "cifs", "smb3",
    "fuse.sshfs", "fuse.rclone", "hfsplus", "apfs", "reiserfs", "jfs", "ufs",
    // (the BSDs' names: FreeBSD's msdosfs, ext2fs, fusefs; OpenBSD's ffs, msdos, cd9660)
    "ffs", "msdosfs", "msdos", "ext2fs", "fusefs", "cd9660", "nfs3",
];

/// a mount table path: spaces and the like are written \040
fn unoctal(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 4]).unwrap_or(""), 8) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// (mount point, file system, device) of every real file system mounted
fn mounts() -> Vec<(PathBuf, String, String)> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    if text.is_empty() {
        // (no /proc: the BSDs. `mount` lists them)
        let out = std::process::Command::new("mount").stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        return mount_lines(&out);
    }
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for l in text.lines() {
        let Some((left, right)) = l.split_once(" - ") else { continue };
        let Some(point) = left.split(' ').nth(4) else { continue };
        let mut r = right.split(' ');
        let (Some(fs), Some(dev)) = (r.next(), r.next()) else { continue };
        if !REAL_FS.contains(&fs) {
            continue;
        }
        let p = PathBuf::from(unoctal(point));
        if !out.iter().any(|m| m.0 == p) {
            out.push((p, fs.to_string(), unoctal(dev)));
        }
    }
    out
}

/// `mount`'s lines: "dev on /point (fs, options)" (FreeBSD) or "dev on /point type fs (options)"
/// (OpenBSD, NetBSD)
fn mount_lines(text: &str) -> Vec<(PathBuf, String, String)> {
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for l in text.lines() {
        let Some((dev, rest)) = l.split_once(" on ") else { continue };
        let (point, fs) = if let Some((p, r)) = rest.split_once(" type ") {
            (p, r.split_whitespace().next().unwrap_or(""))
        } else if let Some((p, r)) = rest.rsplit_once(" (") {
            (p, r.split([',', ')']).next().unwrap_or("").trim())
        } else {
            continue;
        };
        if !REAL_FS.contains(&fs) {
            continue;
        }
        let p = PathBuf::from(point);
        if !out.iter().any(|m| m.0 == p) {
            out.push((p, fs.to_string(), dev.to_string()));
        }
    }
    out
}

/// the tops of the drives (for finding their trash folders)
pub fn mount_points() -> Vec<PathBuf> {
    mounts().into_iter().map(|m| m.0).filter(|p| p != Path::new("/")).collect()
}

fn system_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    if s.starts_with("/run/media/") {
        return false;
    }
    s == "/home" || ["/boot", "/efi", "/nix", "/snap", "/var", "/usr", "/proc", "/sys", "/dev", "/run", "/tmp", "/opt", "/srv", "/etc", "/gnu"].iter().any(|x| s == *x || s.starts_with(&format!("{x}/")))
}

/// The drives: what is mounted where you would look for it (the system's own, /mnt, /media,
/// removable ones), and the partitions that could be mounted. `lsblk` gives their names.
pub fn drives() -> Vec<Drive> {
    let mounted = mounts();
    let mut labels: Vec<(String, String, String, bool, Option<String>)> = Vec::new(); // (device, label, fs, removable, mount point)
    if let Ok(o) = std::process::Command::new("lsblk").args(["-J", "-o", "PATH,LABEL,SIZE,FSTYPE,MOUNTPOINT,RM,HOTPLUG,TYPE,PARTTYPE"]).stderr(std::process::Stdio::null()).output() {
        if let Ok(j) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
            fn walk(v: &serde_json::Value, out: &mut Vec<(String, String, String, bool, Option<String>)>) {
                for d in v.as_array().into_iter().flatten() {
                    let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
                    let b = |k: &str| d[k].as_bool().unwrap_or(false) || d[k].as_str() == Some("1");
                    // (the firmware's and the boot loader's own partitions are not places for files)
                    let own = ["c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "e3c9e316-0b5c-4db8-817d-f92df00215ae", "21686148-6449-6e6f-744e-656564454649", "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", "0xef", "0x82"].contains(&s("parttype").to_lowercase().as_str());
                    if !s("fstype").is_empty() && !own {
                        let label = if s("label").is_empty() { format!("{} drive", s("size")) } else { s("label") };
                        out.push((s("path"), label, s("fstype"), b("rm") || b("hotplug"), d["mountpoint"].as_str().map(String::from)));
                    }
                    walk(&d["children"], out);
                }
            }
            walk(&j["blockdevices"], &mut labels);
        }
    }
    let mut out: Vec<Drive> = Vec::new();
    for (point, _fs, dev) in &mounted {
        if system_path(point) {
            continue;
        }
        let known = labels.iter().find(|l| l.0 == *dev);
        let name = if point == Path::new("/") {
            "System".to_string()
        } else {
            known.map(|l| l.1.clone()).filter(|n| !n.ends_with(" drive")).unwrap_or_else(|| point.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        };
        out.push(Drive { name, device: if dev.starts_with("/dev/") { dev.clone() } else { String::new() }, mount: Some(point.clone()), removable: known.is_some_and(|l| l.3) });
    }
    for (dev, label, fs, removable, point) in labels {
        let skip_fs = ["swap", "crypto_LUKS", "LVM2_member", "linux_raid_member", "zfs_member"].contains(&fs.as_str());
        if skip_fs || point.is_some() || mounted.iter().any(|m| m.2 == dev) || (!removable && label == "EFI") {
            continue;
        }
        out.push(Drive { name: label, device: dev, mount: None, removable });
    }
    // (phones and cameras by USB: "mtp:001,005", mounted by phones.rs)
    let phones = crate::phones::list();
    for p in &phones {
        out.push(Drive { name: p.name.clone(), device: p.device(), mount: crate::phones::mounted_at(p, &phones), removable: true });
    }
    out
}

/// a phone's or camera's place in the drives list
pub fn is_phone(device: &str) -> bool {
    device.starts_with("mtp:") || device.starts_with("ptp:")
}

/// a drive mounted; where it now is (udisks: polkit may ask for the password first)
pub fn mount(device: &str) -> Result<PathBuf, String> {
    if is_phone(device) {
        return crate::phones::mount(device);
    }
    crate::udisks::mount(device)
}

pub fn unmount(device: &str) -> Result<(), String> {
    if is_phone(device) {
        return crate::phones::unmount(device);
    }
    crate::udisks::unmount(device)
}

/// the whole disk a partition is on ("/dev/sdb1" → "sdb", "/dev/nvme0n1p2" → "nvme0n1"), from
/// /sys; None where that can't be told
fn disk_of(device: &str) -> Option<String> {
    let dev = std::fs::canonicalize(device).ok()?;
    let name = dev.file_name()?.to_string_lossy().into_owned();
    let sys = std::fs::canonicalize(format!("/sys/class/block/{name}")).ok()?;
    // (a partition's folder sits in its disk's; a whole disk's in the controller's)
    if sys.join("partition").exists() {
        sys.parent()?.file_name().map(|n| n.to_string_lossy().into_owned())
    } else {
        Some(name)
    }
}

/// the other parts of the same physical drive still in use (their mount points), once one part
/// was let go: the drive can't be taken out while any is (#320). None: it can't be told here
pub fn still_mounted_with(device: &str) -> Option<Vec<PathBuf>> {
    let disk = disk_of(device)?;
    Some(mounts().into_iter().filter(|(_, _, dev)| dev.starts_with("/dev/") && dev != device && disk_of(dev).as_deref() == Some(disk.as_str())).map(|m| m.0).collect())
}

/// `space`, for what is drawn: asked on a thread of its own and kept a few seconds, the last
/// answer (or None) given meanwhile. A slow drive (a sleeping disk, a server) froze the window
/// every frame the pointer was over it (#325)
pub fn space_soon(path: &Path, ctx: &egui::Context) -> Option<(u64, u64)> {
    use std::collections::HashMap;
    type Kept = HashMap<PathBuf, (Option<std::time::Instant>, Option<(u64, u64)>, bool)>;
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let mut g = KEPT.lock().ok()?;
    let kept = g.get_or_insert_with(HashMap::new);
    let now = std::time::Instant::now();
    let (at, last, asking) = kept.get(path).copied().unwrap_or((None, None, false));
    if !asking && at.is_none_or(|at| now.duration_since(at) > std::time::Duration::from_secs(4)) {
        if kept.len() > 200 {
            kept.retain(|_, v| v.2);
        }
        kept.insert(path.to_path_buf(), (at, last, true));
        let (p, ctx) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let r = space(&p);
            if let Ok(mut g) = KEPT.lock() {
                g.get_or_insert_with(HashMap::new).insert(p, (Some(std::time::Instant::now()), r, false));
            }
            ctx.request_repaint();
        });
    }
    last
}

/// (free, whole) bytes of the drive a folder is on
pub fn space(path: &Path) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
}

#[cfg(test)]
mod tests {
    /// a partition's disk is found: the one it starts with (#320)
    #[test]
    fn a_partitions_disk_is_found() {
        for (_, _, dev) in super::mounts().into_iter().filter(|m| m.2.starts_with("/dev/sd") || m.2.starts_with("/dev/nvme") || m.2.starts_with("/dev/vd")) {
            let real = std::fs::canonicalize(&dev).unwrap();
            let name = real.file_name().unwrap().to_string_lossy().into_owned();
            let disk = super::disk_of(&dev).expect("a disk");
            assert!(name.starts_with(&disk), "{name} on {disk}");
            assert!(super::still_mounted_with(&dev).unwrap().iter().all(|p| p.is_absolute()));
        }
    }

    #[test]
    fn the_bsds_mount_lines_are_read() {
        let freebsd = "/dev/ada0p2 on / (ufs, local, soft-updates)\ndevfs on /dev (devfs)\n/dev/da0s1 on /media/usb stick (msdosfs, local)\nzroot/home on /home (zfs, local, noatime)";
        let m = mount_lines(freebsd);
        assert_eq!(m.iter().map(|x| (x.0.to_string_lossy().into_owned(), x.1.as_str())).collect::<Vec<_>>(),
            [("/".to_string(), "ufs"), ("/media/usb stick".to_string(), "msdosfs"), ("/home".to_string(), "zfs")]);
        let openbsd = "/dev/sd0a on / type ffs (local)\n/dev/sd1i on /mnt/stick type msdos (local, nodev)\nmfs:123 on /tmp type mfs (asynchronous)";
        let m = mount_lines(openbsd);
        assert_eq!(m.iter().map(|x| (x.0.to_string_lossy().into_owned(), x.2.as_str())).collect::<Vec<_>>(),
            [("/".to_string(), "/dev/sd0a"), ("/mnt/stick".to_string(), "/dev/sd1i")]);
    }

    use super::*;

    #[test]
    fn mount_table_paths() {
        assert_eq!(unoctal("/run/media/me/My\\040Drive"), "/run/media/me/My Drive");
        assert_eq!(unoctal("/plain"), "/plain");
        assert_eq!(unoctal("/odd\\"), "/odd\\");
    }

    #[test]
    fn system_folders_are_not_drives() {
        assert!(system_path(Path::new("/boot")));
        assert!(system_path(Path::new("/var/cache/distfiles")));
        assert!(system_path(Path::new("/home")));
        assert!(!system_path(Path::new("/")));
        assert!(!system_path(Path::new("/mnt/games")));
        assert!(!system_path(Path::new("/run/media/me/USB")));
    }
}

/// a drive plugged in, taken out, mounted or let go: said at once (`changed` set, a frame asked
/// for), not found by asking lsblk every few seconds. A new disk shows as a node in /dev; a
/// mount changes /proc/self/mountinfo, which says so to poll() (POLLPRI)
pub fn watch_drives(ctx: &egui::Context) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let changed = std::sync::Arc::new(AtomicBool::new(false));
    let (flag, ctx) = (changed.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("strata-drives".into())
        .spawn(move || {
            use std::io::{Read, Seek};
            let Ok(mut mounts) = std::fs::File::open("/proc/self/mountinfo") else { return };
            let mut sink = Vec::new();
            let _ = mounts.read_to_end(&mut sink);
            let ino = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
            if ino >= 0 {
                unsafe { libc::inotify_add_watch(ino, c"/dev".as_ptr(), libc::IN_CREATE | libc::IN_DELETE) };
                // (a phone or camera plugged in: a new node in its bus's folder)
                for bus in std::fs::read_dir("/dev/bus/usb").into_iter().flatten().flatten() {
                    if let Ok(c) = std::ffi::CString::new(bus.path().as_os_str().as_encoded_bytes()) {
                        unsafe { libc::inotify_add_watch(ino, c.as_ptr(), libc::IN_CREATE | libc::IN_DELETE) };
                    }
                }
            }
            use std::os::fd::AsRawFd;
            let mut buf = [0u8; 4096];
            loop {
                let mut fds = [libc::pollfd { fd: mounts.as_raw_fd(), events: libc::POLLPRI, revents: 0 }, libc::pollfd { fd: ino, events: libc::POLLIN, revents: 0 }];
                if unsafe { libc::poll(fds.as_mut_ptr(), if ino >= 0 { 2 } else { 1 }, -1) } < 0 {
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    return;
                }
                // (a disk's partitions come a moment after the disk, its label after that: looked
                // at once things settle, and again a little later)
                std::thread::sleep(std::time::Duration::from_millis(300));
                if ino >= 0 {
                    while unsafe { libc::read(ino, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
                }
                sink.clear();
                let _ = mounts.rewind();
                let _ = mounts.read_to_end(&mut sink);
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
                std::thread::sleep(std::time::Duration::from_millis(1200));
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        })
        .ok();
    changed
}

#[cfg(test)]
mod drive_watch_tests {
    /// STRATA_DRIVE_WATCH=1 cargo test --release -- --ignored a_mount_is_seen --nocapture, and
    /// mount something (a FUSE folder) within 15 s of starting it
    #[test]
    #[ignore]
    fn a_mount_is_seen() {
        if std::env::var_os("STRATA_DRIVE_WATCH").is_none() {
            return;
        }
        let ctx = egui::Context::default();
        let flag = super::watch_drives(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!flag.load(std::sync::atomic::Ordering::Relaxed), "said with nothing changed");
        let start = std::time::Instant::now();
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            assert!(start.elapsed().as_secs() < 15, "the mount wasn't seen");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        eprintln!("mount seen {:.0} ms after the wait began", start.elapsed().as_secs_f64() * 1000.0);
    }
}
