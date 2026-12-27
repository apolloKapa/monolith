//! Servers: an SFTP (SSH), SMB (Windows sharing), FTP or WebDAV folder, mounted so it can be
//! used as any folder. Whatever the computer has does it: GVfs (`gio mount`, what GNOME's
//! file manager uses), sshfs, or rclone. Passwords go to the tool and nowhere else: never saved.
//! The servers you keep are in ~/.config/strata/servers, one address a line.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util;
use crate::i18n::{tr, trf};

#[derive(Clone, Debug, PartialEq)]
pub struct Addr {
    /// sftp, smb, ftp, dav, davs
    pub scheme: String,
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    /// the folder on the server ("" for its top; smb: the share first)
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Gio,
    Sshfs,
    Rclone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub url: String,
    pub name: String,
    /// where it is mounted now
    pub mount: Option<PathBuf>,
    pub kept: bool,
}

impl Addr {
    pub fn parse(text: &str) -> Result<Addr, String> {
        let t = text.trim();
        let (scheme, rest) = t.split_once("://").ok_or(tr("An address starts with sftp://, smb://, ftp:// or dav://"))?;
        let scheme = match scheme.to_lowercase().as_str() {
            "sftp" | "ssh" => "sftp",
            "smb" | "cifs" => "smb",
            "ftp" => "ftp",
            "dav" | "webdav" | "http" => "dav",
            "davs" | "webdavs" | "https" => "davs",
            other => return Err(trf("“{}://” isn't a kind of server Strata knows: sftp, smb, ftp or dav", &[&other])),
        }
        .to_string();
        let (auth_host, path) = match rest.find('/') {
            Some(i) => (&rest[..i], rest[i + 1..].trim_end_matches('/').to_string()),
            None => (rest, String::new()),
        };
        let (user, host_port) = match auth_host.rsplit_once('@') {
            Some((u, h)) => (Some(util::pct_decode(u.split(':').next().unwrap_or(u))).filter(|u| !u.is_empty()), h),
            None => (None, auth_host),
        };
        let (host, port) = match host_port.rsplit_once(':').filter(|(h, _)| !h.ends_with(']') || h.starts_with('[')) {
            // (0, or not a number ("office.local:abc"): said, not taken as part of the name (#734))
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h.to_string(), Some(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or(tr("That port isn't a number from 1 to 65535"))?)),
            Some((h, _)) if !(h.starts_with('[') && host_port.ends_with(']')) => return Err(tr("That port isn't a number from 1 to 65535").into()),
            _ => (host_port.to_string(), None),
        };
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || "\"',;\\".contains(c)) {
            return Err(tr("There's no server's name in that address").into());
        }
        // (a name starting with - would be taken for an option by sshfs and ssh)
        if host.starts_with('-') || user.as_deref().is_some_and(|u| u.starts_with('-') || u.contains(|c: char| c.is_control())) {
            return Err(tr("That server or user name can't start with -").into());
        }
        if scheme == "smb" && path.is_empty() {
            return Err(tr("An SMB address names a shared folder too: smb://server/share").into());
        }
        let path = util::pct_decode(&path);
        if path.split('/').any(|p| p == "..") {
            return Err(tr("A folder on the server can't have .. in it").into());
        }
        Ok(Addr { scheme, user, host, port, path })
    }

    /// as it is written back (and kept)
    pub fn url(&self) -> String {
        let user = self.user.as_ref().map(|u| format!("{}@", util::pct_encode(u))).unwrap_or_default();
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        let path = if self.path.is_empty() { String::new() } else { format!("/{}", util::pct_encode(&self.path)) };
        format!("{}://{user}{}{port}{path}", self.scheme, self.host)
    }

    pub fn name(&self) -> String {
        match (&self.user, self.scheme.as_str()) {
            (_, "smb") => trf("{} on {}", &[&(self.path.split('/').next().unwrap_or("")), &self.host]),
            (Some(u), _) => format!("{u}@{}", self.host),
            (None, _) => self.host.clone(),
        }
    }

    fn kind(&self) -> &'static str {
        match self.scheme.as_str() {
            "sftp" => "SFTP",
            "smb" => "SMB",
            "ftp" => "FTP",
            _ => "WebDAV",
        }
    }

    /// where sshfs and rclone mount it: its name, and a mark of its whole address (port and folder
    /// too): two folders on one server had the same place, and the second opened the first (#718)
    pub fn mount_point(&self) -> PathBuf {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in self.url().bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        let label: String = format!("{}-{}-{:08x}", self.scheme, self.name(), h as u32).chars().map(|c| if c.is_alphanumeric() || "@.-_".contains(c) { c } else { '_' }).collect();
        base().join(label)
    }
}

