//! Strata as the desktop's file chooser: org.freedesktop.impl.portal.FileChooser, the backend
//! xdg-desktop-portal asks when an app wants a file opened or saved ("Open photo…"). Each request
//! opens a Strata window in picking mode (its views, previews, zoom and settings, as always),
//! with the app's filters, its title and its button; what is picked goes back to the app. The
//! name is served by `strata --portal` (D-Bus starts it), which goes away when quiet (#116).
//!
//! An app's question is never lost: a Strata that doesn't open, or falls over while picking, and
//! the GTK file chooser is asked the same thing instead. What an app (or the website in it) says
//! is only text here: a suggested name is one plain name in the folder you are shown, with
//! nothing hidden in it, and Strata itself writes nothing: it only answers where.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::util;
use crate::i18n::tr;

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.strata";
const QUIET: u64 = 300;
/// the picker asked when Strata's own can't be shown
const SPARE: &str = "org.freedesktop.impl.portal.desktop.gtk";
const AT: &str = "/org/freedesktop/portal/desktop";
/// how long Strata's window may take to be there
const OPENS: Duration = Duration::from_secs(12);

/// one filter as the portal has them: its name, and its rules (0: a glob like "*.jpg", 1: a
/// mime type like "image/png" or "image/*")
pub type Filter = (String, Vec<(u32, String)>);

/// a question of the app's own, shown beside the picking ("Encoding", "Open read-only"): its id, its
/// label, its answers (id, label; none of them: a tick, "true" or "false"), and the one on at first
pub type Choice = (String, String, Vec<(String, String)>, String);

/// the name people know an app by, from its desktop id
pub fn app_name(id: &str) -> Option<String> {
    if id.is_empty() || id.contains('/') {
        return None;
    }
    util::data_dirs().iter().find_map(|d| {
        let text = std::fs::read_to_string(d.join("applications").join(format!("{id}.desktop"))).ok()?;
        text.lines().find_map(|l| l.strip_prefix("Name=")).map(|n| plain(n, 60)).filter(|n| !n.is_empty())
    })
}

/// what an app asked for, passed to the picking window
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub title: String,
    /// the button's word ("Open", "Save", the app's own)
    pub accept: String,
    pub multiple: bool,
    /// folders picked, not files
    pub directory: bool,
    /// a name given to save under (in the folder shown)
    pub save: bool,
    pub name: String,
    pub folder: Option<PathBuf>,
    pub filters: Vec<Filter>,
    /// the filter on at first
    pub current: Option<usize>,
    pub choices: Vec<Choice>,
    /// where the answer is written
    pub answer: PathBuf,
    /// the app that asks (its desktop id, when the portal knows it), and its window's handle
    pub app: String,
    pub parent: String,
}

/// text from another app made one plain line: nothing that can't be seen (control characters,
/// the marks that turn writing around: "photo\u{202e}gpj.exe" reads as "photoexe.jpg")
pub fn plain(s: &str, most: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{061c}');
    s.chars().filter(|c| !hidden(*c)).take(most).collect::<String>().trim().to_string()
}

/// the name an app suggests to save under: one name (never a path), that fits a file system
pub fn safe_name(s: &str) -> String {
    let n = plain(s.rsplit('/').next().unwrap_or(""), 4000);
    if n == "." || n == ".." {
        return String::new();
    }
    if n.len() <= 255 {
        return n;
    }
    // (too long: shortened in front of its ending, which says what it is)
    let (stem, ext) = util::split_ext(&n);
    let ext = if ext.len() > 20 { "" } else { ext };
    let mut end = 255 - ext.len() - 1;
    end = end.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    if ext.is_empty() { stem[..end].to_string() } else { format!("{}.{ext}", &stem[..end]) }
}

/// a name whose file runs something when it is opened
pub fn runs(name: &str) -> bool {
    const ENDS: [&str; 20] = ["desktop", "appimage", "sh", "bash", "run", "bin", "exe", "msi", "bat", "cmd", "ps1", "vbs", "scr", "com", "jar", "deb", "rpm", "apk", "flatpakref", "py"];
    name.rsplit_once('.').is_some_and(|(_, e)| ENDS.contains(&e.trim().to_ascii_lowercase().as_str()))
}

