//! Hyprland: its event socket says something changed; a fresh look at its workspaces, monitors and
//! windows then goes out as niri's events would (niri::State reads both), so the rest of the
//! shell doesn't care which it's on. Workspaces switched through its command socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::{json, Value};

fn dir() -> Option<String> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    Some(format!("{rt}/hypr/{sig}"))
}

pub fn here() -> bool { dir().is_some() }

/// one request to Hyprland's command socket, its answer
pub(crate) fn ask(cmd: &str) -> Option<String> {
    let mut s = UnixStream::connect(format!("{}/.socket.sock", dir()?)).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

/// where the pointer is, in the layout's logical pixels (also while a button is held: Hyprland
/// stops telling a layer surface held from its own edge on)
pub fn cursor_pos() -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(&ask("j/cursorpos")?).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}

/// Lua run in Hyprland's config at once (Hyprland 0.57's `hyprctl eval`): an option set live, no
/// reload. False when it said anything but ok (an older Hyprland, a config of the older kind)
pub fn eval(code: &str) -> bool {
    ask(&format!("eval {code}")).is_some_and(|o| o.trim() == "ok")
}

/// Hyprland lets a lock screen that comes back lock again only with this option. Without it, the
/// shell restarted (an update, a crash) while the screen was locked was refused: the screen stayed
/// on Hyprland's "the lockscreen app died" until you logged out from a console, and the shell,
/// refused, lost its connection and was started over and over. Set when the shell starts and
/// after each reload of Hyprland's config (which puts its own value back). Whether it's set
pub fn lock_restore() -> bool {
    if !here() { return true; }
    eval("hl.config({ misc = { allow_session_lock_restore = true } })")
        || ask("keyword misc:allow_session_lock_restore 1").is_some_and(|o| o.trim() == "ok")
}

/// whether Hyprland's session is locked now (None: it didn't say)
pub fn locked() -> Option<bool> {
    let t = ask("j/locked")?;
    if t.contains("true") { Some(true) } else if t.contains("false") { Some(false) } else { None }
}

/// Game mode stripping the shell down: Hyprland's own animations, blur, shadows, dimming and
/// see-through windows off, set live (nothing written); off again: its config read again, which
/// puts back what it says. (A reload while it's on comes back here: see HyprConfigReloaded)
pub fn lean(on: bool) {
    if !here() { return; }
    std::thread::spawn(move || {
        if on {
            if crate::hyprdesk::conf::here() {
                let _ = ask("[[BATCH]]keyword animations:enabled false;keyword decoration:blur:enabled false;keyword decoration:shadow:enabled false;keyword decoration:dim_inactive false;keyword decoration:active_opacity 1.0;keyword decoration:inactive_opacity 1.0;keyword decoration:fullscreen_opacity 1.0");
                return;
            }
            let _ = ask("eval hl.config({ animations = { enabled = false }, decoration = { blur = { enabled = false }, shadow = { enabled = false }, dim_inactive = false, active_opacity = 1.0, inactive_opacity = 1.0, fullscreen_opacity = 1.0 } })");
        } else {
            let _ = ask("reload");
        }
    });
}

/// Window frames making room (winframes.rs): the gaps between windows and round them set live
/// to at least `gin` and `gout` px (each of your own kept where it's wider), nothing written; off
/// again: Hyprland's config read again, which puts back its own. (A reload while they're on comes
/// back here: see HyprConfigReloaded)
pub fn frame_room(on: bool, gin: i64, gout: i64) {
    if !here() { return; }
    std::thread::spawn(move || {
        if !on { let _ = ask("reload"); return; }
        // (a gap is four numbers, "5 5 5 5", or one: the widest of them)
        let now = |name: &str| -> i64 {
            let v: Option<Value> = ask(&format!("j/getoption general:{name}")).and_then(|t| serde_json::from_str(&t).ok());
            v.map_or(0, |v| v["css"].as_str().or(v["custom"].as_str()).map(|c| c.split_whitespace().filter_map(|x| x.parse::<f64>().ok()).fold(0.0f64, f64::max) as i64).or_else(|| v["int"].as_i64()).unwrap_or(0))
        };
        let (i, o) = (now("gaps_in").max(gin), now("gaps_out").max(gout));
        let _ = eval(&format!("hl.config({{ general = {{ gaps_in = {i}, gaps_out = {o} }} }})")) || ask(&format!("[[BATCH]]keyword general:gaps_in {i};keyword general:gaps_out {o}")).is_some();
    });
}

