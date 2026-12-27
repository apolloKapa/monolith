//! Menu and desktop shortcuts, opening .exe files from the file manager, and moving over from Hangar.

use crate::runners::{self, is_windows};
use crate::store::{self, Entry, Settings};
use crate::util::{self, isdir, join, realpath};
use md5::Digest;
use std::fs;
use std::os::unix::fs::PermissionsExt;

/// how to start this Vessel again: the AppImage, or this binary
pub fn self_command() -> Vec<String> {
    if let Some(a) = crate::appimage() {
        return vec![a];
    }
    vec![util::own_exe().map(|p| util::path_str(&p)).unwrap_or_else(|_| "vessel".into())]
}

// ---- opening programs from the file manager --------------------------------------------------

/// Windows programs' MIME types: Vessel can be the app that opens them (double-click an .exe and it runs)
pub const EXE_MIMES: &[&str] = &["application/x-ms-dos-executable", "application/x-msdownload", "application/x-msi",
    "application/x-ms-shortcut", "application/vnd.microsoft.portable-executable", "application/x-dosexec",
    "application/x-ms-ne-executable", "application/x-bat", "application/x-msdos-program"];

pub fn opener() -> String {
    join(&store::menu_dir(), "vessel-open.desktop")
}

/// the library entry that runs this file, if there is one
pub fn entry_for_path(path: &str) -> Option<Entry> {
    let real = realpath(path);
    store::library().into_iter().find(|e| {
        let exe = util::expanduser(&e.exe);
        !exe.is_empty() && realpath(&exe) == real
    })
}

/// an entry for running a file once: its library entry if it has one, else a new one (not saved) whose
/// prefix is the one it would get in the library, so its saves are there if you add it later
pub fn quick_entry(path: &str, s: &Settings) -> (Entry, bool) {
    if let Some(e) = entry_for_path(path) {
        return (e, true);
    }
    let digest = md5::Md5::digest(realpath(path).as_bytes());
    let mut e = Entry::new();
    e.id = format!("quick-{}", &hex::encode(digest)[..10]);
    e.name = util::guess_name(path);
    e.exe = path.to_string();
    e.runner = if is_windows(path) {
        if s.windows_runner.is_empty() { "proton".into() } else { s.windows_runner.clone() }
    } else {
        "native".into()
    };
    e.added = util::now_secs();
    (e, false)
}

const OPENER_ID: &str = "vessel-open.desktop";

/// Vessel opens Windows programs (or stops doing so): a hidden menu entry for their MIME types, made the
/// default for them. An error when it can't be, in words for the window
pub fn register_opener(on: bool) -> Result<(), String> {
    let path = opener();
    if on {
        let mut exec = self_command();
        exec.push("--open".into());
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Vessel\nGenericName=Run with Vessel\n\
             Comment=Run this Windows program with Proton or Wine\nExec={} %f\n\
             Icon=vessel\nTerminal=false\nNoDisplay=true\nStartupWMClass=vessel\nMimeType={};\n",
            exec_line(&exec), EXE_MIMES.join(";"));
        if fs::read_to_string(&path).ok().as_ref() != Some(&text) {
            fs::create_dir_all(store::menu_dir()).and_then(|_| fs::write(&path, text)).map_err(|e| format!("{path}: {e}"))?;
        }
        change_mimeapps(true)?;
    } else {
        // (out of the list first: a default that isn't there any more opens nothing)
        change_mimeapps(false)?;
        gone(&path).map_err(|e| format!("{path}: {e}"))?;
    }
    if runners::which("update-desktop-database").is_some() {
        runners::quiet(&["update-desktop-database", &store::menu_dir()]);
    }
    if on { opener_works() } else { Ok(()) }
}

fn mimeapps() -> String {
    join(&util::config_home(), "mimeapps.list")
}

