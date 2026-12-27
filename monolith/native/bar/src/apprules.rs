//! Settings → Windows → App rules: where an app's windows open (a workspace, a screen) and how
//! (floating, tiled, maximised, fullscreen, at a size of their own). Kept as windows.apps, by the
//! app's desktop file, so they hold on every desktop; each is told in its own words:
//! niri: window rules of Monolith's (niri_conf.py apps), and the workspace by the shell as the window
//! opens (niri's rules only know workspaces with names); Hyprland: a window rule for each app, sent
//! again whenever its config is read; mango: a rule for each app (niriconf::mango_sync); DriftWM:
//! [[window_rules]], a workspace being its bookmark's place; Umbriel: window rules; Bedrock: apps.toml
//! beside its config; sway: by the shell as the window opens (its own for_window runs again when a
//! title changes after a reload, and would pull a window back from where you put it).

use serde_json::{json, Value};
use std::sync::Mutex;

/// how a window opens
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum How { #[default] Usual, Float, Tile, Max, Full }
impl How {
    fn of(s: &str) -> How { match s { "float" => How::Float, "tile" => How::Tile, "max" => How::Max, "full" => How::Full, _ => How::Usual } }
    fn word(self) -> &'static str { match self { How::Usual => "", How::Float => "float", How::Tile => "tile", How::Max => "max", How::Full => "full" } }
}

/// one app's rule: every name its windows can have (small letters), the workspace (0: where you
/// are), the screen ("": the one in use), how it opens and its size (0: its own)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rule { pub names: Vec<String>, pub ws: u32, pub out: String, pub how: How, pub w: u32, pub h: u32 }
impl Rule {
    fn empty(&self) -> bool { self.ws == 0 && self.out.is_empty() && self.how == How::Usual && self.w == 0 && self.h == 0 }
    fn is(&self, app: &str) -> bool { self.names.iter().any(|n| n.eq_ignore_ascii_case(app.trim())) }
}

/// one app's rule out of the settings
fn read(v: &Value) -> Rule {
    let n = |k: &str, most: u64| v[k].as_f64().map_or(0, |x| x.max(0.0) as u64).min(most) as u32;
    // (a screen's name goes into the desktops' files: letters, digits and a few signs only)
    let out = v["screen"].as_str().unwrap_or("").chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c)).then(|| v["screen"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    let how = How::of(v["how"].as_str().unwrap_or(""));
    // (a size is a floating window's)
    let sized = how == How::Float;
    let side = |k: &str| { let x = n(k, 10000); if sized && x >= 100 { x } else { 0 } };
    Rule { names: Vec::new(), ws: n("workspace", 10), out, how, w: side("width"), h: side("height") }
}

/// the apps with a rule, by name
pub fn apps_of(v: &Value) -> Vec<String> {
    let mut l: Vec<String> = v["windows"]["apps"].as_object().into_iter().flatten().filter(|(id, r)| !id.trim().is_empty() && r.is_object()).map(|(id, _)| id.clone()).collect();
    l.sort_by_key(|id| (crate::winalpha::app_named(id).0.to_lowercase(), id.clone()));
    l
}

/// the rules as the desktops need them, those that say something; `open`: the windows' names now
pub fn rules_of(v: &Value, open: &[String]) -> Vec<Rule> {
    v["windows"]["apps"].as_object().into_iter().flatten().filter(|(id, _)| !id.trim().is_empty())
        .map(|(id, r)| (id, read(r))).filter(|(_, r)| !r.empty())
        .map(|(id, r)| Rule { names: crate::winalpha::names_of(id, open), ..r }).filter(|r| !r.names.is_empty()).collect()
}

/// the desktop goes along to the workspace an app opens on (else it opens there, and you stay)
pub fn follow(v: &Value) -> bool { v["windows"]["appsFollow"].as_bool() != Some(false) }

/// what's to be written
#[derive(Clone, Debug, PartialEq)]
struct Want { desk: &'static str, rules: Vec<Rule>, follow: bool }
#[derive(Default)]
struct Told { now: Option<Want>, next: Option<Want>, busy: bool }
static TOLD: Mutex<Told> = Mutex::new(Told { now: None, next: None, busy: false });

/// Hyprland read its config again: rules said while it runs are gone from it
pub fn forgotten() {
    let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = &mut g.now { w.rules.clear(); }
}

/// Called with every refresh, after winalpha::sync: written (on a thread, the newest last) when
/// something changed; never while no app ever had a rule
pub fn sync(open: &[String]) {
    let v = crate::settings::current();
    let desk = if crate::umbriel::bedrock() { "bedrock" } else { crate::winalpha::desktop() };
    let want = Want { desk, rules: rules_of(&v, open), follow: follow(&v) };
    let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if g.now.as_ref() == Some(&want) || (g.now.as_ref().is_none_or(|n| n.rules.is_empty()) && want.rules.is_empty() && g.next.is_none() && !left(desk)) { return; }
    g.now = Some(want.clone());
    g.next = Some(want);
    if std::mem::replace(&mut g.busy, true) { return; }
    drop(g);
    std::thread::spawn(|| loop {
        let job = { let mut g = TOLD.lock().unwrap_or_else(|e| e.into_inner()); let j = g.next.take(); if j.is_none() { g.busy = false; } j };
        let Some(want) = job else { return };
        apply(&want);
    });
}

/// a file of rules from before is still there while no app has one any more (taken off the list on
/// another desktop, say): looked for once
fn left(desk: &str) -> bool {
    static LOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if LOOKED.swap(true, std::sync::atomic::Ordering::Relaxed) { return false; }
    match desk {
        "bedrock" => file().is_file(),
        "niri" => { let d = crate::prefs::niri_dir(); [format!("{d}/config.kdl"), format!("{d}/config/window-rules.kdl")].iter().any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.contains("monolith app rules"))) }
        "driftwm" | "umbriel" => true,
        _ => false,
    }
}

