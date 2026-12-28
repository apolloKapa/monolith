//! Settings changed lately, each with a way back: Settings → General → System check lists them, and
//! Ctrl+Z in Settings takes the last one back (Ctrl+Shift+Z brings it again). What a change did is
//! read off the settings file itself, before and after it, so whatever else it changed goes back too.

use serde_json::{json, Value};
use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::prefs::{Hit, Prefs, Row};

const KEPT: usize = 20;
/// (where in the file, how it was; None: not there)
type Part = (Vec<String>, Option<Value>);

#[derive(Clone, Debug, PartialEq)]
pub struct Change { pub at: u64, pub title: String, pub page: String, pub was: Vec<Part>, pub now: Vec<Part> }

#[derive(Default)]
struct Kept { list: Vec<Change>, again: Vec<Change>, read: bool }
static KEPT_NOW: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);

fn file() -> std::path::PathBuf { crate::settings::copies_dir().with_file_name("changes.json") }
fn with<T>(f: impl FnOnce(&mut Kept) -> T) -> T {
    let mut g = KEPT_NOW.lock().unwrap_or_else(|e| e.into_inner());
    let k = g.get_or_insert_with(Kept::default);
    if !k.read { k.read = true; if !cfg!(test) { k.list = std::fs::read_to_string(file()).ok().and_then(|t| from(&t)).unwrap_or_default(); } }
    f(k)
}
fn parts(l: &[Part]) -> Value { l.iter().map(|(p, v)| match v { Some(v) => json!([p, v]), None => json!([p]) }).collect() }
fn from(t: &str) -> Option<Vec<Change>> {
    let part = |v: &Value| -> Option<Vec<Part>> { v.as_array()?.iter().map(|x| Some((x[0].as_array()?.iter().filter_map(|s| s.as_str().map(String::from)).collect(), x.get(1).cloned()))).collect() };
    Some(serde_json::from_str::<Value>(t).ok()?.as_array()?.iter().filter_map(|c| Some(Change { at: c["at"].as_u64()?, title: c["title"].as_str()?.into(), page: c["page"].as_str()?.into(), was: part(&c["was"])?, now: part(&c["now"])? })).take(KEPT).collect())
}
fn save(k: &Kept) {
    if cfg!(test) || crate::settings::safe() { return; }
    let v: Value = k.list.iter().map(|c| json!({ "at": c.at, "title": c.title, "page": c.page, "was": parts(&c.was), "now": parts(&c.now) })).collect();
    let f = file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = crate::secure::write_private(&f, v.to_string().as_bytes());
}

/// what's different, setting by setting, as (how it was, how it is). Where Settings itself is, and
/// what's counted by the way, is nobody's change
fn differs(a: &Value, b: &Value, at: &mut Vec<String>, was: &mut Vec<Part>, now: &mut Vec<Part>) {
    if a == b { return; }
    if at.len() == 1 && ["settings", "launches", "welcome", "updates", "software"].contains(&at[0].as_str()) { return; }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                at.push(k.clone());
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => differs(p, q, at, was, now),
                    // (a whole group new or gone: its settings one by one, to be put back beside others)
                    (None, Some(q)) if q.as_object().is_some_and(|o| !o.is_empty()) => differs(&json!({}), q, at, was, now),
                    (p, q) => { was.push((at.clone(), p.cloned())); now.push((at.clone(), q.cloned())); }
                }
                at.pop();
            }
        }
        _ => { was.push((at.clone(), Some(a.clone()))); now.push((at.clone(), Some(b.clone()))); }
    }
}

