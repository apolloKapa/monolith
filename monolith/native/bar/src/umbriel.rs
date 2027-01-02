//! Umbriel (noctalia-dev/umbriel): scrolling, dwindle, master and stacking layouts, workspaces of
//! each screen's own. Its IPC socket (UMBRIEL_SOCKET, else $XDG_RUNTIME_DIR/umbriel-$WAYLAND_DISPLAY.sock)
//! answers one JSON request per line, `{"ok": …}` or `{"err": "…"}`, and on `subscribe` sends a
//! whole snapshot of a family (windows, workspaces, outputs, keyboard_layout) each time it changes.
//! As for DriftWM and mango, a fresh look goes out as niri's events would.
//!
//! Umbriel names windows and workspaces with strings. Here a window gets a number the first time
//! it's seen (kept for as long as the shell runs), and a workspace is its screen's place in the
//! list times 100 plus its own place on that screen, as on mango and DriftWM.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::{json, Value};

fn socket() -> Option<String> {
    let (env, prefix) = if bedrock() { ("BEDROCK_SOCKET", "bedrock") } else { ("UMBRIEL_SOCKET", "umbriel") };
    if let Some(s) = std::env::var(env).ok().filter(|s| !s.is_empty()) { return Some(s); }
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let wd = std::env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.is_empty())?;
    let name = wd.rsplit('/').next().unwrap_or(&wd).to_string();
    Some(format!("{rt}/{prefix}-{name}.sock"))
}

/// whether the shell is running on Bedrock, Monolith's own compositor (it says so in
/// XDG_CURRENT_DESKTOP or sets BEDROCK_SOCKET). Bedrock answers Umbriel's requests on its own
/// socket, so everything here works on it as it is; its settings are its own (not Umbriel's
/// config.toml): `real()` tells the two apart
pub fn bedrock() -> bool {
    // (the tests: one of them names Bedrock in its own environment as it goes. Kept from the first
    // asking, it was whichever test ran first that decided, and that one failed by turns)
    #[cfg(test)]
    return bedrock_now();
    #[cfg(not(test))]
    {
        static B: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *B.get_or_init(bedrock_now)
    }
}

fn bedrock_now() -> bool {
    {
        let named = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("bedrock")))
            || std::env::var("BEDROCK_SOCKET").is_ok_and(|s| !s.is_empty());
        // (Bedrock's names left behind under another desktop: niri or Hyprland started from a
        // Bedrock session, or a user manager that kept them. Their own word wins then, unless
        // this display's Bedrock socket really answers. Minimising and the rest went to Bedrock)
        let other = ["NIRI_SOCKET", "HYPRLAND_INSTANCE_SIGNATURE", "MANGO_INSTANCE_SIGNATURE", "SWAYSOCK", "DRIFTWM_SOCKET"].iter().any(|k| std::env::var(k).is_ok_and(|s| !s.is_empty()));
        named && (!other || bedrock_answers())
    }
}

/// this display's own Bedrock socket ($XDG_RUNTIME_DIR/bedrock-$WAYLAND_DISPLAY.sock) answers
fn bedrock_answers() -> bool {
    let (Ok(rt), Ok(wd)) = (std::env::var("XDG_RUNTIME_DIR"), std::env::var("WAYLAND_DISPLAY")) else { return false };
    let own = format!("{rt}/bedrock-{}.sock", wd.rsplit('/').next().unwrap_or(&wd));
    if std::env::var("BEDROCK_SOCKET").is_ok_and(|s| !s.is_empty() && s != own) { return false; }
    UnixStream::connect(&own).is_ok()
}

/// The Bedrock that's running isn't the one installed: its program was replaced since it started
/// (an update puts the new one in its place; the one running goes on till you log out). Its new
/// keys and fixes aren't there yet: 8.0.3's Super+Alt+P did nothing for those who updated, till
/// their next login, and nothing said why. Told by the running one's own program, which the
/// system marks once its file is gone from the folder; a new one has to be there in its place
#[cfg(target_os = "linux")]
pub fn bedrock_outdated() -> bool {
    if !bedrock() { return false; }
    let Some(sock) = socket() else { return false };
    let Ok(conn) = std::os::unix::net::UnixStream::connect(&sock) else { return false };
    // (who listens on Bedrock's socket: the compositor itself)
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    use std::os::fd::AsRawFd;
    let rc = unsafe { libc::getsockopt(conn.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len) };
    if rc != 0 || cred.pid <= 0 { return false; }
    let Ok(exe) = std::fs::read_link(format!("/proc/{}/exe", cred.pid)) else { return false };
    exe_replaced(&exe.to_string_lossy())
}
#[cfg(not(target_os = "linux"))]
pub fn bedrock_outdated() -> bool { false }

