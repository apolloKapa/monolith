//! Your own icons for your apps (Settings → Apps & startup → App icons, or "Change its icon" in an
//! app's right-click menu): one from your icon pack, from another pack you have, or a picture of
//! yours. Kept in Monolith's settings (icons.apps: the app → the icon, and the name its own goes
//! by), not in a copy of the app's desktop file: that copy went stale with the app's next update.
//!
//! An icon is looked up by its name in many places (the dock, the launcher, the taskbar, widgets,
//! notifications, the lists of windows), so the change is made where they all come: `Icons::get`
//! asks `named` first. An icon two apps share is changed only where the app is known (`of`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde_json::{json, Value};
use tiny_skia::{Pixmap, PixmapMut};

use crate::draw::Painter;
use crate::prefs::{intern, intern_opts, intern_row, Ctl, Hit, Lit, Prefs, Row, Show};

/// before an icon's name: that very icon, not what it was changed to (one app given another's)
pub const OWN: &str = "own:";

type Boxes = Vec<(f32, f32, f32, f32, Hit)>;

#[derive(Default, PartialEq, Debug)]
struct Table { apps: HashMap<String, String>, names: HashMap<String, String> }

static TABLE: RwLock<Option<(Value, Arc<Table>)>> = RwLock::new(None);
/// any app has an icon of yours (most have none: nothing's looked up then)
static ANY: AtomicBool = AtomicBool::new(false);
static READ: AtomicBool = AtomicBool::new(false);

fn plain(id: &str) -> &str { id.strip_suffix(".desktop").unwrap_or(id) }

/// the settings' own map as it's looked up: by the app, and by the names its icon is asked for by
fn table_of(v: &Value) -> Table {
    let mut t = Table::default();
    for (id, x) in v.as_object().into_iter().flatten() {
        let Some(icon) = x["icon"].as_str().filter(|i| !i.is_empty() && i.len() <= 1024) else { continue };
        let icon = format!("{OWN}{icon}");
        t.apps.insert(id.clone(), icon.clone());
        // (an icon of its own: every place that asks for it by name; and by the app's id, which an
        // open window's or a notification's often is)
        if let Some(was) = x["was"].as_str().filter(|w| !w.is_empty()) {
            for n in [was.to_string(), id.clone(), id.to_lowercase()] { t.names.insert(n, icon.clone()); }
        }
    }
    t
}

/// the settings looked at again; true: some app's icon is another one now
pub fn sync() -> bool {
    let now = crate::settings::raw()["icons"]["apps"].clone();
    READ.store(true, Ordering::Release);
    let mut g = TABLE.write().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().map_or(now.as_object().is_none_or(|o| o.is_empty()), |x| x.0 == now) { return false; }
    let t = table_of(&now);
    ANY.store(!t.apps.is_empty(), Ordering::Release);
    *g = Some((now, Arc::new(t)));
    HOMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    true
}

fn table() -> Option<Arc<Table>> {
    if !READ.load(Ordering::Acquire) { sync(); }
    if !ANY.load(Ordering::Acquire) { return None; }
    TABLE.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|t| t.1.clone())
}

/// what an icon's name was changed to
pub fn named(name: &str) -> Option<String> { table()?.names.get(name).cloned() }
/// the icon you gave this app (its desktop file's name)
pub fn of(id: &str) -> Option<String> { if id.is_empty() { return None; } table()?.apps.get(plain(id)).cloned() }

static HOMES: Mutex<Option<HashMap<String, (Option<String>, std::time::Instant)>>> = Mutex::new(None);
trait Clear { fn clear(&mut self); }
impl Clear for Option<HashMap<String, (Option<String>, std::time::Instant)>> { fn clear(&mut self) { *self = None; } }
/// the same, asked by a window's id, which isn't always its desktop file's name (remembered: asked
/// at every drawing)
pub fn of_window(id: &str) -> Option<String> {
    if let Some(x) = of(id) { return Some(x); }
    table()?;
    let mut g = HOMES.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some((x, at)) = m.get(id) { if at.elapsed().as_secs() < 20 { return x.clone(); } }
    let x = of(&crate::appmatch::home(id));
    if m.len() > 400 { m.clear(); }
    m.insert(id.to_string(), (x.clone(), std::time::Instant::now()));
    x
}

/// how many apps have an icon of yours
pub fn count() -> usize { table().map_or(0, |t| t.apps.len()) }

/// where your own pictures are kept (a copy: the one you picked can go): beside the settings
fn own_dir() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/monolith/app-icons") }
/// a picture this shell kept for an app, no longer used: gone (never one from anywhere else)
fn let_go(icon: Option<&str>) {
    let Some(p) = icon.map(Path::new) else { return };
    if p.parent() == Some(own_dir().as_path()) { let _ = std::fs::remove_file(p); }
}