/// where several files go in one folder: each a name that is free there and among them
pub fn free_places(folder: &Path, names: &[String]) -> Vec<PathBuf> {
    let mut taken = std::collections::HashSet::new();
    names.iter().map(|n| {
        let mut p = util::unique(folder, n);
        let mut k = 1;
        while taken.contains(&p) || std::fs::symlink_metadata(&p).is_ok() {
            p = folder.join(util::numbered(std::ffi::OsStr::new(n), k));
            k += 1;
        }
        taken.insert(p.clone());
        p
    }).collect()
}

impl Ask {
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "title": self.title, "accept": self.accept, "multiple": self.multiple, "directory": self.directory,
            "save": self.save, "name": self.name, "folder": self.folder.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "filters": self.filters, "current": self.current, "choices": self.choices, "answer": self.answer.to_string_lossy(), "app": self.app, "parent": self.parent,
        })
        .to_string()
    }

    pub fn from_json(text: &str) -> Option<Ask> {
        let j: serde_json::Value = serde_json::from_str(text).ok()?;
        let s = |k: &str| j[k].as_str().unwrap_or("").to_string();
        let filters = j["filters"]
            .as_array()
            .map(|a| a.iter().filter_map(|f| Some((f[0].as_str()?.to_string(), f[1].as_array()?.iter().filter_map(|r| Some((r[0].as_u64()? as u32, r[1].as_str()?.to_string()))).collect()))).collect())
            .unwrap_or_default();
        Some(Ask {
            title: s("title"),
            accept: s("accept"),
            multiple: j["multiple"].as_bool().unwrap_or(false),
            directory: j["directory"].as_bool().unwrap_or(false),
            save: j["save"].as_bool().unwrap_or(false),
            name: s("name"),
            folder: j["folder"].as_str().map(PathBuf::from),
            filters,
            current: j["current"].as_u64().map(|n| n as usize),
            choices: serde_json::from_value(j["choices"].clone()).unwrap_or_default(),
            answer: PathBuf::from(j["answer"].as_str()?),
            app: s("app"),
            parent: s("parent"),
        })
    }
}

/// whether a file passes a filter (folders always do: they are gone into)
pub fn allows(f: &Filter, name: &str, mime: &str) -> bool {
    f.1.iter().any(|(kind, rule)| match kind {
        0 => util::glob_match(rule, name, false),
        _ => {
            let rule = rule.to_ascii_lowercase();
            match rule.strip_suffix("/*") {
                Some(top) => mime.split('/').next() == Some(top),
                None => rule == mime || rule == "application/octet-stream",
            }
        }
    })
}

/// the picking window is there: the service stops waiting to ask the spare one
pub fn shown(ask: &Ask) {
    if let Some(d) = ask.answer.parent() {
        let _ = std::fs::write(d.join("shown"), "");
    }
}

/// the picking window's answer: the addresses picked, the filter that was on, and the app's own
/// questions answered, in their order
pub fn answer(to: &Path, uris: &[String], filter: Option<usize>, choices: &[String]) -> std::io::Result<()> {
    std::fs::write(to, serde_json::json!({ "uris": uris, "filter": filter, "choices": choices }).to_string())
}

/// the app's questions with what was picked for each, as the portal gives them back: (its id, the
/// answer's). One that isn't an answer of that question: the one it had at first
fn chosen(asked: &[Choice], got: &serde_json::Value) -> Vec<(String, String)> {
    asked.iter().enumerate().map(|(i, c)| {
        let v = got[i].as_str().filter(|v| fits(c, v)).unwrap_or(&c.3);
        (c.0.clone(), v.to_string())
    }).collect()
}

fn fits(c: &Choice, v: &str) -> bool {
    if c.2.is_empty() { v == "true" || v == "false" } else { c.2.iter().any(|o| o.0 == v) }
}

