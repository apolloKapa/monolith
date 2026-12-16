//! The system tray: the StatusNotifierWatcher that apps register their tray icons with (taken
//! only when no one has it) and the host that shows them: each app's icon (its themed name, or
//! the pixels it sends), a click to open it, its menu (com.canonical.dbusmenu) on a right click.
//! All the D-Bus talking happens on threads of their own; the shell gets the icons drawn.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender as StdSender};
use std::sync::{Arc, Mutex};

use calloop::channel::Sender;
use tiny_skia::Pixmap;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Header;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

pub const ICON_PX: u32 = 36;   // (drawn at the bar's size from this)
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

#[derive(Clone)]
pub struct Item { pub key: String, pub id: String, pub title: String, pub icon: Option<Pixmap>, pub passive: bool }

/// the apps in the tray now, as arranged (Settings → Bar → Tray): their own id, title, icon and
/// whether they're hidden there, for the page that puts them in order
pub static LIVE: Mutex<Vec<(String, String, Option<Pixmap>)>> = Mutex::new(Vec::new());

#[derive(Clone, Debug)]
pub struct Entry { pub id: i32, pub label: String, pub enabled: bool, pub separator: bool, pub toggle: Option<bool>, pub depth: u8 }

/// `req`: the click it answers (see `ask`)
pub enum Out { Items(Vec<Item>), Menu { key: String, entries: Vec<Entry>, req: u64 } }

pub enum Ev {
    Add(String, String),
    /// a signal from an item: its sender, its path, whether it was NewIcon
    Changed(String, String, bool),
    Gone(String),
    /// a well-known name taken by a connection (its new owner)
    Owner(String, String),
    Activate { key: String, x: i32, y: i32, req: u64 },
    OpenMenu { key: String, x: i32, y: i32, req: u64 },
    Click { key: String, id: i32 },
    /// (an app's thread: what it read of its item)
    Read { bus: String, path: String, owner: String, item: Option<Item> },
}

/// the clicks on icons, counted: a menu opens only for the last one. Two quick clicks on two
/// icons both moved the menu's place, and the first app's reply opened its menu by the second's
/// icon, even on another screen (#400)
static REQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// a click on an icon (right: its menu) as the event the tray takes, numbered
pub fn ask(key: String, right: bool, x: i32, y: i32) -> Ev {
    let req = REQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    if right { Ev::OpenMenu { key, x, y, req } } else { Ev::Activate { key, x, y, req } }
}
/// whether a menu's reply is for the last click (an older one is dropped)
pub fn latest(req: u64) -> bool { REQ.load(std::sync::atomic::Ordering::SeqCst) == req }

struct Watcher { tx: StdSender<Ev>, list: Arc<Mutex<Vec<String>>> }

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String, #[zbus(header)] hdr: Header<'_>) {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        // (a bus name, or an object path on the caller's own connection)
        let (bus, path) = if service.starts_with('/') { (sender, service) } else { (service, "/StatusNotifierItem".to_string()) };
        let _ = self.tx.send(Ev::Add(bus, path));
    }
    fn register_status_notifier_host(&self, _service: String) {}
    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> { self.list.lock().map(|l| l.clone()).unwrap_or_default() }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool { true }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 { 0 }
}

struct Known { bus: String, path: String, owner: String, menu: Option<String>, item_is_menu: bool }

/// an app's item as the tray's own thread knows it: what talks to it is its own thread (`app`)
struct Reg { bus: String, path: String, owner: String, jobs: StdSender<Job> }

/// what an app's thread does, in the order asked
enum Job { Read { icon: bool }, Activate { x: i32, y: i32, req: u64 }, OpenMenu { x: i32, y: i32, req: u64 }, Click { id: i32 } }

