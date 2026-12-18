//! Phones and cameras plugged in by USB, in the side bar with the drives: Android phones (MTP)
//! and cameras or iPhones' photos (PTP). Seen in the kernel's list of USB devices; opened with
//! what's there: gvfs's MTP/PTP parts (through gio), else jmtpfs, simple-mtpfs or go-mtpfs.

use crate::util;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    pub bus: u32,
    pub dev: u32,
    pub name: String,
    /// MTP (a phone's files); else PTP (a camera's photos)
    pub mtp: bool,
}

impl Phone {
    /// what the drives list calls it: "mtp:001,005"
    pub fn device(&self) -> String {
        format!("{}:{:03},{:03}", if self.mtp { "mtp" } else { "ptp" }, self.bus, self.dev)
    }
}

/// the kernel's USB devices (STRATA_SYS_USB: another folder laid out the same, for the tests)
fn sys_usb() -> PathBuf {
    std::env::var_os("STRATA_SYS_USB").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/sys/bus/usb/devices"))
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// the phones and cameras plugged in now
pub fn list() -> Vec<Phone> {
    let root = sys_usb();
    let Ok(rd) = std::fs::read_dir(&root) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // (a device, not one of its interfaces ("1-2:1.0") nor a hub's root ("usb1"))
        if name.contains(':') || name.starts_with("usb") {
            continue;
        }
        let d = root.join(&name);
        let (Ok(bus), Ok(dev)) = (read(&d.join("busnum")).parse::<u32>(), read(&d.join("devnum")).parse::<u32>()) else { continue };
        let (mut mtp, mut ptp) = (false, false);
        if let Ok(parts) = std::fs::read_dir(&d) {
            for p in parts.flatten() {
                let pn = p.file_name().to_string_lossy().into_owned();
                if !pn.starts_with(&format!("{name}:")) {
                    continue;
                }
                let words = read(&p.path().join("interface")).to_uppercase();
                if words.contains("MTP") {
                    mtp = true;
                } else if read(&p.path().join("bInterfaceClass")) == "06" {
                    ptp = true;
                }
            }
        }
        if !mtp && !ptp {
            continue;
        }
        let (maker, product) = (read(&d.join("manufacturer")), read(&d.join("product")));
        // (the maker's name once: "Canon EOS 250D", not "Canon Inc. Canon EOS 250D")
        let brand = maker.split_whitespace().next().unwrap_or("").trim_end_matches([',', '.']).to_lowercase();
        let name = match (maker.is_empty(), product.is_empty()) {
            (_, false) if maker.is_empty() || product.to_lowercase().contains(&brand) => product,
            (false, false) => format!("{maker} {product}"),
            (false, true) => maker,
            _ => if mtp { "Phone".into() } else { "Camera".into() },
        };
        out.push(Phone { bus, dev, name, mtp });
    }
    out.sort_by_key(|p| (p.bus, p.dev));
    out
}

fn runtime() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// where Strata mounts it itself (jmtpfs and the like)
fn own_point(p: &Phone) -> PathBuf {
    runtime().join("strata").join("phones").join(format!("{:03}-{:03}", p.bus, p.dev))
}

fn gvfs_has(part: &str) -> bool {
    // (/usr/lib itself: Arch puts them there (#720))
    ["/usr/libexec", "/usr/lib", "/usr/lib/gvfs", "/usr/lib/x86_64-linux-gnu/gvfs", "/usr/lib/aarch64-linux-gnu/gvfs", "/usr/lib64/gvfs", "/usr/local/libexec", "/run/current-system/sw/libexec"]
        .iter()
        .any(|d| Path::new(d).join(format!("gvfsd-{part}")).exists())
}

/// gio's address for it
fn uri(p: &Phone) -> String {
    format!("{}://[usb:{:03},{:03}]/", if p.mtp { "mtp" } else { "gphoto2" }, p.bus, p.dev)
}

/// the folders gvfs shows phones and cameras in now
fn gvfs_dirs(mtp: bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(runtime().join("gvfs")) else { return Vec::new() };
    let pre = if mtp { "mtp:" } else { "gphoto2:" };
    rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(pre)).map(|e| e.path()).collect()
}

fn mounted_points() -> Vec<PathBuf> {
    let t = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    t.lines().filter_map(|l| l.split(' ').nth(4)).map(|p| PathBuf::from(p.replace("\\040", " "))).collect()
}

