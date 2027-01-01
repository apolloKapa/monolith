//! The windows' look, which the window manager draws and not the shell: gaps, borders and their
//! colours, corners, the focus ring, the pointer, its animations. Read as Settings reads it (the
//! same rows on every desktop: prefs::value, prefs::niri_write), under names of their own ("look.gaps"),
//! so a theme made on one window manager goes on any other. What this one has no word for is left
//! out and said (`cant`). Bedrock's part of it is here whole: look.toml beside its config.toml.
use serde_json::{json, Map, Value};

/// Settings' row, the name it travels under, what it's called when it can't be done here
const ROWS: &[(&str, &str, &str)] = &[
    ("niri:layout|gaps", "look.gaps", "gaps"), ("niri-onoff:layout/border", "look.border", "borders"), ("niri:layout/border|width", "look.borderWidth", "borders"),
    ("niri:window-rule|geometry-corner-radius", "look.corners", "rounded windows"), ("niri-on:layout/focus-ring", "look.focusRing", "the focus ring"),
    ("niri:cursor|xcursor-size", "look.cursorSize", "the pointer's size"),
    ("niri-off:animations", "look.animations", "window animations"), ("niri-speed:animations", "look.animSpeed", "the animations' speed"), ("anim:preset", "look.animSet", "the set of window animations"),
];

/// a window manager Monolith can ask is running
/// (never the window manager of whoever runs the tests)
fn here() -> bool { !cfg!(test) && (!crate::niri_here() || std::env::var_os("NIRI_SOCKET").is_some()) }
fn row(key: &str) -> Option<&'static crate::prefs::Row> { crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM).find(|r| r.key == key) }
/// two colours in a border, one fading into the other
fn fades() -> bool { crate::hypr::here() || crate::niri_here() }

/// how windows look now (nothing when there's no window manager to ask)
pub fn read(v: &Value) -> Value {
    let mut out = Map::new();
    if !here() { return Value::Object(out); }
    let rows: Vec<&crate::prefs::Row> = ROWS.iter().filter(|r| crate::prefs::backend_has(r.0)).filter_map(|r| row(r.0)).collect();
    let mut specs = crate::prefs::niri_specs(&rows);
    for s in ["active", "inactive"] { for w in ["color", "gradient"] { specs.push(format!("layout/border|{s}-{w}")); } }
    specs.push("cursor|xcursor-theme".into());
    if crate::niri_here() { specs.push("layout/focus-ring|off".into()); }
    let m = crate::prefs::niri_read(&specs);
    if m.is_empty() { return Value::Object(out); }
    for (key, name, _) in ROWS {
        let Some(r) = rows.iter().find(|r| r.key == *key) else { continue };
        let x = crate::prefs::value(v, &m, r);
        // (a size that was never set: this window manager's own, which isn't part of the look)
        if x.is_null() || x == "" || (*name == "look.cursorSize" && m.get("cursor|xcursor-size").is_none_or(Value::is_null)) { continue; }
        out.insert(name.to_string(), x);
    }
    for s in ["active", "inactive"] {
        if m.get(&format!("layout/border|{s}-color")).is_none_or(Value::is_null) && m.get(&format!("layout/border|{s}-gradient")).is_none_or(Value::is_null) { continue; }
        let (a, b, angle) = crate::prefs::border_side(&m, s);
        out.insert(format!("look.{s}"), json!({ "a": a, "b": b, "angle": angle }));
    }
    if crate::hypr::here() {
        // (borders nobody set in Settings: Hyprland's own words for them, or going back to this look
        // would leave the other one's colours on)
        let opt = |k: &str| crate::hypr::ask(&format!("j/getoption general:{k}")).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
        for (s, k) in [("look.active", "col.active_border"), ("look.inactive", "col.inactive_border")] {
            if out.contains_key(s) { continue; }
            let o = opt(k);
            if let Some(b) = o["gradient"].as_str().or(o["custom"].as_str()).and_then(hypr_side) { out.insert(s.into(), b); }
        }
        if let Some(w) = opt("border_size")["int"].as_i64() { out.insert("look.border".into(), (w > 0).into()); if w > 0 { out.insert("look.borderWidth".into(), w.into()); } }
    }
    // (niri draws its ring until it's told not to: a config with no word about it has one)
    if crate::niri_here() { out.insert("look.focusRing".into(), m.get("layout/focus-ring|off").is_none_or(Value::is_null).into()); }
    if let Some((i, o)) = two_gaps() { out.insert("look.gaps".into(), json!(i)); out.insert("look.gapsOuter".into(), json!(o)); }
    if crate::umbriel::bedrock() {
        let b = bedrock();
        out.insert("look.gapsOuter".into(), b["gap_out"].clone());
        if !b["corner_radius"].is_number() { out.insert("look.corners".into(), "theme".into()); }
    }
    let gs = |k: &str| std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", k]).stderr(std::process::Stdio::null()).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string()).filter(|t| !t.is_empty());
    let cursor = m.get("cursor|xcursor-theme").and_then(|x| x.as_str()).map(|t| t.trim().trim_matches('"').to_string()).filter(|t| !t.is_empty()).or_else(|| gs("cursor-theme"));
    if let Some(c) = cursor { out.insert("look.cursor".into(), c.into()); }
    let i = crate::icons::current();
    if i != "hicolor" { out.insert("look.icons".into(), i.into()); }
    Value::Object(out)
}

