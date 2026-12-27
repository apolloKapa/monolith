//! Settings → Windows → Window opacity (#29): how see-through app windows are, the focused one
//! and the others, and the apps with an opacity of their own whatever those two say (#97), put into
//! the desktop's own config (each draws its windows itself):
//! niri: window rules of Monolith's (niri_conf.py opacity); Hyprland: decoration's active_opacity
//! and inactive_opacity, and a window rule for each app, sent again whenever its config is read;
//! mango: focused_opacity and unfocused_opacity, and a rule for each app (niriconf::mango_sync);
//! DriftWM: [decorations] opacity_focused and opacity, and [[window_rules]]; Umbriel: window rules;
//! Bedrock: opacity.toml beside its config; sway: `opacity` on every window (sway has no unfocused
//! one), then on each app's. Written when the values or the desktop change, never while none was
//! ever set.

use serde_json::{json, Value};
use std::sync::Mutex;

/// (focused, unfocused), 0.1..1; None while neither was ever set
pub fn wanted() -> Option<(f64, f64)> {
    let w = &crate::settings::current()["windows"];
    if w["opacity"].is_null() && w["opacityUnfocused"].is_null() { return None; }
    let get = |k: &str| w[k].as_f64().unwrap_or(1.0).clamp(0.1, 1.0);
    Some((get("opacity"), get("opacityUnfocused")))
}

/// the apps with an opacity of their own, as the settings have them: (app, 0.1..1)
pub fn apps_of(v: &Value) -> Vec<(String, f64)> {
    let mut l: Vec<(String, f64)> = v["windows"]["appOpacity"].as_object().into_iter().flatten()
        .filter(|(id, _)| !id.trim().is_empty()).filter_map(|(id, k)| Some((id.clone(), k.as_f64()?.clamp(0.1, 1.0)))).collect();
    l.sort_by(|a, b| a.0.cmp(&b.0));
    l
}

/// one app's rule: every name its windows can have (small letters), and how solid they are
#[derive(Clone, Debug, PartialEq)]
pub struct Rule { pub names: Vec<String>, pub k: f64 }

/// those apps as the desktops need them; `open`: the names of the windows there are now (kept: a
/// rule doesn't change back when one of them closes)
pub fn rules_of(v: &Value, open: &[String]) -> Vec<Rule> {
    let apps = apps_of(v);
    if apps.is_empty() { return Vec::new(); }
    let open = met(open);
    apps.into_iter().map(|(id, k)| Rule { names: crate::appmatch::calls(&id, &open), k }).filter(|r| !r.names.is_empty()).collect()
}
/// every window's name met so far, these too
fn met(open: &[String]) -> Vec<String> {
    static HAD: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());
    let mut h = HAD.lock().unwrap_or_else(|e| e.into_inner());
    // (apps that make a new name up for each window don't pile up for good)
    if h.len() > 500 { h.clear(); }
    h.extend(open.iter().cloned());
    h.iter().cloned().collect()
}
/// every name an app's windows can have (apprules.rs)
pub fn names_of(id: &str, open: &[String]) -> Vec<String> { crate::appmatch::calls(id, &met(open)) }

/// a pattern for windows with one of these names, whatever their capitals. Nothing in it needs
/// quoting in any of the desktops' files: odd characters are "any one character", and the dot is
/// [.] (a comma ends a rule's part on mango, a quote a text everywhere). `flag`: with (?i); without,
/// each letter in both its forms (Umbriel's patterns don't know the flag)
pub fn pattern(names: &[String], flag: bool) -> String {
    let one = |n: &str| n.chars().map(|c| match c {
        '.' => "[.]".to_string(),
        '+' => "[+]".to_string(),
        '-' | '_' | ' ' | '0'..='9' => c.to_string(),
        c if c.is_ascii_alphabetic() => if flag { c.to_string() } else { format!("[{}{}]", c.to_ascii_uppercase(), c.to_ascii_lowercase()) },
        _ if c.is_ascii() || flag => ".".to_string(),
        // (a letter of several bytes, where a pattern counts bytes)
        _ => ".+".to_string(),
    }).collect::<String>();
    format!("{}^({})$", if flag { "(?i)" } else { "" }, names.iter().map(|n| one(n)).collect::<Vec<_>>().join("|"))
}

/// [[pattern, opacity]…], as the scripts and sway's settings take them
fn told(rules: &[Rule], flag: bool) -> Value { Value::Array(rules.iter().map(|r| json!([pattern(&r.names, flag), r.k])).collect()) }

/// the desktop being run (what the values are written for)
pub fn desktop() -> &'static str {
    if crate::hypr::here() { "hyprland" } else if crate::mango::here() { "mango" } else if crate::drift::here() { "driftwm" } else if crate::umbriel::here() { "umbriel" } else if crate::sway::here() { "sway" } else { "niri" }
}

