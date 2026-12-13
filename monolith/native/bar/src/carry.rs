//! Your desktop settings carried to another desktop (`monolith new wm`): read here, on the desktop
//! you're on, as Settings reads them (the same rows on every desktop: prefs::niri_read), kept in
//! ~/.local/state/monolith/carry.json, and written on the desktops picked the first time Monolith
//! runs there, each through its own writer (prefs::niri_write), only what that desktop takes:
//! gaps, rounding, borders, the keyboard (layouts, options, repeat, Num Lock), the mouse and
//! touchpad, the cursor, animations, and each screen's resolution, rate, scale, turn and place.
//! (The shell's own settings, theme and keys are one file for every desktop already.)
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

/// what's set here, as the rows Settings writes: [(row key, value)]
fn rows_here() -> Vec<(String, Value)> {
    let specs: Vec<String> = VALUES.iter().chain(FLAGS).chain(READ_TOO).map(|s| s.to_string()).collect();
    let m = crate::prefs::niri_read(&specs);
    let has = |k: &str| m.get(k).is_some_and(|x| !x.is_null());
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut put = |key: String, v: Value| { if crate::prefs::backend_has(&key) { out.push((key, v)); } };
    for s in VALUES { if let Some(v) = m.get(*s).and_then(plain) { put(format!("niri:{s}"), v); } }
    for s in FLAGS { put(format!("niri-flag:{s}"), Value::Bool(has(s))); }
    if let Some(Value::String(l)) = m.get("input/keyboard/xkb|layout").and_then(plain) { put("niri-str:input/keyboard/xkb|layout".into(), Value::String(l)); }
    if let Some(Value::String(o)) = m.get("input/keyboard/xkb|options").and_then(plain) { put("niri-opts:input/keyboard/xkb|options".into(), Value::String(o)); }
    let flat = m.get("input/mouse|accel-profile").and_then(plain).and_then(|v| v.as_str().map(str::to_string)).as_deref() == Some("flat");
    put("niri-flat:input/mouse".into(), Value::Bool(flat));
    put("niri-onoff:layout/border".into(), Value::Bool(has("layout/border|on") || (!has("layout/border|off") && has("layout/border|width"))));
    put("niri-off:animations".into(), Value::Bool(!has("animations|off")));
    // (the cursor's look: niri's or Hyprland's setting, else GTK's, which the others follow)
    let cursor = m.get("cursor|xcursor-theme").and_then(plain).and_then(|v| v.as_str().map(str::to_string)).or_else(|| {
        std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "cursor-theme"]).output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string()).filter(|t| !t.is_empty())
    });
    if let Some(c) = cursor { out.push(("cursor".into(), Value::String(c))); }
    out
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

/// the settings here saved for these desktops (Monolith's names: niri, hyprland, sway, …). A
/// desktop already waiting for an earlier save gets this one instead
pub fn save(to: &[String]) -> bool {
    let to: Vec<String> = to.iter().filter(|d| matches!(d.as_str(), "niri" | "hyprland" | "sway" | "mango" | "driftwm" | "umbriel" | "bedrock") && d.as_str() != desktop()).cloned().collect();
    if to.is_empty() { return false; }
    let rows: Map<String, Value> = rows_here().into_iter().collect();
    let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let v = json!({"from": desktop(), "to": to, "made": made, "rows": rows, "screens": screens_here()});
    let path = file();
    if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&v).unwrap_or_default()).is_ok() && std::fs::rename(&tmp, &path).is_ok()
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
/// crossed off the list). Called once, a few seconds after the shell starts, on a thread
pub fn apply_pending() {
    let path = file();
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let Ok(mut v) = serde_json::from_str::<Value>(&text) else { return };
    let me = desktop();
    if !v["to"].as_array().is_some_and(|a| a.iter().any(|d| d.as_str() == Some(me))) { return; }
    // (crossed off first: a setting that makes the desktop stumble isn't tried again at every start)
    if let Some(a) = v["to"].as_array_mut() { a.retain(|d| d.as_str() != Some(me)); }
    let _ = std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap_or_default());
    let mut n = 0usize;
    for (key, val) in v["rows"].as_object().into_iter().flatten() {
        if key == "cursor" {
            if let Some(c) = val.as_str() { crate::prefs::cursor_set(c); n += 1; }
            continue;
        }
        if crate::prefs::backend_has(key) && crate::prefs::niri_write(key, val) { n += 1; }
    }
    // (the screens: those this desktop has by the same name; a mode only where it has the same one)
    let live = crate::prefs::outputs();
    for (name, s) in v["screens"].as_object().into_iter().flatten() {
        let Some(o) = live.get(name.as_str()) else { continue };
        let block = format!("output \"{name}\"");
        let w = |k: &str, val: Value| { let key = format!("niri:{block}|{k}"); crate::prefs::backend_has(&key) && crate::prefs::niri_write(&key, &val) };
        if s["on"] == false {
            let key = format!("niri-off:{block}");
            if crate::prefs::backend_has(&key) && crate::prefs::niri_write(&key, &Value::Bool(false)) { n += 1; }
            continue;
        }
        if let (Some(mw), Some(mh), Some(r)) = (s["mode"]["w"].as_u64(), s["mode"]["h"].as_u64(), s["mode"]["mhz"].as_u64()) {
            if let Some(m) = mode_here(o, mw, mh, r) { if w("mode", Value::String(m)) { n += 1; } }
        }
        if let Some(sc) = s["scale"].as_f64() { if w("scale", json!(sc)) { n += 1; } }
        if let Some(t) = s["transform"].as_str() { if w("transform", Value::String(t.to_string())) { n += 1; } }
        if let (Some(x), Some(y)) = (s["x"].as_i64(), s["y"].as_i64()) { if w("position", Value::String(format!("x={x} y={y}"))) { n += 1; } }
    }
    let from = match v["from"].as_str().unwrap_or("") { "hyprland" => "Hyprland", "driftwm" => "DriftWM", "umbriel" => "Umbriel", "bedrock" => "Bedrock", x => x }.to_string();
    if n > 0 {
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "Your desktop settings came along",
            &crate::i18n::trf("Your screens, keyboard, mouse and look from {} are set up here too.", &[&from])]).spawn());
    }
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
    fn a_mode_is_matched_to_the_nearest_rate_at_the_same_size() {
        let o = json!({"modes": [{"width": 2560, "height": 1440, "refresh_rate": 59951}, {"width": 2560, "height": 1440, "refresh_rate": 164956}, {"width": 1920, "height": 1080, "refresh_rate": 60000}]});
        assert_eq!(super::mode_here(&o, 2560, 1440, 165000).as_deref(), Some("2560x1440@164.956"));
        assert_eq!(super::mode_here(&o, 1920, 1080, 144000), None);
        assert_eq!(super::mode_here(&o, 3840, 2160, 60000), None);
    }
}