/// an app given an icon (a name, or a file's whole path); None: back to its own. false: it couldn't
/// be kept, and nothing is thrown away (the settings still name the picture before, #1279)
pub fn set(id: &str, icon: Option<&str>) -> bool {
    let id = plain(id);
    let apps = crate::launcher::apps();
    let was = apps.iter().find(|e| e.id == id).map(|e| e.icon.clone()).unwrap_or_default();
    let shared = apps.iter().filter(|e| e.icon == was).count() > 1;
    change(|m| match icon.filter(|i| *i != was) {
        Some(i) => { m.insert(id.to_string(), if shared || was.is_empty() { json!({ "icon": i }) } else { json!({ "icon": i, "was": was }) }); }
        None => { m.remove(id); }
    })
}

/// every app back to its own
pub fn reset() -> bool { change(|m| m.clear()) }

/// the apps' icons changed, from what's in the file this moment (#1280); once that's kept, the
/// pictures nothing uses any more go
fn change(how: impl FnOnce(&mut serde_json::Map<String, Value>)) -> bool {
    let gone = crate::settings::alter(|v| {
        let icons = |m: &serde_json::Map<String, Value>| m.values().filter_map(|x| x["icon"].as_str()).map(String::from).collect::<HashSet<_>>();
        let mut m = v["icons"]["apps"].as_object().cloned().unwrap_or_default();
        let before = icons(&m);
        how(&mut m);
        let now = icons(&m);
        if !v["icons"].is_object() { v["icons"] = json!({}); }
        if m.is_empty() { if let Some(o) = v["icons"].as_object_mut() { o.remove("apps"); } } else { v["icons"]["apps"] = Value::Object(m); }
        before.difference(&now).cloned().collect::<Vec<_>>()
    });
    for x in gone.iter().flatten() { let_go(Some(x)); }
    gone.is_some()
}

/// said when a change couldn't be kept
pub fn not_kept() {
    crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-error", crate::i18n::tr("The icon couldn't be saved"), crate::i18n::tr("Your settings file couldn't be written. The icons stay as they were.")]).spawn());
}

/// a picture of yours as an app's icon: a copy of it kept (SVG and PNG as they are, the others
/// made a PNG). None: it can't be read as a picture
pub fn picture(id: &str, from: &Path) -> Option<String> {
    let m = std::fs::metadata(from).ok()?;
    if !m.is_file() || m.len() > 32 * 1024 * 1024 { return None; }
    let ext = from.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let dir = own_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let name: String = plain(id).chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '_' }).take(80).collect();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let keep = matches!(ext.as_str(), "svg" | "png") && crate::icons::file(&from.to_path_buf(), 64).is_some();
    // (a name of its own each time: the pictures drawn before are kept by their file's name)
    let to = dir.join(format!("{name}-{stamp}.{}", if keep { ext.as_str() } else { "png" }));
    if keep { std::fs::copy(from, &to).ok()?; }
    else {
        let mut v = crate::wall::render(&from.to_path_buf(), 256, 256)?;
        for px in v.chunks_exact_mut(4) { px.swap(0, 2); }
        Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(256, 256)?)?.save_png(&to).ok()?;
    }
    Some(to.to_string_lossy().into_owned())
}

// ── the icons there are ──

/// an icon in a pack: its name, its best file, the file that really is (packs give one drawing many
/// names), what kind of thing it's for
#[derive(Clone, Debug)]
struct Found { name: String, file: String, real: String, cat: u8 }

const CATS: &[(Lit, &str)] = &[(Lit::S("0"), "Apps"), (Lit::S("1"), "Folders"), (Lit::S("2"), "Devices"), (Lit::S("3"), "Files"), (Lit::S("4"), "Symbols")];

/// which of CATS a pack's folder is for, by its path ("apps/scalable", "48x48/places")
fn cat_of(dir: &str) -> u8 {
    for part in dir.split('/') {
        match part { "apps" | "applications" | "categories" | "preferences" | "legacy" => return 0, "places" | "folders" => return 1, "devices" => return 2, "mimetypes" | "mimes" => return 3, _ => {} }
    }
    4
}

