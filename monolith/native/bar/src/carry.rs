//! Your desktop settings carried to another desktop (`monolith new wm`): read here, on the desktop
//! you're on, as Settings reads them (the same rows on every desktop: prefs::niri_read), kept in
//! ~/.local/state/monolith/carry.json, and written on the desktops picked the first time Monolith
//! runs there, each through its own writer (prefs::niri_write), only what that desktop takes:
//! gaps, rounding, borders, the keyboard (layouts, options, repeat, Num Lock), the mouse and
//! touchpad, the cursor, animations, and each screen's resolution, rate, scale, turn and place.
//! (The shell's own settings and theme are one file for every desktop already. Your own shortcuts
//! follow you by themselves: keys_along.)
use serde_json::{json, Map, Value};

/// the desktop Monolith runs on, by the name `monolith new wm` uses
pub fn desktop() -> &'static str {
    if crate::umbriel::bedrock() { "bedrock" }
    else if crate::hypr::here() { "hyprland" }
    else if crate::mango::here() { "mango" }
    else if crate::drift::here() { "driftwm" }
    else if crate::umbriel::here() { "umbriel" }
    else if crate::sway::here() { "sway" }
    else { "niri" }
}

fn file() -> std::path::PathBuf {
    let base = std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty())
        .unwrap_or_else(|| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()));
    std::path::PathBuf::from(base).join("monolith/carry.json")
}

// (niri's spellings of the settings: a value, a word list, a flag that's there or not)
const VALUES: &[&str] = &[
    "layout|gaps", "window-rule|geometry-corner-radius", "layout/border|width", "cursor|xcursor-size",
    "input/keyboard|repeat-delay", "input/keyboard|repeat-rate", "input/mouse|accel-speed", "input/touchpad|accel-speed",
];
const FLAGS: &[&str] = &[
    "input/keyboard|numlock", "input/mouse|natural-scroll", "input/touchpad|tap", "input/touchpad|natural-scroll", "input/touchpad|dwt",
];
const READ_TOO: &[&str] = &[
    "input/keyboard/xkb|layout", "input/keyboard/xkb|options", "input/mouse|accel-profile",
    "layout/border|on", "layout/border|off", "animations|off", "cursor|xcursor-theme",
];

/// a value as niri's config has it ("4", "\"us,gr\"") as Settings writes it (4, "us,gr")
fn plain(v: &Value) -> Option<Value> {
    match v {
        Value::Null => None,
        Value::String(t) => {
            let t = t.trim().trim_matches('"').trim();
            if t.is_empty() { return None; }
            Some(t.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or_else(|| Value::String(t.to_string())))
        }
        x => Some(x.clone()),
    }
}

/// what's set here, as the rows Settings writes: [(row key, value)]. None when the desktop's
/// settings couldn't be read at all: read as nothing, every switch went across as off (#664)
fn rows_here() -> Option<Vec<(String, Value)>> {
    let specs: Vec<String> = VALUES.iter().chain(FLAGS).chain(READ_TOO).map(|s| s.to_string()).collect();
    let m = crate::prefs::niri_read(&specs);
    if m.is_empty() { return None; }
    let has = |k: &str| m.get(k).is_some_and(|x| !x.is_null());
    // (a switch goes across only when its setting was read: one the reader didn't say isn't "off")
    let read = |k: &str| m.contains_key(k);
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut put = |key: String, v: Value| { if crate::prefs::backend_has(&key) { out.push((key, v)); } };
    for s in VALUES { if let Some(v) = m.get(*s).and_then(plain) { put(format!("niri:{s}"), v); } }
    for s in FLAGS { if read(s) { put(format!("niri-flag:{s}"), Value::Bool(has(s))); } }
    if let Some(Value::String(l)) = m.get("input/keyboard/xkb|layout").and_then(plain) { put("niri-str:input/keyboard/xkb|layout".into(), Value::String(l)); }
    // (options cleared ("") go across cleared: dropped as nothing, the other desktop kept its own
    // switch keys (#665))
    match m.get("input/keyboard/xkb|options") {
        Some(Value::String(t)) if t.trim().trim_matches('"').trim().is_empty() => put("niri-opts:input/keyboard/xkb|options".into(), Value::String(String::new())),
        Some(v) => if let Some(Value::String(o)) = plain(v) { put("niri-opts:input/keyboard/xkb|options".into(), Value::String(o)); },
        None => {}
    }
    if read("input/mouse|accel-profile") {
        let flat = m.get("input/mouse|accel-profile").and_then(plain).and_then(|v| v.as_str().map(str::to_string)).as_deref() == Some("flat");
        put("niri-flat:input/mouse".into(), Value::Bool(flat));
    }
    if read("layout/border|on") || read("layout/border|off") || read("layout/border|width") {
        put("niri-onoff:layout/border".into(), Value::Bool(has("layout/border|on") || (!has("layout/border|off") && has("layout/border|width"))));
    }
    if read("animations|off") { put("niri-off:animations".into(), Value::Bool(!has("animations|off"))); }
    // (the cursor's look: niri's or Hyprland's setting, else GTK's, which the others follow)
    let cursor = m.get("cursor|xcursor-theme").and_then(plain).and_then(|v| v.as_str().map(str::to_string)).or_else(|| {
        std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "cursor-theme"]).output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string()).filter(|t| !t.is_empty())
    });
    if let Some(c) = cursor { out.push(("cursor".into(), Value::String(c))); }
    Some(out)
}

