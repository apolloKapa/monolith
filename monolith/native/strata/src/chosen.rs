//! Strata as the window other apps open and save files in, turned on and off (Settings → Files,
//! `strata --chooser on|off`): the portal told that it exists (chooser.rs serves it), the
//! desktop's portal settings pointing at it first, and the Firefox family asking the portal. Only
//! files of your own are written, each change marked where it is made: off takes back those and
//! nothing else. It is all done or none of it.

use std::path::{Path, PathBuf};

use crate::util;
use crate::i18n::{tr, trf};

const KEY: &str = "org.freedesktop.impl.portal.FileChooser";
/// in front of the line that was there before
const WAS: &str = "# before Strata: ";
/// over a line put where there was none
const ADDED: &str = "# added by Strata:"; // (not words)
/// the first line of a copy of the system's settings: how the rest was then (as a number)
const COPIED: &str = "# copied by Strata, and removed again by it unless you change it: "; // (not words)
const PREF: &str = "widget.use-xdg-desktop-portal.file-picker";
const PREF_WAS: &str = "// before Strata: ";
/// over a line put where there was none; what the browser had by itself after it
const PREF_ADDED: &str = "// added by Strata, before it: "; // (not words)

/// Qt apps (qt6ct's and qt5ct's settings): their file windows by way of the portal, and what was
/// there before, in a key of its own (qt6ct writes its file anew without the comments in it)
const QT: [&str; 2] = ["qt6ct", "qt5ct"];
const DIALOGS: &str = "standard_dialogs";
const PORTAL: &str = "xdgdesktopportal";
const DIALOGS_WAS: &str = "strata_dialogs_before";

/// where the Firefox family keeps its profiles, under the home folder
const BROWSERS: [&str; 10] = [
    ".mozilla/firefox", ".config/mozilla/firefox", ".librewolf", ".config/librewolf/librewolf", ".zen", ".config/zen", ".waterfox", ".floorp",
    ".var/app/org.mozilla.firefox/.mozilla/firefox", ".var/app/io.gitlab.librewolf-community/.librewolf",
];

/// the pickers a line names, in their order
fn named(l: &str) -> Vec<&str> {
    l.split_once('=').map(|(_, v)| v.split(';').map(str::trim).filter(|x| !x.is_empty()).collect()).unwrap_or_default()
}
fn is_key(l: &str) -> bool {
    l.split_once('=').is_some_and(|(k, _)| k.trim() == KEY)
}
fn strata_first(l: &str) -> bool {
    named(l).first() == Some(&"strata")
}
/// the line the portal goes by: the last of them
fn starts_with_strata(text: &str) -> bool {
    text.lines().rfind(|l| is_key(l)).is_some_and(strata_first)
}

fn joined(out: Vec<String>) -> String {
    out.join("\n") + "\n"
}

