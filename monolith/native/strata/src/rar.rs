//! Where the `rar` program comes from (#82). Only RARLAB's own makes .rar archives, and it isn't free
//! software: no distro installs it by itself, and each has it somewhere else, or not at all. Said
//! here for the system Strata runs on; nothing is installed without you (the command is shown in a
//! terminal, where you run it). The package names were looked up on 22 Dec 2026.

use crate::i18n::{tr, trf};
use crate::util;

/// it's here now (looked for each time it's asked: one installed since Strata started counts)
pub fn here() -> bool {
    util::has("rar")
}

/// how to get it on this system: in words, and the command that does it, where one does
#[derive(Debug, PartialEq)]
pub struct Get {
    pub say: String,
    pub command: Option<String>,
}

pub fn get() -> &'static Get {
    static G: std::sync::OnceLock<Get> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        let text = ["/etc/os-release", "/usr/lib/os-release", "/var/run/os-release"].iter().find_map(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let root = ["sudo", "doas"].into_iter().find(|p| util::has(p));
        let aur = ["paru", "yay"].into_iter().find(|p| util::has(p));
        get_for(&text, std::env::consts::OS, std::env::consts::ARCH, root, aur)
    })
}

/// one word of an os-release file (its quotes taken off)
fn word(text: &str, key: &str) -> String {
    text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim().trim_matches(['"', '\'']).to_string()).unwrap_or_default()
}

fn get_for(os_release: &str, os: &str, arch: &str, root: Option<&str>, aur: Option<&str>) -> Get {
    let (id, like) = (word(os_release, "ID").to_lowercase(), word(os_release, "ID_LIKE").to_lowercase());
    let is = |n: &str| id == n || like.split_whitespace().any(|w| w == n);
    let named = Some(word(os_release, "NAME")).filter(|n| !n.is_empty()).unwrap_or_else(|| if id.is_empty() { os.to_string() } else { id.clone() });
    let with = |say: String, command: String| Get { say, command: Some(command) };
    let only = |say: String| Get { say, command: None };
    // (as the administrator: with sudo or doas, else su, which asks for root's password)
    let admin = |c: &str| match root { Some(r) => format!("{r} {c}"), None => format!("su -c \"{c}\"") };
    let small = ["x86", "i386", "i586", "i686"].contains(&arch);
    if os == "freebsd" && arch == "x86_64" {
        return with(tr("FreeBSD has it as the package rar.").into(), admin("pkg install rar")); // (not words)
    }
    if os != "linux" {
        return only(trf("RARLAB doesn't make it for {}.", &[&named]));
    }
    // (its programs are for PCs' processors: Debian and Gentoo still carry the 32-bit one)
    if arch != "x86_64" && !(small && (is("debian") || is("ubuntu") || is("gentoo"))) {
        return only(trf("RARLAB doesn't make it for this computer's processor ({}).", &[&arch]));
    }
    if is("ubuntu") {
        return with(trf("{} has it as the package rar, in the multiverse part.", &[&named]), admin("apt install rar")); // (not words)
    }
    if is("debian") {
        return with(trf("{} has it as the package rar, in the non-free part: add non-free to your package sources if apt can't find it.", &[&named]), admin("apt install rar")); // (not words)
    }
    if is("gentoo") {
        return with(tr("Gentoo has it as app-arch/rar. If Portage says its licence isn't accepted, add “app-arch/rar RAR” to /etc/portage/package.license first.").into(), admin("emerge --ask app-arch/rar")); // (not words)
    }
    if is("arch") || is("archlinux") {
        let say = tr("It's in the AUR as rar. It takes the place of unrar, and opens .rar files too.");
        return match aur {
            // (they ask for the password themselves, and refuse to be run as root)
            Some(a) => with(say.into(), format!("{a} -S rar")), // (not words)
            None => only(format!("{say} {}", tr("Install it from there with an AUR helper, such as yay or paru."))),
        };
    }
    if is("suse") || is("opensuse") || id.starts_with("opensuse") {
        return with(tr("It's in the Packman repository as rar: add Packman first if you haven't.").into(), admin("zypper install rar")); // (not words)
    }
    if id == "nixos" {
        return only(tr("NixOS has it as pkgs.rar: add it to your packages, with nixpkgs.config.allowUnfree = true.").into());
    }
    // (musl: RARLAB's program needs glibc)
    if ["alpine", "chimera", "postmarketos"].iter().any(|n| is(n)) || cfg!(target_env = "musl") {
        return only(trf("It can't run on {}: RARLAB makes it only for systems with glibc.", &[&named]));
    }
    // (Fedora, RPM Fusion and Void have none)
    only(trf("{} has no package of it: download “RAR for Linux” from rarlab.com, unpack it, and put the program called rar in /usr/local/bin.", &[&named]))
}

/// said where RAR can't be picked: what it takes, and where that comes from here
pub fn missing() -> String {
    format!("{} {}", tr("RAR archives are made with RARLAB's own program, rar, which isn't installed."), get().say)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(text: &str) -> Get {
        get_for(text, "linux", "x86_64", Some("sudo"), None)
    }

    #[test]
    fn each_system_is_told_its_own_way() {
        let cmd = |t: &str| on(t).command.unwrap_or_default();
        assert_eq!(cmd("NAME=Gentoo\nID=gentoo\n"), "sudo emerge --ask app-arch/rar");
        assert_eq!(cmd("NAME=\"Debian GNU/Linux\"\nID=debian\n"), "sudo apt install rar");
        assert!(on("NAME=\"Debian GNU/Linux\"\nID=debian\n").say.contains("non-free"));
        // (Mint, Pop!_OS: Ubuntu's parts, whatever else they are like)
        let mint = on("NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n");
        assert!(mint.say.contains("multiverse") && mint.say.contains("Linux Mint"));
        assert_eq!(cmd("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"), "sudo zypper install rar");
        // (no package, or it can't run: nothing to press)
        for t in ["NAME=\"Fedora Linux\"\nID=fedora\n", "NAME=Alpine\nID=alpine\n", "NAME=NixOS\nID=nixos\n", ""] {
            assert_eq!(on(t).command, None, "{t}");
        }
        assert!(on("NAME=\"Fedora Linux\"\nID=fedora\n").say.contains("rarlab.com"));
        assert!(on("NAME=Alpine\nID=alpine\n").say.contains("glibc"));
        // (Arch: the AUR helper that's here, never through sudo)
        let arch = "NAME=CachyOS\nID=cachyos\nID_LIKE=arch\n";
        assert_eq!(on(arch).command, None);
        assert_eq!(get_for(arch, "linux", "x86_64", Some("sudo"), Some("yay")).command.as_deref(), Some("yay -S rar"));
        // (no sudo: doas, else su)
        assert_eq!(get_for("ID=debian", "linux", "x86_64", None, None).command.as_deref(), Some("su -c \"apt install rar\""));
        assert_eq!(get_for("", "freebsd", "x86_64", Some("doas"), None).command.as_deref(), Some("doas pkg install rar"));
        assert_eq!(get_for("", "openbsd", "x86_64", Some("doas"), None).command, None);
        assert!(get_for("ID=arch", "linux", "aarch64", None, Some("yay")).say.contains("aarch64"));
    }
}
