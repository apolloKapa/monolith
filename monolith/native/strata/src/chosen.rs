//! Strata as the window other apps open and save files in, turned on and off (Settings → Files,
//! `strata --chooser on|off`): the portal told that it exists (chooser.rs serves it), the
//! desktop's portal settings pointing at it with the GTK one after it, and the Firefox family
//! asking the portal. Only files of your own are written, and off puts back what was there.

use std::path::{Path, PathBuf};

use crate::util;

const KEY: &str = "org.freedesktop.impl.portal.FileChooser";
/// in front of the line that was there before
const WAS: &str = "# before Strata: ";
const PREF: &str = "widget.use-xdg-desktop-portal.file-picker";
const PREF_WAS: &str = "// before Strata: ";

/// where the Firefox family keeps its profiles, under the home folder
const BROWSERS: [&str; 10] = [
    ".mozilla/firefox", ".config/mozilla/firefox", ".librewolf", ".config/librewolf/librewolf", ".zen", ".config/zen", ".waterfox", ".floorp",
    ".var/app/org.mozilla.firefox/.mozilla/firefox", ".var/app/io.gitlab.librewolf-community/.librewolf",
];

/// the portal's settings with Strata first for files (and the GTK one if it can't be started)
fn conf_on(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut inside = false;
    let mut done = false;
    for l in text.lines() {
        let s = l.trim();
        if s.starts_with('[') {
            inside = s == "[preferred]";
            out.push(l.into());
            if inside && !done && !text.lines().any(|l| is_key(l)) {
                out.push(format!("{KEY}=strata;gtk;"));
                done = true;
            }
            continue;
        }
        if inside && is_key(l) {
            if !done {
                if !names_strata(l) {
                    out.push(format!("{WAS}{s}"));
                    out.push(format!("{KEY}=strata;gtk;"));
                } else {
                    out.push(l.into());
                }
                done = true;
            }
            continue;
        }
        out.push(l.into());
    }
    if !done {
        out.extend(["[preferred]".into(), format!("{KEY}=strata;gtk;")]);
    }
    out.join("\n") + "\n"
}

fn conf_off(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(was) = l.strip_prefix(WAS) {
            out.push(was.into());
        } else if !(is_key(l) && names_strata(l)) {
            out.push(l.into());
        }
    }
    out.join("\n") + "\n"
}

fn is_key(l: &str) -> bool {
    l.split_once('=').is_some_and(|(k, _)| k.trim() == KEY)
}
fn names_strata(l: &str) -> bool {
    l.split_once('=').is_some_and(|(_, v)| v.split(';').any(|x| x.trim() == "strata"))
}
fn starts_with_strata(text: &str) -> bool {
    text.lines().find(|l| is_key(l)).is_some_and(|l| l.split_once('=').is_some_and(|(_, v)| v.split(';').next().is_some_and(|x| x.trim() == "strata")))
}

fn is_pref(l: &str) -> bool {
    let l = l.trim_start();
    l.starts_with("user_pref(") && l.contains(PREF)
}

/// a profile's user.js asking the portal (or as it was; the browser keeps the last value it read,
/// so with nothing there before, off says its own default)
fn pref_on(text: &str) -> String {
    let mut out: Vec<String> = text.lines().filter(|l| !l.starts_with(PREF_WAS)).map(|l| if is_pref(l) { format!("{PREF_WAS}{}", l.trim()) } else { l.to_string() }).collect();
    // (already on: as it is)
    let on = format!("user_pref(\"{PREF}\", 1);");
    if text.lines().any(|l| l.trim() == on) {
        return text.to_string();
    }
    out.push(on);
    out.join("\n") + "\n"
}
fn pref_off(text: &str) -> String {
    let was: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix(PREF_WAS)).collect();
    if was.is_empty() && !text.lines().any(is_pref) {
        return text.to_string();
    }
    let mut out: Vec<String> = text.lines().filter(|l| !is_pref(l)).map(|l| l.strip_prefix(PREF_WAS).unwrap_or(l).to_string()).collect();
    if was.is_empty() {
        out.push(format!("user_pref(\"{PREF}\", 2);"));
    }
    out.join("\n") + "\n"
}

fn conf_dir() -> PathBuf {
    util::config_dir().join("xdg-desktop-portal")
}

/// the desktop's own names, as the portal looks for them
fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(|d| d.trim().to_ascii_lowercase()).filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))).collect()
}