/// a border as Hyprland tells it, "ffffffff 0deg" or "ff33ccff ff00ff99 45deg" (see-through first)
fn hypr_side(t: &str) -> Option<Value> {
    let (mut cols, mut angle) = (Vec::new(), 0.0);
    for w in t.split_whitespace() {
        if let Some(a) = w.strip_suffix("deg") { angle = a.parse().unwrap_or(0.0); }
        else if w.len() <= 8 { let n = u32::from_str_radix(w, 16).ok()?; cols.push(if n >> 24 == 255 { format!("#{:06x}", n & 0xffffff) } else { format!("#{:06x}{:02x}", n & 0xffffff, n >> 24) }); }
    }
    let a = cols.first()?.clone();
    Some(json!({ "a": a, "b": if cols.len() > 1 { cols[cols.len() - 1].clone() } else { String::new() }, "angle": angle }))
}

/// a gap between windows and another round the screen's edge, where there are two (Bedrock's: its own file)
fn two() -> bool { crate::hypr::here() || crate::mango::here() || crate::drift::here() }
fn two_gaps() -> Option<(i64, i64)> {
    if !two() { return None; }
    let (script, i, o) = if crate::hypr::here() { ("hypr_input.py", "general:gaps_in", "general:gaps_out") } else if crate::mango::here() { ("mango_conf.py", "gap_inner_horizontal", "gap_outer_horizontal") } else { ("drift_conf.py", "snap.gap", "snap.outer_gap") };
    let c: Value = serde_json::from_str(&crate::prefs::hypr_script(script, &["read"])?).ok()?;
    let n = |k: &str| c[k].as_f64().or_else(|| c[k].as_str().and_then(|t| t.split_whitespace().next()).and_then(|t| t.parse().ok())).map(|x| x.round() as i64);
    // (Hyprland's is each window's half of it)
    Some((n(i)? * if crate::hypr::here() { 2 } else { 1 }, n(o)?))
}
fn set_two_gaps(i: i64, o: i64) {
    let t = |n: i64| n.clamp(0, 200).to_string();
    if crate::hypr::here() { crate::prefs::hypr_set_opts(&[("general:gaps_in", t((i as f64 / 2.0).round() as i64)), ("general:gaps_out", t(o))]); }
    else if crate::mango::here() { crate::prefs::mango_set(&[("gap_inner_horizontal", t(i)), ("gap_inner_vertical", t(i)), ("gap_outer_horizontal", t(o)), ("gap_outer_vertical", t(o))]); }
    else if crate::drift::here() { crate::prefs::drift_set(&[("snap.gap", json!(i)), ("snap.outer_gap", json!(o))]); }
}

/// what of a look this window manager can't do, by name
pub fn cant(look: &Value) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    if !here() { return out; }
    for (key, name, what) in ROWS {
        let x = &look[*name];
        // (off, or nothing: nothing is missing)
        if x.is_null() || *x == false || x.as_f64() == Some(0.0) || crate::prefs::backend_has(key) || out.contains(what) { continue; }
        // (Bedrock has one pointer size, GTK's; the usual speed is no loss)
        if *name == "look.cursorSize" || (*name == "look.animSpeed" && x.as_f64() == Some(1.0)) || (*name == "look.animations" && *x == true) { continue; }
        out.push(what);
    }
    // (a few pixels more or less round the edge: nobody would see it)
    if let (Some(i), Some(o)) = (look["look.gaps"].as_f64(), look["look.gapsOuter"].as_f64()) { if (i - o).abs() > 4.0 && !two() && !crate::umbriel::bedrock() { out.push("a gap of its own round the screen's edge"); } }
    if !fades() && look["look.border"] != false && ["look.active", "look.inactive"].iter().any(|s| look[*s]["b"].as_str().is_some_and(|b| !b.is_empty())) { out.push("borders that fade from one colour to another"); }
    out
}

