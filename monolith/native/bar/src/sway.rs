//! sway: its IPC socket ($SWAYSOCK) speaks i3's protocol ("i3-ipc", then the length and the type
//! of the message as two native-endian u32s, then JSON). As for mango, Hyprland and DriftWM, a
//! fresh look goes out as niri's events would, so the rest of the shell doesn't care which it's on.
//!
//! Workspaces are sway's own (ids its node ids, idx its number when it has one); a window is any
//! node with a process (tiled or floating), on the workspace above it in the tree. The scratchpad's
//! windows belong to no workspace.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::{json, Value};

const RUN: u32 = 0;
const WORKSPACES: u32 = 1;
const SUBSCRIBE: u32 = 2;
const TREE: u32 = 4;
const INPUTS: u32 = 100;

fn socket() -> Option<String> { std::env::var("SWAYSOCK").ok().filter(|s| !s.is_empty()) }

/// whether the shell is running on sway (its socket is there; Hyprland, mango and DriftWM, which
/// can run inside a sway session, say so first)
pub fn here() -> bool {
    static HERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HERE.get_or_init(|| {
        if crate::hypr::here() || crate::mango::here() || crate::drift::here() || crate::umbriel::here() || std::env::var_os("NIRI_SOCKET").is_some() { return false; }
        socket().is_some_and(|s| std::path::Path::new(&s).exists())
    })
}

fn frame(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut m = b"i3-ipc".to_vec();
    m.extend_from_slice(&(body.len() as u32).to_ne_bytes());
    m.extend_from_slice(&kind.to_ne_bytes());
    m.extend_from_slice(body);
    m
}

/// one message read: its type and its JSON
fn read_one(s: &mut UnixStream) -> Option<(u32, Value)> {
    let mut head = [0u8; 14];
    s.read_exact(&mut head).ok()?;
    if &head[..6] != b"i3-ipc" { return None; }
    let len = u32::from_ne_bytes(head[6..10].try_into().ok()?) as usize;
    let kind = u32::from_ne_bytes(head[10..14].try_into().ok()?);
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).ok()?;
    Some((kind, serde_json::from_slice(&body).ok()?))
}

fn ask(kind: u32, body: &str) -> Option<Value> {
    let mut s = UnixStream::connect(socket()?).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    s.write_all(&frame(kind, body.as_bytes())).ok()?;
    read_one(&mut s).map(|(_, v)| v)
}

const OUTPUTS: u32 = 3;

/// whether this sway is SwayFX (sway with rounded corners, shadows and blur): only it takes
/// `corner_radius`, which plain sway refuses (its red error bar)
pub fn fx() -> bool {
    static FX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FX.get_or_init(|| std::process::Command::new("sway").arg("--version").stderr(std::process::Stdio::null()).output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("swayfx")))
}

/// a screen's HDR: whether sway can turn it on there (the screen has it and so does sway's
/// renderer: only its Vulkan one), and whether it's on
pub fn hdr(name: &str) -> (bool, bool) {
    let Some(v) = ask(OUTPUTS, "") else { return (false, false) };
    v.as_array().and_then(|a| a.iter().find(|o| o["name"] == name))
        .map_or((false, false), |o| (o["features"]["hdr"] == true, o["hdr"] == true))
}

/// whether the screen itself says it shows HDR (an HDR static metadata block in its EDID's CTA
/// part), whatever the desktop can do with it
pub fn edid_hdr(name: &str) -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return false };
    for e in dir.flatten() {
        let f = e.file_name().to_string_lossy().to_string();
        if !f.ends_with(&format!("-{name}")) { continue; }
        let Ok(d) = std::fs::read(e.path().join("edid")) else { continue };
        return edid_has_hdr(&d);
    }
    false
}

