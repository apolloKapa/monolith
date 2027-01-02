//! DriftWM: an endless canvas, the screen a camera over it. Its IPC socket
//! ($XDG_RUNTIME_DIR/driftwm/ipc-$WAYLAND_DISPLAY.sock, or DRIFTWM_SOCKET) answers one JSON request
//! per line and streams its whole state on `"Subscribe"`. As for mango and Hyprland, a fresh look
//! goes out as niri's events would, so the rest of the shell doesn't care which it's on.
//!
//! It has no workspaces: its bookmarks (named places on the canvas, 1-4 at the corners unless your
//! config says otherwise) stand in for them, as DriftWM itself does for bars (ext-workspace). A
//! screen's workspace is the bookmark DriftWM calls active there, else the one nearest its view, so
//! one always shows lit. A window in view belongs to its screen's; one out of view to the bookmark
//! nearest it. Workspace ids are the screen's place in the list times 100 plus the bookmark's.
//! DriftWM's window ids start at 0: here they're one more, so 0 never names a window.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::{json, Value};

fn socket() -> Option<String> {
    if let Some(s) = std::env::var("DRIFTWM_SOCKET").ok().filter(|s| !s.is_empty()) { return Some(s); }
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let wd = std::env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.is_empty())?;
    // (WAYLAND_DISPLAY can be a whole path: the socket is named after its last part then)
    let name = wd.rsplit('/').next().unwrap_or(&wd).to_string();
    Some(format!("{rt}/driftwm/ipc-{name}.sock"))
}

/// DriftWM's own shortcuts off while the answer is kept (scripts/drift_conf.py hold): dropped, or the
/// shell gone, they're back
pub fn hold() -> Option<std::process::ChildStdin> {
    let d = crate::makepal::shell_dir()?;
    let mut c = std::process::Command::new("python3").arg(d.join("scripts/drift_conf.py")).arg("hold")
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let held = c.stdin.take();
    crate::reap::bg(Ok(c));
    held
}

/// whether the shell is running on DriftWM (it says so in XDG_CURRENT_DESKTOP, and its socket is there)
pub fn here() -> bool {
    static HERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HERE.get_or_init(|| {
        let named = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("driftwm")));
        (named || std::env::var_os("DRIFTWM_SOCKET").is_some()) && socket().is_some_and(|s| std::path::Path::new(&s).exists())
    })
}