fn base() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| util::cache_dir().join("strata")).join("strata-servers")
}

/// GVfs can do this kind (its helper for it is installed)
fn gvfs_has(scheme: &str) -> bool {
    if !util::has("gio") {
        return false;
    }
    let helper = format!("gvfsd-{}", if scheme.starts_with("dav") { "dav" } else { scheme });
    // (/usr/lib itself: Arch puts them there (#720))
    ["/usr/libexec", "/usr/libexec/gvfs", "/usr/lib", "/usr/lib/gvfs", "/usr/lib64/gvfs", "/usr/lib/x86_64-linux-gnu/gvfs", "/usr/lib/aarch64-linux-gnu/gvfs", "/usr/local/libexec", "/run/current-system/sw/libexec"].iter().any(|d| Path::new(d).join(&helper).exists())
}

/// what can mount this kind, best first
pub fn tools(scheme: &str) -> Vec<Tool> {
    let mut v = Vec::new();
    let gio = gvfs_has(scheme);
    if scheme == "sftp" && util::has("sshfs") {
        v.push(Tool::Sshfs);
    }
    if gio {
        v.push(Tool::Gio);
    }
    if util::has("rclone") {
        v.push(Tool::Rclone);
    }
    v
}

/// what to install when nothing can
pub fn missing_says(a: &Addr) -> String {
    let what = if a.scheme == "sftp" { tr("sshfs, rclone or GVfs (with its SFTP part)") } else { tr("GVfs (with its SMB/FTP/WebDAV part) or rclone") };
    trf("Connecting to {} servers needs {}. Install one of them and try again.", &[&(a.kind()), &what])
}

/// (from the mount table as places.rs reads it: FreeBSD has no /proc/mounts nor /etc/mtab)
fn fuse_mounted(at: &Path) -> bool {
    crate::places::mounted_dirs().iter().any(|p| p == at)
}

/// where GVfs shows it, when it is mounted there
fn gio_path(a: &Addr) -> Option<PathBuf> {
    let o = util::gio().args(["info", "-a", "standard::name"]).arg(a.url()).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    let p = text.lines().find_map(|l| l.trim().strip_prefix("local path: ")).map(PathBuf::from)?;
    p.exists().then_some(p)
}

/// where it is mounted, if it is
pub fn mounted(a: &Addr) -> Option<PathBuf> {
    let at = a.mount_point();
    if fuse_mounted(&at) {
        return Some(at);
    }
    if gvfs_has(&a.scheme) { gio_path(a) } else { None }
}

/// a tool's last words, for when it fails
fn said(o: &std::process::Output) -> String {
    let e = String::from_utf8_lossy(&o.stderr);
    let e = e.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("").to_string();
    let low = e.to_lowercase();
    if low.contains("permission denied") || low.contains("authentication") || low.contains("logon failure") || low.contains("login incorrect") || low.contains("access denied") {
        tr("The server didn't take that name and password").into()
    } else if low.contains("could not resolve") || low.contains("name or service not known") || low.contains("no such host") {
        tr("There's no server by that name").into()
    } else if low.contains("connection refused") || low.contains("timed out") || low.contains("no route") || low.contains("unreachable") {
        tr("The server can't be reached").into()
    } else if e.is_empty() {
        tr("It didn't connect").into()
    } else {
        e
    }
}

fn run_with_input(cmd: &mut Command, input: &str) -> Result<std::process::Output, String> {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| trf("Couldn't start it: {}", &[&e]))?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

