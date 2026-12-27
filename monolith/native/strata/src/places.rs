//! The side bar: your folders (Home, Documents, Music… wherever your desktop says they are), the
//! trash, your bookmarks (the list GTK file managers and file choosers share, so a bookmark made
//! here shows in them and theirs here), and the drives, mounted or not.

use std::path::{Path, PathBuf};

use crate::dir::Place;
use crate::util;
use crate::i18n::{tr, trf};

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
        // (the folders' names on the disk where no user-dirs.dirs says: never translated (#63))
        [
            ("DESKTOP", "Desktop", &["user-desktop", "folder-desktop", "folder"][..]), // (not words)
            ("DOCUMENTS", "Documents", &["folder-documents", "folder"]), // (not words)
            ("DOWNLOAD", "Downloads", &["folder-download", "folder-downloads", "folder"]), // (not words)
            ("MUSIC", "Music", &["folder-music", "folder"]), // (not words)
            ("PICTURES", "Pictures", &["folder-pictures", "folder-images", "folder"]), // (not words)
            ("VIDEOS", "Videos", &["folder-videos", "folder-video", "folder"]), // (not words)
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
    let mut v = vec![Spot { name: tr("Home").into(), place: Place::Dir(home.clone()), icons: names(&["user-home", "folder-home", "folder"]), bookmark: false }];
    for (p, icons) in user_dirs() {
        if p.is_dir() {
            v.push(Spot { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), place: Place::Dir(p), icons, bookmark: false });
        }
    }
    v.push(Spot { name: tr("Trash").into(), place: Place::Trash, icons: names(&["user-trash", "trashcan_empty", "folder"]), bookmark: false });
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

/// a row of the side bar
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    /// of the fixed ones and the bookmarks, one list after the other
    Spot(usize),
    Drive(usize),
    Server(usize),
}

/// the row that says where you are: the place itself, else the closest one it is in. (Only the place itself was
/// marked: in a folder inside one, as Back often ends in, none was. And a bookmark on another drive gave its mark
/// to the drive)
pub fn row_of<'a>(here: &Place, spots: impl Iterator<Item = &'a Spot>, drives: &[Drive], servers: &[crate::net::Server]) -> Option<Row> {
    let mut best: Option<(usize, Row)> = None;
    let mut look = |at: Option<&Path>, row: Row| {
        if let (Some(at), Some(h)) = (at, here.dir()) {
            let deep = at.components().count();
            if h.starts_with(at) && best.is_none_or(|b| deep > b.0) {
                best = Some((deep, row));
            }
        }
    };
    for (i, s) in spots.enumerate() {
        if s.place == *here {
            return Some(Row::Spot(i));
        }
        look(s.place.dir(), Row::Spot(i));
    }
    drives.iter().enumerate().for_each(|(i, d)| look(d.mount.as_deref(), Row::Drive(i)));
    servers.iter().enumerate().for_each(|(i, s)| look(s.mount.as_deref(), Row::Server(i)));
    best.map(|b| b.1)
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

/// a file system that holds files someone would look at (FreeBSD's FUSE ones are "fusefs.sshfs"
/// and the like; gvfs's own is not one)
fn real_fs(fs: &str) -> bool {
    REAL_FS.contains(&fs) || fs.strip_prefix("fusefs.").is_some_and(|k| !["gvfsd-fuse", "portal", "doc"].contains(&k))
}

/// (mount point, file system, device) of every real file system mounted
fn mounts() -> Vec<(PathBuf, String, String)> {
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for m in mount_table() {
        if real_fs(&m.1) && !out.iter().any(|o| o.0 == m.0) {
            out.push(m);
        }
    }
    out
}

/// every mount point, whatever is mounted there (a FUSE folder of a server or a phone too)
pub fn mounted_dirs() -> Vec<PathBuf> {
    mount_table().into_iter().map(|m| m.0).collect()
}

/// (mount point, file system, device) of everything mounted, in the table's order: Linux's
/// /proc/self/mountinfo, FreeBSD's getmntinfo, else what `mount` prints
fn mount_table() -> Vec<(PathBuf, String, String)> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    if text.is_empty() {
        #[cfg(any(target_os = "freebsd", target_os = "dragonfly"))]
        if let Some(v) = mntinfo() {
            return v;
        }
        // (no /proc: the other BSDs. `mount` lists them)
        let out = std::process::Command::new("mount").stderr(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        return mount_lines(&out);
    }
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for l in text.lines() {
        let Some((left, right)) = l.split_once(" - ") else { continue };
        let Some(point) = left.split(' ').nth(4) else { continue };
        let mut r = right.split(' ');
        let (Some(fs), Some(dev)) = (r.next(), r.next()) else { continue };
        out.push((PathBuf::from(unoctal(point)), fs.to_string(), unoctal(dev)));
    }
    out
}

/// (FreeBSD: the kernel's own list, no program started; names with spaces kept whole)
#[cfg(any(target_os = "freebsd", target_os = "dragonfly"))]
fn mntinfo() -> Option<Vec<(PathBuf, String, String)>> {
    use std::os::unix::ffi::OsStrExt;
    // (its list is one buffer for the whole program: one caller at a time, copied out at once)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list: *mut libc::statfs = std::ptr::null_mut();
    // (MNT_NOWAIT: what the kernel has, without asking a slow server again)
    let n = unsafe { libc::getmntinfo(&mut list, libc::MNT_NOWAIT) };
    if n <= 0 || list.is_null() {
        return None;
    }
    let text = |a: &[libc::c_char]| unsafe { std::ffi::CStr::from_ptr(a.as_ptr()) }.to_bytes().to_vec();
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for s in unsafe { std::slice::from_raw_parts(list, n as usize) } {
        let p = PathBuf::from(std::ffi::OsStr::from_bytes(&text(&s.f_mntonname)));
        out.push((p, String::from_utf8_lossy(&text(&s.f_fstypename)).into_owned(), String::from_utf8_lossy(&text(&s.f_mntfromname)).into_owned()));
    }
    Some(out)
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
        out.push((PathBuf::from(point), fs.to_string(), dev.to_string()));
    }
    out
}