/// the tray, for good: `ev_rx` takes what happens (registrations, the shell's clicks), `tx` gets
/// the icons and the menus. False when the watcher's name is someone else's (a tray already there)
pub fn run(tx: Sender<Out>, ev_tx: StdSender<Ev>, ev_rx: Receiver<Ev>, text_hex: String) -> bool {
    let list = Arc::new(Mutex::new(Vec::new()));
    // (an app's calls given 5 s: one that never answers holds up only its own thread (#408))
    let conn = match zbus::blocking::connection::Builder::session().map(|b| b.method_timeout(std::time::Duration::from_secs(5))).and_then(|b| b.name(WATCHER)).and_then(|b| b.serve_at(WATCHER_PATH, Watcher { tx: ev_tx.clone(), list: list.clone() })).and_then(|b| b.build()) {
        Ok(c) => c,
        Err(e) => { eprintln!("tray: not taken ({e})"); return false; }
    };
    // an item's icon, title or status changed; an app went away
    for (rule, kind) in [("type='signal',interface='org.kde.StatusNotifierItem'", 0), ("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged'", 1)] {
        let (c, t) = (conn.clone(), ev_tx.clone());
        std::thread::spawn(move || {
            let Ok(rule) = zbus::MatchRule::try_from(rule) else { return };
            let Ok(it) = MessageIterator::for_match_rule(rule, &c, Some(64)) else { return };
            for m in it.flatten() {
                let h = m.header();
                if kind == 0 {
                    let (Some(s), Some(p)) = (h.sender(), h.path()) else { continue };
                    let icon = h.member().is_some_and(|m| m.as_str() == "NewIcon");
                    if t.send(Ev::Changed(s.to_string(), p.to_string(), icon)).is_err() { return; }
                } else if let Ok((name, _old, new)) = m.body().deserialize::<(String, String, String)>() {
                    if new.is_empty() { if t.send(Ev::Gone(name)).is_err() { return; } }
                    // (an app's name taken again: its new owner, so its signals are known (#412))
                    else if !name.starts_with(':') && t.send(Ev::Owner(name, new)).is_err() { return; }
                }
            }
        });
    }
    // (each app's calls on a thread of its own, in the order asked: one slow app held up every
    // other icon's clicks, and one that had gone stayed shown until it answered (#408))
    let icons = Arc::new(Mutex::new(crate::icons::Icons::new(&text_hex)));
    std::thread::spawn(move || {
        let mut known: Vec<Reg> = Vec::new();
        let mut shown: HashMap<String, Item> = HashMap::new();
        let send_items = |known: &Vec<Reg>, shown: &HashMap<String, Item>, tx: &Sender<Out>| {
            let items = known.iter().filter_map(|k| shown.get(&format!("{}{}", k.bus, k.path))).cloned().collect();
            tx.send(Out::Items(items)).is_ok()
        };
        let find = |known: &Vec<Reg>, k: &str| known.iter().position(|i| format!("{}{}", i.bus, i.path) == k);
        for ev in ev_rx {
            match ev {
                Ev::Add(bus, path) => {
                    known.retain(|k| !(k.bus == bus && k.path == path));
                    let jobs = app(conn.clone(), bus.clone(), path.clone(), icons.clone(), ev_tx.clone(), tx.clone());
                    let _ = jobs.send(Job::Read { icon: false });
                    known.push(Reg { bus, path, owner: String::new(), jobs });
                    if let Ok(mut l) = list.lock() { *l = known.iter().map(|k| format!("{}{}", k.bus, k.path)).collect(); }
                    let _ = conn.emit_signal(None::<&str>, WATCHER_PATH, WATCHER, "StatusNotifierItemRegistered", &(known.last().map(|k| format!("{}{}", k.bus, k.path)).unwrap_or_default(),));
                }
                Ev::Read { bus, path, owner, item } => {
                    // (gone meanwhile: nothing)
                    let Some(k) = known.iter_mut().find(|k| k.bus == bus && k.path == path) else { continue };
                    if !owner.is_empty() { k.owner = owner; }
                    if let Some(i) = item { shown.insert(format!("{bus}{path}"), i); }
                    if !send_items(&known, &shown, &tx) { return; }
                }
                Ev::Changed(sender, path, icon) => {
                    // (one whose owner couldn't be found when it came: read again, which looks for it
                    // again. Its signals were refused for good (#412))
                    for k in known.iter().filter(|k| k.path == path && (k.owner == sender || k.bus == sender || k.owner.is_empty())) {
                        let _ = k.jobs.send(Job::Read { icon });
                    }
                }
                Ev::Owner(name, new) => {
                    for k in known.iter_mut().filter(|k| k.bus == name) { k.owner = new.clone(); let _ = k.jobs.send(Job::Read { icon: true }); }
                }
                Ev::Gone(name) => {
                    let before = known.len();
                    known.retain(|k| { let gone = k.bus == name || k.owner == name; if gone { shown.remove(&format!("{}{}", k.bus, k.path)); } !gone });
                    if known.len() != before {
                        if let Ok(mut l) = list.lock() { *l = known.iter().map(|k| format!("{}{}", k.bus, k.path)).collect(); }
                        if !send_items(&known, &shown, &tx) { return; }
                    }
                }
                Ev::Activate { key: k, x, y, req } => { if let Some(i) = find(&known, &k) { let _ = known[i].jobs.send(Job::Activate { x, y, req }); } }
                Ev::OpenMenu { key: k, x, y, req } => { if let Some(i) = find(&known, &k) { let _ = known[i].jobs.send(Job::OpenMenu { x, y, req }); } }
                Ev::Click { key: k, id } => { if let Some(i) = find(&known, &k) { let _ = known[i].jobs.send(Job::Click { id }); } }
            }
        }
    });
    true
}