/// a look put on here, as far as this window manager has it. Runs scripts (a second or two on
/// some): on a thread of its own when anyone's waiting. The packs and pointers that aren't
/// installed are left alone (missing() names them)
pub fn write(v: &Value, look: &Value) {
    if !here() || crate::settings::rehearsing() || !look.is_object() { return; }
    let set = |key: &str, x: &Value| { if crate::prefs::backend_has(key) { crate::prefs::niri_write(key, x); } };
    let off = look["look.border"] == false;
    if crate::umbriel::bedrock() {
        // (all of it in one file, read again once)
        let mut b = Map::new();
        if let Some(n) = look["look.gaps"].as_f64() { b.insert("gap_in".into(), json!(n.round() as i64)); b.insert("gap_out".into(), json!(look["look.gapsOuter"].as_f64().unwrap_or(n).round() as i64)); }
        if let Some(n) = look["look.borderWidth"].as_f64().filter(|_| !off) { b.insert("border".into(), json!(n.round() as i64)); }
        if off { b.insert("border".into(), json!(0)); } else if look["look.border"] == true && !b.contains_key("border") && bedrock()["border"].as_i64() == Some(0) { b.insert("border".into(), json!(2)); }
        match &look["look.corners"] { Value::Null => {} Value::Number(n) => { b.insert("corner_radius".into(), json!(n.as_f64().unwrap_or(0.0).round() as i64)); } _ => { b.insert("corner_radius".into(), "monolith".into()); } }
        for (s, k) in [("look.active", "border_active"), ("look.inactive", "border_inactive")] { if let Some(c) = look[s]["a"].as_str() { b.insert(k.into(), c.into()); } }
        if !b.is_empty() { bedrock_set(&b); }
    } else {
        // (a theme from where there's no such thing as niri's focus ring: a ring round its border
        // wasn't in the picture)
        if look["look.version"] == 2 && look["look.focusRing"].is_null() && look["look.border"].is_boolean() { set("niri-on:layout/focus-ring", &json!(false)); }
        for (key, name, _) in &ROWS[..5] {
            let x = &look[*name];
            // (a width switches borders on where that's all there is: not with them off)
            if x.is_null() || (off && *name == "look.borderWidth") { continue; }
            if let (true, "look.gaps", Some(i), Some(o)) = (two(), *name, x.as_f64(), look["look.gapsOuter"].as_f64()) { set_two_gaps(i.round() as i64, o.round() as i64); continue; }
            // ("theme": as round as the shell's own corners)
            if *name == "look.corners" && x.is_string() { if let Some(d) = crate::makepal::shell_dir() { set(key, &json!(crate::makepal::compute(v, &d).corner)); } continue; }
            set(key, x);
        }
        for s in ["active", "inactive"] {
            let b = &look[format!("look.{s}").as_str()];
            if let Some(a) = b["a"].as_str().filter(|_| !off) { set_border(s, a, b["b"].as_str().unwrap_or(""), b["angle"].as_f64().unwrap_or(180.0)); }
        }
    }
    if let Some(c) = look["look.cursor"].as_str().filter(|c| installed(c, true)) { crate::carry::cursor_theme_here(c); }
    if !look["look.cursorSize"].is_null() { set("niri:cursor|xcursor-size", &look["look.cursorSize"]); }
    if let Some(i) = look["look.icons"].as_str().filter(|i| installed(i, false) && *i != crate::icons::current()) {
        if let Some(d) = crate::makepal::shell_dir() { let _ = std::process::Command::new("sh").arg(d.join("scripts/icon_theme.sh")).args([i, "--no-restart"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); }
    }
    if let Some(p) = look["look.animSet"].as_str() { if crate::prefs::backend_has("anim:preset") { set_anims(p); } }
    for (key, name, _) in &ROWS[6..8] { if !look[*name].is_null() { set(key, &look[*name]); } }
    // (how workspaces move is the window manager's too, but on the bar's page of Settings)
    crate::wsfx::apply();
}

/// an icon pack or a pointer that's here
pub fn installed(name: &str, cursor: bool) -> bool {
    if name.is_empty() || name.contains('/') || name.starts_with('.') { return false; }
    let home = std::env::var("HOME").unwrap_or_default();
    let data = std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{home}/.local/share"));
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    [format!("{data}/icons"), format!("{home}/.icons")].into_iter().chain(dirs.split(':').map(|d| format!("{d}/icons")))
        .any(|b| std::path::Path::new(&b).join(name).join(if cursor { "cursors" } else { "index.theme" }).exists())
}

/// a border's colours: one, or `b` faded to at an angle where that can be done
pub fn set_border(side: &str, a: &str, b: &str, angle: f64) {
    use crate::prefs;
    let one = prefs::mango_colour_out(a).is_some();
    let active = side == "active";
    // (mango, sway, Umbriel, DriftWM, Bedrock: one colour a side)
    if crate::mango::here() { if let Some(c) = prefs::mango_colour_out(a) { prefs::mango_set(&[(if active { "focus_color" } else { "border_color" }, c)]); } }
    else if crate::sway::here() { if one { prefs::sway_border(active, a); } }
    else if crate::umbriel::bedrock() { if one { bedrock_set(&Map::from_iter([((if active { "border_active" } else { "border_inactive" }).to_string(), Value::from(a))])); } }
    else if crate::umbriel::here() { if one { prefs::umbriel_set(&[(if active { "colors.border.focused" } else { "colors.border.unfocused" }, Value::from(a))]); } }
    else if crate::drift::here() { if one { prefs::drift_set(&[(if active { "decorations.border_color_focused" } else { "decorations.border_color" }, Value::from(a))]); } }
    else if let Some(d) = crate::makepal::shell_dir() {
        let quiet = |c: &mut std::process::Command| { let _ = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); };
        if crate::hypr::here() {
            // (its own borders file, scripts/hypr_borders.py, the width kept)
            let script = d.join("scripts/hypr_borders.py");
            let mut cur: Value = std::process::Command::new("python3").arg(&script).arg("read").output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).filter(|x: &Value| x.is_object()).unwrap_or_else(|| json!({}));
            cur[side] = json!({ "a": a, "b": b, "angle": angle.round() });
            quiet(std::process::Command::new("python3").arg(&script).arg("apply").arg(cur.to_string()));
        } else {
            let (script, nd) = (d.join("scripts/niri_conf.py"), prefs::niri_dir());
            let run = |args: &[&str]| quiet(std::process::Command::new("python3").arg(&script).args(args));
            if b.is_empty() { run(&["unset", &nd, "layout/border", &format!("{side}-gradient")]); }
            else { run(&["set", &nd, "layout/border", &format!("{side}-gradient"), &format!("from=\"{a}\" to=\"{b}\" angle={}", angle.round())]); }
            run(&["set", &nd, "layout/border", &format!("{side}-color"), &format!("\"{a}\"")]);
        }
    }
}