/// the tops of the drives (for finding their trash folders)
/// the kind of file system something is on, as its mount says ("btrfs", "fuseblk")
pub fn kind_of(at: &Path) -> Option<String> {
    mounts().into_iter().filter(|(p, _, _)| at.starts_with(p)).max_by_key(|(p, _, _)| p.as_os_str().len()).map(|m| m.1)
}

pub fn mount_points() -> Vec<PathBuf> {
    mounts().into_iter().map(|m| m.0).filter(|p| p != Path::new("/")).collect()
}

fn system_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    if s.starts_with("/run/media/") {
        return false;
    }
    s == "/home" || ["/boot", "/efi", "/nix", "/snap", "/var", "/usr", "/proc", "/sys", "/dev", "/run", "/tmp", "/opt", "/srv", "/etc", "/gnu", "/zroot", "/compat"].iter().any(|x| s == *x || s.starts_with(&format!("{x}/")))
}

/// The drives: what is mounted where you would look for it (the system's own, /mnt, /media,
/// removable ones), and the partitions that could be mounted. `lsblk` gives their names.
pub fn drives() -> Vec<Drive> {
    let mounted = mounts();
    let mut labels: Vec<(String, String, String, bool, Option<String>)> = Vec::new(); // (device, label (a line break first: made from its size), fs, removable, mount point)
    if let Ok(o) = std::process::Command::new("lsblk").args(["-J", "-o", "PATH,LABEL,SIZE,FSTYPE,MOUNTPOINT,RM,HOTPLUG,TYPE,PARTTYPE"]).stderr(std::process::Stdio::null()).output() {
        if let Ok(j) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
            fn walk(v: &serde_json::Value, out: &mut Vec<(String, String, String, bool, Option<String>)>) {
                for d in v.as_array().into_iter().flatten() {
                    let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
                    let b = |k: &str| d[k].as_bool().unwrap_or(false) || d[k].as_str() == Some("1");
                    // (the firmware's and the boot loader's own partitions are not places for files)
                    let own = ["c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "e3c9e316-0b5c-4db8-817d-f92df00215ae", "21686148-6449-6e6f-744e-656564454649", "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", "0xef", "0x82"].contains(&s("parttype").to_lowercase().as_str());
                    if !s("fstype").is_empty() && !own {
                        // (without a label of its own: "20G drive", unless it is mounted: see below)
                        let label = if s("label").is_empty() { format!("\n{}", trf("{} drive", &[&(s("size"))])) } else { s("label") };
                        out.push((s("path"), label, s("fstype"), b("rm") || b("hotplug"), d["mountpoint"].as_str().map(String::from)));
                    }
                    walk(&d["children"], out);
                }
            }
            walk(&j["blockdevices"], &mut labels);
        }
    }
    // (no lsblk, as on FreeBSD: what udisks knows (bsdisks there); without it, the mounted ones)
    if labels.is_empty() && !util::has("lsblk") {
        labels = crate::udisks::known().into_iter().filter(|f| !f.leave).map(|f| (f.device, if f.named { f.name } else { format!("\n{}", f.name) }, String::new(), f.removable, f.mounted.map(|m| m.to_string_lossy().into_owned()))).collect();
    }
    let mut out: Vec<Drive> = Vec::new();
    for (point, _fs, dev) in &mounted {
        if system_path(point) {
            continue;
        }
        let known = labels.iter().find(|l| l.0 == *dev);
        let name = if point == Path::new("/") {
            tr("System").to_string()
        } else {
            known.map(|l| l.1.clone()).filter(|n| !n.starts_with('\n')).unwrap_or_else(|| point.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        };
        out.push(Drive { name, device: if dev.starts_with("/dev/") { dev.clone() } else { String::new() }, mount: Some(point.clone()), removable: known.map(|l| l.3).unwrap_or_else(|| removable_by_name(dev, point)) });
    }
    for (dev, label, fs, removable, point) in labels {
        let skip_fs = ["swap", "crypto_LUKS", "LVM2_member", "linux_raid_member", "zfs_member"].contains(&fs.as_str());
        if skip_fs || point.is_some() || mounted.iter().any(|m| m.2 == dev) || (!removable && label == "EFI") {
            continue;
        }
        out.push(Drive { name: label.trim_start_matches('\n').to_string(), device: dev, mount: None, removable });
    }
    // (phones and cameras by USB: "mtp:001,005", mounted by phones.rs)
    let phones = crate::phones::list();
    for p in &phones {
        out.push(Drive { name: p.name.clone(), device: p.device(), mount: crate::phones::mounted_at(p, &phones), removable: true });
    }
    out
}

/// (FreeBSD with nothing to ask: USB sticks and cards are da*, discs cd*, SD readers mmcsd*, and
/// its automounter puts them in /media)
fn removable_by_name(dev: &str, point: &Path) -> bool {
    cfg!(any(target_os = "freebsd", target_os = "dragonfly"))
        && (["/dev/da", "/dev/cd", "/dev/mmcsd", "/dev/msdosfs/", "/dev/iso9660/"].iter().any(|d| dev.starts_with(d)) || point.starts_with("/media"))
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

/// whether a folder is there, for what is drawn each frame: asked on a thread of its own and kept
/// a few seconds (there, till the first answer). A folder on a server that is gone held the
/// whole window up, every frame
pub fn there_soon(path: &Path, ctx: &egui::Context) -> bool {
    use std::collections::HashMap;
    type Kept = HashMap<PathBuf, (Option<std::time::Instant>, bool, bool)>;
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let Ok(mut g) = KEPT.lock() else { return true };
    let kept = g.get_or_insert_with(HashMap::new);
    let (at, there, asking) = kept.get(path).copied().unwrap_or((None, true, false));
    if !asking && at.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(4)) {
        if kept.len() > 200 {
            kept.retain(|_, v| v.2);
        }
        kept.insert(path.to_path_buf(), (at, there, true));
        let (p, ctx) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let r = p.is_dir();
            if let Ok(mut g) = KEPT.lock() {
                g.get_or_insert_with(HashMap::new).insert(p, (Some(std::time::Instant::now()), r, false));
            }
            if r != there {
                ctx.request_repaint();
            }
        });
    }
    there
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
    fn the_side_bar_marks_the_closest_place() {
        let dir = |p: &str| Place::Dir(p.into());
        let spot = |p: Place| Spot { name: String::new(), place: p, icons: vec![], bookmark: false };
        let spots = [spot(dir("/home/me")), spot(dir("/home/me/Downloads")), spot(Place::Trash), spot(dir("/mnt/data/music"))];
        let drive = |m: Option<&str>| Drive { name: String::new(), device: "/dev/x".into(), mount: m.map(Into::into), removable: false };
        let drives = [drive(Some("/")), drive(Some("/mnt/data")), drive(None)];
        let servers = [crate::net::Server { url: String::new(), name: String::new(), mount: Some("/run/user/1/gvfs/nas".into()), kept: true }];
        for (here, row) in [
            (dir("/home/me"), Some(Row::Spot(0))),
            (dir("/home/me/.local/share"), Some(Row::Spot(0))),
            (dir("/home/me/Downloads/a/b"), Some(Row::Spot(1))),
            (dir("/home/me/Downloads2"), Some(Row::Spot(0))),
            (Place::Trash, Some(Row::Spot(2))),
            (Place::Recent, None),
            (dir("/mnt/data/music/Songs"), Some(Row::Spot(3))),
            (dir("/mnt/data/other"), Some(Row::Drive(1))),
            (dir("/usr/share"), Some(Row::Drive(0))),
            (dir("/run/user/1/gvfs/nas/films"), Some(Row::Server(0))),
        ] {
            assert_eq!(row_of(&here, spots.iter(), &drives, &servers), row, "{here:?}");
        }
    }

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
        let m: Vec<_> = mount_lines(freebsd).into_iter().filter(|x| real_fs(&x.1)).collect();
        assert_eq!(m.iter().map(|x| (x.0.to_string_lossy().into_owned(), x.1.as_str())).collect::<Vec<_>>(),
            [("/".to_string(), "ufs"), ("/media/usb stick".to_string(), "msdosfs"), ("/home".to_string(), "zfs")]);
        let openbsd = "/dev/sd0a on / type ffs (local)\n/dev/sd1i on /mnt/stick type msdos (local, nodev)\nmfs:123 on /tmp type mfs (asynchronous)";
        let m: Vec<_> = mount_lines(openbsd).into_iter().filter(|x| real_fs(&x.1)).collect();
        assert_eq!(m.iter().map(|x| (x.0.to_string_lossy().into_owned(), x.2.as_str())).collect::<Vec<_>>(),
            [("/".to_string(), "/dev/sd0a"), ("/mnt/stick".to_string(), "/dev/sd1i")]);
    }

    use super::*;

    #[test]
    fn devd_disk_messages_are_told_apart() {
        assert!(devd_says_disk("!system=DEVFS subsystem=CDEV type=CREATE cdev=da0p1"));
        assert!(devd_says_disk("!system=GEOM subsystem=DEV type=DESTROY cdev=msdosfs/STICK"));
        assert!(!devd_says_disk("!system=DEVFS subsystem=CDEV type=CREATE cdev=pts/3"));
        assert!(!devd_says_disk("!system=IFNET subsystem=wlan0 type=LINK_UP"));
        assert!(!devd_says_disk("+uhid0 at bus=0 sernum= on uhub2"));
    }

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
        assert!(system_path(Path::new("/zroot")), "FreeBSD's pool");
        assert!(!system_path(Path::new("/")));
        assert!(!system_path(Path::new("/mnt/data")));
        assert!(!system_path(Path::new("/run/media/me/USB")));
    }
}

