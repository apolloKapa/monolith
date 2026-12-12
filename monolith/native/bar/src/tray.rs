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

pub enum Out { Items(Vec<Item>), Menu { key: String, entries: Vec<Entry> } }

pub enum Ev {
    Add(String, String),
    Changed(String, String),
    Gone(String),
    Activate { key: String, x: i32, y: i32 },
    OpenMenu { key: String },
    Click { key: String, id: i32 },
}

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

/// the tray, for good: `ev_rx` takes what happens (registrations, the shell's clicks), `tx` gets
/// the icons and the menus. False when the watcher's name is someone else's (a tray already there)
pub fn run(tx: Sender<Out>, ev_tx: StdSender<Ev>, ev_rx: Receiver<Ev>, text_hex: String) -> bool {
    let list = Arc::new(Mutex::new(Vec::new()));
    let conn = match zbus::blocking::connection::Builder::session().and_then(|b| b.name(WATCHER)).and_then(|b| b.serve_at(WATCHER_PATH, Watcher { tx: ev_tx.clone(), list: list.clone() })).and_then(|b| b.build()) {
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
                    if t.send(Ev::Changed(s.to_string(), p.to_string())).is_err() { return; }
                } else if let Ok((name, _old, new)) = m.body().deserialize::<(String, String, String)>() {
                    if new.is_empty() && t.send(Ev::Gone(name)).is_err() { return; }
                }
            }
        });
    }
    std::thread::spawn(move || {
        let mut icons = crate::icons::Icons::new(&text_hex);
        let mut known: Vec<Known> = Vec::new();
        let mut shown: HashMap<String, Item> = HashMap::new();
        let send_items = |known: &Vec<Known>, shown: &HashMap<String, Item>, tx: &Sender<Out>| {
            let items = known.iter().filter_map(|k| shown.get(&key(k))).cloned().collect();
            tx.send(Out::Items(items)).is_ok()
        };
        for ev in ev_rx {
            match ev {
                Ev::Add(bus, path) => {
                    let owner = owner_of(&conn, &bus);
                    known.retain(|k| !(k.bus == bus && k.path == path));
                    let mut k = Known { bus, path, owner, menu: None, item_is_menu: false };
                    if let Some(i) = read(&conn, &mut k, &mut icons) { shown.insert(key(&k), i); }
                    known.push(k);
                    if let Ok(mut l) = list.lock() { *l = known.iter().map(|k| format!("{}{}", k.bus, k.path)).collect(); }
                    let _ = conn.emit_signal(None::<&str>, WATCHER_PATH, WATCHER, "StatusNotifierItemRegistered", &(known.last().map(|k| format!("{}{}", k.bus, k.path)).unwrap_or_default(),));
                    if !send_items(&known, &shown, &tx) { return; }
                }
                Ev::Changed(sender, path) => {
                    let mut changed = false;
                    for k in known.iter_mut().filter(|k| k.path == path && (k.owner == sender || k.bus == sender)) {
                        if let Some(i) = read(&conn, k, &mut icons) { shown.insert(key(k), i); changed = true; }
                    }
                    if changed && !send_items(&known, &shown, &tx) { return; }
                }
                Ev::Gone(name) => {
                    let before = known.len();
                    known.retain(|k| { let gone = k.bus == name || k.owner == name; if gone { shown.remove(&key(k)); } !gone });
                    if known.len() != before {
                        if let Ok(mut l) = list.lock() { *l = known.iter().map(|k| format!("{}{}", k.bus, k.path)).collect(); }
                        if !send_items(&known, &shown, &tx) { return; }
                    }
                }
                Ev::Activate { key: k, x, y } => {
                    let Some(it) = known.iter().find(|i| key(i) == k) else { continue };
                    // (an item that's only a menu: its menu)
                    if it.item_is_menu || item(&conn, it).and_then(|p| p.call_method("Activate", &(x, y)).ok()).is_none() {
                        if let Some(entries) = menu(&conn, it) { let _ = tx.send(Out::Menu { key: k, entries }); }
                    }
                }
                Ev::OpenMenu { key: k } => {
                    let Some(it) = known.iter().find(|i| key(i) == k) else { continue };
                    if let Some(entries) = menu(&conn, it) { let _ = tx.send(Out::Menu { key: k, entries }); }
                    else { let _ = item(&conn, it).and_then(|p| p.call_method("ContextMenu", &(0i32, 0i32)).ok()); }
                }
                Ev::Click { key: k, id } => {
                    let Some(it) = known.iter().find(|i| key(i) == k) else { continue };
                    let Some(m) = it.menu.as_ref() else { continue };
                    if let Ok(p) = Proxy::new(&conn, it.bus.as_str(), m.as_str(), "com.canonical.dbusmenu") {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
                        let _ = p.call_method("Event", &(id, "clicked", Value::from(""), now));
                    }
                }
            }
        }
    });
    true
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
fn read(conn: &Connection, k: &mut Known, icons: &mut crate::icons::Icons) -> Option<Item> {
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
        if !theme.is_empty() {
            icon = ["svg", "png"].iter().map(|e| std::path::PathBuf::from(format!("{theme}/{name}.{e}"))).find(|p| p.is_file())
                .and_then(|f| icons.get(&f.to_string_lossy(), ICON_PX).cloned());
        }
        if icon.is_none() { icon = icons.get(&name, ICON_PX).cloned(); }
    }
    if icon.is_none() { if let Some(list) = &pixmap_list { icon = pixels(list); } }
    Some(Item { key: key(k), id, title, icon, passive: status == "Passive" })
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
    if *w as u32 == ICON_PX { return Some(src); }
    let mut out = Pixmap::new(ICON_PX, ICON_PX)?;
    let k = ICON_PX as f32 / (*w).max(*h) as f32;
    out.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_scale(k, k), None);
    Some(out)
}

/// an item's menu, flattened (a submenu's entries indented under it)
fn menu(conn: &Connection, k: &Known) -> Option<Vec<Entry>> {
    let m = k.menu.as_ref()?;
    let p = Proxy::new(conn, k.bus.as_str(), m.as_str(), "com.canonical.dbusmenu").ok()?;
    let _ = p.call_method("AboutToShow", &(0i32,));
    let (_rev, layout): (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>)) = p.call("GetLayout", &(0i32, -1i32, Vec::<String>::new())).ok()?;
    let mut out = Vec::new();
    for child in &layout.2 { walk(child, 0, &mut out); }
    Some(out)
}

fn walk(v: &Value, depth: u8, out: &mut Vec<Entry>) {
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
    let enabled = !matches!(props.get("enabled"), Some(Value::Bool(false)));
    let toggle = match (props.get("toggle-type"), props.get("toggle-state")) {
        (Some(Value::Str(t)), Some(Value::I32(st))) if !t.is_empty() => Some(*st == 1),
        _ => None,
    };
    if separator || !label.is_empty() { out.push(Entry { id: *id, label, enabled, separator, toggle, depth }); }
    if let Value::Array(children) = &f[2] { for c in children.iter() { walk(c, depth + 1, out); } }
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