/// Bedrock's
fn file() -> std::path::PathBuf { crate::prefs::main_screen_file().with_file_name("apps.toml") }

fn toml(rules: &[Rule], follow: bool) -> String {
    let q = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let mut t = format!("# Settings → Windows → App rules (Monolith): where each app's windows open, and how.\nfollow = {follow}\n");
    for r in rules {
        let names: Vec<String> = r.names.iter().filter(|n| !n.chars().any(|c| c.is_control())).map(|n| q(n)).collect();
        t += &format!("\n[[app]]\nnames = [{}]\nworkspace = {}\nscreen = {}\nhow = \"{}\"\nwidth = {}\nheight = {}\n", names.join(", "), r.ws, q(&r.out), r.how.word(), r.w, r.h);
    }
    t
}

/// Hyprland's rules, over the ones said before (Lua)
fn hypr_lua(rules: &[Rule], follow: bool, turn: u32) -> String {
    let mut s = String::from("MonolithApps = MonolithApps or {}; for _, r in ipairs(MonolithApps) do r:set_enabled(false) end; MonolithApps = {}; ");
    for (i, r) in rules.iter().enumerate() {
        let mut f = Vec::new();
        if !r.out.is_empty() { f.push(format!("monitor = \"{}\"", r.out)); }
        if r.ws > 0 { f.push(format!("workspace = \"{}{}\"", r.ws, if follow { "" } else { " silent" })); }
        match r.how { How::Float => f.push("float = true".into()), How::Tile => f.push("tile = true".into()), How::Max => f.push("maximize = true".into()), How::Full => f.push("fullscreen = true".into()), How::Usual => {} }
        if let Some((w, h)) = size(r) { f.push(format!("size = \"{w} {h}\"")); }
        s += &format!("table.insert(MonolithApps, hl.window_rule({{ name = \"monolith-app-{turn}-{i}\", match = {{ class = [=[{}]=] }}, {} }})); ", crate::winalpha::pattern(&r.names, true), f.join(", "));
    }
    s
}
/// both sides of a size, one left to the app being a usual one
fn size(r: &Rule) -> Option<(u32, u32)> {
    match (r.w, r.h) { (0, 0) => None, (w, 0) => Some((w, w * 2 / 3)), (0, h) => Some((h * 3 / 2, h)), (w, h) => Some((w, h)) }
}

