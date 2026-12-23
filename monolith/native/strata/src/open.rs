//! Opening things: with the app your desktop has for the type, with another one you pick, in a
//! terminal. Apps are read from their .desktop entries; a command line from one is split into
//! words the way the desktop entry spec says and never handed to a shell.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util;
use crate::i18n::{tr, trf};

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// its entry's file name: "org.gnome.Loupe.desktop"
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub terminal: bool,
    pub mimes: Vec<String>,
    pub shown: bool,
    /// where its entry is (%k)
    pub location: PathBuf,
    /// the folder it asks to be started in (Path=), if any
    pub dir: Option<PathBuf>,
}

fn parse(id: &str, text: &str) -> Option<App> {
    let mut inside = false;
    let (mut name, mut exec, mut icon, mut mimes, mut dir) = (None, None, String::new(), Vec::new(), None);
    let mut own = None;
    let (mut terminal, mut hidden, mut nodisplay, mut is_app) = (false, false, false, false);
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == "[Desktop Entry]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "Name" => name = Some(v.to_string()),
            // (its name in the language spoken, when it has one: "Name[es]=Visor de imágenes")
            _ if own.is_none() && !v.is_empty() && k.strip_prefix("Name[").and_then(|x| x.strip_suffix(']')).is_some_and(crate::i18n::speaks) => own = Some(v.to_string()),
            "Exec" => exec = Some(v.to_string()),
            "Icon" => icon = v.to_string(),
            "Path" if !v.is_empty() => dir = Some(PathBuf::from(v)), // (not words)
            "Type" => is_app = v == "Application",
            "Terminal" => terminal = v == "true",
            "Hidden" => hidden = v == "true",
            "NoDisplay" => nodisplay = v == "true",
            "MimeType" => mimes = v.split(';').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect(),
            _ => {}
        }
    }
    if !is_app || hidden {
        return None;
    }
    Some(App { id: id.to_string(), name: own.or(name)?, exec: exec?, icon, terminal, mimes, shown: !nodisplay, location: PathBuf::new(), dir })
}

/// every app installed (yours shadow the system's of the same name). Read again when an app is
/// put in or taken out (its folders changed): the first list stayed for as long as Strata ran
/// (#611). (An app's entry is kept for good once read: menus hold on to it. Only one of each,
/// though: every change kept a whole new list beside the old ones (#58))
pub fn apps() -> &'static [&'static App] {
    use std::sync::Mutex;
    type Stamp = Vec<Option<std::time::SystemTime>>;
    static NOW: Mutex<Option<(Stamp, std::time::Instant, &'static [&'static App])>> = Mutex::new(None);
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let dirs: Vec<PathBuf> = util::data_dirs().into_iter().map(|d| d.join("applications")).collect();
    // (looked at again at most every two seconds)
    if let Some((stamp, at, list)) = now.as_mut() {
        if at.elapsed() < std::time::Duration::from_secs(2) {
            return list;
        }
        *at = std::time::Instant::now();
        let fresh = stamps(&dirs);
        if fresh == *stamp {
            return list;
        }
    }
    let stamp = stamps(&dirs);
    let list = kept_once(read_apps(&dirs));
    *now = Some((stamp, std::time::Instant::now(), list));
    list
}

/// a list of apps, each one the entry kept before when nothing of it changed (only what is new
/// or changed is kept anew, and the short list of where they are)
fn kept_once(apps: Vec<App>) -> &'static [&'static App] {
    static KEPT: std::sync::Mutex<Vec<&'static App>> = std::sync::Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let list: Vec<&'static App> = apps
        .into_iter()
        .map(|a| match kept.iter().find(|k| ***k == a) {
            Some(k) => *k,
            None => {
                let k: &'static App = Box::leak(Box::new(a));
                kept.push(k);
                k
            }
        })
        .collect();
    Box::leak(list.into_boxed_slice())
}