fn secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// something in Settings was changed: `before` and `after` are the whole of the settings
pub fn note(before: &Value, after: &Value, title: &str, page: &str) { note_at(before, after, title, page, secs()) }
fn note_at(before: &Value, after: &Value, title: &str, page: &str, at: u64) {
    let (mut was, mut now) = (Vec::new(), Vec::new());
    differs(before, after, &mut Vec::new(), &mut was, &mut now);
    if was.is_empty() { return; }
    with(|k| {
        k.again.clear();
        // (the same setting again right after, a slider on its way: one change, back to the start)
        let same = |c: &Change| c.title == title && c.page == page && c.was.len() == was.len() && c.was.iter().zip(&was).all(|(a, b)| a.0 == b.0);
        match k.list.first_mut() {
            Some(c) if same(c) && at.saturating_sub(c.at) < 20 => { c.now = now; c.at = at; if c.was == c.now { k.list.remove(0); } }
            _ => { k.list.insert(0, Change { at, title: title.into(), page: page.into(), was, now }); k.list.truncate(KEPT); }
        }
        save(k);
    });
}
pub fn list() -> Vec<Change> { with(|k| k.list.clone()) }
/// the one to take back (`n`: which, the newest first), out of the list
pub fn take(n: usize) -> Option<Change> {
    with(|k| { if n >= k.list.len() { return None; } let c = k.list.remove(n); k.again.push(c.clone()); save(k); Some(c) })
}
/// the last one taken back, to be done again
pub fn again() -> Option<Change> {
    with(|k| { let mut c = k.again.pop()?; let out = c.clone(); c.at = secs(); k.list.insert(0, c); k.list.truncate(KEPT); save(k); Some(out) })
}

