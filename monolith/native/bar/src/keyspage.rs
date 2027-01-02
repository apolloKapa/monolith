//! Settings → Keyboard shortcuts: what each does with every key it has (scripts/keys.py's groups),
//! a key's name as it's on your keyboard, and the list to add one from.
use crate::draw::Painter;
use crate::osk::Map;
use crate::prefs::{intern, intern_row, Btn, Ctl, Hit, Lit, Prefs, Row, Show};
use serde_json::Value;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use xkbcommon::xkb;

/// as the last list had them: the tab they're for, the shortcuts, why there are none
#[derive(Default)]
pub struct Read { pub tab: String, pub groups: Vec<Value>, pub desktop: String, pub error: String }
pub static READ: Mutex<Read> = Mutex::new(Read { tab: String::new(), groups: Vec::new(), desktop: String::new(), error: String::new() });
/// the new shortcut waiting for its keys: the command, and what it's called
/// (what it does is one of the list's own: `ACT` and its act, in place of a command)
pub const ACT: char = '\u{1}';
pub static NEW: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
/// what's typed in Find
pub static FIND: Mutex<String> = Mutex::new(String::new());
/// every app shown under Add (not only the ones matching what's typed)
pub static ALL_APPS: AtomicBool = AtomicBool::new(false);
/// the keyboard's layout as the desktop gave it, and which of its languages is on
static LAYOUT: Mutex<(String, u32)> = Mutex::new((String::new(), 0));

pub(crate) const SECTIONS: &[(&str, &str, &str)] = &[("keys-apps", "Apps", "apps"), ("keys-monolith", "Monolith", "dashboard"), ("keys-windows", "Windows", "select_window"), ("keys-workspaces", "Workspaces", "view_carousel"),
    ("keys-monitors", "Monitors", "monitor"), ("keys-sizes", "Sizes", "aspect_ratio"), ("keys-screenshots", "Screenshots", "screenshot_monitor"), ("keys-media", "Media, volume and brightness", "volume_up"),
    ("keys-zoom", "Zoom", "zoom_in"), ("keys-session", "Session", "power_settings_new")];

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// keys.py's list (Super + P's, keygrid.rs)
pub(crate) fn list() -> Option<Value> {
    let out = std::process::Command::new("python3").arg(crate::makepal::shell_dir()?.join("scripts/keys.py")).arg("list").stdin(std::process::Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// one was just changed here: the next list is waited for (else the row shows the old keys a moment)
pub fn touched() { MADE.fetch_add(1, Ordering::SeqCst); TOUCHED.store(true, Ordering::SeqCst); }
/// what's still to be changed, in order; the first is being changed now
pub fn line() -> std::sync::MutexGuard<'static, std::collections::VecDeque<(String, Value)>> {
    static LINE: Mutex<std::collections::VecDeque<(String, Value)>> = Mutex::new(std::collections::VecDeque::new());
    lock(&LINE)
}
/// keys.py told to change something (on a thread), and the list read again after it: it's there for
/// the row when the answer is
pub fn run(args: &[String]) -> std::io::Result<std::process::Output> {
    let d = crate::makepal::shell_dir().ok_or_else(|| std::io::Error::other("no shell"))?;
    let ran = std::process::Command::new("python3").arg(d.join("scripts/keys.py")).args(args).stdin(std::process::Stdio::null()).output();
    MADE.fetch_add(1, Ordering::SeqCst);
    ask();
    TOUCHED.store(false, Ordering::SeqCst);
    ran
}
static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TOUCHED: AtomicBool = AtomicBool::new(true);
/// one reading at a time; and whether another was wanted meanwhile
static BUSY: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);

/// the page is read: the shortcuts as they were last time at once, and the list asked again behind
/// it (keys.py takes a tenth of a second, and it held everything up at each opening and click)
pub fn load(tab: &str) {
    lock(&READ).tab = tab.to_string();
    if TOUCHED.swap(false, Ordering::SeqCst) { ask(); return; }
    if BUSY.swap(true, Ordering::SeqCst) { AGAIN.store(true, Ordering::SeqCst); return; }
    std::thread::spawn(|| loop {
        let new = ask();
        if new { crate::pages::redraw_listed(); }
        if !AGAIN.swap(false, Ordering::SeqCst) { BUSY.store(false, Ordering::SeqCst); return; }
    });
}
/// Settings opened: the shortcuts are read behind it once, so their page needn't wait for them the
/// first time it's turned to (a tenth of a second with everything standing still)
pub fn warm() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if cfg!(test) || DONE.swap(true, Ordering::SeqCst) || BUSY.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        let made = MADE.load(Ordering::SeqCst);
        ask();
        // (none changed meanwhile: this list is the one the page would have waited for)
        TOUCHED.store(false, Ordering::SeqCst);
        if MADE.load(Ordering::SeqCst) != made { TOUCHED.store(true, Ordering::SeqCst); }
        while AGAIN.swap(false, Ordering::SeqCst) { if ask() { crate::pages::redraw_listed(); } }
        BUSY.store(false, Ordering::SeqCst);
    });
}
/// keys.py asked; whether anything is different now
fn ask() -> bool {
    let made = MADE.load(Ordering::SeqCst);
    let ran = crate::makepal::shell_dir().map(|d| std::process::Command::new("python3").arg(d.join("scripts/keys.py")).arg("list").output());
    let v: Value = match &ran { Some(Ok(o)) => serde_json::from_slice(&o.stdout).unwrap_or_default(), _ => Value::Null };
    // (one changed while this was read: it's of before that)
    if MADE.load(Ordering::SeqCst) != made { return false; }
    let old = std::mem::replace(&mut *crate::prefs::old_keys().lock().unwrap_or_else(|e| e.into_inner()), v["old"].clone());
    let mut r = lock(&READ);
    let groups = v["groups"].as_array().cloned().unwrap_or_default();
    let desktop = v["desktop"].as_str().unwrap_or("").to_string();
    let error = if !groups.is_empty() { String::new() } else if let Some(e) = v["error"].as_str().or(v["old"]["why"].as_str()) { e.to_string() } else {
        match ran { Some(Ok(o)) => String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect(), _ => "Python (python3) isn't installed, and the shortcuts are changed with it".into() }
    };
    let new = old != v["old"] || r.groups != groups || r.desktop != desktop || r.error != error;
    (r.groups, r.desktop, r.error) = (groups, desktop, error);
    new
}