/// when each apps folder (and the folders in it) last had an entry put in or taken out
fn stamps(dirs: &[PathBuf]) -> Vec<Option<std::time::SystemTime>> {
    let mut v = Vec::new();
    for d in dirs {
        v.push(std::fs::metadata(d).and_then(|m| m.modified()).ok());
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
                v.push(e.metadata().and_then(|m| m.modified()).ok());
            }
        }
    }
    v
}

fn read_apps(dirs: &[PathBuf]) -> Vec<App> {
    let mut out: Vec<App> = Vec::new();
    // (every id seen, a hidden one too: yours with Hidden=true hides the system's of that id;
    // it was let through again (#612))
    let mut seen = std::collections::HashSet::new();
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<App>, seen: &mut std::collections::HashSet<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                walk(&p, &format!("{prefix}{name}-"), out, seen);
            } else if name.ends_with(".desktop") {
                let id = format!("{prefix}{name}");
                if !seen.insert(id.clone()) {
                    continue;
                }
                if let Some(mut a) = std::fs::read_to_string(&p).ok().and_then(|t| parse(&id, &t)) {
                    a.location = p.clone();
                    out.push(a);
                }
            }
        }
    }
    for d in dirs {
        walk(d, "", &mut out, &mut seen);
    }
    out.sort_by(|a, b| util::natural_cmp(&a.name, &b.name));
    out
}

/// the apps an ini list names for a type, in its order: `under` its group's heading
fn named(text: &str, under: &str, mime: &str) -> Vec<String> {
    let mut inside = false;
    let mut v: Vec<String> = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == under;
        } else if let Some((_, ids)) = l.split_once('=').filter(|(k, _)| inside && k.trim() == mime) {
            v.extend(ids.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from));
        }
    }
    v
}

fn app_of(id: &str) -> Option<&'static App> {
    apps().iter().copied().find(|a| a.id == id)
}

/// the app chosen for a type (mimeapps.list: yours, then the system's; in each place the one of
/// this desktop alone, "kde-mimeapps.list", before the one for all)
pub fn default_for(mime: &str) -> Option<&'static App> {
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|d| !d.is_empty() && !d.contains('/')).map(str::to_lowercase).collect();
    let mut files = Vec::new();
    let mut both = |dir: PathBuf| {
        files.extend(desktops.iter().map(|d| dir.join(format!("{d}-mimeapps.list")))); // (not words)
        files.push(dir.join("mimeapps.list"));
    };
    both(util::config_dir());
    for d in util::data_dirs() {
        both(d.join("applications"));
    }
    files.extend(util::data_dirs().into_iter().map(|d| d.join("applications/defaults.list")));
    files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).find_map(|t| named(&t, "[Default Applications]", mime).iter().find_map(|id| app_of(id)))
}

/// the app a double-click opens a type with: the one chosen for it, else one that says it opens it
/// (in the desktop's own order), else the same for the kind it is made of (a .docx is a zip, a .md
/// is text). None: no app is known, and which one is asked.
/// (Looked up here by the type the choice is saved under. xdg-open works the type out by what is in
/// the file: a .docx was a zip to it and a .md plain text, so an app chosen for those was never used)
pub fn opener(mime: &str) -> Option<&'static App> {
    let mut types = vec![mime.to_string()];
    let mut i = 0;
    while i < types.len() && types.len() < 24 {
        for m in crate::mime::db().made_of(&types[i]) {
            if m != "application/octet-stream" && !types.contains(&m) {
                types.push(m);
            }
        }
        i += 1;
    }
    types.iter().find_map(|m| {
        let listed = || util::data_dirs().iter().filter_map(|d| std::fs::read_to_string(d.join("applications/mimeinfo.cache")).ok()).find_map(|t| named(&t, "[MIME Cache]", m).iter().find_map(|id| app_of(id)));
        default_for(m).or_else(listed).or_else(|| apps().iter().copied().find(|a| a.mimes.iter().any(|x| x == m)))
    })
}