/// the questions as they can be shown: plain labels, and one of the answers on
fn choices_of(options: &HashMap<String, OwnedValue>) -> Vec<Choice> {
    let mut v: Vec<Choice> = opt(options, "choices").unwrap_or_default();
    for c in &mut v {
        c.1 = plain(&c.1.replace('_', ""), 80);
        for o in &mut c.2 {
            o.1 = plain(&o.1, 80);
        }
        if !fits(c, &c.3) {
            c.3 = c.2.first().map_or("false".into(), |o| o.0.clone());
        }
    }
    v
}

// ---- the portal backend ------------------------------------------------------------------------

/// a value from the options, as a type, when it is there and of that type
fn opt<T: TryFrom<OwnedValue>>(o: &HashMap<String, OwnedValue>, k: &str) -> Option<T> {
    o.get(k).and_then(|v| v.try_clone().ok()).and_then(|v| T::try_from(v).ok())
}

/// a path as the portal sends it: bytes ending in a 0
fn path_of_bytes(b: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let b: &[u8] = b.strip_suffix(&[0]).unwrap_or(&b);
    (!b.is_empty()).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(b)))
}

fn ask_of(title: &str, options: &HashMap<String, OwnedValue>, save: bool, answer: PathBuf) -> Ask {
    let filters: Vec<Filter> = opt(options, "filters").unwrap_or_default();
    let current_filter: Option<Filter> = opt::<zbus::zvariant::Structure>(options, "current_filter").and_then(|s| <Filter>::try_from(Value::Structure(s)).ok());
    // (the filter on at first: one of the list, or added to it)
    let (mut filters, mut current) = (filters, None);
    if let Some(c) = current_filter {
        current = filters.iter().position(|f| *f == c).or_else(|| {
            filters.push(c);
            Some(filters.len() - 1)
        });
    }
    let file: Option<PathBuf> = opt::<Vec<u8>>(options, "current_file").and_then(path_of_bytes);
    let folder = opt::<Vec<u8>>(options, "current_folder").and_then(path_of_bytes).or_else(|| file.as_ref().and_then(|f| f.parent().map(Path::to_path_buf))).filter(|d| d.is_dir());
    let name = opt::<String>(options, "current_name").or_else(|| file.as_ref().and_then(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))).unwrap_or_default();
    let directory = opt::<bool>(options, "directory").unwrap_or(false);
    let accept = opt::<String>(options, "accept_label").map(|s| plain(&s.replace('_', ""), 40)).filter(|s| !s.is_empty()).unwrap_or_else(|| (if save { tr("Save") } else if directory { tr("Choose") } else { tr("Open") }).to_string());
    let name = safe_name(&name);
    Ask { app: String::new(), parent: String::new(), title: plain(title, 200), accept, multiple: !save && opt::<bool>(options, "multiple").unwrap_or(false), directory, save, name, folder, filters, current, choices: choices_of(options), answer }
}

/// a value made into an OwnedValue (one with no file handles always can be)
fn owned<'a>(v: impl Into<Value<'a>>) -> Option<OwnedValue> {
    OwnedValue::try_from(v.into()).ok()
}

/// waited for away from the bus: a picking window open as long as the person takes
struct Wait<T> {
    got: Mutex<(Option<T>, Option<std::task::Waker>)>,
}

impl<T> Wait<T> {
    fn give(&self, v: T) {
        let mut g = self.got.lock().unwrap();
        g.0 = Some(v);
        if let Some(w) = g.1.take() {
            w.wake();
        }
    }
}

struct Waiting<T>(Arc<Wait<T>>);