/// the settings the portal reads on this desktop: the first there is, yours before the system's
fn in_use() -> Option<PathBuf> {
    let mut names: Vec<String> = desktops().iter().map(|d| format!("{d}-portals.conf")).collect();
    names.push("portals.conf".into());
    let sys = std::env::var("XDG_CONFIG_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    let mut dirs = vec![util::config_dir()];
    dirs.extend(sys.split(':').map(PathBuf::from));
    dirs.push("/etc".into());
    dirs.extend(util::data_dirs());
    dirs.iter().find_map(|d| names.iter().map(|n| d.join("xdg-desktop-portal").join(n)).find(|p| p.is_file()))
}

/// your own portal settings files that can be written
fn own_confs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(conf_dir()).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("portals.conf")) && mine(p)).collect();
    v.sort();
    v
}
fn mine(p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.uid() == unsafe { libc::getuid() })
}

fn profiles() -> Vec<PathBuf> {
    BROWSERS.iter().flat_map(|b| std::fs::read_dir(util::home().join(b)).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.join("prefs.js").is_file()).collect()
}

pub fn is_on() -> bool {
    util::data_dirs().iter().any(|d| d.join("xdg-desktop-portal/portals/strata.portal").is_file()) && in_use().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| starts_with_strata(&t))
}

fn change(p: &Path, how: impl Fn(&str) -> String) -> Result<(), String> {
    // (a link to a file kept elsewhere stays a link)
    let p = &std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    util::edit_file(p, |was| {
        let new = how(&was);
        Ok((new != was).then_some(new))
    })
}

pub fn set(on: bool) -> Result<(), String> {
    if !on {
        // (every file tried, the first trouble told)
        let a: Vec<_> = own_confs().iter().map(|p| change(p, conf_off)).collect();
        let b: Vec<_> = profiles().iter().map(|p| p.join("user.js")).filter(|p| p.is_file()).map(|p| change(&p, pref_off)).collect();
        return a.into_iter().chain(b).collect();
    }
    // (the Strata that is installed, by a path that stays: not a package's versioned folder)
    let bin = util::which("strata").or_else(|| std::env::current_exe().ok()).ok_or("Strata can't find itself")?;
    let bin = bin.to_str().filter(|b| !b.contains(['\n', '"', '\\', ' '])).ok_or("Strata's own path has a space or a quote in it")?.to_string();
    let data = util::data_dir();
    let put = |p: PathBuf, text: String| -> Result<(), String> {
        let d = p.parent().unwrap_or(Path::new("/"));
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        change(&p, |_| text.clone())
    };
    put(data.join("dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service"), format!("[D-BUS Service]\nName={}\nExec={bin} --portal\n", crate::chooser::NAME))?;
    put(data.join("xdg-desktop-portal/portals/strata.portal"), include_str!("../data/strata.portal").to_string())?;
    // this desktop's settings, when they are the system's: a copy of your own to change
    let used = in_use();
    if !used.as_ref().is_some_and(|p| p.starts_with(conf_dir()) && mine(p)) {
        let name = desktops().first().map_or("portals.conf".into(), |d| format!("{d}-portals.conf"));
        let text = used.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| "[preferred]\ndefault=gtk;*\n".into());
        put(conf_dir().join(name), text)?;
    }
    for p in own_confs() {
        change(&p, conf_on)?;
    }
    for p in profiles() {
        change(&p.join("user.js"), pref_on)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portals_settings_there_and_back() {
        let mine = "# mine\n[preferred]\ndefault=gnome;gtk;\norg.freedesktop.impl.portal.FileChooser=gtk;\norg.freedesktop.impl.portal.Secret=gnome-keyring;\n";
        let on = conf_on(mine);
        assert!(on.contains("\norg.freedesktop.impl.portal.FileChooser=strata;gtk;\n") && on.contains("Secret=gnome-keyring") && starts_with_strata(&on), "{on}");
        assert_eq!(conf_on(&on), on, "twice is once");
        assert_eq!(conf_off(&on), mine);
        let none = "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.Inhibit=none\n";
        assert!(starts_with_strata(&conf_on(none)));
        assert_eq!(conf_off(&conf_on(none)), none);
        assert!(starts_with_strata(&conf_on("")));
    }

    #[test]
    fn a_browsers_setting_there_and_back() {
        let mine = "// the save dialog\nuser_pref(\"widget.use-xdg-desktop-portal.file-picker\", 0);\nuser_pref(\"a.b\", true);\n";
        let on = pref_on(mine);
        assert!(on.ends_with("file-picker\", 1);\n") && on.contains("a.b") && pref_on(&on) == on, "{on}");
        assert_eq!(pref_off(&on), mine);
        // (none there: off says the browser's own default, which it would not go back to by itself)
        assert!(pref_off(&pref_on("")).contains("file-picker\", 2);") && pref_off("").is_empty());
    }
}