/// a file's type: by its name, else text when that is what is in it, else any data
pub fn type_of(path: &Path, by_name: &str) -> String {
    if !by_name.is_empty() {
        return by_name.into();
    }
    // (a file only: a pipe would be waited on for ever)
    let head = || {
        use std::io::Read;
        std::fs::metadata(path).ok().filter(|m| m.is_file() && m.len() > 0)?;
        let mut v = Vec::new();
        std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut v).ok()?;
        Some(v)
    };
    let text = head().is_some_and(|v| {
        !v.contains(&0)
            && match std::str::from_utf8(&v) {
                Ok(_) => true,
                // (a letter cut in two by the end of what was read)
                Err(e) => e.error_len().is_none(),
            }
    });
    if text { "text/plain" } else { "application/octet-stream" }.into()
}

/// a type as it is said: the database's words, else the ending of the files it is about
pub fn said(mime: &str, files: &[PathBuf]) -> String {
    if mime == "application/octet-stream" {
        return tr("files of an unknown type").into();
    }
    let name = files.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    crate::mime::db().describe(mime, &name)
}

/// the apps that say they open a type: the chosen one first
pub fn apps_for(mime: &str) -> Vec<&'static App> {
    let mut v: Vec<&'static App> = Vec::new();
    if let Some(d) = default_for(mime) {
        v.push(d);
    }
    let general = if mime.starts_with("text/") { "text/plain" } else { "" };
    for a in apps() {
        if (a.mimes.iter().any(|m| m == mime) || (!general.is_empty() && a.mimes.iter().any(|m| m == general))) && !v.iter().any(|x| x.id == a.id) {
            v.push(a);
        }
    }
    v
}

/// an Exec line as words, the files put where it asks for them (%f %F %u %U), or at the end
pub fn exec_argv(exec: &str, files: &[PathBuf]) -> Vec<String> {
    exec_argv_of(exec, files, None)
}

/// …with its app's name (%c), icon (%i) and entry (%k) put in too: dropped, a launcher's
/// "--name %c %F" took the first file for the name (#616)
fn exec_argv_of(exec: &str, files: &[PathBuf], app: Option<&App>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut cur, mut quoted, mut any, mut placed) = (String::new(), false, false, false);
    let mut chars = exec.chars().peekable();
    let flush = |out: &mut Vec<String>, cur: &mut String, any: &mut bool| {
        if *any || !cur.is_empty() {
            out.push(std::mem::take(cur));
        }
        *any = false;
    };
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quoted => flush(&mut out, &mut cur, &mut any),
            '%' => match chars.next() {
                Some('%') => cur.push('%'),
                // (inside a quoted word, as `sh -c "tool %f"` has it: the name shell-quoted, as GLib
                // does. Put in as it is, "a;curl evil|sh;.txt" ran what came after the ";")
                // (%u and %U are addresses, file:///…: an app that takes only those turned a plain
                // path away (#615))
                Some(k @ ('f' | 'u')) => {
                    placed = true;
                    if let Some(f) = files.first() {
                        let f = if k == 'u' { util::uri_of(f) } else { f.to_string_lossy().into_owned() };
                        cur.push_str(&if quoted { util::shell_quote(&f) } else { f });
                    }
                }
                Some(k @ ('F' | 'U')) if quoted => {
                    placed = true;
                    cur.push_str(&files.iter().map(|f| util::shell_quote(&if k == 'U' { util::uri_of(f) } else { f.to_string_lossy().into_owned() })).collect::<Vec<_>>().join(" "));
                }
                Some(k @ ('F' | 'U')) => {
                    placed = true;
                    flush(&mut out, &mut cur, &mut any);
                    out.extend(files.iter().map(|f| if k == 'U' { util::uri_of(f) } else { f.to_string_lossy().into_owned() }));
                }
                Some('c') => {
                    if let Some(a) = app {
                        cur.push_str(&if quoted { util::shell_quote(&a.name) } else { a.name.clone() });
                        any = true;
                    }
                }
                Some('k') => {
                    if let Some(a) = app.filter(|a| !a.location.as_os_str().is_empty()) {
                        let l = a.location.to_string_lossy();
                        cur.push_str(&if quoted { util::shell_quote(&l) } else { l.into_owned() });
                        any = true;
                    }
                }
                Some('i') if !quoted => {
                    if let Some(a) = app.filter(|a| !a.icon.is_empty()) {
                        flush(&mut out, &mut cur, &mut any);
                        out.push("--icon".into());
                        out.push(a.icon.clone());
                    }
                }
                Some(_) => {}
                None => cur.push('%'),
            },
            c => cur.push(c),
        }
    }
    flush(&mut out, &mut cur, &mut any);
    out.retain(|a| !a.is_empty());
    if !placed {
        out.extend(files.iter().map(|f| f.to_string_lossy().into_owned()));
    }
    out
}