/// puts Vessel in mimeapps.list or takes it out. (Not with xdg-mime: that puts Vessel in the place of the app
/// that was there, so it wasn't found again afterwards)
fn change_mimeapps(on: bool) -> Result<(), String> {
    let path = mimeapps();
    // (not valid text, or not allowed to be read: nothing is written over it)
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{path}: {e}")),
    };
    let new = mime_lists(&text, on);
    if new == text {
        return Ok(());
    }
    // (often a link into a folder with somebody's dotfiles: it stays one)
    let real = realpath(&path);
    let tmp = format!("{real}.{}.tmp", util::random_hex(6));
    let done = fs::create_dir_all(util::dirname(&real)).and_then(|_| fs::write(&tmp, new)).and_then(|_| {
        if let Ok(m) = fs::metadata(&real) {
            fs::set_permissions(&tmp, m.permissions())?;
        }
        fs::rename(&tmp, &real)
    });
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done.map_err(|e| format!("{path}: {e}"))
}

/// a mimeapps.list with Vessel as the first to open Windows programs, or without it. The other apps in it stay,
/// in their order: the next one opens them when Vessel stops
fn mime_lists(text: &str, on: bool) -> String {
    const DEFAULTS: &str = "[Default Applications]";
    let mut out: Vec<String> = Vec::new();
    let mut section = String::new();
    let mut head = None;
    let mut first: Vec<&str> = Vec::new();
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        if bare.starts_with('[') {
            section = bare.to_string();
            out.push(line.into());
            if section == DEFAULTS && head.is_none() {
                head = Some(out.len());
            }
            continue;
        }
        let Some((key, ids)) = bare.split_once('=').map(|(k, v)| (k.trim(), v)) else {
            out.push(line.into());
            continue;
        };
        // (what somebody took out of "Open with" is their list: only turning Vessel on takes Vessel off it)
        let ours = match section.as_str() {
            DEFAULTS | "[Added Associations]" => true,
            "[Removed Associations]" => on,
            _ => false,
        };
        let Some(mime) = EXE_MIMES.iter().find(|m| ours && **m == key) else {
            out.push(line.into());
            continue;
        };
        let was: Vec<&str> = ids.split(';').map(str::trim).filter(|i| !i.is_empty()).collect();
        let mut now: Vec<&str> = was.iter().copied().filter(|i| *i != OPENER_ID).collect();
        if on && section == DEFAULTS && !first.contains(mime) {
            now.insert(0, OPENER_ID);
            first.push(mime);
        }
        if now == was {
            out.push(line.into());
        } else if !now.is_empty() {
            out.push(format!("{key}={};\n", now.join(";")));
        }
    }
    if on {
        let more: String = EXE_MIMES.iter().filter(|m| !first.contains(m)).map(|m| format!("{m}={OPENER_ID};\n")).collect();
        if !more.is_empty() {
            if let Some(last) = out.last_mut().filter(|l| !l.ends_with('\n')) {
                last.push('\n');
            }
            match head {
                Some(i) => out.insert(i, more),
                None => out.push(format!("{}{DEFAULTS}\n{more}", if out.is_empty() { "" } else { "\n" })),
            }
        }
    }
    out.concat()
}

/// do Windows programs really open with Vessel? (why not, if not)
pub fn opener_works() -> Result<(), String> {
    if !util::isfile(&opener()) {
        return Err(format!("{} isn't there", opener()));
    }
    // (a desktop's own list goes before the one for all of them)
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut lists: Vec<String> = desktops.split(':').filter(|d| !d.is_empty())
        .map(|d| join(&util::config_home(), &format!("{}-mimeapps.list", d.to_lowercase()))).collect();
    lists.push(mimeapps());
    for mime in EXE_MIMES {
        let set = lists.iter().find_map(|l| Some((l, first_default(&fs::read_to_string(l).ok()?, mime)?)));
        match set {
            Some((_, id)) if id == OPENER_ID => {}
            Some((list, id)) => return Err(format!("{list} says they open with {id}")),
            None => return Err(format!("{} doesn't say what opens them", mimeapps())),
        }
    }
    Ok(())
}