/// the row a change is of: the first of its settings Settings has a row for
pub fn row_of(c: &Change) -> Option<&'static Row> {
    let rows = || crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM);
    c.was.iter().find_map(|(p, _)| { let k = p.join("."); rows().find(|r| r.key == k && r.title == c.title) }).or_else(|| c.was.iter().find_map(|(p, _)| { let k = p.join("."); rows().find(|r| r.key == k) }))
}
/// what a change is called: its row's name, else the setting's own ("panelOpacity": Panel opacity)
fn name(c: &Change) -> String {
    if !c.title.is_empty() { return crate::i18n::tr(&c.title).into(); }
    if let Some(r) = row_of(c).filter(|r| !r.title.is_empty()) { return crate::i18n::tr(r.title).into(); }
    if c.was.len() > 1 { return crate::i18n::tr("Several settings").into(); }
    let mut out = String::new();
    for ch in c.was[0].0.last().map_or("", |s| s.as_str()).chars() {
        if out.is_empty() { out.extend(ch.to_uppercase()); } else if ch.is_uppercase() { out.push(' '); out.extend(ch.to_lowercase()); } else { out.push(ch); }
    }
    crate::i18n::tr(&out).into()
}
/// a value in words, as its row says it
fn words(v: Option<&Value>, r: Option<&Row>) -> String {
    let v = match (v, r) { (Some(v), _) => v.clone(), (None, Some(r)) => r.def.json(), _ => return crate::i18n::tr("not set").into() };
    if let Some(o) = r.and_then(|r| crate::prefs::opts_of(&r.ctl)).and_then(|o| o.iter().find(|o| o.0.json() == v)) { return crate::i18n::tr(o.1).into(); }
    match &v {
        Value::Bool(b) => crate::i18n::tr(if *b { "On" } else { "Off" }).into(),
        Value::Number(n) => n.as_f64().map_or(n.to_string(), |f| ((f * 100.0).round() / 100.0).to_string()),
        Value::String(s) if s.is_empty() => crate::i18n::tr("not set").into(),
        Value::String(s) => { let s = s.rsplit('/').next().unwrap_or(s); if s.chars().count() > 26 { s.chars().take(25).collect::<String>() + "…" } else { s.into() } }
        _ => String::new(),
    }
}
fn says(c: &Change) -> String {
    let r = row_of(c);
    let n = r.and_then(|r| c.was.iter().position(|(p, _)| p.join(".") == r.key)).unwrap_or(0);
    let drawn = |v: &Option<Value>| (c.was[n].0 == ["login", "design"]).then(|| crate::loginart::DESIGNS.iter().find(|d| d.0.json() == *v.as_ref().unwrap_or(&"plain".into()))).flatten().map(|d| crate::i18n::tr(d.1).to_string());
    let (a, b) = (drawn(&c.was[n].1).unwrap_or_else(|| words(c.was[n].1.as_ref(), r)), drawn(&c.now[n].1).unwrap_or_else(|| words(c.now[n].1.as_ref(), r)));
    let place = crate::prefs::place_of(&c.page).unwrap_or_default();
    let what = if a.is_empty() || b.is_empty() || (r.is_none() && c.was.len() > 1) { crate::i18n::trf("{} settings", &[&c.was.len()]) } else { format!("{a} → {b}") };
    [place, what, crate::heal::ago(c.at)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  ")
}

/// Settings → General → System check: what was changed last, each with Undo. How tall it is
#[allow(clippy::too_many_arguments)]
pub fn card(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let (_, high, _, text, sub, accent) = crate::pages::tones(p);
    let (ow, oc) = crate::draw::outline(text, accent);
    let l = list();
    if l.is_empty() {
        if let Some(pm) = pm {
            crate::prefs::boxed(pm, x, y, w, 48.0, 16.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
            let t = p.fit(crate::i18n::tr("Nothing yet. Ctrl+Z anywhere in Settings takes your last change back."), 12.0 * s, 0, (w - 36.0) * s);
            p.text_k(pm, &t, (x + 18.0) * s, (y + 24.0) * s, 12.0 * s, sub, 0);
        }
        return 48.0;
    }
    let mut cy = y;
    for (i, c) in l.iter().take(6).enumerate() {
        let hit = Hit::Set("undo:do", crate::prefs::intern(&i.to_string()));
        let bw = crate::prefs::button_w(p, "Undo", "undo", s);
        if let Some(pm) = pm.as_deref_mut() {
            crate::prefs::boxed(pm, x, cy, w, 56.0, 16.0, crate::prefrail::card(p, high), crate::prefrail::edge(ow), oc, s);
            let room = (w - bw - 48.0) * s;
            let t = p.fit(&name(c), 13.5 * s, 5, room);
            p.text_k(pm, &t, (x + 18.0) * s, (cy + 19.0) * s, 13.5 * s, text, 5);
            let t = p.fit(&says(c), 12.0 * s, 0, room);
            p.text_k(pm, &t, (x + 18.0) * s, (cy + 38.0) * s, 12.0 * s, sub, 0);
        }
        crate::pages::press(p, pm.as_deref_mut(), x + w - 14.0 - bw, cy + 28.0, "Undo", "undo", false, hit, st, hits, s);
        cy += 64.0;
    }
    cy - y - 8.0
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a change and what it changed besides go back together, a slider's way is one change, and
    /// what's taken back can be done again
    #[test]
    fn changes_go_back_whole() {
        let a = json!({ "theme": { "blur": false, "panelOpacity": 1 }, "launches": { "x": 1 } });
        let b = json!({ "theme": { "blur": true, "panelOpacity": 0.75 }, "launches": { "x": 2 }, "dock": { "size": 40 } });
        note_at(&a, &b, "Blur", "Themes", 100);
        let c = list();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].was.len(), 3, "{:?}", c[0].was);
        assert!(c[0].was.contains(&(vec!["dock".into(), "size".into()], None)) && c[0].was.contains(&(vec!["theme".into(), "blur".into()], Some(false.into()))));
        assert_eq!(from(&json!([{ "at": 100, "title": "Blur", "page": "Themes", "was": parts(&c[0].was), "now": parts(&c[0].now) }]).to_string()).unwrap(), c);
        let mut v = b.clone();
        crate::settings::put(&mut v, &c[0].was);
        assert_eq!(v["theme"], a["theme"]);
        assert!(v["dock"].get("size").is_none());
        let at = |n: i32| json!({ "dock": { "size": n } });
        for n in 40..60 { note_at(&at(n), &at(n + 1), "Size", "Dock", 200); }
        assert_eq!((list().len(), list()[0].was[0].1.clone(), list()[0].now[0].1.clone()), (2, Some(40.into()), Some(60.into())));
        // (dragged back to where it was: no change at all)
        note_at(&at(60), &at(40), "Size", "Dock", 201);
        assert_eq!(list().len(), 1);
        note_at(&at(1), &at(2), "Size", "Dock", 300);
        assert_eq!(take(0).unwrap().was[0].1, Some(1.into()));
        assert_eq!((list().len(), again().unwrap().now[0].1.clone(), list().len()), (1, Some(2.into()), 2));
        assert!(take(9).is_none());
        let named = |k: &str| name(&Change { at: 0, title: String::new(), page: String::new(), was: vec![(vec!["x".into(), k.into()], None)], now: vec![] });
        assert_eq!(named("panelOpacity"), "Panel opacity");
    }
}