/// what to answer a question gio asks while mounting ("User [me]: ", "Password: ", "Choice: "…);
/// None: it isn't a question (yet). `said`: all it wrote since the last answer (what a choice is about)
pub fn gio_answer(prompt: &str, said: &str, a: &Addr, password: &str, asked_password: &mut u32) -> Option<Result<String, String>> {
    let p = prompt.trim_end();
    if !p.ends_with(':') {
        return None;
    }
    let low = p.to_lowercase();
    Some(if low.contains("password") {
        *asked_password += 1;
        if *asked_password > 1 {
            Err(tr("The server didn't take that name and password").into())
        } else if password.is_empty() {
            Err(tr("This server wants a password").into())
        } else {
            Ok(format!("{password}\n"))
        }
    } else if low.starts_with("user") {
        // (the name in the address, or the one it suggests)
        Ok(if p.contains('[') { "\n".to_string() } else { format!("{}\n", a.user.clone().unwrap_or_default()) })
    } else if low.starts_with("domain") {
        Ok("\n".into())
    } else if low.contains("anonymous") {
        Ok(if password.is_empty() && a.user.is_none() { "y\n" } else { "n\n" }.into())
    } else if low.contains("choice") {
        // (an SSH server not seen before: "Log In Anyway" is the first answer, as ssh's accept-new.
        // Nothing else: the same first answer took a TLS certificate GVfs doubted (davs, ftps: the
        // wrong name, self-signed, expired), and the password went to whoever answered)
        let about = said.to_lowercase();
        if a.scheme == "sftp" && !about.contains("certificate") {
            Ok("1\n".into())
        } else {
            let what: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('[') && !l.to_lowercase().starts_with("choice")).take(3).collect();
            Err(trf("The server's identity couldn't be checked, so Strata didn't connect{}", &[&(if what.is_empty() { String::new() } else { format!(": {}", what.join(" ")) })]))
        }
    } else {
        Err(trf("GVfs asked something Strata can't answer: {}", &[&p]))
    })
}

/// `gio mount`, answering its questions as they come (their order depends on the server)
fn gio_mount(a: &Addr, password: &str) -> Result<(), String> {
    use std::io::Read;
    let mut child = util::gio().arg("mount").arg(a.url()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| trf("Couldn't start gio: {}", &[&e]))?;
    let mut input = child.stdin.take();
    let mut stdout = child.stdout.take().ok_or(tr("gio has no output"))?;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
    let mut line = String::new();
    let mut heard = String::new();
    let mut asked = 0;
    let fail = |child: &mut std::process::Child, e: String| {
        let _ = child.kill();
        let _ = child.wait();
        Err(e)
    };
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = e.read_to_string(&mut err);
            }
            if st.success() || err.contains("already mounted") {
                return Ok(());
            }
            return Err(said(&std::process::Output { status: st, stdout: Vec::new(), stderr: err.into_bytes() }));
        }
        if std::time::Instant::now() > deadline {
            return fail(&mut child, tr("The server took too long to answer").into());
        }
        match rx.recv_timeout(std::time::Duration::from_millis(150)) {
            Ok(chunk) => {
                line.push_str(&String::from_utf8_lossy(&chunk));
                heard.push_str(&String::from_utf8_lossy(&chunk));
                if let Some(nl) = line.rfind('\n') {
                    line.drain(..=nl);
                }
                match gio_answer(&line, &heard, a, password, &mut asked) {
                    Some(Ok(ans)) => {
                        line.clear();
                        heard.clear();
                        if let Some(i) = input.as_mut() {
                            let _ = i.write_all(ans.as_bytes());
                            let _ = i.flush();
                        }
                    }
                    Some(Err(e)) => return fail(&mut child, e),
                    None => {}
                }
            }
            Err(_) => {}
        }
    }
}

/// the address as rclone writes a server it has no settings for (":sftp,host=…:path")
pub fn rclone_remote(a: &Addr, known_hosts: Option<&Path>) -> String {
    let q = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
    let mut opts = Vec::new();
    match a.scheme.as_str() {
        "dav" | "davs" => {
            let port = a.port.map(|p| format!(":{p}")).unwrap_or_default();
            let path = if a.path.is_empty() { String::new() } else { format!("/{}", util::pct_encode(&a.path)) };
            opts.push(format!("url={}", q(&format!("{}://{}{port}{path}", if a.scheme == "davs" { "https" } else { "http" }, a.host))));
        }
        _ => {
            opts.push(format!("host={}", q(&a.host)));
            if let Some(p) = a.port {
                opts.push(format!("port={p}"));
            }
        }
    }
    if let Some(u) = &a.user {
        opts.push(format!("user={}", q(u)));
    }
    // (the password isn't here: on rclone's command line every user on the computer could read it
    // in /proc for as long as the mount lasts (rclone_env)). An SSH server's key checked against
    // yours: none given, rclone took any server that answered
    if let (Some(k), "sftp") = (known_hosts, a.scheme.as_str()) {
        opts.push(format!("known_hosts_file={}", q(&k.to_string_lossy())));
    }
    let backend = rclone_backend(a);
    let path = match a.scheme.as_str() {
        "dav" | "davs" => String::new(),
        // (sftp: a folder that doesn't start at the top is in the user's home there)
        "sftp" if !a.path.is_empty() => format!("/{}", a.path),
        _ => a.path.clone(),
    };
    format!(":{backend},{}:{path}", opts.join(","))
}