/// mango's lines
pub fn mango_lines(v: &Value, open: &[String]) -> Vec<String> {
    let quiet = !follow(v);
    rules_of(v, open).iter().map(|r| {
        let mut f = Vec::new();
        if r.ws > 0 { f.push(format!("tags:{}", r.ws.min(9))); if quiet { f.push("is_tag_silent:1".into()); } }
        if !r.out.is_empty() { f.push(format!("monitor:{}", r.out)); }
        match r.how { How::Float => f.push("is_floating:1".into()), How::Tile => f.push("is_floating:0".into()), How::Max => f.push("is_maximized:1".into()), How::Full => f.push("is_fullscreen:1".into()), How::Usual => {} }
        if let Some((w, h)) = size(r) { f.push(format!("width:{w}")); f.push(format!("height:{h}")); }
        format!("window_rule={},app_id:{}", f.join(","), crate::winalpha::pattern(&r.names, true))
    }).collect()
}

/// [{p: a pattern, …}…], as the scripts take them
fn told(rules: &[Rule], flag: bool) -> Value {
    Value::Array(rules.iter().map(|r| {
        let s = size(r);
        json!({ "p": crate::winalpha::pattern(&r.names, flag), "ws": r.ws, "out": r.out, "how": r.how.word(), "w": s.map_or(0, |x| x.0), "h": s.map_or(0, |x| x.1) })
    }).collect())
}

