//! Servers nearby: what the local network says it offers (Avahi/mDNS: Windows shares, SFTP,
//! WebDAV, FTP), each with the address to connect to.

use std::process::{Command, Stdio};
use crate::i18n::tr;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub address: String,
    pub port: u16,
    pub scheme: &'static str,
}

impl Found {
    pub fn url(&self) -> String {
        let host = if self.host.is_empty() { &self.address } else { &self.host };
        let port = self.odd_port().map(|p| format!(":{p}")).unwrap_or_default();
        format!("{}://{host}{port}/", self.scheme)
    }

    /// its port, when it isn't the usual one for its kind
    pub fn odd_port(&self) -> Option<u16> {
        let default = match self.scheme {
            "smb" => 445,
            "sftp" => 22,
            "ftp" => 21,
            "davs" => 443,
            _ => 80,
        };
        (self.port != default && self.port != 0).then_some(self.port)
    }
    pub fn kind(&self) -> &'static str {
        match self.scheme {
            "smb" => tr("Windows sharing"),
            "sftp" => "SFTP (SSH)",
            "ftp" => "FTP",
            _ => "WebDAV",
        }
    }
}

pub fn missing() -> Option<String> {
    (!crate::util::has("avahi-browse")).then(|| tr("Finding servers needs Avahi (avahi-browse, in the avahi package) and its daemon running.").into())
}

fn scheme_of(t: &str) -> Option<&'static str> {
    Some(match t {
        "_smb._tcp" => "smb",
        "_sftp-ssh._tcp" | "_ssh._tcp" => "sftp",
        "_ftp._tcp" => "ftp",
        "_webdav._tcp" => "dav",
        "_webdavs._tcp" => "davs",
        _ => return None,
    })
}

/// a look round the network (a few seconds)
pub fn look() -> Result<Vec<Found>, String> {
    if let Some(m) = missing() {
        return Err(m);
    }
    let mut c = Command::new("avahi-browse");
    c.args(["-a", "-r", "-p", "-t"]).stderr(Stdio::piped());
    let o = crate::util::output_within(&mut c, std::time::Duration::from_secs(20)).ok_or(tr("The network didn't answer (avahi-browse)"))?;
    if !o.status.success() && o.stdout.is_empty() {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(if e.contains("Daemon not running") { tr("The Avahi daemon isn't running (avahi-daemon)").into() } else { e });
    }
    Ok(parse(&String::from_utf8_lossy(&o.stdout)))
}

fn parse(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for l in text.lines() {
        // =;iface;proto;name;type;domain;host;address;port;txt
        let f: Vec<&str> = l.split(';').collect();
        if f.len() < 9 || f[0] != "=" {
            continue;
        }
        let Some(scheme) = scheme_of(f[4]) else { continue };
        let name = unescape(f[3]);
        let found = Found { name, host: f[6].to_string(), address: f[7].to_string(), port: f[8].parse().unwrap_or(0), scheme };
        // (one per server, kind and port: IPv4 and IPv6, and SSH as two names; a second one on
        // another port is another (#732))
        if !out.iter().any(|x| x.host == found.host && x.scheme == found.scheme && x.port == found.port) {
            out.push(found);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.scheme.cmp(b.scheme)));
    out
}

/// avahi's \032 (decimal) escapes
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(u8::is_ascii_digit) {
            out.push(s[i + 1..i + 4].parse::<u16>().unwrap_or(32).min(255) as u8);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_read() {
        let t = "+;eth0;IPv4;nas;_smb._tcp;local\n=;eth0;IPv4;My\\032NAS;_smb._tcp;local;nas.local;192.168.1.5;445;\n=;eth0;IPv6;My\\032NAS;_smb._tcp;local;nas.local;fe80::1;445;\n=;eth0;IPv4;box;_sftp-ssh._tcp;local;box.local;192.168.1.9;2222;\n=;eth0;IPv4;printer;_ipp._tcp;local;p.local;192.168.1.7;631;\n";
        let v = parse(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "box");
        assert_eq!(v[0].url(), "sftp://box.local:2222/");
        assert_eq!(v[1].name, "My NAS");
        assert_eq!(v[1].url(), "smb://nas.local/");
    }
}