/// the portal's settings with Strata first for files, and whatever was asked before after it (the
/// GTK one, if nothing was: asked when Strata can't be started)
fn conf_on(text: &str) -> String {
    if starts_with_strata(text) {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    let (mut inside, mut done) = (false, false);
    let has = text.lines().any(is_key);
    for l in text.lines() {
        let s = l.trim();
        if s.starts_with('[') {
            inside = s == "[preferred]";
            out.push(l.into());
            if inside && !done && !has {
                out.extend([ADDED.into(), format!("{KEY}=strata;gtk;")]);
                done = true;
            }
        } else if inside && is_key(l) {
            out.push(format!("{WAS}{s}"));
            if !done {
                let mut after: Vec<&str> = named(l).into_iter().filter(|x| *x != "strata" && *x != "none").collect();
                if after.is_empty() {
                    after.push("gtk");
                }
                out.push(format!("{KEY}=strata;{};", after.join(";")));
                done = true;
            }
        } else {
            out.push(l.into());
        }
    }
    if !done {
        out.extend(["[preferred]".into(), ADDED.into(), format!("{KEY}=strata;gtk;")]);
    }
    joined(out)
}

/// as it was: only the marked lines taken back. One of your own that names Strata stays, and so
/// does what you wrote in the place of ours since
fn conf_off(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let (mut back, mut added) = (None, false);
    for l in text.lines() {
        if let Some(was) = l.strip_prefix(WAS) {
            back = Some(out.len());
            out.push(was.into());
        } else if l == ADDED {
            added = true;
        } else if is_key(l) {
            // (a Strata before this one added its line without a mark: always this very one)
            let ours = strata_first(l) && (back.is_some() || added || l.trim() == format!("{KEY}=strata;gtk;"));
            if !ours {
                if let Some(i) = back {
                    out.remove(i);
                }
                out.push(l.into());
            }
            (back, added) = (None, false);
        } else {
            out.push(l.into());
        }
    }
    // (nothing of ours in it: not a byte changed)
    if out.iter().map(String::as_str).eq(text.lines()) { text.to_string() } else { joined(out) }
}

fn sum(text: &str) -> String {
    format!("{:016x}", util::fnv(&joined(text.lines().map(String::from).collect())))
}

/// the value of the browser's setting in a line of its settings
fn pref(l: &str) -> Option<&str> {
    let l = l.trim_start();
    if !l.starts_with("user_pref(") {
        return None;
    }
    let after = l.split_once(PREF)?.1.trim_start_matches(['"', '\'']).trim_start();
    Some(after.strip_prefix(',')?.split(')').next()?.trim())
}
/// (the last one counts)
fn pref_in(text: &str) -> Option<&str> {
    text.lines().filter_map(pref).next_back()
}

/// a profile's user.js asking the portal; `has`: what the browser has by itself (its prefs.js)
fn pref_on(text: &str, has: Option<&str>) -> String {
    // (asking it already, by your own doing: nothing of ours to add, or to take back (#819))
    if pref_in(text).or(has) == Some("1") {
        return text.to_string();
    }
    let had = pref_in(text).is_some();
    let mut out: Vec<String> = text.lines().filter(|l| !l.starts_with(PREF_WAS) && !l.starts_with(PREF_ADDED)).map(|l| if pref(l).is_some() { format!("{PREF_WAS}{}", l.trim()) } else { l.to_string() }).collect();
    if !had {
        out.push(format!("{PREF_ADDED}{}", has.unwrap_or("nothing")));
    }
    out.push(format!("user_pref(\"{PREF}\", 1);"));
    joined(out)
}

/// as it was. The browser keeps the last value it read, so with nothing there before, off says
/// what it had by itself (its own default, if that was nothing)
fn pref_off(text: &str) -> String {
    let added = text.lines().filter_map(|l| l.strip_prefix(PREF_ADDED)).next_back();
    if added.is_none() && !text.lines().any(|l| l.starts_with(PREF_WAS)) {
        return text.to_string();
    }
    // (changed by you since: yours stays)
    let ours = matches!(pref_in(text), Some("1") | None);
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(was) = l.strip_prefix(PREF_WAS) {
            if ours {
                out.push(was.into());
            }
        } else if !l.starts_with(PREF_ADDED) && !(ours && pref(l).is_some()) {
            out.push(l.into());
        }
    }
    if let Some(had) = added.filter(|_| ours) {
        let had = if had.is_empty() || had == "nothing" { "2" } else { had };
        out.push(format!("user_pref(\"{PREF}\", {had});"));
    }
    joined(out)
}

/// the value of one of qt6ct's [Appearance] keys
fn look<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    text.lines().filter_map(|l| {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == "[Appearance]";
        }
        l.split_once('=').filter(|(k, _)| inside && k.trim() == key).map(|(_, v)| v.trim())
    }).last() // (from the top: which part a line is in is known only then)
}
/// that key with another value (None: without it); the rest of the file as it is
fn with_look(text: &str, key: &str, value: Option<&str>) -> String {
    let (mut out, mut inside, mut done): (Vec<String>, bool, bool) = (Vec::new(), false, value.is_none());
    let line = || format!("{key}={}", value.unwrap_or_default());
    for l in text.lines() {
        if l.trim().starts_with('[') {
            inside = l.trim() == "[Appearance]";
            out.push(l.into());
            if inside && !done {
                out.push(line());
                done = true;
            }
        } else if !(inside && l.split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
            out.push(l.into());
        }
    }
    if !done {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.extend(["[Appearance]".into(), line()]);
    }
    joined(out)
}
/// Qt's file windows through the portal. Changed by you since it was turned on: yours stays
fn qt_on(text: &str) -> String {
    let had = look(text, DIALOGS);
    if had == Some(PORTAL) || look(text, DIALOGS_WAS).is_some() {
        return text.to_string();
    }
    with_look(&with_look(text, DIALOGS_WAS, Some(had.unwrap_or("nothing"))), DIALOGS, Some(PORTAL))
}
/// as it was
fn qt_off(text: &str) -> String {
    let Some(was) = look(text, DIALOGS_WAS) else { return text.to_string() };
    let out = with_look(text, DIALOGS_WAS, None);
    if look(text, DIALOGS) != Some(PORTAL) {
        return out;
    }
    with_look(&out, DIALOGS, Some(was).filter(|w| *w != "nothing"))
}