/// one of the ready-made sets of window animations (Settings → Animations)
pub fn set_anims(name: &str) {
    use crate::prefs;
    let Some(set) = prefs::ANIM_PRESETS.iter().find(|(n, _)| *n == name) else { return };
    let of = |k: &str| set.1.iter().find(|(n, _)| *n == k).map(|x| x.1);
    if crate::mango::here() { for k in crate::pages::MANGO_ANIMS { prefs::mango_anim(k, of(k)); } }
    else if crate::umbriel::bedrock() { crate::winmove::set(if name == "niri" { "own" } else { name }); crate::winmove::apply(); }
    else if let Some(d) = crate::makepal::shell_dir() {
        let nd = prefs::niri_dir();
        for k in prefs::ANIM_KINDS {
            let mut c = std::process::Command::new("python3");
            c.arg(d.join("scripts/niri_conf.py"));
            match of(k) { Some(v) => { c.args(["set", &nd, "animations", k, v]); } None => { c.args(["unset", &nd, "animations", k]); } }
            let _ = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        }
    }
}

// ── Bedrock ──

fn look_file() -> std::path::PathBuf { crate::prefs::main_screen_file().with_file_name("look.toml") }

/// a flat part of a TOML file: its numbers and texts ("" for the lines before any [section])
fn toml_part(text: &str, part: &str) -> Map<String, Value> {
    let (mut out, mut sec) = (Map::new(), String::new());
    for l in text.lines() {
        let l = l.split(" #").next().unwrap_or("").trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        if let Some(n) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) { sec = n.trim().to_string(); continue; }
        if sec != part { continue; }
        let Some((k, x)) = l.split_once('=') else { continue };
        let x = x.trim();
        let v = match x.strip_prefix('"').and_then(|t| t.split('"').next()) { Some(t) => Value::from(t), None => match x.parse::<f64>() { Ok(n) => json!(n.round() as i64), Err(_) => continue } };
        out.insert(if k.trim() == "radius" { "corner_radius".into() } else { k.trim().to_string() }, v);
    }
    out
}