/// an app's thread: its item read, its clicks and its menu, one after another; it ends when the
/// app is gone (the tray lets go of its end)
fn app(conn: Connection, bus: String, path: String, icons: Arc<Mutex<crate::icons::Icons>>, back: StdSender<Ev>, out: Sender<Out>) -> StdSender<Job> {
    let (jtx, jrx) = std::sync::mpsc::channel::<Job>();
    std::thread::spawn(move || {
        let mut k = Known { bus, path, owner: String::new(), menu: None, item_is_menu: false };
        // (the menu shown last: its path and its rows, for a click on it (#401))
        let mut last: Option<(String, Vec<Entry>)> = None;
        for job in jrx {
            match job {
                Job::Read { icon } => {
                    k.owner = owner_of(&conn, &k.bus);
                    let item = read(&conn, &mut k, &icons, icon);
                    if back.send(Ev::Read { bus: k.bus.clone(), path: k.path.clone(), owner: k.owner.clone(), item }).is_err() { return; }
                }
                Job::Activate { x, y, req } => {
                    // (an item that's only a menu: its menu)
                    if k.item_is_menu || item(&conn, &k).and_then(|p| p.call_method("Activate", &(x, y)).ok()).is_none() { open(&conn, &k, &out, &mut last, x, y, req); }
                }
                Job::OpenMenu { x, y, req } => open(&conn, &k, &out, &mut last, x, y, req),
                Job::Click { id } => click(&conn, &k, &last, id),
            }
        }
    });
    jtx
}

/// an item's menu shown; none (no menu, or nothing in it to pick): its own, ContextMenu. A left
/// click on a menu-only item whose menu failed did nothing, and an empty menu was dropped (#406)
#[allow(clippy::too_many_arguments)]
fn open(conn: &Connection, k: &Known, out: &Sender<Out>, last: &mut Option<(String, Vec<Entry>)>, x: i32, y: i32, req: u64) {
    match menu(conn, k, true).filter(|e| e.iter().any(|e| !e.separator)) {
        Some(entries) => {
            *last = Some((k.menu.clone().unwrap_or_default(), entries.clone()));
            let _ = out.send(Out::Menu { key: key(k), entries, req });
        }
        None => { let _ = item(conn, k).and_then(|p| p.call_method("ContextMenu", &(x, y)).ok()); }
    }
}

