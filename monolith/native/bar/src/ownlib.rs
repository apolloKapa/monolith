//! Your own widgets, saved: each a file in ~/.config/monolith/widgets, and from then on a look of
//! "Your own" (its id: "own:<file>:<what's in it>") to add as often as you like, on any screen or
//! the lock screen. One put on the desktop is a copy: changing or removing the saved one leaves it.
//! Export writes one with its pictures in it, for somebody else; import reads such a file. What
//! comes in is a stranger's: only settings the editor itself has, in their own limits, its pictures
//! drawn anew, no files or places of this computer, and what its buttons would run only after a yes.

use crate::wspec::{self, Ctl, Face, Opt};
use crate::wcustom::{self, KIND, MOST};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PRE: &str = "own:";
const VERSION: u64 = 1;
/// a file larger than this isn't read, and no more pictures than this
const LARGEST: u64 = 24 << 20;
const PICTURES: usize = 12;
const WORDS: usize = 600;
const COMMAND: usize = 400;
/// what a file is called at its end
pub const END: &str = "monolith-widget.json";

/// what the editor asks the shell for: a file to read, one to write this item to
#[derive(Clone, PartialEq, Debug)]
pub enum Ask { In, Out(Value) }
/// a dialog that ended: the widget that came (its look's id), or nothing
pub static DONE: Mutex<Vec<Option<&'static str>>> = Mutex::new(Vec::new());