fn edid_has_hdr(d: &[u8]) -> bool {
    // (each 128-byte extension; a CTA one (0x02) has its data blocks from byte 4 to its byte 2)
    for b in d.chunks(128).skip(1) {
        if b.len() < 4 || b[0] != 0x02 { continue; }
        let end = (b[2] as usize).min(b.len());
        let mut i = 4;
        while i < end {
            let (tag, len) = (b[i] >> 5, (b[i] & 31) as usize);
            // (an extended block (tag 7) whose own tag is 6: HDR static metadata)
            if tag == 7 && len >= 1 && b.get(i + 1) == Some(&6) { return true; }
            i += 1 + len;
        }
    }
    false
}

/// a sway command (as `swaymsg` takes it), on a thread: nothing waits for it
pub fn run(cmd: String) {
    std::thread::spawn(move || {
        let r = ask(RUN, &cmd);
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() && r.as_ref().and_then(|v| v.get(0)).is_some_and(|v| v["success"] != true) { eprintln!("sway {cmd}: {r:?}"); }
    });
}

/// every window in the tree, with the workspace and the screen it's on
fn walk<'a>(n: &'a Value, ws: Option<&'a Value>, out: Option<&'a Value>, list: &mut Vec<(&'a Value, Option<&'a Value>, Option<&'a Value>)>) {
    let (ws, out) = match n["type"].as_str() {
        Some("workspace") => (if n["name"] == "__i3_scratch" { None } else { Some(n) }, out),
        Some("output") => (ws, Some(n)),
        _ => (ws, out),
    };
    if n["pid"].as_i64().is_some_and(|p| p > 0) && matches!(n["type"].as_str(), Some("con" | "floating_con")) { list.push((n, ws, out)); }
    for k in ["nodes", "floating_nodes"] {
        for c in n[k].as_array().into_iter().flatten() { walk(c, ws, out, list); }
    }
}

fn events(wss: &Value, tree: &Value, inputs: &Value) -> Vec<Value> {
    // (workspaces: idx their number, as the user named them; a named one without a number after those)
    let mut workspaces = Vec::new();
    for w in wss.as_array().into_iter().flatten() {
        let num = w["num"].as_i64().filter(|n| *n >= 0);
        workspaces.push(json!({ "id": w["id"], "idx": num.map_or(100 + workspaces.len() as i64, |n| n), "name": w["name"], "output": w["output"],
                                "is_active": w["visible"] == true, "is_focused": w["focused"] == true }));
    }
    let mut list = Vec::new();
    walk(tree, None, None, &mut list);
    let mut focus = Value::Null;
    let windows: Vec<Value> = list.iter().map(|(n, ws, out)| {
        let f = n["focused"] == true;
        if f { focus = n["id"].clone(); }
        let r = &n["rect"];
        let o = out.map(|o| &o["rect"]);
        let x = r["x"].as_f64().unwrap_or(0.0) - o.and_then(|o| o["x"].as_f64()).unwrap_or(0.0);
        let y = r["y"].as_f64().unwrap_or(0.0) - o.and_then(|o| o["y"].as_f64()).unwrap_or(0.0);
        let app = n["app_id"].as_str().filter(|a| !a.is_empty()).map(Value::from).unwrap_or_else(|| n["window_properties"]["class"].clone());
        let shown = ws.is_some_and(|w| workspaces.iter().any(|x| x["id"] == w["id"] && x["is_active"] == true));
        let layout = if shown { json!({ "tile_pos_in_workspace_view": [x, y], "tile_size": [r["width"], r["height"]] }) } else { json!({ "tile_size": [r["width"], r["height"]] }) };
        json!({ "id": n["id"], "title": n["name"], "app_id": app, "workspace_id": ws.map(|w| w["id"].clone()), "is_focused": f, "layout": layout,
                "is_floating": n["type"] == "floating_con", "focus_history": if f { 0 } else { 1 }, "pid": n["pid"] })
    }).collect();
    let kb = inputs.as_array().into_iter().flatten().find(|i| i["type"] == "keyboard" && i["xkb_layout_names"].as_array().is_some_and(|a| !a.is_empty()));
    let names: Vec<Value> = kb.and_then(|k| k["xkb_layout_names"].as_array().cloned()).unwrap_or_default();
    let idx = kb.and_then(|k| k["xkb_active_layout_index"].as_u64()).unwrap_or(0);
    vec![
        json!({ "WorkspacesChanged": { "workspaces": workspaces } }),
        json!({ "WindowsChanged": { "windows": windows } }),
        json!({ "WindowFocusChanged": { "id": focus } }),
        json!({ "KeyboardLayoutsChanged": { "keyboard_layouts": { "names": names, "current_idx": idx } } }),
    ]
}