/// every icon of these packs, the first pack's first (`alone`: this pack only, not those it leans on)
fn listed(pack: &str, alone: bool) -> Vec<Found> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut best: Vec<(Found, u32, usize)> = Vec::new();
    for (k, (dir, size)) in crate::icons::folders(pack, alone).into_iter().enumerate() {
        let cat = cat_of(&dir.1);
        let turn = dir.2;
        let _ = k;
        for f in std::fs::read_dir(&dir.0).into_iter().flatten().flatten() {
            let file = f.file_name().to_string_lossy().into_owned();
            let Some((name, ext)) = file.rsplit_once('.') else { continue };
            if !matches!(ext, "svg" | "png") || name.is_empty() { continue; }
            // (a link to nothing is no icon: it stood in for the good one of a pack further on (#1281))
            if f.file_type().is_ok_and(|t| t.is_symlink()) && !f.path().is_file() { continue; }
            let cat = if name.ends_with("-symbolic") { 4 } else { cat };
            let new = || Found { name: name.to_string(), file: format!("{}/{file}", dir.0), real: String::new(), cat };
            match at.get(name) {
                None => { at.insert(name.to_string(), best.len()); best.push((new(), size, turn)); }
                // (the same pack's bigger one; an app's before a symbol of the same name)
                Some(&i) => { let b = &mut best[i]; if b.2 == turn && (cat < b.0.cat || (cat == b.0.cat && size > b.1)) { *b = (new(), size, turn); } }
            }
        }
    }
    let mut out: Vec<Found> = best.into_iter().map(|b| b.0).collect();
    for f in &mut out { f.real = std::fs::canonicalize(&f.file).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| f.file.clone()); }
    out.retain(|f| Path::new(&f.real).is_file());
    out.sort_by_cached_key(|f| f.name.to_lowercase());
    out
}

/// the ones to show: this kind of thing, or what's typed (in every kind); those that look like the
/// app's own first. A drawing once, whatever names it has
fn picked(all: &[Found], cat: u8, typed: &str, app: (&str, &str, &str)) -> Vec<usize> {
    let q: Vec<String> = typed.to_lowercase().split_whitespace().map(String::from).collect();
    let (id, name, icon) = app;
    let mut own: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(String::from).collect();
    own.extend(plain(id).to_lowercase().rsplit('.').next().map(String::from));
    if !icon.starts_with('/') { own.push(icon.to_lowercase()); }
    own.retain(|w| w.chars().count() >= 3 && !matches!(w.as_str(), "the" | "app" | "for" | "and" | "desktop" | "client" | "launcher" | "editor" | "viewer" | "manager"));
    let mut l: Vec<(u8, usize)> = all.iter().enumerate().filter_map(|(i, f)| {
        let n = f.name.to_lowercase();
        if q.is_empty() && f.cat != cat { return None; }
        if !q.iter().all(|w| n.contains(w.as_str())) { return None; }
        let rank = if f.name == icon { 0 } else if !q.is_empty() { if n.starts_with(&q[0]) { 1 } else { 2 } } else if own.iter().any(|w| n.contains(w.as_str())) { 1 } else { 2 };
        Some((rank, i))
    }).collect();
    l.sort();
    let mut seen = HashSet::new();
    l.into_iter().map(|x| x.1).filter(|&i| seen.insert(all[i].real.as_str())).collect()
}

// ── the page ──

/// what's typed to find an app, and an icon; only the changed apps shown; the app being given one
pub static FIND_APP: Mutex<String> = Mutex::new(String::new());
pub static FIND_ICON: Mutex<String> = Mutex::new(String::new());
pub static ONLY: AtomicBool = AtomicBool::new(false);
static APP: Mutex<Option<String>> = Mutex::new(None);
static CAT: AtomicUsize = AtomicUsize::new(0);
/// the pack looked through (empty: yours)
static PACK: Mutex<String> = Mutex::new(String::new());
/// how far down the apps were when one was picked
pub static BACK: Mutex<f32> = Mutex::new(0.0);

fn held<T: Clone>(m: &Mutex<T>) -> T { m.lock().unwrap_or_else(|e| e.into_inner()).clone() }
fn put<T>(m: &Mutex<T>, v: T) { *m.lock().unwrap_or_else(|e| e.into_inner()) = v; }

pub fn chosen() -> Option<String> { held(&APP) }
/// the app to give an icon to (None: the list of them)
pub fn choose(id: Option<&str>) { put(&APP, id.map(|i| plain(i).to_string())); put(&FIND_ICON, String::new()); CAT.store(0, Ordering::Relaxed); }
/// the page left: it begins with the apps next time
pub fn fresh() { put(&crate::winalpha::FIND, String::new()); put(&crate::apprules::FIND, String::new()); put(&crate::apprules::OPEN, String::new()); choose(None); put(&FIND_APP, String::new()); put(&PACK, String::new()); ONLY.store(false, Ordering::Relaxed); }

fn entry(id: &str) -> Option<crate::launcher::Entry> { crate::pages::all_apps().into_iter().find(|e| e.id == id) }