/// the folders all this is in
struct At {
    home: PathBuf,
    config: PathBuf,
    data: PathBuf,
    /// the system's, after yours: settings, then data
    system: Vec<PathBuf>,
    /// the desktop's own names, as the portal looks for them
    desktops: Vec<String>,
}

/// a file to be written: how it is made from what is in it
struct Step {
    path: PathBuf,
    how: Box<dyn Fn(&str) -> String>,
}

impl At {
    fn here() -> At {
        let sys = std::env::var("XDG_CONFIG_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
        let mut system: Vec<PathBuf> = sys.split(':').map(PathBuf::from).collect();
        system.push("/etc".into());
        system.extend(util::data_dirs());
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(|d| d.trim().to_ascii_lowercase()).filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))).collect();
        At { home: util::home(), config: util::config_dir(), data: util::data_dir(), system, desktops }
    }

    fn conf_dir(&self) -> PathBuf {
        self.config.join("xdg-desktop-portal")
    }

    fn service(&self) -> PathBuf {
        self.data.join("dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service")
    }

    /// the settings the portal reads on this desktop: the first there is, yours before the system's
    fn in_use(&self) -> Option<PathBuf> {
        let mut names: Vec<String> = self.desktops.iter().map(|d| format!("{d}-portals.conf")).collect();
        names.push("portals.conf".into());
        std::iter::once(&self.config).chain(&self.system).find_map(|d| names.iter().map(|n| d.join("xdg-desktop-portal").join(n)).find(|p| p.is_file()))
    }

    /// your own portal settings files that can be written
    fn own_confs(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.conf_dir()).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("portals.conf")) && mine(p)).collect();
        v.sort();
        v
    }

    fn profiles(&self) -> Vec<PathBuf> {
        BROWSERS.iter().flat_map(|b| std::fs::read_dir(self.home.join(b)).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.join("prefs.js").is_file()).collect()
    }

    fn is_on(&self) -> bool {
        self.in_use().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| starts_with_strata(&t))
    }

    /// on, but with something of it not there (#821)
    fn missing(&self) -> Option<String> {
        if !self.is_on() {
            return None;
        }
        let any = |what: &str| std::iter::once(&self.data).chain(&self.system).any(|d| d.join(what).is_file());
        if !any("dbus-1/services/org.freedesktop.impl.portal.desktop.strata.service") || !any("xdg-desktop-portal/portals/strata.portal") {
            return Some(tr("The desktop can't find Strata, so apps still get the usual window.").into());
        }
        let not = self.profiles().iter().filter(|p| {
            let read = |n: &str| std::fs::read_to_string(p.join(n)).unwrap_or_default();
            pref_in(&read("user.js")).map(String::from).or_else(|| pref_in(&read("prefs.js")).map(String::from)).as_deref() != Some("1")
        }).count();
        (not > 0).then(|| if not == 1 { tr("One browser profile isn't set to use it.").into() } else { trf("{} browser profiles aren't set to use it.", &[&not]) })
    }

    /// the settings of the Qt there is (one that isn't installed has no file, and gets none)
    fn qt_confs(&self) -> Vec<PathBuf> {
        QT.iter().map(|q| self.config.join(q).join(format!("{q}.conf"))).filter(|p| p.is_file()).collect()
    }

    /// what turning it on writes
    fn steps_on(&self, bin: &str) -> Vec<Step> {
        let mut steps: Vec<Step> = Vec::new();
        let service = format!("[D-BUS Service]\nName={}\nExec={bin} --portal\n", crate::chooser::NAME);
        steps.push(Step { path: self.service(), how: Box::new(move |_| service.clone()) });
        steps.push(Step { path: self.data.join("xdg-desktop-portal/portals/strata.portal"), how: Box::new(|_| include_str!("../data/strata.portal").to_string()) });
        // (this desktop's settings, when they are the system's: a copy of your own to change. It
        // says what it is, and goes again with Strata (#820))
        let used = self.in_use();
        if !self.is_on() && !used.as_ref().is_some_and(|p| p.starts_with(self.conf_dir()) && mine(p)) {
            let name = self.desktops.first().map_or("portals.conf".into(), |d| format!("{d}-portals.conf"));
            let text = used.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| "[preferred]\ndefault=gtk;*\n".into());
            let text = format!("{COPIED}{}\n{}", sum(&text), conf_on(&text));
            steps.push(Step { path: self.conf_dir().join(name), how: Box::new(move |_| text.clone()) });
        }
        steps.extend(self.own_confs().into_iter().map(|path| Step { path, how: Box::new(conf_on) }));
        steps.extend(self.qt_confs().into_iter().map(|path| Step { path, how: Box::new(qt_on) }));
        steps.extend(self.profiles().into_iter().map(|p| {
            let has = std::fs::read_to_string(p.join("prefs.js")).ok().and_then(|t| pref_in(&t).map(String::from));
            Step { path: p.join("user.js"), how: Box::new(move |t| pref_on(t, has.as_deref())) }
        }));
        steps
    }

    fn set(&self, on: bool, bin: &str) -> Result<String, String> {
        if on {
            all_or_none(&self.steps_on(bin))?;
            return match self.missing() {
                None => Ok(String::new()),
                Some(m) => Err(m),
            };
        }
        // (every file tried, all the trouble told)
        let (mut said, mut bad) = (Vec::new(), Vec::new());
        for p in self.own_confs() {
            match conf_back(&p) {
                Ok(None) => {}
                Ok(Some(s)) => said.push(s),
                Err(e) => bad.push(e),
            }
        }
        for p in self.profiles().iter().map(|p| p.join("user.js")).filter(|p| p.is_file()) {
            if let Err(e) = change(&p, &pref_off) {
                bad.push(e);
            }
        }
        for p in self.qt_confs() {
            if let Err(e) = change(&p, &qt_off) {
                bad.push(e);
            }
        }
        if !bad.is_empty() {
            return Err(bad.join(". "));
        }
        if self.is_on() {
            let at = self.in_use().map(|p| util::tilde(&p)).unwrap_or_default();
            return Err(trf("{} names Strata for files in a line of your own (or the system's), so it was left: change it there", &[&at]));
        }
        Ok(said.join(". "))
    }
}

