//! Strata as the desktop's file chooser: org.freedesktop.impl.portal.FileChooser, the backend
//! xdg-desktop-portal asks when an app wants a file opened or saved ("Open photo…"). Each request
//! opens a Strata window in picking mode (its views, previews, zoom and settings, as always),
//! with the app's filters, its title and its button; what is picked goes back to the app. The
//! name is served by `strata --portal` (D-Bus starts it), which goes away when quiet (#116).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::util;

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.strata";
const QUIET: u64 = 300;

/// one filter as the portal has them: its name, and its rules (0: a glob like "*.jpg", 1: a
/// mime type like "image/png" or "image/*")
pub type Filter = (String, Vec<(u32, String)>);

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
    /// where the answer is written
    pub answer: PathBuf,
}

impl Ask {
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "title": self.title, "accept": self.accept, "multiple": self.multiple, "directory": self.directory,
            "save": self.save, "name": self.name, "folder": self.folder.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "filters": self.filters, "current": self.current, "answer": self.answer.to_string_lossy(),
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
            answer: PathBuf::from(j["answer"].as_str()?),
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

/// the picking window's answer: the addresses picked and the filter that was on
pub fn answer(to: &Path, uris: &[String], filter: Option<usize>) -> std::io::Result<()> {
    std::fs::write(to, serde_json::json!({ "uris": uris, "filter": filter }).to_string())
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

pub fn ask_of(title: &str, options: &HashMap<String, OwnedValue>, save: bool, answer: PathBuf) -> Ask {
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
    let accept = opt::<String>(options, "accept_label").map(|s| s.replace('_', "")).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| (if save { "Save" } else if directory { "Choose" } else { "Open" }).to_string());
    Ask { title: title.to_string(), accept, multiple: !save && opt::<bool>(options, "multiple").unwrap_or(false), directory, save, name, folder, filters, current, answer }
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
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    fn close(&self) {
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

impl Chooser {
    /// a picking window for this call, the answer when it closes: (0 picked, 1 cancelled, 2 failed)
    async fn pick(&self, server: &zbus::ObjectServer, handle: OwnedObjectPath, title: &str, options: HashMap<String, OwnedValue>, save: bool) -> (u32, HashMap<String, OwnedValue>) {
        self.last.store(now(), Ordering::Relaxed);
        self.open.fetch_add(1, Ordering::Relaxed);
        let r = self.pick_inner(server, handle, title, options, save).await;
        self.open.fetch_sub(1, Ordering::Relaxed);
        self.last.store(now(), Ordering::Relaxed);
        r
    }

    async fn pick_inner(&self, server: &zbus::ObjectServer, handle: OwnedObjectPath, title: &str, options: HashMap<String, OwnedValue>, save: bool) -> (u32, HashMap<String, OwnedValue>) {
        let fail = (2, HashMap::new());
        // (the answer in a folder of its own only this user can get into)
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("strata-pick-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        {
            use std::os::unix::fs::DirBuilderExt;
            if std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() {
                return fail;
            }
        }
        let title = if title.trim().is_empty() { if save { "Save".to_string() } else { "Open".to_string() } } else { title.to_string() };
        let ask = ask_of(&title, &options, save, dir.join("answer"));
        let Ok(exe) = std::env::current_exe() else { return fail };
        let mut c = std::process::Command::new(exe);
        c.arg("--pick").arg(ask.to_json()).stdin(std::process::Stdio::null());
        let Ok(mut child) = c.spawn() else {
            let _ = std::fs::remove_dir_all(&dir);
            return fail;
        };
        let pid = Arc::new(AtomicI32::new(child.id() as i32));
        let req_at = handle.clone();
        let _ = server.at(&req_at, Request { pid: pid.clone() }).await;
        let wait = Arc::new(Wait { got: Mutex::new((None, None)) });
        let w2 = wait.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            w2.give(());
        });
        Waiting(wait).await;
        pid.store(0, Ordering::Relaxed);
        let _ = server.remove::<Request, _>(&req_at).await;
        let text = std::fs::read_to_string(&ask.answer).ok();
        let _ = std::fs::remove_dir_all(&dir);
        let Some(j) = text.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return (1, HashMap::new()) };
        let uris: Vec<String> = j["uris"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect()).unwrap_or_default();
        if uris.is_empty() {
            return (1, HashMap::new());
        }
        let mut out = HashMap::new();
        if let Some(v) = owned(uris) {
            out.insert("uris".to_string(), v);
        }
        if let Some(f) = j["filter"].as_u64().and_then(|i| ask.filters.get(i as usize)).cloned() {
            if let Some(v) = owned(zbus::zvariant::Structure::from(f)) {
                out.insert("current_filter".to_string(), v);
            }
        }
        (0, out)
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Chooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(&self, #[zbus(object_server)] server: &zbus::ObjectServer, handle: OwnedObjectPath, _app_id: String, _parent_window: String, title: String, options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        self.pick(server, handle, &title, options, false).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(&self, #[zbus(object_server)] server: &zbus::ObjectServer, handle: OwnedObjectPath, _app_id: String, _parent_window: String, title: String, options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        self.pick(server, handle, &title, options, true).await
    }

    /// several files saved into one folder: the folder picked, each file's name added to it
    #[allow(clippy::too_many_arguments)]
    async fn save_files(&self, #[zbus(object_server)] server: &zbus::ObjectServer, handle: OwnedObjectPath, _app_id: String, _parent_window: String, title: String, mut options: HashMap<String, OwnedValue>) -> (u32, HashMap<String, OwnedValue>) {
        let files: Vec<Vec<u8>> = opt(&options, "files").unwrap_or_default();
        if let Some(v) = owned(true) {
            options.insert("directory".into(), v);
        }
        let (r, out) = self.pick(server, handle, &title, options, false).await;
        let Some(folder) = (r == 0).then(|| opt::<Vec<String>>(&out, "uris")).flatten().and_then(|u| u.first().and_then(|u| util::path_of_uri(u))) else { return (if r == 0 { 2 } else { r }, HashMap::new()) };
        let uris: Vec<String> = files.into_iter().filter_map(path_of_bytes).filter_map(|n| n.file_name().map(|n| util::uri_of(&folder.join(n)))).collect();
        let mut out = HashMap::new();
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
        .and_then(|b| b.serve_at("/org/freedesktop/portal/desktop", Chooser { last: last.clone(), open: open.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("couldn't take {NAME} on the session bus: {e}"))?;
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
        let all: Filter = ("All".into(), vec![(0, "*".into())]);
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
    fn the_answer_reads_back() {
        let d = std::env::temp_dir().join(format!("strata-chooser-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        answer(&d.join("a"), &["file:///x/y.jpg".to_string()], Some(1)).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("a")).unwrap()).unwrap();
        assert_eq!(j["uris"][0], "file:///x/y.jpg");
        assert_eq!(j["filter"], 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