pub fn value(key: &str) -> Option<Value> {
    Some(match key {
        "appicon:find" => held(&FIND_APP).into(),
        "appicon:name" => held(&FIND_ICON).into(),
        "appicon:cat" => CAT.load(Ordering::Relaxed).to_string().into(),
        "appicon:pack" => held(&PACK).into(),
        _ => return None,
    })
}
/// one of the page's own settings (none is kept in the file); true: it was one
pub fn put_value(key: &str, v: &Value) -> bool {
    let t = v.as_str().unwrap_or("");
    match key {
        "appicon:find" => put(&FIND_APP, t.into()),
        "appicon:name" => put(&FIND_ICON, t.into()),
        "appicon:cat" => CAT.store(t.parse().unwrap_or(0), Ordering::Relaxed),
        "appicon:pack" => put(&PACK, t.into()),
        _ => return false,
    }
    true
}

pub fn rows() -> Vec<&'static Row> {
    crate::pages::themes_open();
    let row = |key: &'static str, icon: &'static str, title: &'static str, desc: &'static str, ctl: Ctl| intern_row(Row { page: "AppIcons", key, def: Lit::S(""), icon, title, desc, ctl, show: Show::Always });
    let part = |k: &'static str| intern_row(Row { page: "AppIcons", key: "", def: Lit::Null, icon: "", title: "", desc: "", ctl: Ctl::Custom(k), show: Show::Always });
    if chosen().is_none_or(|id| entry(&id).is_none()) {
        return vec![
            row("", "deployed_code", "App icons", "Pick an app to give it another icon. The launcher, the dock, the taskbar and notifications all show it", if count() > 0 {
                Ctl::Buttons(&[crate::prefs::Btn { label: "All back to their own", icon: "restart_alt", act: "appicon.reset", primary: false, danger: false }])
            } else { Ctl::Buttons(&[]) }),
            row("appicon:find", "", "", "", Ctl::Field { placeholder: "Find an app" }),
            part("appicon:apps"),
        ];
    }
    let mut out = vec![part("appicon:head")];
    // (another pack you have, for this one icon)
    // (always there: it came in once the packs were read, and what's under it moved from under the pointer)
    out.push(row("appicon:pack", "interests", "Icon pack", "Take this icon from another pack you have; the others stay as they are", Ctl::Choice(intern_opts(packs()))));
    out.push(row("appicon:cat", "category", "Kind of icon", "What the icons are made for", Ctl::Choice(CATS)));
    out.push(row("appicon:name", "", "", "", Ctl::Field { placeholder: "Find an icon by its name" }));
    out.push(part("appicon:grid"));
    out
}

/// the packs there are to take one from: yours first (its name's kept empty: another one later is
/// yours then)
fn packs() -> Vec<(String, String)> {
    crate::pages::themes_open();
    let t = crate::pages::themes_now();
    let title = |n: &str| t.icons.iter().find(|i| i.0 == n).map_or(n.to_string(), |i| i.1.clone());
    let mut out = vec![(String::new(), if t.icon_theme.is_empty() { crate::i18n::tr("Yours").to_string() } else { title(&t.icon_theme) })];
    out.extend(t.icons.iter().filter(|i| i.0 != t.icon_theme).map(|i| (i.0.clone(), i.1.clone())));
    out
}

// (a pack's icons, read on a thread: thousands of files)
type List = (String, Arc<Vec<Found>>);
static LIST: Mutex<Option<List>> = Mutex::new(None);
static ASKED: Mutex<Option<String>> = Mutex::new(None);
fn list(pack: &str) -> Option<Arc<Vec<Found>>> {
    if let Some((p, l)) = LIST.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { if p == pack { return Some(l.clone()); } }
    let mut a = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if a.as_deref() == Some(pack) { return None; }
    *a = Some(pack.to_string());
    let pack = pack.to_string();
    std::thread::spawn(move || {
        let l = if pack.is_empty() { listed(&crate::icons::current(), false) } else { listed(&pack, true) };
        *LIST.lock().unwrap_or_else(|e| e.into_inner()) = Some((pack.clone(), Arc::new(l)));
        let mut a = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if a.as_deref() == Some(pack.as_str()) { *a = None; }
        drop(a);
        crate::pages::redraw_listed();
    });
    None
}

// (the pictures shown, drawn on a thread: a screenful of SVGs took a tenth of a second)
type Key = (String, u32, u32);
#[derive(Default)]
struct Pics { have: HashMap<Key, Option<Arc<Pixmap>>>, order: VecDeque<Key>, want: Vec<Key>, busy: bool }
static PICS: Mutex<Option<Pics>> = Mutex::new(None);
const KEPT: usize = 700;
fn ink() -> u32 { let ((r, g, b), k) = crate::icons::ink_now(); (r as u32) << 16 | (g as u32) << 8 | b as u32 | (k as u32) << 24 }
fn pics<R>(f: impl FnOnce(&mut Pics) -> R) -> R { let mut g = PICS.lock().unwrap_or_else(|e| e.into_inner()); f(g.get_or_insert_with(Pics::default)) }
/// let go with the pages' other pictures, a while after Settings closed; the pack's list too
fn rest() { pics(|p| { p.have.clear(); p.order.clear(); p.want.clear(); }); LIST.lock().unwrap_or_else(|e| e.into_inner()).take(); }