struct One { stem: String, name: String, face: &'static Face, opts: Value, when: std::time::SystemTime }
static LIST: Mutex<Option<Vec<One>>> = Mutex::new(None);

#[cfg(test)]
thread_local! { /// a test's own folder (none: nothing saved, and never the real one)
    static HERE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
fn dir() -> PathBuf { HERE.with(|h| h.borrow().clone()).unwrap_or_else(|| "/nonexistent".into()) }
#[cfg(not(test))]
fn dir() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/monolith/widgets") }
/// read again at the next look (files may have been put there by hand)
pub fn forget() { *LIST.lock().unwrap_or_else(|e| e.into_inner()) = None; }

/// a look as the editor's lists have it. They keep names for good, so each is kept once
fn face_made(stem: &str, name: &str, (w, h): (f32, f32), opts: &Value) -> &'static Face {
    static KEPT: Mutex<Vec<(String, &'static Face)>> = Mutex::new(Vec::new());
    let id = format!("{PRE}{stem}:{:x}", hash(&format!("{name} {w} {h} {opts}")));
    let mut g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = g.iter().find(|x| x.0 == id) { return x.1; }
    let still = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let f: &'static Face = Box::leak(Box::new(Face { id: still(id.clone()), name: still(crate::i18n::theirs(name)), aspect: None, size: Some((w as u32, h as u32)) }));
    g.push((id, f));
    f
}
fn hash(s: &str) -> u64 { use std::hash::{Hash, Hasher}; let mut h = std::hash::DefaultHasher::new(); s.hash(&mut h); h.finish() }

fn read_one(p: &Path) -> Option<One> {
    let md = std::fs::metadata(p).ok()?;
    if md.len() > LARGEST { return None; }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
    if !v["opts"]["pieces"].is_array() { return None; }
    let stem = p.file_stem()?.to_str()?.to_string();
    let name = v["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(&stem).to_string();
    let size = wspec::clamp(KIND, "", v["w"].as_f64().unwrap_or(320.0) as f32, v["h"].as_f64().unwrap_or(150.0) as f32);
    Some(One { face: face_made(&stem, &name, size, &v["opts"]), stem, name, opts: v["opts"].clone(), when: md.modified().unwrap_or(std::time::UNIX_EPOCH) })
}
fn with<R>(f: impl FnOnce(&Vec<One>) -> R) -> R {
    let mut g = LIST.lock().unwrap_or_else(|e| e.into_inner());
    // (tests side by side: each its own folder)
    if cfg!(test) { *g = None; }
    let l = g.get_or_insert_with(|| {
        let mut l: Vec<One> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(|p| read_one(&p)).collect();
        // (the newest first: what was just saved or came in is the first there)
        l.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.name.cmp(&b.name)));
        l
    });
    f(l)
}
pub fn is(face: &str) -> bool { face.starts_with(PRE) }
/// the saved ones as looks, the newest first
pub fn faces() -> Vec<(&'static str, &'static str)> { with(|l| l.iter().map(|o| (o.face.id, o.face.name)).collect()) }
pub fn first() -> Option<&'static str> { with(|l| l.first().map(|o| o.face.id)) }
pub fn face(id: &str) -> Option<&'static Face> { if is(id) { with(|l| l.iter().find(|o| o.face.id == id).map(|o| o.face)) } else { None } }
/// everything a saved one is made of (its pieces, its card)
pub fn opts(id: &str) -> Option<Value> { if is(id) { with(|l| l.iter().find(|o| o.face.id == id).map(|o| o.opts.clone())) } else { None } }

// ── saved and removed ──

fn write(p: &Path, b: &[u8]) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(p.parent().unwrap_or(Path::new("/"))).map_err(e)?;
    let mut t = p.as_os_str().to_os_string();
    t.push(".new");
    std::fs::write(&t, b).and_then(|_| std::fs::rename(&t, p)).map_err(e)
}
/// an item as it's kept: its size, and all its settings but where it's put
fn kept(it: &Value) -> (f32, f32, Value) {
    let (w, h) = wspec::size(it);
    let mut o = it["opts"].as_object().cloned().unwrap_or_default();
    o.insert("pieces".into(), Value::Array(wcustom::pieces(&it["opts"], it["face"].as_str().unwrap_or(""))));
    (w, h, Value::Object(o))
}
/// the same settings (a number read from a file again is a hair off)
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| (x - y).abs() <= 1e-6 * x.abs().max(1.0)),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}
/// is this item saved as it is now?
pub fn saved(it: &Value) -> bool {
    let Some(name) = it["opts"]["name"].as_str().map(str::trim) else { return false };
    let (w, h, o) = kept(it);
    with(|l| l.iter().any(|x| x.name == name && x.face.size == Some((w as u32, h as u32)) && same(&x.opts, &o)))
}
/// a name nothing saved has yet: `name`, or `name 2` …
fn free(name: &str) -> String {
    with(|l| std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} {n}"))).find(|n| l.iter().all(|x| x.name != *n))).unwrap_or_else(|| name.into())
}
/// a new one's name when it was given none
pub fn new_name() -> String { free(crate::i18n::tr("My widget")) }
/// a name's file: no two names one file
fn stem_of(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(40).collect();
    let s = s.trim_matches('-');
    let s = if s.is_empty() { "widget" } else { s };
    with(|l| match l.iter().find(|x| x.name == name) {
        Some(x) => x.stem.clone(),
        None => std::iter::once(s.to_string()).chain((2..).map(|n| format!("{s}-{n}"))).find(|n| l.iter().all(|x| x.stem != *n) && !dir().join(format!("{n}.json")).exists()).unwrap_or_else(|| s.into()),
    })
}
fn put(name: &str, w: f32, h: f32, opts: &Value) -> Result<&'static str, String> {
    let stem = stem_of(name);
    let text = serde_json::to_string_pretty(&json!({ "monolithWidget": VERSION, "name": name, "w": w as u32, "h": h as u32, "opts": opts })).map_err(|e| e.to_string())?;
    write(&dir().join(format!("{stem}.json")), text.as_bytes())?;
    forget();
    with(|l| l.iter().find(|x| x.stem == stem).map(|x| x.face.id)).ok_or_else(|| "?".into())
}
/// an item saved under its name. It takes the place of the saved one it was before ("saved" in its
/// opts, the name it had there); the name of another one gets a number, so nothing's written over
pub fn save(it: &mut Value) -> Result<(), String> {
    let name = it["opts"]["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() { return Err("?".into()); }
    let name = if it["opts"]["saved"] == json!(name) { name } else { free(&name) };
    let (w, h, mut o) = kept(it);
    o["name"] = json!(name);
    o["saved"] = json!(name);
    put(&name, w, h, &o)?;
    it["opts"] = o;
    Ok(())
}
/// the saved one called `name`, gone for good (those on the desktop stay)
pub fn remove_named(name: &str) { if let Some(s) = with(|l| l.iter().find(|x| x.name == name).map(|x| x.stem.clone())) { let _ = std::fs::remove_file(dir().join(format!("{s}.json"))); forget(); } }
pub fn remove(id: &str) { if let Some(s) = with(|l| l.iter().find(|x| x.face.id == id).map(|x| x.stem.clone())) { let _ = std::fs::remove_file(dir().join(format!("{s}.json"))); forget(); } }
/// a saved one as an item (to write it to a file)
pub fn item(id: &str) -> Option<Value> { let f = face(id)?; let (w, h) = f.size?; Some(json!({ "type": KIND, "face": "empty", "w": w, "h": h, "opts": opts(id)? })) }

// ── what may be in a file ──

/// marks nobody sees that turn the reading direction round: a command could read as another one
fn hidden(c: char) -> bool { c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}' | '\u{e0000}'..='\u{e007f}') }
fn words(t: &str, most: usize) -> String { t.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !hidden(*c)).take(most).collect() }
/// of `from` only the settings in `list`, each only as the editor could have set it
fn only(from: &Value, list: &[Opt]) -> Map<String, Value> {
    let mut out = Map::new();
    for o in list {
        if o.key.is_empty() || o.key.contains([':', '@']) { continue; }
        let v = &from[&o.key];
        let name = |most: usize| v.as_str().filter(|t| t.len() <= most && t.chars().all(|c| c.is_alphanumeric() || " -_.,#+'()".contains(c))).map(|t| json!(t));
        let good = match &o.ctl {
            Ctl::Toggle(_) => v.is_boolean().then(|| v.clone()),
            Ctl::Slider { from, to, .. } => v.as_f64().map(|n| json!(n.clamp(*from, *to))),
            Ctl::Dropdown(_, l) | Ctl::Choice(_, l) => v.as_str().filter(|t| l.iter().any(|x| x.0 == *t)).map(|t| json!(t)),
            Ctl::Colour => name(40),
            Ctl::Font | Ctl::App => name(160),
            Ctl::Icon => name(60),
            Ctl::Text(_) => v.as_str().map(|t| json!(words(t, WORDS))),
            _ => None,
        };
        if let Some(g) = good { if g.as_str() != Some("") { out.insert(o.key.clone(), g); } }
    }
    out
}
/// a piece with only what may be in it; the number of its picture beside it
fn piece(p: &Value) -> Option<(Value, Option<usize>)> {
    let t = p["t"].as_str().filter(|t| wcustom::TYPES.iter().any(|x| x.0 == *t))?;
    let mut m = only(p, &wcustom::options(p));
    m.insert("t".into(), json!(t));
    for (k, from, to) in [("x", -2.0, 2.0), ("y", -2.0, 2.0), ("w", 0.002, 3.0), ("h", 0.002, 3.0)] { m.insert(k.into(), json!(p[k].as_f64().unwrap_or(0.2).clamp(from, to))); }
    if p["off"] == true { m.insert("off".into(), json!(true)); }
    // (what it runs: all of it to be read before it's allowed, or it isn't there)
    if m.get("press").is_some_and(|v| v == "cmd") {
        let c = p["cmd"].as_str().unwrap_or("");
        if c.trim().is_empty() || c.chars().count() > COMMAND || c.chars().any(hidden) { m.remove("press"); m.remove("cmd"); m.remove("cmdIn"); } else { m.insert("cmd".into(), json!(c)); }
    }
    // (a page only: a place on this computer or another app's address isn't for a stranger to open)
    if let Some(l) = m.get("link").and_then(|v| v.as_str()) { let l = l.trim().to_lowercase(); if l.starts_with(['/', '~']) || l.split_once("://").is_some_and(|s| s.0 != "https" && s.0 != "http") { m.remove("link"); } }
    let pic = (t == "image" && p["from"].as_str().unwrap_or("").is_empty()).then(|| p["picture"].as_u64()).flatten().map(|n| n as usize);
    Some((Value::Object(m), pic))
}
fn card(o: &Value) -> Map<String, Value> { let mut m = only(o, &wspec::options_for(KIND, "empty", o)); m.remove("name"); m }

