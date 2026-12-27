//! Which app a window belongs to. A window only says its app id (an X11 one its class), and that is
//! often not its desktop file's name: "Spotify" for com.spotify.Client or spotify-launcher, "Code"
//! for code-oss, "GitHub Desktop" for github-desktop. The dock, the taskbar, the menus on an app,
//! the names and icons of open windows all ask here, so a window goes to the icon it was pinned
//! under and not to a second one of its own (#65).
//!
//! In order: the file named as the window, the file that says the window is its own
//! (StartupWMClass), a Steam game's number; and only when no installed app claims it so: the last
//! part of a long name (org.gnome.Nautilus), the program the file starts (Flatpak's --command and a
//! Snap's own name too), and the app's name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// an app's desktop file: its name as the launcher has it, where it is, the app's plain name
#[derive(Clone, Debug)]
pub struct File { pub id: String, pub path: PathBuf, pub name: String }

/// how well a window fits an app (0 the best); from WEAK on it counts only for a window that no
/// app claims better
const CLASS: u8 = 1;
const WEAK: u8 = 2;

#[derive(Default)]
struct Index {
    files: Vec<File>,
    /// what each file's own windows can be called, as they'd say it (small letters)
    calls: Vec<Vec<String>>,
    /// what windows are called → the files that answer to it, each with how well
    names: HashMap<String, Vec<(u8, usize)>>,
    /// a window's (or a pin's) app id → its apps, the best first; worked out once
    seen: HashMap<String, Vec<(u8, usize)>>,
    /// the folders read, with when each changed last
    folders: Vec<(PathBuf, Option<SystemTime>)>,
    looked: Option<Instant>,
}

/// "org.x.App.desktop " → "org.x.app"
fn clean(id: &str) -> String { id.trim().trim_end_matches(".desktop").to_lowercase() }

/// only its letters and numbers: "GitHub Desktop", "github-desktop" → "githubdesktop"
fn bare(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect() }

/// the part of a long name that says which app it is: "nautilus" for org.gnome.nautilus, "spotify"
/// for com.spotify.client (its last word alone could be anybody's)
fn short(low: &str) -> Option<&str> {
    let parts: Vec<&str> = low.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 { return None; }
    let last = parts[parts.len() - 1];
    if matches!(last, "client" | "desktop" | "app" | "application" | "gui" | "main" | "linux") { return (parts.len() > 2).then(|| parts[parts.len() - 2]); }
    Some(last)
}

/// the program a desktop file starts, as its window may be called: past env and VAR=…, a Flatpak's
/// own command, an AppImage without its version. None for something that starts others (sh, wine, a
/// terminal with a program in it): its name says nothing of the window
fn program(exec: &str) -> Option<String> {
    let args = crate::launcher::exec_argv(exec);
    let mut it = args.iter().skip_while(|a| a.as_str() == "env" || a.ends_with("/env") || (a.contains('=') && !a.starts_with('/')));
    let first = it.next()?;
    let rest: Vec<&String> = it.collect();
    let base = |p: &str| p.rsplit('/').next().unwrap_or("").to_lowercase();
    let mut prog = base(first);
    if prog == "flatpak" { prog = base(rest.iter().find_map(|a| a.strip_prefix("--command="))?); }
    else if rest.iter().any(|a| matches!(a.as_str(), "-e" | "--exec" | "--")) { return None; }
    if let Some(p) = prog.strip_suffix(".appimage") {
        let end = p.char_indices().find(|(i, c)| *c == '-' && p[i + 1..].starts_with(|d: char| d.is_ascii_digit())).map_or(p.len(), |(i, _)| i);
        prog = p[..end].to_string();
    }
    for tail in [".sh", ".bin", "-bin", ".py"] { if let Some(p) = prog.strip_suffix(tail) { prog = p.to_string(); } }
    let starts_others = prog.starts_with("python") || prog.starts_with("electron") || matches!(prog.as_str(), "" | "sh" | "bash" | "zsh" | "fish" | "dash" | "java" | "node" | "perl" | "ruby" | "mono" | "dotnet"
        | "wine" | "wine64" | "umu-run" | "proton" | "bottles-cli" | "steam" | "snap" | "gtk-launch" | "gio" | "xdg-open" | "sudo" | "doas" | "pkexec" | "gamemoderun" | "mangohud" | "gamescope" | "prime-run"
        | "nohup" | "setsid" | "run" | "start" | "launch" | "launcher" | "wrapper" | "apprun" | "main" | "app" | "startapplication" | "kstart" | "kioclient" | "qdbus" | "dbus-send" | "dbus-launch");
    (!starts_others).then_some(prog)
}