/// the page opened: nothing looked for, nothing half added
pub fn fresh() { lock(&FIND).clear(); *lock(&NEW) = Default::default(); ALL_APPS.store(false, Ordering::Relaxed); }

/// the shortcut a row is of ("bind@…"; the new one: nothing yet but its name)
pub fn group(key: &str) -> Option<Value> {
    if key == "bind-add" { return Some(serde_json::json!({ "act": "", "keys": [] })); }
    let act = key.strip_prefix("bind@")?;
    lock(&READ).groups.iter().find(|g| g["act"].as_str() == Some(act)).cloned()
}
pub fn changed(key: &str) -> bool { group(key).is_some_and(|g| g["changed"].as_bool() == Some(true)) }

/// what keys.py is told for a row's change
pub fn args(key: &str, v: &Value) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let g = group(key).unwrap_or_default();
    let keys = v["keys"].as_str().unwrap_or("").to_string();
    // (one of the list's own: as another set of keys in its row, wherever that is)
    // (let go of first: what's called here asks for it again)
    let own = if key == "bind-add" { lock(&NEW).0.strip_prefix(ACT).map(String::from) } else { None };
    if let Some(act) = own { return args(&format!("bind@{act}"), v); }
    if key == "bind-add" { a = vec!["add".into(), keys, serde_json::json!({ "type": "app", "cmd": lock(&NEW).0.clone() }).to_string()]; }
    else if v["restore"].as_bool() == Some(true) { a = vec!["restore".into(), g["act"].as_str().unwrap_or("").into()]; }
    // (taken away: one of your own goes with its last keys, Monolith's stays, to be given others)
    else if let Some(k) = v["drop"].as_str() { return vec![if g["added"].as_bool() == Some(true) { "remove" } else { "clear" }.into(), k.into()]; }
    else if let Some(k) = v["from"].as_str() { a.extend(["change".into(), k.into(), keys]); }
    // (no keys, but its line is there: that one is given them)
    else if let (Some(k), true) = (g["off"][0].as_str(), g["keys"].as_array().is_none_or(|k| k.is_empty())) { a.extend(["change".into(), k.into(), keys]); }
    else { a = vec!["add".into(), keys, serde_json::json!({ "type": "like", "raw": g["raw"], "props": g["props"] }).to_string()]; }
    if v["replace"].as_bool() == Some(true) { a.push("--replace".into()); }
    a
}

// ── the page's rows ──
fn row(key: &str, icon: &'static str, title: &str, desc: &str, ctl: Ctl) -> &'static Row {
    intern_row(Row { page: "Keybinds", key: intern(key), def: Lit::S(""), icon, title: intern(title), desc: intern(desc), ctl, show: Show::Always })
}

/// sway with no keymap of Monolith's (its keys are your own config's lines)
fn sway_own() -> bool {
    crate::sway::here() && !std::env::var("XDG_CONFIG_HOME").ok().filter(|x| !x.is_empty()).map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config")).join("sway/monolith/keys").exists()
}

/// what's typed in Find fits a shortcut: its words anywhere in what it does or its keys; keys
/// written whole ("Super + B") only the ones that are just that
pub(crate) fn fits(q: &str, title: &str, sec: &str, keys: &[(String, String)]) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() { return true; }
    let flat = |t: &str| { let mut p: Vec<String> = t.to_lowercase().split('+').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(); p.sort(); p };
    if q.contains('+') && !q.trim_end().ends_with('+') {
        let want = flat(&q);
        return keys.iter().any(|(k, nice)| flat(k) == want || flat(nice) == want);
    }
    // (keys with spaces between, "super shift s": ones that have them all, not every shortcut with
    // an s somewhere in its words)
    let said: Vec<&str> = q.split(|c: char| c == '+' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    let held = |w: &str| w == "win" || ["super", "ctrl", "alt", "shift"].iter().any(|m| w == *m || w == nice(m).to_lowercase());
    if said.len() > 1 && held(said[0]) {
        return keys.iter().any(|(k, shown)| {
            let mut words: Vec<String> = format!("{k}+{shown}").to_lowercase().split(|c: char| matches!(c, '+' | '_') || c.is_whitespace()).filter(|w| !w.is_empty()).map(String::from).collect();
            words.dedup();
            said.iter().all(|w| words.iter().any(|x| if w.chars().count() == 1 { x == w } else { x.starts_with(if *w == "win" { "super" } else { w }) }))
        });
    }
    let hay = format!("{} {} {} {} {}", title.to_lowercase(), crate::i18n::tr(title).to_lowercase(), sec.to_lowercase(), crate::i18n::tr(sec).to_lowercase(),
        keys.iter().map(|(k, n)| format!("{} {}", k, n)).collect::<Vec<_>>().join(" ").to_lowercase().replace('+', " "));
    q.replace('+', " ").split_whitespace().all(|w| hay.contains(w))
}

/// a shortcut's name in your language (a profile's own name stays as it is)
fn called(title: &str) -> String {
    match title.strip_prefix("Profile: ") { Some(p) => crate::i18n::trf("Profile: {}", &[&p]), None => crate::i18n::tr(title).to_string() }
}

/// what the two menus under Add a shortcut have: Monolith's own (its menus, the apps it opens,
/// screenshots, sound, zoom, power), or (`win`) what's done with windows, workspaces and screens
fn menu(groups: &[Value], win: bool) -> Vec<(String, String)> {
    const OWN: [&str; 6] = ["Apps", "Monolith", "Screenshots", "Media, volume and brightness", "Zoom", "Session"];
    // (the ones looked for most first; the rest as the list has them)
    const FIRST: [&str; 6] = ["Close the window", "Minimise the window", "Fullscreen", "Maximise", "Maximise (floating windows too)", "Float or tile the window"];
    let mut l: Vec<&Value> = groups.iter().filter(|g| g["raw"].as_str().is_some_and(|r| !r.is_empty()) && OWN.contains(&g["menu"].as_str().or(g["section"].as_str()).unwrap_or("")) != win).collect();
    if win { l.sort_by_key(|g| FIRST.iter().position(|f| g["title"].as_str() == Some(f)).unwrap_or(FIRST.len())); }
    l.into_iter().filter_map(|g| {
        let title = called(g["title"].as_str()?);
        let keys = has(g);
        Some((g["act"].as_str()?.to_string(), if keys.is_empty() { title } else { format!("{title}  ·  {keys}") }))
    }).collect()
}
/// a shortcut's keys now, in words
fn has(g: &Value) -> String { g["keys"].as_array().into_iter().flatten().filter_map(|k| k["key"].as_str()).map(said).collect::<Vec<_>>().join(",  ") }
fn menu_opts(groups: &[Value], win: bool) -> &'static [(Lit, &'static str)] {
    let mut l = vec![(String::new(), crate::i18n::tr("Pick one").to_string())];
    l.extend(menu(groups, win));
    crate::prefs::intern_opts(l)
}
/// what a menu says is picked: what's being added, when it's one of its own
pub fn menu_value(key: &str) -> String {
    let Some(act) = lock(&NEW).0.strip_prefix(ACT).map(String::from) else { return String::new() };
    if menu(&lock(&READ).groups, key == "bind-win").iter().any(|o| o.0 == act) { act } else { String::new() }
}