fn mine(p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.uid() == unsafe { libc::getuid() })
}

/// a link to a file kept elsewhere stays a link: the file itself is the one written
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn change(p: &Path, how: &dyn Fn(&str) -> String) -> Result<(), String> {
    util::edit_file(&real(p), |was| {
        let new = how(&was);
        Ok((new != was).then_some(new))
    })
}

/// one of your portal settings files as it was; a copy made here goes, unless it was changed
/// since (what to say then)
fn conf_back(p: &Path) -> Result<Option<String>, String> {
    let mut said = None;
    let at = real(p);
    let r = util::edit_file(&at, |was| {
        let Some((mark, rest)) = was.strip_prefix(COPIED).and_then(|t| t.split_once('\n')) else {
            let new = conf_off(&was);
            return Ok((new != was).then_some(new));
        };
        let new = conf_off(rest);
        if sum(&new) == mark.trim() {
            // (nothing of yours in it: the system's own counts again)
            std::fs::remove_file(&at).map_err(|e| trf("{} couldn't be removed: {}", &[&(util::tilde(&at)), &e]))?;
            return Ok(None);
        }
        said = Some(trf("{} was changed since it was made, so it was kept, without Strata", &[&(util::tilde(&at))]));
        Ok(Some(new))
    });
    r.map(|_| said)
}

/// whether `p` could be written (or made); nothing is, yet
fn writable(p: &Path) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let may = |q: &Path| std::ffi::CString::new(q.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0);
    let no = |q: &Path| Err(trf("{} can't be written to", &[&util::tilde(q)]));
    if std::fs::symlink_metadata(p).is_ok() && !(p.is_file() && may(p)) {
        return no(p);
    }
    let dir = p.ancestors().skip(1).find(|d| std::fs::symlink_metadata(d).is_ok()).unwrap_or(Path::new("/"));
    if dir.is_dir() && may(dir) { Ok(()) } else { no(dir) }
}