/// what's to be written, and what was before
#[derive(Clone, Debug, PartialEq)]
struct Want { desk: &'static str, all: Option<(f64, f64)>, apps: Vec<Rule> }
#[derive(Default)]
struct Told { now: Option<Want>, next: Option<(Want, Option<Want>)>, busy: bool }
static TOLD: Mutex<Told> = Mutex::new(Told { now: None, next: None, busy: false });

/// Hyprland read its config again: the apps' rules, said while it runs, are gone from it
pub fn forgotten() {
    let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = &mut g.now { w.apps.clear(); }
}

/// Called with every refresh: written (on a thread of its own, the newest last) when something
/// changed. `open`: the names of the windows there are now
pub fn sync(open: impl Fn() -> Vec<String>) {
    // (safe mode runs on defaults: the rules that are yours stay as they were written)
    if crate::settings::safe() { return; }
    let v = crate::settings::current();
    let open = open();
    let desk = if crate::umbriel::bedrock() { "bedrock" } else { desktop() };
    let mut apps = rules_of(&v, &open);
    crate::apprules::sync(&open);
    if let Ok(mut o) = OPEN.lock() { *o = open; }
    // (game mode with Hyprland's own effects off: every window solid)
    if desk == "hyprland" && crate::settings::lean() { for r in &mut apps { r.k = 1.0; } }
    let want = Want { desk, all: wanted(), apps };
    let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if g.now.as_ref() == Some(&want) || (g.now.is_none() && want.all.is_none() && want.apps.is_empty()) { return; }
    let was = g.now.replace(want.clone());
    // (one still waiting: what it was made from is what's really there)
    let from = match g.next.take() { Some((_, f)) => f, None => was };
    g.next = Some((want, from));
    if std::mem::replace(&mut g.busy, true) { return; }
    drop(g);
    std::thread::spawn(|| loop {
        let job = { let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner()); let j = g.next.take(); if j.is_none() { g.busy = false; } j };
        let Some((want, was)) = job else { return };
        apply(&want, was.as_ref());
    });
}

fn num(x: f64) -> String { let t = format!("{x:.2}"); t.trim_end_matches('0').trim_end_matches('.').to_string() }

/// opacity.toml, Bedrock's
fn bedrock_file(f: f64, u: f64, apps: &[Rule]) -> String {
    let mut t = format!("# Settings → Windows → Window opacity (Monolith): how solid app windows are, 0.1 to 1.\nfocused = {}\nunfocused = {}\n\n# apps with their own, by the names of their windows\n[apps]\n", num2(f), num2(u));
    let mut had = std::collections::HashSet::new();
    for r in apps { for n in &r.names {
        if n.chars().any(|c| c.is_control()) || !had.insert(n.clone()) { continue; }
        t += &format!("\"{}\" = {}\n", n.replace('\\', "\\\\").replace('"', "\\\""), num2(r.k));
    } }
    t
}
/// (TOML's floats have their point)
fn num2(x: f64) -> String { format!("{x:.2}") }

/// Hyprland's rules for them, over the ones said before (Lua)
fn hypr_lua(apps: &[Rule], turn: u32) -> String {
    let mut s = String::from("MonolithOpacity = MonolithOpacity or {}; for _, r in ipairs(MonolithOpacity) do r:set_enabled(false) end; MonolithOpacity = {}; ");
    for (i, r) in apps.iter().enumerate() {
        let k = num(r.k);
        s += &format!("table.insert(MonolithOpacity, hl.window_rule({{ name = \"monolith-opacity-{turn}-{i}\", match = {{ class = [=[{}]=] }}, opacity = \"{k} override {k} override\" }})); ", pattern(&r.names, true));
    }
    s
}

/// one at a time: the apps' rules (apprules.rs) go into the same files
pub static WRITES: Mutex<()> = Mutex::new(());