/// a drive plugged in, taken out, mounted or let go: said at once (`changed` set, a frame asked
/// for), not found by asking lsblk every few seconds. Linux: a new disk shows as a node in /dev; a
/// mount changes /proc/self/mountinfo, which says so to poll() (POLLPRI). FreeBSD: a kqueue tells
/// of mounts, devd of disks. Elsewhere the mount table is looked at every few seconds
pub fn watch_drives(ctx: &egui::Context) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let changed = std::sync::Arc::new(AtomicBool::new(false));
    let (flag, ctx) = (changed.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("strata-drives".into())
        .spawn(move || {
            // (a disk's partitions come a moment after the disk, its label after that: looked
            // at once things settle, and again a little later)
            let say = || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
                std::thread::sleep(std::time::Duration::from_millis(1200));
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            };
            watch_loop(&say);
        })
        .ok();
    changed
}

#[cfg(target_os = "linux")]
fn watch_loop(say: &dyn Fn()) {
    use std::io::{Read, Seek};
    let Ok(mut mounts) = std::fs::File::open("/proc/self/mountinfo") else { return poll_loop(say) };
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
        say();
        // (what came meanwhile was seen by the second look)
        if ino >= 0 {
            while unsafe { libc::read(ino, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
        sink.clear();
        let _ = mounts.rewind();
        let _ = mounts.read_to_end(&mut sink);
    }
}

/// (FreeBSD: EVFILT_FS fires on every mount and unmount; devd's socket says when a disk or a
/// partition comes or goes. Without devd only mounts are seen)
#[cfg(any(target_os = "freebsd", target_os = "dragonfly"))]
fn watch_loop(say: &dyn Fn()) {
    let kq = unsafe { libc::kqueue() };
    if kq < 0 {
        return poll_loop(say);
    }
    let add = |ident: usize, filter: i16| {
        let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
        ev.ident = ident as _;
        ev.filter = filter;
        ev.flags = libc::EV_ADD | libc::EV_CLEAR;
        unsafe { libc::kevent(kq, &ev, 1, std::ptr::null_mut(), 0, std::ptr::null()) == 0 }
    };
    if !add(0, libc::EVFILT_FS) {
        unsafe { libc::close(kq) };
        return poll_loop(say);
    }
    let mut devd = devd_socket();
    if devd >= 0 && !add(devd as usize, libc::EVFILT_READ) {
        unsafe { libc::close(devd) };
        devd = -1;
    }
    let mut buf = [0u8; 2048];
    loop {
        let mut evs: [libc::kevent; 8] = unsafe { std::mem::zeroed() };
        let n = unsafe { libc::kevent(kq, std::ptr::null(), 0, evs.as_mut_ptr(), evs.len() as _, std::ptr::null()) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        let mut any = false;
        for ev in &evs[..n as usize] {
            if ev.filter == libc::EVFILT_FS {
                any = true;
            } else if devd >= 0 && ev.filter == libc::EVFILT_READ {
                loop {
                    let r = unsafe { libc::recv(devd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
                    if r == 0 {
                        // (devd restarted: its socket closed, only mounts are told from now)
                        unsafe { libc::close(devd) };
                        devd = -1;
                        break;
                    }
                    if r < 0 {
                        break;
                    }
                    any |= devd_says_disk(&String::from_utf8_lossy(&buf[..r as usize]));
                }
            }
        }
        if any {
            say();
        }
    }
}

/// devd's socket for anyone to listen on (-1: not there)
#[cfg(any(target_os = "freebsd", target_os = "dragonfly"))]
fn devd_socket() -> i32 {
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return -1;
    }
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::AF_UNIX as _;
    let path = b"/var/run/devd.seqpacket.pipe";
    for (d, s) in addr.sun_path.iter_mut().zip(path) {
        *d = *s as _;
    }
    let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    if unsafe { libc::connect(fd, (&addr as *const libc::sockaddr_un).cast(), len) } != 0 {
        unsafe { libc::close(fd) };
        return -1;
    }
    fd
}

/// a devd message about a disk or a partition (not a terminal, a sound card, a network…):
/// "!system=DEVFS subsystem=CDEV type=CREATE cdev=da0p1", or GEOM's same
#[cfg_attr(not(any(target_os = "freebsd", target_os = "dragonfly")), allow(dead_code))]
fn devd_says_disk(msg: &str) -> bool {
    const DISKS: &[&str] = &["da", "ada", "nvd", "nda", "cd", "mmcsd", "sdda", "gpt/", "gptid/", "diskid/", "label/", "msdosfs/", "ufs/", "ext2fs/", "iso9660/", "ntfs/"];
    msg.lines().any(|l| {
        (l.contains("system=DEVFS") || l.contains("system=GEOM"))
            && l.split_whitespace().find_map(|w| w.strip_prefix("cdev=")).is_some_and(|c| DISKS.iter().any(|d| c.starts_with(d)))
    })
}

/// (no way to be told: the mount table looked at every few seconds)
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn poll_loop(say: &dyn Fn()) {
    let mut last = mounted_dirs();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let now = mounted_dirs();
        if now != last {
            last = now;
            say();
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "dragonfly")))]
fn watch_loop(say: &dyn Fn()) {
    poll_loop(say)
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