impl Index {
    /// a desktop file added (the first of a name counts: yours over the system's)
    fn add(&mut self, id: &str, path: &Path, text: &str) {
        let get = |k: &str| crate::launcher::entry_value(text, k);
        let n = self.files.len();
        let low = clean(id);
        let name = get("Name").unwrap_or_default();
        self.files.push(File { id: id.trim_end_matches(".desktop").to_string(), path: path.to_path_buf(), name: name.clone() });
        let exec = get("Exec").unwrap_or_default();
        let mut says: Vec<(u8, String)> = vec![(0, low.clone())];
        if let Some(c) = get("StartupWMClass") { let c = clean(&c); says.push((WEAK, bare(&c))); says.push((CLASS, c)); }
        // (a Steam game's window is steam_app_<number>, its shortcut starts that number)
        if let Some(g) = exec.split("rungameid/").nth(1).map(|t| t.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).filter(|g| !g.is_empty()) { says.push((CLASS, format!("steam_app_{g}"))); }
        if let Some(s) = short(&low) { says.push((WEAK, s.to_string())); }
        says.push((WEAK, bare(&low)));
        // (an entry kept out of menus is a helper of an app's, more often than the app)
        let extra = if get("NoDisplay").as_deref() == Some("true") { 3 } else { 0 };
        if let Some(p) = program(&exec) { says.push((WEAK + 1 + extra, bare(&p))); says.push((WEAK + 1 + extra, p)); }
        // (a Snap's file is <snap>_<app>.desktop)
        let snap = get("X-SnapInstanceName").map(|s| clean(&s)).or_else(|| exec.contains("/snap/").then(|| low.split('_').next().unwrap_or("").to_string()));
        if let Some(s) = snap { if let Some(a) = low.strip_prefix(&format!("{s}_")) { says.push((WEAK, a.to_string())); } says.push((WEAK + 1, s)); }
        says.push((WEAK + 2 + extra, bare(&name)));
        let mut calls: Vec<String> = Vec::new();
        for (_, w) in says.iter().take(says.len() - 1) { if !w.is_empty() && !calls.contains(w) { calls.push(w.clone()); } }
        let whole = name.trim().to_lowercase();
        if !whole.is_empty() && !calls.contains(&whole) { calls.push(whole); }
        self.calls.push(calls);
        for (how, w) in says { if !w.is_empty() { self.names.entry(w).or_default().push((how, n)); } }
    }