/// one request, its answer's `Ok` part (None: no answer, or an `Err`)
fn ask(req: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(socket()?).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    s.write_all(format!("{req}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() && v.get("Err").is_some() { eprintln!("driftwm {req}: {v}"); }
    v.get("Ok").cloned()
}

/// a request on a thread (actions, focus, close: nothing waits for them)
fn send(req: Value) { std::thread::spawn(move || { let _ = ask(&req); }); }

/// one of DriftWM's actions, as its keybindings name them (`go-to-bookmark 2`, `switch-layout next`)
pub fn action(a: &str) { send(json!({ "Action": a })); }

fn state() -> Option<Value> { ask(&json!("State")).map(|v| v["State"].clone()) }

/// the bookmarks, in order: numbers by their value first (1, 2, … 10), then names
fn bookmarks() -> Vec<(String, [f64; 2])> {
    let v = ask(&json!({ "Bookmark": {} })).unwrap_or(Value::Null);
    let mut l: Vec<(String, [f64; 2])> = v["Bookmarks"].as_object().into_iter().flatten().filter_map(|(k, p)| {
        Some((k.clone(), [p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
    }).collect();
    l.sort_by(|a, b| order_key(&a.0).cmp(&order_key(&b.0)));
    l
}

/// where the workspace of this number is on the canvas: its bookmark
pub fn place_of(n: u64) -> Option<[f64; 2]> { bookmarks().get((n as usize).wrapping_sub(1)).map(|b| b.1) }

fn order_key(n: &str) -> (u8, u64, String) { match n.parse::<u64>() { Ok(k) => (0, k, String::new()), Err(_) => (1, 0, n.to_lowercase()) } }

fn ws_id(screen: usize, mark: usize) -> u64 { (screen as u64 + 1) * 100 + mark as u64 + 1 }

fn pair(v: &Value) -> Option<[f64; 2]> { Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?]) }

fn nearest(marks: &[(String, [f64; 2])], p: [f64; 2]) -> Option<usize> {
    marks.iter().enumerate().min_by(|a, b| {
        let d = |q: [f64; 2]| (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        d(a.1 .1).total_cmp(&d(b.1 .1))
    }).map(|x| x.0)
}

/// a screen as DriftWM tells it: name, view's centre on the canvas (Y up), zoom, logical size
struct Screen { name: String, camera: [f64; 2], zoom: f64, size: [f64; 2], active: bool, mark: Option<usize> }

/// DriftWM's state, as niri's events
fn events(st: &Value, marks: &[(String, [f64; 2])]) -> Vec<Value> {
    let mut screens: Vec<Screen> = st["outputs"].as_array().into_iter().flatten().map(|o| {
        let camera = pair(&o["camera"]).unwrap_or([0.0, 0.0]);
        let named = o["active_bookmark"].as_str().and_then(|n| marks.iter().position(|m| m.0 == n));
        Screen { name: o["name"].as_str().unwrap_or("").to_string(), camera, zoom: o["zoom"].as_f64().unwrap_or(1.0).max(0.01),
                 size: pair(&o["size"]).unwrap_or([0.0, 0.0]), active: o["active"].as_bool() == Some(true), mark: named.or_else(|| nearest(marks, camera)) }
    }).collect();
    // (the ids are made from the screens' places: a steady order)
    screens.sort_by(|a, b| a.name.cmp(&b.name));
    let mut workspaces = Vec::new();
    for (i, s) in screens.iter().enumerate() {
        for (k, _) in marks.iter().enumerate() {
            let on = s.mark == Some(k);
            workspaces.push(json!({ "id": ws_id(i, k), "idx": k + 1, "name": marks[k].0, "output": s.name, "is_active": on, "is_focused": on && s.active }));
        }
    }
    let focused_screen = screens.iter().position(|s| s.active).unwrap_or(0);
    let mut focus = Value::Null;
    let mut windows = Vec::new();
    // (the canvas's windows; then those on a screen of their own: fullscreen, pinned)
    for w in st["windows"].as_array().into_iter().flatten() {
        let Some(id) = w["id"].as_u64() else { continue };
        if w["suspended"].as_bool() == Some(true) || w["is_widget"].as_bool() == Some(true) { continue; }
        let (Some(p), Some(sz)) = (pair(&w["position"]), pair(&w["size"])) else { continue };
        let f = w["is_focused"].as_bool() == Some(true);
        if f { focus = json!(id + 1); }
        // (where it is on each screen's view: the first that shows any of it)
        let on = |s: &Screen| {
            let x = (p[0] - sz[0] / 2.0 - s.camera[0]) * s.zoom + s.size[0] / 2.0;
            let y = (s.camera[1] - (p[1] + sz[1] / 2.0)) * s.zoom + s.size[1] / 2.0;
            let (w, h) = (sz[0] * s.zoom, sz[1] * s.zoom);
            (x < s.size[0] && y < s.size[1] && x + w > 0.0 && y + h > 0.0).then_some([x, y, w, h])
        };
        let seen = screens.iter().enumerate().find_map(|(i, s)| on(s).map(|r| (i, r)));
        let (ws, layout) = match seen {
            Some((i, r)) => (screens[i].mark.map(|k| ws_id(i, k)), json!({ "tile_pos_in_workspace_view": [r[0], r[1]], "tile_size": [r[2], r[3]] })),
            None => (nearest(marks, p).map(|k| ws_id(focused_screen, k)), json!({ "tile_size": [sz[0], sz[1]] })),
        };
        windows.push(json!({ "id": id + 1, "title": w["title"], "app_id": w["app_id"], "workspace_id": ws, "is_focused": f, "layout": layout,
                             "is_floating": true, "focus_history": if f { 0 } else { 1 }, "pid": w["pid"] }));
    }
    for (list, whole) in [("fullscreen", true), ("pinned", false)] {
        for w in st[list].as_array().into_iter().flatten() {
            let Some(id) = w["id"].as_u64() else { continue };
            if windows.iter().any(|x| x["id"].as_u64() == Some(id + 1)) { continue; }
            let i = w["output"].as_str().and_then(|n| screens.iter().position(|s| s.name == n)).unwrap_or(focused_screen);
            let Some(s) = screens.get(i) else { continue };
            let r = if whole { [0.0, 0.0, s.size[0], s.size[1]] } else {
                // (a pinned window: its place from the screen's middle, Y up, as DriftWM's rules have it)
                let (p, sz) = (pair(&w["position"]).unwrap_or([0.0, 0.0]), pair(&w["size"]).unwrap_or([0.0, 0.0]));
                [s.size[0] / 2.0 + p[0] - sz[0] / 2.0, s.size[1] / 2.0 - p[1] - sz[1] / 2.0, sz[0], sz[1]]
            };
            windows.push(json!({ "id": id + 1, "title": w["title"], "app_id": w["app_id"], "workspace_id": s.mark.map(|k| ws_id(i, k)), "is_focused": false,
                                 "layout": { "tile_pos_in_workspace_view": [r[0], r[1]], "tile_size": [r[2], r[3]] }, "is_floating": !whole, "focus_history": 1, "pid": w["pid"] }));
        }
    }
    let layout = st["layout"].as_str().filter(|l| !l.is_empty()).or(st["layout_short"].as_str()).unwrap_or("").to_string();
    vec![
        json!({ "WorkspacesChanged": { "workspaces": workspaces } }),
        json!({ "WindowsChanged": { "windows": windows } }),
        json!({ "WindowFocusChanged": { "id": focus } }),
        json!({ "KeyboardLayoutsChanged": { "keyboard_layouts": { "names": [layout], "current_idx": 0 } } }),
    ]
}

/// the newest state seen (by the stream), for the questions below: no socket round trip for each
static LAST: Mutex<Option<Value>> = Mutex::new(None);

fn last_state() -> Option<Value> {
    if let Some(v) = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone() { return Some(v); }
    state()
}

pub fn listen(tx: Sender<Value>) {
    // (the stream sends a whole state at every change, a frame's worth while the canvas pans: the
    // newest is kept, and looked at no more than every 60 ms; each event goes out only when it's
    // different from the last of its kind)
    let newest: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let n = newest.clone();
    std::thread::spawn(move || {
        let mut sent: Vec<String> = Vec::new();
        let mut marks: (Vec<(String, [f64; 2])>, std::time::Instant) = (bookmarks(), std::time::Instant::now());
        loop {
            let st = n.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(st) = st {
                // (bookmarks change only by hand: asked again every 2 s at most)
                if marks.1.elapsed() > Duration::from_secs(2) || marks.0.is_empty() { marks = (bookmarks(), std::time::Instant::now()); }
                let evs = events(&st, &marks.0);
                if sent.len() != evs.len() { sent = vec![String::new(); evs.len()]; }
                for (k, e) in evs.into_iter().enumerate() {
                    let s = e.to_string();
                    if sent[k] == s { continue; }
                    sent[k] = s;
                    if tx.send(e).is_err() { return; }
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    });
    std::thread::spawn(move || loop {
        if let Some(mut s) = socket().and_then(|p| UnixStream::connect(p).ok()) {
            if s.write_all(b"\"Subscribe\"\n").is_ok() {
                for line in BufReader::new(s).lines() {
                    let Ok(line) = line else { break };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    // (the first line is the answer to the asking; then {"State": …} each time)
                    let Some(st) = v.get("State").cloned() else { continue };
                    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(st.clone());
                    *newest.lock().unwrap_or_else(|e| e.into_inner()) = Some(st);
                }
            }
        }
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// to a workspace: its bookmark
pub fn focus_workspace(id: u64) {
    std::thread::spawn(move || {
        let k = (id % 100) as usize;
        if let Some((name, _)) = bookmarks().get(k.wrapping_sub(1)) { let _ = ask(&json!({ "Action": format!("go-to-bookmark {name}") })); }
    });
}

/// to a window (the view goes to it)
pub fn focus_window(id: u64) { if id > 0 { send(json!({ "Focus": id - 1 })); } }

/// a window closed (asked to, as its own close button does)
pub fn close_window(id: u64) { if id > 0 { send(json!({ "Close": id - 1 })); } }

/// how solid a window there already is (its rules are read as a window opens) (#97)
pub fn window_opacity(id: u64, k: f64) { if id > 0 { send(json!({ "Opacity": { "window": id - 1, "value": k } })); } }

pub fn next_layout() { action("switch-layout next"); }

/// Desktop mode's Show desktop: the view moved far off to empty canvas, the wallpaper all that
/// shows; pressed again (the view not moved since), back where it was
pub fn show_desktop() {
    static BACK: Mutex<Option<([f64; 2], [f64; 2])>> = Mutex::new(None);
    std::thread::spawn(|| {
        let mut back = BACK.lock().unwrap_or_else(|e| e.into_inner());
        let now = ask(&json!({ "Camera": null })).and_then(|v| Some([v["Camera"]["x"].as_f64()?, v["Camera"]["y"].as_f64()?]));
        if let (Some((was, away)), Some(n)) = (*back, now) {
            if (n[0] - away[0]).abs() < 2.0 && (n[1] - away[1]).abs() < 2.0 {
                let _ = ask(&json!({ "Camera": was }));
                *back = None;
                return;
            }
        }
        let Some(n) = now else { return };
        let away = [n[0] + 1.0e6, n[1] + 1.0e6];
        if ask(&json!({ "Camera": away })).is_some() { *back = Some((n, away)); }
    });
}

/// the focused window's process (game mode's End the focused program)
pub fn focused_pid() -> Option<u64> {
    let st = state()?;
    st["windows"].as_array()?.iter().find(|w| w["is_focused"].as_bool() == Some(true)).and_then(|w| w["pid"].as_u64()).filter(|p| *p > 1)
}

/// whether a window is fullscreen now
pub fn fullscreen_now() -> bool { last_state().is_some_and(|s| s["fullscreen"].as_array().is_some_and(|a| !a.is_empty())) }

/// the processes of these windows (End task)
pub fn window_pids(ids: &[u64]) -> Vec<(u64, i32)> {
    let Some(st) = state() else { return Vec::new() };
    ["windows", "fullscreen", "pinned"].iter().flat_map(|l| st[*l].as_array().cloned().unwrap_or_default())
        .filter(|w| w["id"].as_u64().is_some_and(|i| ids.contains(&(i + 1)))).filter_map(|w| Some((w["id"].as_u64()? + 1, w["pid"].as_i64()? as i32))).collect()
}

/// the windows as (id, app id, title, focused): the launcher's list of them
pub fn windows() -> Vec<(u64, String, String, bool)> {
    let Some(st) = state() else { return Vec::new() };
    let mut out: Vec<(u64, String, String, bool)> = Vec::new();
    for l in ["windows", "fullscreen", "pinned"] {
        for w in st[l].as_array().into_iter().flatten() {
            let Some(id) = w["id"].as_u64() else { continue };
            if w["suspended"].as_bool() == Some(true) || w["is_widget"].as_bool() == Some(true) || out.iter().any(|o| o.0 == id + 1) { continue; }
            out.push((id + 1, w["app_id"].as_str().unwrap_or("").to_string(), w["title"].as_str().unwrap_or("").to_string(), w["is_focused"].as_bool() == Some(true)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn bookmarks_are_workspaces_and_windows_land_on_them() {
        let marks = vec![("1".to_string(), [-1750.0, 1750.0]), ("2".to_string(), [1750.0, 1750.0]), ("10".to_string(), [0.0, -5000.0])];
        let mut sorted = marks.clone();
        sorted.sort_by(|a, b| super::order_key(&a.0).cmp(&super::order_key(&b.0)));
        assert_eq!(sorted.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["1", "2", "10"]);
        let st = json!({
            "outputs": [{ "name": "DP-1", "camera": [1700.0, 1700.0], "zoom": 1.0, "size": [1920, 1080], "active": true, "active_bookmark": null }],
            "windows": [
                { "id": 0, "app_id": "kitty", "title": "a", "position": [1750, 1750], "size": [800, 600], "is_focused": true, "pid": 42 },
                { "id": 3, "app_id": "foot", "title": "b", "position": [-1700, 1800], "size": [400, 300], "is_focused": false, "pid": 43 }
            ],
            "fullscreen": [], "pinned": [], "layout": "English (US)", "layout_short": "us"
        });
        let ev = super::events(&st, &marks);
        let ws = ev[0]["WorkspacesChanged"]["workspaces"].as_array().unwrap();
        assert_eq!(ws.len(), 3);
        // (no bookmark named active: the nearest to the view, 2)
        assert_eq!(ws.iter().find(|w| w["is_active"] == true).unwrap()["id"], 102);
        let wins = ev[1]["WindowsChanged"]["windows"].as_array().unwrap();
        // (ids one more than DriftWM's; the one in view on the screen's workspace, with its box there)
        assert_eq!(wins[0]["id"], 1);
        assert_eq!(wins[0]["workspace_id"], 102);
        assert_eq!(wins[0]["layout"]["tile_pos_in_workspace_view"], json!([610.0, 190.0]));
        // (the other, out of view: the bookmark nearest it)
        assert_eq!(wins[1]["id"], 4);
        assert_eq!(wins[1]["workspace_id"], 101);
        assert_eq!(ev[2]["WindowFocusChanged"]["id"], 1);
        assert_eq!(ev[3]["KeyboardLayoutsChanged"]["keyboard_layouts"]["names"][0], "English (US)");
    }
}

#[cfg(test)]
mod live_tests {
    /// DRIFTWM_SOCKET=<a test session's socket> cargo test --release -- --ignored --nocapture drift_live:
    /// the commands the shell sends, against a running DriftWM (never one of yours: a nested test one)
    #[test]
    #[ignore]
    fn drift_live() {
        if std::env::var_os("DRIFTWM_SOCKET").is_none() { return; }
        let cam = || super::ask(&serde_json::json!({ "Camera": null })).map(|v| (v["Camera"]["x"].as_f64().unwrap_or(0.0), v["Camera"]["y"].as_f64().unwrap_or(0.0)));
        let wait = || std::thread::sleep(std::time::Duration::from_millis(900));
        super::focus_workspace(101); wait();
        let a = cam().unwrap(); eprintln!("bookmark 1: {a:?}");
        assert!((a.0 + 1750.0).abs() < 60.0 && (a.1 - 1750.0).abs() < 60.0);
        super::focus_workspace(103); wait();
        let b = cam().unwrap(); eprintln!("bookmark 3: {b:?}");
        assert!((b.0 - 1750.0).abs() < 60.0 && (b.1 + 1750.0).abs() < 60.0);
        // (Show desktop: far away, then back)
        super::show_desktop(); wait();
        let c = cam().unwrap(); eprintln!("desktop: {c:?}");
        assert!(c.0 > 100000.0);
        super::show_desktop(); wait();
        let d = cam().unwrap(); eprintln!("back: {d:?}");
        assert!((d.0 - b.0).abs() < 2.0 && (d.1 - b.1).abs() < 2.0);
        // (a window focused: the view goes to it; then closed)
        let wins = super::windows(); eprintln!("windows: {wins:?}");
        let (id, ..) = wins.first().cloned().expect("a window open");
        super::focus_window(id); wait();
        assert!(super::state().unwrap()["windows"].as_array().unwrap().iter().any(|w| w["id"].as_u64() == Some(id - 1) && w["is_focused"] == true));
        assert!(!super::window_pids(&[id]).is_empty());
        assert_eq!(super::focused_pid().map(|p| p as i32), super::window_pids(&[id]).first().map(|x| x.1));
        super::close_window(id); wait();
        assert!(!super::windows().iter().any(|w| w.0 == id));
        eprintln!("fullscreen now: {}", super::fullscreen_now());
    }
}