// ── to a file and from one ──

/// an item as a file: what a file may have, its pictures in it (how many couldn't be read beside it)
fn packed(it: &Value) -> (Value, usize) {
    let (w, h, o) = kept(it);
    let name = o["name"].as_str().map(|n| words(n, 60).replace('\n', " ")).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| crate::i18n::tr("My widget").into());
    let (mut pics, mut lost): (Vec<(String, String)>, usize) = (Vec::new(), 0);
    let mut l = Vec::new();
    for p in o["pieces"].as_array().into_iter().flatten().take(MOST) {
        let Some((mut q, _)) = piece(p) else { continue };
        let path = p["path"].as_str().unwrap_or("").trim_start_matches("file://");
        if q["t"] == "image" && p["from"].as_str().unwrap_or("").is_empty() && !path.is_empty() {
            let at = match pics.iter().position(|x| x.0 == path) {
                Some(n) => Some(n),
                None if pics.len() < PICTURES => crate::profiles::community::content::packed_picture(path).map(|b| { pics.push((path.to_string(), b)); pics.len() - 1 }),
                None => None,
            };
            match at { Some(n) => q["picture"] = json!(n), None => lost += 1 }
        }
        l.push(q);
    }
    let mut c = card(&o);
    c.insert("pieces".into(), Value::Array(l));
    let mut v = json!({ "monolithWidget": VERSION, "name": name.trim(), "w": w as u32, "h": h as u32, "opts": c });
    if !pics.is_empty() { v["pictures"] = pics.into_iter().map(|x| json!(x.1)).collect(); }
    (v, lost)
}