/// how Bedrock's windows look: its own, config.toml's [look] over it, look.toml's over that
fn bedrock() -> Value {
    let mut b = json!({ "gap_in": 6, "gap_out": 10, "border": 2, "border_active": "#89b4fa", "border_inactive": "#45475a", "corner_radius": "monolith", "cursor_theme": "", "cursor_size": 0, "x11_real": 0 });
    let f = look_file();
    let texts = [(std::fs::read_to_string(f.with_file_name("config.toml")).unwrap_or_default(), "look"), (std::fs::read_to_string(&f).unwrap_or_default(), "")];
    for (t, part) in texts { for (k, v) in toml_part(&t, part) { if b.get(&k).is_some() { b[k] = v; } } }
    b
}

/// kept in look.toml, and Bedrock told to read its settings again
fn bedrock_set(new: &Map<String, Value>) -> bool {
    let f = look_file();
    let text = match std::fs::read_to_string(&f) { Ok(t) => t, Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(), Err(_) => return false };
    let mut all = toml_part(&text, "");
    for (k, v) in new { all.insert(k.clone(), v.clone()); }
    let mut out = String::from("# Settings → Windows (Monolith): how Bedrock's windows look. Over config.toml's [look].\n# Delete a line to go back to config.toml's.\n");
    for (k, v) in &all {
        match v {
            Value::Number(_) => out.push_str(&format!("{k} = {v}\n")),
            Value::String(t) if !t.contains(['"', '\\', '\n']) => out.push_str(&format!("{k} = \"{t}\"\n")),
            _ => {}
        }
    }
    if crate::secure::swap_in(&f, &out).is_err() { return false; }
    crate::umbriel::act("reload-config", json!({}));
    true
}