/// a running program's own file, as /proc names it: gone from its folder ("… (deleted)") with
/// another now there under its name
fn exe_replaced(link: &str) -> bool {
    link.strip_suffix(" (deleted)").is_some_and(|was| std::path::Path::new(was).is_file())
}

/// whether the shell is running on Umbriel or Bedrock (it says so in XDG_CURRENT_DESKTOP or sets
/// UMBRIEL_SOCKET / BEDROCK_SOCKET, and its socket is there): their windows and workspaces
pub fn here() -> bool {
    static HERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HERE.get_or_init(|| {
        let named = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("umbriel")));
        (named || std::env::var_os("UMBRIEL_SOCKET").is_some() || bedrock()) && socket().is_some_and(|s| std::path::Path::new(&s).exists())
    })
}

/// Umbriel itself (not Bedrock): its config.toml, its `umbriel config` command
pub fn real() -> bool { here() && !bedrock() }

/// one request, its answer's `ok` part (None: no answer, or an `err`)
fn ask(req: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(socket()?).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    s.write_all(format!("{req}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() && v.get("err").is_some() { eprintln!("umbriel {req}: {v}"); }
    v.as_object().filter(|o| o.contains_key("ok")).map(|o| o["ok"].clone())
}

/// Bedrock: the screens showing another's picture, {"DP-2": "DP-1"} (an older Bedrock: none)
pub fn mirrors() -> Value { ask(&json!({"cmd": "mirrors"})).filter(|v| v.is_object()).unwrap_or_else(|| json!({})) }

/// Bedrock: `name` set to show `of`'s picture ("" its own again); Err: why not, in Bedrock's words
pub fn set_mirror(name: &str, of: &str) -> Result<(), String> {
    let req = json!({"cmd": "mirror", "output": name, "of": of});
    let mut s = UnixStream::connect(socket().ok_or_else(|| crate::i18n::tr("Bedrock isn't answering").to_string())?).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    s.write_all(format!("{req}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(line.trim()).map_err(|_| crate::i18n::tr("Bedrock gave no answer (log out and in for the new Bedrock)").to_string())?;
    match v.get("err").and_then(|e| e.as_str()) {
        // (a Bedrock from before mirroring: it doesn't know the word)
        Some(e) if e.contains("unknown") => Err(crate::i18n::tr("This Bedrock can't mirror yet: log out and in").to_string()),
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    }
}

/// Bedrock: variable refresh rate on each screen: {"DP-1": {"mode": "off|fullscreen|on", "can": true,
/// "on": false}}. Nothing from a Bedrock from before it
pub fn vrrs() -> Value { ask(&json!({"cmd": "vrrs"})).filter(|v| v.is_object()).unwrap_or_else(|| json!({})) }

/// Bedrock: HDR on each screen: {"DP-1": {"on": true, "can": true, "live": true, "max": 604,
/// "brightness": 203, "most": 277}}. Nothing from a Bedrock from before it
pub fn hdrs() -> Value { ask(&json!({"cmd": "hdrs"})).filter(|v| v.is_object()).unwrap_or_else(|| json!({})) }

/// Bedrock: `name` put in HDR, or out of it. On: to be tried, for 15 seconds; not kept by then
/// (`hdr_keep`), Bedrock switches it off again by itself. Err: why not
pub fn set_hdr(name: &str, on: bool) -> Result<(), String> {
    told(if on { json!({"cmd": "hdr", "output": name, "on": true, "try": true, "seconds": 15}) } else { json!({"cmd": "hdr", "output": name, "on": false}) })
}

/// Bedrock: the HDR that's being tried on `name` stays (kept in its outputs.toml)
pub fn hdr_keep(name: &str) -> Result<(), String> { told(json!({"cmd": "hdr-keep", "output": name})) }

/// Bedrock: how bright the desktop's white is on `name` in HDR (cd/m²). One that's only being
/// tried isn't written yet: kept for now, and with it when it's kept
pub fn set_hdr_brightness(name: &str, nits: f64, trying: bool) -> Result<(), String> {
    told(if trying { json!({"cmd": "hdr", "output": name, "on": true, "try": true, "seconds": 15, "brightness": nits}) } else { json!({"cmd": "hdr", "output": name, "brightness": nits}) })
}

/// Bedrock: when `name` follows the frames it's given ("off", "fullscreen", "on"); kept in its
/// outputs.toml. Err: why not
pub fn set_vrr(name: &str, mode: &str) -> Result<(), String> {
    told(json!({"cmd": "vrr", "output": name, "mode": mode}))
}

/// Bedrock asked to do something: done, or what it said when it couldn't
fn told(req: Value) -> Result<(), String> {
    let mut s = UnixStream::connect(socket().ok_or_else(|| crate::i18n::tr("Bedrock isn't answering").to_string())?).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    s.write_all(format!("{req}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(line.trim()).map_err(|_| crate::i18n::tr("Bedrock gave no answer (log out and in for the new Bedrock)").to_string())?;
    match v.get("err").and_then(|e| e.as_str()) {
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    }
}

/// Bedrock: the screen the pointer is on, asked now. The focused workspace's screen is the one the
/// keys work on, and in Desktop mode those stay with their window when the pointer goes over to
/// the other screen: every menu opened there, away from the pointer
pub fn pointer_screen() -> Option<String> {
    if !bedrock() { return None; }
    let v = ask(&json!({ "cmd": "outputs" }))?;
    v["outputs"].as_array().or(v.as_array())?.iter().find(|o| o["focused"].as_bool() == Some(true))?["name"].as_str().map(str::to_string)
}

/// Bedrock: a window's picture (window-shot), at most w × h; the PPM's bytes (its file deleted)
pub fn window_shot(name: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let v = ask(&json!({ "cmd": "window-shot", "id": name, "w": w, "h": h }))?;
    let path = v["path"].as_str()?.to_string();
    // (only a file of Bedrock's in the runtime folder is read and deleted)
    let dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let p = std::path::Path::new(&path);
    if p.parent() != Some(std::path::Path::new(&dir)) || !p.file_name()?.to_string_lossy().starts_with("bedrock-shot-") { return None; }
    let bytes = std::fs::read(p).ok();
    let _ = std::fs::remove_file(p);
    bytes
}

/// Bedrock: the windows an app can be shown, by the name screen sharing has for each: (window, app)
pub fn shared_windows() -> BTreeMap<String, (String, String)> {
    let v = ask(&json!({ "cmd": "windows" })).unwrap_or_default();
    v["windows"].as_array().or(v.as_array()).into_iter().flatten().filter_map(|w| {
        let share = w["share"].as_str().filter(|x| !x.is_empty())?;
        Some((share.to_string(), (w["id"].as_str()?.to_string(), w["app_id"].as_str().unwrap_or("").to_string())))
    }).collect()
}

/// Bedrock: what the window about an app's shortcuts says (`app-shortcuts-answer`…), on a thread
pub fn app_shortcuts(what: &'static str, fields: Value) {
    if !bedrock() { return; }
    let mut req = fields;
    req["cmd"] = what.into();
    std::thread::spawn(move || { let _ = ask(&req); });
}

/// one of Umbriel's actions with its fields (`window-close` and `{"window": "…"}`), on a thread:
/// nothing waits for it
pub fn act(action: &str, fields: Value) {
    let mut req = json!({ "cmd": "action", "action": action });
    if let (Some(r), Some(f)) = (req.as_object_mut(), fields.as_object()) { for (k, v) in f { r.insert(k.clone(), v.clone()); } }
    std::thread::spawn(move || { let _ = ask(&req); });
}

/// the same, waited for: what's read back after it is what it did
pub fn act_wait(action: &str) { let _ = ask(&json!({ "cmd": "action", "action": action })); }

/// the numbers windows go by here, from Umbriel's names for them
static IDS: Mutex<(BTreeMap<String, u64>, u64)> = Mutex::new((BTreeMap::new(), 0));

fn win_id(name: &str) -> u64 {
    let mut g = IDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = g.0.get(name) { return *n; }
    g.1 += 1;
    let n = g.1;
    g.0.insert(name.to_string(), n);
    n
}

/// a window's name in Umbriel, from its number here
pub fn window_name(id: u64) -> Option<String> { win_name(id) }

fn win_name(id: u64) -> Option<String> {
    IDS.lock().unwrap_or_else(|e| e.into_inner()).0.iter().find(|(_, v)| **v == id).map(|(k, _)| k.clone())
}

/// what the stream said last, family by family
#[derive(Default, Clone)]
struct State { windows: Value, workspaces: Value, outputs: Value, layout: Value }

static LAST: Mutex<Option<State>> = Mutex::new(None);

fn now() -> State {
    if let Some(s) = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone() { return s; }
    State { windows: ask(&json!({ "cmd": "windows" })).unwrap_or(Value::Null), workspaces: ask(&json!({ "cmd": "workspaces" })).unwrap_or(Value::Null),
            outputs: ask(&json!({ "cmd": "outputs" })).unwrap_or(Value::Null), layout: Value::Null }
}

/// the screens in a steady order (by name): (name, x, y)
fn screens(outputs: &Value) -> Vec<(String, f64, f64)> {
    let mut l: Vec<(String, f64, f64)> = outputs.as_array().into_iter().flatten().filter(|o| o["enabled"].as_bool() != Some(false))
        .map(|o| (o["name"].as_str().unwrap_or("").to_string(), o["position"]["x"].as_f64().unwrap_or(0.0), o["position"]["y"].as_f64().unwrap_or(0.0))).collect();
    l.sort_by(|a, b| a.0.cmp(&b.0));
    l
}

/// a workspace's number here: its screen's place times 100 plus its own place there (None: on
/// no screen now)
fn ws_num(ws: &Value, scr: &[(String, f64, f64)]) -> Option<u64> {
    let out = ws["output"].as_str()?;
    let i = scr.iter().position(|s| s.0 == out)? as u64;
    Some((i + 1) * 100 + ws["index"].as_u64()?)
}

/// Umbriel's state as niri's events
fn events(st: &State) -> Vec<Value> {
    let scr = screens(&st.outputs);
    let mut nums: HashMap<String, u64> = HashMap::new();
    let mut workspaces = Vec::new();
    for w in st.workspaces.as_array().into_iter().flatten() {
        let Some(n) = ws_num(w, &scr) else { continue };
        if let Some(id) = w["id"].as_str() { nums.insert(id.to_string(), n); }
        let name = if w["named"].as_bool() == Some(true) { w["name"].clone() } else { Value::Null };
        let active = w["focused_window"].as_str().filter(|s| !s.is_empty()).map(win_id);
        workspaces.push(json!({ "id": n, "idx": w["index"], "name": name, "output": w["output"], "is_active": w["active"], "is_focused": w["focused"],
                                "is_urgent": w["urgent"], "active_window_id": active }));
    }
    let mut focus = Value::Null;
    let mut windows = Vec::new();
    // (a menu of Monolith's holding the keyboard: no window is "active" then, but the focused
    // workspace still has its focused one, the window the keys go back to: that one, as on niri)
    let any_active = st.windows.as_array().into_iter().flatten().any(|w| w["active"].as_bool() == Some(true));
    let here_ws = st.workspaces.as_array().into_iter().flatten().find(|w| w["focused"].as_bool() == Some(true)).and_then(|w| w["id"].as_str()).map(str::to_string);
    for w in st.windows.as_array().into_iter().flatten() {
        let Some(name) = w["id"].as_str().filter(|s| !s.is_empty()) else { continue };
        // (minimised ones on no workspace's view, still listed: Desktop mode's taskbar keeps them,
        // and a click brings one back)
        let min = w["minimized"].as_bool() == Some(true);
        let id = win_id(name);
        let f = !min && (w["active"].as_bool() == Some(true)
            || (!any_active && w["focused"].as_bool() == Some(true) && here_ws.is_some() && w["workspace"].as_str() == here_ws.as_deref()));
        if f { focus = json!(id); }
        let ws = if min { None } else { w["workspace"].as_str().and_then(|k| nums.get(k)).copied() };
        // (its box on its screen: Umbriel gives it in the whole layout's coordinates)
        let (ox, oy) = w["output"].as_str().and_then(|o| scr.iter().find(|s| s.0 == o)).map_or((0.0, 0.0), |s| (s.1, s.2));
        let (x, y, ww, hh) = (w["x"].as_f64().unwrap_or(0.0), w["y"].as_f64().unwrap_or(0.0), w["w"].as_f64().unwrap_or(0.0), w["h"].as_f64().unwrap_or(0.0));
        windows.push(json!({ "id": id, "title": w["title"], "app_id": w["app_id"], "workspace_id": ws, "is_focused": f, "is_floating": w["floating"],
                             "is_urgent": w["urgent"], "pid": w["pid"], "focus_history": if f { 0 } else { 1 },
                             "layout": { "tile_pos_in_workspace_view": [x - ox, y - oy], "tile_size": [ww, hh] } }));
    }
    let names = st.layout["names"].clone();
    let names = if names.is_array() { names } else { json!([]) };
    vec![
        json!({ "WorkspacesChanged": { "workspaces": workspaces } }),
        json!({ "WindowsChanged": { "windows": windows } }),
        json!({ "WindowFocusChanged": { "id": focus } }),
        json!({ "KeyboardLayoutsChanged": { "keyboard_layouts": { "names": names, "current_idx": st.layout["current_index"].as_u64().unwrap_or(0) } } }),
    ]
}

pub fn listen(tx: Sender<Value>) {
    std::thread::spawn(move || {
        let mut sent: Vec<String> = Vec::new();
        loop {
            if let Some(mut s) = socket().and_then(|p| UnixStream::connect(p).ok()) {
                let req = json!({ "cmd": "subscribe", "events": ["workspaces", "windows", "outputs", "keyboard_layout"] });
                if s.write_all(format!("{req}\n").as_bytes()).is_ok() {
                    let mut st = State::default();
                    for line in BufReader::new(s).lines() {
                        let Ok(line) = line else { break };
                        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                        let data = v["data"].clone();
                        match v["event"].as_str() {
                            Some("windows") => st.windows = data,
                            Some("workspaces") => st.workspaces = data,
                            Some("outputs") => st.outputs = data,
                            Some("keyboard_layout") => st.layout = data,
                            _ => continue,
                        }
                        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(st.clone());
                        // (the first snapshots come one family at a time: the workspaces wait for the screens)
                        if st.workspaces.is_null() || st.outputs.is_null() { continue; }
                        let evs = events(&st);
                        if sent.len() != evs.len() { sent = vec![String::new(); evs.len()]; }
                        for (k, e) in evs.into_iter().enumerate() {
                            let t = e.to_string();
                            if sent[k] == t { continue; }
                            sent[k] = t;
                            if tx.send(e).is_err() { return; }
                        }
                    }
                }
            }
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// to a workspace: by its place on its screen
pub fn focus_workspace(id: u64) {
    std::thread::spawn(move || {
        let st = now();
        let scr = screens(&st.outputs);
        let Some(w) = st.workspaces.as_array().into_iter().flatten().find(|w| ws_num(w, &scr) == Some(id)) else { return };
        let req = json!({ "cmd": "action", "action": "workspace-switch", "workspace": w["index"], "output": w["output"] });
        let _ = ask(&req);
    });
}

pub fn focus_window(id: u64) { if let Some(w) = win_name(id) { act("window-focus", json!({ "window": w })); } }

/// a window closed (asked to, as its own close button does)
pub fn minimize_window(id: u64) { if let Some(w) = win_name(id) { act("window-minimize", json!({ "window": w })); } }
/// whether this window's minimised now, and whether it's the focused one
pub fn window_state(id: u64) -> Option<(bool, bool)> {
    let name = win_name(id)?;
    let st = ask(&json!({ "cmd": "windows" }))?;
    let list = st["windows"].as_array().or(st.as_array())?;
    let w = list.iter().find(|w| w["id"].as_str() == Some(name.as_str()))?.clone();
    // (in front: the active one, or with none active (a menu of Monolith's has the keys) the
    // focused one of the focused workspace, as events() has it. Every workspace has a focused
    // window of its own: one on another screen or workspace isn't in front)
    let any_active = list.iter().any(|w| w["active"].as_bool() == Some(true));
    let here_ws = ask(&json!({ "cmd": "workspaces" })).and_then(|v| {
        let l = v["workspaces"].as_array().or(v.as_array())?.clone();
        l.iter().find(|w| w["focused"].as_bool() == Some(true)).and_then(|w| w["id"].as_str()).map(str::to_string)
    });
    let front = w["active"].as_bool() == Some(true)
        || (!any_active && w["focused"].as_bool() == Some(true) && here_ws.is_some() && w["workspace"].as_str() == here_ws.as_deref());
    Some((w["minimized"].as_bool() == Some(true), front))
}
/// a value of Umbriel's config for now (until it exits), or (None) back to the file's
pub fn override_conf(key: &str, value: Option<&str>) {
    if bedrock() { return; }
    let mut c = std::process::Command::new("umbriel");
    // (a TOML value: words in quotes)
    match value { Some(v) => { c.args(["config", "set", key, &format!("\"{v}\"")]); } None => { c.args(["config", "unset", key]); } }
    let _ = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

pub fn close_window(id: u64) { if let Some(w) = win_name(id) { act("window-close", json!({ "window": w })); } }

/// the next keyboard layout
pub fn next_layout() { act("keyboard-layout-next", json!({})); }

/// Desktop mode's Show desktop: Umbriel's own (minimises what shows; again, brings it back)
pub fn show_desktop() { act("workspace-toggle-show-desktop", json!({})); }

/// the focused window's process (game mode's End the focused program)
pub fn focused_pid() -> Option<u64> {
    ask(&json!({ "cmd": "focused-window" }))?["pid"].as_i64().filter(|p| *p > 1).map(|p| p as u64)
}

/// whether a window shows fullscreen now on that screen (Bedrock and Umbriel say it of each window;
/// the tiles alone missed it, and menus joined a frame the window covered)
pub fn fullscreen_on(output: &str) -> bool {
    now().windows.as_array().is_some_and(|l| l.iter().any(|w| w["fullscreen"].as_bool() == Some(true) && w["visible"].as_bool() == Some(true) && w["output"].as_str() == Some(output)))
}

/// whether a window shows fullscreen now
pub fn fullscreen_now() -> bool {
    now().windows.as_array().is_some_and(|l| l.iter().any(|w| w["fullscreen"].as_bool() == Some(true) && w["visible"].as_bool() == Some(true)))
}

/// the processes of these windows (End task)
pub fn window_pids(ids: &[u64]) -> Vec<(u64, i32)> {
    let names: Vec<(u64, String)> = ids.iter().filter_map(|i| Some((*i, win_name(*i)?))).collect();
    let l = ask(&json!({ "cmd": "windows" })).unwrap_or(Value::Null);
    l.as_array().into_iter().flatten().filter_map(|w| {
        let n = w["id"].as_str()?;
        Some((names.iter().find(|x| x.1 == n)?.0, w["pid"].as_i64().filter(|p| *p > 1)? as i32))
    }).collect()
}

/// Bedrock's keys in force now, as (key, action): its own defaults with Monolith's and yours over
/// them. None from a Bedrock without the request (an older one)
/// (the key, what it does, and whether that's for a tap of it alone)
pub fn bedrock_binds() -> Option<Vec<(String, String, bool)>> {
    let l = ask(&json!({ "cmd": "binds" }))?;
    let l = l.as_array()?;
    Some(l.iter().filter_map(|b| Some((b["key"].as_str()?.to_string(), b["action"].as_str()?.to_string(), b["tap"].as_bool() == Some(true)))).collect())
}

/// the windows as (id, app id, title, focused): the launcher's list of them
pub fn windows() -> Vec<(u64, String, String, bool)> {
    let l = ask(&json!({ "cmd": "windows" })).unwrap_or(Value::Null);
    l.as_array().into_iter().flatten().filter_map(|w| {
        let name = w["id"].as_str().filter(|s| !s.is_empty())?;
        Some((win_id(name), w["app_id"].as_str().unwrap_or("").to_string(), w["title"].as_str().unwrap_or("").to_string(), w["active"].as_bool() == Some(true)))
    }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_replaced_program_is_told() {
        let me = std::env::current_exe().unwrap();
        let me = me.to_string_lossy();
        // (its file still there under that name: another was put in its place)
        assert!(super::exe_replaced(&format!("{me} (deleted)")));
        // (as it is; or gone for good, with nothing in its place: not "an update")
        assert!(!super::exe_replaced(&me));
        assert!(!super::exe_replaced("/nonexistent/bedrock (deleted)"));
    }

    use serde_json::json;

    #[test]
    fn umbriel_state_reads_as_niri_events() {
        let st = super::State {
            outputs: json!([{ "name": "DP-2", "enabled": true, "position": { "x": 2560, "y": 0 } }, { "name": "DP-1", "enabled": true, "position": { "x": 0, "y": 0 } }]),
            workspaces: json!([
                { "id": "ws-a", "name": "1", "named": false, "index": 1, "output": "DP-1", "active": true, "focused": true, "urgent": false, "focused_window": "w-1" },
                { "id": "ws-b", "name": "chat", "named": true, "index": 2, "output": "DP-1", "active": false, "focused": false, "urgent": false, "focused_window": "" },
                { "id": "ws-c", "name": "1", "named": false, "index": 1, "output": "DP-2", "active": true, "focused": false, "urgent": false, "focused_window": "" }
            ]),
            windows: json!([
                { "id": "w-1", "app_id": "kitty", "title": "a", "workspace": "ws-a", "output": "DP-1", "active": true, "floating": false, "x": 10, "y": 20, "w": 800, "h": 600, "pid": 42 },
                { "id": "w-2", "app_id": "foot", "title": "b", "workspace": "ws-c", "output": "DP-2", "active": false, "floating": true, "x": 2660, "y": 50, "w": 400, "h": 300, "pid": 43 },
                { "id": "w-3", "app_id": "gone", "title": "c", "workspace": "ws-a", "output": "DP-1", "active": false, "minimized": true }
            ]),
            layout: json!({ "names": ["English (US)", "Greek"], "current_index": 1 }),
        };
        let ev = super::events(&st);
        let ws = ev[0]["WorkspacesChanged"]["workspaces"].as_array().unwrap();
        // (DP-1 sorts first: 101, 102; DP-2: 201)
        assert_eq!(ws.iter().map(|w| w["id"].as_u64().unwrap()).collect::<Vec<_>>(), [101, 102, 201]);
        assert_eq!(ws[1]["name"], "chat");
        assert!(ws[0]["name"].is_null());
        let wins = ev[1]["WindowsChanged"]["windows"].as_array().unwrap();
        // (the minimised one listed too, on no workspace: the taskbar keeps it)
        assert_eq!(wins.len(), 3);
        assert_eq!(wins[0]["workspace_id"], 101);
        assert_eq!(wins[1]["workspace_id"], 201);
        assert!(wins[2]["workspace_id"].is_null());
        // (its box from its own screen's corner)
        assert_eq!(wins[1]["layout"]["tile_pos_in_workspace_view"], json!([100.0, 50.0]));
        let a = super::win_id("w-1");
        assert_eq!(ev[2]["WindowFocusChanged"]["id"], a);
        assert_eq!(ws[0]["active_window_id"], a);
        assert_eq!(super::win_name(a).as_deref(), Some("w-1"));
        assert_eq!(ev[3]["KeyboardLayoutsChanged"]["keyboard_layouts"]["current_idx"], 1);
        // (a menu holding the keyboard: no window active, the focused workspace's own is focused;
        // the other screen's focused window isn't)
        let mut menu = super::State { outputs: st.outputs.clone(), workspaces: st.workspaces.clone(), windows: st.windows.clone(), layout: st.layout.clone() };
        for w in menu.windows.as_array_mut().unwrap() { w["active"] = json!(false); w["focused"] = json!(true); }
        let ev = super::events(&menu);
        assert_eq!(ev[2]["WindowFocusChanged"]["id"], a);
        let wins = ev[1]["WindowsChanged"]["windows"].as_array().unwrap();
        assert_eq!(wins.iter().filter(|w| w["is_focused"] == true).count(), 1);
    }
}
