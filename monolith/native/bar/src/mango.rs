//! mango (mangowm): its IPC socket (MANGO_INSTANCE_SIGNATURE, the path itself) says what it has as
//! JSON, and streams it again when it changes (`watch`). As for Hyprland (hypr.rs), a fresh look at
//! its screens, tags and windows goes out as niri's events would, so the rest of the shell doesn't
//! care which it's on. mango's tags are each screen's own (1-9): a workspace here is a screen's
//! tag, its id the screen's place in the list times 100 plus the tag.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::{json, Value};

fn socket() -> Option<String> { std::env::var("MANGO_INSTANCE_SIGNATURE").ok().filter(|s| !s.is_empty()) }

/// whether the shell is running on mango
pub fn here() -> bool { socket().is_some() }

fn connect(cmd: &str) -> Option<UnixStream> {
    let mut s = UnixStream::connect(socket()?).ok()?;
    s.write_all(format!("{cmd}\n").as_bytes()).ok()?;
    Some(s)
}

/// one request, its whole answer
fn ask(cmd: &str) -> Option<String> {
    let mut s = connect(cmd)?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn ask_json(cmd: &str) -> Option<Value> { serde_json::from_str(ask(cmd)?.trim()).ok() }

/// a dispatcher run (`killclient`, `view,3`…), on the window `client` when given
fn dispatch(what: String, client: Option<u64>) {
    std::thread::spawn(move || {
        let cmd = match client { Some(id) => format!("dispatch {what} client,{id}"), None => format!("dispatch {what}") };
        let r = ask(&cmd);
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("mango {cmd}: {r:?}"); }
    });
}

/// the screens, in a steady order (by name: the ids built from it stay the same)
pub fn monitors() -> Option<Vec<Value>> {
    let v = ask_json("get all-monitors")?;
    let mut l = v["monitors"].as_array().cloned().unwrap_or_default();
    l.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Some(l)
}

fn ws_id(mon: usize, tag: u64) -> u64 { (mon as u64 + 1) * 100 + tag }

/// what mango has now, as niri's events
fn look() -> Option<Vec<Value>> {
    let mons = monitors()?;
    let clients = ask_json("get all-clients")?;
    let mut workspaces = Vec::new();
    for (i, m) in mons.iter().enumerate() {
        let out = m["name"].as_str().unwrap_or("");
        let focused_mon = m["active"].as_bool() == Some(true);
        // (more than one tag can be seen at once: the first is the one the bar shows)
        let shown = m["active_tags"].as_array().and_then(|a| a.first()).and_then(|t| t.as_u64());
        for t in m["tags"].as_array().into_iter().flatten() {
            let Some(idx) = t["index"].as_u64() else { continue };
            let act = shown == Some(idx);
            workspaces.push(json!({ "id": ws_id(i, idx), "idx": idx, "output": out, "is_active": act, "is_focused": act && focused_mon }));
        }
    }
    let mut focus = Value::Null;
    // (minimised ones too, on no workspace: Desktop mode's taskbar keeps them, a click brings one back)
    let windows: Vec<Value> = clients["clients"].as_array().into_iter().flatten().map(|c| {
        let min = c["is_minimized"].as_bool() == Some(true);
        let id = c["id"].as_u64().unwrap_or(0);
        let f = c["is_focused"].as_bool() == Some(true);
        if f { focus = json!(id); }
        let mi = mons.iter().position(|m| m["name"] == c["monitor"]).unwrap_or(0);
        let mon = mons.get(mi);
        let (mx, my) = mon.map_or((0.0, 0.0), |m| (m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0)));
        let tag = c["tags"].as_array().and_then(|a| a.first()).and_then(|t| t.as_u64()).unwrap_or(1);
        let at = (c["x"].as_f64().unwrap_or(0.0) - mx, c["y"].as_f64().unwrap_or(0.0) - my);
        let layout = if min { json!({ "tile_size": [c["width"], c["height"]] }) } else { json!({ "tile_pos_in_workspace_view": [at.0, at.1], "tile_size": [c["width"], c["height"]] }) };
        json!({ "id": id, "title": c["title"], "workspace_id": if min { Value::Null } else { json!(ws_id(mi, tag)) }, "is_focused": f, "app_id": c["appid"], "layout": layout,
                "is_floating": c["is_floating"], "focus_history": if f { 0 } else { 1 } })
    }).collect();
    let layout = ask_json("get keyboardlayout").and_then(|v| v["layout"].as_str().map(String::from)).unwrap_or_default();
    Some(vec![
        json!({ "WorkspacesChanged": { "workspaces": workspaces } }),
        json!({ "WindowsChanged": { "windows": windows } }),
        json!({ "WindowFocusChanged": { "id": focus } }),
        json!({ "KeyboardLayoutsChanged": { "keyboard_layouts": { "names": [layout], "current_idx": 0 } } }),
    ])
}