/// each screen as it runs now: {name: {on, mode "WxH@Hz", scale, transform, x, y}}
fn screens_here() -> Map<String, Value> {
    let mut out = Map::new();
    let outs = crate::prefs::outputs();
    for (name, o) in outs.as_object().into_iter().flatten() {
        let cur = o["current_mode"].as_u64().and_then(|i| o["modes"].get(i as usize));
        let on = cur.is_some() && !o["logical"].is_null();
        let mut e = Map::new();
        e.insert("on".into(), Value::Bool(on));
        if let Some(m) = cur {
            if let (Some(w), Some(h), Some(r)) = (m["width"].as_u64(), m["height"].as_u64(), m["refresh_rate"].as_u64()) {
                e.insert("mode".into(), json!({"w": w, "h": h, "mhz": r}));
            }
        }
        let l = &o["logical"];
        if let Some(s) = l["scale"].as_f64() { e.insert("scale".into(), json!(s)); }
        if let (Some(x), Some(y)) = (l["x"].as_i64(), l["y"].as_i64()) { e.insert("x".into(), json!(x)); e.insert("y".into(), json!(y)); }
        // (each desktop names the turns its own way ("Flipped90", "_90", 5): Settings' names for them)
        let turn = match &l["transform"] {
            Value::Number(n) => (n.as_u64().unwrap_or(0) as usize).min(7),
            Value::String(t) => { let t: String = t.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect(); ["normal", "90", "180", "270", "flipped", "flipped90", "flipped180", "flipped270"].iter().position(|x| *x == t).unwrap_or(0) }
            _ => 0,
        };
        e.insert("transform".into(), Value::String(crate::prefs::TURNS[turn].0.to_string()));
        out.insert(name.clone(), Value::Object(e));
    }
    out
}

/// one save or apply at a time: two at once wrote through the same temporary file, and the
/// slower one's older settings could end up kept (#663)
static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// what's waiting: {desktop: {from, made, rows, screens}}, a snapshot of its own for each. The
/// file was one snapshot for a list of desktops, and a save for another desktop took the earlier
/// one's place for all of them (#662). (One of that older shape is read as such)
fn pending() -> Map<String, Value> {
    let Ok(v) = std::fs::read_to_string(file()).map_err(|_| ()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|_| ())) else { return Map::new() };
    if let Some(p) = v["pending"].as_object() { return p.clone(); }
    let snap = json!({"from": v["from"], "made": v["made"], "rows": v["rows"], "screens": v["screens"]});
    v["to"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).map(|d| (d.to_string(), snap.clone())).collect()
}

/// the list written (beside it, then put in its place); false when it couldn't be
fn write_pending(p: &Map<String, Value>) -> bool {
    let path = file();
    if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = path.with_extension(format!("json.{}.new", std::process::id()));
    let ok = std::fs::write(&tmp, serde_json::to_vec_pretty(&json!({"pending": p})).unwrap_or_default()).is_ok() && std::fs::rename(&tmp, &path).is_ok();
    if !ok { let _ = std::fs::remove_file(&tmp); }
    ok
}