/// is Vessel's entry for Windows programs, or its place in the list of what opens what, still there? (Turning it
/// off didn't work then)
pub fn opener_left() -> bool {
    util::lexists(&opener()) || fs::read_to_string(mimeapps()).is_ok_and(|t| mime_lists(&t, false) != t)
}

/// the app a mimeapps.list says opens a type
fn first_default(text: &str, mime: &str) -> Option<String> {
    let mut on = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            on = line == "[Default Applications]";
        } else if let Some((_, v)) = line.split_once('=').filter(|(k, _)| on && k.trim() == mime) {
            return v.split(';').map(str::trim).find(|i| !i.is_empty()).map(String::from);
        }
    }
    None
}

/// deletes a file; one that isn't there is fine
fn gone(path: &str) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// a command as a desktop file's Exec line
fn exec_line(cmd: &[String]) -> String {
    let line = cmd.iter().map(|a| util::desktop_arg(a)).collect::<Vec<_>>().join(" ");
    // (GLib, so GNOME and more, looks for a program with %% in its name as it's written, finds none and leaves the
    // whole shortcut out. An argument's %% it does read)
    let program = cmd.first().map(String::as_str).unwrap_or("");
    if program.contains('%') && !program.contains('=') { format!("env {line}") } else { line }
}

// ---- menu and desktop shortcuts --------------------------------------------------------------

/// the user's desktop folder (XDG_DESKTOP_DIR from user-dirs.dirs, else ~/Desktop)
pub fn desktop_dir() -> String {
    let h = util::home();
    if let Ok(text) = fs::read_to_string(join(&util::config_home(), "user-dirs.dirs")) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("XDG_DESKTOP_DIR=") {
                let path = v.trim().trim_matches('"').replace("$HOME", &h);
                if !path.is_empty() && util::abspath(&path) != util::abspath(&h) {
                    return path;
                }
            }
        }
    }
    join(&h, "Desktop")
}

/// does a desktop file say it's this entry's? (Line by line: without a newline at its end, or with Windows'
/// ones, it wasn't found, and a second one was made (#1278))
fn says_id(text: &str, id: &str) -> bool {
    text.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| matches!(k.trim(), "X-Vessel-Id" | "X-Hangar-Id") && v.trim() == id)
}

/// the desktop file for this entry; found by its X-Vessel-Id so a renamed entry keeps its file
fn desktop_shortcut_path(e: &Entry) -> Option<String> {
    let folder = desktop_dir();
    for f in util::listdir(&folder) {
        if !f.ends_with(".desktop") {
            continue;
        }
        let path = join(&folder, &f);
        let Ok(bytes) = fs::read(&path) else { continue };
        if says_id(&String::from_utf8_lossy(&bytes[..bytes.len().min(64 << 10)]), &e.id) {
            return Some(path);
        }
    }
    None
}

pub fn shortcut_path(e: &Entry, desktop: bool) -> String {
    if desktop {
        return desktop_shortcut_path(e).unwrap_or_default();
    }
    join(&store::menu_dir(), &format!("vessel-{}.desktop", e.id))
}

pub fn has_shortcut(e: &Entry, desktop: bool) -> bool {
    let p = shortcut_path(e, desktop);
    !p.is_empty() && util::exists(&p)
}

fn shortcut_text(e: &Entry) -> String {
    let icon = if !e.icon.is_empty() {
        join(&store::icons_dir(), &e.icon)
    } else if !e.cover.is_empty() {
        join(&store::covers_dir(), &e.cover)
    } else {
        "applications-games".into()
    };
    let mut exec = self_command();
    exec.push("--launch".into());
    exec.push(e.id.clone());
    format!("[Desktop Entry]\nType=Application\nName={}\nComment=Run with Vessel\nExec={}\nIcon={}\n\
             Terminal=false\nCategories={}\nX-Vessel-Id={}\n",
            util::desktop_value(&e.name.replace('\n', " ")), exec_line(&exec), util::desktop_value(&icon), if e.kind == "game" { "Game;" } else { "Utility;" }, e.id)
}