/// an icon (a name, or a file) as it'll be shown; Err: on its way, and it's in `miss`
fn pic(name: &str, px: u32, miss: &mut Vec<Key>) -> Option<Option<Arc<Pixmap>>> {
    let k = (name.to_string(), px, ink());
    let got = pics(|p| p.have.get(&k).cloned());
    if got.is_none() { miss.push(k); }
    got
}
/// what this drawing still misses: asked for, instead of what an earlier one did
fn want(miss: Vec<Key>) {
    crate::pages::rests(rest);
    let start = pics(|p| { p.want = miss; p.want.reverse(); !p.want.is_empty() && !std::mem::replace(&mut p.busy, true) });
    if !start { return; }
    std::thread::spawn(|| {
        let mut icons = crate::icons::Icons::new("#ffffff");
        let mut said = std::time::Instant::now();
        let mut unsaid = false;
        loop {
            let Some(k) = pics(|p| { let k = p.want.pop(); if k.is_none() { p.busy = false; } k }) else { break };
            let got = if k.0.starts_with('/') { crate::icons::shown(Path::new(&k.0), k.1) } else { icons.get(&k.0, k.1).cloned() };
            pics(|p| {
                if p.have.insert(k.clone(), got.map(Arc::new)).is_none() { p.order.push_back(k); }
                while p.order.len() > KEPT { if let Some(old) = p.order.pop_front() { p.have.remove(&old); } }
            });
            unsaid = true;
            if said.elapsed().as_millis() > 60 { crate::pages::redraw_listed(); said = std::time::Instant::now(); unsaid = false; }
        }
        if unsaid { crate::pages::redraw_listed(); }
    });
}

fn fade(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the app looked for, as typed
pub(crate) fn looked_for(t: &str) { put(&FIND_APP, t.into()); }

/// what's being typed in a box of the page, or what was
pub(crate) fn typed(st: &Prefs, key: &str, kept: &Mutex<String>) -> String {
    st.rows.iter().position(|r| r.key == key).and_then(|i| st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone())).unwrap_or_else(|| held(kept)).trim().to_lowercase()
}

/// a part of the page; its height
#[allow(clippy::too_many_arguments)]
pub fn part(k: &str, p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Boxes) -> f32 {
    match k { "appicon:apps" => apps(p, pm, x, y, w, s, st, hits), "appicon:head" => head(p, pm, x, y, w, s, st, hits), _ => grid(p, pm, x, y, w, s, st, hits) }
}

/// a tile of either grid: lit under the pointer, ringed when it's the one, its picture and its name
#[allow(clippy::too_many_arguments)]
fn tile(p: &mut Painter, pm: &mut PixmapMut, at: (f32, f32, f32, f32), s: f32, pic: Option<Option<Arc<Pixmap>>>, px: f32, name: &str, hot: bool, on: bool) {
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let (x, y, w, h) = at;
    let r = 14.0;
    if hot || on { crate::prefs::boxed(pm, x + 2.0, y + 2.0, w - 4.0, h - 4.0, r, if hot { crate::draw::lerp(high, highest, 0.7) } else { high }, if on { 2.0 } else { 0.0 }, accent, s); }
    let (cx, top) = (x + w / 2.0, y + 12.0);
    match pic {
        Some(Some(ic)) => crate::draw::blit_over(pm, &ic, (cx * s - ic.width() as f32 / 2.0).round() as i32, (top * s).round() as i32, None),
        // (no such icon: a sign for it. On its way: a quiet plate where it'll be)
        Some(None) => crate::cc::glyph_f(p, pm, "deployed_code", cx, top + px / 2.0, px * 0.7, sub, s, false),
        None => Painter::pill(pm, (cx - px / 2.0) * s, top * s, px * s, px * s, px * 0.28 * s, fade(highest, 0.5)),
    }
    let t = p.fit(name, 10.5 * s, if on { 5 } else { 0 }, (w - 12.0) * s);
    let tw = p.width_k(&t, 10.5 * s, if on { 5 } else { 0 }) / s;
    p.text_k(pm, &t, (cx - tw / 2.0) * s, (top + px + 14.0) * s, 10.5 * s, if on { text } else { crate::draw::lerp(sub, text, hot as u8 as f32) }, if on { 5 } else { 0 });
}

/// a grid's places: how many across, and the rows that can be seen
fn seen(pm: &Option<&mut PixmapMut>, y: f32, s: f32, h: f32, rows: usize) -> std::ops::Range<usize> {
    let Some(pm) = pm else { return 0..0 };
    let a = ((-y) / h).floor().max(0.0) as usize;
    let b = ((pm.height() as f32 / s - y) / h).ceil().max(0.0) as usize;
    a.min(rows)..b.min(rows)
}