fn apply(w: &Want, was: Option<&Want>) {
    let _one = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    let (f, u) = w.all.unwrap_or((1.0, 1.0));
    let same_desk = was.filter(|x| x.desk == w.desk);
    // (the two for every window: said when they changed, and only once one was ever set)
    let all = w.all.is_some() || same_desk.is_some_and(|x| x.all.is_some());
    let all = all && same_desk.is_none_or(|x| x.all != w.all);
    match w.desk {
        "hyprland" => {
            if all { let _ = crate::prefs::hypr_set_opts(&[("decoration:active_opacity", num(f)), ("decoration:inactive_opacity", num(u))]); }
            if w.apps.is_empty() && same_desk.is_none_or(|x| x.apps.is_empty()) { return; }
            if crate::hyprdesk::conf::here() {
                // (the older config takes no rule back: one that's gone is said as every window's)
                let gone = same_desk.into_iter().flat_map(|x| &x.apps).filter(|o| !w.apps.iter().any(|n| n.names == o.names));
                let line = |r: &Rule, a: f64, b: f64| crate::hyprdesk::conf::opacity(&pattern(&r.names, true), &num(a), &num(b));
                let l: Vec<String> = gone.map(|r| line(r, f, u)).chain(w.apps.iter().map(|r| line(r, r.k, r.k))).collect();
                crate::hyprdesk::conf::batch(&l);
            } else {
                static TURN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                // (a rule's name is used once: one switched off keeps its own)
                let turn = std::process::id().wrapping_mul(1000).wrapping_add(TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
                crate::hypr::eval(&hypr_lua(&w.apps, turn));
            }
        }
        // (the apps' rules go with the others the shell gives mango: niriconf::mango_sync)
        "mango" => if all { let _ = crate::prefs::mango_set(&[("focused_opacity", num(f)), ("unfocused_opacity", num(u))]); },
        "driftwm" => { let _ = crate::prefs::drift_set(&[("decorations.opacity_focused", Value::from(f)), ("decorations.opacity", Value::from(u)), ("monolith.opacity.apps", told(&w.apps, true))]);
            // (its rules are for windows still to open: those there already are told one by one. One
            // whose app was taken off the list gets every window's from then on)
            static SET: Mutex<std::collections::BTreeSet<u64>> = Mutex::new(std::collections::BTreeSet::new());
            let mut set = SET.lock().unwrap_or_else(|e| e.into_inner());
            let of = |l: &[Rule], app: &str| l.iter().find(|r| r.names.iter().any(|n| n.eq_ignore_ascii_case(app))).map(|r| r.k);
            for (id, app, _, focused) in crate::drift::windows() {
                match of(&w.apps, &app) {
                    Some(k) => { set.insert(id); crate::drift::window_opacity(id, k); }
                    None if set.contains(&id) => crate::drift::window_opacity(id, if focused { f } else { u }),
                    None => {}
                }
            }
        }
        "umbriel" => { let _ = crate::prefs::umbriel_set(&[("monolith.opacity.focused", Value::from(f)), ("monolith.opacity.unfocused", Value::from(u)), ("monolith.opacity.apps", told(&w.apps, false))]); }
        "bedrock" => {
            let p = crate::prefs::main_screen_file().with_file_name("opacity.toml");
            let text = bedrock_file(f, u, &w.apps);
            if std::fs::read_to_string(&p).is_ok_and(|t| t == text) { return; }
            if crate::secure::swap_in(&p, &text).is_ok() { crate::umbriel::act("reload-config", json!({})); }
        }
        "sway" => {
            // (an app taken off the list: its rule said before stays in the running sway)
            let gone: Vec<String> = same_desk.into_iter().flat_map(|x| &x.apps).filter(|o| !w.apps.iter().any(|n| n.names == o.names)).map(|r| pattern(&r.names, true)).collect();
            let _ = crate::prefs::sway_opacity(f, told(&w.apps, true), &gone);
        }
        _ => {
            let Some(dir) = crate::makepal::shell_dir() else { return };
            let _ = std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).args(["opacity", &crate::prefs::niri_dir(), &num(f), &num(u), &told(&w.apps, true).to_string()])
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}

// ── Settings → Windows: the apps' rows ──

/// what's looked for in "An app's own opacity"
pub static FIND: Mutex<String> = Mutex::new(String::new());

/// the names of the windows there are now
static OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// an app's name and icon, by its desktop file's name (or a window's own)
pub fn app_named(id: &str) -> (String, String) {
    let e = crate::pages::all_apps().into_iter().find(|a| a.id == id);
    let icon = crate::appicons::of(id).or_else(|| e.as_ref().map(|a| a.icon.clone())).unwrap_or_else(|| id.to_string());
    (e.map_or_else(|| id.to_string(), |a| a.name), icon)
}

/// what can be put on the list: the apps with this in their name, the ones open now first. Nothing
/// typed: those open now
fn offered(q: &str, list: &str) -> Vec<String> {
    let mine = crate::settings::raw()["windows"][list].as_object().cloned().unwrap_or_default();
    let mut l: Vec<String> = Vec::new();
    for w in OPEN.lock().map(|o| o.clone()).unwrap_or_default() {
        let id = crate::appmatch::home(&w);
        if !id.is_empty() && !id.starts_with("monolith-") && !l.contains(&id) && (q.is_empty() || app_named(&id).0.to_lowercase().contains(q)) { l.push(id); }
    }
    if !q.is_empty() { for a in crate::pages::all_apps() { if a.name.to_lowercase().contains(q) && !l.contains(&a.id) { l.push(a.id); } } }
    l.retain(|id| !mine.contains_key(id));
    l.truncate(6);
    l
}

/// under "An app's own opacity": the apps found, each put on the list by a click
#[allow(clippy::too_many_arguments)]
pub fn found(p: &mut crate::draw::Painter, mut pm: Option<&mut tiny_skia::PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::prefs::Hit;
    // (the same list under App rules' "Add an app")
    let rules = st.rows.iter().any(|r| r.key == "apprule:find");
    let (find, add, list) = if rules { ("apprule:find", "apprule:add", "apps") } else { ("winapp:find", "winapp:add", "appOpacity") };
    let q = crate::appicons::typed(st, find, if rules { &crate::apprules::FIND } else { &FIND });
    let at = st.editing.as_ref().is_some_and(|e| st.rows.get(e.0).is_some_and(|r| r.key == find));
    if q.is_empty() && !at { return 0.0; }
    let l = offered(&q, list);
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    if l.is_empty() {
        if q.is_empty() { return 0.0; }
        if let Some(pm) = pm { p.text_k(pm, "No app matches", (x + 6.0) * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
        return 18.0;
    }
    const H: f32 = 46.0;
    for (k, id) in l.iter().enumerate() {
        let yy = y + k as f32 * (H + 4.0);
        let hit = Hit::Set(add, crate::prefs::intern(id));
        if let Some(pm) = pm.as_deref_mut() {
            let hot = st.hover.as_ref() == Some(&hit);
            crate::prefs::boxed(pm, x, yy, w, H, 12.0, if hot { highest } else { crate::prefrail::card(p, high) }, 0.0, high, s);
            let (name, icon) = app_named(id);
            if let Some(ic) = crate::pages::app_icon(p, &icon, (26.0 * s).round() as u32) { crate::draw::blit_over(pm, &ic, ((x + 14.0) * s).round() as i32, ((yy + 10.0) * s).round() as i32, None); }
            let t = p.fit(&name, 13.0 * s, 0, (w - 110.0) * s);
            p.text_k(pm, &t, (x + 52.0) * s, (yy + H / 2.0) * s, 13.0 * s, text, 0);
            crate::cc::glyph_f(p, pm, "add", x + w - 24.0, yy + H / 2.0, 20.0, if hot { accent } else { sub }, s, false);
        }
        hits.push((x, yy, w, H, hit));
    }
    l.len() as f32 * (H + 4.0) - 4.0
}

/// an app put on the list (at 100 %), its opacity changed, or taken off it (None)
pub fn set_app(id: &str, k: Option<f64>) {
    let mut o = crate::settings::raw()["windows"]["appOpacity"].as_object().cloned().unwrap_or_default();
    match k { Some(k) => { o.insert(id.to_string(), json!((k.clamp(0.1, 1.0) * 100.0).round() / 100.0)); } None => { o.remove(id); } }
    if o.is_empty() { crate::settings::unset("windows.appOpacity"); } else { crate::settings::write("windows.appOpacity", Value::Object(o)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(n: &[&str], k: f64) -> Rule { Rule { names: n.iter().map(|x| x.to_string()).collect(), k } }

    #[test]
    fn patterns_need_no_quoting() {
        let p = pattern(&["org.x.app".into(), "c++ \"it\", [a]\\".into()], true);
        assert_eq!(p, "(?i)^(org[.]x[.]app|c[+][+] .it.. .a..)$");
        for bad in ['"', '\\', ',', '\'', '#', ';'] { assert!(!p.contains(bad), "{bad}"); }
        assert_eq!(pattern(&["ab-1".into()], false), "^([Aa][Bb]-1)$");
    }

    #[test]
    fn bedrocks_file_reads_back() {
        let t = bedrock_file(1.0, 0.85, &[r(&["com.spotify.client", "spotify"], 1.0), r(&["a\"b"], 0.5), r(&["spotify"], 0.4)]);
        assert!(t.contains("focused = 1.00\nunfocused = 0.85\n"));
        assert!(t.contains("\"spotify\" = 1.00\n") && !t.contains("0.40"), "{t}");
        assert!(t.contains("\"a\\\"b\" = 0.50\n"), "{t}");
    }

    #[test]
    fn apps_come_from_the_settings() {
        let v = json!({ "windows": { "appOpacity": { "b": 0.7, "a": 7, "": 0.5, "c": "x" } } });
        assert_eq!(apps_of(&v), [("a".to_string(), 1.0), ("b".to_string(), 0.7)]);
        assert!(apps_of(&json!({})).is_empty());
    }

    #[test]
    fn hyprland_is_told_in_its_words() {
        let s = hypr_lua(&[r(&["spotify"], 0.85)], 7);
        assert!(s.contains("name = \"monolith-opacity-7-0\"") && s.contains("class = [=[(?i)^(spotify)$]=]") && s.contains("opacity = \"0.85 override 0.85 override\""), "{s}");
    }
}