/// the settings here saved for these desktops (Monolith's names: niri, hyprland, sway, …). A
/// desktop already waiting for an earlier save gets this one instead; the others keep theirs
pub fn save(to: &[String]) -> bool { save_with(to, true) }
/// the same, with or without the screens (a desktop you've used already has yours as you want
/// them there: one screen's turn or place can differ on purpose)
fn save_with(to: &[String], screens: bool) -> bool {
    let to: Vec<String> = to.iter().filter(|d| matches!(d.as_str(), "niri" | "hyprland" | "sway" | "mango" | "driftwm" | "umbriel" | "bedrock") && d.as_str() != desktop()).cloned().collect();
    if to.is_empty() { return false; }
    let _one = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(rows) = rows_here() else { return false };
    let rows: Map<String, Value> = rows.into_iter().collect();
    let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let snap = json!({"from": desktop(), "made": made, "rows": rows, "screens": if screens { json!(screens_here()) } else { json!({}) }});
    let mut p = pending();
    // (one waiting for its first login keeps its screens)
    for d in &to { if screens || !p.contains_key(d) { p.insert(d.clone(), snap.clone()); } }
    write_pending(&p)
}

/// the settings waiting for these desktops forgotten: setting Monolith up there failed, or you said
/// No to bringing them (they were applied at a later login all the same)
fn drop_for(from: &[String]) -> bool {
    let _one = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pending();
    !take_out(&mut p, from) || write_pending(&p)
}
/// true when one of them was in there
fn take_out(p: &mut Map<String, Value>, from: &[String]) -> bool {
    let had = p.len();
    p.retain(|d, _| !from.contains(d));
    p.len() != had
}

enum Ask { Save(Vec<String>), Along(Vec<String>), Forget(Vec<String>) }

/// a save asked for (`monolith new wm`): done on a thread of its own, one after another in the
/// order asked, and said when it didn't work. Each on a thread of its own, a slower first one
/// could finish last, and a failure went unsaid (#663)
pub fn request(to: Vec<String>) { queue(Ask::Save(to)); }
/// settings are kept for that desktop's first login already
pub fn waiting(to: &str) -> bool { pending().contains_key(to) }
/// going there now: your keyboard, mouse, cursor and look along, not the screens
pub fn along(to: &str) { queue(Ask::Along(vec![to.to_string()])); }

/// what's waiting for these desktops, forgotten (after any save asked for before it)
pub fn forget(to: Vec<String>) { queue(Ask::Forget(to)); }

fn queue(ask: Ask) {
    static QUEUE: std::sync::Mutex<Option<std::sync::mpsc::Sender<Ask>>> = std::sync::Mutex::new(None);
    let Ok(mut q) = QUEUE.lock() else { return };
    let tx = q.get_or_insert_with(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Ask>();
        std::thread::spawn(move || for ask in rx {
            let (to, screens) = match ask {
                Ask::Save(to) => (to, true),
                Ask::Along(to) => (to, false),
                Ask::Forget(from) => {
                    if !drop_for(&from) { eprintln!("carry: {} can't be written: the settings for {} still wait there", file().display(), from.join(", ")); }
                    continue;
                }
            };
            if !save_with(&to, screens) {
                eprintln!("carry: the settings for {} couldn't be saved", to.join(", "));
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Your desktop settings weren't saved",
                    &crate::i18n::trf("They couldn't be read or written for {}. Try again from monolith new wm.", &[&to.join(", ")])]).spawn());
            }
        });
        tx
    });
    let _ = tx.send(ask);
}

/// a screen's mode as this desktop lists it, the same size at the nearest rate (within 1 Hz)
fn mode_here(o: &Value, w: u64, h: u64, mhz: u64) -> Option<String> {
    o["modes"].as_array()?.iter()
        .filter(|m| m["width"].as_u64() == Some(w) && m["height"].as_u64() == Some(h))
        .filter_map(|m| m["refresh_rate"].as_u64())
        .min_by_key(|r| r.abs_diff(mhz))
        .filter(|r| r.abs_diff(mhz) <= 1000)
        .map(|r| format!("{w}x{h}@{:.3}", r as f64 / 1000.0))
}