/// where its files are now, if it's open
pub fn mounted_at(p: &Phone, all: &[Phone]) -> Option<PathBuf> {
    let own = own_point(p);
    if mounted_points().contains(&own) {
        return Some(own);
    }
    // (gvfs names its folders by the phone's serial, not its place on the bus: when it's the
    // only one of its kind plugged in, its folder is the one there)
    let g = gvfs_dirs(p.mtp);
    if g.len() == 1 && all.iter().filter(|x| x.mtp == p.mtp).count() == 1 {
        return g.into_iter().next();
    }
    // (else the one whose name has the device's address: older gvfs names them so)
    let addr = format!("{:03},{:03}", p.bus, p.dev);
    if let Some(d) = g.iter().find(|d| d.to_string_lossy().contains(&addr)) {
        return Some(d.clone());
    }
    // (else gio says where its address is: folders named by serial, with two phones plugged in,
    // matched none and the open one looked gone (#414))
    if g.is_empty() || !util::has("gio") {
        return None;
    }
    let o = util::gio().args(["info", "-a", "standard::name", &uri(p)]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let local = text.lines().find_map(|l| l.trim().strip_prefix("local path:")).map(|v| PathBuf::from(v.trim()))?;
    g.into_iter().find(|d| local.starts_with(d))
}

/// what's missing to open phones (None: something is there)
pub fn missing(mtp: bool) -> Option<&'static str> {
    let any = if mtp {
        gvfs_has("mtp") && util::has("gio") || ["jmtpfs", "simple-mtpfs", "go-mtpfs"].iter().any(|t| util::has(t))
    } else {
        gvfs_has("gphoto2") && util::has("gio")
    };
    (!any).then_some(if mtp { "Opening phones needs gvfs's MTP part (gvfs-mtp) or jmtpfs" } else { "Opening cameras needs gvfs's camera part (gvfs-gphoto2)" })
}

fn quiet(c: &mut Command) -> Result<std::process::Output, String> {
    let prog = c.get_program().to_string_lossy().into_owned();
    c.stdin(Stdio::null()).output().map_err(|e| format!("Couldn't start {prog}: {e}"))
}

fn said(o: &std::process::Output) -> String {
    let e = String::from_utf8_lossy(&o.stderr);
    e.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()
}