/// some shortcuts' rows on another page (Gaming → Clips), by what they do, in this order
pub fn rows_of(titles: &[&str]) -> Vec<&'static Row> {
    let r = lock(&READ);
    titles.iter().filter_map(|t| {
        let g = r.groups.iter().find(|g| g["title"].as_str() == Some(t))?;
        let fixed = g["keys"].as_array().and_then(|k| k.iter().find_map(|k| k["fixed"].as_str().filter(|f| !f.is_empty()))).unwrap_or("");
        Some(intern_row(Row { page: "Clips", key: intern(&format!("bind@{}", g["act"].as_str()?)), def: Lit::S(""), icon: "keyboard", title: intern(t), desc: intern(fixed), ctl: Ctl::Keys, show: Show::Always }))
    }).collect()
}

fn info(icon: &'static str, title: &str, desc: &str) -> &'static Row { row("", icon, title, desc, Ctl::Info) }

pub fn rows() -> Vec<&'static Row> {
    let q = lock(&FIND).trim().to_string();
    let find = || row("keys:find", "search", "", "", Ctl::Field { placeholder: "Find a shortcut: what it does, or its keys (super b)" });
    // (sway, its keys yours alone: as they are, to be changed in the file)
    if sway_own() {
        let mut out = vec![
            row("", "edit_note", "Change your keybinds", "sway's keys are the bindsym lines in your sway config. Save the file, then Reload: sway reads it again",
                Ctl::Buttons(&[Btn { label: "Reload", icon: "refresh", act: "wmkeys:reload", primary: false, danger: false }, Btn { label: "Open folder", icon: "folder_open", act: "wmkeys:folder", primary: false, danger: false }, Btn { label: "Open the file", icon: "open_in_new", act: "wmkeys:file", primary: true, danger: false }])),
            find(),
        ];
        out.extend(crate::launcher::wm_keys().into_iter().filter(|(k, what)| fits(&q, what, "", &[(k.clone(), said(k))])).map(|(k, what)| info("keyboard", &what, &said(&k))));
        if out.len() == 2 { out.push(info("search_off", "No shortcut matches", "")); }
        return out;
    }
    let r = lock(&READ);
    let want = SECTIONS.iter().find(|s| s.0 == r.tab).map_or(if r.tab == "keys-other" { "-" } else { "" }, |s| s.1);
    let mut out = vec![find()];
    if !r.error.is_empty() { out.push(info("error", "Your shortcuts couldn't be read", &r.error)); return out; }
    let whole = want.is_empty() && q.is_empty();
    if whole {
        let all = ALL_APPS.load(Ordering::Relaxed);
        out.push(row("bind-cmd", "add", "Add a shortcut", "Pick what it does, then press its keys, or a button at your mouse's side", Ctl::FieldBtn { placeholder: "An app, an action or a command", label: if all { "Fewer" } else { "All apps" }, icon: "apps" }));
        out.push(row("", "", "", "", Ctl::Custom("bind:apps")));
        out.push(row("bind-mono", "dashboard", "Monolith actions", "Its menus, switches, screenshots, sound, power…", Ctl::Choice(menu_opts(&r.groups, false))));
        out.push(row("bind-win", "select_window", "Window actions", "Close, fullscreen, float, workspaces, screens…", Ctl::Choice(menu_opts(&r.groups, true))));
        let new = lock(&NEW).clone();
        if !new.0.is_empty() {
            let keys = new.0.strip_prefix(ACT).and_then(|a| r.groups.iter().find(|g| g["act"].as_str() == Some(a))).map(has).unwrap_or_default();
            let said = if !keys.is_empty() { crate::i18n::trf("It has {} already: these keys come on top", &[&keys]) } else if new.0 == new.1 { crate::i18n::tr("Runs this command").to_string() } else { String::new() };
            out.push(row("bind-add", "add_circle", &new.1, &said, Ctl::Keys));
        }
    }
    let first = out.len();
    let mut last = "";
    for g in &r.groups {
        let (Some(act), Some(title), sec) = (g["act"].as_str(), g["title"].as_str(), g["section"].as_str().unwrap_or("")) else { continue };
        let known = SECTIONS.iter().find(|s| s.1 == sec);
        if !(want.is_empty() || sec == want || want == "-" && known.is_none()) { continue; }
        let keys: Vec<(String, String)> = g["keys"].as_array().into_iter().flatten().filter_map(|k| k["key"].as_str()).map(|k| (k.to_string(), said(k))).collect();
        if !fits(&q, title, sec, &keys) { continue; }
        let sec = intern(sec);
        if sec != last && (want.is_empty() || want == "-") { out.push(row("", "", sec, "", Ctl::Head)); last = sec; }
        // (set somewhere else: where, in place of its words)
        let fixed = g["keys"].as_array().and_then(|k| k.iter().find_map(|k| k["fixed"].as_str().filter(|f| !f.is_empty()))).unwrap_or("");
        out.push(row(&format!("bind@{act}"), known.map_or("keyboard", |s| s.2), if title.starts_with("Profile: ") { intern(&called(title)) } else { title }, fixed, Ctl::Keys));
    }
    // (switching the keyboard's language: a keyboard option, not a shortcut, set here too)
    let lang = "switch change keyboard keyboards language languages lang layout layouts input xkb toggle greek english";
    if (want.is_empty() || want == "-") && fits(&q, "Switch keyboard language", lang, &[(crate::prefs::kb_switch_words(), String::new())]) {
        if whole { out.push(row("", "", "Keyboard language", "", Ctl::Head)); }
        out.push(intern_row(Row { page: "Keybinds", key: "kb:switch", def: Lit::S("none"), icon: "translate", title: "Switch keyboard language", desc: "Also in Devices › Keyboard & mouse", ctl: Ctl::Choice(crate::prefs::KB_SWITCH), show: Show::Always }));
    }
    // (the mouse's, on Umbriel: part of it, not keys to change (#64))
    let mouse = crate::prefs::MOUSE_MOVE;
    if crate::umbriel::here() && !crate::umbriel::bedrock() && (want.is_empty() || want == "Windows") && fits(&q, mouse.0, "super mouse drag move resize window", &[]) { out.push(info("mouse", mouse.0, mouse.1)); }
    if out.len() == first {
        // (keys looked for that nothing has: they're free)
        let free = q.contains('+') && !q.ends_with('+');
        out.push(info(if free { "check_circle" } else { "search_off" }, if free { "Nothing uses those keys" } else { "No shortcut matches" }, if free { "They're free for a shortcut of yours" } else { "" }));
    }
    if whole {
        // (your keys from before Monolith, kept by the installer; Monolith's own back)
        let o = crate::prefs::old_keys().lock().map(|o| o.clone()).unwrap_or_default();
        out.push(row("", "", "All of them", "", Ctl::Head));
        if o["count"].as_u64().unwrap_or(0) > 0 || o["undo"].as_bool() == Some(true) || !crate::prefs::old_keys_msg().lock().map(|m| m.is_empty()).unwrap_or(true) { out.push(row("", "", "", "", Ctl::Custom("keys:old"))); }
        out.push(row("", "", "", "", Ctl::Custom("keys:reset")));
    }
    out
}