pub fn make_shortcut(e: &Entry, desktop: bool) -> std::io::Result<()> {
    if !desktop {
        fs::create_dir_all(store::menu_dir())?;
        return fs::write(shortcut_path(e, false), shortcut_text(e));
    }
    let folder = desktop_dir();
    fs::create_dir_all(&folder)?;
    let mut stem: String = e.name.replace('\n', " ").chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && (*c as u32) >= 0x20)
        .collect();
    stem = stem.trim_matches(|c| c == ' ' || c == '.').to_string();
    if stem.is_empty() {
        stem = "Game".into();
    }
    let old = desktop_shortcut_path(e);
    let mut path = join(&folder, &format!("{stem}.desktop"));
    let mut n = 2;
    while util::exists(&path) && Some(&path) != old.as_ref() {
        path = join(&folder, &format!("{stem} ({n}).desktop"));
        n += 1;
    }
    fs::write(&path, shortcut_text(e))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    if let Some(old) = old.filter(|o| *o != path) {
        let _ = fs::remove_file(old);
    }
    // Nautilus/Nemo only run desktop files marked trusted
    if runners::which("gio").is_some() {
        runners::quiet(&["gio", "set", &path, "metadata::trusted", "true"]);
    }
    Ok(())
}

/// (an error says which file is still there, and why)
pub fn remove_shortcut(e: &Entry, desktop: bool) -> Result<(), String> {
    let p = shortcut_path(e, desktop);
    if p.is_empty() { Ok(()) } else { gone(&p).map_err(|x| format!("{p}: {x}")) }
}

/// rewrite whichever shortcuts this entry already has (after a rename, new icon, kind change). What's given
/// back: the ones that couldn't be, to say (they still have the old name and picture), nothing when all were
pub fn refresh_shortcuts(e: &Entry) -> Vec<String> {
    let mut left = Vec::new();
    for desktop in [false, true] {
        if has_shortcut(e, desktop) {
            if let Err(x) = make_shortcut(e, desktop) {
                eprintln!("vessel: couldn't update a shortcut of {}: {x}", e.name);
                left.push(format!("Its shortcut {} still has what was there before: {x}. Save it once more to try again.",
                    if desktop { "on the desktop" } else { "in the app menu" }));
            }
        }
    }
    left
}

/// an entry's pictures changed from `old`'s to `new`'s, and that's saved: its shortcuts get the new ones, then
/// the old files go (a shortcut without an icon of its own shows the cover's file). The shortcuts that
/// couldn't be written are given back, to say (#1231)
pub fn pictures_changed(old: &Entry, new: &Entry) -> Vec<String> {
    let left = refresh_shortcuts(new);
    if !left.is_empty() {
        return left;
    }
    // (the ones left from a time its shortcuts couldn't be written too: saved again, `old` is the entry with
    // the new pictures already, and nobody knew the old ones' names any more (#1253))
    let used = store::library();
    for (dir, was, now, of) in [(store::covers_dir(), &old.cover, &new.cover, (|e: &Entry| e.cover.clone()) as fn(&Entry) -> String), (store::icons_dir(), &old.icon, &new.icon, |e| e.icon.clone())] {
        for f in util::listdir(&dir) {
            if f != *now && (f == *was || crate::imaging::made_for(&new.id, &f)) && !used.iter().any(|e| of(e) == f) {
                store::remove_file(&dir, &f);
            }
        }
    }
    left
}