fn apply(w: &Want) {
    let _one = crate::winalpha::WRITES.lock().unwrap_or_else(|e| e.into_inner());
    match w.desk {
        "hyprland" => {
            if crate::hyprdesk::conf::here() {
                // (the older config takes no rule back: read again, everything said while it runs is
                // said once more, these too, by the shell as it hears of it)
                static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
                let l: Vec<String> = w.rules.iter().flat_map(|r| crate::hyprdesk::conf::app(&crate::winalpha::pattern(&r.names, true), r, size(r), w.follow)).collect();
                let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
                if said.iter().any(|x| !l.contains(x)) { said.clear(); crate::hyprdesk::conf::reload(); std::thread::sleep(std::time::Duration::from_millis(400)); }
                crate::hyprdesk::conf::batch(&l);
                *said = l;
            } else {
                static TURN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let turn = std::process::id().wrapping_mul(1000).wrapping_add(TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
                crate::hypr::eval(&hypr_lua(&w.rules, w.follow, turn));
            }
        }
        // (mango's go with the others the shell gives it: niriconf::mango_sync. sway's: `opened`)
        "mango" | "sway" => {}
        "driftwm" => {
            // (a workspace is a place on its canvas: the bookmark's of that number)
            let mut l = told(&w.rules, true);
            for r in l.as_array_mut().into_iter().flatten() {
                if let Some([x, y]) = r["ws"].as_u64().filter(|n| *n > 0).and_then(crate::drift::place_of) { r["at"] = json!([x, y]); }
                r["follow"] = w.follow.into();
            }
            let _ = crate::prefs::drift_set(&[("monolith.apps", l)]);
        }
        "umbriel" => {
            let mut l = told(&w.rules, false);
            for r in l.as_array_mut().into_iter().flatten() { r["follow"] = w.follow.into(); }
            let _ = crate::prefs::umbriel_set(&[("monolith.apps", l)]);
        }
        "bedrock" => {
            let p = file();
            let text = toml(&w.rules, w.follow);
            if std::fs::read_to_string(&p).is_ok_and(|t| t == text) { return; }
            if crate::secure::swap_in(&p, &text).is_ok() { crate::umbriel::act("reload-config", json!({})); }
        }
        _ => {
            let Some(dir) = crate::makepal::shell_dir() else { return };
            let mut l = told(&w.rules, true);
            // (a window that's sent on to a workspace isn't given the keys here first)
            for r in l.as_array_mut().into_iter().flatten() { r["follow"] = w.follow.into(); }
            let _ = std::process::Command::new("python3").arg(dir.join("scripts/niri_conf.py")).args(["apps", &crate::prefs::niri_dir(), &l.to_string()])
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}

/// what a window that just opened is told by the shell itself (niri: its workspace; sway: all of it)
pub fn opened(id: u64, app: &str) {
    let niri = crate::winalpha::desktop() == "niri";
    if !niri && !crate::sway::here() { return; }
    let v = crate::settings::current();
    let Some(r) = rules_of(&v, &[app.to_string()]).into_iter().find(|r| r.is(app)) else { return };
    let go = follow(&v);
    if niri { if r.ws > 0 { crate::niri::to_workspace(id, r.ws, go); } return; }
    let line = sway_line(&r, id, go);
    let Some((w, h)) = size(&r) else { crate::sway::run(line); return };
    // (the size once more when it has drawn itself: its first picture could take the first one back)
    std::thread::spawn(move || {
        crate::sway::run_now(&line);
        for wait in [120, 300] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            crate::sway::run_now(&format!("[con_id={id}] resize set width {w} px height {h} px"));
        }
    });
}

/// sway's words for a rule, for the window `id`
fn sway_line(r: &Rule, id: u64, go: bool) -> String {
    let mut c: Vec<String> = Vec::new();
    match r.how { How::Float => c.push("floating enable".into()), How::Tile => c.push("floating disable".into()), _ => {} }
    if let Some((w, h)) = size(r) { c.push(format!("resize set width {w} px height {h} px")); }
    if !r.out.is_empty() { c.push(format!("move container to output \"{}\"", r.out)); }
    // (centred before it goes to its workspace: that takes a window back to the workspace in view)
    if r.how == How::Float { c.push("move position center".into()); }
    if r.ws > 0 { c.push(format!("move container to workspace number {}", r.ws)); }
    if r.how == How::Full { c.push("fullscreen enable".into()); }
    if go && (r.ws > 0 || !r.out.is_empty()) { c.push("focus".into()); }
    format!("[con_id={id}] {}", c.join(", "))
}

// ── Settings → Windows → App rules ──

/// what's looked for in "Add an app"
pub static FIND: Mutex<String> = Mutex::new(String::new());
/// the app whose rule is open
pub static OPEN: Mutex<String> = Mutex::new(String::new());

/// one part of an app's rule set ("workspace", "screen", "how", "width", "height"; null: as usual)
pub fn set(id: &str, part: &str, x: Value) {
    let mut o = crate::settings::raw()["windows"]["apps"].as_object().cloned().unwrap_or_default();
    let mut r = o.get(id).and_then(Value::as_object).cloned().unwrap_or_default();
    let nothing = x.is_null() || x.as_str() == Some("") || x.as_f64() == Some(0.0);
    if nothing { r.remove(part); } else { r.insert(part.to_string(), x); }
    o.insert(id.to_string(), Value::Object(r));
    crate::settings::write("windows.apps", Value::Object(o));
}
/// an app put on the list with nothing said yet, and its rule opened
pub fn add(id: &str) {
    if crate::settings::raw()["windows"]["apps"][id].is_null() { set(id, "", Value::Null); }
    if let Ok(mut o) = OPEN.lock() { *o = id.to_string(); }
}
pub fn take_off(id: &str) {
    let mut o = crate::settings::raw()["windows"]["apps"].as_object().cloned().unwrap_or_default();
    o.remove(id);
    if o.is_empty() { crate::settings::unset("windows.apps"); } else { crate::settings::write("windows.apps", Value::Object(o)); }
}

/// a rule in a few words ("Workspace 3 · DP-1 · Floating · 900 × 600")
pub fn words(v: &Value, id: &str) -> String {
    let r = read(&v["windows"]["apps"][id]);
    let mut l: Vec<String> = Vec::new();
    if r.ws > 0 { l.push(crate::i18n::trf("Workspace {}", &[&r.ws.to_string()])); }
    if !r.out.is_empty() { l.push(r.out.clone()); }
    match r.how { How::Float => l.push(crate::i18n::tr("Floating").to_string()), How::Tile => l.push(crate::i18n::tr("Tiled").to_string()), How::Max => l.push(crate::i18n::tr("Maximised").to_string()), How::Full => l.push(crate::i18n::tr("Fullscreen").to_string()), How::Usual => {} }
    if let Some((w, h)) = size(&r) { l.push(format!("{w} × {h}")); }
    if l.is_empty() { crate::i18n::tr("Opens as usual: pick below what it should do").to_string() } else { l.join("  ·  ") }
}

/// a row's value ("apprule.how:firefox")
pub fn value(v: &Value, key: &str) -> Option<Value> {
    let (part, id) = key.strip_prefix("apprule.")?.split_once(':')?;
    let x = &v["windows"]["apps"][id][part];
    Some(match part { "screen" | "how" => Value::String(x.as_str().unwrap_or("").to_string()), _ => json!(x.as_f64().unwrap_or(0.0)) })
}

/// the page's rows: each app, and under the open one what its windows do
pub fn rows(v: &Value) -> Vec<&'static crate::prefs::Row> {
    use crate::prefs::{intern, intern_row, Ctl, Lit, Row, Show};
    const PAGE: &str = "AppRules";
    let open = OPEN.lock().map(|o| o.clone()).unwrap_or_default();
    let mut out = Vec::new();
    let screens = crate::prefs::screen_names();
    let (canvas, sway) = (crate::winalpha::desktop() == "driftwm", crate::sway::here());
    let niri = !sway && crate::winalpha::desktop() == "niri" && !crate::umbriel::bedrock();
    for id in apps_of(v) {
        let on = id == open;
        let row = |key: &str, title: &'static str, desc: &'static str, icon: &'static str, def: Lit, ctl: Ctl| intern_row(Row { page: PAGE, key: intern(&format!("apprule.{key}:{id}")), def, icon, title, desc, ctl, show: Show::Always });
        out.push(intern_row(Row { page: PAGE, key: intern(&format!("apprule:{id}")), def: Lit::Null, icon: "apps", title: intern(&crate::winalpha::app_named(&id).0), desc: intern(&words(v, &id)), ctl: Ctl::Buttons(button(intern(&format!("apprule.open:{id}")), on)), show: Show::Always }));
        if !on { continue; }
        let num = |from: f64, to: f64, step: f64, unit: &'static str, zero: &'static str| Ctl::Number { from, to, step, scale: 1.0, unit, zero };
        out.push(row("workspace", "Workspace", if canvas { "A workspace here is a bookmark: set its place first" } else if niri { "niri only has as many as are in use: past the last one, it opens on the last" } else { "" }, "grid_view", Lit::N(0.0), num(0.0, if crate::mango::here() { 9.0 } else { 10.0 }, 1.0, "", "Where you are")));
        let had = v["windows"]["apps"][&id]["screen"].as_str().unwrap_or("");
        if screens.len() > 1 || !had.is_empty() { out.push(row("screen", "Screen", if !had.is_empty() && !screens.iter().any(|s| s == had) { "This screen isn't connected now: it opens on the one in use" } else { "" }, "monitor", Lit::S(""), Ctl::DynChoice("apprule-screens"))); }
        const ALL: &[(Lit, &str)] = &[(Lit::S(""), "As usual"), (Lit::S("float"), "Floating"), (Lit::S("tile"), "Tiled"), (Lit::S("max"), "Maximised"), (Lit::S("full"), "Fullscreen")];
        const SWAY: &[(Lit, &str)] = &[(Lit::S(""), "As usual"), (Lit::S("float"), "Floating"), (Lit::S("tile"), "Tiled"), (Lit::S("full"), "Fullscreen")];
        const CANVAS: &[(Lit, &str)] = &[(Lit::S(""), "As usual"), (Lit::S("float"), "At a size of its own"), (Lit::S("full"), "Fullscreen")];
        out.push(row("how", "Opens", "", "select_window", Lit::S(""), Ctl::Choice(if canvas { CANVAS } else if sway { SWAY } else { ALL })));
        if read(&v["windows"]["apps"][&id]).how == How::Float {
            out.push(row("width", "Width", "", "width", Lit::N(0.0), num(0.0, 3840.0, 10.0, "px", "Its own")));
            out.push(row("height", "Height", "", "height", Lit::N(0.0), num(0.0, 2160.0, 10.0, "px", "Its own")));
        }
    }
    out
}
/// Change / Done on an app's row (kept for good, each once: the rows are made again with every refresh)
pub fn button(act: &'static str, on: bool) -> &'static [crate::prefs::Btn] {
    static HAD: Mutex<Vec<(&str, bool, &[crate::prefs::Btn])>> = Mutex::new(Vec::new());
    let mut h = HAD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = h.iter().find(|x| x.0 == act && x.1 == on) { return x.2; }
    let b: &'static [crate::prefs::Btn] = Box::leak(Box::new([crate::prefs::Btn { label: if on { "Done" } else { "Change" }, icon: if on { "check" } else { "tune" }, act, primary: false, danger: false }]));
    h.push((act, on, b));
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(n: &str) -> Rule { Rule { names: vec![n.into()], ..Default::default() } }

    #[test]
    fn a_rule_is_read_with_care() {
        let v = read(&json!({ "workspace": 3, "screen": "DP-1", "how": "float", "width": 900, "height": 40 }));
        assert_eq!((v.ws, v.out.as_str(), v.how, v.w, v.h), (3, "DP-1", How::Float, 900, 0));
        // (no size but a floating window's; nothing odd in a screen's name; no eleventh workspace)
        let v = read(&json!({ "workspace": 99, "screen": "DP-1\"; exec x", "how": "tile", "width": 900 }));
        assert_eq!((v.ws, v.out.as_str(), v.w), (10, "", 0));
        assert!(read(&json!({})).empty() && read(&json!({ "how": "what" })).empty());
    }

    #[test]
    fn bedrocks_file() {
        let t = toml(&[Rule { ws: 2, how: How::Max, ..r("a\"b") }], false);
        assert!(t.contains("follow = false\n") && t.contains("names = [\"a\\\"b\"]\nworkspace = 2\nscreen = \"\"\nhow = \"max\"\n"), "{t}");
    }

    #[test]
    fn hyprland_and_sway_in_their_words() {
        let x = Rule { ws: 4, out: "DP-2".into(), how: How::Float, w: 900, ..r("spotify") };
        let s = hypr_lua(std::slice::from_ref(&x), false, 5);
        assert!(s.contains("class = [=[(?i)^(spotify)$]=] }, monitor = \"DP-2\", workspace = \"4 silent\", float = true, size = \"900 600\""), "{s}");
        assert_eq!(sway_line(&x, 7, true), "[con_id=7] floating enable, resize set width 900 px height 600 px, move container to output \"DP-2\", move position center, move container to workspace number 4, focus");
        assert_eq!(sway_line(&Rule { how: How::Full, ..r("x") }, 7, true), "[con_id=7] fullscreen enable");
    }
}