/// one that came: not kept yet
#[derive(Debug)]
pub struct Came { name: String, w: f32, h: f32, opts: Value, pics: Vec<Vec<u8>>, /// what its buttons would run
    pub runs: Vec<String> }

pub fn unpacked(text: &str) -> Result<Came, &'static str> {
    const NOT: &str = "This file isn't a Monolith widget";
    let v: Value = serde_json::from_str(text).map_err(|_| NOT)?;
    match v["monolithWidget"].as_u64() { Some(n) if n <= VERSION => {} Some(_) => return Err("This widget was made with a newer Monolith: update first"), None => return Err(NOT) }
    let list = v["opts"]["pieces"].as_array().filter(|l| !l.is_empty()).ok_or("There's nothing on this widget")?;
    let (mut l, mut runs, mut pics) = (Vec::new(), Vec::new(), Vec::new());
    // (each picture once, only those a piece shows)
    let mut there: Vec<(usize, Option<usize>)> = Vec::new();
    for p in list.iter().take(MOST) {
        let Some((mut q, n)) = piece(p) else { continue };
        if q["press"] == "cmd" { if let Some(c) = q["cmd"].as_str() { if !runs.iter().any(|r| r == c) { runs.push(c.to_string()); } } }
        if let Some(n) = n.filter(|n| *n < PICTURES) {
            let at = match there.iter().find(|x| x.0 == n) { Some(x) => x.1, None => {
                let a = v["pictures"][n].as_str().and_then(crate::profiles::community::content::unpacked_picture).map(|b| { pics.push(b); pics.len() - 1 });
                there.push((n, a));
                a
            } };
            if let Some(a) = at { q["picture"] = json!(a); }
        }
        l.push(q);
    }
    if l.is_empty() { return Err("There's nothing on this widget"); }
    let name = words(v["name"].as_str().unwrap_or(""), 60).replace('\n', " ").trim().to_string();
    let name = if name.is_empty() { crate::i18n::tr("My widget").to_string() } else { name };
    let (w, h) = wspec::clamp(KIND, "", v["w"].as_f64().unwrap_or(320.0) as f32, v["h"].as_f64().unwrap_or(150.0) as f32);
    let mut c = card(&v["opts"]);
    c.insert("pieces".into(), Value::Array(l));
    Ok(Came { name, w, h, opts: Value::Object(c), pics, runs })
}
/// kept among yours (`run`: its commands too): its look's id. The very same one again: that one
pub fn keep(c: Came, run: bool) -> Result<&'static str, String> {
    let mut o = c.opts;
    let mut files = Vec::new();
    for b in &c.pics {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        b.hash(&mut h);
        let p = dir().join("pictures").join(format!("{:016x}.png", h.finish()));
        if !p.exists() { write(&p, b)?; }
        files.push(p.to_string_lossy().to_string());
    }
    for p in o["pieces"].as_array_mut().into_iter().flatten() {
        let Some(m) = p.as_object_mut() else { continue };
        if let Some(f) = m.remove("picture").and_then(|n| n.as_u64()).and_then(|n| files.get(n as usize)) { m.insert("path".into(), json!(f)); }
        if !run && m.get("press").is_some_and(|v| v == "cmd") { for k in ["press", "cmd", "cmdIn"] { m.remove(k); } }
    }
    let plain = |v: &Value| { let mut v = v.clone(); if let Some(m) = v.as_object_mut() { m.remove("name"); m.remove("saved"); } v };
    if let Some(id) = with(|l| l.iter().find(|x| x.face.size == Some((c.w as u32, c.h as u32)) && same(&plain(&x.opts), &plain(&o))).map(|x| x.face.id)) { return Ok(id); }
    let name = free(&c.name);
    o["name"] = json!(name);
    o["saved"] = json!(name);
    put(&name, c.w, c.h, &o)
}