// ── a key's name ──
/// a key as it's on the keyboard: "Volume up", "←", "&"
pub fn nice(key: &str) -> String {
    let k = key.trim();
    let l = k.to_ascii_lowercase();
    // (a mouse's 6th button and on: by its number)
    let nth = l.strip_prefix("mouse:").and_then(|n| n.parse::<u32>().ok()?.checked_sub(271)).or_else(|| l.strip_prefix("mouse")?.parse().ok());
    if let Some(n @ 6..=16) = nth { return crate::i18n::trf("Mouse button {}", &[&n.to_string()]); }
    let t = match l.as_str() {
        "super" | "mod" | "mod4" | "logo" => "Super", "ctrl" | "control" => "Ctrl", "alt" | "mod1" => "Alt", "shift" => "Shift", "mod5" | "iso_level3_shift" => "AltGr", "none" => "",
        "return" => "Enter", "backspace" => "Backspace", "escape" => "Esc", "delete" => "Delete", "space" => "Space", "tab" => "Tab", "iso_left_tab" => "Tab", "print" => "Print",
        "left" => "←", "right" => "→", "up" => "↑", "down" => "↓", "page_up" | "prior" => "Page Up", "page_down" | "next" => "Page Down",
        "wheelscrollup" | "mouse_up" => "Scroll up", "wheelscrolldown" | "mouse_down" => "Scroll down", "wheelscrollleft" | "mouse_left" => "Scroll left", "wheelscrollright" | "mouse_right" => "Scroll right",
        "mouse:272" => "Left click", "mouse:273" => "Right click", "mouse:274" | "mousemiddle" => "Middle click", "mouse:275" | "mouseback" => "Mouse back", "mouse:276" | "mouseforward" => "Mouse forward",
        "xf86audioraisevolume" => "Volume up", "xf86audiolowervolume" => "Volume down", "xf86audiomute" => "Mute", "xf86audiomicmute" => "Mic mute",
        "xf86audioplay" => "Play", "xf86audiopause" => "Pause (media)", "xf86audionext" => "Next track", "xf86audioprev" => "Previous track", "xf86audiostop" => "Stop",
        "xf86monbrightnessup" => "Brightness up", "xf86monbrightnessdown" => "Brightness down", "xf86poweroff" => "Power", "xf86calculator" => "Calculator",
        "kp_add" => "Num +", "kp_subtract" => "Num -", "kp_multiply" => "Num *", "kp_divide" => "Num /", "kp_enter" => "Num Enter", "kp_decimal" | "kp_delete" => "Num .", "kp_insert" => "Num 0", "kp_end" => "Num 1", "kp_down" => "Num 2", "kp_next" | "kp_page_down" => "Num 3", "kp_left" => "Num 4", "kp_begin" => "Num 5",
        "kp_right" => "Num 6", "kp_home" => "Num 7", "kp_up" => "Num 8", "kp_prior" | "kp_page_up" => "Num 9",
        "scroll_lock" => "Scroll Lock", "num_lock" => "Num Lock", "caps_lock" => "Caps Lock", _ => "",
    };
    if !t.is_empty() || l == "none" { return crate::i18n::tr(t).to_string(); }
    if let Some(n) = l.strip_prefix("kp_") { return format!("Num {}", nice(n)); }
    let sym = xkb::keysym_from_name(k, xkb::KEYSYM_CASE_INSENSITIVE);
    let c = xkb::keysym_to_utf8(sym);
    let c = c.trim_end_matches('\0');
    if !c.trim().is_empty() && !c.chars().any(char::is_control) { return if c == "ß" { c.into() } else { c.to_uppercase() }; }
    // (XF86LaunchMail: "Launch Mail")
    let n = k.strip_prefix("XF86").unwrap_or(k).replace('_', " ");
    let mut s = String::new();
    for (i, ch) in n.chars().enumerate() {
        if i > 0 && ch.is_uppercase() && s.chars().last().is_some_and(|p| p.is_lowercase()) { s.push(' '); }
        s.push(ch);
    }
    // (the Home key isn't the home folder)
    crate::i18n::theirs(&s)
}
/// a shortcut's keys, each by its name
pub fn caps(keys: &str) -> Vec<String> { keys.split('+').map(nice).filter(|t| !t.is_empty()).collect() }
pub fn said(keys: &str) -> String { caps(keys).join(" + ") }

