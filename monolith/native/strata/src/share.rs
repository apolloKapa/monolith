//! Sharing a folder on the network (Windows sharing, through Samba's usershares, as Thunar's
//! shares plugin): `net usershare add/delete/info`. Needs Samba installed and usershares set up
//! (its usershare folder there and you in its group).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use crate::i18n::tr;

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub name: String,
    pub path: PathBuf,
    pub comment: String,
    pub writable: bool,
    pub guests: bool,
}

/// why sharing can't be done here (None: it can)
pub fn missing() -> Option<String> {
    if !crate::util::has("net") {
        return Some(tr("Sharing needs Samba (the samba package), which isn't installed.").into());
    }
    let dirs = ["/var/lib/samba/usershares", "/var/lib/samba/usershare", "/usr/local/samba/var/locks/usershares"];
    if !dirs.iter().any(|d| Path::new(d).is_dir()) {
        return Some(tr("Samba's shares for users aren't set up: its usershares folder is missing (see “usershare path” in smb.conf).").into());
    }
    None
}

/// `net usershare …`, given 15 seconds at most (it waited for as long as Samba took (#740))
fn net(args: &[&str]) -> Result<String, String> {
    if !crate::util::has("net") {
        return Err(tr("Couldn't run net: it isn't installed").into());
    }
    let o = crate::util::output_within(Command::new("net").arg("usershare").args(args).stderr(Stdio::piped()), std::time::Duration::from_secs(15)).ok_or(tr("Samba didn't answer in time"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
        Err(if err.is_empty() { tr("Samba said no").into() } else { err })
    }
}

/// the folders shared now; a list that couldn't be had is an error, not "none" (#739)
pub fn list() -> Result<Vec<Share>, String> {
    if missing().is_some() {
        return Ok(Vec::new());
    }
    net(&["info", "--long"]).map(|t| parse(&t))
}

fn parse(text: &str) -> Vec<Share> {
    let mut out: Vec<Share> = Vec::new();
    for l in text.lines().map(str::trim) {
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            out.push(Share { name: n.to_string(), path: PathBuf::new(), comment: String::new(), writable: false, guests: false });
        } else if let (Some(s), Some((k, v))) = (out.last_mut(), l.split_once('=')) {
            match k {
                "path" => s.path = PathBuf::from(v),
                "comment" => s.comment = v.to_string(),
                "usershare_acl" => s.writable = v.contains(":F") || v.contains(":f"),
                "guest_ok" => s.guests = v.eq_ignore_ascii_case("y"),
                _ => {}
            }
        }
    }
    out
}

/// a share's name Windows takes: letters, digits, - and _, at most 80
pub fn clean_name(n: &str) -> String {
    n.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).take(80).collect::<String>().trim().to_string()
}

/// shared; the name it has (as Samba takes it)
pub fn add(s: &Share) -> Result<String, String> {
    let name = clean_name(&s.name);
    if name.is_empty() {
        return Err(tr("The share needs a name").into());
    }
    let acl = if s.writable { "Everyone:F" } else { "Everyone:R" };
    let guest = if s.guests { "guest_ok=y" } else { "guest_ok=n" };
    net(&["add", &name, &s.path.to_string_lossy(), &s.comment, acl, guest]).map(|_| name)
}

pub fn remove(name: &str) -> Result<(), String> {
    net(&["delete", name]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_are_read() {
        let t = "[music]\npath=/home/me/Music\ncomment=Songs\nusershare_acl=Everyone:R,\nguest_ok=y\n\n[work]\npath=/srv/w\ncomment=\nusershare_acl=Everyone:F,\nguest_ok=n\n";
        let v = parse(t);
        assert_eq!(v.len(), 2);
        assert!(v[0].guests && !v[0].writable && v[0].path == Path::new("/home/me/Music"));
        assert!(v[1].writable && !v[1].guests);
        assert_eq!(clean_name("My/Music:"), "My_Music_");
    }
}