/// the terminal to use, as words: Monolith's (Settings → Search), $TERMINAL, else one that is installed
pub fn terminal_argv() -> Vec<String> {
    let monolith = std::fs::read_to_string(util::monolith_settings()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|j| j["search"]["terminal"].as_str().map(String::from)).filter(|s| !s.trim().is_empty());
    let named = monolith.or_else(|| std::env::var("TERMINAL").ok().filter(|s| !s.trim().is_empty()));
    if let Some(v) = named.map(|t| exec_argv(&t, &[])).filter(|v| v.first().is_some_and(|c| util::has(c))) {
        // (words after the program are how it runs a command: "kitty -e"; not wanted for a bare terminal)
        return vec![v[0].clone()];
    }
    ["kitty", "foot", "alacritty", "ghostty", "wezterm", "konsole", "gnome-terminal", "ptyxis", "xfce4-terminal", "xterm"].iter().find(|t| util::has(t)).map(|t| vec![t.to_string()]).unwrap_or_default()
}

pub fn terminal_here(dir: &Path) -> Result<(), String> {
    let argv = terminal_argv();
    let Some(prog) = argv.first() else { return Err(tr("No terminal app was found").into()) };
    let mut c = Command::new(prog);
    c.args(&argv[1..]).current_dir(dir);
    util::spawn_detached(&mut c).map_err(|e| trf("Couldn't start {}: {}", &[&prog, &e]))
}

/// a terminal that shows this command and runs it once Enter is pressed there: nothing is installed
/// before you've seen what does it, and a password is asked for by the command itself (#82)
pub fn terminal_ask(command: &str) -> Result<(), String> {
    let argv = terminal_argv();
    let Some(prog) = argv.first() else { return Err(tr("No terminal app was found").into()) };
    let mut c = Command::new(prog);
    c.args(&argv[1..]).args(runs(prog)).args(["sh", "-c", ASKED, "sh", command, tr("This installs rar, RARLAB's program:"), tr("Press Enter to run it, or close this window to leave it."), tr("Press Enter to close this window.")]).current_dir(util::home());
    util::spawn_detached(&mut c).map_err(|e| trf("Couldn't start {}: {}", &[&prog, &e]))
}

const ASKED: &str = r#"printf '%s\n\n    %s\n\n%s ' "$2" "$1" "$3"; read -r _ || exit 0; sh -c "$1"; printf '\n%s ' "$4"; read -r _"#;

/// how each terminal is given a command to run
fn runs(prog: &str) -> &'static [&'static str] {
    match prog.rsplit('/').next().unwrap_or(prog) {
        "kitty" | "foot" | "footclient" | "xdg-terminal-exec" => &[],
        "wezterm" => &["start", "--"],
        "gnome-terminal" | "ptyxis" | "kgx" => &["--"],
        "xfce4-terminal" => &["-x"],
        _ => &["-e"],
    }
}

/// the token the apps started next are given: the desktop's word that your click or key here opened
/// them, so that one that runs already may come forward with the file
static TOKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// `f` starts apps, each given this token
pub fn with_token<T>(token: Option<String>, f: impl FnOnce() -> T) -> T {
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = token;
    let r = f();
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    r
}

/// started, with the token. (None: Strata's own, from when it was started, isn't passed on)
pub fn start(c: &mut Command) -> std::io::Result<()> {
    match TOKEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(t) => c.env("XDG_ACTIVATION_TOKEN", t).env("DESKTOP_STARTUP_ID", t),
        None => c.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID"),
    };
    util::spawn_detached(c)
}