/// the focused window's process (game mode's End the focused program)
pub fn focused_pid() -> Option<u64> {
    let v: Value = serde_json::from_str(&ask("j/activewindow")?).ok()?;
    v["pid"].as_u64().filter(|p| *p > 1)
}

/// One menu turning into another (morph.rs) is drawn on a surface of its own, put over the old
/// menu just as that one goes. Hyprland fades every layer in and out by itself: the journey's
/// surface faded in while the old menu faded out under it, so the whole thing went pale half way
/// and read as one menu fading into the next. That surface is told to appear at once. Said at
/// the start and after each config reload (a reload forgets what was said at runtime); a Hyprland
/// with the older config format doesn't know the request and answers with an error nobody sees
pub fn menu_rules() {
    if !here() { return; }
    std::thread::spawn(|| {
        // (the older config: the one rule for all of the shell's)
        if crate::hyprdesk::conf::here() { let _ = ask(&crate::hyprdesk::conf::layer_no_anim("^monolith-.*$")); return; }
        let _ = ask("eval hl.layer_rule({ name = \"monolith-morph\", match = { namespace = \"^monolith-native-morph$\" }, no_anim = true })");
        // (the bar too: it comes and goes its own way, and Hyprland gliding its surface from the top
        // to the bottom when Desktop mode is switched showed a second taskbar on its way down, its shadow after it)
        let _ = ask("eval hl.layer_rule({ name = \"monolith-bar\", match = { namespace = \"^monolith-native-(taskbar|mini)(-shadow)?$\" }, no_anim = true })");
        // (and every menu: Hyprland glides a layer to its new size and place by itself, stretching
        // its picture on the way. A menu that changes size (the control center going to another
        // tab, a list growing) already glides there itself, so it was seen jumping back and
        // gliding a second time, stretched. All of them come and go their own way)
        // (every surface of the shell's: the quick access bar, the screen dim, the screenshot's
        // preview and pins, Alt+Tab and the goodbye are named outside monolith-native-: Hyprland
        // stretched the quick access bar sideways each time it grew to open a tool or shrank back)
        let _ = ask("eval hl.layer_rule({ name = \"monolith-menus\", match = { namespace = \"^monolith-.*$\" }, no_anim = true })");
    });
}

/// The shell started while an app is fullscreen (a restart, an update): its bar, dock and their
/// shadows stay under that app, as they were. Hyprland lets every top-layer surface that
/// appears while a window is fullscreen show above it (its
/// `layers:allow_new_top_layers_over_existing_fullscreen`, on unless the config says otherwise:
/// made for launchers), and after a restart the bar is such a surface: it sat over the game
/// until the game left fullscreen or the workspace changed. So that option is off while the
/// shell's surfaces appear and back on a few seconds later. A note in the runtime folder says
/// it's owed back, should the shell stop before it gave it back: the next start does. Called
/// before any surface is made
pub fn start_under_fullscreen() {
    if !here() { return; }
    const OPT: &str = "layers:allow_new_top_layers_over_existing_fullscreen";
    let note = std::path::PathBuf::from(format!("{}/monolith-native.toplayers", std::env::var("XDG_RUNTIME_DIR").unwrap_or_default()));
    let set = |on: bool| { let _ = ask(&format!("eval hl.config({{ layers = {{ allow_new_top_layers_over_existing_fullscreen = {on} }} }})")); };
    let owed = note.exists();
    let on = owed || ask(&format!("j/getoption {OPT}")).and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["bool"].as_bool() == Some(true) || v["int"].as_i64() == Some(1));
    // (off by your own config: nothing to do, nothing to give back)
    if !on { return; }
    let full = ask("j/workspaces").and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v.as_array().is_some_and(|l| l.iter().any(|w| w["hasfullscreen"].as_bool() == Some(true))));
    if !full {
        if owed { set(true); let _ = std::fs::remove_file(&note); }
        return;
    }
    let _ = std::fs::write(&note, "");
    set(false);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        set(true);
        let _ = std::fs::remove_file(&note);
    });
}