/// Vessel was called Hangar until 2.0.0: move ~/.config/hangar and ~/.local/share/hangar over (leaving a link
/// behind, so paths saved in launch options still work) and rewrite the shortcuts it made
pub fn migrate_from_hangar() {
    let mut moved = false;
    for new in [store::conf_dir(), store::data_dir()] {
        let old = join(&util::dirname(&new), "hangar");
        if isdir(&old) && !util::islink(&old) && !util::lexists(&new) {
            match fs::rename(&old, &new).and_then(|_| std::os::unix::fs::symlink(&new, &old)) {
                Ok(()) => moved = true,
                Err(ex) => eprintln!("vessel: couldn't move {old} to {new}: {ex}"),
            }
        }
    }
    if !moved {
        return;
    }
    let s = store::settings();
    let old_pfx = util::joins(&[&util::home(), "Games", "Hangar", "prefixes"]);
    let stored = store::read_json(&store::settings_file());
    let has_root = stored.as_ref().and_then(|v| v.as_object()).is_some_and(|m| m.contains_key("prefix_root"));
    if !has_root && isdir(&old_pfx) {
        // Hangar's default; Vessel's is ~/Games/Vessel/prefixes
        if let Err(e) = store::save_settings(&[("prefix_root", old_pfx.into())]) {
            eprintln!("vessel: couldn't save the settings: {e}");
        }
    }
    for e in store::library() {
        let old_menu = join(&store::menu_dir(), &format!("hangar-{}.desktop", e.id));
        if util::exists(&old_menu) && fs::remove_file(&old_menu).is_ok() {
            let _ = make_shortcut(&e, false);
        }
        if desktop_shortcut_path(&e).is_some() {
            let _ = make_shortcut(&e, true);
        }
    }
    let old_opener = join(&store::menu_dir(), "hangar-open.desktop");
    if util::exists(&old_opener) {
        let _ = fs::remove_file(&old_opener);
        if s.exe_opener {
            if let Err(e) = register_opener(true) {
                eprintln!("vessel: couldn't set up opening .exe files: {e}");
            }
        }
    }
}