#[allow(clippy::too_many_arguments)]
fn apps(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Boxes) -> f32 {
    let q = typed(st, "appicon:find", &FIND_APP);
    let only = ONLY.load(Ordering::Relaxed);
    let l: Vec<crate::launcher::Entry> = crate::pages::all_apps().into_iter().filter(|a| (q.is_empty() || a.name.to_lowercase().contains(&q) || a.id.to_lowercase().contains(&q)) && (!only || of(&a.id).is_some())).collect();
    if l.is_empty() {
        let sub = crate::pages::tones(p).4;
        if let Some(pm) = pm { p.text_k(pm, if only && q.is_empty() { "No app has an icon of yours yet" } else { "No app matches" }, (x + 6.0) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let (ch, px) = (92.0, 44.0);
    let cols = ((w / 108.0).floor() as usize).max(3);
    let cw = w / cols as f32;
    let rows = l.len().div_ceil(cols);
    let mut miss = Vec::new();
    for r in seen(&pm, y, s, ch, rows) {
        for (c, a) in l.iter().skip(r * cols).take(cols).enumerate() {
            let at = (x + c as f32 * cw, y + r as f32 * ch, cw, ch);
            let hit = Hit::Set("appicon:app", intern(&a.id));
            let own = of(&a.id);
            let pic_ = pic(own.as_deref().unwrap_or(&a.icon), (px * s).round() as u32, &mut miss);
            // (yours isn't there any more: its own, as everywhere)
            let pic_ = if own.is_some() && matches!(pic_, Some(None)) { pic(&a.icon, (px * s).round() as u32, &mut miss) } else { pic_ };
            if let Some(pm) = pm.as_deref_mut() {
                tile(p, pm, at, s, pic_, px, &a.name, st.hover.as_ref() == Some(&hit), false);
                // (one you changed: a dot)
                if own.is_some() { let d = 8.0; let a = p.colors.accent; Painter::pill(pm, (at.0 + cw / 2.0 + px / 2.0 - 2.0) * s, (at.1 + 9.0) * s, d * s, d * s, d / 2.0 * s, a); }
            }
            hits.push((at.0, at.1, at.2, at.3, hit));
        }
    }
    if pm.is_some() { want(miss); }
    rows as f32 * ch
}

/// the app being given an icon: back to the list, its icon now and where it's from, a picture of
/// yours, its own back
#[allow(clippy::too_many_arguments)]
fn head(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Boxes) -> f32 {
    const H: f32 = 96.0;
    let Some(a) = chosen().and_then(|id| entry(&id)) else { return 0.0 };
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let own = of(&a.id);
    let back = Hit::Set("appicon:app", "");
    if let Some(pm) = pm.as_deref_mut() {
        let (ow, oc) = crate::draw::outline(text, accent);
        crate::prefs::boxed(pm, x, y, w, H, 16.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
        if st.hover.as_ref() == Some(&back) { Painter::pill(pm, (x + 10.0) * s, (y + 28.0) * s, 40.0 * s, 40.0 * s, 20.0 * s, highest); }
        crate::cc::glyph_f(p, pm, "arrow_back", x + 30.0, y + H / 2.0, 22.0, text, s, false);
        let px = (64.0 * s).round() as u32;
        let ic = own.as_deref().and_then(|o| crate::notify::app_icon(o, px)).or_else(|| crate::pages::app_icon(p, &a.icon, px));
        if let Some(ic) = ic { crate::draw::blit_over(pm, &ic, ((x + 62.0) * s).round() as i32, ((y + 16.0) * s).round() as i32, None); }
    }
    hits.push((x + 6.0, y + 24.0, 48.0, 48.0, back));
    // (its buttons at the right, the words in what's left)
    let mid = y + H / 2.0;
    let mut bx = x + w - 14.0;
    if own.is_some() {
        let bw = crate::prefs::button_w(p, "Back to its own", "restart_alt", s);
        bx -= bw;
        crate::pages::press(p, pm.as_deref_mut(), bx, mid, "Back to its own", "restart_alt", false, Hit::Set("act", "appicon.own"), st, hits, s);
        bx -= 8.0;
    }
    let bw = crate::prefs::button_w(p, "Your own picture…", "image", s);
    bx -= bw;
    crate::pages::press(p, pm.as_deref_mut(), bx, mid, "Your own picture…", "image", false, Hit::Set("act", "appicon.picture"), st, hits, s);
    if let Some(pm) = pm {
        let tx = x + 142.0;
        let room = (bx - 12.0 - tx).max(20.0) * s;
        let name = p.fit(&a.name, 15.0 * s, 5, room);
        p.text_k(pm, &name, tx * s, (mid - 10.0) * s, 15.0 * s, text, 5);
        // (an icon pointed at: its whole name, which its tile has no room for)
        let over = match st.hover.as_ref() { Some(Hit::Set("appicon:pick", n)) => Some(if n.starts_with('/') { n.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map_or(*n, |f| f.0) } else { n }), _ => None };
        let says = if let Some(n) = over { format!("→ {n}") } else { match own.as_deref().and_then(|o| o.strip_prefix(OWN)) {
            None => crate::i18n::tr("Its own icon").to_string(),
            Some(o) if Path::new(o).parent() == Some(own_dir().as_path()) => crate::i18n::tr("Your own picture").to_string(),
            Some(o) => Path::new(o).file_stem().filter(|_| o.starts_with('/')).map_or(o.to_string(), |f| f.to_string_lossy().into_owned()),
        } };
        let says = p.fit(&says, 12.0 * s, 0, room);
        p.text_k(pm, &says, tx * s, (mid + 12.0) * s, 12.0 * s, sub, 0);
    }
    H
}

/// every icon of the pack: a click gives it to the app
#[allow(clippy::too_many_arguments)]
fn grid(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Boxes) -> f32 {
    let Some(a) = chosen().and_then(|id| entry(&id)) else { return 0.0 };
    let sub = crate::pages::tones(p).4;
    let pack = held(&PACK);
    let Some(all) = list(&pack) else {
        if let Some(pm) = pm { p.text_k(pm, "Looking through the icons…", (x + 6.0) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    };
    let q = typed(st, "appicon:name", &FIND_ICON);
    let cat = CAT.load(Ordering::Relaxed) as u8;
    // (worked out once for what's asked: the page is drawn many times a second while it moves)
    type Shown = (String, usize, std::rc::Rc<Vec<usize>>);
    thread_local! { static SHOWN: std::cell::RefCell<Option<Shown>> = const { std::cell::RefCell::new(None) }; }
    let key = format!("{pack}\u{1}{cat}\u{1}{q}\u{1}{}", a.id);
    let l = SHOWN.with(|c| {
        let mut c = c.borrow_mut();
        let at = Arc::as_ptr(&all) as usize;
        if c.as_ref().is_none_or(|x| x.0 != key || x.1 != at) { *c = Some((key, at, std::rc::Rc::new(picked(&all, cat, &q, (&a.id, &a.name, &a.icon))))); }
        c.as_ref().map(|x| x.2.clone()).unwrap_or_default()
    });
    if l.is_empty() {
        if let Some(pm) = pm { p.text_k(pm, if q.is_empty() { "This pack has none of these" } else { "No icon matches" }, (x + 6.0) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    let now = of(&a.id).map_or(a.icon.clone(), |o| o[OWN.len()..].to_string());
    let (ch, px) = (88.0, 44.0);
    let cols = ((w / 92.0).floor() as usize).max(3);
    let cw = w / cols as f32;
    let rows = l.len().div_ceil(cols);
    let mut miss = Vec::new();
    for r in seen(&pm, y, s, ch, rows) {
        for (c, &i) in l.iter().skip(r * cols).take(cols).enumerate() {
            let f = &all[i];
            let at = (x + c as f32 * cw, y + r as f32 * ch, cw, ch);
            // (yours by its name: the same one from the next pack you use. Another pack's by its file)
            let what = if pack.is_empty() { &f.name } else { &f.file };
            let hit = Hit::Set("appicon:pick", intern(what));
            let pic_ = pic(&f.file, (px * s).round() as u32, &mut miss);
            if let Some(pm) = pm.as_deref_mut() { tile(p, pm, at, s, pic_, px, &f.name, st.hover.as_ref() == Some(&hit), *what == now); }
            hits.push((at.0, at.1, at.2, at.3, hit));
        }
    }
    if pm.is_some() { want(miss); }
    rows as f32 * ch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_icon_is_known_by_the_app_and_by_its_name() {
        let t = table_of(&json!({
            "org.gnome.Nautilus": { "icon": "folder-blue", "was": "nautilus-own" },
            "game-one": { "icon": "/a/b.png" },
            "empty": { "icon": "" }, "odd": 3,
        }));
        assert_eq!(t.apps.len(), 2);
        assert_eq!(t.apps["org.gnome.Nautilus"], "own:folder-blue");
        for n in ["nautilus-own", "org.gnome.Nautilus", "org.gnome.nautilus"] { assert_eq!(t.names[n], "own:folder-blue", "{n}"); }
        // (its icon is another app's too: only where the app is known)
        assert!(!t.names.contains_key("game-one"));
        assert_eq!(t.apps["game-one"], "own:/a/b.png");
        assert_eq!(table_of(&Value::Null), Table::default());
    }

    #[test]
    fn the_icons_like_the_apps_own_come_first_and_each_drawing_once() {
        let f = |name: &str, real: &str, cat: u8| Found { name: name.into(), file: format!("/p/{name}.svg"), real: real.into(), cat };
        let all = vec![f("aa", "1", 0), f("browser", "2", 0), f("firefox", "2", 0), f("firefox-dev", "3", 0), f("folder", "4", 1), f("zz", "5", 0)];
        let names = |l: Vec<usize>| l.into_iter().map(|i| all[i].name.as_str()).collect::<Vec<_>>();
        let app = ("org.mozilla.firefox.desktop", "Firefox Web Browser", "firefox");
        assert_eq!(names(picked(&all, 0, "", app)), ["firefox", "firefox-dev", "aa", "zz"]);
        assert_eq!(names(picked(&all, 1, "", app)), ["folder"]);
        // (typed: every kind, and the other name of a drawing finds it)
        assert_eq!(names(picked(&all, 0, "fold", app)), ["folder"]);
        assert_eq!(names(picked(&all, 3, "brow", app)), ["browser"]);
        assert!(picked(&all, 0, "nothing", app).is_empty());
    }

    /// this test again in a program and a home of its own (false: that was done, with this one's answer)
    fn in_own_home(test: &str) -> bool {
        if std::env::var_os("MONOLITH_ICON_TEST").is_some() { return true; }
        let home = std::env::temp_dir().join(format!("monolith-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("appicons::tests::{test}")])
            .env("HOME", &home).env("XDG_CONFIG_HOME", home.join(".config")).env("XDG_DATA_HOME", home.join(".local/share")).env("MONOLITH_ICON_TEST", "1").status().unwrap().success();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(ok);
        false
    }

    #[test]
    fn a_link_to_nothing_hides_no_icon() {
        if !in_own_home("a_link_to_nothing_hides_no_icon") { return; }
        let d = PathBuf::from(std::env::var("HOME").unwrap()).join(".local/share/icons");
        for (p, up) in [("Test-Mine", "Test-Base"), ("Test-Base", "")] {
            std::fs::create_dir_all(d.join(p).join("apps/scalable")).unwrap();
            std::fs::write(d.join(p).join("index.theme"), format!("[Icon Theme]\nName={p}\nInherits={up}\nDirectories=apps/scalable\n\n[apps/scalable]\nSize=64\nType=Scalable\n")).unwrap();
        }
        let good = d.join("Test-Base/apps/scalable/monolith-sample.svg");
        std::fs::write(&good, "<svg/>").unwrap();
        let found = || listed("Test-Mine", false).into_iter().filter(|f| f.name == "monolith-sample").map(|f| PathBuf::from(f.file)).collect::<Vec<_>>();
        assert_eq!(found(), [good.clone()]);
        std::os::unix::fs::symlink("/nowhere/x.svg", d.join("Test-Mine/apps/scalable/monolith-sample.svg")).unwrap();
        assert_eq!(found(), [good]);
    }

    #[test]
    fn icons_given_and_taken_keep_the_pictures_still_used() {
        if !in_own_home("icons_given_and_taken_keep_the_pictures_still_used") { return; }
        let conf = PathBuf::from(std::env::var("HOME").unwrap()).join(".config/monolith");
        std::fs::create_dir_all(own_dir()).unwrap();
        let pic = |n: &str| { let p = own_dir().join(n); std::fs::write(&p, "x").unwrap(); p };
        let (a, b, c) = (pic("a.png"), pic("b.png"), pic("c.png"));
        let s = |p: &Path| p.to_str().unwrap().to_string();
        // (one straight after the other: both are there (#1280))
        assert!(set("a.desktop", Some(&s(&a))) && set("b.desktop", Some(&s(&b))) && set("b2", Some(&s(&b))));
        let now = || crate::settings::raw()["icons"]["apps"].as_object().map_or(0, |m| m.len());
        assert_eq!(now(), 3);
        // (a picture goes once nothing uses it)
        assert!(set("b2", None) && b.exists() && set("a", Some(&s(&c))));
        assert!(!a.exists() && c.exists());
        // (it couldn't be kept: the pictures stay (#1279))
        let kept = std::fs::read(conf.join("next.json")).unwrap();
        std::fs::write(conf.join("next.json"), "broken").unwrap();
        assert!(!set("a", Some("folder")) && !reset() && b.exists() && c.exists());
        std::fs::write(conf.join("next.json"), kept).unwrap();
        crate::settings::changed();
        assert!(reset() && !b.exists() && !c.exists() && now() == 0);
    }

    #[test]
    fn folders_say_what_theyre_for() {
        for (d, c) in [("apps/scalable", 0), ("48x48/apps", 0), ("places/symbolic", 1), ("22x22/devices", 2), ("scalable/mimetypes", 3), ("actions/16", 4), ("", 4)] { assert_eq!(cat_of(d), c, "{d}"); }
    }
}