/// these written, all of them or none: every place looked at first, and what was written put back
/// when a later one fails (#821)
fn all_or_none(steps: &[Step]) -> Result<(), String> {
    for s in steps {
        let at = real(&s.path);
        let was = match std::fs::read_to_string(&at) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(trf("Nothing was changed: {} can't be read: {}", &[&(util::tilde(&at)), &e])),
        };
        if (s.how)(&was) != was {
            writable(&at).map_err(|e| trf("Nothing was changed: {}", &[&e]))?;
        }
    }
    let mut done: Vec<(PathBuf, Option<String>, String)> = Vec::new();
    for s in steps {
        let at = real(&s.path);
        let there = at.exists();
        let mut wrote = None;
        let r = util::edit_file(&at, |was| {
            let new = (s.how)(&was);
            if new == was {
                return Ok(None);
            }
            wrote = Some((was, new.clone()));
            Ok(Some(new))
        });
        match (r, wrote) {
            (Ok(()), Some((was, new))) => done.push((at, there.then_some(was), new)),
            (Ok(()), None) => {}
            (Err(e), _) => {
                let left: Vec<String> = done.into_iter().rev().filter(|d| put_back(d).is_err()).map(|d| util::tilde(&d.0)).collect();
                return Err(if left.is_empty() { trf("Nothing was changed: {}", &[&e]) } else { trf("{}. These were changed already and couldn't be put back: {}", &[&e, &(left.join(", "))]) });
            }
        }
    }
    Ok(())
}

fn put_back((at, was, new): &(PathBuf, Option<String>, String)) -> Result<(), String> {
    util::edit_file(at, |now| {
        if now != *new {
            return Err(tr("changed meanwhile").into());
        }
        match was {
            Some(was) => Ok(Some(was.clone())),
            None => std::fs::remove_file(at).map(|_| None).map_err(|e| e.to_string()),
        }
    })
}

pub fn is_on() -> bool {
    At::here().is_on()
}

/// on, but not all of it: what is missing
pub fn missing() -> Option<String> {
    At::here().missing()
}

/// on since before Strata knew of Qt's file windows, or qt6ct's settings came later: those too
/// (at each login; whatever can't be written is left for the switch itself to say)
pub fn refresh() {
    let at = At::here();
    if at.is_on() {
        for p in at.qt_confs() {
            let _ = change(&p, &qt_on);
        }
    }
}