/// the saved settings written here, when this desktop is one they were saved for (once: it's
/// crossed off the list). Called a few seconds after the shell starts, on a thread, and again when
/// a screen is plugged in (`screens_added`)
pub fn apply_pending() {
    let _one = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pending();
    let me = desktop();
    let Some(v) = p.remove(me) else { return };
    // (crossed off first: a setting that makes the desktop stumble isn't tried again at every
    // start. Not crossed off (the file can't be written): nothing done, or every start wrote them
    // again over what was changed since (#666))
    if !write_pending(&p) {
        eprintln!("carry: {} can't be written: the settings saved for {me} weren't applied", file().display());
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Your desktop settings didn't come along",
            &crate::i18n::trf("{} couldn't be changed, so they weren't set up here.", &[&file().display()])]).spawn());
        return;
    }
    // (what was set and what wasn't, by kind: one setting that took said every kind came along (#667))
    let mut ok: Vec<&str> = Vec::new();
    let mut bad: Vec<&str> = Vec::new();
    let mut tally = |kind: &'static str, done: bool| { let l = if done { &mut ok } else { &mut bad }; if !l.contains(&kind) { l.push(kind); } };
    let kind_of = |key: &str| if key.contains("keyboard") { "keyboard" } else if key.contains("mouse") || key.contains("touchpad") { "mouse and touchpad" } else { "look" };
    for (key, val) in v["rows"].as_object().into_iter().flatten() {
        if key == "cursor" {
            // (Bedrock says no cursor size: its look alone, GTK's size left as it is. The size it
            // didn't say was taken as 24 and written to GTK (#671))
            if let Some(c) = val.as_str() {
                let fine = crate::prefs::cursor_name_ok(c);
                if fine { cursor_theme_here(c); }
                tally("cursor", fine);
            }
            continue;
        }
        if crate::prefs::backend_has(key) { tally(kind_of(key), crate::prefs::niri_write(key, val)); }
    }
    // (the screens: those this desktop has by the same name; a mode only where it has the same one)
    let live = crate::prefs::outputs();
    // (Bedrock and Umbriel: every screen's changes in one request, each screen said on or off in it.
    // One request a field left half a layout when a later one was refused, and a screen that was
    // off kept off, its mode and place dropped (#668, #670))
    let together = crate::umbriel::bedrock() || crate::umbriel::here();
    let mut batch: Vec<(String, String, Value)> = Vec::new();
    let mut later = Map::new();
    for (name, s) in v["screens"].as_object().into_iter().flatten() {
        // (a screen not here now (a dock still waking up): kept for when it's plugged in (#669))
        let Some(o) = live.get(name.as_str()) else { later.insert(name.clone(), s.clone()); continue };
        let block = format!("output \"{name}\"");
        let mut ch: Vec<(&str, Value)> = Vec::new();
        if s["on"] == false { ch.push(("off", Value::Bool(false))); } else {
            ch.push(("on", Value::Bool(true)));
            if let (Some(mw), Some(mh), Some(r)) = (s["mode"]["w"].as_u64(), s["mode"]["h"].as_u64(), s["mode"]["mhz"].as_u64()) {
                if let Some(m) = mode_here(o, mw, mh, r) { ch.push(("mode", Value::String(m))); }
            }
            if let Some(sc) = s["scale"].as_f64() { ch.push(("scale", json!(sc))); }
            if let Some(t) = s["transform"].as_str() { ch.push(("transform", Value::String(t.to_string()))); }
            if let (Some(x), Some(y)) = (s["x"].as_i64(), s["y"].as_i64()) { ch.push(("position", Value::String(format!("x={x} y={y}")))); }
        }
        for (what, val) in ch {
            if together { batch.push((name.clone(), if what == "on" { "off".into() } else { what.into() }, val)); continue; }
            if what == "on" { continue; }
            let key = if what == "off" { format!("niri-off:{block}") } else { format!("niri:{block}|{what}") };
            if crate::prefs::backend_has(&key) { tally("screens", crate::prefs::niri_write(&key, &val)); }
        }
    }
    if !batch.is_empty() {
        let done = crate::prefs::umbriel_screens(&batch);
        if !done { eprintln!("carry: the screens' layout was refused here: {batch:?}"); }
        tally("screens", done);
    }
    // (a kind with one setting that took and one that didn't: said as not all set)
    ok.retain(|k| !bad.contains(k));
    // (kept two weeks at most)
    let made = v["made"].as_u64().unwrap_or(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if !later.is_empty() && now.saturating_sub(made) < 14 * 86400 {
        p.insert(me.to_string(), json!({"from": v["from"], "made": made, "rows": {}, "screens": later}));
        let _ = write_pending(&p);
    }
    let from = match v["from"].as_str().unwrap_or("") { "hyprland" => "Hyprland", "driftwm" => "DriftWM", "umbriel" => "Umbriel", "bedrock" => "Bedrock", x => x }.to_string();
    let words = |l: &[&str]| l.iter().map(|k| crate::i18n::tr(k).to_string()).collect::<Vec<_>>().join(", ");
    if !ok.is_empty() || !bad.is_empty() {
        let mut body = if ok.is_empty() { String::new() } else { crate::i18n::trf("Set up here from {}: {}.", &[&from, &words(&ok)]) };
        if !bad.is_empty() { if !body.is_empty() { body.push(' '); } body.push_str(&crate::i18n::trf("Not set up: {}.", &[&words(&bad)])); }
        let title = if bad.is_empty() { "Your desktop settings came along" } else if ok.is_empty() { "Your desktop settings didn't come along" } else { "Some of your desktop settings came along" };
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", title, &body]).spawn());
    }
}