/// opened with the app the desktop has for it
pub fn open(path: &Path) -> Result<(), String> {
    let prog = ["xdg-open", "gio"].into_iter().find(|p| util::has(p)).ok_or(tr("Opening files needs xdg-open"))?;
    let mut c = Command::new(prog);
    if prog == "gio" {
        c.arg("open");
    }
    c.arg(path).current_dir(path.parent().unwrap_or(Path::new("/")));
    start(&mut c).map_err(|e| trf("Couldn't open it: {}", &[&e]))
}

/// an Exec line that takes one file at a time (%f, %u and no %F, %U): several files start it once
/// for each, as the desktop does; it showed only the first one (#136)
fn one_at_a_time(exec: &str) -> bool {
    let has = |c: &str| exec.contains(c);
    (has("%f") || has("%u")) && !has("%F") && !has("%U")
}

/// how many of the files (from the first on) the app was started with, and why it stopped there
/// when it did: all of them, or as many as started before one failed. Only the error came back,
/// so the ones already handed over were left out of Recent (#989)
pub fn open_with(app: &App, files: &[PathBuf]) -> (usize, Option<String>) {
    each_or_all(files, one_at_a_time(&app.exec), |some| open_with_one(app, some))
}

/// `start` given the files one at a time, or all at once: how many it took before it failed
fn each_or_all(files: &[PathBuf], one_each: bool, mut start: impl FnMut(&[PathBuf]) -> Result<(), String>) -> (usize, Option<String>) {
    if files.len() > 1 && one_each {
        for (n, f) in files.iter().enumerate() {
            if let Err(e) = start(std::slice::from_ref(f)) {
                return (n, Some(e));
            }
        }
        return (files.len(), None);
    }
    match start(files) {
        Ok(()) => (files.len(), None),
        Err(e) => (0, Some(e)),
    }
}

/// what to say when opening several files: nothing when all were opened; else why some weren't
/// (`failed` of those tried couldn't be started, with the first one's reason; `left` weren't
/// tried, so as not to open too many at once). Whether it is an error comes with it
pub fn opened_text(started: usize, failed: usize, left: usize, why: Option<&str>) -> Option<(String, bool)> {
    let total = started + failed + left;
    let why = why.unwrap_or(tr("Couldn't open it"));
    match (failed, left) {
        (0, 0) => None,
        (0, _) => Some((trf("Opened {} of the {} files: the other {} weren't, so as not to open too many at once. Select them and open them next", &[&started, &total, &left]), false)),
        // (none opened: the reason alone, as for one file)
        (_, 0) if started == 0 => Some((why.to_string(), true)),
        (_, 0) => Some((trf("Opened {} of the {} files: the other {} couldn't be opened ({})", &[&started, &total, &failed, &why]), true)),
        _ => Some((trf("Opened {} of the {} files: {} couldn't be opened ({}), and the other {} weren't tried, so as not to open too many at once. Select them and open them next", &[&started, &total, &failed, &why, &left]), true)),
    }
}

fn open_with_one(app: &App, files: &[PathBuf]) -> Result<(), String> {
    let mut argv = exec_argv_of(&app.exec, files, Some(app));
    if app.terminal {
        let mut t = terminal_argv();
        if t.is_empty() {
            return Err(tr("No terminal app was found").into());
        }
        t.push("-e".into());
        t.extend(argv);
        argv = t;
    }
    let Some(prog) = argv.first() else { return Err(trf("{} has no command", &[&app.name])) };
    let mut c = Command::new(prog);
    c.args(&argv[1..]);
    // (the folder its entry asks for, else the first file's: it was always the file's, and an
    // app that loads its own files from there failed (#716))
    if let Some(d) = app.dir.as_deref().filter(|d| d.is_dir()).or_else(|| files.first().and_then(|f| f.parent())) {
        c.current_dir(d);
    }
    start(&mut c).map_err(|e| trf("Couldn't start {}: {}", &[&app.name, &e]))
}