pub fn listen(tx: Sender<Value>) {
    let dirty = Arc::new(AtomicBool::new(true));
    // (changes come in bursts: one fresh look at most every 40 ms)
    let d = dirty.clone();
    std::thread::spawn(move || {
        // (windows framed: where they are is asked for again and again. mango says nothing of a
        // window resized or dragged, and its frame stayed as big as the window had been)
        let mut last = Value::Null;
        let mut moved_at = std::time::Instant::now();
        loop {
            let follow = crate::hypr::FOLLOW.load(Ordering::Relaxed);
            let mut due = d.swap(false, Ordering::Relaxed);
            if due { moved_at = std::time::Instant::now(); }
            else if follow {
                if let Some(c) = ask_json("get all-clients") { if c != last { last = c; due = true; moved_at = std::time::Instant::now(); } }
            }
            if due {
                if let Some(evs) = look() { for e in evs { if tx.send(e).is_err() { return; } } }
            }
            std::thread::sleep(if follow { crate::hypr::follow_pause(moved_at.elapsed()) } else { Duration::from_millis(40) });
        }
    });
    // (each stream says something changed: screens and their tags, windows, the keyboard layout)
    for what in ["watch all-monitors", "watch all-clients", "watch keyboardlayout"] {
        let dirty = dirty.clone();
        std::thread::spawn(move || loop {
            if let Some(s) = connect(what) {
                for line in BufReader::new(s).lines() {
                    if line.is_err() { break; }
                    dirty.store(true, Ordering::Relaxed);
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        });
    }
}

/// to a workspace (a screen's tag)
pub fn focus_workspace(id: u64) {
    std::thread::spawn(move || {
        let (mon, tag) = ((id / 100) as usize, id % 100);
        let name = monitors().and_then(|l| l.get(mon.wrapping_sub(1)).and_then(|m| m["name"].as_str().map(String::from)));
        match name {
            Some(n) => dispatch(format!("viewcrossmon,{tag},{n}"), None),
            None => dispatch(format!("view,{tag}"), None),
        }
    });
}

/// to a window (its tag shown, it focused)
pub fn focus_window(id: u64) { dispatch("focusid".into(), Some(id)); }

/// a window closed (asked to, as its own close button does)
pub fn close_window(id: u64) { dispatch("killclient".into(), Some(id)); }

/// every window as mango tells it (all-clients)
pub fn clients() -> Vec<Value> { ask_json("get all-clients").and_then(|v| v["clients"].as_array().cloned()).unwrap_or_default() }

/// a dispatcher on a window, waited for (Desktop mode does several in order)
pub fn dispatch_now(what: &str, id: u64) { let _ = ask(&format!("dispatch {what} client,{id}")); }

/// the screens off (idle) or on again
pub fn screens(on: bool) {
    std::thread::spawn(move || {
        for m in monitors().unwrap_or_default() {
            if let Some(n) = m["name"].as_str() { let _ = ask(&format!("dispatch {},{n}", if on { "wakeup_monitor" } else { "sleep_monitor" })); }
        }
    });
}

/// Desktop mode's Show desktop: the windows on screen now minimised; pressed again (none shown
/// since), those brought back, the one that was focused last so it's on top
pub fn show_desktop() {
    use std::sync::Mutex;
    static HIDDEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    std::thread::spawn(|| {
        let clients = ask_json("get all-clients").and_then(|v| v["clients"].as_array().cloned()).unwrap_or_default();
        let shown: Vec<&Value> = clients.iter().filter(|c| c["is_visible"].as_bool() == Some(true) && c["is_minimized"].as_bool() != Some(true)).collect();
        let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        if shown.is_empty() {
            let back: Vec<u64> = std::mem::take(&mut *hidden);
            for id in back.iter().rev() {
                if let Some(c) = clients.iter().find(|c| c["id"].as_u64() == Some(*id) && c["is_minimized"].as_bool() == Some(true)) {
                    crate::wlrtop::set_minimized(c["appid"].as_str().unwrap_or(""), c["title"].as_str().unwrap_or(""), false);
                }
                let _ = ask(&format!("dispatch focusid client,{id}"));
            }
            return;
        }
        // (the focused one last: brought back last, on top)
        let mut ids: Vec<(bool, u64)> = shown.iter().filter_map(|c| Some((c["is_focused"].as_bool() == Some(true), c["id"].as_u64()?))).collect();
        ids.sort_by_key(|x| !x.0);
        *hidden = ids.iter().map(|x| x.1).collect();
        // (mango minimises only as a taskbar asks it to, over Wayland)
        for (_, id) in &ids {
            if let Some(c) = clients.iter().find(|c| c["id"].as_u64() == Some(*id)) { crate::wlrtop::set_minimized(c["appid"].as_str().unwrap_or(""), c["title"].as_str().unwrap_or(""), true); }
        }
    });
}

/// the next keyboard layout
/// an option set in the running mango (nothing written: a slider being dragged)
pub fn setoption(key: &str, value: &str) { dispatch(format!("setoption,{key},{value}"), None); }

pub fn next_layout() { dispatch("switch_keyboard_layout".into(), None); }

/// the focused window's process (game mode's End the focused program)
pub fn focused_pid() -> Option<u64> { ask_json("get focusing-client")?["pid"].as_u64().filter(|p| *p > 1) }

/// whether the focused window is fullscreen
pub fn fullscreen_now() -> bool { ask_json("get focusing-client").is_some_and(|c| c["is_fullscreen"].as_bool() == Some(true)) }

/// the processes of these windows (End task)
pub fn window_pids(ids: &[u64]) -> Vec<(u64, i32)> {
    ask_json("get all-clients").and_then(|v| v["clients"].as_array().cloned()).unwrap_or_default().iter()
        .filter(|c| c["id"].as_u64().is_some_and(|i| ids.contains(&i))).filter_map(|c| Some((c["id"].as_u64()?, c["pid"].as_i64()? as i32))).collect()
}

/// the windows as (id, app id, title, focused): the launcher's list of them
pub fn windows() -> Vec<(u64, String, String, bool)> {
    ask_json("get all-clients").and_then(|v| v["clients"].as_array().cloned()).unwrap_or_default().iter().map(|c| (
        c["id"].as_u64().unwrap_or(0), c["appid"].as_str().unwrap_or("").to_string(), c["title"].as_str().unwrap_or("").to_string(), c["is_focused"].as_bool() == Some(true),
    )).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_ids() {
        assert_eq!(super::ws_id(0, 3), 103);
        assert_eq!(super::ws_id(1, 9), 209);
    }
}