fn addr(a: &Value) -> u64 { a.as_str().and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0) }

/// what Hyprland has now, as niri's events
fn look() -> Option<Vec<Value>> {
    let ws: Value = serde_json::from_str(&ask("j/workspaces")?).ok()?;
    let mons: Value = serde_json::from_str(&ask("j/monitors")?).ok()?;
    let clients: Value = serde_json::from_str(&ask("j/clients")?).ok()?;
    let mons = mons.as_array().cloned().unwrap_or_default();
    let focused_mon = mons.iter().find(|m| m["focused"].as_bool() == Some(true)).and_then(|m| m["name"].as_str()).map(String::from);
    let active = |out: &str| mons.iter().find(|m| m["name"].as_str() == Some(out)).and_then(|m| m["activeWorkspace"]["id"].as_i64());
    let workspaces: Vec<Value> = ws.as_array().into_iter().flatten()
        // (special workspaces, the scratchpads and minimised windows, have negative ids)
        .filter(|w| w["id"].as_i64().is_some_and(|i| i > 0))
        .map(|w| {
            let id = w["id"].as_i64().unwrap_or(0);
            let out = w["monitor"].as_str().unwrap_or("").to_string();
            let act = active(&out) == Some(id);
            json!({ "id": id, "idx": id, "output": out, "is_active": act, "is_focused": act && focused_mon.as_deref() == Some(out.as_str()) })
        }).collect();
    let mut focus = Value::Null;
    let windows: Vec<Value> = clients.as_array().into_iter().flatten().map(|c| {
        let id = addr(&c["address"]);
        let f = c["focusHistoryID"].as_i64() == Some(0);
        if f { focus = json!(id); }
        // (its box on its monitor, as niri's tile on the workspace's view; scaled monitors count in logical px)
        let mon = mons.iter().find(|m| m["id"] == c["monitor"]);
        let (mx, my) = mon.map_or((0.0, 0.0), |m| (m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0)));
        let at = (c["at"][0].as_f64().unwrap_or(0.0) - mx, c["at"][1].as_f64().unwrap_or(0.0) - my);
        let layout = json!({ "tile_pos_in_workspace_view": [at.0, at.1], "tile_size": c["size"] });
        json!({ "id": id, "title": c["title"], "workspace_id": c["workspace"]["id"], "is_focused": f, "app_id": c["class"], "layout": layout, "is_floating": c["floating"], "focus_history": c["focusHistoryID"] })
    }).collect();
    Some(vec![
        json!({ "WorkspacesChanged": { "workspaces": workspaces } }),
        json!({ "WindowsChanged": { "windows": windows } }),
        json!({ "WindowFocusChanged": { "id": focus } }),
    ])
}

/// the main keyboard as Hyprland has it (j/devices): its layouts' names (the active one's full
/// name, as "English (US)"; the rest as their codes until they've been active once), which is
/// active, and Caps Lock, Num Lock
pub fn keyboard() -> Option<(Vec<String>, usize, bool, bool)> {
    use std::sync::Mutex;
    static NAMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let d: Value = serde_json::from_str(&ask("j/devices")?).ok()?;
    let kbs = d["keyboards"].as_array()?;
    let k = kbs.iter().find(|k| k["main"].as_bool() == Some(true)).or(kbs.first())?;
    let codes: Vec<String> = k["layout"].as_str().unwrap_or("").split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
    let idx = k["active_layout_index"].as_u64().unwrap_or(0) as usize;
    let mut known = NAMES.lock().ok()?;
    if let (Some(code), Some(full)) = (codes.get(idx), k["active_keymap"].as_str()) {
        known.retain(|(c, _)| c != code);
        known.push((code.clone(), full.to_string()));
    }
    let names = codes.iter().map(|c| known.iter().find(|(k, _)| k == c).map_or(c.clone(), |x| x.1.clone())).collect();
    Some((names, idx, k["capsLock"].as_bool().unwrap_or(false), k["numLock"].as_bool().unwrap_or(false)))
}
fn layouts_event() -> Option<Value> {
    let (names, idx, _, _) = keyboard()?;
    Some(json!({ "KeyboardLayoutsChanged": { "keyboard_layouts": { "names": names, "current_idx": idx } } }))
}