fn rclone_backend(a: &Addr) -> &str {
    match a.scheme.as_str() {
        "dav" | "davs" => "webdav",
        s => s,
    }
}

/// the password for rclone, obscured as it wants it, in its own environment (RCLONE_SFTP_PASS…):
/// only your own user can read a program's environment
fn rclone_env(a: &Addr, obscured: &str) -> (String, String) {
    (format!("RCLONE_{}_PASS", rclone_backend(a).to_ascii_uppercase()), obscured.to_string())
}

/// your known_hosts with this SSH server in it: one not seen before written there first (its key as
/// it answers now, as ssh's accept-new does), one whose key changed refused by rclone. None: no
/// ssh-keyscan here to ask it
fn known_hosts_for(a: &Addr) -> Option<PathBuf> {
    let file = util::home().join(".ssh/known_hosts");
    let name = match a.port { Some(p) if p != 22 => format!("[{}]:{p}", a.host), _ => a.host.clone() };
    let known = std::fs::read_to_string(&file).is_ok_and(|t| {
        Command::new("ssh-keygen").args(["-F", &name, "-f"]).arg(&file).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) || t.lines().any(|l| l.split_whitespace().next().is_some_and(|h| h.split(',').any(|x| x == name)))
    });
    if known {
        return Some(file);
    }
    if !util::has("ssh-keyscan") {
        return None;
    }
    let mut c = Command::new("ssh-keyscan");
    c.args(["-T", "10"]);
    if let Some(p) = a.port {
        c.args(["-p", &p.to_string()]);
    }
    // (the host can't start with "-": Addr::parse refuses it)
    let o = c.arg(&a.host).stderr(Stdio::null()).output().ok().filter(|o| o.status.success() && !o.stdout.is_empty())?;
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let _ = std::fs::DirBuilder::new().mode(0o700).create(util::home().join(".ssh"));
    let mut f = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&file).ok()?;
    f.write_all(&o.stdout).ok()?;
    Some(file)
}

/// mounted (asking the tool with the name and password given); where it is now
pub fn connect(a: &Addr, password: &str) -> Result<PathBuf, String> {
    if let Some(p) = mounted(a) {
        return Ok(p);
    }
    let tools = tools(&a.scheme);
    let Some(tool) = tools.first() else { return Err(missing_says(a)) };
    match tool {
        Tool::Gio => {
            gio_mount(a, password)?;
            gio_path(a).ok_or_else(|| tr("It connected, but GVfs didn't say where it is").into())
        }
        Tool::Sshfs => {
            let at = a.mount_point();
            std::fs::create_dir_all(&at).map_err(|e| trf("Couldn't make {}: {}", &[&(at.display()), &e]))?;
            let target = format!("{}{}:{}", a.user.as_ref().map(|u| format!("{u}@")).unwrap_or_default(), a.host, if a.path.is_empty() { String::new() } else { format!("/{}", a.path) });
            let mut c = Command::new("sshfs");
            c.arg(&target).arg(&at).args(["-o", "reconnect,ServerAliveInterval=15,ServerAliveCountMax=3,ConnectTimeout=12,StrictHostKeyChecking=accept-new"]);
            if let Some(p) = a.port {
                c.args(["-p", &p.to_string()]);
            }
            // (no password: keys only, never a question on a terminal no one sees)
            c.args(["-o", if password.is_empty() { "BatchMode=yes" } else { "password_stdin" }]);
            let o = run_with_input(&mut c, &format!("{password}\n"))?;
            if !o.status.success() || !fuse_mounted(&at) {
                let _ = std::fs::remove_dir(&at);
                return Err(said(&o));
            }
            Ok(at)
        }
        Tool::Rclone => {
            let at = a.mount_point();
            std::fs::create_dir_all(&at).map_err(|e| trf("Couldn't make {}: {}", &[&(at.display()), &e]))?;
            let obscured = if password.is_empty() {
                None
            } else {
                let o = run_with_input(Command::new("rclone").args(["obscure", "-"]), &format!("{password}\n"))?;
                if !o.status.success() {
                    return Err(said(&o));
                }
                Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
            };
            let known = if a.scheme == "sftp" { known_hosts_for(a) } else { None };
            let mut c = Command::new("rclone");
            if let Some(ob) = &obscured {
                let (k, v) = rclone_env(a, ob);
                c.env(k, v);
            }
            let o = c
                .args(["mount", &rclone_remote(a, known.as_deref())])
                .arg(&at)
                // (sent as each file is closed, not 5 s later: a move had deleted the originals by then,
                // and Disconnect right after it left the only copy in rclone's cache)
                .args(["--daemon", "--daemon-wait", "30s", "--vfs-cache-mode", "writes", "--vfs-write-back", "0s", "--contimeout", "12s", "--volname", &a.name()])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| trf("Couldn't start rclone: {}", &[&e]))?;
            if !o.status.success() || !fuse_mounted(&at) {
                let _ = std::fs::remove_dir(&at);
                return Err(said(&o));
            }
            Ok(at)
        }
    }
}