/// a row of the menu shown picked: sent only while the app's menu still has that row there, as it
/// was shown. A menu changed under it (another path, its ids given to other rows) got the click
/// for whatever has that id now (#401)
fn click(conn: &Connection, k: &Known, last: &Option<(String, Vec<Entry>)>, id: i32) {
    let (Some(m), Some((was_path, rows))) = (k.menu.as_ref(), last.as_ref()) else { return };
    let Some(was) = rows.iter().find(|e| e.id == id) else { return };
    let now = if m == was_path { menu(conn, k, false) } else { None };
    if !now.is_some_and(|now| now.iter().any(|e| e.id == id && e.label == was.label && e.enabled && !e.separator)) {
        eprintln!("tray: \"{}\" changed in the app's menu before it was picked: not sent", was.label);
        return;
    }
    if let Ok(p) = Proxy::new(conn, k.bus.as_str(), m.as_str(), "com.canonical.dbusmenu") {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        let _ = p.call_method("Event", &(id, "clicked", Value::from(""), now));
    }
}

fn key(k: &Known) -> String { format!("{}{}", k.bus, k.path) }

fn owner_of(conn: &Connection, bus: &str) -> String {
    if bus.starts_with(':') { return bus.to_string(); }
    Proxy::new(conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus").ok()
        .and_then(|p| p.call::<_, _, String>("GetNameOwner", &(bus,)).ok()).unwrap_or_default()
}

fn item<'a>(conn: &'a Connection, k: &'a Known) -> Option<Proxy<'a>> {
    Proxy::new(conn, k.bus.as_str(), k.path.as_str(), "org.kde.StatusNotifierItem").ok()
}

/// an item's title, status and icon (its themed name, its own theme folder, else its pixels)
/// `fresh`: its icon changed (NewIcon): read again, not the one kept for its name (#409)
fn read(conn: &Connection, k: &mut Known, icons: &Mutex<crate::icons::Icons>, fresh: bool) -> Option<Item> {
    let p = Proxy::new(conn, k.bus.clone(), k.path.clone(), "org.kde.StatusNotifierItem").ok()?;
    let s = |n: &str| p.get_property::<String>(n).unwrap_or_default();
    let (title, status, name, theme) = (s("Title"), s("Status"), s("IconName"), s("IconThemePath"));
    // (who it is, the same each time the app starts: its Id, else its title, else its icon's name)
    let id = [s("Id"), title.clone(), name.clone()].into_iter().find(|x| !x.trim().is_empty()).unwrap_or_else(|| k.bus.clone());
    // (KDE's xwaylandvideobridge: its icon is no app of yours either, and in these sessions the
    // bridge itself is stopped: niri::stop_video_bridge)
    if [&id, &title, &name].iter().any(|x| crate::niri::helper_window(x)) || title.eq_ignore_ascii_case("xwayland video bridge") { crate::niri::stop_video_bridge(); return None; }
    let menu = p.get_property::<OwnedObjectPath>("Menu").ok().map(|m| m.to_string()).filter(|m| m != "/");
    let item_is_menu = p.get_property::<bool>("ItemIsMenu").unwrap_or(false);
    let pixmap_list = p.get_property::<Vec<(i32, i32, Vec<u8>)>>("IconPixmap").ok();
    drop(p);
    k.menu = menu;
    k.item_is_menu = item_is_menu;
    let mut icon = None;
    if !name.is_empty() {
        let Ok(mut icons) = icons.lock() else { return None };
        // (an app that writes its icon's file again under the same name: the kept picture, or a
        // file not found before, went on being shown (#409))
        if fresh { icons.forget(&name, ICON_PX); }
        if !theme.is_empty() {
            icon = ["svg", "png"].iter().map(|e| std::path::PathBuf::from(format!("{theme}/{name}.{e}"))).find(|p| p.is_file())
                .and_then(|f| { let f = f.to_string_lossy().to_string(); if fresh { icons.forget(&f, ICON_PX); } icons.get(&f, ICON_PX).cloned() });
        }
        if icon.is_none() { icon = icons.get(&name, ICON_PX).cloned(); }
    }
    if icon.is_none() { if let Some(list) = &pixmap_list { icon = pixels(list); } }
    // (no picture at all: a plain app icon, else a drawn one, so the cell that can be clicked
    // shows something (#410))
    if icon.is_none() {
        if let Ok(mut icons) = icons.lock() { icon = ["application-x-executable", "applications-other", "application-default-icon"].iter().find_map(|n| icons.get(n, ICON_PX).cloned()); }
    }
    if icon.is_none() { icon = placeholder(); }
    Some(Item { key: key(k), id, title, icon, passive: status == "Passive" })
}

/// a rounded square with a dot in it, in grey: an app that gave no picture
fn placeholder() -> Option<Pixmap> {
    let mut pm = Pixmap::new(ICON_PX, ICON_PX)?;
    let n = ICON_PX as f32;
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    paint.set_color_rgba8(160, 160, 160, 230);
    let mut pb = tiny_skia::PathBuilder::new();
    let (a, b, r) = (n * 0.12, n * 0.88, n * 0.2);
    pb.move_to(a + r, a); pb.line_to(b - r, a); pb.quad_to(b, a, b, a + r); pb.line_to(b, b - r); pb.quad_to(b, b, b - r, b);
    pb.line_to(a + r, b); pb.quad_to(a, b, a, b - r); pb.line_to(a, a + r); pb.quad_to(a, a, a + r, a); pb.close();
    let stroke = tiny_skia::Stroke { width: n * 0.08, ..Default::default() };
    if let Some(path) = pb.finish() { pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None); }
    if let Some(dot) = tiny_skia::PathBuilder::from_circle(n / 2.0, n / 2.0, n * 0.12) { pm.fill_path(&dot, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None); }
    Some(pm)
}