/// windows are framed (winframes.rs): looked at all the time, as Hyprland says nothing of a
/// window dragged or resized
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// how long till the next look at the windows for their frames (mango, sway: neither tells of a
/// window being resized): a frame's time while they move, longer once they've been still
pub fn follow_pause(still: Duration) -> Duration { Duration::from_millis(if still < Duration::from_secs(2) { 12 } else if still < Duration::from_secs(10) { 25 } else { 60 }) }

pub fn listen(tx: Sender<Value>) {
    let dirty = Arc::new(AtomicBool::new(true));
    // (events come in bursts: one fresh look at most every 40 ms; while windows are framed, a
    // look every 33 ms, sent only when something in it changed)
    let d = dirty.clone();
    // (a window opened: its app is looked at again a few times. An X11 app may say its class only
    // after its window is there (Spotify), and Hyprland has no event for that (#65))
    let opened = Arc::new(AtomicBool::new(false));
    let fresh = opened.clone();
    let tx2 = tx.clone();
    std::thread::spawn(move || {
        let mut last = String::new();
        let mut last_clients = String::new();
        let mut full_at = std::time::Instant::now();
        // (when the windows last moved: looked at every 6 ms for a while after, every 16 ms (a
        // frame at 60 Hz) when they've been still. 160 asks a second all day, each the whole list
        // of windows made up by Hyprland, for frames round windows nobody was moving)
        let mut moved_at = std::time::Instant::now();
        // (still for 10 s: every 50 ms, a quarter of the asks (#43); a window opening, closing or
        // being focused (Hyprland's events) makes it quick again at once, and a drag is followed
        // within 50 ms of its start)
        let pause = |moved_at: std::time::Instant| { let e = moved_at.elapsed(); Duration::from_millis(if e < Duration::from_secs(2) { 6 } else if e < Duration::from_secs(10) { 16 } else { 50 }) };
        let mut again: Vec<std::time::Instant> = Vec::new();
        loop {
            if fresh.swap(false, Ordering::Relaxed) { let now = std::time::Instant::now(); again = [400, 1500, 5000].map(|ms| now + Duration::from_millis(ms)).to_vec(); }
            let late = again.first().is_some_and(|t| *t <= std::time::Instant::now());
            if late { again.remove(0); }
            let asked = d.swap(false, Ordering::Relaxed) || late;
            if asked { moved_at = std::time::Instant::now(); }
            // (windows framed: only where the windows are, looked at every few ms (one small ask);
            // the whole look when that changed, or now and then. At 33 ms the frames trailed the
            // window as it was dragged or resized)
            if !asked && FOLLOW.load(Ordering::Relaxed) {
                let Some(c) = ask("j/clients") else { std::thread::sleep(Duration::from_millis(40)); continue };
                // (the whole look now and then all the same: every half second while things move,
                // every 2 s when they've been still a while)
                let every = if moved_at.elapsed() < Duration::from_secs(10) { 500 } else { 2000 };
                if c == last_clients && full_at.elapsed() < Duration::from_millis(every) { std::thread::sleep(pause(moved_at)); continue; }
                if c != last_clients { moved_at = std::time::Instant::now(); }
                last_clients = c;
            }
            full_at = std::time::Instant::now();
            if asked || FOLLOW.load(Ordering::Relaxed) {
                if let Some(evs) = look() {
                    let now = serde_json::to_string(&evs).unwrap_or_default();
                    if asked || now != last {
                        last = now;
                        for e in evs { if tx2.send(e).is_err() { return; } }
                    }
                }
            }
            std::thread::sleep(if FOLLOW.load(Ordering::Relaxed) { pause(moved_at) } else { Duration::from_millis(40) });
        }
    });
    // (the keyboard's layouts, as niri tells them: the layout's name flashes when it's switched)
    if let Some(e) = layouts_event() { let _ = tx.send(e); }
    std::thread::spawn(move || loop {
        if let Some(s) = dir().and_then(|d| UnixStream::connect(format!("{d}/.socket2.sock")).ok()) {
            for line in BufReader::new(s).lines() {
                let Ok(line) = line else { break };
                let ev = line.split(">>").next().unwrap_or("");
                // (a config reload forgets what Desktop mode sent at runtime: said, to send it again)
                if ev == "openwindow" { opened.store(true, Ordering::Relaxed); }
                // (Desktop mode with the older config, which has no Lua of its own to do these)
                if matches!(ev, "openwindow" | "minimized" | "activespecial") {
                    let rest = line.split_once(">>").map_or("", |x| x.1);
                    let a = rest.split(',').next().unwrap_or("");
                    let _ = tx.send(json!({ "HyprDeskEvent": { "what": ev, "addr": format!("0x{a}"), "arg": rest } }));
                }
                if ev == "configreloaded" { let _ = tx.send(json!({ "HyprConfigReloaded": {} })); }
                if ev == "activelayout" || ev == "configreloaded" { if let Some(e) = layouts_event() { let _ = tx.send(e); } }
                if matches!(ev, "workspace" | "workspacev2" | "focusedmon" | "focusedmonv2" | "activewindow" | "activewindowv2" | "openwindow"
                    | "closewindow" | "movewindow" | "movewindowv2" | "createworkspace" | "createworkspacev2" | "destroyworkspace"
                    | "destroyworkspacev2" | "monitoradded" | "monitoraddedv2" | "monitorremoved" | "windowtitle" | "windowtitlev2"
                    // (a window to full screen or back: its size is what says a screen is covered, for a
                    // live wallpaper's pause and the blur over full screen apps)
                    | "fullscreen" | "changefloatingmode") {
                    dirty.store(true, Ordering::Relaxed);
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// to a workspace: the classic dispatcher, and if a Lua config (Hyprland 0.55+) refuses it, Lua
pub fn focus_workspace(id: u64) {
    std::thread::spawn(move || {
        let classic = ask(&format!("dispatch workspace {id}"));
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("hypr classic: {classic:?}"); }
        if classic.map(|r| r.trim() == "ok") != Some(true) {
            let lua = ask(&format!("dispatch hl.dsp.focus({{ workspace = {id} }})"));
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("hypr lua: {lua:?}"); }
        }
    });
}

/// to a window (its id: its address as a number): classic dispatcher, else Lua
/// a window closed (asked to, as its own close button does)
pub fn close_window(id: u64) {
    std::thread::spawn(move || {
        let a = format!("address:0x{id:x}");
        if ask(&format!("dispatch closewindow {a}")).map(|r| r.trim() == "ok") != Some(true) {
            let _ = ask(&format!("dispatch hl.dsp.window.close({{ window = \"{a}\" }})"));
        }
    });
}

pub fn focus_window(id: u64) {
    std::thread::spawn(move || {
        let a = format!("address:0x{id:x}");
        if ask(&format!("dispatch focuswindow {a}")).map(|r| r.trim() == "ok") != Some(true) {
            let _ = ask(&format!("dispatch hl.dsp.focus({{ window = \"{a}\" }})"));
        }
    });
}

/// the monitors off (idle) or on again
pub fn screens(on: bool) {
    std::thread::spawn(move || {
        let classic = ask(if on { "dispatch dpms on" } else { "dispatch dpms off" });
        if classic.map(|r| r.trim() == "ok") != Some(true) {
            let _ = ask(&format!("dispatch hl.dsp.dpms({{ action = \"{}\" }})", if on { "enable" } else { "disable" }));
        }
    });
}