pub fn disconnect(a: &Addr) -> Result<(), String> {
    let at = a.mount_point();
    if fuse_mounted(&at) {
        let prog = ["fusermount3", "fusermount", "umount"].into_iter().find(|p| util::has(p)).ok_or(tr("Nothing here can let it go (fusermount)"))?;
        let mut c = Command::new(prog);
        if prog != "umount" {
            c.arg("-u");
        }
        let o = c.arg(&at).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            let e = String::from_utf8_lossy(&o.stderr).to_lowercase();
            return Err(if e.contains("busy") { tr("Something is still using it: close what is open there").into() } else { said(&o) });
        }
        let _ = std::fs::remove_dir(&at);
        return Ok(());
    }
    if gvfs_has(&a.scheme) {
        let o = util::gio().args(["mount", "-u"]).arg(a.url()).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(said(&o));
        }
    }
    Ok(())
}

fn kept_file() -> PathBuf {
    util::config_dir().join("strata/servers")
}

pub fn kept() -> Vec<String> {
    std::fs::read_to_string(kept_file()).unwrap_or_default().lines().map(str::trim).filter(|l| l.contains("://")).map(String::from).collect()
}

pub fn keep(url: &str, on: bool) -> Result<(), String> {
    // (a list that can't be read is left as it is, not written over with this one (#318))
    util::edit_file(&kept_file(), |text| {
        let mut v: Vec<String> = text.lines().map(str::trim).filter(|l| l.contains("://")).map(String::from).collect();
        v.retain(|u| u != url);
        if on {
            v.push(url.to_string());
        }
        Ok(Some(v.iter().map(|u| format!("{u}\n")).collect()))
    })
}