/// the newest tree seen, for the questions below
static TREE_NOW: Mutex<Option<Value>> = Mutex::new(None);

fn tree() -> Option<Value> { ask(TREE, "") }
fn last_tree() -> Option<Value> {
    if let Some(t) = TREE_NOW.lock().unwrap_or_else(|e| e.into_inner()).clone() { return Some(t); }
    tree()
}

pub fn listen(tx: Sender<Value>) {
    // (sway says what changed; everything's looked at again then, no more than every 50 ms, and
    // each event goes out only when it's different from the last of its kind)
    let poke = Arc::new((Mutex::new(true), std::sync::Condvar::new()));
    let p = poke.clone();
    std::thread::spawn(move || {
        let mut sent: Vec<String> = Vec::new();
        let mut moved_at = std::time::Instant::now();
        loop {
            {
                let (m, c) = &*p;
                let mut due = m.lock().unwrap_or_else(|e| e.into_inner());
                while !*due {
                    // (windows framed: looked at without being told too. sway says nothing of a
                    // window resized, and its frame stayed as big as the window had been)
                    if crate::hypr::FOLLOW.load(Ordering::Relaxed) { due = c.wait_timeout(due, crate::hypr::follow_pause(moved_at.elapsed())).unwrap_or_else(|e| e.into_inner()).0; break; }
                    due = c.wait_timeout(due, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
                }
                *due = false;
            }
            let (Some(w), Some(t)) = (ask(WORKSPACES, ""), tree()) else { std::thread::sleep(Duration::from_secs(1)); continue };
            let i = ask(INPUTS, "").unwrap_or(Value::Null);
            *TREE_NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.clone());
            let evs = events(&w, &t, &i);
            if sent.len() != evs.len() { sent = vec![String::new(); evs.len()]; }
            for (k, e) in evs.into_iter().enumerate() {
                let s = e.to_string();
                if sent[k] == s { continue; }
                sent[k] = s;
                moved_at = std::time::Instant::now();
                if tx.send(e).is_err() { return; }
            }
            if !crate::hypr::FOLLOW.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(50)); }
        }
    });
    std::thread::spawn(move || loop {
        if let Some(mut s) = socket().and_then(|p| UnixStream::connect(p).ok()) {
            if s.write_all(&frame(SUBSCRIBE, br#"["workspace","window","input","output"]"#)).is_ok() {
                while read_one(&mut s).is_some() {
                    let (m, c) = &*poke;
                    *m.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    c.notify_one();
                }
            }
        }
        *TREE_NOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// a name as sway's commands take it, quoted
fn quoted(s: &str) -> String { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) }

/// to a workspace, by the id the bar has (sway's node id)
pub fn focus_workspace(id: u64) {
    std::thread::spawn(move || {
        let Some(w) = ask(WORKSPACES, "") else { return };
        if let Some(name) = w.as_array().into_iter().flatten().find(|x| x["id"].as_u64() == Some(id)).and_then(|x| x["name"].as_str()) {
            let _ = ask(RUN, &format!("workspace --no-auto-back-and-forth {}", quoted(name)));
        }
    });
}

/// to a workspace by its number, there or not yet
pub fn focus_number(n: u64) { run(format!("workspace --no-auto-back-and-forth number {n}")); }

pub fn focus_window(id: u64) { if id > 0 { run(format!("[con_id={id}] focus")); } }

pub fn close_window(id: u64) { if id > 0 { run(format!("[con_id={id}] kill")); } }

/// a window's state: (put away in the scratchpad, focused, floating)
pub fn window_state(id: u64) -> Option<(bool, bool, bool)> {
    let t = tree()?;
    let mut l = Vec::new();
    walk(&t, None, None, &mut l);
    l.iter().find(|(n, ..)| n["id"].as_u64() == Some(id)).map(|(n, ws, _)| (ws.is_none(), n["focused"] == true, n["type"] == "floating_con"))
}
/// every window's name for a picture of it alone (`grim -T`: sway 1.11 says it in its tree)
pub fn window_idents() -> std::collections::HashMap<u64, String> {
    let Some(t) = tree() else { return Default::default() };
    let mut l = Vec::new();
    walk(&t, None, None, &mut l);
    l.iter().filter_map(|(n, ..)| Some((n["id"].as_u64()?, n["foreign_toplevel_identifier"].as_str().filter(|x| !x.is_empty())?.to_string()))).collect()
}
/// every window's id, and whether it floats
pub fn window_ids() -> Vec<(u64, bool)> {
    let Some(t) = tree() else { return Vec::new() };
    let mut l = Vec::new();
    walk(&t, None, None, &mut l);
    l.iter().filter(|(_, ws, _)| ws.is_some()).filter_map(|(n, ..)| Some((n["id"].as_u64()?, n["type"] == "floating_con"))).collect()
}
/// a command run and waited for
pub fn run_now(cmd: &str) { let _ = ask(RUN, cmd); }

pub fn next_layout() { run("input type:keyboard xkb_switch_layout next".into()); }

pub fn first_layout() { run("input type:keyboard xkb_switch_layout 0".into()); }

/// Desktop mode's Show desktop: an empty workspace of its own on this screen; pressed again,
/// back to the one before
pub fn show_desktop() {
    std::thread::spawn(|| {
        let Some(w) = ask(WORKSPACES, "") else { return };
        let here = w.as_array().into_iter().flatten().find(|x| x["focused"] == true).and_then(|x| x["name"].as_str()).unwrap_or("").to_string();
        let _ = ask(RUN, if here == DESK { "workspace back_and_forth" } else { "workspace --no-auto-back-and-forth \"Desktop\"" });
    });
}
const DESK: &str = "Desktop";

fn all_windows(t: &Value) -> Vec<Value> {
    let mut list = Vec::new();
    walk(t, None, None, &mut list);
    list.into_iter().map(|(n, ..)| n.clone()).collect()
}

/// the focused window's process (game mode's End the focused program)
pub fn focused_pid() -> Option<u64> {
    all_windows(&tree()?).into_iter().find(|w| w["focused"] == true).and_then(|w| w["pid"].as_u64()).filter(|p| *p > 1)
}

/// whether a window on a workspace that shows is fullscreen
pub fn fullscreen_now() -> bool {
    last_tree().is_some_and(|t| { let mut l = Vec::new(); walk(&t, None, None, &mut l); l.iter().any(|(n, ..)| n["fullscreen_mode"].as_u64().is_some_and(|m| m > 0) && n["visible"] == true) })
}

/// the processes of these windows (End task)
pub fn window_pids(ids: &[u64]) -> Vec<(u64, i32)> {
    tree().map(|t| all_windows(&t)).unwrap_or_default().into_iter().filter(|w| w["id"].as_u64().is_some_and(|i| ids.contains(&i))).filter_map(|w| Some((w["id"].as_u64()?, w["pid"].as_i64()? as i32))).collect()
}

/// the windows as (id, app id, title, focused): the launcher's list of them
pub fn windows() -> Vec<(u64, String, String, bool)> {
    tree().map(|t| all_windows(&t)).unwrap_or_default().into_iter().filter_map(|w| {
        let app = w["app_id"].as_str().filter(|a| !a.is_empty()).or(w["window_properties"]["class"].as_str()).unwrap_or("").to_string();
        Some((w["id"].as_u64()?, app, w["name"].as_str().unwrap_or("").to_string(), w["focused"] == true))
    }).collect()
}

/// the keys sway has now, from its config as it read it (the shortcuts list): (keys, command)
pub fn bindings() -> Vec<(String, String)> {
    let Some(v) = ask(9, "") else { return Vec::new() }; // GET_CONFIG
    let text = v["config"].as_str().unwrap_or("");
    let mut vars: Vec<(String, String)> = Vec::new();
    let mut out = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        if let Some(rest) = l.strip_prefix("set ") {
            let mut p = rest.splitn(2, char::is_whitespace);
            if let (Some(k), Some(v)) = (p.next(), p.next()) { if k.starts_with('$') { vars.push((k.to_string(), v.trim().to_string())); } }
            continue;
        }
        let Some(rest) = l.strip_prefix("bindsym ") else { continue };
        let mut words = rest.split_whitespace().skip_while(|w| w.starts_with("--"));
        let Some(keys) = words.next() else { continue };
        let cmd: Vec<&str> = words.collect();
        let mut keys = keys.to_string();
        let mut cmd = cmd.join(" ");
        // (the longest names first: $mod before $m)
        vars.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        for (k, v) in &vars { keys = keys.replace(k.as_str(), v); cmd = cmd.replace(k.as_str(), v); }
        out.push((keys, cmd));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn sways_tree_as_niris_events() {
        let wss = json!([
            { "id": 10, "num": 1, "name": "1", "output": "DP-1", "visible": true, "focused": true },
            { "id": 11, "num": 2, "name": "2: web", "output": "DP-1", "visible": false, "focused": false },
            { "id": 12, "num": -1, "name": "mail", "output": "HDMI-A-1", "visible": true, "focused": false }
        ]);
        let tree = json!({ "type": "root", "nodes": [
            { "type": "output", "name": "__i3", "rect": { "x": 0, "y": 0 }, "nodes": [ { "type": "workspace", "name": "__i3_scratch", "id": 3, "nodes": [],
                "floating_nodes": [ { "type": "floating_con", "id": 40, "pid": 400, "app_id": "pad", "name": "scratch", "rect": { "x": 0, "y": 0, "width": 10, "height": 10 } } ] } ] },
            { "type": "output", "name": "DP-1", "rect": { "x": 1920, "y": 0 }, "nodes": [
                { "type": "workspace", "id": 10, "name": "1", "nodes": [
                    { "type": "con", "id": 20, "layout": "splith", "nodes": [
                        { "type": "con", "id": 21, "pid": 210, "app_id": "kitty", "name": "~", "focused": true, "rect": { "x": 1930, "y": 40, "width": 900, "height": 1000 } },
                        { "type": "con", "id": 22, "pid": 220, "app_id": null, "window_properties": { "class": "Steam" }, "name": "Steam", "rect": { "x": 2840, "y": 40, "width": 900, "height": 1000 } }
                    ] } ],
                  "floating_nodes": [ { "type": "floating_con", "id": 23, "pid": 230, "app_id": "pavucontrol", "name": "Volume", "rect": { "x": 2200, "y": 300, "width": 600, "height": 400 } } ] },
                { "type": "workspace", "id": 11, "name": "2: web", "nodes": [ { "type": "con", "id": 24, "pid": 240, "app_id": "librewolf", "name": "web", "rect": { "x": 1920, "y": 0, "width": 1920, "height": 1080 } } ] }
            ] }
        ] });
        let inputs = json!([ { "type": "pointer" }, { "type": "keyboard", "xkb_layout_names": ["English (US)", "Greek"], "xkb_active_layout_index": 1 } ]);
        let e = super::events(&wss, &tree, &inputs);
        let ws = &e[0]["WorkspacesChanged"]["workspaces"];
        assert_eq!(ws[0]["idx"], 1); assert_eq!(ws[1]["idx"], 2); assert_eq!(ws[2]["idx"], 102);
        assert_eq!(ws[0]["is_focused"], true); assert_eq!(ws[2]["is_active"], true);
        let w = e[1]["WindowsChanged"]["windows"].as_array().unwrap();
        let ids: Vec<u64> = w.iter().map(|x| x["id"].as_u64().unwrap()).collect();
        assert_eq!(ids, vec![40, 21, 22, 23, 24]);
        assert_eq!(w[0]["workspace_id"], serde_json::Value::Null);
        assert_eq!(w[1]["layout"]["tile_pos_in_workspace_view"], json!([10.0, 40.0]));
        assert_eq!(w[2]["app_id"], "Steam");
        assert_eq!(w[3]["is_floating"], true);
        assert!(w[4]["layout"].get("tile_pos_in_workspace_view").is_none());
        assert_eq!(e[2]["WindowFocusChanged"]["id"], 21);
        assert_eq!(e[3]["KeyboardLayoutsChanged"]["keyboard_layouts"]["current_idx"], 1);
    }
}

#[cfg(test)]
mod live_tests {
    #[test]
    fn edid_hdr_block() {
        // (a base block, then a CTA extension: a video block, then an extended HDR one)
        let mut d = vec![0u8; 256];
        d[128] = 0x02; d[129] = 3; d[130] = 4 + 3 + 3;
        d[132] = (2 << 5) | 2; d[133] = 16; d[134] = 31;
        d[135] = (7 << 5) | 2; d[136] = 6; d[137] = 0x05;
        assert!(super::edid_has_hdr(&d));
        d[136] = 5;
        assert!(!super::edid_has_hdr(&d));
        assert!(!super::edid_has_hdr(&d[..128]));
    }

    /// SWAYSOCK=<a test session's socket> cargo test --release -- --ignored --nocapture sway_live
    /// (a nested or headless test sway, never yours)
    #[test]
    #[ignore]
    fn sway_live() {
        if std::env::var_os("SWAYSOCK").is_none() { return; }
        let wait = || std::thread::sleep(std::time::Duration::from_millis(500));
        let focused_ws = || super::ask(super::WORKSPACES, "").unwrap().as_array().unwrap().iter().find(|w| w["focused"] == true).map(|w| (w["id"].as_u64().unwrap(), w["name"].as_str().unwrap().to_string())).unwrap();
        let ws = super::ask(super::WORKSPACES, "").unwrap();
        let one = ws.as_array().unwrap().iter().find(|w| w["name"] == "1").and_then(|w| w["id"].as_u64()).unwrap();
        super::focus_workspace(one); wait();
        assert_eq!(focused_ws().1, "1");
        // (Show desktop: an empty workspace, then back)
        super::show_desktop(); wait();
        assert_eq!(focused_ws().1, "Desktop");
        super::show_desktop(); wait();
        assert_eq!(focused_ws().1, "1");
        // (layouts: us,gr → next is 1, first is 0)
        let idx = || super::ask(super::INPUTS, "").unwrap().as_array().unwrap().iter().find(|i| i["type"] == "keyboard").and_then(|k| k["xkb_active_layout_index"].as_u64());
        if idx().is_some() {
            super::next_layout(); wait(); assert_eq!(idx(), Some(1));
            super::first_layout(); wait(); assert_eq!(idx(), Some(0));
        } else { eprintln!("no keyboard in this sway: layouts not tried"); }
        let wins = super::windows(); eprintln!("windows: {wins:?}");
        let other = wins.iter().find(|w| !w.3).expect("two windows open").0;
        super::focus_window(other); wait();
        assert!(super::windows().iter().any(|w| w.0 == other && w.3));
        assert_eq!(super::focused_pid().map(|p| p as i32), super::window_pids(&[other]).first().map(|x| x.1));
        assert!(!super::fullscreen_now());
        super::close_window(other); wait();
        assert!(!super::windows().iter().any(|w| w.0 == other));
    }
}