impl<T> std::future::Future for Waiting<T> {
    type Output = T;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<T> {
        let mut g = self.0.got.lock().unwrap();
        match g.0.take() {
            Some(v) => std::task::Poll::Ready(v),
            None => {
                g.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

/// the Request object of one call: Close (the app gave up) closes its window
struct Request {
    pid: Arc<AtomicI32>,
    /// the app gave up (its window closed for that is no window that fell over)
    closed: Arc<AtomicBool>,
    /// the spare picker has the question now
    spare: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(&self, #[zbus(connection)] conn: &zbus::Connection, #[zbus(header)] header: zbus::message::Header<'_>) {
        self.closed.store(true, Ordering::Relaxed);
        if self.spare.load(Ordering::Relaxed) && let Some(p) = header.path() {
            let _ = conn.call_method(Some(SPARE), p, Some("org.freedesktop.impl.portal.Request"), "Close", &()).await; // (not words)
        }
        let pid = self.pid.load(Ordering::Relaxed);
        if pid > 0 {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
    }
}

struct Chooser {
    last: Arc<AtomicU64>,
    /// the calls still open (not quiet while one is)
    open: Arc<AtomicU64>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// a question as the portal puts it
struct Call<'a> {
    conn: &'a zbus::Connection,
    server: &'a zbus::ObjectServer,
    method: &'static str,
    handle: OwnedObjectPath,
    app: String,
    parent: String,
    title: String,
    options: HashMap<String, OwnedValue>,
}

type Reply = (u32, HashMap<String, OwnedValue>);

/// how a picking window went
enum Went {
    Answered(Reply),
    Cancelled,
    /// it never opened, or fell over: the question is still open
    Broke(String),
}

impl Chooser {
    /// a picking window for this call, the answer when it closes: (0 picked, 1 cancelled, 2 failed)
    async fn pick(&self, c: Call<'_>) -> Reply {
        self.last.store(now(), Ordering::Relaxed);
        self.open.fetch_add(1, Ordering::Relaxed);
        let req = Request { pid: Arc::new(AtomicI32::new(0)), closed: Arc::new(AtomicBool::new(false)), spare: Arc::new(AtomicBool::new(false)) };
        let (pid, closed, spare) = (req.pid.clone(), req.closed.clone(), req.spare.clone());
        let _ = c.server.at(&c.handle, req).await;
        let r = match self.window(&c, &pid, &closed).await {
            Went::Answered(r) => r,
            Went::Cancelled => (1, HashMap::new()),
            Went::Broke(_) if closed.load(Ordering::Relaxed) => (1, HashMap::new()),
            Went::Broke(why) => {
                eprintln!("strata: the picker {why}: the GTK file chooser is asked instead");
                spare.store(true, Ordering::Relaxed);
                self.spare(&c).await
            }
        };
        let _ = c.server.remove::<Request, _>(&c.handle).await;
        self.open.fetch_sub(1, Ordering::Relaxed);
        self.last.store(now(), Ordering::Relaxed);
        r
    }

    /// the same question, word for word, to the GTK file chooser
    async fn spare(&self, c: &Call<'_>) -> Reply {
        let options: HashMap<&str, OwnedValue> = c.options.iter().filter_map(|(k, v)| Some((k.as_str(), v.try_clone().ok()?))).collect();
        let r = c.conn.call_method(Some(SPARE), AT, Some("org.freedesktop.impl.portal.FileChooser"), c.method, &(&c.handle, &c.app, &c.parent, &c.title, options)).await;
        match r.and_then(|m| m.body().deserialize::<Reply>()) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("strata: the GTK file chooser didn't answer either: {e}");
                (2, HashMap::new())
            }
        }
    }

    async fn window(&self, c: &Call<'_>, pid: &Arc<AtomicI32>, closed: &Arc<AtomicBool>) -> Went {
        let broke = |w: &str| Went::Broke(w.to_string());
        // (the answer in a folder of its own only this user can get into)
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("strata-pick-{}-{}-{}", std::process::id(), now(), NEXT.fetch_add(1, Ordering::Relaxed)));
        {
            use std::os::unix::fs::DirBuilderExt;
            if std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() {
                return broke("has nowhere to write its answer"); // (not words)
            }
        }
        let save = c.method == "SaveFile";
        let title = if c.title.trim().is_empty() { if save { tr("Save") } else { tr("Open") } } else { c.title.as_str() };
        let mut ask = ask_of(title, &c.options, save, dir.join("answer"));
        ask.app = plain(&c.app, 200);
        ask.parent = c.parent.clone();
        // (questions that can't be read: not left out without a word, the GTK one is asked (#822))
        if ask.choices.is_empty() && c.options.get("choices").is_some_and(|v| v.value_signature().to_string() != "a(ssa(ss)s)") {
            let _ = std::fs::remove_dir_all(&dir);
            return broke("can't show the app's own questions"); // (not words)
        }
        let went = self.child(&ask, &dir, pid, closed).await;
        let text = std::fs::read_to_string(&ask.answer).ok();
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(j) = text.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            let mut uris: Vec<String> = j["uris"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().filter(|u| u.starts_with("file:///")).map(String::from)).collect()).unwrap_or_default();
            if !ask.multiple {
                uris.truncate(1);
            }
            if !uris.is_empty() {
                let mut out = HashMap::new();
                if let Some(v) = owned(uris) {
                    out.insert("uris".to_string(), v);
                }
                if let Some(f) = j["filter"].as_u64().and_then(|i| ask.filters.get(i as usize)).cloned() {
                    if let Some(v) = owned(zbus::zvariant::Structure::from(f)) {
                        out.insert("current_filter".to_string(), v);
                    }
                }
                if !ask.choices.is_empty() && let Some(v) = owned(chosen(&ask.choices, &j["choices"])) {
                    out.insert("choices".to_string(), v);
                }
                return Went::Answered((0, out));
            }
        }
        match went {
            Ok(()) => Went::Cancelled,
            Err(w) => Went::Broke(w),
        }
    }