/// turned on or off; what there is to say about it, when there is something
pub fn set(on: bool) -> Result<String, String> {
    // (the Strata that is installed, by a path that stays: not a package's versioned folder)
    let bin = || -> Result<String, String> {
        let bin = util::which("strata").or_else(|| std::env::current_exe().ok()).ok_or(tr("Strata can't find itself"))?;
        Ok(bin.to_str().filter(|b| !b.contains(['\n', '"', '\\', ' '])).ok_or(tr("Strata's own path has a space or a quote in it"))?.to_string())
    };
    At::here().set(on, &if on { bin()? } else { String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GTK: &str = "org.freedesktop.impl.portal.FileChooser=gtk;";

    #[test]
    fn the_portals_settings_there_and_back() {
        let mine = format!("# mine\n[preferred]\ndefault=gnome;gtk;\n{GTK}\norg.freedesktop.impl.portal.Secret=gnome-keyring;\n");
        let on = conf_on(&mine);
        assert!(on.contains("\norg.freedesktop.impl.portal.FileChooser=strata;gtk;\n") && on.contains("Secret=gnome-keyring") && starts_with_strata(&on), "{on}");
        assert_eq!(conf_on(&on), on, "twice is once");
        assert_eq!(conf_off(&on), mine);
        let none = "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.Inhibit=none\n";
        assert!(starts_with_strata(&conf_on(none)));
        assert_eq!(conf_off(&conf_on(none)), none);
        assert!(starts_with_strata(&conf_on("")));
        // (there already, but second, or twice: first once, and back as it was (#818))
        for was in ["gtk;strata;", "gnome;strata;gtk", "none"] {
            let t = format!("[preferred]\n{KEY}={was}\n");
            let on = conf_on(&t);
            assert!(starts_with_strata(&on) && on.lines().filter(|l| is_key(l)).all(|l| named(l).iter().filter(|x| **x == "strata").count() == 1), "{on}");
            assert_eq!(conf_off(&on), t);
        }
        assert!(conf_on(&format!("[preferred]\n{KEY}=gnome;strata;gtk\n")).contains("=strata;gnome;gtk;"));
        let twice = format!("[preferred]\n{KEY}=gnome\nx=y\n{GTK}\n");
        assert!(starts_with_strata(&conf_on(&twice)));
        assert_eq!(conf_off(&conf_on(&twice)), twice);
        // (first by your own line: not touched, on or off; changed by you since: yours stays)
        let yours = format!("[preferred]\n{KEY}=strata;gnome;\n");
        assert_eq!((conf_on(&yours), conf_off(&yours)), (yours.clone(), yours));
        let since = conf_on(&mine).replace("strata;gtk;", "kde;");
        assert_eq!(conf_off(&since), mine.replace("=gtk;\n", "=kde;\n"));
        // (as the Strata before this one left it)
        assert_eq!(conf_off(&format!("[preferred]\n{KEY}=strata;gtk;\ndefault=gtk")), "[preferred]\ndefault=gtk\n");
        assert_eq!(conf_off(&format!("[preferred]\n{WAS}{GTK}\n{KEY}=strata;gtk;\n")), format!("[preferred]\n{GTK}\n"));
        assert_eq!(conf_off("[preferred]\ndefault=gtk"), "[preferred]\ndefault=gtk", "nothing of ours: not a byte");
    }

    #[test]
    fn a_browsers_setting_there_and_back() {
        let says = |v: &str| format!("user_pref(\"{PREF}\", {v});");
        let mine = format!("// the save dialog\n{}\nuser_pref(\"a.b\", true);\n", says("0"));
        let on = pref_on(&mine, None);
        assert!(on.ends_with("file-picker\", 1);\n") && on.contains("a.b") && pref_on(&on, None) == on, "{on}");
        assert_eq!(pref_off(&on), mine);
        // (none there: off says what the browser had by itself, which it would not go back to)
        assert_eq!(pref_off(&pref_on("", None)), says("2") + "\n");
        assert_eq!(pref_off(&pref_on("", Some("0"))), says("0") + "\n");
        assert!(pref_off("").is_empty());
        // (asking the portal already, by your own line or in the browser itself: left alone (#819))
        let own = says("1") + "\n";
        assert_eq!((pref_on(&own, None), pref_off(&own)), (own.clone(), own));
        assert_eq!((pref_on("", Some("1")), pref_on("x\n", Some("1"))), (String::new(), "x\n".into()));
        // (an earlier line says 1, the last one 0: that one counts; both back)
        let two = format!("{}\n{}\n", says("1"), says("0"));
        assert_eq!(pref_in(&pref_on(&two, None)), Some("1"));
        assert_eq!(pref_off(&pref_on(&two, None)), two);
        // (changed by you since)
        assert_eq!(pref_off(&on.replace(", 1)", ", 0)")), format!("// the save dialog\nuser_pref(\"a.b\", true);\n{}\n", says("0")));
    }

    #[test]
    fn qts_file_windows_there_and_back() {
        let mine = "[Appearance]\nicon_theme=YAMIS\ncustom_palette=true\n\n[Fonts]\nfixed=\"Mono\"\nstandard_dialogs=not this one\n";
        let on = qt_on(mine);
        assert_eq!((look(&on, DIALOGS), look(&on, "icon_theme")), (Some(PORTAL), Some("YAMIS")), "{on}");
        assert_eq!(qt_on(&on), on, "twice is once");
        assert_eq!(qt_off(&on), mine);
        // (one that was set: back to that)
        let gtk = mine.replace("icon_theme", "standard_dialogs=gtk3\nicon_theme");
        assert_eq!(look(&qt_on(&gtk), DIALOGS), Some(PORTAL));
        assert_eq!(look(&qt_off(&qt_on(&gtk)), DIALOGS), Some("gtk3"));
        // (set to the portal by yourself: nothing of ours, on or off)
        let yours = mine.replace("icon_theme", "standard_dialogs=xdgdesktopportal\nicon_theme");
        assert_eq!((qt_on(&yours), qt_off(&yours)), (yours.clone(), yours));
        // (another picked since: kept, by the next login and by off)
        let since = on.replace("standard_dialogs=xdgdesktopportal", "standard_dialogs=kde");
        assert_eq!(qt_on(&since), since);
        assert_eq!(look(&qt_off(&since), DIALOGS), Some("kde"));
        assert!(!qt_off(&since).contains(DIALOGS_WAS));
        assert_eq!(look(&qt_on(""), DIALOGS), Some(PORTAL));
        assert_eq!(look(&qt_on("[Fonts]\na=b\n"), DIALOGS), Some(PORTAL));
    }

    fn scratch(name: &str) -> (PathBuf, At) {
        let d = std::env::temp_dir().join(format!("strata-chosen-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let at = At { home: d.join("home"), config: d.join("home/.config"), data: d.join("home/data"), system: vec![d.join("etc"), d.join("usr")], desktops: vec!["mono".into()] };
        for p in ["home/.config", "home/data", "home/.mozilla/firefox/one", "home/.mozilla/firefox/two", "usr/xdg-desktop-portal"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        for p in ["one", "two"] {
            std::fs::write(d.join("home/.mozilla/firefox").join(p).join("prefs.js"), "").unwrap();
        }
        std::fs::write(d.join("usr/xdg-desktop-portal/mono-portals.conf"), format!("[preferred]\ndefault=gtk\n{GTK}\n")).unwrap();
        (d, at)
    }

    /// every file below, and what is in it
    fn all(d: &Path) -> std::collections::BTreeMap<PathBuf, String> {
        let mut v = std::collections::BTreeMap::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() { v.extend(all(&e.path())) } else { v.insert(e.path(), std::fs::read_to_string(e.path()).unwrap()); }
        }
        v
    }

    /// the copy of the system's settings goes again when it is turned off, unless it was changed
    /// (#820)
    #[test]
    fn the_copy_of_the_systems_settings_goes_again() {
        let (d, at) = scratch("copy");
        let copy = at.conf_dir().join("mono-portals.conf");
        assert!(!at.is_on());
        assert_eq!(at.set(true, "/usr/bin/strata"), Ok(String::new()));
        assert!(at.is_on() && copy.is_file() && at.missing().is_none());
        let on = all(&d);
        assert_eq!(at.set(true, "/usr/bin/strata"), Ok(String::new()));
        assert_eq!(all(&d), on, "twice is once");
        assert_eq!(at.set(false, ""), Ok(String::new()));
        assert!(!copy.exists() && !at.is_on());
        at.set(true, "/usr/bin/strata").unwrap();
        std::fs::write(&copy, std::fs::read_to_string(&copy).unwrap() + "org.freedesktop.impl.portal.Secret=x\n").unwrap();
        assert!(at.set(false, "").unwrap().contains("was kept"));
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), format!("[preferred]\ndefault=gtk\n{GTK}\norg.freedesktop.impl.portal.Secret=x\n"));
        // (a profile made since: told, and not called all on)
        at.set(true, "/usr/bin/strata").unwrap();
        std::fs::create_dir_all(d.join("home/.mozilla/firefox/three")).unwrap();
        std::fs::write(d.join("home/.mozilla/firefox/three/prefs.js"), "").unwrap();
        assert!(at.is_on() && at.missing().unwrap().contains("One browser profile"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// one place that can't be written to: nothing is changed anywhere (#821)
    #[test]
    fn turned_on_whole_or_not_at_all() {
        use std::os::unix::fs::PermissionsExt;
        let (d, at) = scratch("whole");
        let before = all(&d);
        let two = d.join("home/.mozilla/firefox/two");
        std::fs::set_permissions(&two, std::fs::Permissions::from_mode(0o500)).unwrap();
        if writable(&two.join("user.js")).is_err() {
            assert!(at.set(true, "/usr/bin/strata").unwrap_err().starts_with("Nothing was changed"));
            assert_eq!(all(&d), before);
            assert!(!at.is_on());
        }
        std::fs::set_permissions(&two, std::fs::Permissions::from_mode(0o700)).unwrap();
        // (the trouble comes only while writing: what was written goes back)
        let mut steps = at.steps_on("/usr/bin/strata");
        let blocked = d.join("home/late/x");
        let b2 = blocked.parent().unwrap().to_path_buf();
        let n = std::cell::Cell::new(0);
        steps.push(Step { path: blocked, how: Box::new(move |_| {
            // (the second time it is asked, its folder is a file by then)
            n.set(n.get() + 1);
            if n.get() == 2 { std::fs::remove_dir_all(&b2).ok(); std::fs::write(&b2, "").unwrap(); }
            "x".into()
        }) });
        std::fs::create_dir_all(d.join("home/late")).unwrap();
        let e = all_or_none(&steps).unwrap_err();
        assert!(e.starts_with("Nothing was changed"), "{e}");
        std::fs::remove_file(d.join("home/late")).unwrap();
        assert_eq!(all(&d), before);
        let _ = std::fs::remove_dir_all(&d);
    }
}