// ── the dialogs (on a thread of their own) ──

fn say(t: &str, b: &str) { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "preferences-desktop", t, b]).status(); }
/// may it run these? No dialog there: no
fn may(name: &str, runs: &[String]) -> bool {
    use std::process::{Command, Stdio};
    use crate::i18n::{tr, trf};
    let text = format!("{}\n\n{}\n\n{}", trf("The buttons of \"{}\" run these commands on your computer:", &[&name]), runs.iter().map(|r| format!("    {r}")).collect::<Vec<_>>().join("\n"), tr("Keep them only if you know what they do. Without them the widget looks the same, those buttons do nothing."));
    let (yes, no) = (tr("Keep the commands"), tr("Leave them out"));
    for (tool, args) in [
        ("zenity", vec!["--question".to_string(), "--no-markup".into(), "--default-cancel".into(), format!("--title={}", tr("This widget runs commands")), format!("--ok-label={yes}"), format!("--cancel-label={no}"), "--width=520".into(), format!("--text={text}")]),
        ("kdialog", vec!["--title".into(), tr("This widget runs commands").into(), "--yes-label".into(), yes.into(), "--no-label".into(), no.into(), "--yesno".into(), format!("<pre>{}</pre>", text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))]),
    ] {
        let Ok(s) = Command::new(tool).args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status() else { continue };
        if s.success() { return true; }
        if s.code() == Some(1) { return false; }
    }
    false
}
/// a file read, asked about, kept: its look's id, or why not (said)
pub fn bring(p: &Path) -> Option<&'static str> {
    use crate::i18n::tr;
    let fail = |why: &str| { say(tr("Couldn't import the widget"), tr(why)); None };
    if std::fs::metadata(p).map_or(true, |m| !m.is_file() || m.len() > LARGEST) { return fail("This file isn't a Monolith widget"); }
    let Ok(text) = std::fs::read_to_string(p) else { return fail("This file isn't a Monolith widget") };
    match unpacked(&text) {
        Err(why) => fail(why),
        Ok(c) => { let run = !c.runs.is_empty() && may(&c.name, &c.runs); match keep(c, run) { Ok(id) => Some(id), Err(e) => fail(&e) } }
    }
}
/// the file chosen, then `bring`; what came is left in DONE
pub fn ask_in() {
    std::thread::spawn(|| {
        let down = crate::deskicons::user_dir("DOWNLOAD", "Downloads");
        let got = match crate::wallpick::ask_file(crate::i18n::tr("Import a widget"), crate::i18n::tr("Monolith widgets"), &["json"], &down.to_string_lossy()) {
            Ok(f) => f.and_then(|f| bring(Path::new(&f))),
            Err(()) => { say(crate::i18n::tr("Couldn't open the file dialog"), crate::i18n::tr("That needs zenity (a file dialog)")); None }
        };
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(got);
        crate::pages::redraw();
    });
}
/// where to, then written
pub fn ask_out(it: Value) {
    std::thread::spawn(move || {
        out(&it);
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(None);
        crate::pages::redraw();
    });
}
fn out(it: &Value) {
    use std::process::{Command, Stdio};
    use crate::i18n::{tr, trf};
    let (v, lost) = packed(it);
    let name = v["name"].as_str().unwrap_or("").to_string();
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    let start = crate::deskicons::user_dir("DOWNLOAD", "Downloads").join(format!("{}.{END}", if safe.trim_matches(['-', ' ']).is_empty() { "widget" } else { safe.trim() }));
    let title = tr("Export this widget");
    let mut to: Option<String> = None;
    let mut asked = false;
    for (tool, args) in [("zenity", vec!["--file-selection".to_string(), "--save".into(), "--confirm-overwrite".into(), format!("--title={title}"), format!("--filename={}", start.display())]), ("kdialog", vec!["--title".into(), title.into(), "--getsavefilename".into(), start.display().to_string()])] {
        let Ok(o) = Command::new(tool).args(&args).stdin(Stdio::null()).stderr(Stdio::null()).output() else { continue };
        let f = String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string();
        if o.status.success() && !f.is_empty() { to = Some(f); asked = true; break; }
        if o.status.code() == Some(1) { asked = true; break; }
    }
    if !asked { say(tr("Couldn't open the file dialog"), tr("That needs zenity (a file dialog)")); return; }
    let Some(to) = to else { return };
    let to = PathBuf::from(if to.ends_with(".json") { to } else { format!("{to}.{END}") });
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    if let Err(e) = write(&to, text.as_bytes()) { say(tr("Couldn't export the widget"), &e); return; }
    let mut b = trf("It's in {}", &[&to.display()]);
    if v["opts"]["pieces"].as_array().is_some_and(|l| l.iter().any(|p| p["press"] == "cmd")) { b += "\n"; b += tr("The commands of its buttons are in the file too: look at them before you share it"); }
    if lost > 0 { b += "\n"; b += tr("A picture couldn't be read: it isn't in the file"); }
    say(&trf("\"{}\" exported", &[&name]), &b);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ownlib-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        HERE.with(|h| *h.borrow_mut() = Some(d.clone()));
        d
    }
    fn mine(name: &str, pieces: Value) -> Value { json!({ "type": KIND, "face": "empty", "w": 300, "h": 200, "opts": { "name": name, "cardCol": "#112233", "pieces": pieces } }) }

    #[test]
    fn a_saved_one_is_a_look_to_add() {
        let d = here("save");
        assert!(faces().is_empty() && first().is_none());
        // (a ready-made start's numbers, read from the file again)
        let mut q = json!({ "type": KIND, "face": "clock", "w": 300, "h": 180, "opts": { "name": "Q" } }); save(&mut q).unwrap(); assert!(saved(&q)); remove_named("Q");
        let a = mine("Desk", json!([{ "t": "text", "words": "hi", "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.3 }]));
        assert!(!saved(&a));
        let mut a = a; save(&mut a).unwrap();
        assert!(saved(&a));
        let (id, name) = faces()[0];
        assert_eq!((name, wspec::face_id(KIND, id), wspec::default_size(KIND, id)), ("Desk", id, (300.0, 200.0)));
        assert_eq!(wspec::faces(KIND)[0].0, id);
        assert_eq!(wcustom::pieces(&Value::Null, id)[0]["words"], "hi");
        // (changed: another one to save, under the same name in its place; another name, a second one)
        let mut b = a.clone(); b["w"] = json!(320);
        assert!(!saved(&b));
        save(&mut b).unwrap();
        assert_eq!((faces().len(), wspec::default_size(KIND, faces()[0].0).0), (1, 320.0));
        b["opts"]["name"] = json!("Desk?"); save(&mut b).unwrap();
        b["opts"]["name"] = json!("Desk!"); save(&mut b).unwrap();
        assert_eq!(faces().len(), 3);
        // (another widget that happens to be called the same: the first one stays)
        let mut c = mine("Desk", json!([])); save(&mut c).unwrap();
        assert_eq!((c["opts"]["name"].as_str(), faces().len()), (Some("Desk 2"), 4));
        for f in faces() { remove(f.0); }
        assert!(faces().is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn it_travels_with_its_picture_and_nothing_of_this_computer() {
        let d = here("out");
        std::fs::create_dir_all(&d).unwrap();
        let mut px = tiny_skia::Pixmap::new(64, 48).unwrap();
        px.fill(tiny_skia::Color::from_rgba8(200, 40, 40, 255));
        let pic = d.join("mine.png");
        std::fs::write(&pic, px.encode_png().unwrap()).unwrap();
        let it = mine("Photo", json!([{ "t": "image", "path": pic, "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0 }, { "t": "image", "path": "/gone.png", "x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0 }, { "t": "button", "press": "cmd", "cmd": "btop", "x": 0.0, "y": 0.0, "w": 0.2, "h": 0.2 }]));
        let (v, lost) = packed(&it);
        let text = v.to_string();
        assert_eq!((lost, v["pictures"].as_array().unwrap().len()), (1, 1));
        assert!(!text.contains("mine.png") && !text.contains("gone") && !text.contains(&*d.to_string_lossy()));
        let c = unpacked(&text).unwrap();
        assert_eq!(c.runs, ["btop"]);
        let id = keep(c, false).unwrap();
        let o = opts(id).unwrap();
        assert!(std::path::Path::new(o["pieces"][0]["path"].as_str().unwrap()).exists());
        assert!(o["pieces"][2].get("cmd").is_none() && o["pieces"][2].get("press").is_none());
        assert_eq!(o["cardCol"], "#112233");
        // (once more: the same one; with its commands it's another, under a name of its own)
        assert_eq!(keep(unpacked(&text).unwrap(), false).unwrap(), id);
        let with = keep(unpacked(&text).unwrap(), true).unwrap();
        assert_eq!((faces().len(), opts(with).unwrap()["pieces"][2]["cmd"].as_str(), opts(with).unwrap()["name"].as_str()), (2, Some("btop"), Some("Photo 2")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_strangers_file_brings_only_what_it_may() {
        let _d = here("bad");
        for bad in ["", "[]", "{}", "{\"monolithWidget\":1}", "{\"monolithWidget\":1,\"opts\":{\"pieces\":[]}}", "{\"monolithWidget\":9,\"opts\":{\"pieces\":[{\"t\":\"text\"}]}}", "{\"monolithWidget\":1,\"opts\":{\"pieces\":[{\"t\":\"evil\"}]}}"] { assert!(unpacked(bad).is_err(), "{bad}"); }
        let p = |more: Value| { let mut v = json!({ "t": "button", "x": 1e300, "y": -1e300, "w": 0, "h": 1e300 }); for (k, x) in more.as_object().unwrap() { v[k] = x.clone(); } v };
        let long = "x".repeat(COMMAND + 1);
        let c = unpacked(&json!({ "monolithWidget": 1, "name": "a\u{202e}b\nc", "w": 1e30, "h": -5, "extra": 1, "opts": { "junk": "x", "cardCol": "$(x)", "background": "evil", "pieces": [
            p(json!({ "press": "cmd", "cmd": "ls" })), p(json!({ "press": "cmd", "cmd": "a\u{202e}b" })), p(json!({ "press": "cmd", "cmd": long })), p(json!({ "press": "cmd", "cmd": "ls\nrm -rf x" })),
            p(json!({ "press": "play", "cmd": "secret" })), p(json!({ "press": "link", "link": "~/.config/x.desktop" })), p(json!({ "press": "link", "link": "steam://run/1" })), p(json!({ "press": "link", "link": "https://example.org" })),
            { "t": "bar", "look": "blocks", "count": 1e12, "path": "/etc/passwd" }, { "t": "image", "path": "/etc/passwd", "picture": 3 }] } }).to_string()).unwrap();
        assert_eq!((c.runs.as_slice(), c.name.as_str()), (&["ls".to_string()][..], "ab c"));
        let t = c.opts.to_string();
        for no in ["secret", "passwd", "junk", "$(x)", "evil", "steam", "desktop", "rm -rf"] { assert!(!t.contains(no), "{no}: {t}"); }
        assert!(t.contains("https://example.org"));
        let l = c.opts["pieces"].as_array().unwrap();
        assert_eq!((l[8]["count"].as_f64(), l[0]["x"].as_f64(), l[0]["h"].as_f64()), (Some(60.0), Some(2.0), Some(3.0)));
        assert!(c.w <= 1800.0 && c.h >= 40.0);
    }
}