/// Settings → Windows on Bedrock: the rows it has
pub const BEDROCK_ROWS: &[&str] = &["niri:layout|gaps", "niri-onoff:layout/border", "niri:layout/border|width", "niri:window-rule|geometry-corner-radius", "niri:cursor|xcursor-size"];
/// one of niri's words for them, as Bedrock has it (None: not one of these)
pub fn bedrock_spec(spec: &str) -> Option<Value> {
    if !matches!(spec, "cursor|xcursor-theme" | "cursor|xcursor-size" | "layout|gaps" | "layout/border|width" | "layout/border|on" | "layout/border|off" | "layout/border|active-color" | "layout/border|inactive-color" | "layout/border|active-gradient" | "layout/border|inactive-gradient" | "window-rule|geometry-corner-radius") { return None; }
    let b = bedrock();
    let wide = b["border"].as_i64().unwrap_or(2);
    let text = |k: &str| Value::String(format!("\"{}\"", b[k].as_str().unwrap_or("")));
    let flag = |on: bool| if on { Value::Bool(true) } else { Value::Null };
    Some(match spec {
        "layout|gaps" => Value::String(b["gap_in"].to_string()),
        // (none picked: what the login gave Bedrock, and the shell with it)
        "cursor|xcursor-theme" => {
            let t = b["cursor_theme"].as_str().filter(|t| !t.is_empty()).map(String::from).or_else(|| std::env::var("XCURSOR_THEME").ok()).unwrap_or_default();
            Value::String(format!("\"{t}\""))
        }
        "cursor|xcursor-size" => Value::String(b["cursor_size"].as_i64().filter(|n| *n > 0).map(|n| n.to_string()).or_else(|| std::env::var("XCURSOR_SIZE").ok()).unwrap_or_else(|| "24".into())),
        "layout/border|width" => Value::String(wide.max(1).to_string()),
        "layout/border|on" => flag(wide > 0),
        "layout/border|off" => flag(wide <= 0),
        "layout/border|active-color" => text("border_active"),
        "layout/border|inactive-color" => text("border_inactive"),
        "window-rule|geometry-corner-radius" => match b["corner_radius"].as_i64() {
            Some(n) => Value::String(n.to_string()),
            None => crate::makepal::shell_dir().map_or(Value::Null, |d| Value::String(crate::makepal::compute(&crate::settings::raw(), &d).corner.to_string())),
        },
        _ => Value::Null,
    })
}
/// the pointer for an app started from the shell on Bedrock (XCURSOR_THEME, XCURSOR_SIZE): the
/// one picked. The shell's own environment has the one from the login
pub fn bedrock_cursor_env() -> Vec<(&'static str, String)> {
    if !crate::umbriel::bedrock() { return Vec::new(); }
    let of = |s: &str| bedrock_spec(s).and_then(|v| v.as_str().map(|t| t.trim_matches('"').to_string())).filter(|t| !t.is_empty());
    [("XCURSOR_THEME", of("cursor|xcursor-theme")), ("XCURSOR_SIZE", of("cursor|xcursor-size"))].into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

/// Display → Real resolution for games, on Bedrock (xscale.rs there)
pub fn bedrock_x11_real() -> bool { bedrock()["x11_real"].as_i64().is_some_and(|n| n != 0) }
pub fn bedrock_x11_real_set(on: bool) -> bool { bedrock_set(&Map::from_iter([("x11_real".to_string(), json!(i64::from(on)))])) }

/// Input → Hide the pointer when it's still, on Bedrock (ms; 0: never)
pub fn bedrock_pointer_hide(ms: i64) -> bool { bedrock_set(&Map::from_iter([("cursor_hide_ms".to_string(), json!(ms))])) }

pub fn bedrock_row(key: &str, val: &Value) -> Option<bool> {
    let n = json!(val.as_f64().unwrap_or(0.0).round() as i64);
    let one = |k: &str, v: Value| Map::from_iter([(k.to_string(), v)]);
    Some(match key {
        "niri:layout|gaps" => bedrock_set(&Map::from_iter([("gap_in".to_string(), n.clone()), ("gap_out".to_string(), n)])),
        "niri:layout/border|width" => bedrock_set(&one("border", n)),
        // (Appearance → Cursor. Neither did anything on Bedrock: only GTK apps were told)
        "niri:cursor|xcursor-theme" => {
            let t = val.as_str().unwrap_or("").trim_matches('"').to_string();
            crate::prefs::cursor_name_ok(&t) && bedrock_set(&one("cursor_theme", json!(t)))
        }
        "niri:cursor|xcursor-size" => {
            let n = n.as_i64().unwrap_or(24).clamp(8, 128);
            crate::reap::bg(std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-size", &n.to_string()]).spawn());
            bedrock_set(&one("cursor_size", json!(n)))
        }
        "niri-onoff:layout/border" => bedrock_set(&one("border", json!(if val.as_bool() == Some(true) { 2 } else { 0 }))),
        "niri:window-rule|geometry-corner-radius" => bedrock_set(&one("corner_radius", n)),
        _ => return None,
    })
}

#[cfg(test)]
mod winlook_test {
    use super::*;
    #[test]
    fn a_toml_part_is_read_flat() {
        let t = "gap_in = 3\n[look]\ngap_in = 8 # px\nborder_active = \"#ff0000\" # red\nradius = 4\n[input]\ngap_in = 99\n";
        assert_eq!(Value::Object(toml_part(t, "look")), json!({ "gap_in": 8, "border_active": "#ff0000", "corner_radius": 4 }));
        assert_eq!(Value::Object(toml_part(t, "")), json!({ "gap_in": 3 }));
    }
    #[test]
    fn hyprlands_words_for_a_border() {
        assert_eq!(hypr_side("ffffffff 0deg"), Some(json!({ "a": "#ffffff", "b": "", "angle": 0.0 })));
        assert_eq!(hypr_side("ee33ccff ff00ff99 45deg"), Some(json!({ "a": "#33ccffee", "b": "#00ff99", "angle": 45.0 })));
        assert_eq!(hypr_side("[[EMPTY]]"), None);
        assert_eq!(hypr_side(""), None);
    }
    #[test]
    fn a_pack_is_looked_for_by_a_plain_name_only() {
        for n in ["", "../icons", "/usr/share/icons/hicolor", ".hidden"] { assert!(!installed(n, false), "{n}"); }
    }
}