/// a program run as it is (an AppImage, a script that can run)
/// a file that can be run (its run bit set)
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn run(path: &Path) -> Result<(), String> {
    let mut c = Command::new(path);
    c.current_dir(path.parent().unwrap_or(Path::new("/")));
    start(&mut c).map_err(|e| trf("Couldn't run it: {}", &[&e]))
}

/// this app from now on for a type
pub fn set_default(app: &App, mime: &str) -> Result<(), String> {
    // (the window waits here: not for ever)
    let _ = crate::util::status_within(Command::new("xdg-mime").args(["default", &app.id, mime]), std::time::Duration::from_secs(5));
    if default_for(mime).is_some_and(|a| a.id == app.id) {
        return Ok(());
    }
    // (no xdg-mime here, or it wrote where the choice isn't read from: written by Strata itself)
    let f = util::config_dir().join("mimeapps.list");
    // (a list that is a link, into a folder of dotfiles: what it points at is written, not the link)
    let f = std::fs::canonicalize(&f).unwrap_or(f);
    util::edit_file(&f, |t| Ok(Some(with_default(&t, &app.id, mime))))?;
    if default_for(mime).is_some_and(|a| a.id == app.id) { Ok(()) } else { Err(tr("Couldn't make it the default").into()) }
}

/// a mimeapps.list with this app chosen for a type, all else in it as it was
fn with_default(text: &str, id: &str, mime: &str) -> String {
    let line = format!("{mime}={id}");
    let mut out: Vec<String> = Vec::new();
    let (mut inside, mut done) = (false, false);
    for l in text.lines() {
        if l.trim().starts_with('[') {
            inside = l.trim() == "[Default Applications]";
            out.push(l.into());
            if inside && !done {
                out.push(line.clone());
                done = true;
            }
        } else if !(inside && l.split_once('=').is_some_and(|(k, _)| k.trim() == mime)) {
            out.push(l.into());
        }
    }
    if !done {
        if out.last().is_some_and(|l| !l.is_empty()) {
            out.push(String::new());
        }
        out.extend(["[Default Applications]".to_string(), line]);
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    /// an app's entry is kept once, however often the list is read again (#58)
    #[test]
    fn the_same_app_is_kept_once() {
        let app = |name: &str| App { id: format!("{name}.desktop"), name: name.into(), exec: name.into(), icon: String::new(), terminal: false, mimes: Vec::new(), shown: true, location: PathBuf::new(), dir: None };
        let a = kept_once(vec![app("kept-once-a"), app("kept-once-b")]);
        let b = kept_once(vec![app("kept-once-a"), app("kept-once-b"), app("kept-once-c")]);
        assert!(std::ptr::eq(a[0], b[0]) && std::ptr::eq(a[1], b[1]));
        assert_eq!(b.len(), 3);
        let mut changed = app("kept-once-a");
        changed.exec = "other".into();
        let c = kept_once(vec![changed]);
        assert!(!std::ptr::eq(a[0], c[0]) && c[0].exec == "other");
    }

    use super::*;

    /// an app chosen for a type is written among the others, in place of the one before
    #[test]
    fn a_choice_is_written_into_the_list() {
        assert_eq!(with_default("", "a.desktop", "text/x"), "[Default Applications]\ntext/x=a.desktop\n");
        let was = "[Added Associations]\ntext/x=b.desktop;\n\n[Default Applications]\ntext/y=y.desktop\ntext/x=b.desktop\n";
        let now = with_default(was, "a.desktop", "text/x");
        assert_eq!(now, "[Added Associations]\ntext/x=b.desktop;\n\n[Default Applications]\ntext/x=a.desktop\ntext/y=y.desktop\n");
        assert_eq!(named(&now, "[Default Applications]", "text/x"), ["a.desktop"]);
        assert_eq!(named(&now, "[Default Applications]", "text/z"), Vec::<String>::new());
        assert_eq!(with_default("[Added Associations]\nq=r\n", "a.desktop", "t"), "[Added Associations]\nq=r\n\n[Default Applications]\nt=a.desktop\n");
    }

    /// a file whose name says nothing is text when text is in it
    #[test]
    fn what_is_in_a_nameless_file_says_its_type() {
        let d = std::env::temp_dir().join(format!("strata-type-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = |n: &str, b: &[u8]| {
            std::fs::write(d.join(n), b).unwrap();
            d.join(n)
        };
        assert_eq!(type_of(&f("a", "héllo\n".as_bytes()), ""), "text/plain");
        assert_eq!(type_of(&f("b", &[1, 0, 2]), ""), "application/octet-stream");
        assert_eq!(type_of(&f("c", &[0xff, 0xfe, 0x41]), ""), "application/octet-stream");
        assert_eq!(type_of(&f("d", &[1, 0, 2]), "image/png"), "image/png");
        let mut cut = "é".repeat(3000).into_bytes();
        cut.insert(0, b'a');
        assert_eq!(type_of(&f("e", &cut), ""), "text/plain", "a letter cut in two");
        assert_eq!(type_of(&d.join("none"), ""), "application/octet-stream");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// an app started once for each file: the ones it took before one failed are said, not
    /// lost with the error (#989)
    #[test]
    fn the_files_started_before_a_failure_are_counted() {
        let files = [PathBuf::from("/x/a"), PathBuf::from("/x/b"), PathBuf::from("/x/c")];
        let mut seen = Vec::new();
        let r = each_or_all(&files, true, |some| {
            seen.push(some.to_vec());
            if some[0] == Path::new("/x/c") { Err("no".to_string()) } else { Ok(()) }
        });
        assert_eq!(r, (2, Some("no".to_string())));
        assert_eq!(seen.len(), 3, "one at a time");
        assert_eq!(each_or_all(&files, true, |_| Ok(())), (3, None));
        // (all at once: all or none)
        assert_eq!(each_or_all(&files, false, |some| if some.len() == 3 { Ok(()) } else { Err("split".into()) }), (3, None));
        assert_eq!(each_or_all(&files, false, |_| Err("no".into())), (0, Some("no".to_string())));
    }

    /// only files that were started are counted as opened (#988)
    #[test]
    fn what_is_said_counts_only_files_that_opened() {
        assert_eq!(opened_text(3, 0, 0, None), None);
        assert_eq!(opened_text(0, 1, 0, Some("Opening files needs xdg-open")), Some(("Opening files needs xdg-open".to_string(), true)));
        assert_eq!(opened_text(0, 20, 5, Some("why")).unwrap().0, "Opened 0 of the 25 files: 20 couldn't be opened (why), and the other 5 weren't tried, so as not to open too many at once. Select them and open them next");
        assert_eq!(opened_text(18, 2, 0, Some("why")), Some(("Opened 18 of the 20 files: the other 2 couldn't be opened (why)".to_string(), true)));
        let (said, error) = opened_text(20, 0, 5, None).unwrap();
        assert!(said.starts_with("Opened 20 of the 25 files: the other 5 weren't") && !error, "{said}");
    }

    #[test]
    fn command_lines_become_words_never_a_shell() {
        let f = [PathBuf::from("/tmp/My File; rm -rf $HOME.txt"), PathBuf::from("/tmp/b")];
        assert_eq!(exec_argv("gimp %F", &f), ["gimp", "/tmp/My File; rm -rf $HOME.txt", "/tmp/b"]);
        // (%U: addresses (#615))
        assert_eq!(exec_argv("gimp %U", &f), ["gimp", "file:///tmp/My%20File%3B%20rm%20-rf%20%24HOME.txt", "file:///tmp/b"]);
        // (the app's name, icon and entry put in where it asks (#616))
        let app = App { id: "x.desktop".into(), name: "My App".into(), exec: String::new(), icon: "my-icon".into(), terminal: false, mimes: Vec::new(), shown: true, location: PathBuf::from("/usr/share/applications/x.desktop"), dir: None };
        assert_eq!(exec_argv_of("run --name %c %i -k %k %F", &f[1..], Some(&app)), ["run", "--name", "My App", "--icon", "my-icon", "-k", "/usr/share/applications/x.desktop", "/tmp/b"]);
        assert_eq!(exec_argv("mpv --player-operation-mode=pseudo-gui -- %f", &f), ["mpv", "--player-operation-mode=pseudo-gui", "--", "/tmp/My File; rm -rf $HOME.txt"]);
        assert_eq!(exec_argv("\"/opt/My App/run\" --name \"a b\" %i %c", &f[..1]), ["/opt/My App/run", "--name", "a b", "/tmp/My File; rm -rf $HOME.txt"]);
        assert_eq!(exec_argv("app --pct=100%% %F", &f[1..]), ["app", "--pct=100%", "/tmp/b"]);
        assert_eq!(exec_argv("plain", &[]), ["plain"]);
        // (a shell command in one quoted word: the name in it quoted for that shell)
        assert_eq!(exec_argv("sh -c \"tool %f\"", &f[..1]), ["sh", "-c", "tool '/tmp/My File; rm -rf $HOME.txt'"]);
        assert_eq!(exec_argv("sh -c \"tool %F\"", &f), ["sh", "-c", "tool '/tmp/My File; rm -rf $HOME.txt' '/tmp/b'"]);
    }

    /// yours with Hidden=true hides the system's of that id (#612)
    /// an app is told of your click (the token), and only the one it was asked for
    #[test]
    fn started_apps_get_the_token() {
        let d = std::env::temp_dir().join(format!("strata-token-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let said = |name: &str, token: Option<&str>| {
            let f = d.join(name);
            let mut c = Command::new("sh");
            // (Strata's own, from when it was started, isn't handed on)
            c.env("XDG_ACTIVATION_TOKEN", "old").arg("-c").arg("echo \"[$XDG_ACTIVATION_TOKEN$DESKTOP_STARTUP_ID]\" > \"$0.part\"; mv \"$0.part\" \"$0\"").arg(&f);
            with_token(token.map(String::from), || start(&mut c)).unwrap();
            for _ in 0..200 {
                if let Ok(t) = std::fs::read_to_string(&f) {
                    return t.trim().to_string();
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            String::new()
        };
        assert_eq!(said("a", Some("t1")), "[t1t1]");
        assert_eq!(said("b", None), "[]");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_hidden_entry_of_yours_hides_the_systems() {
        let d = std::env::temp_dir().join(format!("strata-apps-{}", std::process::id()));
        let (mine, sys) = (d.join("mine"), d.join("sys"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::write(mine.join("ed.desktop"), "[Desktop Entry]\nType=Application\nName=Ed\nExec=ed\nHidden=true\n").unwrap();
        std::fs::write(sys.join("ed.desktop"), "[Desktop Entry]\nType=Application\nName=Ed\nExec=ed\n").unwrap();
        std::fs::write(sys.join("vi.desktop"), "[Desktop Entry]\nType=Application\nName=Vi\nExec=vi %F\n").unwrap();
        let apps = read_apps(&[mine, sys.clone()]);
        assert_eq!(apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["vi.desktop"]);
        assert_eq!(apps[0].location, sys.join("vi.desktop"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn entries_are_read() {
        let a = parse("x.desktop", "[Desktop Entry]\nType=Application\nName=Viewer\nExec=viewer %f\nIcon=viewer\nMimeType=image/png;image/jpeg;\n[Desktop Action New]\nName=Other\nExec=other\n").unwrap();
        assert_eq!((a.name.as_str(), a.exec.as_str()), ("Viewer", "viewer %f"));
        assert_eq!(a.mimes, ["image/png", "image/jpeg"]);
        // (its names in other languages aren't used when English is spoken, as in the tests)
        assert_eq!(parse("x.desktop", "[Desktop Entry]\nType=Application\nName[es]=Visor\nName=Viewer\nExec=x\n").unwrap().name, "Viewer");
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Application\nName=Gone\nExec=x\nHidden=true\n").is_none());
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Link\nName=L\nURL=x\n").is_none());
    }
}