/// your own shortcuts from the desktop you were on last, put on this one too (scripts/keys_travel.py;
/// nothing when it's the same desktop as last time). `new_here`: Monolith's first start
pub fn keys_along(new_here: bool) {
    let Some(d) = crate::makepal::shell_dir() else { return };
    let mut c = std::process::Command::new("python3");
    c.arg(d.join("scripts/keys_travel.py")).arg(desktop());
    if new_here { c.arg("--new"); }
    let Ok(out) = c.output() else { return };
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if let Some(e) = v["error"].as_str() { eprintln!("your shortcuts didn't all come along: {e}"); }
    if v.is_null() { eprintln!("keys_travel.py: {}", String::from_utf8_lossy(&out.stderr).trim()); }
    let n = v["n"].as_u64().unwrap_or(0);
    if n == 0 { return; }
    if crate::umbriel::bedrock() { crate::profiles::bedrock_rekey(); }
    let body = crate::i18n::trf("{} from {}. They're in Settings → Keyboard shortcuts.", &[&n, &v["from"].as_str().unwrap_or("")]);
    crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", &crate::i18n::tr("Your shortcuts came along"), &body]).spawn());
}

/// a screen plugged in: the layout saved for it, if one's still waiting (#669)
pub fn screens_added() {
    let waiting = { let _one = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner()); pending().contains_key(desktop()) };
    if waiting { apply_pending(); }
}

/// the pointer's look, as this desktop takes it
pub fn cursor_theme_here(c: &str) { if crate::umbriel::bedrock() { cursor_theme(c) } else { crate::prefs::cursor_set(c) } }

/// the cursor's look alone (niri's setting and GTK's), its size left as it is
fn cursor_theme(name: &str) {
    if !crate::prefs::cursor_name_ok(name) { return; }
    crate::prefs::niri_write("niri:cursor|xcursor-theme", &Value::String(format!("\"{name}\"")));
    crate::reap::bg(std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-theme", name]).spawn());
}

#[cfg(test)]
mod carry_test {
    use serde_json::{json, Value};
    #[test]
    fn niri_values_become_settings_values() {
        assert_eq!(super::plain(&json!("4")), Some(json!(4.0)));
        assert_eq!(super::plain(&json!("\"us,gr\"")), Some(Value::String("us,gr".into())));
        assert_eq!(super::plain(&json!("\"\"")), None);
        assert_eq!(super::plain(&Value::Null), None);
    }
    #[test]
    fn settings_waiting_for_a_desktop_can_be_forgotten() {
        let mut p = json!({"sway": {"from": "niri", "made": 5}, "mango": {"from": "niri", "made": 7}}).as_object().unwrap().clone();
        assert!(super::take_out(&mut p, &["sway".to_string(), "niri".to_string()]));
        assert_eq!(p.keys().collect::<Vec<_>>(), ["mango"]);
        assert!(!super::take_out(&mut p, &["sway".to_string()]));
    }
    #[test]
    fn a_mode_is_matched_to_the_nearest_rate_at_the_same_size() {
        let o = json!({"modes": [{"width": 2560, "height": 1440, "refresh_rate": 59951}, {"width": 2560, "height": 1440, "refresh_rate": 164956}, {"width": 1920, "height": 1080, "refresh_rate": 60000}]});
        assert_eq!(super::mode_here(&o, 2560, 1440, 165000).as_deref(), Some("2560x1440@164.956"));
        assert_eq!(super::mode_here(&o, 1920, 1080, 144000), None);
        assert_eq!(super::mode_here(&o, 3840, 2160, 60000), None);
    }
}