/// what keys.py said of a change, its keys by their names and in your language
pub fn reworded(m: &str) -> String {
    for (at, t) in [(" is already used in ", "{} is already used in “{}”"), (" can't be a shortcut: Ctrl + Alt with F1 to F12 switches to a text console", "{} can't be a shortcut: Ctrl + Alt with F1 to F12 switches to a text console")] {
        let Some((k, rest)) = m.split_once(at) else { continue };
        let k = said(&k.replace(" + ", "+"));
        let Some((what, more)) = rest.strip_prefix('“').and_then(|r| r.split_once('”')) else { return crate::i18n::trf(t, &[&k]) };
        let s = crate::i18n::trf(t, &[&k, &crate::i18n::tr(what)]);
        return if more.is_empty() { s } else { format!("{s}{}", crate::i18n::tr(more)) };
    }
    crate::i18n::tr(m).to_string()
}

pub fn layout_is(text: Option<&str>, group: Option<u32>) {
    let mut l = lock(&LAYOUT);
    if let Some(t) = text { if l.0 != t { l.0 = t.to_string(); } }
    if let Some(g) = group { l.1 = g; }
}

/// what a key's shortcut is written with: what the key types by itself in the language that's on,
/// in Latin letters (a Greek or Russian keyboard's: its Latin language's, else where the key is), as
/// the desktops look a shortcut up. By where it is on a US keyboard, a French A was saved as Q
pub fn key_of(code: u32) -> Option<String> {
    thread_local! { static MAP: std::cell::RefCell<(String, Option<Map>)> = const { std::cell::RefCell::new((String::new(), None)) }; }
    let (text, g) = lock(&LAYOUT).clone();
    if text.is_empty() { return None; }
    MAP.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 != text { *m = (text.clone(), Map::new(&text)); }
        m.1.as_ref().and_then(|m| key_in(m, g, code))
    })
}
fn key_in(m: &Map, g: u32, code: u32) -> Option<String> {
    // (the number pad's: with Num Lock on it said KP_1, which no desktop ever sees as the key)
    if (71..=83).contains(&code) { let n = xkb::keysym_get_name(xkb::Keysym::new(m.sym(g as usize, code))); return n.starts_with("KP_").then_some(n); }
    // (only the keys that type: Enter, F5 and the rest are the same on every keyboard)
    if !(2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([86]).any(|c| c == code) { return None; }
    let latin = |s: u32| (0x21..0x7f).contains(&s) || (0xa1..0x3ff).contains(&s);
    let sym = std::iter::once(g as usize).chain(0..m.names().len()).map(|g| m.sym(g, code)).find(|s| latin(*s))?;
    let n = xkb::keysym_get_name(xkb::Keysym::new(sym));
    Some(match n.as_str() {
        "minus" => "Minus", "equal" => "Equal", "bracketleft" => "BracketLeft", "bracketright" => "BracketRight", "semicolon" => "Semicolon", "apostrophe" => "Apostrophe", "grave" => "Grave",
        "backslash" => "Backslash", "comma" => "Comma", "period" => "Period", "slash" => "Slash", n if n.len() == 1 => return Some(n.to_ascii_uppercase()), n => return Some(n.to_string()),
    }.to_string())
}

// ── a row's keys ──
/// one part of a row's keys: a set of them, the box recording new ones, the + for more
#[derive(Clone, Debug, PartialEq)]
pub enum Part { Set(usize), Rec, Add }
#[derive(Clone, Debug)]
pub struct Placed { pub part: Part, pub x: f32, pub line: usize, pub w: f32, pub caps: Vec<String> }

const CAP: f32 = 24.0;
const SET: f32 = 34.0;
const REC_W: f32 = 148.0;
pub const LINE: f32 = SET + 6.0;
fn cap_w(p: &mut Painter, t: &str, s: f32) -> f32 { (p.width_k(t, 11.0 * s, 5) / s + 14.0).max(CAP) }

/// where each goes, from the right, in as many lines as they take. `rec`: keys being recorded, in
/// the place of the set that has them now, or as one more
pub fn lay(p: &mut Painter, g: &Value, rec: Option<Option<&str>>, room: f32, s: f32) -> (Vec<Placed>, usize) {
    let mut l: Vec<Placed> = Vec::new();
    let none = Vec::new();
    let sets = g["keys"].as_array().unwrap_or(&none);
    let mut at_set = false;
    for (k, set) in sets.iter().enumerate() {
        let key = set["key"].as_str().unwrap_or("");
        if rec == Some(Some(key)) { at_set = true; l.push(Placed { part: Part::Rec, x: 0.0, line: 0, w: REC_W, caps: Vec::new() }); continue; }
        let caps = caps(key);
        let x = if set["fixed"].as_str().is_some_and(|f| !f.is_empty()) { 10.0 } else { 28.0 };
        let w = caps.iter().map(|c| cap_w(p, c, s) + 4.0).sum::<f32>() - 4.0 + 5.0 + x;
        l.push(Placed { part: Part::Set(k), x: 0.0, line: 0, w, caps });
    }
    if rec.is_some() && !at_set { l.push(Placed { part: Part::Rec, x: 0.0, line: 0, w: REC_W, caps: Vec::new() }); }
    else if g["raw"].as_str().is_some_and(|r| !r.is_empty()) || sets.is_empty() {
        let w = if sets.is_empty() { p.width_k("Set keys", 11.5 * s, 5) / s + 44.0 } else { SET };
        l.push(Placed { part: Part::Add, x: 0.0, line: 0, w, caps: Vec::new() });
    }
    let (mut x, mut line, mut from) = (0.0, 0, 0);
    let mut ends = Vec::new();
    for k in 0..l.len() {
        if x > 0.0 && x + l[k].w > room { ends.push((from, k, x - 6.0)); from = k; x = 0.0; line += 1; }
        l[k].x = x; l[k].line = line; x += l[k].w + 6.0;
    }
    ends.push((from, l.len(), x - 6.0));
    for (a, b, w) in ends { for e in &mut l[a..b] { e.x += room - w; } }
    (l, line + 1)
}

/// colours a row's keys are drawn with
pub struct Ink { pub well: tiny_skia::Color, pub cap: tiny_skia::Color, pub text: tiny_skia::Color, pub sub: tiny_skia::Color, pub accent: tiny_skia::Color, pub on_accent: tiny_skia::Color, pub danger: tiny_skia::Color }

#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut tiny_skia::PixmapMut, i: usize, g: &Value, placed: &[Placed], x0: f32, top: f32, st: &Prefs, ink: &Ink, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, s: f32) {
    use crate::draw::lerp;
    let faint = |c: tiny_skia::Color, a: f32| { let mut c = c; c.set_alpha(c.alpha() * a); c };
    let over = |h: &Hit| st.hover.as_ref() == Some(h);
    for e in placed {
        let (x, y) = (x0 + e.x, top + e.line as f32 * LINE);
        let mid = y + SET / 2.0;
        match e.part {
            Part::Set(k) => {
                let fixed = g["keys"][k]["fixed"].as_str().is_some_and(|f| !f.is_empty());
                let hit = Hit::KeySet(i, k);
                let hov = over(&hit) && !fixed;
                Painter::pill(pm, x * s, y * s, e.w * s, SET * s, 10.0 * s, if hov { lerp(ink.well, ink.text, 0.08) } else { ink.well });
                let mut cx = x + 5.0;
                for c in &e.caps {
                    let w = cap_w(p, c, s);
                    // (a keycap: its edge under it, a touch darker)
                    let face = if hov { lerp(ink.cap, ink.accent, 0.22) } else { ink.cap };
                    if !fixed { Painter::pill(pm, cx * s, (y + 5.0) * s, w * s, (CAP + 1.0) * s, 7.0 * s, lerp(ink.cap, ink.well, 0.55)); }
                    Painter::pill(pm, cx * s, (y + 5.0) * s, w * s, (CAP - 1.0) * s, 7.0 * s, if fixed { lerp(ink.cap, ink.well, 0.6) } else { face });
                    let tw = p.width_k(c, 11.0 * s, 5) / s;
                    p.text_k(pm, c, (cx + (w - tw) / 2.0) * s, (mid - 0.5) * s, 11.0 * s, if fixed { ink.sub } else { ink.text }, 5);
                    cx += w + 4.0;
                }
                hits.push((x, y, e.w - if fixed { 0.0 } else { 24.0 }, SET, hit));
                if !fixed {
                    let hit = Hit::KeyDrop(i, k);
                    let on = over(&hit);
                    let bx = x + e.w - 24.0;
                    if on { Painter::pill(pm, bx * s, (mid - 10.0) * s, 20.0 * s, 20.0 * s, 10.0 * s, faint(ink.danger, 0.25)); }
                    crate::cc::glyph_f(p, pm, "close", bx + 10.0, mid, 14.0, if on { ink.danger } else { faint(ink.sub, 0.75) }, s, false);
                    hits.push((bx, y, 24.0, SET, hit));
                }
            }
            Part::Rec => {
                let conflict = st.bind_msg.as_ref().is_some_and(|m| m.0 == i && m.3);
                let hit = if conflict { Hit::Replace(i) } else { Hit::KeyAdd(i) };
                Painter::pill(pm, x * s, y * s, e.w * s, SET * s, 10.0 * s, if over(&hit) { lerp(ink.accent, ink.on_accent, 0.12) } else { ink.accent });
                // (what's held now, as you hold it)
                let held: Vec<String> = ["Super", "Ctrl", "Alt", "Shift"].iter().zip(st.rec_held).filter(|(_, on)| *on).map(|(n, _)| crate::i18n::tr(n).to_string()).collect();
                let t = if conflict { crate::i18n::tr("Replace").to_string() } else if held.is_empty() { crate::i18n::tr("Press the keys…").to_string() } else { format!("{} + …", held.join(" + ")) };
                let t = p.fit(&t, 12.0 * s, 5, (e.w - 16.0) * s);
                let tw = p.width_k(&t, 12.0 * s, 5) / s;
                p.text_k(pm, &t, (x + (e.w - tw) / 2.0) * s, mid * s, 12.0 * s, ink.on_accent, 5);
                hits.push((x, y, e.w, SET, hit));
            }
            Part::Add => {
                let hit = Hit::KeyAdd(i);
                let on = over(&hit);
                let word = e.w > SET;
                Painter::pill(pm, x * s, y * s, e.w * s, SET * s, 10.0 * s, if on { lerp(ink.well, ink.accent, 0.3) } else if word { ink.well } else { faint(ink.well, 0.6) });
                crate::cc::glyph_f(p, pm, "add", x + 17.0, mid, 17.0, if on { ink.text } else { ink.sub }, s, false);
                if word { p.text_k(pm, "Set keys", (x + 30.0) * s, mid * s, 11.5 * s, if on { ink.text } else { ink.sub }, 5); }
                hits.push((x, y, e.w, SET, hit));
            }
        }
    }
}