    /// the window itself, until it closes. An error: it never was there, or it fell over
    async fn child(&self, ask: &Ask, dir: &Path, pid: &Arc<AtomicI32>, closed: &Arc<AtomicBool>) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("can't find itself ({e})"))?; // (not words)
        // (the question goes in by its own pipe: on the command line every user of the computer
        // could read the name of what you save)
        let mut child = std::process::Command::new(exe).arg("--pick").arg("-").stdin(std::process::Stdio::piped()).spawn().map_err(|e| format!("didn't start ({e})"))?; // (not words)
        pid.store(child.id() as i32, Ordering::Relaxed);
        // (given up on already, before there was a window to close)
        if closed.load(Ordering::Relaxed) {
            let _ = child.kill();
        }
        if let Some(mut to) = child.stdin.take() {
            use std::io::Write;
            let text = ask.to_json();
            std::thread::spawn(move || { let _ = to.write_all(text.as_bytes()); });
        }
        let wait = Arc::new(Wait { got: Mutex::new((None, None)) });
        let (w2, shown) = (wait.clone(), dir.join("shown"));
        std::thread::spawn(move || {
            let from = std::time::Instant::now();
            let end = loop {
                match child.try_wait() {
                    Ok(Some(s)) => break Ok(s),
                    Err(e) => break Err(format!("is lost ({e})")), // (not words)
                    Ok(None) if shown.exists() => break child.wait().map_err(|e| format!("is lost ({e})")), // (not words)
                    Ok(None) if from.elapsed() > OPENS => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err("didn't open".to_string()); // (not words)
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                }
            };
            w2.give(end.and_then(|s| if s.success() { Ok(()) } else { Err(format!("fell over ({s})")) })); // (not words)
        });
        let r = Waiting(wait).await;
        pid.store(0, Ordering::Relaxed);
        r
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Chooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(&self, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(connection)] conn: &zbus::Connection, handle: OwnedObjectPath, app: String, parent: String, title: String, options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        self.pick(Call { conn, server, method: "OpenFile", handle, app, parent, title, options }).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(&self, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(connection)] conn: &zbus::Connection, handle: OwnedObjectPath, app: String, parent: String, title: String, options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        self.pick(Call { conn, server, method: "SaveFile", handle, app, parent, title, options }).await
    }

    /// several files saved into one folder: the folder picked, each file's name added to it (a
    /// number after one that is taken there: none is ever put in another's place)
    #[allow(clippy::too_many_arguments)]
    async fn save_files(&self, #[zbus(object_server)] server: &zbus::ObjectServer, #[zbus(connection)] conn: &zbus::Connection, handle: OwnedObjectPath, app: String, parent: String, title: String, mut options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        let files: Vec<Vec<u8>> = opt(&options, "files").unwrap_or_default();
        for (k, v) in [("directory", owned(true)), ("accept_label", opt::<String>(&options, "accept_label").or(Some(tr("Save here").into())).and_then(owned))] {
            if let Some(v) = v {
                options.insert(k.into(), v);
            }
        }
        let (r, mut out) = self.pick(Call { conn, server, method: "SaveFiles", handle, app, parent, title, options }).await;
        let picked: Vec<PathBuf> = if r == 0 { opt::<Vec<String>>(&out, "uris").unwrap_or_default().iter().filter_map(|u| util::path_of_uri(u)).collect() } else { return (r, HashMap::new()) };
        // (the GTK one, asked instead, gives the files themselves)
        let [folder] = picked.as_slice() else { return (r, out) };
        if !folder.is_dir() {
            return (r, out);
        }
        let names: Vec<String> = files.into_iter().filter_map(path_of_bytes).map(|n| safe_name(&n.to_string_lossy())).map(|n| if n.is_empty() { "file".into() } else { n }).collect();
        let uris: Vec<String> = free_places(folder, &names).iter().map(|p| util::uri_of(p)).collect();
        out.retain(|k, _| k == "choices");
        if let Some(v) = owned(uris) {
            out.insert("uris".to_string(), v);
        }
        (0, out)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        4
    }
}