/// it opened; where its files are. (Slow: in the background)
pub fn mount(device: &str) -> Result<PathBuf, String> {
    let all = list();
    let p = all.iter().find(|p| p.device() == device).cloned().ok_or("It isn't plugged in any more")?;
    if let Some(at) = mounted_at(&p, &all) {
        return Ok(at);
    }
    // (the advice for what it is: a camera has nothing to unlock (#416))
    let locked = if p.mtp { "Unlock the phone, and on it pick “File transfer” (or allow access), then try again" } else { "Turn the camera on (in its mode for connecting to a computer, if it has one), then try again" };
    let part = if p.mtp { "mtp" } else { "gphoto2" };
    let mut why = String::new();
    if gvfs_has(part) && util::has("gio") {
        let o = quiet(util::gio().args(["mount", &uri(&p)]))?;
        if o.status.success() || said(&o).contains("already mounted") {
            for _ in 0..30 {
                if let Some(at) = mounted_at(&p, &all) {
                    return Ok(at);
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        why = said(&o);
    }
    if p.mtp {
        let at = own_point(&p);
        std::fs::create_dir_all(&at).map_err(|e| e.to_string())?;
        let tries: Vec<(&str, Vec<String>)> = vec![
            ("jmtpfs", vec![format!("-device={},{}", p.bus, p.dev), at.to_string_lossy().into_owned()]),
            ("simple-mtpfs", simple_mtpfs_args(&p, &all, &at)),
            // (go-mtpfs can't be told which phone: only when there is one (#413))
            ("go-mtpfs", if all.iter().filter(|x| x.mtp).count() == 1 { vec![at.to_string_lossy().into_owned()] } else { Vec::new() }),
        ];
        for (tool, args) in tries {
            if !util::has(tool) || args.is_empty() {
                continue;
            }
            if tool == "go-mtpfs" {
                // (it stays running while mounted: started on its own, and waited for when it
                // ends: unmounted, it stayed in the list of programs as a dead one until Strata
                // was closed (#58))
                let _ = util::spawn_detached(Command::new(tool).args(&args));
            } else {
                let o = quiet(Command::new(tool).args(&args))?;
                if !o.status.success() {
                    why = said(&o);
                    continue;
                }
            }
            for _ in 0..50 {
                if mounted_points().contains(&at) {
                    return Ok(at);
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let _ = std::fs::remove_dir(&at);
    }
    if let Some(m) = missing(p.mtp) {
        return Err(m.into());
    }
    Err(if why.is_empty() { locked.into() } else { format!("{why}. {locked}") })
}

/// simple-mtpfs picks a device by its number in its own list: the one with this name
fn simple_mtpfs_args(p: &Phone, all: &[Phone], at: &Path) -> Vec<String> {
    let n = if all.iter().filter(|x| x.mtp).count() == 1 {
        Some(1)
    } else {
        let o = Command::new("simple-mtpfs").arg("--list-devices").stderr(Stdio::null()).output().ok();
        // (only a name that is one phone's: two of the same model both opened the first (#413))
        o.and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            let hits: Vec<&str> = text.lines().filter(|l| l.to_lowercase().contains(&p.name.to_lowercase())).collect();
            match hits.as_slice() {
                [l] => l.split(':').next()?.trim().parse::<u32>().ok(),
                _ => None,
            }
        })
    };
    match n {
        Some(n) => vec!["--device".into(), n.to_string(), at.to_string_lossy().into_owned()],
        None => Vec::new(),
    }
}

/// let go of (before it's unplugged)
pub fn unmount(device: &str) -> Result<(), String> {
    let all = list();
    let p = all.iter().find(|p| p.device() == device).cloned().ok_or("It isn't plugged in any more")?;
    let own = own_point(&p);
    if mounted_points().contains(&own) {
        for tool in ["fusermount3", "fusermount"] {
            if util::has(tool) {
                let o = quiet(Command::new(tool).arg("-u").arg(&own))?;
                if o.status.success() {
                    let _ = std::fs::remove_dir(&own);
                    return Ok(());
                }
                return Err(said(&o));
            }
        }
        return Err("Needs fusermount to let go of it".into());
    }
    if mounted_at(&p, &all).is_some() {
        let o = quiet(util::gio().args(["mount", "-u", &uri(&p)]))?;
        return if o.status.success() { Ok(()) } else { Err(said(&o)) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(root: &Path, name: &str, bus: u32, dev: u32, maker: &str, product: &str, parts: &[(&str, &str)]) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("busnum"), format!("{bus}\n")).unwrap();
        std::fs::write(d.join("devnum"), format!("{dev}\n")).unwrap();
        std::fs::write(d.join("manufacturer"), format!("{maker}\n")).unwrap();
        std::fs::write(d.join("product"), format!("{product}\n")).unwrap();
        for (i, (class, words)) in parts.iter().enumerate() {
            let p = d.join(format!("{name}:1.{i}"));
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("bInterfaceClass"), format!("{class}\n")).unwrap();
            if !words.is_empty() {
                std::fs::write(p.join("interface"), format!("{words}\n")).unwrap();
            }
        }
    }

    /// the kernel's list read: phones by their MTP part, cameras by their picture class; the
    /// keyboard, the hub, the drive are not phones. (Runs alone: it sets STRATA_SYS_USB)
    #[test]
    #[ignore]
    fn phones_and_cameras_are_found() {
        let root = std::env::temp_dir().join(format!("strata-usb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        device(&root, "1-2", 1, 5, "Google", "Pixel 8", &[("ff", "MTP"), ("ff", "ADB Interface")]);
        device(&root, "1-3", 1, 7, "Canon Inc.", "Canon EOS 250D", &[("06", "")]);
        device(&root, "3-1", 3, 2, "Wooting", "Wooting 60HE", &[("03", "")]);
        device(&root, "2-4", 2, 9, "SanDisk", "Ultra", &[("08", "")]);
        device(&root, "usb1", 1, 1, "Linux Foundation", "2.0 root hub", &[("09", "")]);
        unsafe { std::env::set_var("STRATA_SYS_USB", &root) };
        let found = list();
        assert_eq!(found, vec![
            Phone { bus: 1, dev: 5, name: "Google Pixel 8".into(), mtp: true },
            Phone { bus: 1, dev: 7, name: "Canon EOS 250D".into(), mtp: false },
        ]);
        assert_eq!(found[0].device(), "mtp:001,005");
        assert_eq!(uri(&found[1]), "gphoto2://[usb:001,007]/");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// opened and let go of, through a jmtpfs: STRATA_PHONE_STUB=<folder> with bin/jmtpfs (a stand-in
    /// that mounts a FUSE folder), XDG_RUNTIME_DIR in a scratch folder, PATH with the stand-in first
    #[test]
    #[ignore]
    fn a_phone_opens_and_lets_go() {
        let Some(stub) = std::env::var_os("STRATA_PHONE_STUB").map(PathBuf::from) else { return };
        assert!(runtime().starts_with(&stub), "XDG_RUNTIME_DIR must be in the scratch folder");
        let root = stub.join("usb");
        let _ = std::fs::remove_dir_all(&root);
        device(&root, "1-2", 1, 5, "Google", "Pixel 8", &[("ff", "MTP")]);
        unsafe { std::env::set_var("STRATA_SYS_USB", &root) };
        assert!(missing(true).is_none(), "the stand-in jmtpfs counts");
        let at = mount("mtp:001,005").expect("opened");
        assert_eq!(at, own_point(&list()[0]));
        assert!(mounted_points().contains(&at));
        std::fs::write(at.join("DCIM.txt"), "photos").unwrap();
        let d = crate::places::drives();
        let phone = d.iter().find(|x| x.device == "mtp:001,005").expect("in the drives list");
        assert_eq!((phone.name.as_str(), phone.mount.as_deref()), ("Google Pixel 8", Some(at.as_path())));
        assert_eq!(mount("mtp:001,005").unwrap(), at, "opened already: the same place");
        unmount("mtp:001,005").expect("let go");
        assert!(!mounted_points().contains(&at));
        assert!(mount("mtp:009,009").is_err(), "not plugged in");
    }
}