pub fn display_path(path: &str) -> String {
    let h = util::home();
    match path.strip_prefix(&h) {
        Some(rest) => format!("~{rest}"),
        None => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::scratch;

    #[test]
    fn other_apps_stay_in_open_with() {
        let msi = "application/x-msi";
        let before = format!("[Added Associations]\n{msi}=wine.desktop;vessel-open.desktop;other.desktop;\ntext/plain=edit.desktop\n\n\
            [Default Applications]\n{msi}=wine.desktop;other.desktop\ntext/html=vessel-open.desktop\n\n\
            [Removed Associations]\n{msi}=vessel-open.desktop;bad.desktop;\n[Somebody's]\n{msi}=vessel-open.desktop");
        let on = mime_lists(&before, true);
        assert!(on.contains(&format!("\n{msi}=vessel-open.desktop;wine.desktop;other.desktop;\n")), "{on}");
        assert!(on.contains(&format!("[Added Associations]\n{msi}=wine.desktop;other.desktop;\n")));
        assert!(on.contains(&format!("[Removed Associations]\n{msi}=bad.desktop;\n")));
        assert!(EXE_MIMES.iter().all(|m| first_default(&on, m).as_deref() == Some(OPENER_ID)));
        assert_eq!(mime_lists(&on, true), on, "on again changes nothing");
        // off: only Vessel goes, only for its types, and not from what was taken out by hand
        let off = mime_lists(&on, false);
        assert_eq!(first_default(&off, msi).as_deref(), Some("wine.desktop"));
        for m in EXE_MIMES.iter().filter(|m| **m != msi) {
            assert!(!off.contains(*m), "{off}");
        }
        for kept in ["text/plain=edit.desktop\n", "text/html=vessel-open.desktop\n", "[Somebody's]\napplication/x-msi=vessel-open.desktop"] {
            assert!(off.contains(kept), "{off}");
        }
        let off = mime_lists(&before, false);
        assert!(off.contains(&format!("[Removed Associations]\n{msi}=vessel-open.desktop;bad.desktop;\n")) && off.contains(&format!("{msi}=wine.desktop;other.desktop\n")));
        // none yet
        let fresh = mime_lists("", true);
        assert!(fresh.starts_with("[Default Applications]\n") && mime_lists(&fresh, false) == "[Default Applications]\n");
    }

    #[test]
    fn the_opener_says_when_it_is_not_one() {
        let _h = scratch::home();
        assert!(opener_works().is_err());
        register_opener(true).unwrap();
        assert!(opener_works().is_ok() && util::isfile(&opener()));
        // another app was made the default since
        let text = fs::read_to_string(mimeapps()).unwrap();
        fs::write(mimeapps(), text.replace("x-msi=vessel-open", "x-msi=other")).unwrap();
        assert!(opener_works().unwrap_err().contains("other.desktop"));
        register_opener(true).unwrap();
        assert!(opener_works().is_ok());
        register_opener(false).unwrap();
        assert!(!util::lexists(&opener()) && fs::read_to_string(mimeapps()).unwrap().contains("x-msi=other.desktop;"));
        // a folder that can't be written in: it's said, and nothing is claimed
        fs::create_dir_all(store::menu_dir()).unwrap();
        fs::set_permissions(store::menu_dir(), fs::Permissions::from_mode(0o500)).unwrap();
        assert!(register_opener(true).is_err() && opener_works().is_err());
        fs::set_permissions(store::menu_dir(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::remove_file(mimeapps()).unwrap();
        fs::create_dir(mimeapps()).unwrap();
        assert!(register_opener(true).is_err());
    }

    /// the last line without a newline, or Windows' line ends (#1278)
    #[test]
    fn a_shortcut_edited_by_hand_is_found() {
        let _h = scratch::home();
        let e = Entry { id: "a1".into(), name: "Game".into(), ..Entry::new() };
        make_shortcut(&e, true).unwrap();
        let p = shortcut_path(&e, true);
        let text = fs::read_to_string(&p).unwrap();
        for t in [text.trim_end().to_string(), text.replace('\n', "\r\n"), text.replace("X-Vessel-Id=", "X-Vessel-Id = "), text.replace("X-Vessel-Id", "X-Hangar-Id")] {
            fs::write(&p, &t).unwrap();
            assert!(has_shortcut(&e, true), "{t:?}");
            make_shortcut(&e, true).unwrap();
            assert_eq!(util::listdir(&desktop_dir()), ["Game.desktop"]);
        }
        assert!(!says_id("X-Vessel-Id=a12\n#X-Vessel-Id=a1\nName=a1", "a1"));
    }

    #[test]
    fn a_shortcut_that_stays_is_said() {
        let _h = scratch::home();
        let e = Entry { id: "a".into(), name: "A \\ 100% game".into(), ..Entry::new() };
        assert!(remove_shortcut(&e, true).is_ok() && remove_shortcut(&e, false).is_ok());
        for desktop in [false, true] {
            make_shortcut(&e, desktop).unwrap();
            let path = shortcut_path(&e, desktop);
            assert!(fs::read_to_string(&path).unwrap().contains("\nName=A \\\\ 100% game\n"));
            let folder = util::dirname(&path);
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
            assert!(remove_shortcut(&e, desktop).unwrap_err().starts_with(&path) && has_shortcut(&e, desktop));
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
            assert!(remove_shortcut(&e, desktop).is_ok() && !has_shortcut(&e, desktop));
        }
    }

    #[test]
    fn a_command_with_a_space_and_a_percent_sign() {
        let cmd = ["/home/me/My Apps/50%/Vessel.AppImage", "--launch", "ab12"].map(String::from);
        assert_eq!(exec_line(&cmd), "env \"/home/me/My Apps/50%%/Vessel.AppImage\" --launch ab12");
        assert_eq!(exec_line(&["/home/me/My Apps/Vessel".into()]), "\"/home/me/My Apps/Vessel\"");
    }
}