    /// every app's desktop file read
    fn read(dirs: &[String]) -> Index {
        let mut ix = Index::default();
        let mut have = std::collections::HashSet::new();
        for d in dirs {
            let mut todo = vec![(PathBuf::from(format!("{d}/applications")), String::new(), 0)];
            while let Some((dir, pre, depth)) = todo.pop() {
                ix.folders.push((dir.clone(), changed(&dir)));
                for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let name = f.file_name().to_string_lossy().to_string();
                    if f.file_type().is_ok_and(|t| t.is_dir()) { if depth < 4 { todo.push((f.path(), format!("{pre}{name}-"), depth + 1)); } continue; }
                    let id = format!("{pre}{name}");
                    if !id.ends_with(".desktop") || !have.insert(id.clone()) { continue; }
                    if let Ok(text) = std::fs::read_to_string(f.path()) { ix.add(&id, &f.path(), &text); }
                }
            }
        }
        ix
    }

    /// the apps a window (by its app id) can be, the best first
    fn homes(&mut self, id: &str) -> &[(u8, usize)] {
        let w = clean(id);
        if !self.seen.contains_key(&w) {
            let mut l: Vec<(u8, usize)> = Vec::new();
            if !w.is_empty() {
                l = self.names.get(&w).cloned().unwrap_or_default();
                if l.iter().any(|x| x.0 < WEAK) { l.retain(|x| x.0 < WEAK); }
                else {
                    let b = bare(&w);
                    for (k, less) in [(Some(b.as_str()), 0), (short(&w), 1)] {
                        for (how, n) in k.and_then(|k| self.names.get(k)).into_iter().flatten() { l.push(((*how).max(WEAK) + less, *n)); }
                    }
                }
                l.sort();
                let mut once = std::collections::HashSet::new();
                l.retain(|x| once.insert(x.1));
            }
            // (window names an app makes up as it goes don't pile up for good)
            if self.seen.len() > 2000 { self.seen.clear(); }
            self.seen.insert(w.clone(), l);
        }
        self.seen.get(&w).map_or(&[], |l| l)
    }

    /// how well window `win` fits `app` (a desktop file's name, or another window's app id); None: another's
    fn fits(&mut self, win: &str, app: &str) -> Option<u8> {
        let (w, a) = (clean(win), clean(app));
        if w.is_empty() || a.is_empty() { return None; }
        if w == a { return Some(0); }
        let a_home = self.homes(&a).first().copied();
        let l = self.homes(&w);
        // (`app` has its file: the window is its own, or it isn't)
        if let Some((0, f)) = a_home { return l.iter().find(|x| x.1 == f).map(|x| x.0); }
        match (l.first(), a_home) {
            (Some(x), Some(y)) => (x.1 == y.1).then_some(x.0.max(y.0)),
            // (neither has a file: by their names, one the end of the other)
            (None, None) => (w.ends_with(&format!(".{a}")) || a.ends_with(&format!(".{w}"))).then_some(9),
            _ => None,
        }
    }

    /// every name a window of `app` can have, less those another app has a better claim to; with the
    /// ones of the windows open now that are its own (small letters all)
    fn calls_of(&mut self, app: &str, open: &[String]) -> Vec<String> {
        let mut out = vec![clean(app)];
        let home = self.homes(app).first().map(|x| x.1);
        if let Some(n) = home {
            for c in self.calls[n].clone() { if !out.contains(&c) && self.homes(&c).first().map(|x| x.1) == Some(n) { out.push(c); } }
        }
        for o in open {
            let low = o.trim().to_lowercase();
            if low.is_empty() || out.contains(&low) { continue; }
            if home.is_some() && self.homes(o).first().map(|x| x.1) == home { out.push(low); }
        }
        out.retain(|x| !x.is_empty());
        out
    }

    /// which of these pinned apps the window goes to: the one it fits best
    fn owner(&mut self, win: &str, pins: &[String]) -> Option<usize> {
        (0..pins.len()).filter_map(|i| Some((self.fits(win, &pins[i])?, i))).min().map(|x| x.1)
    }

    fn same(&mut self, win: &str, app: &str, pins: &[String]) -> bool {
        let a = clean(app);
        match pins.iter().position(|p| clean(p) == a) { Some(i) => self.owner(win, pins) == Some(i), None => self.fits(win, app).is_some() }
    }
}

fn changed(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).and_then(|m| m.modified()).ok() }

static INDEX: Mutex<Option<Index>> = Mutex::new(None);
static PINS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// the apps as they are now: read again once a folder of theirs has changed (looked at every 5 s at most)
fn with<T>(f: impl FnOnce(&mut Index) -> T) -> T {
    let mut g = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let due = g.as_ref().is_none_or(|ix| ix.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) && ix.folders.iter().any(|(p, t)| changed(p) != *t));
    if due { *g = Some(Index::read(&crate::launcher::dirs())); }
    let ix = g.get_or_insert_with(Index::default);
    if due || ix.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) { ix.looked = Some(Instant::now()); }
    f(ix)
}