/// serves the portal's name until it has been quiet a while (with no window open)
pub fn run() -> Result<(), String> {
    let last = Arc::new(AtomicU64::new(now()));
    let open = Arc::new(AtomicU64::new(0));
    let _conn = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.name(NAME))
        .and_then(|b| b.serve_at(AT, Chooser { last: last.clone(), open: open.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("couldn't take {NAME} on the session bus: {e}"))?; // (not words)
    while open.load(Ordering::Relaxed) > 0 || now().saturating_sub(last.load(Ordering::Relaxed)) < QUIET {
        std::thread::sleep(Duration::from_secs(5));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_app_asks_is_read() {
        let mut o: HashMap<String, OwnedValue> = HashMap::new();
        let pics: Filter = ("Pictures".into(), vec![(0, "*.jpg".into()), (1, "image/png".into())]);
        let all: Filter = (tr("All").into(), vec![(0, "*".into())]);
        o.insert("filters".into(), owned(vec![pics.clone(), all.clone()]).unwrap());
        o.insert("current_filter".into(), owned(zbus::zvariant::Structure::from(all.clone())).unwrap());
        o.insert("multiple".into(), owned(true).unwrap());
        o.insert("accept_label".into(), owned("_Import").unwrap());
        let tmp = std::env::temp_dir();
        let mut folder = tmp.to_string_lossy().into_owned().into_bytes();
        folder.push(0);
        o.insert("current_folder".into(), owned(folder).unwrap());
        let a = ask_of("Pick photos", &o, false, PathBuf::from("/x/answer"));
        assert_eq!(a.filters, vec![pics.clone(), all]);
        assert_eq!(a.current, Some(1));
        assert!(a.multiple && !a.save && !a.directory);
        assert_eq!(a.accept, "Import");
        assert_eq!(a.folder.as_deref(), Some(tmp.as_path()));
        assert_eq!(Ask::from_json(&a.to_json()), Some(a));
        // (the app's own questions: shown, and each given back with an answer it knows (#822))
        let enc: Choice = ("enc".into(), "_Encoding".into(), vec![("utf8".into(), "UTF-8".into()), ("latin".into(), "Latin\u{202e}-1".into())], "gone".into());
        let ro: Choice = ("ro".into(), "Read-only".into(), vec![], "true".into());
        let v = owned(vec![enc, ro]).unwrap();
        assert_eq!(v.value_signature().to_string(), "a(ssa(ss)s)");
        let mut o: HashMap<String, OwnedValue> = HashMap::from([("choices".to_string(), v)]);
        let a = ask_of("Open", &o, false, PathBuf::from("/x/answer"));
        assert_eq!((a.choices[0].1.as_str(), a.choices[0].2[1].1.as_str(), a.choices[0].3.as_str()), ("Encoding", "Latin-1", "utf8"));
        assert_eq!(Ask::from_json(&a.to_json()).unwrap().choices, a.choices);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(chosen(&a.choices, &serde_json::json!(["latin", "false"])), [pair("enc", "latin"), pair("ro", "false")]);
        assert_eq!(chosen(&a.choices, &serde_json::json!(["other"])), [pair("enc", "utf8"), pair("ro", "true")]);
        assert_eq!(owned(chosen(&a.choices, &serde_json::Value::Null)).unwrap().value_signature().to_string(), "a(ss)");
        o.insert("choices".into(), owned("odd").unwrap());
        assert!(ask_of("Open", &o, false, PathBuf::new()).choices.is_empty());
        assert!(allows(&pics, "Beach.JPG", "image/jpeg"));
        assert!(allows(&pics, "x.png", "image/png"));
        assert!(!allows(&pics, "notes.txt", "text/plain"));
        assert!(allows(&("Images".into(), vec![(1, "image/*".into())]), "a.webp", "image/webp"));
        // (saving: one file, its name; the word for the button)
        let mut o: HashMap<String, OwnedValue> = HashMap::new();
        o.insert("current_name".into(), owned("report.pdf").unwrap());
        o.insert("multiple".into(), owned(true).unwrap());
        let a = ask_of("", &o, true, PathBuf::from("/x/answer"));
        assert_eq!((a.name.as_str(), a.accept.as_str(), a.multiple), ("report.pdf", "Save", false));
    }

    #[test]
    fn names_from_outside_are_plain_names() {
        assert_eq!(safe_name("holiday photo.jpeg"), "holiday photo.jpeg");
        // (a path is only its last part, and never a way out of the folder shown)
        assert_eq!(safe_name("../../.bashrc"), ".bashrc");
        assert_eq!(safe_name("/etc/passwd"), "passwd");
        assert_eq!(safe_name(".."), "");
        assert_eq!(safe_name("a/.."), "");
        // (nothing hidden: "photo[turned around]gpj.exe" looked like photoexe.jpg)
        assert_eq!(safe_name("photo\u{202e}gpj.exe"), "photogpj.exe");
        assert_eq!(safe_name("one\ntwo\u{0}\u{200b}.txt "), "onetwo.txt");
        // (too long for a file system: shorter, its ending kept)
        let n = safe_name(&format!("{}.jpeg", "é".repeat(300)));
        assert!(n.len() <= 255 && n.ends_with("é.jpeg"), "{} {n}", n.len());
        assert!(safe_name(&"x".repeat(900)).len() <= 255);
        assert!(runs("Invoice.pdf.EXE") && runs("setup.sh") && runs("x.desktop") && !runs("photo.jpg") && !runs("sh"));
    }

    #[test]
    fn several_files_never_take_anothers_place() {
        let d = std::env::temp_dir().join(format!("strata-free-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "yours").unwrap();
        std::os::unix::fs::symlink("/nowhere", d.join("b.txt")).unwrap();
        let got: Vec<String> = free_places(&d, &["a.txt".into(), "a.txt".into(), "b.txt".into(), "c.txt".into(), "c.txt".into()]).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(got, ["a (1).txt", "a (2).txt", "b (1).txt", "c.txt", "c (1).txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_answer_reads_back() {
        let d = std::env::temp_dir().join(format!("strata-chooser-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        answer(&d.join("a"), &["file:///x/y.jpg".to_string()], Some(1), &["b".into()]).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("a")).unwrap()).unwrap();
        assert_eq!(j["uris"][0], "file:///x/y.jpg");
        assert_eq!(j["filter"], 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