// ── adding one ──
/// one thing to pick: an app (its id), something Monolith or the desktop does (its act), a command
enum Find { App(Box<crate::launcher::Entry>), Act(String, String, &'static str, String), Run(String) }

fn found(q: &str, all: bool) -> (Vec<Find>, usize) {
    let q = q.trim().to_lowercase();
    if q.is_empty() && !all { return (Vec::new(), 0); }
    let has = |t: &str| q.split_whitespace().all(|w| t.to_lowercase().contains(w));
    // (what starts with it first, then a word that does, then the rest)
    let rank = |t: &str| { let t = t.to_lowercase(); if t.starts_with(&q) { 0 } else if t.split_whitespace().any(|w| w.starts_with(&q)) { 1 } else { 2 } };
    let mut apps: Vec<crate::launcher::Entry> = crate::pages::all_apps().into_iter().filter(|a| q.is_empty() || has(&format!("{} {} {}", a.name, a.keywords, a.id))).collect();
    if !q.is_empty() { apps.sort_by_key(|a| rank(&a.name)); }
    let r = lock(&READ);
    let mut acts: Vec<&Value> = if q.is_empty() { Vec::new() } else { r.groups.iter().filter(|g| g["raw"].as_str().is_some_and(|r| !r.is_empty()) && has(&format!("{} {}", g["title"].as_str().unwrap_or(""), crate::i18n::tr(g["title"].as_str().unwrap_or(""))))).collect() };
    acts.sort_by_key(|g| rank(g["title"].as_str().unwrap_or("")));
    let (na, nb) = if all { (usize::MAX, usize::MAX) } else { (5, 5) };
    let more = apps.len().saturating_sub(na) + acts.len().saturating_sub(nb);
    let mut out: Vec<Find> = acts.into_iter().take(nb).map(|g| {
        let sec = g["section"].as_str().unwrap_or("");
        Find::Act(g["act"].as_str().unwrap_or("").into(), g["title"].as_str().unwrap_or("").into(), SECTIONS.iter().find(|s| s.1 == sec).map_or("keyboard", |s| s.2),
            g["keys"].as_array().into_iter().flatten().filter_map(|k| k["key"].as_str()).map(said).collect::<Vec<_>>().join(",  "))
    }).collect();
    let apps = apps.into_iter().take(na).map(|a| Find::App(Box::new(a)));
    // (an app whose name starts so before the actions)
    if out.is_empty() || all { out.extend(apps); } else { let mut l: Vec<Find> = apps.collect(); l.append(&mut out); out = l; }
    (out, more)
}

/// Enter in the Add box: what's typed is one app's or one action's name, or a command
pub fn picked(typed: &str) -> &'static str {
    let t = typed.trim();
    if t.is_empty() { return ""; }
    if let Some(id) = crate::pages::bind_pick(t) { return intern(&format!("app:{id}")); }
    let r = lock(&READ);
    let same = |g: &&Value| { let n = g["title"].as_str().unwrap_or(""); n.eq_ignore_ascii_case(t) || crate::i18n::tr(n).to_lowercase() == t.to_lowercase() };
    if let Some(g) = r.groups.iter().find(same) { return intern(&format!("act:{}", g["act"].as_str().unwrap_or(""))); }
    intern(&format!("run:{t}"))
}

/// a pick from Add's list ("app:…", "act:…", "run:…"): the row whose keys to record now
pub fn pick(what: &str) -> Option<String> {
    ALL_APPS.store(false, Ordering::Relaxed);
    let mut new = lock(&NEW);
    *new = Default::default();
    // (right here, under the menus: it recorded in the action's own row, far down the list)
    if let Some(a) = what.strip_prefix("act:") {
        let title = lock(&READ).groups.iter().find(|g| g["act"].as_str() == Some(a)).and_then(|g| g["title"].as_str().map(String::from))?;
        *new = (format!("{ACT}{a}"), title);
        return Some("bind-add".into());
    }
    if let Some(id) = what.strip_prefix("app:") {
        let name = crate::pages::all_apps().into_iter().find(|a| a.id == id).map(|a| a.name)?;
        *new = (crate::pages::app_command(id)?, name);
    } else { let c = what.strip_prefix("run:")?.trim().to_string(); if c.is_empty() { return None; } *new = (c.clone(), c); }
    Some("bind-add".into())
}

/// under Add a shortcut: what matches as it's typed, each a row to pick
#[allow(clippy::too_many_arguments)]
pub fn add_list(p: &mut Painter, pm: Option<&mut tiny_skia::PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let typed = st.rows.iter().position(|r| r.key == "bind-cmd").and_then(|i| st.editing.as_ref().filter(|e| e.0 == i).map(|e| e.1.clone())).unwrap_or_default();
    let all = ALL_APPS.load(Ordering::Relaxed);
    let (mut list, more) = found(&typed, all);
    if !typed.trim().is_empty() { list.push(Find::Run(typed.trim().to_string())); }
    if list.is_empty() { return 0.0; }
    let mut pm = pm;
    let (_, high, highest, text, sub, _) = crate::pages::tones(p);
    for (k, f) in list.iter().enumerate() {
        let yy = y + k as f32 * 46.0;
        let hit = Hit::Set("bind:pick", intern(&match f { Find::App(a) => format!("app:{}", a.id), Find::Act(a, ..) => format!("act:{a}"), Find::Run(c) => format!("run:{c}") }));
        let hov = st.hover.as_ref() == Some(&hit);
        if let Some(pm) = pm.as_deref_mut() {
            crate::prefs::boxed(pm, x + 12.0, yy, w - 24.0, 42.0, 12.0, if hov { highest } else { high }, 0.0, high, s);
            let (name, icon, note) = match f {
                Find::App(a) => (a.name.clone(), None, String::new()),
                Find::Act(_, t, ic, keys) => (crate::i18n::tr(t).to_string(), Some(*ic), keys.clone()),
                Find::Run(c) => (crate::i18n::trf("Run “{}” as a command", &[c]), Some("terminal"), String::new()),
            };
            match (f, icon) {
                (_, Some(ic)) => crate::cc::glyph_f(p, pm, ic, x + 38.0, yy + 21.0, 20.0, sub, s, false),
                (Find::App(a), _) => if let Some(ic) = crate::pages::app_icon(p, &a.icon, (24.0 * s).round() as u32) { crate::draw::blit_over(pm, &ic, ((x + 26.0) * s).round() as i32, ((yy + 9.0) * s).round() as i32, None); },
                _ => {}
            }
            let nw = p.width_k(&note, 11.0 * s, 0) / s;
            let nw = nw.min(w * 0.45);
            let name = p.fit(&name, 13.0 * s, 0, (w - 24.0 - 50.0 - 28.0 - nw) * s);
            p.text_k(pm, &name, (x + 62.0) * s, (yy + 21.0) * s, 13.0 * s, text, 0);
            if !note.is_empty() { let note = p.fit(&note, 11.0 * s, 0, nw * s + 1.0); p.text_k(pm, &note, (x + w - 28.0 - nw) * s, (yy + 21.0) * s, 11.0 * s, sub, 0); }
        }
        hits.push((x + 12.0, yy, w - 24.0, 42.0, hit));
    }
    let mut h = list.len() as f32 * 46.0;
    if more > 0 {
        if let Some(pm) = pm.as_deref_mut() { p.text_k(pm, &crate::i18n::trf("{} more: type more of the name", &[&more]), (x + 18.0) * s, (y + h + 7.0) * s, 11.0 * s, sub, 0); }
        h += 20.0;
    }
    h + 4.0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn map(l: &str) -> Map {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let m = xkb::Keymap::new_from_names(&ctx, "", "", l, "", None, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
        Map::new(&m.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)).unwrap()
    }
    #[test]
    fn a_key_is_what_it_types() {
        let (us, fr, de) = (map("us"), map("fr"), map("de"));
        assert_eq!(key_in(&us, 0, 16).as_deref(), Some("Q"));
        assert_eq!(key_in(&us, 0, 2).as_deref(), Some("1"));
        assert_eq!(key_in(&us, 0, 51).as_deref(), Some("Comma"));
        // (a French A is where a US Q is; its number row types signs)
        assert_eq!(key_in(&fr, 0, 16).as_deref(), Some("A"));
        assert_eq!(key_in(&fr, 0, 2).as_deref(), Some("ampersand"));
        assert_eq!(key_in(&de, 0, 21).as_deref(), Some("Z"));
        assert_eq!(key_in(&de, 0, 26).as_deref(), Some("udiaeresis"));
        // (Greek on: the Latin language's letter; Greek alone: none, so where the key is)
        assert_eq!(key_in(&map("us,gr"), 1, 30).as_deref(), Some("A"));
        assert_eq!(key_in(&map("gr"), 0, 30), None);
        // (Enter isn't the layout's to say)
        assert_eq!(key_in(&us, 0, 28), None);
        assert_eq!(key_in(&us, 0, 79).as_deref(), Some("KP_End"));
        assert_eq!(nice("KP_End"), "Num 1");
    }
    #[test]
    fn keys_have_names() {
        for (k, n) in [("Super+Shift+B", "Super + Shift + B"), ("Super+WheelScrollDown", "Super + Scroll down"), ("XF86AudioRaiseVolume", "Volume up"), ("Super+Comma", "Super + ,"), ("Super+Left", "Super + ←"),
            ("Super+ampersand", "Super + &"), ("Super+udiaeresis", "Super + Ü"), ("Ctrl+Return", "Ctrl + Enter"), ("F5", "F5"), ("Super+KP_1", "Super + Num 1"), ("XF86LaunchMail", "Launch Mail"), ("Super+Slash", "Super + /"), ("Super+Page_Down", "Super + Page Down")] {
            assert_eq!(said(k), n, "{k}");
        }
    }
    #[test]
    fn what_was_said_names_the_keys() {
        assert_eq!(reworded("Super + WheelScrollDown is already used in \u{201c}Next workspace\u{201d}"), "Super + Scroll down is already used in \u{201c}Next workspace\u{201d}");
        assert_eq!(reworded("That isn't a key"), "That isn't a key");
    }
    #[test]
    fn found_by_words_or_whole_keys() {
        let k = |t: &str| vec![(t.to_string(), said(t))];
        assert!(fits("brow", "Web browser", "Apps", &k("Super+B")));
        assert!(fits("super b", "Web browser", "Apps", &k("Super+B")));
        assert!(fits("volume up", "Louder", "Media", &k("XF86AudioRaiseVolume")));
        // (keys written whole: only those)
        assert!(fits("Super + B", "Web browser", "Apps", &k("Super+B")));
        assert!(fits("b+super", "Web browser", "Apps", &k("Super+B")));
        assert!(!fits("Super + B", "Browser, private", "Apps", &k("Super+Shift+B")));
        assert!(fits("super + ←", "Focus left", "Windows", &k("Super+Left")));
        assert!(!fits("zzz", "Focus left", "Windows", &k("Super+Left")));
    }
    #[test]
    fn what_keys_py_is_told() {
        lock(&READ).groups = vec![
            serde_json::json!({ "act": "a", "raw": "spawn \"x\"", "props": "repeat=false", "keys": [{ "key": "Super+B" }], "off": [], "added": false }),
            serde_json::json!({ "act": "b", "raw": "spawn \"y\"", "props": "", "keys": [], "off": ["off:0:Super+Y"], "added": false }),
            serde_json::json!({ "act": "c", "raw": "spawn \"z\"", "props": "", "keys": [{ "key": "F9" }], "off": [], "added": true }),
            serde_json::json!({ "act": "d", "raw": "center-column", "props": "", "keys": [], "off": [], "added": false })];
        let j = |t: &str| serde_json::from_str::<Value>(t).unwrap();
        assert_eq!(args("bind@a", &j(r#"{"keys":"Super+N","from":"Super+B","replace":true}"#)), ["change", "Super+B", "Super+N", "--replace"]);
        let a = args("bind@a", &j(r#"{"keys":"Super+N","from":null}"#));
        assert_eq!((a[0].as_str(), a[1].as_str(), j(&a[2])["props"].as_str()), ("add", "Super+N", Some("repeat=false")));
        assert_eq!(args("bind@a", &j(r#"{"drop":"Super+B"}"#)), ["clear", "Super+B"]);
        assert_eq!(args("bind@c", &j(r#"{"drop":"F9"}"#)), ["remove", "F9"]);
        assert_eq!(args("bind@b", &j(r#"{"keys":"Super+N"}"#)), ["change", "off:0:Super+Y", "Super+N"]);
        assert_eq!(args("bind@d", &j(r#"{"keys":"Super+N"}"#))[0], "add");
        assert_eq!(args("bind@a", &j(r#"{"restore":true}"#)), ["restore", "a"]);
        lock(&READ).groups.clear();
    }

    /// the two menus have everything a key can be given to between them, nothing twice, the common
    /// ones first; a pick is added as another set of its own row's keys
    #[test]
    fn the_menus_have_every_action() {
        let g = |act: &str, title: &str, sec: &str, raw: &str, keys: &[&str]| serde_json::json!({ "act": act, "title": title, "section": sec, "raw": raw, "props": "", "off": [], "keys": keys.iter().map(|k| serde_json::json!({ "key": k })).collect::<Vec<_>>() });
        let l = vec![g("m1", "Wallpapers", "Monolith", "spawn w", &["Super+W"]), g("s1", "Lock the screen", "Session", "spawn l", &[]), g("w1", "Focus left", "Windows", "focus-left", &["Super+Left"]),
            g("w2", "Fullscreen", "Windows", "fs", &["Super+F", "F11"]), g("w3", "Close the window", "Windows", "close-window", &["Super+Q"]), g("w4", "Minimise the window", "Windows", "min", &[]),
            g("o1", "Mine", "Your config", "", &["F9"]), g("k1", "Next workspace", "Workspaces", "ws", &[])];
        let (own, win) = (menu(&l, false), menu(&l, true));
        let ids = |v: &[(String, String)]| v.iter().map(|o| o.0.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&own), ["m1", "s1"]);
        // (one set in your own config has nothing to give keys to)
        assert_eq!(ids(&win), ["w3", "w4", "w2", "w1", "k1"]);
        assert!(win[2].1.ends_with("Super + F,  F11") && !win[1].1.contains('·'));
    }
}