/// the servers kept and the ones connected now (looked at on a thread)
pub fn servers(also: &[String]) -> Vec<Server> {
    let mut urls = kept();
    let kept_n = urls.len();
    for u in also {
        if !urls.contains(u) {
            urls.push(u.clone());
        }
    }
    urls.iter()
        .enumerate()
        .filter_map(|(i, u)| {
            let a = Addr::parse(u).ok()?;
            let mount = mounted(&a);
            // (one connected but not kept shows only while it is connected)
            (i < kept_n || mount.is_some()).then(|| Server { url: a.url(), name: a.name(), mount, kept: i < kept_n })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read() {
        let a = Addr::parse("sftp://me@box.lan:2222/srv/files/").unwrap();
        assert_eq!((a.scheme.as_str(), a.user.as_deref(), a.host.as_str(), a.port, a.path.as_str()), ("sftp", Some("me"), "box.lan", Some(2222), "srv/files"));
        assert_eq!(a.url(), "sftp://me@box.lan:2222/srv/files");
        assert_eq!(a.name(), "me@box.lan");
        let s = Addr::parse("smb://nas/Photos%20Shared/2026").unwrap();
        assert_eq!((s.path.as_str(), s.name().as_str()), ("Photos Shared/2026", "Photos Shared on nas"));
        assert!(Addr::parse("smb://nas").is_err(), "a share is needed");
        assert!(Addr::parse("gopher://x").is_err());
        assert!(Addr::parse("sftp://").is_err());
        assert!(Addr::parse("sftp://h/../etc").is_err());
        assert!(Addr::parse("sftp://bad host/").is_err());
        assert_eq!(Addr::parse("ssh://h").unwrap().scheme, "sftp");
        assert!(Addr::parse("sftp://h:99999").is_err());
        // (port 0 and a port that is not a number (#734); an IPv6 address in brackets still read)
        assert!(Addr::parse("sftp://h:0").is_err());
        assert!(Addr::parse("sftp://office.local:abc/").is_err());
        assert_eq!(Addr::parse("sftp://[::1]/").unwrap().host, "[::1]");
        assert_eq!(Addr::parse("sftp://[::1]:2222/").unwrap().port, Some(2222));
        assert!(Addr::parse("sftp://-oProxyCommand=touch%20x/").is_err());
        assert!(Addr::parse("sftp://-oProxyCommand=x@h/").is_err());
    }

    #[test]
    fn rclone_gets_the_server_whole() {
        let a = Addr::parse("sftp://me@box:2222/srv").unwrap();
        assert_eq!(rclone_remote(&a, Some(Path::new("/h/.ssh/known_hosts"))), ":sftp,host=\"box\",port=2222,user=\"me\",known_hosts_file=\"/h/.ssh/known_hosts\":/srv");
        assert_eq!(rclone_remote(&a, None), ":sftp,host=\"box\",port=2222,user=\"me\":/srv");
        assert_eq!(rclone_env(&a, "XyZ"), ("RCLONE_SFTP_PASS".to_string(), "XyZ".to_string()));
        let d = Addr::parse("davs://cloud.example/remote.php/dav").unwrap();
        assert_eq!(rclone_remote(&d, None), ":webdav,url=\"https://cloud.example/remote.php/dav\":");
        let s = Addr::parse("smb://nas/share/sub").unwrap();
        assert_eq!(rclone_remote(&s, None), ":smb,host=\"nas\":share/sub");
        assert!(a.mount_point().file_name().unwrap().to_string_lossy().starts_with("sftp-me@box-"));
        // (another folder or port on the same server: a place of its own (#718))
        let photos = Addr::parse("sftp://me@box/photos").unwrap();
        let music = Addr::parse("sftp://me@box/music").unwrap();
        let other_port = Addr::parse("sftp://me@box:2200/photos").unwrap();
        assert_ne!(photos.mount_point(), music.mount_point());
        assert_ne!(photos.mount_point(), other_port.mount_point());
        assert_eq!(photos.mount_point(), Addr::parse("sftp://me@box/photos").unwrap().mount_point());
    }

    #[test]
    fn gio_questions_are_answered() {
        let a = Addr::parse("smb://me@nas/share").unwrap();
        let mut n = 0;
        let ask = |p: &str, n: &mut u32| gio_answer(p, p, &a, "pw", n);
        assert!(ask("Authentication Required\nEnter user and password for share", &mut n).is_none());
        assert_eq!(ask("User [me]: ", &mut n).unwrap().unwrap(), "\n");
        assert_eq!(ask("Domain [WORKGROUP]: ", &mut n).unwrap().unwrap(), "\n");
        assert_eq!(ask("Password: ", &mut n).unwrap().unwrap(), "pw\n");
        assert!(ask("Password: ", &mut n).unwrap().is_err(), "asked again: the password was wrong");
        assert!(ask("Choice: ", &mut n).unwrap().is_err(), "a choice on an SMB server isn't taken blindly");
        let mut m = 0;
        assert!(gio_answer("Password: ", "", &a, "", &mut m).unwrap().is_err(), "no password to give");
        // (an SSH server not seen before is let in; a doubted TLS certificate isn't)
        let s = Addr::parse("sftp://me@box").unwrap();
        let new_host = "Can't verify the identity of \u{201c}box\u{201d}.\n[1] Log In Anyway\n[2] Cancel\nChoice: ";
        assert_eq!(gio_answer("Choice: ", new_host, &s, "pw", &mut 0).unwrap().unwrap(), "1\n");
        let d = Addr::parse("davs://cloud.example/files").unwrap();
        let cert = "The site\u{2019}s identity can\u{2019}t be verified:\nThe certificate does not match the identity of the site.\n[1] Log In Anyway\n[2] Cancel\nChoice: ";
        let e = gio_answer("Choice: ", cert, &d, "pw", &mut 0).unwrap().unwrap_err();
        assert!(e.contains("certificate does not match"), "{e}");
        let tricked = "The certificate does not match the identity of the site.\n[1] Log In Anyway\nChoice: ";
        assert!(gio_answer("Choice: ", tricked, &s, "pw", &mut 0).unwrap().is_err(), "a certificate question on sftp isn't taken either");
    }

    /// the real gio, against a port nothing listens on (nothing is mounted): run by hand
    #[test]
    #[ignore]
    fn gio_refused() {
        if !gvfs_has("sftp") {
            return;
        }
        let a = Addr::parse("sftp://nobody@127.0.0.1:1/").unwrap();
        let t = std::time::Instant::now();
        assert_eq!(gio_mount(&a, "pw").unwrap_err(), "The server can't be reached");
        assert!(t.elapsed().as_secs() < 20);
    }
}