/// the pixels an app sends (ARGB32, big-endian), the size nearest the one drawn, as B, G, R, A
fn pixels(list: &[(i32, i32, Vec<u8>)]) -> Option<Pixmap> {
    // (a size an icon can have, and its pixels all there. The sizes were multiplied as they came:
    // 32768 x 32768 wraps round to nothing, passed as "all there", and the shell went down
    // asking for 4 GB: any app on the session bus could do that)
    let (w, h, data) = list.iter().filter(|(w, h, d)| (1..=1024).contains(w) && (1..=1024).contains(h) && d.len() as u64 >= *w as u64 * *h as u64 * 4)
        .min_by_key(|(w, _, _)| ((*w as i64) - ICON_PX as i64).abs() + if (*w as u32) < ICON_PX { 1000 } else { 0 })?;
    let mut src = Pixmap::new(*w as u32, *h as u32)?;
    for (i, px) in src.data_mut().chunks_exact_mut(4).enumerate() {
        let (a, r, g, b) = (data[i * 4] as u32, data[i * 4 + 1] as u32, data[i * 4 + 2] as u32, data[i * 4 + 3] as u32);
        // (premultiplied, red and blue swapped for the buffers)
        px[0] = (b * a / 255) as u8; px[1] = (g * a / 255) as u8; px[2] = (r * a / 255) as u8; px[3] = a as u8;
    }
    // (kept as it came only when it's the square drawn: a 36 × 72 one was kept, and the bar,
    // which scales by the width, drew it twice as tall over the icons by it. Others fitted in the
    // square, in its middle (#411))
    if *w as u32 == ICON_PX && *h as u32 == ICON_PX { return Some(src); }
    let mut out = Pixmap::new(ICON_PX, ICON_PX)?;
    let k = ICON_PX as f32 / (*w).max(*h) as f32;
    let (dx, dy) = ((ICON_PX as f32 - *w as f32 * k) / 2.0, (ICON_PX as f32 - *h as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    Some(out)
}

/// an item's menu, flattened (a submenu's entries indented under it). `show`: told it's about to be
/// shown, its submenus too, and read again when one of them says it changed: an app that fills a
/// submenu only when asked showed it empty (#404)
fn menu(conn: &Connection, k: &Known, show: bool) -> Option<Vec<Entry>> {
    let m = k.menu.as_ref()?;
    let p = Proxy::new(conn, k.bus.as_str(), m.as_str(), "com.canonical.dbusmenu").ok()?;
    if show { let _ = p.call_method("AboutToShow", &(0i32,)); }
    let get = || -> Option<(Vec<Entry>, Vec<i32>)> {
        let (_rev, layout): (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>)) = p.call("GetLayout", &(0i32, -1i32, Vec::<String>::new())).ok()?;
        let (mut out, mut subs) = (Vec::new(), Vec::new());
        for child in &layout.2 { walk(child, 0, true, &mut out, &mut subs); }
        Some((out, subs))
    };
    let (out, subs) = get()?;
    if !show || subs.is_empty() { return Some(out); }
    let mut again = false;
    for id in subs.iter().take(16) { again |= p.call::<_, _, bool>("AboutToShow", &(*id,)).unwrap_or(false); }
    if again { get().map(|g| g.0) } else { Some(out) }
}

/// `on`: its parents can be picked (a submenu that can't is the same for all in it (#403));
/// `subs`: the submenus met
fn walk(v: &Value, depth: u8, on: bool, out: &mut Vec<Entry>, subs: &mut Vec<i32>) {
    let v = if let Value::Value(inner) = v { inner.as_ref() } else { v };
    let Value::Structure(s) = v else { return };
    let f = s.fields();
    if f.len() < 3 { return; }
    let Value::I32(id) = &f[0] else { return };
    let mut props: HashMap<String, Value> = HashMap::new();
    if let Value::Dict(d) = &f[1] {
        for (k, val) in d.iter() {
            if let Value::Str(k) = k { props.insert(k.to_string(), if let Value::Value(x) = val { (**x).try_clone().unwrap_or(Value::Bool(false)) } else { val.try_clone().unwrap_or(Value::Bool(false)) }); }
        }
    }
    if matches!(props.get("visible"), Some(Value::Bool(false))) { return; }
    let label = match props.get("label") { Some(Value::Str(s)) => s.to_string(), _ => String::new() };
    // ("_File": the underscore marks a shortcut letter; "__" is one underscore)
    let label = label.replace("__", "\u{1}").replace('_', "").replace('\u{1}', "_");
    let separator = matches!(props.get("type"), Some(Value::Str(t)) if t.as_str() == "separator");
    let enabled = on && !matches!(props.get("enabled"), Some(Value::Bool(false)));
    let toggle = match (props.get("toggle-type"), props.get("toggle-state")) {
        (Some(Value::Str(t)), Some(Value::I32(st))) if !t.is_empty() => Some(*st == 1),
        _ => None,
    };
    let sub = matches!(props.get("children-display"), Some(Value::Str(t)) if t.as_str() == "submenu");
    if sub { subs.push(*id); }
    let at = out.len();
    if separator || !label.is_empty() { out.push(Entry { id: *id, label, enabled, separator, toggle, depth }); }
    if let Value::Array(children) = &f[2] { for c in children.iter() { walk(c, depth + 1, enabled, out, subs); } }
    // (a submenu with nothing in it: shown, but not to be picked; one with rows is their heading,
    // menu::paint)
    if sub && out.len() == at + 1 { out[at].enabled = false; }
}

#[cfg(test)]
mod pixel_tests {
    use super::*;

    /// an icon's sizes are what an app says they are: ones that multiply past 32 bits (and so
    /// looked like "no pixels needed") are refused, not asked 4 GB for
    #[test]
    fn sizes_that_wrap_are_refused() {
        assert!(pixels(&[(32768, 32768, vec![0u8; 16])]).is_none());
        assert!(pixels(&[(65536, 65536, Vec::new())]).is_none());
        assert!(pixels(&[(i32::MAX, 2, vec![0u8; 64])]).is_none());
        assert!(pixels(&[(4096, 4096, vec![0u8; 16])]).is_none());
        assert!(pixels(&[(-1, 22, vec![0u8; 16])]).is_none());
        assert!(pixels(&[(2, 2, vec![255u8; 15])]).is_none());
        let ok = pixels(&[(2, 2, vec![255u8; 16])]).expect("a real icon");
        assert_eq!((ok.width(), ok.height()), (ICON_PX, ICON_PX));
    }
}
