//! Snapshots of the system on Settings → General → Updates & about: one before each update, one now,
//! the way back to one. The work is scripts/snapshot.sh's (Btrfs, ZFS, Snapper), in a terminal that
//! asks for the password; this reads what it wrote down.

use std::sync::OnceLock;

use crate::i18n::{tr, trf};
use crate::prefs::{intern, intern_row, Btn, Ctl, Lit, Row, Show};

fn script() -> Option<std::path::PathBuf> { crate::makepal::shell_dir().map(|d| d.join("scripts/snapshot.sh")) }

/// what this system can do (the script says; it doesn't change while the shell runs)
pub fn kind() -> &'static str {
    static K: OnceLock<String> = OnceLock::new();
    K.get_or_init(|| script().and_then(|s| std::process::Command::new("sh").arg(s).arg("kind").stdin(std::process::Stdio::null()).output().ok()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default())
}
fn can() -> bool { !matches!(kind(), "" | "none" | "nixos") }

/// a snapshot's name as the script makes them, or Snapper's number: nothing a shell would read otherwise
fn good(n: &str) -> bool { !n.is_empty() && n.len() < 40 && n.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') && !n.starts_with('-') }

/// name, when, why: the newest first
fn read(text: &str) -> Vec<(String, String, String)> {
    let mut l: Vec<_> = text.lines().filter_map(|l| { let mut w = l.splitn(3, '\t'); Some((w.next()?.to_string(), w.next()?.to_string(), w.next().unwrap_or("").to_string())) }).filter(|x| good(&x.0)).collect();
    l.sort_by(|a, b| (&b.1, &b.0).cmp(&(&a.1, &a.0)));
    l
}
fn list() -> Vec<(String, String, String)> { read(&std::fs::read_to_string(format!("{}/snapshots", crate::makepal::state_dir())).unwrap_or_default()) }

pub fn rows() -> Vec<&'static Row> {
    let row = |key: &str, title: &str, desc: &str, icon: &'static str, def: Lit, ctl: Ctl| intern_row(Row { page: "About", key: intern(key), def, icon, title: intern(title), desc: intern(desc), ctl, show: Show::Always });
    if kind() == "nixos" { return vec![row("snap.no", "Snapshots", "NixOS keeps every version of the system by itself: an older one is in the boot menu", "restore", Lit::Null, Ctl::Info)]; }
    if !can() { return vec![row("snap.no", "Snapshots", "This system's disk can't take them: Btrfs and ZFS can", "restore", Lit::Null, Ctl::Info)]; }
    let mut out = vec![
        row("updates.snapshot", "Snapshot before an update", "The system kept as it is before Monolith updates, to go back to if something goes wrong. It asks for your password; the last three stay", "restore", Lit::B(false), Ctl::Toggle),
        row("snap.take", "Take a snapshot now", "Before you update the rest of the system, say. In a terminal: monolith snapshot take", "add_circle", Lit::Null, Ctl::Button { label: "Take one…", act: "snap.take" }),
    ];
    for (n, when, why) in list().into_iter().take(8) {
        let b = |label: &'static str, act: String, danger: bool| Btn { label, icon: "", act: intern(&act), primary: false, danger };
        out.push(row(&format!("snap:{n}"), &trf("System of {}", &[&when]), tr(&why), "history", Lit::Null, Ctl::Buttons(crate::prefs::intern_btns(vec![b("Go back…", format!("snap.back:{n}"), false), b("Delete…", format!("snap.delete:{n}"), true)]))));
    }
    out
}

/// the command a press runs in a terminal (it says what it does, and asks)
pub fn command(act: &str) -> Option<String> {
    let s = script()?;
    let s = s.to_str().filter(|s| !s.contains('\''))?;
    let (what, n) = act.split_once(':').unwrap_or((act, ""));
    Some(match what { "snap.take" => format!("sh '{s}' take"), "snap.back" if good(n) => format!("sh '{s}' back {n}"), "snap.delete" if good(n) => format!("sh '{s}' delete {n}"), _ => return None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listed_and_named() {
        let l = read("monolith-20261226-153731\t2026-12-26 15:37\tn1\nmonolith-20261226-153733\t2026-12-26 15:37\tn2\n12\t2026-12-27 09:00\tby snapper\n$(x)\t2026\tbad\n--help\t2026\tbad\nhalf\n");
        assert_eq!(l.iter().map(|x| x.2.as_str()).collect::<Vec<_>>(), ["by snapper", "n2", "n1"]);
        assert!(command("snap.back:a b").is_none() && command("snap.back:").is_none() && command("snap.other").is_none());
    }
}