/// the dock's pinned apps, told whenever they change: a window two of them could have goes to the
/// one it fits best
pub fn pins(ids: Vec<String>) { *PINS.lock().unwrap_or_else(|e| e.into_inner()) = ids; }

/// whether window `win` (its app id) is one of `app`'s (as the dock knows it: a pinned app, or an
/// open window's own app id)
pub fn same(win: &str, app: &str) -> bool {
    let p = PINS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    with(|ix| ix.same(win, app, &p))
}

/// every name (app id or class, in small letters) a window of `app` can have: for a rule in a
/// desktop's config, which knows windows by their names alone. `open`: the windows' there are now
pub fn calls(app: &str, open: &[String]) -> Vec<String> { with(|ix| ix.calls_of(app, open)) }

/// the pinned app an app or a window goes under
pub fn pin_of(id: &str) -> Option<String> {
    let p = PINS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    with(|ix| ix.owner(id, &p)).map(|i| p[i].clone())
}

/// the desktop file of an app or a window
pub fn file(id: &str) -> Option<File> { with(|ix| ix.homes(id).first().copied().map(|x| ix.files[x.1].clone())) }

/// its desktop file's name, or the id as it came: what the launcher's list has it under
pub fn home(id: &str) -> String { file(id).map(|f| f.id).unwrap_or_else(|| id.to_string()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn ix(files: &[(&str, &str)]) -> Index {
        let mut ix = Index::default();
        for (id, body) in files { ix.add(&format!("{id}.desktop"), Path::new("/x"), &format!("[Desktop Entry]\nType=Application\n{body}\n[Desktop Action new]\nExec=other\nStartupWMClass=wrong\n")); }
        ix
    }
    fn pins(l: &[&str]) -> Vec<String> { l.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn spotify_goes_to_its_pin_however_it_was_installed() {
        for (id, body) in [
            ("spotify", "Name=Spotify\nExec=spotify %U\nStartupWMClass=spotify"),
            ("com.spotify.Client", "Name=Spotify\nExec=/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=spotify --file-forwarding com.spotify.Client @@u %U @@"),
            ("spotify-launcher", "Name=Spotify (Launcher)\nExec=spotify-launcher --uri %u\nStartupWMClass=spotify"),
            ("spotify_spotify", "Name=Spotify\nX-SnapInstanceName=spotify\nExec=env BAMF_DESKTOP_FILE_HINT=/x /snap/bin/spotify %U"),
        ] {
            let mut ix = ix(&[("kitty", "Name=kitty\nExec=kitty"), (id, body)]);
            for win in ["Spotify", "spotify", id] {
                assert!(ix.same(win, id, &pins(&["kitty", id])), "{win} {id}");
                assert!(ix.same(win, &format!("{id}.desktop"), &pins(&[&format!("{id}.desktop")])), "{win} {id}.desktop");
                assert!(!ix.same(win, "kitty", &pins(&["kitty", id])), "{win}");
            }
        }
    }

    #[test]
    fn classes_electron_and_games() {
        let mut ix = ix(&[
            ("code-oss", "Name=Code - OSS\nExec=code-oss %F\nStartupWMClass=Code"),
            ("github-desktop", "Name=GitHub Desktop\nExec=/opt/gd/github-desktop %U"),
            ("steam", "Name=Steam\nExec=/usr/bin/steam %U"),
            ("Half-Life", "Name=Half-Life\nExec=steam steam://rungameid/70"),
            ("org.gnome.Nautilus", "Name=Files\nExec=nautilus --new-window %U"),
            ("htop", "Name=Htop\nExec=kitty -e htop"),
            ("appimagekit_1f-Foo", "Name=Foo Player\nExec=/home/u/Apps/Foo-1.2.3-x86_64.AppImage %U"),
            ("wineapp", "Name=Paint\nExec=env WINEPREFIX=/x wine paint.exe"),
        ]);
        let mut home = |w: &str| ix.homes(w).first().map(|x| x.1).map(|n| ix.files[n].id.clone());
        assert_eq!(home("Code").as_deref(), Some("code-oss"));
        assert_eq!(home("GitHub Desktop").as_deref(), Some("github-desktop"));
        assert_eq!(home("steam_app_70").as_deref(), Some("Half-Life"));
        assert_eq!(home("steam").as_deref(), Some("steam"));
        assert_eq!(home("steam_app_71"), None);
        assert_eq!(home("nautilus").as_deref(), Some("org.gnome.Nautilus"));
        assert_eq!(home("foo").as_deref(), Some("appimagekit_1f-Foo"));
        // (a terminal without a file of its own isn't the program htop's shortcut runs in it)
        assert_eq!(home("kitty"), None);
        assert_eq!(home("wine"), None);
        assert_eq!(home("wrong"), None);
        assert_eq!(home(""), None);
    }

    #[test]
    fn a_window_goes_to_one_pin_the_best() {
        let mut ix = ix(&[
            ("firefox", "Name=Firefox\nExec=firefox %u"),
            ("org.mozilla.firefox", "Name=Firefox\nExec=/usr/bin/flatpak run --command=firefox org.mozilla.firefox"),
            ("firefox-private", "Name=Private\nExec=firefox --private-window\nStartupWMClass=firefox"),
        ]);
        let p = pins(&["firefox-private", "firefox", "org.mozilla.firefox"]);
        assert_eq!(ix.owner("firefox", &p), Some(1));
        assert_eq!(ix.owner("org.mozilla.firefox", &p), Some(2));
        assert!(!ix.same("firefox", "firefox-private", &p));
        // (with only the private one pinned, its class says it's its own)
        assert!(ix.same("firefox", "firefox-private", &pins(&["firefox-private"])));
        // (the native one's windows aren't the Flatpak's)
        assert!(!ix.same("firefox", "org.mozilla.firefox", &pins(&["org.mozilla.firefox"])));
    }

    #[test]
    fn the_names_an_apps_windows_can_have() {
        let mut ix = ix(&[
            ("com.spotify.Client", "Name=Spotify\nExec=/usr/bin/flatpak run --command=spotify com.spotify.Client"),
            ("github-desktop", "Name=GitHub Desktop\nExec=/opt/gd/github-desktop %U"),
            ("code-oss", "Name=Code - OSS\nExec=code-oss %F\nStartupWMClass=Code"),
            ("firefox", "Name=Firefox\nExec=firefox %u"),
            ("firefox-private", "Name=Private\nExec=firefox --private-window"),
        ]);
        let has = |l: &[String], n: &str| l.iter().any(|x| x == n);
        let l = ix.calls_of("com.spotify.Client", &[]);
        assert!(has(&l, "com.spotify.client") && has(&l, "spotify"), "{l:?}");
        let l = ix.calls_of("github-desktop.desktop", &[]);
        assert!(has(&l, "github-desktop") && has(&l, "github desktop"), "{l:?}");
        assert!(has(&ix.calls_of("code-oss", &[]), "code"));
        // (firefox's windows are firefox's, not the private one's)
        assert!(!has(&ix.calls_of("firefox-private", &[]), "firefox"));
        // (an app without a file: its own name, and nobody else's windows)
        assert_eq!(ix.calls_of("mygame", &["Firefox".into(), "MyGame".into()]), ["mygame"]);
    }

    #[test]
    fn apps_without_a_file_match_by_their_names() {
        let mut ix = ix(&[("kitty", "Name=kitty\nExec=kitty")]);
        assert!(ix.fits("Foo", "foo").is_some());
        assert!(ix.fits("org.x.Foo", "foo").is_some());
        assert!(ix.fits("foo", "bar").is_none());
        assert!(ix.fits("", "").is_none());
        assert!(ix.fits("foo", "kitty").is_none());
    }

    #[test]
    fn programs_of_commands() {
        assert_eq!(program("env A=1 B=2 /usr/bin/foo-bin %U").as_deref(), Some("foo"));
        assert_eq!(program("/usr/bin/flatpak run com.x.Y"), None);
        assert_eq!(program("sh -c 'x'"), None);
        assert_eq!(program("\"/opt/My App/run-it\" %f").as_deref(), Some("run-it"));
        assert_eq!(program(""), None);
    }
}
